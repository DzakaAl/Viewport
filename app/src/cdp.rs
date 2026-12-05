//! Minimal CDP plumbing over `BrowserHost::send_dev_tools_message` (no debugging port).

use cef::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

type Callback = Box<dyn FnOnce(Result<serde_json::Value, serde_json::Value>)>;

thread_local! {
    static NEXT_ID: Cell<i32> = const { Cell::new(1) };
    static PENDING: RefCell<HashMap<i32, Callback>> = RefCell::new(HashMap::new());
}

/// Sends a CDP command. Must run on the CEF UI thread; `cb` also runs there.
pub fn send(host: &BrowserHost, method: &str, params: serde_json::Value, cb: impl FnOnce(Result<serde_json::Value, serde_json::Value>) + 'static) {
    let id = NEXT_ID.with(|n| {
        let id = n.get();
        n.set(id.wrapping_add(1).max(1));
        id
    });
    PENDING.with(|p| p.borrow_mut().insert(id, Box::new(cb)));
    let msg = serde_json::json!({ "id": id, "method": method, "params": params }).to_string();
    if host.send_dev_tools_message(Some(msg.as_bytes())) == 0 {
        if let Some(cb) = PENDING.with(|p| p.borrow_mut().remove(&id)) {
            cb(Err(serde_json::json!({ "message": "send_dev_tools_message failed" })));
        }
    }
}

pub fn fire(host: &BrowserHost, method: &str, params: serde_json::Value) {
    send(host, method, params, |_| {});
}

wrap_dev_tools_message_observer! {
    pub struct CdpObserver {
        viewport_id: u32,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(&self, _browser: Option<&mut Browser>, message_id: i32, success: i32, result: Option<&[u8]>) {
            let Some(cb) = PENDING.with(|p| p.borrow_mut().remove(&message_id)) else { return };
            let value: serde_json::Value = result.and_then(|r| serde_json::from_slice(r).ok()).unwrap_or(serde_json::Value::Null);
            cb(if success != 0 { Ok(value) } else { Err(value) });
        }

        fn on_dev_tools_event(&self, _browser: Option<&mut Browser>, method: Option<&CefString>, _params: Option<&[u8]>) {
            let _ = (self.viewport_id, method);
        }
    }
}
