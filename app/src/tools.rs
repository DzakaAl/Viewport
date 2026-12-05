//! Tools that drive or inspect a page through CDP (screenshots, logs, ...).

use crate::api::arg_u32;
use crate::bridge::{ApiError, ApiResult, on_ui};
use crate::cdp;
use crate::engine;
use serde_json::{Value, json};

pub async fn run(method: &str, p: Value) -> ApiResult<Value> {
    if let Some(r) = crate::automation::run(method, &p).await {
        return r;
    }
    if let Some(r) = crate::inspect::run(method, &p).await {
        return r;
    }
    if let Some(r) = crate::imaging::run(method, &p).await {
        return r;
    }
    match method {
        "get_screenshot" => {
            let id = arg_u32(&p, "id")?;
            screenshot(id, p.get("full_page").and_then(Value::as_bool).unwrap_or(false)).await
        }
        "get_console" => {
            let id = arg_u32(&p, "id")?;
            let level = p.get("level").and_then(Value::as_str).map(str::to_string);
            let entries = on_ui(move || engine::console(id)).await?.ok_or_else(|| ApiError::not_found(id))?;
            let entries: Vec<Value> = entries
                .into_iter()
                .filter(|e| level.as_deref().is_none_or(|l| e["level"] == l))
                .collect();
            Ok(json!({ "count": entries.len(), "entries": entries }))
        }
        "get_network" => {
            let id = arg_u32(&p, "id")?;
            let failed_only = p.get("failed_only").and_then(Value::as_bool).unwrap_or(false);
            let entries = on_ui(move || engine::network(id)).await?.ok_or_else(|| ApiError::not_found(id))?;
            let entries: Vec<Value> = entries.into_iter().filter(|e| !failed_only || e["failed"] == true).collect();
            Ok(json!({ "count": entries.len(), "entries": entries }))
        }
        "save_screenshot" => {
            let id = arg_u32(&p, "id")?;
            let shot = screenshot(id, p.get("full_page").and_then(Value::as_bool).unwrap_or(false)).await?;
            let path = save_png(&shot)?;
            Ok(json!({ "path": path }))
        }
        "debug_shell_screenshot" if cfg!(debug_assertions) => {
            let r = crate::bridge::on_ui_async(std::time::Duration::from_secs(10), |resp| {
                let Some(host) = engine::shell_host() else {
                    resp.send(Err(ApiError::new("NOT_READY", "no shell")));
                    return;
                };
                cdp::send(&host, "Page.captureScreenshot", json!({ "format": "png" }), move |r| {
                    resp.send(r.map_err(|e| ApiError::new("CDP_ERROR", e.to_string())))
                });
            })
            .await??;
            Ok(r)
        }
        "debug_shell_eval" if cfg!(debug_assertions) => {
            let expr = p.get("expression").and_then(Value::as_str).unwrap_or("document.title").to_string();
            let r = crate::bridge::on_ui_async(std::time::Duration::from_secs(10), move |resp| {
                let Some(host) = engine::shell_host() else {
                    resp.send(Err(ApiError::new("NOT_READY", "no shell")));
                    return;
                };
                cdp::send(
                    &host,
                    "Runtime.evaluate",
                    json!({ "expression": expr, "returnByValue": true, "awaitPromise": true }),
                    move |r| resp.send(r.map_err(|e| ApiError::new("CDP_ERROR", e.to_string()))),
                );
            })
            .await??;
            Ok(r)
        }
        "debug_shell_origin" if cfg!(debug_assertions) => {
            let (x, y) = on_ui(engine::shell_origin).await?;
            Ok(json!({ "x": x, "y": y }))
        }
        "debug_cdp" if cfg!(debug_assertions) => {
            let id = arg_u32(&p, "id")?;
            cdp::call(
                id,
                p["method"].as_str().unwrap_or(""),
                p.get("params").cloned().unwrap_or(json!({})),
            )
            .await
        }
        "clear_logs" => {
            let id = arg_u32(&p, "id")?;
            on_ui(move || engine::clear_logs(id)).await?;
            Ok(json!({ "ok": true }))
        }
        _ => Err(ApiError::new("UNKNOWN_METHOD", format!("Unknown method `{method}`"))),
    }
}

/// PNG screenshot at the emulated resolution (CSS size × DPR), base64-encoded.
pub async fn screenshot(id: u32, full_page: bool) -> ApiResult<Value> {
    let info = on_ui(move || engine::info(id)).await?.ok_or_else(|| ApiError::not_found(id))?;
    let mut params = json!({ "format": "png", "fromSurface": true });
    let (mut w, mut h) = (info.width as f64, info.height as f64);
    if full_page {
        let m = cdp::call(id, "Page.getLayoutMetrics", json!({})).await?;
        w = m.pointer("/cssContentSize/width").and_then(Value::as_f64).unwrap_or(w).max(w);
        h = m
            .pointer("/cssContentSize/height")
            .and_then(Value::as_f64)
            .unwrap_or(h)
            .clamp(1.0, 16384.0);
        params["captureBeyondViewport"] = json!(true);
        params["clip"] = json!({ "x": 0, "y": 0, "width": w, "height": h, "scale": 1 });
    }
    let temp = on_ui(move || engine::begin_capture(id)).await?;
    if temp {
        // Give the compositor a couple of frames.
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    }
    let r = cdp::call_timeout(id, "Page.captureScreenshot", params, std::time::Duration::from_secs(15)).await;
    if temp {
        on_ui(move || engine::end_capture(id)).await?;
    }
    let r = r?;
    let data = r["data"].as_str().ok_or_else(|| ApiError::new("CDP_ERROR", "empty screenshot"))?;
    Ok(json!({
        "id": id, "device": info.device.name, "width": (w * info.dpr).round(), "height": (h * info.dpr).round(),
        "cssWidth": w, "cssHeight": h, "dpr": info.dpr, "url": info.url, "mimeType": "image/png", "data": data,
    }))
}

/// Writes a screenshot result to the data dir and returns the path.
pub fn save_png(shot: &Value) -> ApiResult<String> {
    use base64::Engine;
    let data = base64::engine::general_purpose::STANDARD
        .decode(shot["data"].as_str().unwrap_or(""))
        .map_err(|e| ApiError::new("INTERNAL", e.to_string()))?;
    let dir = crate::config::data_dir().join("screenshots");
    std::fs::create_dir_all(&dir).map_err(|e| ApiError::new("IO_ERROR", e.to_string()))?;
    let name: String = shot["device"]
        .as_str()
        .unwrap_or("viewport")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = dir.join(format!("{}-{ts}.png", name.trim_matches('-')));
    std::fs::write(&path, data).map_err(|e| ApiError::new("IO_ERROR", e.to_string()))?;
    Ok(path.to_string_lossy().into_owned())
}
