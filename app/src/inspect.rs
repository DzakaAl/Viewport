//! DOM, layout, accessibility and responsive inspection. Tools return evidence
//! (selectors, boxes, computed styles); judging what is a real bug is left to the agent.

use crate::api::{arg_u32, wait_for_load};
use crate::automation::{FIND_JS, js_str, with_element};
use crate::bridge::{ApiError, ApiResult, on_ui};
use crate::cdp;
use crate::engine;
use serde_json::{Value, json};
use std::sync::Mutex;

/// Recent responsive test reports, newest last (kept for the history list).
static REPORTS: Mutex<Vec<Value>> = Mutex::new(Vec::new());

pub async fn run(method: &str, p: &Value) -> Option<ApiResult<Value>> {
    let r = match method {
        "inspect_dom" => inspect_dom(p).await,
        "inspect_element" => inspect_element(p).await,
        "inspect_layout" => inspect_layout(p).await,
        "inspect_overflow" => page_script(p, OVERFLOW_JS).await,
        "detect_layout_issues" => detect(p).await,
        "inspect_accessibility" => accessibility(p).await,
        "inspect_responsive_breakpoints" => breakpoints(p).await,
        "inspect_performance" => performance(p).await,
        "compare_viewports" => compare_viewports(p).await,
        "run_responsive_test" => responsive_test(p).await,
        "inspect_pick" => pick(p).await,
        "inspect_node" => inspect_node(p).await,
        "list_reports" => {
            let list = REPORTS.lock().map(|r| r.iter().rev().map(|x| json!({
                "generatedAt": x["generatedAt"], "summary": x["summary"], "url": x["url"], "source": x["source"], "viewports": x["viewports"].as_array().map(|a| a.len()).unwrap_or(0),
            })).collect::<Vec<_>>()).unwrap_or_default();
            Ok(json!({ "reports": list }))
        }
        "get_report" => {
            let at = p.get("generated_at").and_then(Value::as_u64).unwrap_or(0);
            REPORTS
                .lock()
                .ok()
                .and_then(|r| r.iter().find(|x| x["generatedAt"].as_u64() == Some(at)).cloned())
                .ok_or_else(|| ApiError::new("REPORT_NOT_FOUND", "That report is no longer in the history"))
        }
        "get_responsive_report" => {
            let last = REPORTS.lock().ok().and_then(|r| r.last().cloned());
            match last {
                Some(r) if p.get("refresh").and_then(Value::as_bool) != Some(true) => Ok(r),
                _ => responsive_test(&json!({})).await,
            }
        }
        _ => return None,
    };
    Some(r)
}

async fn page_script(p: &Value, script: &str) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    cdp::eval(id, &format!("{FIND_JS}; {script}")).await
}

const DOM_JS: &str = r#"
((rootSel, maxDepth, maxNodes) => {
  const root = rootSel ? window.__vpFind(rootSel) : document.body;
  if (!root) return { __missing: true };
  const SKIP = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'LINK', 'META', 'SVG', 'PATH']);
  const lines = []; let count = 0, truncated = false;
  const label = (el) => {
    let s = el.tagName.toLowerCase();
    if (el.id) s += '#' + el.id;
    const cls = [...el.classList].slice(0, 3); if (cls.length) s += '.' + cls.join('.');
    for (const a of ['role', 'aria-label', 'href', 'type', 'name', 'alt', 'placeholder']) { const v = el.getAttribute(a); if (v) s += `[${a}="${v.slice(0, 40)}"]`; }
    return s;
  };
  const walk = (el, depth) => {
    if (count >= maxNodes) { truncated = true; return; }
    if (SKIP.has(el.tagName)) return;
    const st = getComputedStyle(el);
    if (st.display === 'none') return;
    const r = el.getBoundingClientRect();
    count++;
    const own = [...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent.trim()).join(' ').replace(/\s+/g, ' ').slice(0, 60);
    const hidden = st.visibility === 'hidden' || r.width === 0 || r.height === 0 ? ' (hidden)' : '';
    lines.push(`${'  '.repeat(depth)}${label(el)} [${Math.round(r.left)},${Math.round(r.top + scrollY)} ${Math.round(r.width)}x${Math.round(r.height)}]${hidden}${own ? ' "' + own + '"' : ''}`);
    if (depth < maxDepth) for (const c of el.children) walk(c, depth + 1);
    else if (el.children.length) lines.push(`${'  '.repeat(depth + 1)}… ${el.children.length} children`);
  };
  walk(root, 0);
  return { viewport: { width: innerWidth, height: innerHeight, scrollY: Math.round(scrollY), docHeight: document.documentElement.scrollHeight }, nodes: count, truncated, tree: lines.join('\n') };
})"#;

async fn inspect_dom(p: &Value) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    let root = p.get("locator").or_else(|| p.get("selector")).and_then(Value::as_str);
    let depth = p.get("depth").and_then(Value::as_u64).unwrap_or(6).min(20);
    let max = p.get("max_nodes").and_then(Value::as_u64).unwrap_or(300).min(2000);
    let v = cdp::eval(
        id,
        &format!("{FIND_JS}; {DOM_JS}({}, {depth}, {max})", root.map(js_str).unwrap_or("null".into())),
    )
    .await?;
    if v.get("__missing").is_some() {
        return Err(ApiError::new(
            "ELEMENT_NOT_FOUND",
            format!("No element matches `{}`", root.unwrap_or("")),
        ));
    }
    Ok(v)
}

const STYLE_PROPS: &str = "['display','position','top','right','bottom','left','width','height','min-width','max-width','min-height','max-height','box-sizing','margin','padding','border-width','font-family','font-size','font-weight','line-height','letter-spacing','color','background-color','overflow-x','overflow-y','white-space','text-overflow','flex-direction','flex-wrap','justify-content','align-items','gap','grid-template-columns','grid-template-rows','z-index','opacity','transform','visibility']";

async fn inspect_element(p: &Value) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    let loc = p
        .get("locator")
        .or_else(|| p.get("selector"))
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::bad_request("`locator` is required"))?;
    with_element(id, loc, &format!(r#"
        const st = getComputedStyle(el); const r = el.getBoundingClientRect();
        const styles = {{}}; for (const k of {STYLE_PROPS}) {{ const v = st.getPropertyValue(k); if (v && v !== 'normal' && v !== 'none' && v !== 'auto' && v !== '0px') styles[k] = v; }}
        const attrs = {{}}; for (const a of el.attributes) attrs[a.name] = a.value.slice(0, 120);
        return {{ selector: window.__vpPath(el), tag: el.tagName.toLowerCase(), attributes: attrs,
          text: (el.innerText || '').trim().slice(0, 300), box: {{ x: r.left, y: r.top + scrollY, width: r.width, height: r.height }},
          inViewport: r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth,
          accessibleName: window.__vpAccName(el), role: el.getAttribute('role') || null, children: el.children.length, computed: styles }};
    "#)).await
}

async fn inspect_layout(p: &Value) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    let loc = p
        .get("locator")
        .or_else(|| p.get("selector"))
        .and_then(Value::as_str)
        .unwrap_or("body");
    with_element(id, loc, r#"
        const vw = document.documentElement.clientWidth;
        const describe = (e) => {
          const st = getComputedStyle(e); const r = e.getBoundingClientRect();
          const px = (v) => v.split(' ').map((x) => Math.round(parseFloat(x) || 0)).join(' ');
          return { selector: window.__vpPath(e), display: st.display, position: st.position,
            box: { x: Math.round(r.left), y: Math.round(r.top + scrollY), width: Math.round(r.width), height: Math.round(r.height) },
            margin: px(st.margin), padding: px(st.padding), fontSize: st.fontSize, lineHeight: st.lineHeight,
            overflow: st.overflowX + ' ' + st.overflowY, maxWidth: st.maxWidth,
            flex: st.display.includes('flex') ? `${st.flexDirection} ${st.flexWrap} gap:${st.gap}` : undefined,
            grid: st.display.includes('grid') ? st.gridTemplateColumns : undefined,
            overflowsViewport: r.right > vw + 1 || r.left < -1,
            contentOverflows: e.scrollWidth > e.clientWidth + 1 };
        };
        return { viewportWidth: vw, element: describe(el), children: [...el.children].filter((c) => getComputedStyle(c).display !== 'none').slice(0, 40).map(describe) };
    "#).await
}

/// Page-level horizontal overflow: which elements break out of the viewport and why.
const OVERFLOW_JS: &str = r#"
(() => {
  const vw = document.documentElement.clientWidth;
  const docW = document.documentElement.scrollWidth;
  const clips = (el) => { for (let a = el.parentElement; a && a !== document.body; a = a.parentElement) { const s = getComputedStyle(a); if (/(hidden|clip|auto|scroll)/.test(s.overflowX)) return a; } return null; };
  const breakouts = [], containers = [];
  for (const el of document.body.querySelectorAll('*')) {
    const st = getComputedStyle(el);
    if (st.display === 'none' || st.visibility === 'hidden' || st.position === 'fixed' && st.visibility !== 'visible') continue;
    const r = el.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) continue;
    const parent = el.parentElement?.getBoundingClientRect();
    if ((r.right > vw + 1 || r.left < -1) && !clips(el) && !(parent && (parent.right > vw + 1 || parent.left < -1))) {
      breakouts.push({ selector: window.__vpPath(el), left: Math.round(r.left), right: Math.round(r.right), width: Math.round(r.width),
        cssWidth: st.width, minWidth: st.minWidth, whiteSpace: st.whiteSpace, position: st.position, transform: st.transform !== 'none' ? st.transform : undefined });
    }
    if (el.scrollWidth > el.clientWidth + 1 && el.clientWidth > 0 && !/(auto|scroll)/.test(st.overflowX) && el.children.length + el.childNodes.length > 0 && el !== document.body) {
      containers.push({ selector: window.__vpPath(el), clientWidth: el.clientWidth, scrollWidth: el.scrollWidth, overflowX: st.overflowX, whiteSpace: st.whiteSpace, clipped: /(hidden|clip)/.test(st.overflowX) });
    }
    if (breakouts.length > 60 && containers.length > 60) break;
  }
  return { viewportWidth: vw, documentWidth: docW, horizontalScroll: docW > vw + 1, overflowPx: Math.max(0, docW - vw),
    breakouts: breakouts.slice(0, 40), overflowingContainers: containers.filter((c) => !containers.some((o) => o !== c && c.selector.startsWith(o.selector + ' >'))).slice(0, 30) };
})()"#;

/// Heuristic issue scan. Every issue carries the selector and the measured evidence.
const ISSUES_JS: &str = r#"
((touch, mobile) => {
  const issues = []; const add = (severity, type, message, el, evidence) => issues.push({ severity, type, message, selector: el ? window.__vpPath(el) : null, evidence });
  const vw = document.documentElement.clientWidth, vh = innerHeight;
  const docW = document.documentElement.scrollWidth;
  if (mobile && !document.querySelector('meta[name=viewport]')) add('critical', 'missing-viewport-meta', 'No <meta name="viewport">: mobile browsers render this page at 980px and zoom out.', null, {});
  if (docW > vw + 1) add('high', 'horizontal-scroll', `Page is ${docW - vw}px wider than the viewport, so it scrolls sideways.`, null, { viewportWidth: vw, documentWidth: docW });
  const visible = (el, st, r) => st.display !== 'none' && st.visibility !== 'hidden' && parseFloat(st.opacity) > 0.05 && r.width > 0 && r.height > 0;
  // Screen-reader-only and image-replacement patterns are intentionally hidden or clipped.
  const srOnly = (el, st, r) => (r.width <= 2 && r.height <= 2) || /rect\(0(px)?,? ?0(px)?,? ?0(px)?,? ?0(px)?\)/.test(st.clip) || st.clipPath === 'inset(50%)'
    || parseFloat(st.textIndent) < -500 || el.closest('[aria-hidden=true]') || /(^|[-_])(sr|screen-reader|visually-hidden|a11y)/i.test(el.className && typeof el.className === 'string' ? el.className : '');
  const offscreen = (r) => r.bottom < -1 || r.right < -1 || r.left > vw + 1;
  const clipped = (el) => { for (let a = el.parentElement; a && a !== document.body; a = a.parentElement) if (/(hidden|clip|auto|scroll)/.test(getComputedStyle(a).overflowX)) return true; return false; };
  let small = 0, taps = 0, breaks = 0;
  const interactive = [];
  for (const el of document.body.querySelectorAll('*')) {
    const st = getComputedStyle(el); const r = el.getBoundingClientRect();
    if (!visible(el, st, r)) continue;
    const parent = el.parentElement?.getBoundingClientRect();
    if (breaks < 15 && (r.right > vw + 1 || r.left < -1) && st.position !== 'fixed' && !clipped(el) && !(parent && (parent.right > vw + 1 || parent.left < -1))) {
      breaks++; add('high', 'element-breaks-viewport', `Element extends ${Math.round(Math.max(r.right - vw, -r.left))}px past the viewport edge.`, el, { left: Math.round(r.left), right: Math.round(r.right), width: Math.round(r.width), cssWidth: st.width, minWidth: st.minWidth, whiteSpace: st.whiteSpace });
    }
    if (el.scrollWidth > el.clientWidth + 2 && el.clientWidth > 40 && /(hidden|clip)/.test(st.overflowX) && st.textOverflow !== 'ellipsis' && el.children.length < 30
        && (el.innerText || '').trim().length > 2 && !srOnly(el, st, r) && st.color !== 'rgba(0, 0, 0, 0)' && !(st.fontSize === '0px')) {
      add('medium', 'content-clipped', 'Content is wider than its container and is cut off.', el, { clientWidth: el.clientWidth, scrollWidth: el.scrollWidth });
    }
    const ownText = [...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim().length > 2);
    const fs = parseFloat(st.fontSize);
    if (ownText && small < 40 && fs < (mobile ? 12 : 11) && !srOnly(el, st, r)) { small++; add('low', 'small-text', `Text is ${fs}px; hard to read on this screen.`, el, { fontSize: st.fontSize, text: el.textContent.trim().slice(0, 50) }); }
    const isInteractive = el.matches('a[href],button,input:not([type=hidden]),select,textarea,[role=button],[role=link],[onclick],summary');
    if (isInteractive && !srOnly(el, st, r) && !offscreen(r)) {
      interactive.push([el, r]);
    }
    if (el.tagName === 'IMG' && el.complete && el.naturalWidth === 0 && el.getAttribute('src')) add('medium', 'broken-image', 'Image failed to load.', el, { src: el.currentSrc || el.src });
    if (el.tagName === 'IMG' && el.naturalWidth > 0 && r.width > el.naturalWidth * 1.5 && r.width > 120) add('low', 'upscaled-image', `Image is shown at ${Math.round(r.width)}px but is only ${el.naturalWidth}px wide, so it looks blurry.`, el, { natural: el.naturalWidth, shown: Math.round(r.width) });
  }
  // WCAG 2.2 target size: small targets pass if a 24px circle around them touches no other target.
  if (touch) {
    for (const [el, r] of interactive) {
      if (taps >= 40) break;
      if (r.width >= 24 && r.height >= 24) continue;
      // WCAG exception: links inside a sentence or block of text.
      if (getComputedStyle(el).display === 'inline' && [...(el.parentElement?.childNodes ?? [])].some((n) => n.nodeType === 3 && n.textContent.trim())) continue;
      const cx = r.left + r.width / 2, cy = r.top + r.height / 2;
      const small = (q) => q.width < 24 || q.height < 24;
      const crowded = interactive.some(([o, q]) => {
        if (o === el || o.contains(el) || el.contains(o)) return false;
        const d = Math.hypot(Math.max(q.left - cx, 0, cx - q.right), Math.max(q.top - cy, 0, cy - q.bottom));
        if (d < 12) return true;
        // Two undersized targets: their 24px circles must not intersect.
        return small(q) && Math.hypot(q.left + q.width / 2 - cx, q.top + q.height / 2 - cy) < 24;
      });
      if (!crowded) {
        // Passes WCAG through spacing, but very small targets are still easy to miss on touch screens.
        if (Math.min(r.width, r.height) < 20) { taps++; add('suggestion', 'small-tap-target', `Tap target is only ${Math.round(r.width)}×${Math.round(r.height)}px. It passes WCAG 2.2 thanks to spacing, but 24px or more is easier to hit.`, el, { width: Math.round(r.width), height: Math.round(r.height) }); }
        continue;
      }
      taps++; add('medium', 'small-tap-target', `Tap target is ${Math.round(r.width)}×${Math.round(r.height)}px and sits close to other controls (WCAG 2.2 asks for 24×24 or enough spacing).`, el, { width: Math.round(r.width), height: Math.round(r.height) });
    }
  }
  let overlaps = 0;
  for (let i = 0; i < interactive.length && overlaps < 8; i++) {
    const [a, ra] = interactive[i];
    for (let j = i + 1; j < interactive.length && overlaps < 8; j++) {
      const [b, rb] = interactive[j];
      if (a.contains(b) || b.contains(a)) continue;
      const ix = Math.max(0, Math.min(ra.right, rb.right) - Math.max(ra.left, rb.left)), iy = Math.max(0, Math.min(ra.bottom, rb.bottom) - Math.max(ra.top, rb.top));
      const area = Math.min(ra.width * ra.height, rb.width * rb.height);
      // Wrapped inline links have big bounding boxes; compare their actual line boxes.
      const lineOverlap = () => { for (const p of a.getClientRects()) for (const q of b.getClientRects()) {
        const ox = Math.min(p.right, q.right) - Math.max(p.left, q.left), oy = Math.min(p.bottom, q.bottom) - Math.max(p.top, q.top);
        if (ox > 2 && oy > 2 && (ox * oy) / Math.max(1, Math.min(p.width * p.height, q.width * q.height)) > 0.3) return true; } return false; };
      if (area > 0 && (ix * iy) / area > 0.3 && lineOverlap()) { overlaps++; add('high', 'overlapping-controls', 'Two interactive elements overlap; one blocks the other.', a, { other: window.__vpPath(b), overlap: Math.round((ix * iy) / area * 100) + '%' }); }
    }
  }
  // Group repeats (same problem on list items, cards, rows...) into one finding with a count.
  const groups = new Map();
  for (const i of issues) {
    const key = i.type + '|' + (i.selector || '').replace(/:nth-of-type\(\d+\)/g, '').replace(/#[\w-]*\d{2,}[\w-]*/g, '#n') + '|' + i.message.replace(/\d+(\.\d+)?/g, '#');
    const g = groups.get(key);
    if (g) { g.count++; } else { groups.set(key, Object.assign(i, { count: 1 })); }
  }
  const grouped = [...groups.values()].map((i) => i.count > 1 ? Object.assign(i, { message: `${i.message} (${i.count} similar elements)` }) : i);
  return { viewport: { width: vw, height: vh }, url: location.href, title: document.title, issues: grouped };
})"#;

async fn detect(p: &Value) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    detect_one(id).await
}

async fn detect_one(id: u32) -> ApiResult<Value> {
    let info = on_ui(move || engine::info(id)).await?.ok_or_else(|| ApiError::not_found(id))?;
    let mut v = cdp::eval(
        id,
        &format!("{FIND_JS}; {ISSUES_JS}({}, {})", info.device.touch, info.device.mobile),
    )
    .await?;
    v["id"] = json!(id);
    v["device"] = json!(info.device.name);
    v["consoleErrors"] = json!(info.console_errors);
    v["failedRequests"] = json!(info.failed_requests);
    Ok(v)
}

async fn accessibility(p: &Value) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    let max = p.get("max_nodes").and_then(Value::as_u64).unwrap_or(250) as usize;
    let tree = cdp::call(id, "Accessibility.getFullAXTree", json!({})).await?;
    let nodes = tree["nodes"].as_array().cloned().unwrap_or_default();
    let by_id: std::collections::HashMap<&str, &Value> = nodes.iter().filter_map(|n| n["nodeId"].as_str().map(|i| (i, n))).collect();
    let depth_of = |n: &Value| {
        let mut d = 0;
        let mut cur = n["parentId"].as_str();
        while let Some(pid) = cur {
            d += 1;
            cur = by_id.get(pid).and_then(|p| p["parentId"].as_str());
            if d > 60 {
                break;
            }
        }
        d
    };
    let mut lines = Vec::new();
    for n in &nodes {
        if n["ignored"] == true {
            continue;
        }
        let role = n["role"]["value"].as_str().unwrap_or("");
        if matches!(role, "generic" | "none" | "InlineTextBox" | "LineBreak" | "StaticText" | "") {
            continue;
        }
        let name = n["name"]["value"].as_str().unwrap_or("");
        lines.push(format!(
            "{}{role}{}",
            "  ".repeat(depth_of(n).min(12)),
            if name.is_empty() {
                String::new()
            } else {
                format!(" \"{}\"", name.chars().take(80).collect::<String>())
            }
        ));
        if lines.len() >= max {
            break;
        }
    }
    let checks = cdp::eval(id, r#"(() => {
      const out = [];
      const add = (type, el, msg) => out.push({ type, selector: (() => { let p = [], e = el; while (e && e.nodeType === 1 && p.length < 4) { p.unshift(e.tagName.toLowerCase() + (e.id ? '#' + e.id : '')); if (e.id) break; e = e.parentElement; } return p.join(' > '); })(), message: msg });
      document.querySelectorAll('img:not([alt])').forEach((e) => add('img-no-alt', e, 'Image has no alt attribute'));
      document.querySelectorAll('button, [role=button], a[href]').forEach((e) => { if (!(e.innerText || e.getAttribute('aria-label') || e.getAttribute('title') || e.querySelector('img[alt]')).toString().trim()) add('no-accessible-name', e, 'Control has no accessible name'); });
      document.querySelectorAll('input:not([type=hidden]):not([type=submit]):not([type=button]), select, textarea').forEach((e) => { if (!(e.labels?.length || e.getAttribute('aria-label') || e.getAttribute('aria-labelledby') || e.title)) add('input-no-label', e, 'Form field has no label'); });
      if (!document.documentElement.lang) out.push({ type: 'no-lang', selector: 'html', message: '<html> has no lang attribute' });
      const lum = (c) => { const m = c.match(/[\d.]+/g); if (!m) return null; const [r, g, b] = m.slice(0, 3).map((x) => { x = x / 255; return x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4; }); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
      const bgOf = (e) => { for (; e; e = e.parentElement) { const s = getComputedStyle(e); if (s.backgroundImage !== 'none') return null; const m = s.backgroundColor.match(/[\d.]+/g); if (m && (m[3] === undefined || +m[3] > 0.9)) return s.backgroundColor; } return 'rgb(255,255,255)'; };
      let low = 0;
      for (const e of document.body.querySelectorAll('*')) {
        if (low >= 10) break;
        if (![...e.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim())) continue;
        const s = getComputedStyle(e); if (s.visibility === 'hidden' || s.display === 'none') continue;
        const bg = bgOf(e); if (!bg) continue;
        const a = lum(s.color), b = lum(bg); if (a == null || b == null) continue;
        const ratio = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
        const large = parseFloat(s.fontSize) >= 24 || (parseFloat(s.fontSize) >= 18.66 && +s.fontWeight >= 700);
        if (ratio < (large ? 3 : 4.5)) { low++; out.push({ type: 'low-contrast', selector: e.tagName.toLowerCase() + (e.id ? '#' + e.id : e.className && typeof e.className === 'string' ? '.' + e.className.split(' ')[0] : ''), message: `Contrast ${ratio.toFixed(2)}:1 (needs ${large ? 3 : 4.5}:1)`, color: s.color, background: bg }); }
      }
      return out.slice(0, 60);
    })()"#).await?;
    Ok(json!({ "nodes": lines.len(), "tree": lines.join("\n"), "problems": checks }))
}

async fn breakpoints(p: &Value) -> ApiResult<Value> {
    let ids = target_ids(p).await?;
    let first = *ids.first().ok_or_else(|| ApiError::new("NO_VIEWPORTS", "No viewports are open"))?;
    let found = cdp::eval(first, r#"(() => {
      const bps = {}; let blocked = 0;
      const visit = (rules, sheet) => { for (const r of rules) {
        if (r.media && r.cssRules) { const txt = r.media.mediaText; for (const m of txt.matchAll(/(min|max)-width\s*:\s*([\d.]+)(px|em|rem)/g)) { const px = m[3] === 'px' ? +m[2] : +m[2] * 16; const k = `${m[1]}-width: ${px}px`; bps[k] = bps[k] || { kind: m[1], px, rules: 0, sheets: new Set() }; bps[k].rules += r.cssRules.length; bps[k].sheets.add(sheet); } visit(r.cssRules, sheet); }
        else if (r.cssRules) visit(r.cssRules, sheet);
      } };
      for (const s of document.styleSheets) { try { visit(s.cssRules, s.href ? s.href.split('/').pop() : 'inline'); } catch { blocked++; } }
      return { breakpoints: Object.values(bps).map((b) => ({ kind: b.kind, px: b.px, rules: b.rules, sheets: [...b.sheets].slice(0, 3) })).sort((a, b) => a.px - b.px), crossOriginSheetsSkipped: blocked };
    })()"#).await?;
    let mut per_viewport = Vec::new();
    for id in ids {
        let info = on_ui(move || engine::info(id)).await?.ok_or_else(|| ApiError::not_found(id))?;
        let w = info.width as f64;
        let active: Vec<String> = found["breakpoints"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|b| {
                        let px = b["px"].as_f64().unwrap_or(0.0);
                        if b["kind"] == "min" { w >= px } else { w <= px }
                    })
                    .map(|b| format!("{}-width: {}px", b["kind"].as_str().unwrap_or(""), b["px"]))
                    .collect()
            })
            .unwrap_or_default();
        per_viewport.push(json!({ "id": id, "device": info.device.name, "width": info.width, "matchingQueries": active }));
    }
    Ok(
        json!({ "breakpoints": found["breakpoints"], "crossOriginSheetsSkipped": found["crossOriginSheetsSkipped"], "viewports": per_viewport }),
    )
}

async fn performance(p: &Value) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    cdp::call(id, "Performance.enable", json!({})).await?;
    let metrics = cdp::call(id, "Performance.getMetrics", json!({})).await?;
    let pick: serde_json::Map<String, Value> = metrics["metrics"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|m| {
                    matches!(
                        m["name"].as_str(),
                        Some(
                            "Nodes"
                                | "JSEventListeners"
                                | "LayoutCount"
                                | "RecalcStyleCount"
                                | "LayoutDuration"
                                | "RecalcStyleDuration"
                                | "ScriptDuration"
                                | "TaskDuration"
                                | "JSHeapUsedSize"
                                | "JSHeapTotalSize"
                                | "Documents"
                                | "Frames"
                        )
                    )
                })
                .map(|m| (m["name"].as_str().unwrap_or("").to_string(), m["value"].clone()))
                .collect()
        })
        .unwrap_or_default();
    let timing = cdp::eval(id, r#"new Promise((resolve) => {
      const nav = performance.getEntriesByType('navigation')[0] || {};
      const fcp = performance.getEntriesByName('first-contentful-paint')[0];
      let lcp = null, cls = 0;
      try { new PerformanceObserver((l) => { const e = l.getEntries(); if (e.length) lcp = e[e.length - 1]; }).observe({ type: 'largest-contentful-paint', buffered: true }); } catch {}
      try { new PerformanceObserver((l) => { for (const e of l.getEntries()) if (!e.hadRecentInput) cls += e.value; }).observe({ type: 'layout-shift', buffered: true }); } catch {}
      setTimeout(() => {
        const res = performance.getEntriesByType('resource');
        resolve({ ttfbMs: Math.round(nav.responseStart || 0), domContentLoadedMs: Math.round(nav.domContentLoadedEventEnd || 0), loadMs: Math.round(nav.loadEventEnd || 0),
          firstContentfulPaintMs: fcp ? Math.round(fcp.startTime) : null, largestContentfulPaintMs: lcp ? Math.round(lcp.startTime) : null,
          largestContentfulPaintElement: lcp && lcp.element ? lcp.element.tagName.toLowerCase() + (lcp.element.id ? '#' + lcp.element.id : '') : null,
          cumulativeLayoutShift: Math.round(cls * 1000) / 1000, resources: res.length,
          transferKB: Math.round(res.reduce((s, r) => s + (r.transferSize || 0), (nav.transferSize || 0)) / 1024) });
      }, 60);
    })"#).await?;
    Ok(json!({ "timing": timing, "metrics": pick }))
}

async fn target_ids(p: &Value) -> ApiResult<Vec<u32>> {
    let all = on_ui(engine::ids).await?;
    match p.get("ids").and_then(Value::as_array) {
        Some(list) => {
            let ids: Vec<u32> = list.iter().filter_map(Value::as_u64).map(|v| v as u32).collect();
            if let Some(bad) = ids.iter().find(|i| !all.contains(i)) {
                return Err(ApiError::not_found(*bad));
            }
            Ok(ids)
        }
        None => Ok(match p.get("id").and_then(Value::as_u64) {
            Some(i) => vec![i as u32],
            None => all,
        }),
    }
}

async fn compare_viewports(p: &Value) -> ApiResult<Value> {
    let ids = target_ids(p).await?;
    let loc = p.get("locator").or_else(|| p.get("selector")).and_then(Value::as_str);
    let script = match loc {
        Some(l) => format!(r#"(() => {{ const el = window.__vpFind({}); if (!el) return {{ found: false }};
            const st = getComputedStyle(el), r = el.getBoundingClientRect();
            return {{ found: true, display: st.display, visible: st.visibility !== 'hidden' && st.display !== 'none' && r.width > 0, box: {{ x: Math.round(r.left), y: Math.round(r.top + scrollY), width: Math.round(r.width), height: Math.round(r.height) }},
              fontSize: st.fontSize, columns: st.gridTemplateColumns !== 'none' ? st.gridTemplateColumns : undefined, flexDirection: st.display.includes('flex') ? st.flexDirection : undefined,
              overflows: el.scrollWidth > el.clientWidth + 1 }}; }})()"#, js_str(l)),
        None => r#"(() => { const land = {};
            for (const [k, sel] of Object.entries({ header: 'header,[role=banner]', nav: 'nav,[role=navigation]', main: 'main,[role=main]', h1: 'h1', footer: 'footer,[role=contentinfo]' })) {
              const el = document.querySelector(sel); if (!el) continue; const st = getComputedStyle(el), r = el.getBoundingClientRect();
              land[k] = { visible: st.display !== 'none' && st.visibility !== 'hidden' && r.width > 0, width: Math.round(r.width), height: Math.round(r.height), fontSize: st.fontSize };
            }
            return { viewportWidth: document.documentElement.clientWidth, documentWidth: document.documentElement.scrollWidth, documentHeight: document.documentElement.scrollHeight, bodyFontSize: getComputedStyle(document.body).fontSize, landmarks: land }; })()"#.to_string(),
    };
    let mut rows = Vec::new();
    for id in ids {
        let info = on_ui(move || engine::info(id)).await?.ok_or_else(|| ApiError::not_found(id))?;
        let r = cdp::eval(id, &format!("{FIND_JS}; {script}")).await;
        rows.push(json!({ "id": id, "device": info.device.name, "width": info.width, "height": info.height, "result": r.unwrap_or_else(|e| json!({ "error": e.message })) }));
    }
    Ok(json!({ "locator": loc, "viewports": rows }))
}

async fn responsive_test(p: &Value) -> ApiResult<Value> {
    if let Some(url) = p.get("url").and_then(Value::as_str) {
        let url = url.to_string();
        let ids = on_ui(move || {
            let ids = engine::ids();
            for id in &ids {
                engine::navigate(*id, &url);
            }
            ids
        })
        .await?;
        for id in ids {
            let _ = wait_for_load(id).await;
        }
    }
    let ids = target_ids(p).await?;
    if ids.is_empty() {
        return Err(ApiError::new("NO_VIEWPORTS", "No viewports are open. Add devices first."));
    }
    let mut results = Vec::new();
    let mut counts = std::collections::BTreeMap::new();
    let mut table = String::from("| Device | Size | Issue | Element | Severity |\n|---|---|---|---|---|\n");
    for id in ids {
        match detect_one(id).await {
            Ok(r) => {
                let size = on_ui(move || engine::info(id).map(|i| format!("{}×{}", i.width, i.height)))
                    .await?
                    .unwrap_or_default();
                for i in r["issues"].as_array().into_iter().flatten() {
                    let sev = i["severity"].as_str().unwrap_or("low").to_string();
                    *counts.entry(sev.clone()).or_insert(0) += 1;
                    table.push_str(&format!(
                        "| {} | {size} | {} | `{}` | {sev} |\n",
                        r["device"].as_str().unwrap_or(""),
                        i["message"].as_str().unwrap_or("").replace('|', "/"),
                        i["selector"].as_str().unwrap_or("page")
                    ));
                }
                results.push(r);
            }
            Err(e) => results.push(json!({ "id": id, "error": e.message })),
        }
    }
    let report = json!({
        "generatedAt": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
        "summary": counts, "viewports": results, "markdown": table,
        "note": "Heuristic findings with measured evidence. Confirm with screenshots before treating any as a bug.",
    });
    let mut report = report;
    report["url"] = json!(results.first().and_then(|r| r["url"].as_str()).unwrap_or(""));
    report["source"] = json!(p.get("__source").and_then(Value::as_str).unwrap_or("api"));
    if let Ok(mut l) = REPORTS.lock() {
        l.push(report.clone());
        let excess = l.len().saturating_sub(20);
        l.drain(..excess);
    }
    crate::events::emit("report", json!({ "report": report }));
    Ok(report)
}

/// Toggles the DevTools-style element picker inside one viewport.
async fn pick(p: &Value) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    let on = p.get("enabled").and_then(Value::as_bool).unwrap_or(true);
    if on {
        cdp::call(id, "DOM.enable", json!({})).await?;
        cdp::call(id, "Overlay.enable", json!({})).await?;
    }
    let rgba = |r: u8, g: u8, b: u8, a: f64| json!({ "r": r, "g": g, "b": b, "a": a });
    cdp::call(
        id,
        "Overlay.setInspectMode",
        json!({
            "mode": if on { "searchForNode" } else { "none" },
            "highlightConfig": {
                "showInfo": true, "showStyles": false, "showRulers": false, "showExtensionLines": false,
                "contentColor": rgba(143, 176, 255, 0.28), "paddingColor": rgba(111, 207, 151, 0.28),
                "borderColor": rgba(230, 192, 105, 0.45), "marginColor": rgba(240, 122, 122, 0.22),
            }
        }),
    )
    .await?;
    Ok(json!({ "picking": on }))
}

/// Details for a node chosen with the picker (by backend node id).
async fn inspect_node(p: &Value) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    let backend = p
        .get("backend_node_id")
        .and_then(Value::as_u64)
        .ok_or_else(|| ApiError::bad_request("`backend_node_id` is required"))?;
    cdp::eval(id, FIND_JS).await?;
    let obj = cdp::call(id, "DOM.resolveNode", json!({ "backendNodeId": backend })).await?;
    let object_id = obj
        .pointer("/object/objectId")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::new("ELEMENT_NOT_FOUND", "The picked element no longer exists"))?;
    let r = cdp::call(id, "Runtime.callFunctionOn", json!({
        "objectId": object_id, "returnByValue": true,
        "functionDeclaration": format!(r#"function() {{
            const el = this.nodeType === 1 ? this : this.parentElement;
            const st = getComputedStyle(el); const r = el.getBoundingClientRect();
            const num = (v) => Math.round(parseFloat(v) * 10) / 10 || 0;
            const side = (p) => [num(st[p + 'Top'] ?? st.getPropertyValue(p + '-top')), num(st[p + 'Right'] ?? st.getPropertyValue(p + '-right')), num(st[p + 'Bottom'] ?? st.getPropertyValue(p + '-bottom')), num(st[p + 'Left'] ?? st.getPropertyValue(p + '-left'))];
            const styles = {{}}; for (const k of {STYLE_PROPS}) {{ const v = st.getPropertyValue(k); if (v) styles[k] = v; }}
            const attrs = {{}}; for (const a of el.attributes) attrs[a.name] = a.value.slice(0, 160);
            return {{ selector: window.__vpPath(el), tag: el.tagName.toLowerCase(), id: el.id || null, classes: [...el.classList],
              attributes: attrs, text: (el.innerText || '').trim().slice(0, 200),
              box: {{ x: Math.round(r.left), y: Math.round(r.top + scrollY), width: Math.round(r.width * 10) / 10, height: Math.round(r.height * 10) / 10 }},
              margin: side('margin'), padding: side('padding'),
              border: [num(st.borderTopWidth), num(st.borderRightWidth), num(st.borderBottomWidth), num(st.borderLeftWidth)],
              accessibleName: window.__vpAccName(el), role: el.getAttribute('role'), computed: styles,
              overflows: el.scrollWidth > el.clientWidth + 1, viewportWidth: document.documentElement.clientWidth }};
        }}"#),
    })).await?;
    Ok(r.pointer("/result/value").cloned().unwrap_or(Value::Null))
}
