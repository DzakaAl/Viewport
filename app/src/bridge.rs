//! Hops work from any thread (tokio) onto the CEF UI thread and back.
//!
//! CEF objects are not `Send`, so they live only on the UI thread. Async code
//! calls [`on_ui`] with a closure; the closure runs on the UI thread and its
//! result comes back through a oneshot channel.

use cef::*;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

type Job = Box<dyn FnOnce() + Send>;

static QUEUE: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());

wrap_task! {
    struct DrainQueue {}

    impl Task {
        fn execute(&self) {
            loop {
                let job = QUEUE.lock().ok().and_then(|mut q| q.pop_front());
                match job {
                    Some(job) => job(),
                    None => break,
                }
            }
        }
    }
}

/// Queues `job` to run on the CEF UI thread (fire-and-forget).
pub fn post(job: impl FnOnce() + Send + 'static) {
    if let Ok(mut q) = QUEUE.lock() {
        q.push_back(Box::new(job));
    }
    let mut task = DrainQueue::new();
    post_task(ThreadId::UI, Some(&mut task));
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ApiError {
    pub code: &'static str,
    pub message: String,
}

impl ApiError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    pub fn not_found(id: u32) -> Self {
        Self::new(
            "VIEWPORT_NOT_FOUND",
            format!("No viewport with id {id}. Call get_viewports to list active viewports."),
        )
    }
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new("INVALID_INPUT", message)
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

/// Runs `f` on the UI thread and awaits its result.
pub async fn on_ui<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> ApiResult<T> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    post(move || {
        let _ = tx.send(f());
    });
    match tokio::time::timeout(Duration::from_secs(30), rx).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(_)) => Err(ApiError::new("APP_SHUTTING_DOWN", "The UI thread dropped the request")),
        Err(_) => Err(ApiError::new("TIMEOUT", "The UI thread did not respond within 30s")),
    }
}

/// Like [`on_ui`] but the closure completes later through the provided responder
/// (used for CEF callbacks such as CDP results).
pub async fn on_ui_async<T: Send + 'static>(timeout: Duration, f: impl FnOnce(Responder<T>) + Send + 'static) -> ApiResult<T> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    post(move || f(Responder(tx)));
    match tokio::time::timeout(timeout, rx).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(_)) => Err(ApiError::new("NOT_READY", "The browser closed before responding")),
        Err(_) => Err(ApiError::new("TIMEOUT", format!("No response within {}s", timeout.as_secs()))),
    }
}

pub struct Responder<T>(tokio::sync::oneshot::Sender<T>);

impl<T> Responder<T> {
    pub fn send(self, v: T) {
        let _ = self.0.send(v);
    }
}
