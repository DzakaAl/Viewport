//! Device library state persisted as JSON: custom devices, favorites, recents, workspace URL.

use crate::bridge::{ApiError, ApiResult};
use crate::config;
use crate::devices::{self, Category, DevicePreset, Verification};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Mutex, OnceLock};

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LibraryState {
    custom: Vec<DevicePreset>,
    favorites: Vec<String>,
    recent: Vec<String>,
    workspace_url: Option<String>,
    max_viewports: Option<usize>,
}

const FILE: &str = "library.json";

fn state() -> &'static Mutex<LibraryState> {
    static S: OnceLock<Mutex<LibraryState>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(config::load_json(FILE).unwrap_or_default()))
}

fn save(s: &LibraryState) {
    if let Err(e) = config::save_json(FILE, s) {
        eprintln!("viewport: cannot save library: {e}");
    }
}

fn update<R>(f: impl FnOnce(&mut LibraryState) -> R) -> R {
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    let r = f(&mut s);
    save(&s);
    r
}

pub fn find_custom(id: &str) -> Option<DevicePreset> {
    state().lock().ok()?.custom.iter().find(|d| d.id == id).cloned()
}

pub fn workspace_url() -> String {
    state()
        .lock()
        .ok()
        .and_then(|s| s.workspace_url.clone())
        .filter(|u| u != "about:blank")
        .unwrap_or_else(crate::server::start_page_url)
}

pub fn set_workspace_url(url: &str) {
    update(|s| s.workspace_url = Some(url.to_string()));
}

pub const DEFAULT_MAX_VIEWPORTS: usize = 8;
pub const HARD_MAX_VIEWPORTS: usize = 24;

pub fn max_viewports() -> usize {
    state().lock().ok().and_then(|s| s.max_viewports).unwrap_or(DEFAULT_MAX_VIEWPORTS)
}

fn chromium_version() -> String {
    let raw = cef::sys::CEF_VERSION;
    let s = String::from_utf8_lossy(&raw[..raw.len().saturating_sub(1)]).to_string();
    s.split("chromium-").nth(1).unwrap_or(&s).to_string()
}

/// App settings plus paths the UI needs to show (MCP command, screenshot folder).
pub fn settings() -> Value {
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "viewport".into());
    json!({
        "maxViewports": max_viewports(), "hardMaxViewports": HARD_MAX_VIEWPORTS,
        "version": crate::VERSION, "chromium": chromium_version(), "exe": exe,
        "mcpCommand": format!("claude mcp add viewport -- {} mcp", if exe.contains(' ') { format!("\"{exe}\"") } else { exe.clone() }),
        "dataDir": config::data_dir(), "screenshotsDir": config::data_dir().join("screenshots"), "configDir": config::config_dir(),
    })
}

pub fn set_settings(p: &Value) -> Result<Value, ApiError> {
    if let Some(n) = p.get("maxViewports").and_then(Value::as_u64) {
        if !(1..=HARD_MAX_VIEWPORTS as u64).contains(&n) {
            return Err(ApiError::bad_request(format!(
                "maxViewports must be between 1 and {HARD_MAX_VIEWPORTS}"
            )));
        }
        update(|s| s.max_viewports = Some(n as usize));
    }
    Ok(settings())
}

/// Opens one of Viewport's own folders in the system file manager (never arbitrary paths).
pub fn open_folder(which: &str) -> Result<Value, ApiError> {
    let dir = match which {
        "screenshots" => config::data_dir().join("screenshots"),
        "baselines" => config::data_dir().join("baselines"),
        "data" => config::data_dir(),
        _ => {
            return Err(ApiError::bad_request("`which` must be screenshots, baselines or data"));
        }
    };
    std::fs::create_dir_all(&dir).map_err(|e| ApiError::new("IO_ERROR", e.to_string()))?;
    #[cfg(target_os = "linux")]
    let cmd = "xdg-open";
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(target_os = "windows")]
    let cmd = "explorer";
    std::process::Command::new(cmd)
        .arg(&dir)
        .spawn()
        .map_err(|e| ApiError::new("IO_ERROR", e.to_string()))?;
    Ok(json!({ "opened": dir }))
}

pub fn touch_recent(id: &str) {
    update(|s| {
        s.recent.retain(|r| r != id);
        s.recent.insert(0, id.to_string());
        s.recent.truncate(24);
    });
}

fn all_devices() -> Vec<DevicePreset> {
    let custom = state().lock().map(|s| s.custom.clone()).unwrap_or_default();
    custom.into_iter().chain(devices::builtin().iter().cloned()).collect()
}

/// Searches presets: `query` (name, manufacturer, "390x844"), `category`, `limit`.
pub fn search(p: &Value) -> Value {
    let q = p.get("query").and_then(Value::as_str).unwrap_or("").to_lowercase();
    let cat = p.get("category").and_then(Value::as_str);
    let limit = p.get("limit").and_then(Value::as_u64).unwrap_or(50) as usize;
    let tokens: Vec<&str> = q.split_whitespace().collect();
    let list: Vec<Value> = all_devices()
        .into_iter()
        .filter(|d| {
            let cat_ok = cat.is_none_or(|c| {
                serde_json::to_value(d.category)
                    .ok()
                    .and_then(|v| v.as_str().map(|s| s == c))
                    .unwrap_or(false)
            });
            let hay = format!(
                "{} {} {}x{} {}×{} {:?}",
                d.name,
                d.manufacturer.as_deref().unwrap_or(""),
                d.viewport.width,
                d.viewport.height,
                d.viewport.width,
                d.viewport.height,
                d.category
            )
            .to_lowercase();
            cat_ok && tokens.iter().all(|t| hay.contains(t))
        })
        .take(limit)
        .map(|d| {
            json!({
                "id": d.id, "name": d.name, "manufacturer": d.manufacturer, "category": d.category,
                "width": d.viewport.width, "height": d.viewport.height, "dpr": d.dpr, "mobile": d.mobile, "verification": d.verification,
            })
        })
        .collect();
    json!({ "count": list.len(), "devices": list })
}

pub fn handle(method: &str, p: &Value) -> ApiResult<Value> {
    match method {
        "library_get" => {
            let s = state().lock().map_err(|_| ApiError::new("INTERNAL", "library lock poisoned"))?;
            Ok(json!({
                "builtin": devices::builtin(), "custom": s.custom, "favorites": s.favorites, "recent": s.recent,
                "workspaceUrl": s.workspace_url,
            }))
        }
        "library_toggle_favorite" => {
            let id = p
                .get("device_id")
                .and_then(Value::as_str)
                .ok_or_else(|| ApiError::bad_request("`device_id` is required"))?
                .to_string();
            Ok(json!({ "favorites": update(|s| {
                if s.favorites.contains(&id) { s.favorites.retain(|f| f != &id) } else { s.favorites.push(id) }
                s.favorites.clone()
            }) }))
        }
        "library_save_custom" => {
            let mut d: DevicePreset = serde_json::from_value(p.get("device").cloned().unwrap_or(Value::Null))
                .map_err(|e| ApiError::bad_request(format!("invalid device: {e}")))?;
            d.category = if d.category == Category::Custom {
                Category::Custom
            } else {
                d.category
            };
            if !d.id.starts_with("custom-") {
                d.id = format!("custom-{}", slug(&d.name));
            }
            d.verification = Verification::Generic;
            d.validate().map_err(ApiError::bad_request)?;
            let saved = d.clone();
            update(|s| match s.custom.iter_mut().find(|c| c.id == d.id) {
                Some(c) => *c = d,
                None => s.custom.push(d),
            });
            Ok(json!(saved))
        }
        "library_delete_custom" => {
            let id = p
                .get("device_id")
                .and_then(Value::as_str)
                .ok_or_else(|| ApiError::bad_request("`device_id` is required"))?
                .to_string();
            update(|s| {
                s.custom.retain(|c| c.id != id);
                s.favorites.retain(|f| f != &id);
            });
            Ok(json!({ "ok": true }))
        }
        "library_import" => {
            let list: Vec<DevicePreset> = serde_json::from_value(p.get("devices").cloned().unwrap_or(Value::Null))
                .map_err(|e| ApiError::bad_request(format!("expected an array of devices: {e}")))?;
            let mut imported = 0;
            let mut errors = Vec::new();
            update(|s| {
                for mut d in list {
                    if !d.id.starts_with("custom-") {
                        d.id = format!("custom-{}", slug(&d.name));
                    }
                    d.verification = Verification::Generic;
                    match d.validate() {
                        Ok(()) => {
                            s.custom.retain(|c| c.id != d.id);
                            s.custom.push(d);
                            imported += 1;
                        }
                        Err(e) => errors.push(format!("{}: {e}", d.name)),
                    }
                }
            });
            Ok(json!({ "imported": imported, "errors": errors }))
        }
        "library_export" => Ok(json!(state().lock().map(|s| s.custom.clone()).unwrap_or_default())),
        _ => Err(ApiError::new("UNKNOWN_METHOD", format!("Unknown method `{method}`"))),
    }
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c)
        } else if !out.ends_with('-') {
            out.push('-')
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        format!("device-{}", rand::random::<u32>())
    } else {
        out
    }
}
