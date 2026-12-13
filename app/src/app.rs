//! CEF application glue: process flags, the main window and the shell UI browser.

use crate::engine::{self, OPEN_BROWSERS};
use crate::server;
use cef::*;
use std::cell::RefCell;
use std::sync::atomic::Ordering;

wrap_app! {
    pub struct ViewportApp;

    impl App {
        fn on_before_command_line_processing(&self, process_type: Option<&CefString>, command_line: Option<&mut CommandLine>) {
            let Some(cl) = command_line else { return };
            if process_type.is_some_and(|t| !t.to_string().is_empty()) { return; }
            let switch = |k: &str, v: Option<&str>| {
                if cl.has_switch(Some(&CefString::from(k))) != 0 { return; }
                match v {
                    Some(v) => cl.append_switch_with_value(Some(&CefString::from(k)), Some(&CefString::from(v))),
                    None => cl.append_switch(Some(&CefString::from(k))),
                }
            };
            // Trim Chromium services a testing tool never needs (RAM/CPU/network).
            switch("disable-features", Some("Translate,MediaRouter,OptimizationHints,AutofillServerCommunication,InterestFeedContentSuggestions,CalculateNativeWinOcclusion"));
            for s in ["disable-background-networking", "disable-component-update", "disable-sync", "disable-default-apps",
                      "no-first-run", "disable-breakpad", "disable-domain-reliability", "disable-client-side-phishing-detection",
                      "metrics-recording-only", "no-pings", "password-store=basic"] {
                match s.split_once('=') {
                    Some((k, v)) => switch(k, Some(v)),
                    None => switch(s, None),
                }
            }
            #[cfg(target_os = "linux")]
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                switch("ozone-platform", Some("wayland"));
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
            let shell_url = match server::start() {
                Ok(url) => url,
                Err(e) => {
                    eprintln!("viewport: cannot start local server: {e}");
                    quit_message_loop();
                    return;
                }
            };
            let url = CefString::from(shell_url.as_str());
            let mut client = ShellClient::new();
            let mut delegate = engine::ViewportViewDelegate::new();
            let settings = BrowserSettings { background_color: 0xFF0B0C0F, ..Default::default() };
            let shell = browser_view_create(Some(&mut client), Some(&url), Some(&settings), None, None, Some(&mut delegate));
            let mut window_delegate = MainWindowDelegate::new(RefCell::new(shell));
            window_create_top_level(Some(&mut window_delegate));
        }
    }
}

wrap_client! {
    struct ShellClient;
    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(ShellLifeSpan::new()) }
        fn drag_handler(&self) -> Option<DragHandler> { Some(ShellDrag::new()) }
    }
}

wrap_drag_handler! {
    struct ShellDrag;
    impl DragHandler {
        // The window is frameless: the toolbar's `app-region: drag` areas act as its title bar.
        fn on_draggable_regions_changed(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            regions: Option<&[DraggableRegion]>,
        ) {
            engine::set_draggable_regions(regions);
        }
    }
}

wrap_life_span_handler! {
    struct ShellLifeSpan;
    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            OPEN_BROWSERS.fetch_add(1, Ordering::SeqCst);
            if let Some(host) = browser.and_then(|b| b.host()) {
                engine::set_shell_host(host);
            }
        }
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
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
            // External links from the shell UI open in the system browser.
            if let Some(url) = target_url.map(|u| u.to_string()).filter(|u| u.starts_with("https://")) {
                open_external(&url);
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

/// A string for CEF to take ownership of through an out-parameter struct. The binding writes back
/// only raw strings and silently drops ones made with `CefString::from(&str)`.
fn out_string(value: &str) -> CefString {
    let mut raw: sys::_cef_string_utf16_t = unsafe { std::mem::zeroed() };
    unsafe { sys::cef_string_utf8_to_utf16(value.as_ptr().cast(), value.len(), &mut raw) };
    CefString::from(raw)
}

fn open_external(url: &str) {
    #[cfg(target_os = "linux")]
    let cmd = "xdg-open";
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(target_os = "windows")]
    let cmd = "explorer";
    let _ = std::process::Command::new(cmd).arg(url).spawn();
}

wrap_window_delegate! {
    struct MainWindowDelegate {
        shell: RefCell<Option<BrowserView>>,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size { Size { width: 1600, height: 960 } }
        fn minimum_size(&self, _view: Option<&mut View>) -> Size { Size { width: 960, height: 600 } }
    }
    impl PanelDelegate {}
    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            window.set_title(Some(&CefString::from("Viewport")));
            if let Some(mut icon) = image_create() {
                icon.add_png(1.0, Some(include_bytes!("../assets/icons/viewport-64.png")));
                icon.add_png(2.0, Some(include_bytes!("../assets/icons/viewport-128.png")));
                window.set_window_icon(Some(&mut icon));
                let mut app_icon = image_create();
                if let Some(a) = app_icon.as_mut() {
                    a.add_png(1.0, Some(include_bytes!("../assets/icons/viewport-256.png")));
                }
                window.set_window_app_icon(app_icon.as_mut());
            }
            if let Some(shell) = self.shell.borrow().as_ref() {
                window.add_child_view(Some(&mut View::from(shell)));
            }
            engine::set_window(window.clone());
            if let Some(shell) = self.shell.borrow().as_ref() {
                engine::set_shell_view(shell.clone());
            }
            window.show();
            if let Some(shell) = self.shell.borrow().as_ref() {
                shell.request_focus();
            }
        }

        // The binding defaults these to 0, which locks the window to its initial size.
        fn can_resize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_maximize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_minimize(&self, _window: Option<&mut Window>) -> i32 { 1 }

        // Must match the name of viewport.desktop so the dock shows the right icon and groups windows.
        fn linux_window_properties(&self, _window: Option<&mut Window>, properties: Option<&mut LinuxWindowProperties>) -> i32 {
            let Some(p) = properties else { return 0 };
            p.wayland_app_id = out_string("viewport");
            p.wm_class_class = out_string("viewport");
            p.wm_class_name = out_string("viewport");
            1
        }

        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            engine::close_all();
            let shell = self.shell.borrow();
            match shell.as_ref().and_then(|s| s.browser()).and_then(|b| b.host()) {
                Some(host) => host.try_close_browser(),
                None => 1,
            }
        }

        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            self.shell.borrow_mut().take();
        }

        // Every platform draws its own window buttons in the toolbar, styled like the system's.
        fn is_frameless(&self, _window: Option<&mut Window>) -> i32 { 1 }

        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
    }
}
