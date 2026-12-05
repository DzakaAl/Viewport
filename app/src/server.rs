//! Local control server on 127.0.0.1: serves the shell UI, a WebSocket for the
//! shell, and an authenticated JSON-RPC endpoint used by `viewport mcp`.

use crate::api;
use crate::config::{self, Control};
use crate::events;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(rust_embed::Embed)]
#[folder = "../ui/dist"]
#[allow_missing = true]
struct UiAssets;

static PORT: std::sync::OnceLock<u16> = std::sync::OnceLock::new();

/// Page shown in new viewports before a URL is entered.
pub fn start_page_url() -> String {
    PORT.get()
        .map(|p| format!("http://127.0.0.1:{p}/start"))
        .unwrap_or_else(|| "about:blank".into())
}

const START_PAGE: &str = r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Viewport</title><style>
html,body{height:100%;margin:0}body{display:grid;place-items:center;background:#121418;color:#dfe2e8;font:16px/1.5 system-ui,sans-serif;text-align:center}
.s{font:600 clamp(28px,9vw,64px)/1 ui-monospace,monospace;letter-spacing:-.02em}.d{color:#8fb0ff;font:500 clamp(14px,3.5vw,20px) ui-monospace,monospace;margin-top:10px}
p{color:#8b919d;max-width:28ch;margin:22px auto 0;padding:0 16px}
</style></head><body><div><div class="s" id="s"></div><div class="d" id="d"></div><p>Type a URL in the bar above and press Open all.</p></div>
<script>function u(){s.textContent=innerWidth+' × '+innerHeight;d.textContent='@'+devicePixelRatio+'x · '+(matchMedia('(pointer:coarse)').matches?'touch':'mouse')+' · '+(innerWidth>innerHeight?'landscape':'portrait')}u();addEventListener('resize',u)</script></body></html>"#;

#[derive(Clone)]
struct Ctx {
    token: Arc<String>,
    port: u16,
}

fn new_token() -> String {
    let bytes: [u8; 32] = rand::random();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Binds the server synchronously and returns the shell URL.
pub fn start() -> anyhow::Result<String> {
    let port: u16 = std::env::var("VIEWPORT_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(0);
    let listener = std::net::TcpListener::bind(("127.0.0.1", port))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let _ = PORT.set(port);
    let token = new_token();
    config::write_control(&Control {
        port,
        token: token.clone(),
        pid: std::process::id(),
        version: crate::VERSION.into(),
    })?;
    let ctx = Ctx {
        token: Arc::new(token.clone()),
        port,
    };
    std::thread::Builder::new().name("viewport-server".into()).spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(listener).expect("listener");
            tokio::spawn(crate::monitor::run());
            let app = Router::new()
                .route(
                    "/health",
                    get(|| async { Json(json!({ "ok": true, "app": "viewport", "version": crate::VERSION })) }),
                )
                .route("/rpc", post(rpc))
                .route(
                    "/start",
                    get(|| async { ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], START_PAGE) }),
                )
                .route("/ws", get(ws))
                .fallback(get(asset))
                .layer(middleware::from_fn_with_state(ctx.clone(), guard))
                .with_state(ctx);
            if let Err(e) = axum::serve(listener, app).await {
                eprintln!("viewport: server stopped: {e}");
            }
        });
    })?;
    let dev = std::env::var("VIEWPORT_UI_DEV_URL").ok();
    let base = dev.unwrap_or_else(|| format!("http://127.0.0.1:{port}/"));
    Ok(format!("{base}#port={port}&token={token}"))
}

/// Rejects DNS-rebinding (foreign Host) and cross-site browser requests.
async fn guard(State(ctx): State<Ctx>, req: Request, next: Next) -> Response {
    let host_ok = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| h == format!("127.0.0.1:{}", ctx.port) || h == format!("localhost:{}", ctx.port));
    if !host_ok {
        return (StatusCode::FORBIDDEN, "forbidden host").into_response();
    }
    if let Some(origin) = req.headers().get(header::ORIGIN).and_then(|o| o.to_str().ok()) {
        let allowed = origin == format!("http://127.0.0.1:{}", ctx.port)
            || origin == format!("http://localhost:{}", ctx.port)
            || std::env::var("VIEWPORT_UI_DEV_URL").is_ok_and(|d| d.trim_end_matches('/') == origin);
        if !allowed {
            return (StatusCode::FORBIDDEN, "forbidden origin").into_response();
        }
    }
    next.run(req).await
}

fn authorized(ctx: &Ctx, headers: &HeaderMap) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| constant_eq(t.as_bytes(), ctx.token.as_bytes()))
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[derive(Deserialize)]
struct RpcRequest {
    method: String,
    #[serde(default)]
    params: Value,
}

async fn rpc(State(ctx): State<Ctx>, headers: HeaderMap, Json(req): Json<RpcRequest>) -> Response {
    if !authorized(&ctx, &headers) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": { "code": "UNAUTHORIZED", "message": "missing or invalid token" } })),
        )
            .into_response();
    }
    let source = headers
        .get("x-viewport-client")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("api")
        .to_string();
    match api::dispatch(&req.method, req.params, &source).await {
        Ok(result) => Json(json!({ "result": result })).into_response(),
        Err(e) => Json(json!({ "error": e })).into_response(),
    }
}

#[derive(Deserialize)]
struct WsQuery {
    token: String,
}

async fn ws(State(ctx): State<Ctx>, Query(q): Query<WsQuery>, upgrade: WebSocketUpgrade) -> Response {
    if !constant_eq(q.token.as_bytes(), ctx.token.as_bytes()) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    upgrade.on_upgrade(shell_socket)
}

/// Shell protocol: client sends `{rid, method, params}`, server replies
/// `{type:"reply", rid, result|error}` and pushes events `{type, ...}`.
async fn shell_socket(socket: WebSocket) {
    use futures_util::{SinkExt, StreamExt};
    let (mut tx, mut rx) = socket.split();
    let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let mut events = events::subscribe();
    let writer = tokio::spawn(async move {
        loop {
            tokio::select! {
                msg = out_rx.recv() => match msg {
                    Some(m) => if tx.send(Message::Text(m.into())).await.is_err() { break },
                    None => break,
                },
                ev = events.recv() => match ev {
                    Ok(m) => if tx.send(Message::Text(m.into())).await.is_err() { break },
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                },
            }
        }
    });
    while let Some(Ok(msg)) = rx.next().await {
        let Message::Text(text) = msg else { continue };
        let Ok(req) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let rid = req["rid"].clone();
        let method = req["method"].as_str().unwrap_or_default().to_string();
        let params = req["params"].clone();
        let out = out_tx.clone();
        tokio::spawn(async move {
            let reply = match api::dispatch(&method, params, "ui").await {
                Ok(result) => json!({ "type": "reply", "rid": rid, "result": result }),
                Err(error) => json!({ "type": "reply", "rid": rid, "error": error }),
            };
            let _ = out.send(reply.to_string());
        });
    }
    writer.abort();
}

async fn asset(req: Request) -> Response {
    let path = req.uri().path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let file = UiAssets::get(path)
        .map(|f| (path, f))
        .or_else(|| UiAssets::get("index.html").map(|f| ("index.html", f)));
    match file {
        Some((p, f)) => {
            let cache = if p == "index.html" { "no-cache" } else { "public, max-age=31536000, immutable" };
            // The shell may only run its own scripts and talk to this local server.
            let csp = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; \
                       font-src 'self'; connect-src 'self' ws://127.0.0.1:* ws://localhost:*; frame-ancestors 'none'; base-uri 'none'";
            (
                [
                    (header::CONTENT_TYPE, f.metadata.mimetype().to_string()),
                    (header::CACHE_CONTROL, cache.to_string()),
                    (header::CONTENT_SECURITY_POLICY, csp.to_string()),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
                ],
                f.data,
            )
                .into_response()
        }
        None => (StatusCode::OK, [(header::CONTENT_TYPE, "text/html")],
            "<body style='background:#0b0c0f;color:#ccc;font:14px system-ui;padding:40px'>UI not built. Run <code>npm --prefix ui run build</code>.</body>").into_response(),
    }
}
