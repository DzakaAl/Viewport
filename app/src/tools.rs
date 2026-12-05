//! Tools that drive or inspect a page through CDP (screenshots, logs, ...).

use crate::api::arg_u32;
use crate::bridge::{ApiError, ApiResult, on_ui};
use crate::cdp;
use crate::engine;
use serde_json::{Value, json};

pub async fn run(method: &str, p: Value) -> ApiResult<Value> {
    match method {
        "get_screenshot" => {
            let id = arg_u32(&p, "id")?;
            screenshot(id, p.get("full_page").and_then(Value::as_bool).unwrap_or(false)).await
        }
        "get_console" => {
            let id = arg_u32(&p, "id")?;
            let level = p.get("level").and_then(Value::as_str).map(str::to_string);
            let entries = on_ui(move || engine::console(id)).await?.ok_or_else(|| ApiError::not_found(id))?;
            let entries: Vec<Value> = entries.into_iter().filter(|e| level.as_deref().is_none_or(|l| e["level"] == l)).collect();
            Ok(json!({ "count": entries.len(), "entries": entries }))
        }
        "get_network" => {
            let id = arg_u32(&p, "id")?;
            let failed_only = p.get("failed_only").and_then(Value::as_bool).unwrap_or(false);
            let entries = on_ui(move || engine::network(id)).await?.ok_or_else(|| ApiError::not_found(id))?;
            let entries: Vec<Value> = entries.into_iter().filter(|e| !failed_only || e["failed"] == true).collect();
            Ok(json!({ "count": entries.len(), "entries": entries }))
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
        h = m.pointer("/cssContentSize/height").and_then(Value::as_f64).unwrap_or(h).clamp(1.0, 16384.0);
        params["captureBeyondViewport"] = json!(true);
        params["clip"] = json!({ "x": 0, "y": 0, "width": w, "height": h, "scale": 1 });
    }
    let r = cdp::call(id, "Page.captureScreenshot", params).await?;
    let data = r["data"].as_str().ok_or_else(|| ApiError::new("CDP_ERROR", "empty screenshot"))?;
    Ok(json!({
        "id": id, "device": info.device.name, "width": (w * info.dpr).round(), "height": (h * info.dpr).round(),
        "cssWidth": w, "cssHeight": h, "dpr": info.dpr, "url": info.url, "mimeType": "image/png", "data": data,
    }))
}
