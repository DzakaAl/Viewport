//! Page interaction through real input events (CDP `Input.*`), not synthetic DOM calls.
//!
//! Locators: `css=...` (default), `text=...`, `role=button[name="Save"]`, `xpath=...`,
//! or coordinates `{ "x": .., "y": .. }` in CSS pixels of the emulated viewport.

use crate::api::arg_u32;
use crate::bridge::{ApiError, ApiResult, on_ui};
use crate::cdp;
use crate::engine;
use serde_json::{Value, json};

/// JS that resolves a locator to an element. Defines `__vpFind(locator)`.
pub const FIND_JS: &str = r#"
(() => {
  if (window.__vpFind) return;
  const visible = (el) => { const r = el.getBoundingClientRect(); const s = getComputedStyle(el); return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && s.display !== 'none'; };
  const textOf = (el) => (el.innerText || el.value || el.getAttribute('aria-label') || el.title || '').trim().replace(/\s+/g, ' ');
  const ROLE_TAGS = { button: 'button,[role=button],input[type=button],input[type=submit],input[type=reset]', link: 'a[href],[role=link]',
    textbox: 'input:not([type]),input[type=text],input[type=email],input[type=password],input[type=search],input[type=tel],input[type=url],input[type=number],textarea,[role=textbox],[contenteditable=true]',
    checkbox: 'input[type=checkbox],[role=checkbox]', radio: 'input[type=radio],[role=radio]', combobox: 'select,[role=combobox]',
    heading: 'h1,h2,h3,h4,h5,h6,[role=heading]', img: 'img,[role=img]', navigation: 'nav,[role=navigation]', menuitem: '[role=menuitem]', tab: '[role=tab]', dialog: 'dialog,[role=dialog]' };
  const accName = (el) => {
    const lb = el.getAttribute('aria-labelledby');
    if (lb) return lb.split(/\s+/).map((id) => document.getElementById(id)?.innerText || '').join(' ').trim();
    if (el.getAttribute('aria-label')) return el.getAttribute('aria-label').trim();
    if (el.labels && el.labels[0]) return el.labels[0].innerText.trim();
    if (el.tagName === 'IMG') return (el.alt || '').trim();
    return textOf(el) || (el.placeholder || '').trim();
  };
  window.__vpFind = (loc) => {
    loc = String(loc).trim();
    let m;
    if ((m = loc.match(/^text=(.*)$/s))) {
      let q = m[1].trim(); const exact = /^".*"$/.test(q); q = q.replace(/^"|"$/g, '').toLowerCase();
      const all = [...document.querySelectorAll('a,button,input,select,textarea,label,summary,[role],[onclick],h1,h2,h3,h4,h5,h6,p,span,li,td,th,div')].filter(visible);
      const hits = all.filter((el) => { const t = textOf(el).toLowerCase(); return exact ? t === q : t.includes(q); });
      hits.sort((a, b) => textOf(a).length - textOf(b).length);
      return hits[0] || null;
    }
    if ((m = loc.match(/^role=([a-z]+)(?:\[name=(?:"([^"]*)"|'([^']*)'|([^\]]*))\])?$/i))) {
      const role = m[1].toLowerCase(); const name = (m[2] ?? m[3] ?? m[4] ?? '').toLowerCase();
      const els = [...document.querySelectorAll(ROLE_TAGS[role] || `[role=${role}]`)].filter(visible);
      return els.find((el) => !name || accName(el).toLowerCase() === name) || els.find((el) => accName(el).toLowerCase().includes(name)) || null;
    }
    if ((m = loc.match(/^xpath=(.*)$/s))) return document.evaluate(m[1], document, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue;
    const css = loc.replace(/^css=/, '');
    const els = [...document.querySelectorAll(css)];
    return els.find(visible) || els[0] || null;
  };
  window.__vpPath = (el) => {
    if (!el || el.nodeType !== 1) return '';
    const parts = [];
    while (el && el.nodeType === 1 && parts.length < 5) {
      let p = el.tagName.toLowerCase();
      if (el.id) { parts.unshift(p + '#' + CSS.escape(el.id)); break; }
      const cls = [...el.classList].filter((c) => !/^(css|sc|jsx|_)-|[0-9a-f]{6,}/.test(c)).slice(0, 2);
      if (cls.length) p += '.' + cls.map((c) => CSS.escape(c)).join('.');
      const sib = el.parentElement ? [...el.parentElement.children].filter((c) => c.tagName === el.tagName) : [];
      if (sib.length > 1) p += `:nth-of-type(${sib.indexOf(el) + 1})`;
      parts.unshift(p); el = el.parentElement;
    }
    return parts.join(' > ');
  };
  window.__vpAccName = accName;
})();
"#;

pub fn js_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

/// Runs `body` with `el` bound to the located element. `body` must return a JSON-able value.
pub async fn with_element(id: u32, locator: &str, body: &str) -> ApiResult<Value> {
    let expr = format!(
        "{FIND_JS}; (async () => {{ const el = window.__vpFind({}); if (!el) return {{ __missing: true }}; {body} }})()",
        js_str(locator)
    );
    let v = cdp::eval(id, &expr).await?;
    if v.get("__missing").is_some() {
        return Err(ApiError::new(
            "ELEMENT_NOT_FOUND",
            format!("No element matches `{locator}`. Use inspect_dom to see what is on the page."),
        ));
    }
    Ok(v)
}

struct Target {
    x: f64,
    y: f64,
    describe: String,
}

async fn locate(id: u32, p: &Value) -> ApiResult<Target> {
    if let (Some(x), Some(y)) = (p.get("x").and_then(Value::as_f64), p.get("y").and_then(Value::as_f64)) {
        return Ok(Target {
            x,
            y,
            describe: format!("point ({x}, {y})"),
        });
    }
    let locator = p
        .get("locator")
        .or_else(|| p.get("selector"))
        .and_then(Value::as_str)
        .ok_or_else(|| {
            ApiError::bad_request("`locator` (e.g. \"css=#login\", \"text=Sign in\", \"role=button[name=Save]\") or `x`/`y` is required")
        })?;
    let v = with_element(id, locator, r#"
        el.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
        const r = el.getBoundingClientRect();
        const cx = r.left + r.width / 2, cy = r.top + r.height / 2;
        const top = document.elementFromPoint(cx, cy);
        const covered = top && top !== el && !el.contains(top) && !top.contains(el);
        return { x: cx, y: cy, w: r.width, h: r.height, tag: el.tagName.toLowerCase(), text: (el.innerText || el.value || '').trim().slice(0, 60),
                 covered: covered ? window.__vpPath(top) : null, disabled: !!el.disabled,
                 submit: !!(el.form && (el.type === 'submit' || (el.tagName === 'BUTTON' && !el.type))) || el.type === 'submit' };
    "#).await?;
    if v["w"].as_f64() == Some(0.0) {
        return Err(ApiError::new(
            "ELEMENT_NOT_VISIBLE",
            format!("`{locator}` exists but has no size (hidden or display:none)"),
        ));
    }
    if v["disabled"] == true {
        return Err(ApiError::new("ELEMENT_DISABLED", format!("`{locator}` is disabled")));
    }
    if let Some(cov) = v["covered"].as_str() {
        return Err(ApiError::new(
            "ELEMENT_COVERED",
            format!("`{locator}` is covered by `{cov}` at its center point. Close the overlay first or click the covering element."),
        ));
    }
    if v["submit"] == true && p.get("confirm").and_then(Value::as_bool) != Some(true) && !is_local(id).await {
        return Err(ApiError::new(
            "CONFIRMATION_REQUIRED",
            "This click submits a form on a non-local site. Ask the user to confirm, then call again with `confirm: true`.",
        ));
    }
    Ok(Target {
        x: v["x"].as_f64().unwrap_or(0.0),
        y: v["y"].as_f64().unwrap_or(0.0),
        describe: format!("<{}> {}", v["tag"].as_str().unwrap_or("?"), v["text"].as_str().unwrap_or("")),
    })
}

async fn is_local(id: u32) -> bool {
    let url = on_ui(move || engine::info(id).map(|i| i.url))
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    let host = url.split("://").nth(1).unwrap_or("").split(['/', ':', '?']).next().unwrap_or("");
    host == "localhost"
        || host.starts_with("127.")
        || host.ends_with(".test")
        || host.ends_with(".local")
        || host.starts_with("192.168.")
        || host.starts_with("10.")
        || url.starts_with("file:")
}

async fn is_touch(id: u32) -> bool {
    on_ui(move || engine::info(id).map(|i| i.device.touch))
        .await
        .ok()
        .flatten()
        .unwrap_or(false)
}

/// CDP input coordinates live in the scaled widget space; page coordinates are CSS px.
async fn input_scale(id: u32) -> f64 {
    on_ui(move || engine::info(id).map(|i| i.scale)).await.ok().flatten().unwrap_or(1.0)
}

async fn mouse(id: u32, kind: &str, x: f64, y: f64, extra: Value) -> ApiResult<()> {
    let s = input_scale(id).await;
    // Wheel deltas are scaled down by the compositor, so pre-divide to scroll `delta` CSS px.
    let mut extra = extra;
    for k in ["deltaX", "deltaY"] {
        if let Some(d) = extra.get(k).and_then(Value::as_f64) {
            extra[k] = json!(d / s.max(0.01));
        }
    }
    let mut params = json!({ "type": kind, "x": x * s, "y": y * s });
    if let (Some(p), Value::Object(e)) = (params.as_object_mut(), extra) {
        p.extend(e);
    }
    cdp::call(id, "Input.dispatchMouseEvent", params).await.map(|_| ())
}

async fn click_at(id: u32, x: f64, y: f64, count: u32, button: &str) -> ApiResult<()> {
    if is_touch(id).await && button == "left" {
        let s = input_scale(id).await;
        for _ in 0..count {
            cdp::call(
                id,
                "Input.dispatchTouchEvent",
                json!({ "type": "touchStart", "touchPoints": [{ "x": x * s, "y": y * s }] }),
            )
            .await?;
            cdp::call(id, "Input.dispatchTouchEvent", json!({ "type": "touchEnd", "touchPoints": [] })).await?;
        }
        return Ok(());
    }
    mouse(id, "mouseMoved", x, y, json!({})).await?;
    for n in 1..=count {
        mouse(id, "mousePressed", x, y, json!({ "button": button, "clickCount": n, "buttons": 1 })).await?;
        mouse(id, "mouseReleased", x, y, json!({ "button": button, "clickCount": n })).await?;
    }
    Ok(())
}

struct KeyDef {
    key: &'static str,
    code: &'static str,
    vk: i32,
    text: Option<&'static str>,
}

fn key_def(name: &str) -> Option<KeyDef> {
    let k = |key, code, vk, text| Some(KeyDef { key, code, vk, text });
    match name.to_ascii_lowercase().as_str() {
        "enter" | "return" => k("Enter", "Enter", 13, Some("\r")),
        "tab" => k("Tab", "Tab", 9, None),
        "escape" | "esc" => k("Escape", "Escape", 27, None),
        "backspace" => k("Backspace", "Backspace", 8, None),
        "delete" => k("Delete", "Delete", 46, None),
        "space" | " " => k(" ", "Space", 32, Some(" ")),
        "arrowup" | "up" => k("ArrowUp", "ArrowUp", 38, None),
        "arrowdown" | "down" => k("ArrowDown", "ArrowDown", 40, None),
        "arrowleft" | "left" => k("ArrowLeft", "ArrowLeft", 37, None),
        "arrowright" | "right" => k("ArrowRight", "ArrowRight", 39, None),
        "home" => k("Home", "Home", 36, None),
        "end" => k("End", "End", 35, None),
        "pageup" => k("PageUp", "PageUp", 33, None),
        "pagedown" => k("PageDown", "PageDown", 34, None),
        _ => None,
    }
}

async fn press(id: u32, combo: &str) -> ApiResult<()> {
    let parts: Vec<&str> = combo.split('+').map(str::trim).filter(|s| !s.is_empty()).collect();
    let (mods, key) = parts.split_at(parts.len().saturating_sub(1));
    let key = key
        .first()
        .copied()
        .ok_or_else(|| ApiError::bad_request("`key` is required, e.g. \"Enter\" or \"Control+A\""))?;
    let mut modifiers = 0;
    for m in mods {
        modifiers |= match m.to_ascii_lowercase().as_str() {
            "alt" => 1,
            "control" | "ctrl" => 2,
            "meta" | "cmd" | "command" => 4,
            "shift" => 8,
            other => return Err(ApiError::bad_request(format!("unknown modifier `{other}`"))),
        };
    }
    let (k, code, vk, text) = match key_def(key) {
        Some(d) => (d.key.to_string(), d.code.to_string(), d.vk, d.text.map(str::to_string)),
        None if key.chars().count() == 1 => {
            let c = key.chars().next().unwrap();
            let upper = c.to_ascii_uppercase();
            let code = if c.is_ascii_alphabetic() {
                format!("Key{upper}")
            } else if c.is_ascii_digit() {
                format!("Digit{c}")
            } else {
                String::new()
            };
            (
                key.to_string(),
                code,
                upper as i32,
                if modifiers & 6 == 0 { Some(key.to_string()) } else { None },
            )
        }
        None => return Err(ApiError::bad_request(format!("unknown key `{key}`"))),
    };
    let mut down = json!({ "type": if text.is_some() { "keyDown" } else { "rawKeyDown" }, "key": k, "code": code, "windowsVirtualKeyCode": vk, "modifiers": modifiers });
    if let Some(t) = &text {
        down["text"] = json!(t);
    }
    cdp::call(id, "Input.dispatchKeyEvent", down).await?;
    cdp::call(
        id,
        "Input.dispatchKeyEvent",
        json!({ "type": "keyUp", "key": k, "code": code, "windowsVirtualKeyCode": vk, "modifiers": modifiers }),
    )
    .await?;
    Ok(())
}

async fn settle(id: u32) {
    let _ = crate::api::wait_for_load(id).await;
}

pub async fn run(method: &str, p: &Value) -> Option<ApiResult<Value>> {
    let r = match method {
        "click_element" => click(p).await,
        "hover_element" => hover(p).await,
        "fill_element" => fill(p).await,
        "type_text" => type_text(p).await,
        "press_key" => press_key(p).await,
        "scroll_viewport" => scroll(p).await,
        "select_option" => select_option(p).await,
        _ => return None,
    };
    Some(r)
}

async fn click(p: &Value) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    let t = locate(id, p).await?;
    let count = p.get("click_count").and_then(Value::as_u64).unwrap_or(1).clamp(1, 3) as u32;
    let button = p.get("button").and_then(Value::as_str).unwrap_or("left");
    click_at(id, t.x, t.y, count, button).await?;
    settle(id).await;
    let url = on_ui(move || engine::info(id).map(|i| i.url)).await?.unwrap_or_default();
    Ok(json!({ "clicked": t.describe, "at": { "x": t.x, "y": t.y }, "url": url }))
}

async fn hover(p: &Value) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    let t = locate(id, p).await?;
    mouse(id, "mouseMoved", t.x, t.y, json!({})).await?;
    Ok(json!({ "hovered": t.describe, "at": { "x": t.x, "y": t.y } }))
}

async fn fill(p: &Value) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    let value = p
        .get("value")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::bad_request("`value` is required"))?;
    let locator = p
        .get("locator")
        .or_else(|| p.get("selector"))
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::bad_request("`locator` is required"))?;
    let info = with_element(id, locator, r#"
        el.scrollIntoView({ block: 'center', behavior: 'instant' });
        if (el.tagName === 'SELECT') return { select: true };
        el.focus();
        if (el.isContentEditable) { const r = document.createRange(); r.selectNodeContents(el); const s = getSelection(); s.removeAllRanges(); s.addRange(r); }
        else if (typeof el.select === 'function') el.select();
        return { tag: el.tagName.toLowerCase(), type: el.type || null, focused: document.activeElement === el };
    "#).await?;
    if info["select"] == true {
        return select_option(&json!({ "id": id, "locator": locator, "value": value })).await;
    }
    if info["focused"] != true {
        return Err(ApiError::new(
            "ELEMENT_NOT_EDITABLE",
            format!("`{locator}` cannot take keyboard focus"),
        ));
    }
    // Replace the selection with real text input events (fires beforeinput/input like a user).
    if value.is_empty() {
        press(id, "Delete").await?;
    } else {
        cdp::call(id, "Input.insertText", json!({ "text": value })).await?;
    }
    let after = with_element(
        id,
        locator,
        "el.dispatchEvent(new Event('change', { bubbles: true })); return el.isContentEditable ? el.innerText : el.value;",
    )
    .await?;
    Ok(json!({ "filled": locator, "value": after }))
}

async fn type_text(p: &Value) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    let text = p
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::bad_request("`text` is required"))?;
    if let Some(loc) = p.get("locator").and_then(Value::as_str) {
        with_element(id, loc, "el.focus(); return true;").await?;
    }
    for ch in text.chars() {
        if ch == '\n' {
            press(id, "Enter").await?;
        } else {
            cdp::call(
                id,
                "Input.dispatchKeyEvent",
                json!({ "type": "keyDown", "key": ch.to_string(), "text": ch.to_string() }),
            )
            .await?;
            cdp::call(id, "Input.dispatchKeyEvent", json!({ "type": "keyUp", "key": ch.to_string() })).await?;
        }
    }
    let active = cdp::eval(id, &format!("{FIND_JS}; window.__vpPath(document.activeElement)")).await?;
    Ok(json!({ "typed": text.chars().count(), "focused": active }))
}

async fn press_key(p: &Value) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    let key = p
        .get("key")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::bad_request("`key` is required, e.g. \"Enter\", \"Tab\", \"Control+A\""))?;
    let times = p.get("times").and_then(Value::as_u64).unwrap_or(1).clamp(1, 50);
    for _ in 0..times {
        press(id, key).await?;
    }
    if key.eq_ignore_ascii_case("enter") {
        settle(id).await;
    }
    Ok(json!({ "pressed": key, "times": times }))
}

async fn scroll(p: &Value) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    if let Some(loc) = p.get("locator").and_then(Value::as_str) {
        with_element(id, loc, "el.scrollIntoView({ block: 'start', behavior: 'instant' }); return true;").await?;
    } else if let Some(to) = p.get("to").and_then(Value::as_str) {
        let js = match to {
            "top" => "scrollTo(0, 0)",
            "bottom" => "scrollTo(0, document.documentElement.scrollHeight)",
            _ => return Err(ApiError::bad_request("`to` must be \"top\" or \"bottom\"")),
        };
        cdp::eval(id, js).await?;
    } else {
        let dy = p.get("delta_y").and_then(Value::as_f64).unwrap_or(0.0);
        let dx = p.get("delta_x").and_then(Value::as_f64).unwrap_or(0.0);
        if dx == 0.0 && dy == 0.0 {
            return Err(ApiError::bad_request(
                "give `delta_y`/`delta_x` (CSS px), `to` (top|bottom) or `locator`",
            ));
        }
        let info = on_ui(move || engine::info(id)).await?.ok_or_else(|| ApiError::not_found(id))?;
        let (cx, cy) = (info.width as f64 / 2.0, info.height as f64 / 2.0);
        let before = cdp::eval(id, "[scrollX, scrollY]").await?;
        mouse(id, "mouseWheel", cx, cy, json!({ "deltaX": dx, "deltaY": dy })).await?;
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        // Touch-emulated pages may ignore wheel events; fall back to scrolling the document.
        if cdp::eval(id, "[scrollX, scrollY]").await? == before {
            cdp::eval(id, &format!("scrollBy({{ left: {dx}, top: {dy}, behavior: 'instant' }})")).await?;
        }
    }
    // Wait for smooth scrolling to settle.
    let mut last = Value::Null;
    for _ in 0..10 {
        let now = cdp::eval(id, "[scrollX, scrollY]").await?;
        if now == last {
            break;
        }
        last = now;
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let pos = cdp::eval(
        id,
        "({ x: Math.round(scrollX), y: Math.round(scrollY), maxY: Math.max(0, document.documentElement.scrollHeight - innerHeight) })",
    )
    .await?;
    Ok(json!({ "scroll": pos }))
}

async fn select_option(p: &Value) -> ApiResult<Value> {
    let id = arg_u32(p, "id")?;
    let locator = p
        .get("locator")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::bad_request("`locator` is required"))?;
    let value = p
        .get("value")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::bad_request("`value` (option value or label) is required"))?;
    let v = with_element(id, locator, &format!(r#"
        if (el.tagName !== 'SELECT') return {{ notSelect: true }};
        const want = {};
        const opt = [...el.options].find((o) => o.value === want) || [...el.options].find((o) => o.label.trim().toLowerCase() === want.toLowerCase());
        if (!opt) return {{ options: [...el.options].map((o) => o.label.trim()).slice(0, 30) }};
        el.value = opt.value;
        el.dispatchEvent(new Event('input', {{ bubbles: true }}));
        el.dispatchEvent(new Event('change', {{ bubbles: true }}));
        return {{ selected: opt.label.trim(), value: opt.value }};
    "#, js_str(value))).await?;
    if v["notSelect"] == true {
        return Err(ApiError::new(
            "NOT_A_SELECT",
            format!("`{locator}` is not a <select>. For custom dropdowns click it, then click the option."),
        ));
    }
    if let Some(opts) = v.get("options") {
        return Err(ApiError::new("OPTION_NOT_FOUND", format!("No option `{value}`. Options: {opts}")));
    }
    Ok(v)
}
