//! Viewport: multi-device responsive testing on real Chromium (CEF),
//! controllable by AI coding agents over MCP.

#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod api;
mod app;
mod automation;
mod bridge;
mod cdp;
mod config;
mod devices;
mod engine;
mod events;
mod imaging;
mod inspect;
mod library;
#[cfg(target_os = "macos")]
mod macos;
mod mcp;
mod monitor;
mod server;
mod tools;

use cef::*;

/// Release builds get `VIEWPORT_VERSION` from CI (e.g. 0.1.42).
pub const VERSION: &str = match option_env!("VIEWPORT_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("mcp") => mcp::main(),
        Some("--version" | "-V") => {
            println!("viewport {}", crate::VERSION);
            return;
        }
        Some("--help" | "-h") => {
            println!(
                "viewport {}\n\nUsage:\n  viewport          Open the app\n  viewport mcp      Run the MCP server on stdio (the app must be open)\n  viewport --version",
                crate::VERSION
            );
            return;
        }
        _ => {}
    }
    // macOS: CEF lives in the app bundle's framework and must be loaded before any CEF call.
    #[cfg(target_os = "macos")]
    let _cef_framework = {
        let helper = std::env::args().any(|a| a.starts_with("--type="));
        let loader = cef::library_loader::LibraryLoader::new(&std::env::current_exe().expect("exe path"), helper);
        if !loader.load() {
            eprintln!("viewport: cannot load the Chromium Embedded Framework from the app bundle");
            std::process::exit(1);
        }
        loader
    };
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    #[cfg(target_os = "macos")]
    macos::init_application();

    let args = cef::args::Args::new();
    let Some(cmd_line) = args.as_cmd_line() else {
        eprintln!("viewport: failed to parse command line");
        std::process::exit(1);
    };
    let is_browser_process = cmd_line.has_switch(Some(&CefString::from("type"))) != 1;

    let mut app = app::ViewportApp::new();
    let ret = execute_process(Some(args.as_main_args()), Some(&mut app), std::ptr::null_mut());
    if !is_browser_process {
        std::process::exit(ret.max(0));
    }

    let cache_root = config::data_dir().join("cef");
    let _ = std::fs::create_dir_all(&cache_root);
    let settings = Settings {
        no_sandbox: 1,
        root_cache_path: CefString::from(cache_root.to_string_lossy().as_ref()),
        log_severity: if cfg!(debug_assertions) {
            LogSeverity::WARNING
        } else {
            LogSeverity::ERROR
        },
        persist_session_cookies: 0,
        ..Default::default()
    };
    if initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), std::ptr::null_mut()) != 1 {
        eprintln!("viewport: CEF failed to initialize (is another instance running?)");
        std::process::exit(1);
    }
    run_message_loop();
    shutdown();
    config::remove_control(std::process::id());
}
