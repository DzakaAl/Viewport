//! Command dispatcher shared by the shell UI (WebSocket) and MCP/HTTP clients.

use crate::bridge::{ApiError, ApiResult, on_ui};
use crate::cdp;
use crate::devices::{self, DevicePreset, Orientation};
use crate::engine::{self, Slot};
use crate::events;
use serde_json::{Value, json};

pub(crate) fn arg_u32(p: &Value, key: &str) -> ApiResult<u32> {
    p.get(key)
        .and_then(Value::as_u64)
        .map(|v| v as u32)
        .ok_or_else(|| ApiError::bad_request(format!("`{key}` (number) is required")))
}

pub(crate) fn arg_str<'a>(p: &'a Value, key: &str) -> ApiResult<&'a str> {
    p.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::bad_request(format!("`{key}` (string) is required")))
}

fn arg_orientation(p: &Value) -> ApiResult<Option<Orientation>> {
    match p.get("orientation") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => serde_json::from_value(v.clone())
            .map(Some)
            .map_err(|_| ApiError::bad_request("`orientation` must be \"portrait\" or \"landscape\"")),
    }
}

/// Resolves `device_id` (built-in or custom) or an inline `device` object.
pub(crate) fn resolve_device(p: &Value) -> ApiResult<DevicePreset> {
    if let Some(d) = p.get("device").filter(|d| d.is_object()) {
        let d: DevicePreset = serde_json::from_value(d.clone()).map_err(|e| ApiError::bad_request(format!("invalid device: {e}")))?;
        d.validate().map_err(ApiError::bad_request)?;
        return Ok(d);
    }
    let id = p
        .get("device_id")
        .or_else(|| p.get("deviceId"))
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::bad_request("`device_id` or `device` is required"))?;
    devices::find_builtin(id)
        .or_else(|| crate::library::find_custom(id))
        .ok_or_else(|| {
            ApiError::new(
                "DEVICE_NOT_FOUND",
                format!("Unknown device `{id}`. Call list_devices to search presets."),
            )
        })
}

async fn ensure_exists(id: u32) -> ApiResult<()> {
    if on_ui(move || engine::info(id).is_some()).await? {
        Ok(())
    } else {
        Err(ApiError::not_found(id))
    }
}

fn ok() -> Value {
    json!({ "ok": true })
}

pub async fn dispatch(method: &str, p: Value, source: &str) -> ApiResult<Value> {
    let viewport = p.get("id").and_then(Value::as_u64).map(|v| v as u32);
    let tracked = source != "ui" && !method.starts_with("debug_") && !matches!(method, "get_viewports" | "list_devices" | "ping");
    // The MCP layer may serve one tool through another RPC; show the name the agent used.
    let shown = p.get("__tool").and_then(Value::as_str).unwrap_or(method).to_string();
    let viewport = viewport.or_else(|| {
        p.pointer("/ids/0")
            .and_then(Value::as_u64)
            .map(|v| v as u32)
            .filter(|_| p.get("__tool").is_some())
    });
    if tracked {
        events::activity(source, &shown, viewport, "running", describe(&shown, &p));
    }
    let result = run(method, p, source).await;
    if tracked {
        match &result {
            Ok(_) => events::activity(source, &shown, viewport, "done", ""),
            Err(e) => events::activity(source, &shown, viewport, "error", e.message.clone()),
        }
    }
    result
}

fn describe(method: &str, p: &Value) -> String {
    let target = p
        .get("id")
        .or_else(|| p.pointer("/ids/0").filter(|_| p.get("__tool").is_some()))
        .and_then(Value::as_u64)
        .map(|id| format!(" #{id}"))
        .unwrap_or_default();
    let extra = p
        .get("url")
        .or_else(|| p.get("selector"))
        .and_then(Value::as_str)
        .map(|s| format!(" {s}"))
        .unwrap_or_default();
    format!("{method}{target}{extra}")
}

async fn run(method: &str, p: Value, source: &str) -> ApiResult<Value> {
    match method {
        "ping" => Ok(json!({ "app": "viewport", "version": crate::VERSION })),

        // --- viewport management -------------------------------------------------
        "get_viewports" => Ok(json!(on_ui(engine::list).await?)),
        "add_viewport" => {
            let device = resolve_device(&p)?;
            let orientation = arg_orientation(&p)?.unwrap_or(device.default_orientation);
            let url = match p.get("url").and_then(Value::as_str) {
                Some(u) => engine::normalize_url(u),
                None => crate::library::workspace_url(),
            };
            let max = crate::library::max_viewports();
            if on_ui(engine::count).await? >= max {
                return Err(ApiError::new(
                    "LIMIT_REACHED",
                    format!("The workspace limit is {max} viewports. Remove one, or raise the limit in Workspace settings."),
                ));
            }
            crate::library::touch_recent(&device.id);
            let id = on_ui(move || engine::create(device, orientation, url))
                .await?
                .map_err(|e| ApiError::new("CREATE_FAILED", e))?;
            if source != "ui" {
                events::emit("layout_request", json!({}));
            }
            Ok(json!({ "id": id, "viewport": on_ui(move || engine::info(id)).await? }))
        }
        "remove_viewport" => {
            let id = arg_u32(&p, "id")?;
            if !on_ui(move || engine::remove(id)).await? {
                return Err(ApiError::not_found(id));
            }
            Ok(ok())
        }
        "set_device" => {
            let id = arg_u32(&p, "id")?;
            let device = resolve_device(&p)?;
            let o = arg_orientation(&p)?;
            if !on_ui(move || engine::set_device(id, device, o)).await? {
                return Err(ApiError::not_found(id));
            }
            events::emit("layout_request", json!({}));
            Ok(json!(on_ui(move || engine::info(id)).await?))
        }
        "set_orientation" => {
            let id = arg_u32(&p, "id")?;
            let o = arg_orientation(&p)?.ok_or_else(|| ApiError::bad_request("`orientation` is required"))?;
            if !on_ui(move || engine::set_orientation(id, o)).await? {
                return Err(ApiError::not_found(id));
            }
            events::emit("layout_request", json!({}));
            Ok(json!(on_ui(move || engine::info(id)).await?))
        }
        "resize_viewport" => {
            let id = arg_u32(&p, "id")?;
            let width = arg_u32(&p, "width")?;
            let height = arg_u32(&p, "height")?;
            let current = on_ui(move || engine::info(id)).await?.ok_or_else(|| ApiError::not_found(id))?;
            let mut d = current.device.clone();
            d.viewport = devices::Size { width, height };
            if let Some(dpr) = p.get("dpr").and_then(Value::as_f64) {
                d.dpr = dpr;
            }
            if d.category != devices::Category::Custom && !d.id.starts_with("custom-size-") {
                d.id = format!("custom-size-{width}x{height}");
                d.name = if current.device.kind == devices::Kind::Generic {
                    format!("{width} × {height}")
                } else {
                    format!("{} ({width} × {height})", current.device.name)
                };
                d.verification = devices::Verification::Generic;
            }
            d.validate().map_err(ApiError::bad_request)?;
            let o = if width > height {
                Orientation::Landscape
            } else {
                Orientation::Portrait
            };
            on_ui(move || engine::set_device(id, d, Some(o))).await?;
            events::emit("layout_request", json!({}));
            Ok(json!(on_ui(move || engine::info(id)).await?))
        }
        "window_layout" => Ok(json!({ "side": window_buttons_side() })),
        "window_control" => {
            let action = arg_str(&p, "action")?.to_string();
            let maximized = on_ui(move || engine::window_control(&action)).await?;
            Ok(json!({ "maximized": maximized }))
        }
        "maximize_viewport" => {
            let id = p.get("id").and_then(Value::as_u64).map(|v| v as u32);
            if let Some(id) = id {
                ensure_exists(id).await?;
            }
            events::emit("maximize", json!({ "id": id }));
            Ok(ok())
        }
        "focus_viewport" => {
            let id = arg_u32(&p, "id")?;
            if !on_ui(move || engine::focus(id)).await? {
                return Err(ApiError::not_found(id));
            }
            Ok(ok())
        }
        "recover_viewport" => {
            let id = arg_u32(&p, "id")?;
            if !on_ui(move || engine::recover(id)).await? {
                return Err(ApiError::not_found(id));
            }
            Ok(ok())
        }

        // --- shell-only layout ----------------------------------------------------
        "layout" => {
            let slots: Vec<Slot> = serde_json::from_value(p.get("slots").cloned().unwrap_or(json!([])))
                .map_err(|e| ApiError::bad_request(format!("invalid slots: {e}")))?;
            on_ui(move || engine::apply_layout(slots)).await?;
            Ok(ok())
        }
        "set_sync" => {
            if let Some(v) = p.get("scroll").and_then(Value::as_bool) {
                engine::SYNC_SCROLL.store(v, std::sync::atomic::Ordering::Relaxed);
            }
            Ok(ok())
        }
        "set_overlays_visible" => {
            let v = p.get("visible").and_then(Value::as_bool).unwrap_or(true);
            on_ui(move || engine::set_overlays_visible(v)).await?;
            Ok(ok())
        }

        // --- navigation -----------------------------------------------------------
        "navigate" => {
            let id = arg_u32(&p, "id")?;
            let url = arg_str(&p, "url")?.to_string();
            if !on_ui(move || engine::navigate(id, &url)).await? {
                return Err(ApiError::not_found(id));
            }
            if p.get("wait").and_then(Value::as_bool).unwrap_or(source != "ui") {
                wait_for_load(id).await?;
            }
            Ok(json!(on_ui(move || engine::info(id)).await?))
        }
        "navigate_all" => {
            let url = arg_str(&p, "url")?.to_string();
            crate::library::set_workspace_url(&engine::normalize_url(&url));
            events::emit("workspace_url", json!({ "url": engine::normalize_url(&url) }));
            let ids = on_ui(move || {
                let ids = engine::ids();
                for id in &ids {
                    engine::navigate(*id, &url);
                }
                ids
            })
            .await?;
            if p.get("wait").and_then(Value::as_bool).unwrap_or(source != "ui") {
                for id in &ids {
                    let _ = wait_for_load(*id).await;
                }
            }
            Ok(json!(on_ui(engine::list).await?))
        }
        "reload_viewport" => {
            let id = arg_u32(&p, "id")?;
            let hard = p.get("ignore_cache").and_then(Value::as_bool).unwrap_or(false);
            if !on_ui(move || engine::reload(id, hard)).await? {
                return Err(ApiError::not_found(id));
            }
            if source != "ui" {
                wait_for_load(id).await?;
            }
            Ok(ok())
        }
        "reload_all" => {
            let hard = p.get("ignore_cache").and_then(Value::as_bool).unwrap_or(false);
            let ids = on_ui(move || {
                let ids = engine::ids();
                for id in &ids {
                    engine::reload(*id, hard);
                }
                ids
            })
            .await?;
            if source != "ui" {
                for id in ids {
                    let _ = wait_for_load(id).await;
                }
            }
            Ok(ok())
        }
        "go_back" | "go_forward" | "stop_loading" => {
            let action = match method {
                "go_back" => "back",
                "go_forward" => "forward",
                _ => "stop",
            };
            let ids: Vec<u32> = match p.get("id").and_then(Value::as_u64) {
                Some(id) => vec![id as u32],
                None if p.get("all").and_then(Value::as_bool) == Some(true) => on_ui(engine::ids).await?,
                None => return Err(ApiError::bad_request("`id` or `all: true` is required")),
            };
            for id in ids {
                if !on_ui(move || engine::history(id, action)).await? {
                    return Err(ApiError::not_found(id));
                }
            }
            Ok(ok())
        }

        // --- devices / library -----------------------------------------------------
        "list_devices" => Ok(crate::library::search(&p)),
        "get_settings" => Ok(crate::library::settings()),
        "open_external" if source == "ui" => {
            let url = arg_str(&p, "url")?;
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err(ApiError::bad_request("only http(s) URLs can be opened in the system browser"));
            }
            #[cfg(target_os = "linux")]
            let cmd = "xdg-open";
            #[cfg(target_os = "macos")]
            let cmd = "open";
            #[cfg(target_os = "windows")]
            let cmd = "explorer";
            std::process::Command::new(cmd)
                .arg(url)
                .spawn()
                .map_err(|e| ApiError::new("IO_ERROR", e.to_string()))?;
            Ok(ok())
        }
        "set_settings" => crate::library::set_settings(&p),
        "open_folder" if source == "ui" => crate::library::open_folder(p.get("which").and_then(Value::as_str).unwrap_or("")),
        m if m.starts_with("library_") => crate::library::handle(m, &p),

        // --- everything that talks CDP --------------------------------------------
        "run_responsive_test" => {
            let mut p = p;
            if let Some(o) = p.as_object_mut() {
                o.insert("__source".into(), json!(source));
            }
            crate::tools::run(method, p).await
        }
        _ => crate::tools::run(method, p).await,
    }
}

/// Waits until the viewport finished loading (or 20s).
pub async fn wait_for_load(id: u32) -> ApiResult<()> {
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let info = on_ui(move || engine::info(id)).await?.ok_or_else(|| ApiError::not_found(id))?;
        if !info.loading && info.status != engine::Status::Creating {
            // Let late layout (fonts, images) settle a little.
            let _ = cdp::eval(
                id,
                "new Promise(r => requestAnimationFrame(() => requestAnimationFrame(() => r(true))))",
            )
            .await;
            return Ok(());
        }
        if tokio::time::Instant::now() > deadline {
            return Err(ApiError::new("TIMEOUT", format!("Viewport {id} is still loading after 20s")));
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

/// Which side of the header holds the window buttons, following the user's desktop setting:
/// macOS puts them on the left, Windows on the right, and GNOME-based Linux reads `button-layout`.
fn window_buttons_side() -> &'static str {
    if cfg!(target_os = "macos") {
        return "left";
    }
    if cfg!(target_os = "linux") {
        let out = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.wm.preferences", "button-layout"])
            .output();
        if let Ok(o) = out {
            let layout = String::from_utf8_lossy(&o.stdout);
            // "close,minimize,maximize:appmenu" -> buttons before the colon, i.e. on the left.
            if let Some((left, _)) = layout.trim().trim_matches('\'').split_once(':')
                && left.contains("close")
            {
                return "left";
            }
        }
    }
    "right"
}
