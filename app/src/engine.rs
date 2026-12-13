//! Viewport engine: owns every CEF browser that renders a device viewport.
//! Everything in this module runs on the CEF UI thread.

use crate::cdp;
use crate::devices::{DevicePreset, Orientation};
use crate::events;
use cef::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// When on, scrolling one viewport scrolls the others to the same relative position.
pub static SYNC_SCROLL: AtomicBool = AtomicBool::new(false);

/// Installed in every page: reports scroll as a 0..1 ratio, applies remote scroll without echoing.
const SCROLL_SYNC_JS: &str = r#"(() => {
  if (window.__vpScrollHooked) return; window.__vpScrollHooked = true;
  let pending = false, applying = 0;
  window.__vpApplyScroll = (rx, ry) => {
    const mx = document.documentElement.scrollWidth - innerWidth, my = document.documentElement.scrollHeight - innerHeight;
    applying = Date.now(); scrollTo({ left: Math.max(0, mx) * rx, top: Math.max(0, my) * ry, behavior: 'instant' });
  };
  addEventListener('scroll', () => {
    if (pending || Date.now() - applying < 120 || typeof __vpScroll !== 'function') return;
    pending = true;
    requestAnimationFrame(() => {
      pending = false;
      const mx = document.documentElement.scrollWidth - innerWidth, my = document.documentElement.scrollHeight - innerHeight;
      __vpScroll(JSON.stringify({ x: mx > 0 ? scrollX / mx : 0, y: my > 0 ? scrollY / my : 0 }));
    });
  }, { passive: true });
})()"#;

const LOG_LIMIT: usize = 500;
const NET_LIMIT: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Creating,
    Ready,
    Crashed,
}

pub struct Viewport {
    pub id: u32,
    pub device: DevicePreset,
    pub orientation: Orientation,
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub status: Status,
    pub scale: f64,
    pub visible: bool,
    pub console: VecDeque<Value>,
    pub network: VecDeque<Value>,
    last_auto_recover: u64,
    view: BrowserView,
    overlay: Option<OverlayController>,
    observer: Option<Registration>,
    host: Option<BrowserHost>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewportInfo {
    pub id: u32,
    pub device: DevicePreset,
    pub orientation: Orientation,
    pub width: u32,
    pub height: u32,
    pub dpr: f64,
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub status: Status,
    pub scale: f64,
    pub visible: bool,
    pub console_errors: usize,
    pub console_warnings: usize,
    pub failed_requests: usize,
}

impl Viewport {
    pub fn info(&self) -> ViewportInfo {
        let size = self.device.viewport_for(self.orientation);
        let count = |lvl: &str| self.console.iter().filter(|e| e["level"] == lvl).count();
        ViewportInfo {
            id: self.id,
            device: self.device.clone(),
            orientation: self.orientation,
            width: size.width,
            height: size.height,
            dpr: self.device.dpr,
            url: self.url.clone(),
            title: self.title.clone(),
            loading: self.loading,
            can_go_back: self.can_go_back,
            can_go_forward: self.can_go_forward,
            status: self.status,
            scale: self.scale,
            visible: self.visible,
            console_errors: count("error"),
            console_warnings: count("warning"),
            failed_requests: self.network.iter().filter(|e| e["failed"] == true).count(),
        }
    }
}

#[derive(Default)]
struct Engine {
    window: Option<Window>,
    viewports: Vec<Viewport>,
    next_id: u32,
    overlays_visible: bool,
}

thread_local! {
    static ENGINE: RefCell<Engine> = RefCell::new(Engine { next_id: 1, overlays_visible: true, ..Default::default() });
}

/// Open browsers (shell + viewports). The message loop quits when it reaches zero.
pub static OPEN_BROWSERS: AtomicUsize = AtomicUsize::new(0);

fn with<R>(f: impl FnOnce(&mut Engine) -> R) -> R {
    ENGINE.with(|e| f(&mut e.borrow_mut()))
}

fn with_vp<R>(id: u32, f: impl FnOnce(&mut Viewport) -> R) -> Option<R> {
    with(|e| e.viewports.iter_mut().find(|v| v.id == id).map(f))
}

fn changed(id: u32) {
    if let Some(info) = with_vp(id, |v| v.info()) {
        events::emit("viewport", json!({ "viewport": info }));
    }
}

thread_local! {
    static SHELL: RefCell<Option<(BrowserHost, Option<Registration>)>> = const { RefCell::new(None) };
}

pub fn set_shell_host(host: BrowserHost) {
    let mut observer = cdp::CdpObserver::new(0);
    let reg = host.add_dev_tools_message_observer(Some(&mut observer));
    cdp::fire(&host, "Runtime.enable", json!({}));
    SHELL.with(|s| *s.borrow_mut() = Some((host, reg)));
}

pub fn shell_host() -> Option<BrowserHost> {
    SHELL.with(|s| s.borrow().as_ref().map(|(h, _)| h.clone()))
}

/// Minimize, maximize/restore or close the app window (the toolbar draws its own buttons).
/// Returns whether the window is maximized afterwards.
pub fn window_control(action: &str) -> bool {
    let Some(w) = with(|e| e.window.clone()) else { return false };
    match action {
        "minimize" => w.minimize(),
        "toggle_maximize" => {
            if w.is_maximized() != 0 {
                w.restore()
            } else {
                w.maximize()
            }
        }
        "close" => {
            w.close();
        }
        _ => {}
    }
    w.is_maximized() != 0
}

/// Areas of the shell UI that move the window when dragged.
pub fn set_draggable_regions(regions: Option<&[DraggableRegion]>) {
    if let Some(w) = with(|e| e.window.clone()) {
        w.set_draggable_regions(regions);
    }
}

pub fn set_window(window: Window) {
    with(|e| e.window = Some(window));
}

thread_local! {
    static SHELL_VIEW: RefCell<Option<BrowserView>> = const { RefCell::new(None) };
}

pub fn debug_geometry() -> Value {
    let win = with(|e| e.window.clone());
    let shell = SHELL_VIEW.with(|s| s.borrow().clone());
    let r = |r: Rect| json!([r.x, r.y, r.width, r.height]);
    let ov: Vec<Value> = with(|e| {
        e.viewports
            .iter()
            .filter_map(|v| {
                v.overlay
                    .as_ref()
                    .map(|o| json!({"id": v.id, "bounds": r(o.bounds()), "screen": r(o.bounds_in_screen())}))
            })
            .collect()
    });
    json!({
        "window": win.as_ref().map(|w| r(w.bounds())), "windowScreen": win.as_ref().map(|w| r(w.bounds_in_screen())),
        "client": win.as_ref().map(|w| r(w.client_area_bounds_in_screen())),
        "shellScreen": shell.as_ref().map(|s| r(View::from(s).bounds_in_screen())), "shellBounds": shell.as_ref().map(|s| r(View::from(s).bounds())),
        "overlays": ov,
    })
}

pub fn set_shell_view(view: BrowserView) {
    SHELL_VIEW.with(|s| *s.borrow_mut() = Some(view));
}

/// Where the shell's (0,0) sits in window coordinates. Overlays are positioned in window
/// coordinates while the shell reports DOM coordinates, so window decorations would shift them.
pub fn shell_origin() -> (i32, i32) {
    // Overlays live in window-surface coordinates, which include client-side decorations
    // (title bar, shadow insets on Wayland). The shell starts at the client area.
    let win = with(|e| e.window.clone());
    SHELL_VIEW.with(|s| match (s.borrow().as_ref(), win) {
        (Some(v), Some(w)) => {
            let sv = View::from(v).bounds_in_screen();
            let wb = w.bounds_in_screen();
            (sv.x - wb.x, sv.y - wb.y)
        }
        _ => (0, 0),
    })
}

/// `None` if the viewport doesn't exist, `Some(None)` while its browser is being created.
fn host_entry(id: u32) -> Option<Option<BrowserHost>> {
    with_vp(id, |v| v.host.clone())
}

pub fn host(id: u32) -> Option<BrowserHost> {
    with_vp(id, |v| v.host.clone()).flatten()
}

pub fn list() -> Vec<ViewportInfo> {
    with(|e| e.viewports.iter().map(Viewport::info).collect())
}

pub fn info(id: u32) -> Option<ViewportInfo> {
    with_vp(id, |v| v.info())
}

pub fn ids() -> Vec<u32> {
    with(|e| e.viewports.iter().map(|v| v.id).collect())
}

pub fn count() -> usize {
    with(|e| e.viewports.len())
}

pub fn create(device: DevicePreset, orientation: Orientation, url: String) -> Result<u32, String> {
    let Some(window) = with(|e| e.window.clone()) else {
        return Err("window not ready".into());
    };
    let id = with(|e| {
        let id = e.next_id;
        e.next_id += 1;
        id
    });
    // In-memory request context: cookies/storage/cache isolated per viewport.
    let mut ctx = request_context_create_context(Some(&RequestContextSettings::default()), None);
    let mut client = ViewportClient::new(id);
    let mut delegate = ViewportViewDelegate::new();
    let blank = CefString::from("about:blank");
    let settings = BrowserSettings {
        background_color: 0xFFFFFFFF,
        ..Default::default()
    };
    let Some(view) = browser_view_create(
        Some(&mut client),
        Some(&blank),
        Some(&settings),
        None,
        ctx.as_mut(),
        Some(&mut delegate),
    ) else {
        return Err("browser_view_create failed".into());
    };
    with(|e| {
        e.viewports.push(Viewport {
            id,
            device,
            orientation,
            url,
            title: String::new(),
            loading: true,
            can_go_back: false,
            can_go_forward: false,
            status: Status::Creating,
            scale: 1.0,
            visible: false,
            console: VecDeque::new(),
            network: VecDeque::new(),
            last_auto_recover: 0,
            view: view.clone(),
            overlay: None,
            observer: None,
            host: None,
        })
    });
    // Attaching the view creates the browser (on_after_created fires during this call).
    let overlay = window.add_overlay_view(Some(&mut View::from(&view)), DockingMode::CUSTOM, 1);
    if let Some(o) = &overlay {
        o.set_visible(0);
    }
    with_vp(id, |v| v.overlay = overlay);
    changed(id);
    Ok(id)
}

pub fn remove(id: u32) -> bool {
    let Some(vp) = with(|e| e.viewports.iter().position(|v| v.id == id).map(|i| e.viewports.remove(i))) else {
        return false;
    };
    if let Some(host) = &vp.host {
        host.close_browser(1);
    }
    if let Some(o) = &vp.overlay {
        o.destroy();
    }
    drop(vp);
    events::emit("viewport_removed", json!({ "id": id }));
    true
}

pub fn close_all() {
    for id in ids() {
        remove(id);
    }
}

pub fn set_device(id: u32, device: DevicePreset, orientation: Option<Orientation>) -> bool {
    let Some(needs_reload) = with_vp(id, |v| {
        // Touch support and the user agent are fixed per document, so those changes need a reload.
        let reload = v.device.touch != device.touch || v.device.user_agent != device.user_agent || v.device.mobile != device.mobile;
        v.orientation = orientation.unwrap_or(device.default_orientation);
        v.device = device;
        reload
    }) else {
        return false;
    };
    apply_emulation_then(id, move || {
        if needs_reload {
            reload(id, false);
        }
    });
    changed(id);
    true
}

pub fn set_orientation(id: u32, orientation: Orientation) -> bool {
    let ok = with_vp(id, |v| v.orientation = orientation).is_some();
    if ok {
        apply_emulation(id);
        changed(id);
    }
    ok
}

#[derive(Debug, Clone, Deserialize)]
pub struct Slot {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f64,
    #[serde(default = "yes")]
    pub visible: bool,
}

fn yes() -> bool {
    true
}

/// Positions viewports over the placeholders rendered by the shell UI.
/// Visual scale is applied by the compositor; the CSS viewport never changes.
pub fn apply_layout(slots: Vec<Slot>) {
    let overlays_visible = with(|e| e.overlays_visible);
    let (ox, oy) = shell_origin();
    // Collect work under the borrow, call into CEF afterwards (CEF may re-enter our handlers).
    let mut ops = Vec::new();
    let mut rescale = Vec::new();
    with(|e| {
        for vp in e.viewports.iter_mut() {
            let slot = slots.iter().find(|s| s.id == vp.id);
            let visible = slot.is_some_and(|s| s.visible && s.width > 0 && s.height > 0);
            let rect = slot.filter(|_| visible).map(|s| Rect {
                x: s.x + ox,
                y: s.y + oy,
                width: s.width,
                height: s.height,
            });
            let hidden_changed = visible != vp.visible;
            vp.visible = visible;
            ops.push((vp.overlay.clone(), vp.host.clone(), rect, visible, hidden_changed));
            if let Some(s) = slot {
                let scale = s.scale.clamp(0.05, 4.0);
                if (scale - vp.scale).abs() > 0.0005 {
                    vp.scale = scale;
                    rescale.push(vp.id);
                }
            }
        }
    });
    for (overlay, host, rect, visible, hidden_changed) in ops {
        if let Some(o) = overlay {
            if let Some(r) = rect {
                o.set_bounds(Some(&r));
            }
            o.set_visible((visible && overlays_visible) as i32);
        }
        if hidden_changed && let Some(h) = host {
            h.was_hidden((!visible) as i32);
        }
    }
    for id in rescale {
        apply_emulation(id);
        changed(id);
    }
}

/// Hides every viewport while the shell shows an overlay (menus, dialogs), since
/// native views always paint above the shell's DOM.
pub fn set_overlays_visible(visible: bool) {
    let ops: Vec<_> = with(|e| {
        e.overlays_visible = visible;
        e.viewports.iter().map(|vp| (vp.overlay.clone(), vp.visible)).collect()
    });
    for (o, vp_visible) in ops {
        if let Some(o) = o {
            o.set_visible((visible && vp_visible) as i32);
        }
    }
}

/// Screenshots need compositor frames. A hidden viewport is briefly shown as an 8×8 overlay
/// in the window corner (its CSS viewport and capture size are unaffected) until `end_capture`.
pub fn begin_capture(id: u32) -> bool {
    let Some((visible, overlay, host, window)) = with(|e| {
        let w = e.window.clone();
        let blocked = !e.overlays_visible;
        e.viewports
            .iter()
            .find(|v| v.id == id)
            .map(|v| (v.visible && !blocked, v.overlay.clone(), v.host.clone(), w))
    }) else {
        return false;
    };
    if visible {
        return false;
    }
    if let Some(o) = overlay {
        let b = window.map(|w| w.bounds()).unwrap_or(Rect {
            x: 0,
            y: 0,
            width: 2,
            height: 2,
        });
        // ~8px: smaller widgets stall mobile-emulated pages. The size changes every time so the
        // resize forces a fresh compositor frame for the capture to wait on.
        static FLIP: AtomicUsize = AtomicUsize::new(0);
        let sz = 8 + (FLIP.fetch_add(1, Ordering::Relaxed) % 4) as i32;
        o.set_bounds(Some(&Rect {
            x: b.width - sz,
            y: b.height - sz,
            width: sz,
            height: sz,
        }));
        o.set_visible(1);
    }
    if let Some(h) = host {
        h.was_hidden(0);
    }
    true
}

pub fn end_capture(id: u32) {
    let Some((overlay, host)) = with_vp(id, |v| (v.overlay.clone(), v.host.clone())) else {
        return;
    };
    if let Some(o) = overlay {
        o.set_visible(0);
    }
    if let Some(h) = host {
        h.was_hidden(1);
    }
    // The next layout pass from the shell restores the real bounds.
    crate::events::emit("layout_request", json!({}));
}

pub fn focus(id: u32) -> bool {
    let Some((view, host)) = with_vp(id, |v| (v.view.clone(), v.host.clone())) else {
        return false;
    };
    view.request_focus();
    if let Some(h) = host {
        h.set_focus(1);
    }
    true
}

fn apply_emulation(id: u32) {
    apply_emulation_then(id, || {});
}

/// Applies device emulation; `then` runs on the UI thread after the last command is
/// acknowledged, so a navigation started there sees touch, UA and metrics from the start.
fn apply_emulation_then(id: u32, then: impl FnOnce() + 'static) {
    let Some((host, device, orientation, scale)) = with_vp(id, |v| (v.host.clone(), v.device.clone(), v.orientation, v.scale)) else {
        return;
    };
    let Some(host) = host else { return };
    let size = device.viewport_for(orientation);
    let angle = if orientation == Orientation::Landscape { 90 } else { 0 };
    let kind = if orientation == Orientation::Landscape {
        "landscapePrimary"
    } else {
        "portraitPrimary"
    };
    cdp::fire(
        &host,
        "Emulation.setDeviceMetricsOverride",
        json!({
            "width": size.width, "height": size.height, "deviceScaleFactor": device.dpr, "mobile": device.mobile,
            "scale": scale, "screenWidth": size.width, "screenHeight": size.height,
            "screenOrientation": { "type": kind, "angle": angle },
        }),
    );
    cdp::fire(
        &host,
        "Emulation.setTouchEmulationEnabled",
        if device.touch {
            json!({ "enabled": true, "maxTouchPoints": 5 })
        } else {
            json!({ "enabled": false })
        },
    );
    cdp::fire(
        &host,
        "Emulation.setEmitTouchEventsForMouse",
        json!({ "enabled": device.touch, "configuration": "mobile" }),
    );
    // Empty string clears a previous override when switching to a device without a UA.
    let ua = device.user_agent.clone().unwrap_or_default();
    cdp::send(&host, "Emulation.setUserAgentOverride", json!({ "userAgent": ua }), move |_| then());
}

pub fn navigate(id: u32, url: &str) -> bool {
    let url = normalize_url(url);
    let Some(host) = with_vp(id, |v| {
        v.url = url.clone();
        v.host.clone()
    }) else {
        return false;
    };
    if let Some(f) = host.and_then(|h| h.browser()).and_then(|b| b.main_frame()) {
        f.load_url(Some(&CefString::from(url.as_str())));
    }
    true
}

pub fn reload(id: u32, ignore_cache: bool) -> bool {
    let Some(host) = host_entry(id) else {
        return false;
    };
    if let Some(b) = host.and_then(|h| h.browser()) {
        if ignore_cache { b.reload_ignore_cache() } else { b.reload() }
    }
    true
}

pub fn history(id: u32, action: &str) -> bool {
    let Some(host) = host_entry(id) else {
        return false;
    };
    if let Some(b) = host.and_then(|h| h.browser()) {
        match action {
            "back" => b.go_back(),
            "forward" => b.go_forward(),
            "stop" => b.stop_load(),
            _ => {}
        }
    }
    true
}

pub fn clear_logs(id: u32) {
    with_vp(id, |v| {
        v.console.clear();
        v.network.clear();
    });
    changed(id);
}

pub fn console(id: u32) -> Option<Vec<Value>> {
    with_vp(id, |v| v.console.iter().cloned().collect())
}

pub fn network(id: u32) -> Option<Vec<Value>> {
    with_vp(id, |v| v.network.iter().cloned().collect())
}

/// Accepts `localhost:8000`, `example.com`, full URLs, `file://` and `about:`.
pub fn normalize_url(input: &str) -> String {
    let s = input.trim();
    if s.is_empty() {
        return "about:blank".into();
    }
    if s.contains("://") || s.starts_with("about:") || s.starts_with("data:") {
        return s.to_string();
    }
    let host = s.split(['/', '?', '#']).next().unwrap_or(s);
    let local = host.starts_with("localhost")
        || host.starts_with("127.")
        || host.starts_with("0.0.0.0")
        || host.starts_with('[')
        || host.ends_with(".test")
        || host.ends_with(".local")
        || host
            .split(':')
            .next()
            .is_some_and(|h| h.split('.').count() == 4 && h.split('.').all(|p| p.parse::<u8>().is_ok()));
    format!("{}://{s}", if local { "http" } else { "https" })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn push_limited(buf: &mut VecDeque<Value>, v: Value, limit: usize) {
    if buf.len() >= limit {
        buf.pop_front();
    }
    buf.push_back(v);
}

pub fn on_cdp_event(id: u32, method: &str, p: Value) {
    if method == "Overlay.inspectNodeRequested" {
        let backend = p["backendNodeId"].clone();
        if let Some(h) = host(id) {
            cdp::fire(&h, "Overlay.setInspectMode", json!({ "mode": "none", "highlightConfig": {} }));
        }
        events::emit("node_picked", json!({ "id": id, "backendNodeId": backend }));
        return;
    }
    if method == "Runtime.bindingCalled" && p["name"] == "__vpScroll" {
        if SYNC_SCROLL.load(Ordering::Relaxed)
            && let Ok(pos) = serde_json::from_str::<Value>(p["payload"].as_str().unwrap_or("{}"))
        {
            let others: Vec<BrowserHost> = with(|e| e.viewports.iter().filter(|v| v.id != id).filter_map(|v| v.host.clone()).collect());
            let expr = format!(
                "window.__vpApplyScroll && window.__vpApplyScroll({}, {})",
                pos["x"].as_f64().unwrap_or(0.0),
                pos["y"].as_f64().unwrap_or(0.0)
            );
            for h in others {
                cdp::send(&h, "Runtime.evaluate", json!({ "expression": expr }), |_| {});
            }
        }
        return;
    }
    if id == 0 {
        // Shell UI: surface its errors on stderr (debug aid).
        if method == "Runtime.exceptionThrown" {
            eprintln!(
                "[shell] {}",
                p.pointer("/exceptionDetails/exception/description")
                    .and_then(Value::as_str)
                    .unwrap_or("exception")
            );
        } else if method == "Runtime.consoleAPICalled" && matches!(p["type"].as_str(), Some("error" | "warning")) {
            eprintln!("[shell {}] {}", p["type"].as_str().unwrap_or(""), p["args"]);
        }
        return;
    }
    let mut notify = false;
    with_vp(id, |v| match method {
        "Runtime.consoleAPICalled" => {
            let level = match p["type"].as_str().unwrap_or("log") {
                "error" | "assert" => "error",
                "warning" => "warning",
                "debug" => "debug",
                _ => "info",
            };
            let text = p["args"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|x| {
                            x.get("value")
                                .map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()))
                                .or_else(|| x.get("description").and_then(Value::as_str).map(str::to_string))
                                .unwrap_or_default()
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            let frame = &p["stackTrace"]["callFrames"][0];
            push_limited(
                &mut v.console,
                json!({
                    "level": level, "source": "console", "text": text, "at": now_ms(),
                    "url": frame["url"], "line": frame["lineNumber"],
                }),
                LOG_LIMIT,
            );
            notify = level == "error" || level == "warning";
        }
        "Runtime.exceptionThrown" => {
            let d = &p["exceptionDetails"];
            let text = d
                .pointer("/exception/description")
                .and_then(Value::as_str)
                .or_else(|| d["text"].as_str())
                .unwrap_or("Uncaught exception");
            push_limited(
                &mut v.console,
                json!({
                    "level": "error", "source": "exception", "text": text, "at": now_ms(), "url": d["url"], "line": d["lineNumber"],
                }),
                LOG_LIMIT,
            );
            notify = true;
        }
        "Log.entryAdded" => {
            let e = &p["entry"];
            let level = match e["level"].as_str().unwrap_or("info") {
                "error" => "error",
                "warning" => "warning",
                "verbose" => "debug",
                _ => "info",
            };
            push_limited(
                &mut v.console,
                json!({
                    "level": level, "source": e["source"], "text": e["text"], "at": now_ms(), "url": e["url"], "line": e["lineNumber"],
                }),
                LOG_LIMIT,
            );
            notify = level == "error" || level == "warning";
        }
        "Network.requestWillBeSent" => {
            push_limited(
                &mut v.network,
                json!({
                    "requestId": p["requestId"], "url": p["request"]["url"], "method": p["request"]["method"],
                    "type": p["type"], "startedAt": now_ms(), "status": Value::Null, "failed": false,
                }),
                NET_LIMIT,
            );
        }
        "Network.responseReceived" => {
            if let Some(r) = v.network.iter_mut().rev().find(|r| r["requestId"] == p["requestId"]) {
                let status = p["response"]["status"].as_u64().unwrap_or(0);
                r["status"] = json!(status);
                r["mimeType"] = p["response"]["mimeType"].clone();
                if status >= 400 {
                    r["failed"] = json!(true);
                    notify = true;
                }
            }
        }
        "Network.loadingFinished" => {
            if let Some(r) = v.network.iter_mut().rev().find(|r| r["requestId"] == p["requestId"]) {
                r["encodedBytes"] = p["encodedDataLength"].clone();
                r["durationMs"] = json!(now_ms().saturating_sub(r["startedAt"].as_u64().unwrap_or(0)));
            }
        }
        "Network.loadingFailed" => {
            if let Some(r) = v.network.iter_mut().rev().find(|r| r["requestId"] == p["requestId"]) {
                r["failed"] = json!(true);
                r["error"] = p["errorText"].clone();
                r["canceled"] = p["canceled"].clone();
                notify = p["canceled"] != true;
            }
        }
        _ => {}
    });
    if notify {
        changed(id);
    }
}

// ---------------------------------------------------------------------------
// CEF handlers for viewport browsers
// ---------------------------------------------------------------------------

wrap_browser_view_delegate! {
    pub struct ViewportViewDelegate {}
    impl ViewDelegate {}
    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
    }
}

wrap_client! {
    struct ViewportClient { id: u32 }
    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(ViewportLifeSpan::new(self.id)) }
        fn load_handler(&self) -> Option<LoadHandler> { Some(ViewportLoad::new(self.id)) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(ViewportDisplay::new(self.id)) }
        fn request_handler(&self) -> Option<RequestHandler> { Some(ViewportRequests::new(self.id)) }
        fn permission_handler(&self) -> Option<PermissionHandler> { Some(DenyPermissions::new()) }
    }
}

wrap_life_span_handler! {
    struct ViewportLifeSpan { id: u32 }
    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            OPEN_BROWSERS.fetch_add(1, Ordering::SeqCst);
            let Some(host) = browser.and_then(|b| b.host()) else { return };
            let mut observer = cdp::CdpObserver::new(self.id);
            let reg = host.add_dev_tools_message_observer(Some(&mut observer));
            for domain in ["Runtime.enable", "Log.enable", "Network.enable", "Page.enable"] {
                cdp::fire(&host, domain, json!({}));
            }
            cdp::fire(&host, "Runtime.addBinding", json!({ "name": "__vpScroll" }));
            cdp::fire(&host, "Page.addScriptToEvaluateOnNewDocument", json!({ "source": SCROLL_SYNC_JS }));
            let id = self.id;
            let url = with_vp(id, |v| {
                v.observer = reg;
                v.host = Some(host.clone());
                v.status = Status::Ready;
                v.url.clone()
            });
            let browser = host.browser();
            apply_emulation_then(id, move || {
                if let (Some(url), Some(frame)) = (url, browser.and_then(|b| b.main_frame())) {
                    frame.load_url(Some(&CefString::from(url.as_str())));
                }
            });
            changed(id);
        }

        fn on_before_popup(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: i32,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: i32,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut i32>,
        ) -> i32 {
            // Popups/new tabs open inside the same viewport instead of a stray OS window.
            if let (Some(url), Some(frame)) = (target_url, browser.and_then(|b| b.main_frame())) {
                frame.load_url(Some(url));
            }
            1
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            if OPEN_BROWSERS.fetch_sub(1, Ordering::SeqCst) == 1 {
                quit_message_loop();
            }
        }
    }
}

wrap_load_handler! {
    struct ViewportLoad { id: u32 }
    impl LoadHandler {
        fn on_loading_state_change(&self, _browser: Option<&mut Browser>, is_loading: i32, can_go_back: i32, can_go_forward: i32) {
            let id = self.id;
            with_vp(id, |v| {
                v.loading = is_loading != 0;
                v.can_go_back = can_go_back != 0;
                v.can_go_forward = can_go_forward != 0;
            });
            changed(id);
        }

        fn on_load_error(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, error_code: Errorcode, error_text: Option<&CefString>, failed_url: Option<&CefString>) {
            if frame.is_none_or(|f| f.is_main() == 0) { return; }
            let code = sys::cef_errorcode_t::from(error_code);
            if code == sys::cef_errorcode_t::ERR_ABORTED { return; }
            let text = error_text.map(|t| t.to_string()).unwrap_or_default();
            let url = failed_url.map(|u| u.to_string()).unwrap_or_default();
            with_vp(self.id, |v| push_limited(&mut v.console, json!({
                "level": "error", "source": "navigation", "text": format!("Failed to load {url}: {text}"), "at": now_ms(), "url": url,
            }), LOG_LIMIT));
            changed(self.id);
        }
    }
}

wrap_display_handler! {
    struct ViewportDisplay { id: u32 }
    impl DisplayHandler {
        fn on_address_change(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>) {
            if frame.is_none_or(|f| f.is_main() == 0) { return; }
            let url = url.map(|u| u.to_string()).unwrap_or_default();
            if url == "about:blank" { return; }
            with_vp(self.id, |v| v.url = url);
            changed(self.id);
        }
        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            with_vp(self.id, |v| v.title = title.map(|t| t.to_string()).unwrap_or_default());
            changed(self.id);
        }
    }
}

wrap_request_handler! {
    struct ViewportRequests { id: u32 }
    impl RequestHandler {
        fn on_render_process_terminated(&self, _browser: Option<&mut Browser>, status: TerminationStatus, _error_code: i32, _error_string: Option<&CefString>) {
            let id = self.id;
            let auto = with_vp(id, |v| {
                v.status = Status::Crashed;
                v.loading = false;
                push_limited(&mut v.console, json!({ "level": "error", "source": "renderer", "text": format!("Renderer process terminated ({status:?})"), "at": now_ms() }), LOG_LIMIT);
                // Recover automatically once per minute; repeated crashes wait for the user.
                let now = now_ms();
                let ok = now.saturating_sub(v.last_auto_recover) > 60_000;
                if ok { v.last_auto_recover = now; }
                ok
            }).unwrap_or(false);
            changed(id);
            if auto {
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(800));
                    crate::bridge::post(move || { recover(id); });
                });
            }
        }
    }
}

wrap_permission_handler! {
    struct DenyPermissions {}
    impl PermissionHandler {
        fn on_show_permission_prompt(&self, _browser: Option<&mut Browser>, _prompt_id: u64, _requesting_origin: Option<&CefString>, _requested_permissions: u32, callback: Option<&mut PermissionPromptCallback>) -> i32 {
            // Camera, mic, notifications, geolocation... are denied by default for pages under test.
            if let Some(cb) = callback { cb.cont(PermissionRequestResult::DENY); }
            1
        }
    }
}

/// Marks a crashed viewport ready again and reloads it.
pub fn recover(id: u32) -> bool {
    let Some(host) = with_vp(id, |v| {
        v.status = Status::Ready;
        v.host.clone()
    }) else {
        return false;
    };
    changed(id);
    if let Some(b) = host.and_then(|h| h.browser()) {
        b.reload();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::normalize_url;

    #[test]
    fn urls_are_normalized() {
        assert_eq!(normalize_url("localhost:8000"), "http://localhost:8000");
        assert_eq!(normalize_url("127.0.0.1:3000/x"), "http://127.0.0.1:3000/x");
        assert_eq!(normalize_url("192.168.1.10:8080"), "http://192.168.1.10:8080");
        assert_eq!(normalize_url("example.com"), "https://example.com");
        assert_eq!(normalize_url("myapp.test"), "http://myapp.test");
        assert_eq!(normalize_url("https://a.b/c"), "https://a.b/c");
        assert_eq!(normalize_url("  "), "about:blank");
    }
}
