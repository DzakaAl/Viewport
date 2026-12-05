//! Viewport: multi-device responsive testing on real Chromium (CEF).

mod cdp;
mod shell;

use cef::*;

fn main() {
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);

    let args = cef::args::Args::new();
    let Some(cmd_line) = args.as_cmd_line() else {
        eprintln!("viewport: failed to parse command line");
        std::process::exit(1);
    };
    let is_browser_process = cmd_line.has_switch(Some(&CefString::from("type"))) != 1;

    let mut app = shell::ViewportApp::new();
    let ret = execute_process(Some(args.as_main_args()), Some(&mut app), std::ptr::null_mut());
    if !is_browser_process {
        std::process::exit(ret.max(0));
    }

    let cache_root = std::env::temp_dir().join(format!("viewport-{}", std::process::id()));
    let settings = Settings {
        no_sandbox: 1,
        root_cache_path: CefString::from(cache_root.to_string_lossy().as_ref()),
        log_severity: LogSeverity::WARNING,
        ..Default::default()
    };
    if initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), std::ptr::null_mut()) != 1 {
        eprintln!("viewport: CEF initialize failed");
        std::process::exit(1);
    }
    run_message_loop();
    shutdown();
    let _ = std::fs::remove_dir_all(cache_root);
}
