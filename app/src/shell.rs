//! CEF application: main window, shell UI and viewport browsers (spike).

use crate::cdp;
use cef::*;
use std::cell::RefCell;

#[derive(Clone, Copy)]
pub struct Device {
    pub name: &'static str,
    pub width: i32,
    pub height: i32,
    pub dpr: f64,
    pub mobile: bool,
}

const SPIKE_DEVICES: [Device; 3] = [
    Device { name: "iPhone 15", width: 393, height: 852, dpr: 3.0, mobile: true },
    Device { name: "iPad mini", width: 744, height: 1133, dpr: 2.0, mobile: true },
    Device { name: "Desktop FHD", width: 1920, height: 1080, dpr: 1.0, mobile: false },
];

struct ViewportEntry {
    id: u32,
    device: Device,
    scale: f64,
    url: String,
    view: BrowserView,
    overlay: Option<OverlayController>,
    _observer: Option<Registration>,
}

thread_local! {
    static VIEWPORTS: RefCell<Vec<ViewportEntry>> = const { RefCell::new(Vec::new()) };
}

fn start_url() -> String {
    std::env::var("VIEWPORT_URL").unwrap_or_else(|_| "https://example.com".into())
}

wrap_app! {
    pub struct ViewportApp;

    impl App {
        fn on_before_command_line_processing(&self, _process_type: Option<&CefString>, command_line: Option<&mut CommandLine>) {
            let Some(cl) = command_line else { return };
            for f in ["disable-features=Translate,MediaRouter,OptimizationHints,AutofillServerCommunication",
                      "disable-background-networking", "disable-component-update", "disable-sync",
                      "disable-default-apps", "no-first-run", "disable-breakpad"] {
                match f.split_once('=') {
                    Some((k, v)) => cl.append_switch_with_value(Some(&CefString::from(k)), Some(&CefString::from(v))),
                    None => cl.append_switch(Some(&CefString::from(f))),
                }
            }
            #[cfg(target_os = "linux")]
            if std::env::var_os("WAYLAND_DISPLAY").is_some() && !cl.has_switch(Some(&CefString::from("ozone-platform"))) != 0 {
                cl.append_switch_with_value(Some(&CefString::from("ozone-platform")), Some(&CefString::from("wayland")));
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(ViewportBrowserProcessHandler::new())
        }
    }
}

wrap_browser_process_handler! {
    struct ViewportBrowserProcessHandler;

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            let html = "<html><body style='margin:0;background:#0b0c0f;color:#c9ccd3;font:13px system-ui'>\
                <div style='height:48px;display:flex;align-items:center;padding:0 16px;border-bottom:1px solid #1d2026'>Viewport (spike)</div></body></html>";
            let url = CefString::from(format!("data:text/html,{}", html.replace('#', "%23")).as_str());
            let mut client = ShellClient::new();
            let mut delegate = ShellBrowserViewDelegate::new();
            let shell = browser_view_create(Some(&mut client), Some(&url), Some(&BrowserSettings::default()), None, None, Some(&mut delegate));
            let mut window_delegate = MainWindowDelegate::new(RefCell::new(shell));
            window_create_top_level(Some(&mut window_delegate));
        }
    }
}

wrap_client! {
    struct ShellClient;
    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(ShellLifeSpan::new()) }
    }
}

wrap_life_span_handler! {
    struct ShellLifeSpan;
    impl LifeSpanHandler {
        fn on_before_close(&self, _browser: Option<&mut Browser>) { quit_message_loop(); }
    }
}

wrap_browser_view_delegate! {
    struct ShellBrowserViewDelegate {}
    impl ViewDelegate {}
    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
    }
}

wrap_window_delegate! {
    struct MainWindowDelegate {
        shell: RefCell<Option<BrowserView>>,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size { Size { width: 1600, height: 900 } }
    }
    impl PanelDelegate {}
    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            window.set_title(Some(&CefString::from("Viewport")));
            if let Some(shell) = self.shell.borrow().as_ref() {
                window.add_child_view(Some(&mut View::from(shell)));
            }
            window.show();
            for (i, device) in SPIKE_DEVICES.iter().enumerate() {
                create_viewport(window, i as u32 + 1, *device, start_url());
            }
            layout_viewports();
        }

        fn on_window_bounds_changed(&self, _window: Option<&mut Window>, _new_bounds: Option<&Rect>) {
            layout_viewports();
        }

        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            VIEWPORTS.with(|v| {
                for e in v.borrow_mut().drain(..) {
                    if let Some(host) = e.view.browser().and_then(|b| b.host()) { host.close_browser(1); }
                }
            });
            let shell = self.shell.borrow();
            match shell.as_ref().and_then(|s| s.browser()).and_then(|b| b.host()) {
                Some(host) => host.try_close_browser(),
                None => 1,
            }
        }

        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
    }
}

fn create_viewport(window: &Window, id: u32, device: Device, url: String) {
    let mut ctx = request_context_create_context(Some(&RequestContextSettings::default()), None);
    let mut client = ViewportClient::new(id);
    let mut delegate = ShellBrowserViewDelegate::new();
    let blank = CefString::from("about:blank");
    let Some(view) = browser_view_create(Some(&mut client), Some(&blank), Some(&BrowserSettings::default()), None, ctx.as_mut(), Some(&mut delegate)) else {
        eprintln!("viewport {id}: browser_view_create failed");
        return;
    };
    VIEWPORTS.with(|v| v.borrow_mut().push(ViewportEntry { id, device, scale: 1.0, url, view: view.clone(), overlay: None, _observer: None }));
    let overlay = window.add_overlay_view(Some(&mut View::from(&view)), DockingMode::CUSTOM, 1);
    VIEWPORTS.with(|v| if let Some(e) = v.borrow_mut().iter_mut().find(|e| e.id == id) { e.overlay = overlay; });
}

/// Spike layout: equal columns below a 48px toolbar, each viewport scaled to fit its slot.
fn layout_viewports() {
    VIEWPORTS.with(|v| {
        let mut v = v.borrow_mut();
        let Some(window) = v.first().and_then(|e| e.view.window()) else { return };
        let area = window.bounds();
        let (top, gap) = (48 + 12, 12);
        let n = v.len() as i32;
        let slot_w = (area.width - gap * (n + 1)) / n.max(1);
        let slot_h = area.height - top - gap;
        for (i, e) in v.iter_mut().enumerate() {
            let s = (slot_w as f64 / e.device.width as f64).min(slot_h as f64 / e.device.height as f64).min(1.0);
            e.scale = s;
            let rect = Rect {
                x: gap + i as i32 * (slot_w + gap),
                y: top,
                width: (e.device.width as f64 * s).round() as i32,
                height: (e.device.height as f64 * s).round() as i32,
            };
            if let Some(o) = &e.overlay { o.set_bounds(Some(&rect)); }
            if let Some(host) = e.view.browser().and_then(|b| b.host()) { apply_emulation(&host, &e.device, s); }
        }
    });
}

fn apply_emulation(host: &BrowserHost, d: &Device, scale: f64) {
    cdp::fire(host, "Emulation.setDeviceMetricsOverride", serde_json::json!({
        "width": d.width, "height": d.height, "deviceScaleFactor": d.dpr, "mobile": d.mobile, "scale": scale,
        "screenWidth": d.width, "screenHeight": d.height,
    }));
    cdp::fire(host, "Emulation.setTouchEmulationEnabled", serde_json::json!({ "enabled": d.mobile, "maxTouchPoints": if d.mobile { 5 } else { 0 } }));
}

wrap_client! {
    struct ViewportClient { id: u32 }
    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(ViewportLifeSpan::new(self.id)) }
        fn load_handler(&self) -> Option<LoadHandler> { Some(ViewportLoad::new(self.id)) }
    }
}

wrap_life_span_handler! {
    struct ViewportLifeSpan { id: u32 }
    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(host) = browser.and_then(|b| b.host()) else { return };
            let mut observer = cdp::CdpObserver::new(self.id);
            eprintln!("[viewport {}] after_created", self.id);
            let reg = host.add_dev_tools_message_observer(Some(&mut observer));
            eprintln!("[viewport {}] observer added", self.id);
            let id = self.id;
            VIEWPORTS.with(|v| {
                let mut v = v.borrow_mut();
                let Some(e) = v.iter_mut().find(|e| e.id == id) else { return };
                e._observer = reg;
                apply_emulation(&host, &e.device, e.scale);
                if let Some(frame) = host.browser().and_then(|b| b.main_frame()) {
                    frame.load_url(Some(&CefString::from(e.url.as_str())));
                }
            });
        }
    }
}

wrap_load_handler! {
    struct ViewportLoad { id: u32 }
    impl LoadHandler {
        fn on_loading_state_change(&self, browser: Option<&mut Browser>, is_loading: i32, _can_go_back: i32, _can_go_forward: i32) {
            eprintln!("[viewport {}] loading={is_loading}", self.id);
            if is_loading != 0 { return; }
            let Some(host) = browser.and_then(|b| b.host()) else { return };
            let id = self.id;
            let host2 = host.clone();
            cdp::send(&host, "Runtime.evaluate", serde_json::json!({
                "expression": "JSON.stringify({w: innerWidth, h: innerHeight, dpr: devicePixelRatio, touch: navigator.maxTouchPoints, url: location.href})",
                "returnByValue": true
            }), move |r| match r {
                Ok(v) => {
                    println!("[viewport {id}] {}", v["result"]["value"].as_str().unwrap_or("?"));
                    if let Ok(dir) = std::env::var("VIEWPORT_SPIKE_SHOTS") {
                        cdp::send(&host2, "Page.captureScreenshot", serde_json::json!({"format": "png"}), move |r| {
                            if let Ok(v) = r {
                                use base64::Engine;
                                let data = base64::engine::general_purpose::STANDARD.decode(v["data"].as_str().unwrap_or("")).unwrap_or_default();
                                let _ = std::fs::write(format!("{dir}/viewport-{id}.png"), data);
                            }
                        });
                    }
                }
                Err(e) => println!("[viewport {id}] evaluate error {e}"),
            });
        }
    }
}
