//! `viewport mcp`: MCP server over stdio. It does not start Chromium; it forwards
//! tool calls to the running Viewport app through its local, token-protected RPC.

use crate::config;
use rmcp::model::*;
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler, ServiceExt};
use serde_json::{Map, Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const INSTRUCTIONS: &str = "Viewport shows one website in many real Chromium viewports (phones, tablets, laptops, desktops) at once. \
Typical loop: get_viewports -> get_screenshot_grid (overview) -> get_screenshot / detect_layout_issues / inspect_overflow / inspect_layout on the viewports that look wrong -> \
save_baseline -> edit the site's source code with your own file tools -> reload_all -> compare_screenshots + run_responsive_test to verify. \
Every viewport-specific tool takes the numeric `id` from get_viewports. Coordinates and sizes are CSS pixels of the emulated device. \
Findings from detect_layout_issues are heuristics with evidence; confirm them visually before changing code, and do not treat every visual difference between devices as a bug. \
These tools never modify source files.";

fn schema(props: Value, required: &[&str]) -> Arc<JsonObject> {
    let mut m = Map::new();
    m.insert("type".into(), json!("object"));
    m.insert("properties".into(), props);
    if !required.is_empty() {
        m.insert("required".into(), json!(required));
    }
    m.insert("additionalProperties".into(), json!(false));
    Arc::new(m)
}

fn id_prop() -> Value {
    json!({ "type": "integer", "description": "Viewport id from get_viewports" })
}

fn ids_prop() -> Value {
    json!({ "type": "array", "items": { "type": "integer" }, "description": "Viewport ids; omit for all active viewports" })
}

fn locator_prop() -> Value {
    json!({ "type": "string", "description": "Element locator: CSS selector (default, or `css=`), `text=Sign in`, `role=button[name=\"Save\"]`, or `xpath=//...`" })
}

fn tool(name: &'static str, description: &'static str, input: Arc<JsonObject>) -> Tool {
    Tool::new(name, description, input)
}

pub fn tools() -> Vec<Tool> {
    let id = id_prop;
    vec![
        tool(
            "get_viewports",
            "List active viewports: id, device, CSS width/height, DPR, orientation, URL, title, loading status, console error and failed request counts.",
            schema(json!({}), &[]),
        ),
        tool(
            "list_devices",
            "Search the device library (iPhone, Android, iPad, tablets, laptops, desktops, custom). Use the returned id with add_viewport or set_device.",
            schema(
                json!({ "query": { "type": "string", "description": "Name, brand or size like 390x844" }, "category": { "type": "string", "enum": ["iphone","android-phone","ipad","android-tablet","laptop-small","laptop-standard","laptop-large","laptop-hidpi","chromebook","desktop","desktop-qhd","desktop-ultrawide","desktop-4k5k","custom"] }, "limit": { "type": "integer" } }),
                &[],
            ),
        ),
        tool(
            "add_viewport",
            "Open a new viewport for a device preset.",
            schema(
                json!({ "device_id": { "type": "string" }, "url": { "type": "string", "description": "Defaults to the workspace URL" }, "orientation": { "type": "string", "enum": ["portrait", "landscape"] } }),
                &["device_id"],
            ),
        ),
        tool("remove_viewport", "Close a viewport.", schema(json!({ "id": id() }), &["id"])),
        tool(
            "resize_viewport",
            "Set a custom CSS viewport size (and optionally DPR) for a viewport. The page re-lays out at the new size.",
            schema(
                json!({ "id": id(), "width": { "type": "integer", "minimum": 200, "maximum": 8192 }, "height": { "type": "integer", "minimum": 200, "maximum": 8192 }, "dpr": { "type": "number" } }),
                &["id", "width", "height"],
            ),
        ),
        tool(
            "set_device",
            "Switch a viewport to another device preset.",
            schema(
                json!({ "id": id(), "device_id": { "type": "string" }, "orientation": { "type": "string", "enum": ["portrait", "landscape"] } }),
                &["id", "device_id"],
            ),
        ),
        tool(
            "set_orientation",
            "Rotate a viewport to portrait or landscape.",
            schema(
                json!({ "id": id(), "orientation": { "type": "string", "enum": ["portrait", "landscape"] } }),
                &["id", "orientation"],
            ),
        ),
        tool(
            "maximize_viewport",
            "Show one viewport large in the app's workspace (omit id to restore the grid). Display only; the CSS viewport does not change.",
            schema(json!({ "id": id() }), &[]),
        ),
        tool(
            "get_screenshot",
            "Screenshot one viewport as an image at the emulated resolution (downscaled to max_size for vision).",
            schema(
                json!({ "id": id(), "full_page": { "type": "boolean" }, "max_size": { "type": "integer", "description": "Longest side in px (default 1568)" } }),
                &["id"],
            ),
        ),
        tool(
            "get_screenshot_all",
            "Screenshot every (or selected) viewport; returns one image per viewport with its device label.",
            schema(
                json!({ "ids": ids_prop(), "full_page": { "type": "boolean" }, "max_size": { "type": "integer" } }),
                &[],
            ),
        ),
        tool(
            "get_screenshot_grid",
            "One composite image of all viewports, each labelled with device name, CSS size and DPR. Good first overview; use get_screenshot for detail.",
            schema(json!({ "ids": ids_prop(), "tile_height": { "type": "integer" } }), &[]),
        ),
        tool(
            "save_baseline",
            "Store current screenshots as a named baseline (default \"before\") to compare against after code changes.",
            schema(
                json!({ "name": { "type": "string" }, "ids": ids_prop(), "full_page": { "type": "boolean" } }),
                &[],
            ),
        ),
        tool(
            "compare_screenshots",
            "Compare current screenshots with a saved baseline. Returns changed-pixel percentage, changed regions and a diff image (changes in red) per viewport. Sizes are normalised first.",
            schema(
                json!({ "name": { "type": "string" }, "ids": ids_prop(), "threshold": { "type": "integer", "description": "Per-channel tolerance 0-255 (default 24)" }, "full_page": { "type": "boolean" } }),
                &[],
            ),
        ),
        tool(
            "navigate",
            "Open a URL in one viewport and wait for it to load. localhost and bare hosts are accepted.",
            schema(json!({ "id": id(), "url": { "type": "string" } }), &["id", "url"]),
        ),
        tool(
            "navigate_all",
            "Open a URL in every viewport and wait for them to load.",
            schema(json!({ "url": { "type": "string" } }), &["url"]),
        ),
        tool(
            "reload_viewport",
            "Reload one viewport.",
            schema(json!({ "id": id(), "ignore_cache": { "type": "boolean" } }), &["id"]),
        ),
        tool(
            "reload_all",
            "Reload every viewport (use after changing the site's code).",
            schema(json!({ "ignore_cache": { "type": "boolean" } }), &[]),
        ),
        tool("go_back", "History back in one viewport.", schema(json!({ "id": id() }), &["id"])),
        tool(
            "go_forward",
            "History forward in one viewport.",
            schema(json!({ "id": id() }), &["id"]),
        ),
        tool(
            "click_element",
            "Click (or tap on touch devices) an element with real input events. Only this viewport is affected. Form submits on non-local sites need confirm:true after asking the user.",
            schema(
                json!({ "id": id(), "locator": locator_prop(), "x": { "type": "number" }, "y": { "type": "number" }, "click_count": { "type": "integer" }, "button": { "type": "string", "enum": ["left", "right", "middle"] }, "confirm": { "type": "boolean" } }),
                &["id"],
            ),
        ),
        tool(
            "fill_element",
            "Replace the value of an input, textarea, contenteditable or select.",
            schema(
                json!({ "id": id(), "locator": locator_prop(), "value": { "type": "string" } }),
                &["id", "locator", "value"],
            ),
        ),
        tool(
            "select_option",
            "Choose an option in a <select> by value or label.",
            schema(
                json!({ "id": id(), "locator": locator_prop(), "value": { "type": "string" } }),
                &["id", "locator", "value"],
            ),
        ),
        tool(
            "type_text",
            "Type text key by key into the focused element (or focus `locator` first). Newlines press Enter.",
            schema(
                json!({ "id": id(), "text": { "type": "string" }, "locator": locator_prop() }),
                &["id", "text"],
            ),
        ),
        tool(
            "press_key",
            "Press a key or combo: Enter, Tab, Escape, ArrowDown, Control+A, Shift+Tab...",
            schema(
                json!({ "id": id(), "key": { "type": "string" }, "times": { "type": "integer" } }),
                &["id", "key"],
            ),
        ),
        tool(
            "scroll_viewport",
            "Scroll by delta_y/delta_x CSS px, to top/bottom, or until an element is in view.",
            schema(
                json!({ "id": id(), "delta_y": { "type": "number" }, "delta_x": { "type": "number" }, "to": { "type": "string", "enum": ["top", "bottom"] }, "locator": locator_prop() }),
                &["id"],
            ),
        ),
        tool(
            "hover_element",
            "Move the mouse over an element (shows hover menus/tooltips).",
            schema(
                json!({ "id": id(), "locator": locator_prop(), "x": { "type": "number" }, "y": { "type": "number" } }),
                &["id"],
            ),
        ),
        tool(
            "inspect_dom",
            "Compact DOM outline with each element's box (x,y,width,height in CSS px) and text.",
            schema(
                json!({ "id": id(), "locator": locator_prop(), "depth": { "type": "integer" }, "max_nodes": { "type": "integer" } }),
                &["id"],
            ),
        ),
        tool(
            "inspect_element",
            "Details for one element: selector path, attributes, text, box, accessible name and non-default computed styles.",
            schema(json!({ "id": id(), "locator": locator_prop() }), &["id", "locator"]),
        ),
        tool(
            "inspect_layout",
            "Layout of an element and its children: display, position, box, margin, padding, font size, overflow, flex/grid setup, and whether it overflows the viewport.",
            schema(json!({ "id": id(), "locator": locator_prop() }), &["id"]),
        ),
        tool(
            "inspect_accessibility",
            "Accessibility tree (roles and names) plus common problems: missing alt, unlabeled fields, unnamed controls, low contrast.",
            schema(json!({ "id": id(), "max_nodes": { "type": "integer" } }), &["id"]),
        ),
        tool(
            "inspect_responsive_breakpoints",
            "Media-query breakpoints found in the page's CSS and which ones match each viewport.",
            schema(json!({ "ids": ids_prop() }), &[]),
        ),
        tool(
            "inspect_overflow",
            "Horizontal overflow analysis: page width vs viewport, elements breaking out of the viewport, containers whose content overflows.",
            schema(json!({ "id": id() }), &["id"]),
        ),
        tool(
            "inspect_console",
            "Console messages, uncaught exceptions and load errors captured for a viewport.",
            schema(
                json!({ "id": id(), "level": { "type": "string", "enum": ["error", "warning", "info", "debug"] } }),
                &["id"],
            ),
        ),
        tool(
            "inspect_network",
            "Network requests for a viewport with status, duration and failures.",
            schema(json!({ "id": id(), "failed_only": { "type": "boolean" } }), &["id"]),
        ),
        tool(
            "inspect_performance",
            "Load timing (TTFB, FCP, LCP, CLS, load) and runtime metrics (DOM nodes, JS heap, layout counts).",
            schema(json!({ "id": id() }), &["id"]),
        ),
        tool(
            "compare_viewports",
            "Compare an element (or page landmarks when no locator) across viewports: visibility, box, font size, grid columns, flex direction.",
            schema(json!({ "ids": ids_prop(), "locator": locator_prop() }), &[]),
        ),
        tool(
            "detect_layout_issues",
            "Heuristic responsive issue scan for one viewport: horizontal scroll, elements past the edge, clipped content, overlapping controls, small text, small tap targets, broken images, missing viewport meta. Each finding has severity and measured evidence.",
            schema(json!({ "id": id() }), &["id"]),
        ),
        tool(
            "run_responsive_test",
            "Run detect_layout_issues on every (or selected) viewport, optionally after navigating to `url`, and return a report with a severity summary and a markdown table.",
            schema(json!({ "url": { "type": "string" }, "ids": ids_prop() }), &[]),
        ),
        tool(
            "get_responsive_report",
            "Return the latest responsive test report (runs one if none exists or refresh=true).",
            schema(json!({ "refresh": { "type": "boolean" } }), &[]),
        ),
    ]
}

fn rpc_method(tool: &str) -> &str {
    match tool {
        "inspect_console" => "get_console",
        "inspect_network" => "get_network",
        other => other,
    }
}

/// Minimal HTTP/1.1 POST to the loopback control API (avoids a full HTTP client dependency).
async fn post_rpc(method: &str, params: Value) -> Result<Value, String> {
    let control = match config::read_control() {
        Some(c) => c,
        None => match autostart().await {
            Some(c) => c,
            None => return Err(not_running()),
        },
    };
    let body = json!({ "method": method, "params": params }).to_string();
    let mut stream = match tokio::net::TcpStream::connect(("127.0.0.1", control.port)).await {
        Ok(s) => s,
        Err(_) => return Err(not_running()),
    };
    let req = format!(
        "POST /rpc HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nX-Viewport-Client: mcp\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        control.port,
        control.token,
        body.len()
    );
    stream.write_all(req.as_bytes()).await.map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    tokio::time::timeout(Duration::from_secs(180), stream.read_to_end(&mut raw))
        .await
        .map_err(|_| "Viewport did not answer within 180s".to_string())?
        .map_err(|e| e.to_string())?;
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("malformed response")?;
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let mut payload = raw[split + 4..].to_vec();
    if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        payload = dechunk(&payload);
    }
    if head.starts_with("HTTP/1.1 401") {
        return Err("Viewport rejected the token. Restart the Viewport app so it writes a fresh control file.".into());
    }
    serde_json::from_slice(&payload).map_err(|e| format!("bad response from Viewport: {e}"))
}

fn dechunk(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let Some(nl) = b[i..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size = usize::from_str_radix(String::from_utf8_lossy(&b[i..i + nl]).trim(), 16).unwrap_or(0);
        if size == 0 {
            break;
        }
        let start = i + nl + 2;
        out.extend_from_slice(&b[start..(start + size).min(b.len())]);
        i = start + size + 2;
    }
    out
}

fn not_running() -> String {
    "Viewport app is not running. Open the Viewport app (or run `viewport`), then retry. Set VIEWPORT_AUTOSTART=1 in the MCP server env to launch it automatically.".into()
}

async fn autostart() -> Option<config::Control> {
    if std::env::var("VIEWPORT_AUTOSTART").ok().as_deref() != Some("1") {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    std::process::Command::new(exe)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if let Some(c) = config::read_control() {
            return Some(c);
        }
    }
    None
}

fn image_block(v: &Value, key: &str) -> Option<ContentBlock> {
    let data = v.get(key)?.as_str()?;
    Some(ContentBlock::image(
        data.to_string(),
        v.get("mimeType").and_then(Value::as_str).unwrap_or("image/png").to_string(),
    ))
}

fn without(v: &Value, key: &str) -> Value {
    let mut c = v.clone();
    if let Some(o) = c.as_object_mut() {
        o.remove(key);
    }
    c
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

/// Turns RPC results into MCP content; screenshots become real image blocks.
fn to_content(tool: &str, result: &Value) -> Vec<ContentBlock> {
    match tool {
        "get_screenshot" | "get_screenshot_grid" => {
            let mut out = vec![ContentBlock::text(pretty(&without(result, "data")))];
            out.extend(image_block(result, "data"));
            out
        }
        "get_screenshot_all" => {
            let mut out = Vec::new();
            for s in result["screenshots"].as_array().into_iter().flatten() {
                out.push(ContentBlock::text(format!(
                    "Viewport {} · {} · {}×{} CSS @{}x · {}",
                    s["id"],
                    s["device"].as_str().unwrap_or(""),
                    s["cssWidth"],
                    s["cssHeight"],
                    s["dpr"],
                    s["url"].as_str().unwrap_or("")
                )));
                out.extend(image_block(s, "data"));
            }
            out
        }
        "compare_screenshots" => {
            let mut out = Vec::new();
            for r in result["results"].as_array().into_iter().flatten() {
                out.push(ContentBlock::text(pretty(&without(&without(r, "diff"), "images"))));
                if r["changed"] == true {
                    out.extend(image_block(r, "diff"));
                }
            }
            if out.is_empty() {
                out.push(ContentBlock::text(pretty(result)));
            }
            out
        }
        "run_responsive_test" | "get_responsive_report" => {
            let md = result["markdown"].as_str().unwrap_or("").to_string();
            vec![
                ContentBlock::text(format!("Summary: {}\n\n{md}", result["summary"])),
                ContentBlock::text(pretty(&without(result, "markdown"))),
            ]
        }
        "inspect_dom" => vec![ContentBlock::text(format!(
            "{}\n\n{}",
            pretty(&without(result, "tree")),
            result["tree"].as_str().unwrap_or("")
        ))],
        "inspect_accessibility" => vec![ContentBlock::text(format!(
            "{}\n\nProblems:\n{}",
            result["tree"].as_str().unwrap_or(""),
            pretty(&result["problems"])
        ))],
        _ => vec![ContentBlock::text(pretty(result))],
    }
}

#[derive(Clone)]
pub struct ViewportMcp {
    tools: Arc<Vec<Tool>>,
}

impl ServerHandler for ViewportMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("viewport", crate::VERSION))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(ListToolsResult::with_all_items(self.tools.as_ref().clone()))
    }

    async fn call_tool(&self, request: CallToolRequestParams, _context: RequestContext<RoleServer>) -> Result<CallToolResponse, McpError> {
        let name = request.name.to_string();
        if !self.tools.iter().any(|t| t.name == name) {
            return Ok(CallToolResponse::Complete(CallToolResult::error(vec![ContentBlock::text(
                format!("Unknown tool `{name}`"),
            )])));
        }
        let args = Value::Object(request.arguments.unwrap_or_default());
        let mut params = args.clone();
        if name == "get_screenshot" {
            // Screenshot downscaling happens app-side via get_screenshot_all with a single id.
            let max = args.get("max_size").cloned().unwrap_or(json!(1568));
            params = json!({ "ids": [args.get("id").cloned().unwrap_or(Value::Null)], "full_page": args.get("full_page").cloned().unwrap_or(json!(false)), "max_size": max, "__tool": "get_screenshot" });
            return Ok(CallToolResponse::Complete(match post_rpc("get_screenshot_all", params).await {
                Ok(v) if v.get("result").is_some() => {
                    let shot = v["result"]["screenshots"][0].clone();
                    CallToolResult::success(to_content("get_screenshot", &shot))
                }
                Ok(v) => CallToolResult::error(vec![ContentBlock::text(error_text(&v))]),
                Err(e) => CallToolResult::error(vec![ContentBlock::text(e)]),
            }));
        }
        let result = match post_rpc(rpc_method(&name), params).await {
            Ok(v) if v.get("result").is_some() => CallToolResult::success(to_content(&name, &v["result"])),
            Ok(v) => CallToolResult::error(vec![ContentBlock::text(error_text(&v))]),
            Err(e) => CallToolResult::error(vec![ContentBlock::text(e)]),
        };
        Ok(CallToolResponse::Complete(result))
    }
}

fn error_text(v: &Value) -> String {
    let e = &v["error"];
    format!(
        "{}: {}",
        e["code"].as_str().unwrap_or("ERROR"),
        e["message"].as_str().unwrap_or("unknown error")
    )
}

pub fn main() -> ! {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    let code = rt.block_on(async {
        let server = ViewportMcp { tools: Arc::new(tools()) };
        match server.serve(rmcp::transport::stdio()).await {
            Ok(running) => {
                let _ = running.waiting().await;
                0
            }
            Err(e) => {
                eprintln!("viewport mcp: {e}");
                1
            }
        }
    });
    std::process::exit(code)
}
