//! Chrome DevTools Protocol over `BrowserHost::send_dev_tools_message` (no debugging port).

use crate::bridge::{self, ApiError, ApiResult};
use crate::engine;
use cef::*;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

type Callback = Box<dyn FnOnce(Result<Value, Value>)>;

thread_local! {
    static NEXT_ID: Cell<i32> = const { Cell::new(1) };
    static PENDING: RefCell<HashMap<i32, Callback>> = RefCell::new(HashMap::new());
}

/// Sends a CDP command. UI thread only; `cb` runs on the UI thread.
pub fn send(host: &BrowserHost, method: &str, params: Value, cb: impl FnOnce(Result<Value, Value>) + 'static) {
    let id = NEXT_ID.with(|n| {
        let id = n.get();
        n.set(if id >= i32::MAX - 1 { 1 } else { id + 1 });
        id
    });
    PENDING.with(|p| p.borrow_mut().insert(id, Box::new(cb)));
    let msg = json!({ "id": id, "method": method, "params": params }).to_string();
    if host.send_dev_tools_message(Some(msg.as_bytes())) == 0
        && let Some(cb) = PENDING.with(|p| p.borrow_mut().remove(&id))
    {
        cb(Err(json!({ "message": "send_dev_tools_message failed" })));
    }
}

/// Fire-and-forget CDP command (UI thread only).
pub fn fire(host: &BrowserHost, method: &str, params: Value) {
    let m = method.to_string();
    send(host, method, params, move |r| {
        if let Err(e) = r {
            eprintln!("cdp {m} failed: {e}");
        }
    });
}

/// Async CDP call against a viewport, from any thread.
pub async fn call(viewport: u32, method: &str, params: Value) -> ApiResult<Value> {
    call_timeout(viewport, method, params, Duration::from_secs(30)).await
}

pub async fn call_timeout(viewport: u32, method: &str, params: Value, timeout: Duration) -> ApiResult<Value> {
    let method = method.to_string();
    let m2 = method.clone();
    bridge::on_ui_async(timeout, move |resp| {
        let Some(host) = engine::host(viewport) else {
            resp.send(Err(ApiError::not_found(viewport)));
            return;
        };
        send(&host, &method, params, move |r| {
            resp.send(r.map_err(|e| {
                let msg = e.get("message").and_then(Value::as_str).unwrap_or("CDP error").to_string();
                ApiError::new("CDP_ERROR", format!("{m2}: {msg}"))
            }))
        });
    })
    .await?
}

/// Evaluates JS in the page and returns the JSON value (awaits promises).
pub async fn eval(viewport: u32, expression: &str) -> ApiResult<Value> {
    let r = call(
        viewport,
        "Runtime.evaluate",
        json!({
            "expression": expression, "returnByValue": true, "awaitPromise": true, "userGesture": true,
        }),
    )
    .await?;
    if let Some(ex) = r.get("exceptionDetails") {
        let msg = ex
            .pointer("/exception/description")
            .and_then(Value::as_str)
            .or_else(|| ex.get("text").and_then(Value::as_str))
            .unwrap_or("evaluation failed");
        return Err(ApiError::new("SCRIPT_ERROR", msg.lines().next().unwrap_or(msg).to_string()));
    }
    Ok(r.pointer("/result/value").cloned().unwrap_or(Value::Null))
}

wrap_dev_tools_message_observer! {
    pub struct CdpObserver {
        viewport_id: u32,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(&self, _browser: Option<&mut Browser>, message_id: i32, success: i32, result: Option<&[u8]>) {
            let Some(cb) = PENDING.with(|p| p.borrow_mut().remove(&message_id)) else { return };
            let value: Value = result.and_then(|r| serde_json::from_slice(r).ok()).unwrap_or(Value::Null);
            cb(if success != 0 { Ok(value) } else { Err(value) });
        }

        fn on_dev_tools_event(&self, _browser: Option<&mut Browser>, method: Option<&CefString>, params: Option<&[u8]>) {
            let Some(method) = method.map(|m| m.to_string()) else { return };
            let params: Value = params.and_then(|p| serde_json::from_slice(p).ok()).unwrap_or(Value::Null);
            engine::on_cdp_event(self.viewport_id, &method, params);
        }
    }
}
