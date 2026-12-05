//! App-wide event bus: UI-thread and async code publish, WebSocket clients subscribe.

use serde_json::{Value, json};
use std::sync::OnceLock;
use tokio::sync::broadcast;

fn bus() -> &'static broadcast::Sender<String> {
    static BUS: OnceLock<broadcast::Sender<String>> = OnceLock::new();
    BUS.get_or_init(|| broadcast::channel(512).0)
}

pub fn receivers() -> usize {
    bus().receiver_count()
}

pub fn subscribe() -> broadcast::Receiver<String> {
    bus().subscribe()
}

/// Publishes `{ "type": kind, ...data }`. Cheap no-op when nobody listens.
pub fn emit(kind: &str, data: Value) {
    let mut msg = json!({ "type": kind });
    if let (Some(m), Value::Object(d)) = (msg.as_object_mut(), data) {
        m.extend(d);
    }
    let _ = bus().send(msg.to_string());
}

/// Records real AI/automation activity shown in the AI Activity panel.
pub fn activity(source: &str, tool: &str, viewport: Option<u32>, status: &str, message: impl Into<String>) {
    emit(
        "activity",
        json!({
            "source": source, "tool": tool, "viewport": viewport, "status": status,
            "message": message.into(),
            "at": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
        }),
    );
}
