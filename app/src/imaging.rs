//! Screenshot composition and visual comparison (grid sheets, baselines, pixel diffs).

use crate::bridge::{ApiError, ApiResult, on_ui};
use crate::config;
use crate::engine;
use crate::tools::screenshot;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use base64::Engine as _;
use image::{Rgba, RgbaImage, imageops};
use serde_json::{Value, json};

const FONT: &[u8] = include_bytes!("../assets/IBMPlexSans-Medium.ttf");
const BG: Rgba<u8> = Rgba([18, 20, 24, 255]);
const FG: Rgba<u8> = Rgba([223, 226, 232, 255]);
const MUTED: Rgba<u8> = Rgba([139, 145, 157, 255]);

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

pub fn decode(data: &str) -> ApiResult<RgbaImage> {
    let bytes = b64()
        .decode(data)
        .map_err(|e| ApiError::new("INTERNAL", format!("bad base64: {e}")))?;
    image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map(|i| i.to_rgba8())
        .map_err(|e| ApiError::new("INTERNAL", format!("bad png: {e}")))
}

pub fn encode(img: &RgbaImage) -> ApiResult<String> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| ApiError::new("INTERNAL", e.to_string()))?;
    Ok(b64().encode(out.into_inner()))
}

/// Shrinks so the longest side is at most `max` (vision models downscale anyway).
pub fn fit(img: RgbaImage, max: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w.max(h) <= max {
        return img;
    }
    let s = max as f64 / w.max(h) as f64;
    imageops::resize(
        &img,
        ((w as f64 * s).round() as u32).max(1),
        ((h as f64 * s).round() as u32).max(1),
        imageops::FilterType::Triangle,
    )
}

/// Downscales a screenshot result in place (keeps metadata, updates width/height).
pub fn fit_shot(shot: &mut Value, max: u32) -> ApiResult<()> {
    let img = decode(shot["data"].as_str().unwrap_or(""))?;
    let (w, h) = img.dimensions();
    if w.max(h) <= max {
        return Ok(());
    }
    let img = fit(img, max);
    shot["imageWidth"] = json!(img.width());
    shot["imageHeight"] = json!(img.height());
    shot["downscaled"] = json!(true);
    shot["data"] = json!(encode(&img)?);
    Ok(())
}

fn draw_text(img: &mut RgbaImage, text: &str, x: i32, y: i32, size: f32, color: Rgba<u8>) -> i32 {
    let font = FontRef::try_from_slice(FONT).expect("embedded font");
    let scaled = font.as_scaled(PxScale::from(size));
    let mut pen = x as f32;
    let baseline = y as f32 + scaled.ascent();
    let mut prev = None;
    for c in text.chars() {
        let gid = scaled.glyph_id(c);
        if let Some(p) = prev {
            pen += scaled.kern(p, gid);
        }
        let glyph = gid.with_scale_and_position(PxScale::from(size), ab_glyph::point(pen, baseline));
        pen += scaled.h_advance(gid);
        prev = Some(gid);
        if let Some(outline) = font.outline_glyph(glyph) {
            let b = outline.px_bounds();
            outline.draw(|gx, gy, cov| {
                let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if px < 0 || py < 0 || px >= img.width() as i32 || py >= img.height() as i32 {
                    return;
                }
                let dst = img.get_pixel_mut(px as u32, py as u32);
                for i in 0..3 {
                    dst[i] = (dst[i] as f32 * (1.0 - cov) + color[i] as f32 * cov) as u8;
                }
            });
        }
    }
    pen as i32
}

/// Contact sheet: every viewport scaled to a common height, labelled with device and size.
pub fn grid(tiles: Vec<(String, String, RgbaImage)>, max_width: u32, tile_height: u32) -> RgbaImage {
    const PAD: u32 = 24;
    const LABEL: u32 = 34;
    let scaled: Vec<(String, String, RgbaImage)> = tiles
        .into_iter()
        .map(|(a, b, img)| {
            let s = tile_height as f64 / img.height() as f64;
            let w = ((img.width() as f64 * s).round() as u32).clamp(1, max_width - PAD * 2);
            let h = ((img.height() as f64 * (w as f64 / img.width() as f64)).round() as u32).max(1);
            (a, b, imageops::resize(&img, w, h, imageops::FilterType::Triangle))
        })
        .collect();
    // Row-wrap placement.
    let mut placements = Vec::new();
    let (mut x, mut y, mut row_h, mut width) = (PAD, PAD, 0u32, 0u32);
    for (i, (_, _, img)) in scaled.iter().enumerate() {
        let tw = img.width().max(200);
        if x + tw + PAD > max_width && x > PAD {
            x = PAD;
            y += row_h + PAD;
            row_h = 0;
        }
        placements.push((i, x, y));
        x += tw + PAD;
        width = width.max(x);
        row_h = row_h.max(img.height() + LABEL);
    }
    let mut sheet = RgbaImage::from_pixel(width.max(PAD * 2 + 200), y + row_h + PAD, BG);
    for (i, px, py) in placements {
        let (name, meta, img) = &scaled[i];
        let end = draw_text(&mut sheet, name, px as i32, py as i32 + 6, 17.0, FG);
        draw_text(&mut sheet, meta, end + 10, py as i32 + 8, 14.0, MUTED);
        imageops::overlay(&mut sheet, img, px as i64, (py + LABEL) as i64);
    }
    sheet
}

pub struct Diff {
    pub percent: f64,
    pub regions: Vec<Value>,
    pub image: RgbaImage,
    pub resized: bool,
}

/// Pixel diff with size normalisation. Changed pixels are painted red over a dimmed copy.
pub fn diff(before: &RgbaImage, after: &RgbaImage, threshold: u8) -> Diff {
    let resized = before.dimensions() != after.dimensions();
    let after = if resized {
        imageops::resize(after, before.width(), before.height(), imageops::FilterType::Triangle)
    } else {
        after.clone()
    };
    let (w, h) = before.dimensions();
    let mut out = RgbaImage::new(w, h);
    let mut changed = 0u64;
    const CELL: u32 = 32;
    let (cw, ch) = (w.div_ceil(CELL), h.div_ceil(CELL));
    let mut cells = vec![false; (cw * ch) as usize];
    for (x, y, a) in before.enumerate_pixels() {
        let b = after.get_pixel(x, y);
        let d = (0..3).map(|i| (a[i] as i32 - b[i] as i32).unsigned_abs()).max().unwrap_or(0);
        if d > threshold as u32 {
            changed += 1;
            out.put_pixel(x, y, Rgba([240, 60, 60, 255]));
            cells[((y / CELL) * cw + x / CELL) as usize] = true;
        } else {
            let g = ((b[0] as u32 * 3 + b[1] as u32 * 6 + b[2] as u32) / 10) as u8;
            let g = 255 - ((255 - g) as u32 * 35 / 100) as u8;
            out.put_pixel(x, y, Rgba([g, g, g, 255]));
        }
    }
    // Merge changed cells into bounding boxes (flood fill over the coarse grid).
    let mut seen = vec![false; cells.len()];
    let mut regions = Vec::new();
    for start in 0..cells.len() {
        if !cells[start] || seen[start] {
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(c) = stack.pop() {
            let (cx, cy) = (c as u32 % cw, c as u32 / cw);
            x0 = x0.min(cx);
            y0 = y0.min(cy);
            x1 = x1.max(cx);
            y1 = y1.max(cy);
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (1, 1), (-1, -1), (1, -1), (-1, 1)] {
                let (nx, ny) = (cx as i32 + dx, cy as i32 + dy);
                if nx < 0 || ny < 0 || nx >= cw as i32 || ny >= ch as i32 {
                    continue;
                }
                let n = (ny as u32 * cw + nx as u32) as usize;
                if cells[n] && !seen[n] {
                    seen[n] = true;
                    stack.push(n);
                }
            }
        }
        regions.push(json!({ "x": x0 * CELL, "y": y0 * CELL, "width": ((x1 + 1) * CELL).min(w) - x0 * CELL, "height": ((y1 + 1) * CELL).min(h) - y0 * CELL }));
    }
    regions.sort_by_key(|r| std::cmp::Reverse(r["width"].as_u64().unwrap_or(0) * r["height"].as_u64().unwrap_or(0)));
    regions.truncate(12);
    Diff {
        percent: changed as f64 * 100.0 / (w as f64 * h as f64).max(1.0),
        regions,
        image: out,
        resized,
    }
}

fn label_of(info: &engine::ViewportInfo) -> (String, String) {
    (info.device.name.clone(), format!("{}×{} @{}x", info.width, info.height, info.dpr))
}

async fn targets(p: &Value) -> ApiResult<Vec<u32>> {
    let all = on_ui(engine::ids).await?;
    let ids: Vec<u32> = match p.get("ids").and_then(Value::as_array) {
        Some(list) => list.iter().filter_map(Value::as_u64).map(|v| v as u32).collect(),
        None => match p.get("id").and_then(Value::as_u64) {
            Some(i) => vec![i as u32],
            None => all.clone(),
        },
    };
    if let Some(bad) = ids.iter().find(|i| !all.contains(i)) {
        return Err(ApiError::not_found(*bad));
    }
    if ids.is_empty() {
        return Err(ApiError::new("NO_VIEWPORTS", "No viewports are open"));
    }
    Ok(ids)
}

fn baseline_dir(name: &str) -> ApiResult<std::path::PathBuf> {
    let clean: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if clean.is_empty() {
        return Err(ApiError::bad_request("baseline `name` may only contain letters, digits, - and _"));
    }
    Ok(config::data_dir().join("baselines").join(clean))
}

fn baseline_key(info: &engine::ViewportInfo) -> String {
    format!("{}-{}x{}", info.device.id, info.width, info.height)
}

pub async fn run(method: &str, p: &Value) -> Option<ApiResult<Value>> {
    let r = match method {
        "get_screenshot_all" => screenshot_all(p).await,
        "get_screenshot_grid" => screenshot_grid(p).await,
        "save_baseline" => save_baseline(p).await,
        "compare_screenshots" => compare(p).await,
        "list_baselines" => list_baselines(),
        _ => return None,
    };
    Some(r)
}

async fn screenshot_all(p: &Value) -> ApiResult<Value> {
    let full = p.get("full_page").and_then(Value::as_bool).unwrap_or(false);
    let max = p.get("max_size").and_then(Value::as_u64).unwrap_or(1568) as u32;
    let mut shots = Vec::new();
    for id in targets(p).await? {
        let mut s = screenshot(id, full).await?;
        fit_shot(&mut s, max)?;
        shots.push(s);
    }
    Ok(json!({ "count": shots.len(), "screenshots": shots }))
}

async fn screenshot_grid(p: &Value) -> ApiResult<Value> {
    let mut tiles = Vec::new();
    let mut legend = Vec::new();
    for id in targets(p).await? {
        let info = on_ui(move || engine::info(id)).await?.ok_or_else(|| ApiError::not_found(id))?;
        let s = screenshot(id, false).await?;
        let (name, meta) = label_of(&info);
        legend.push(json!({ "id": id, "device": name, "size": meta, "url": info.url }));
        tiles.push((name, meta, decode(s["data"].as_str().unwrap_or(""))?));
    }
    let height = p.get("tile_height").and_then(Value::as_u64).unwrap_or(560) as u32;
    let sheet = fit(
        grid(
            tiles,
            p.get("max_width").and_then(Value::as_u64).unwrap_or(2400) as u32,
            height.clamp(160, 1600),
        ),
        2400,
    );
    Ok(json!({ "viewports": legend, "width": sheet.width(), "height": sheet.height(), "mimeType": "image/png", "data": encode(&sheet)? }))
}

async fn save_baseline(p: &Value) -> ApiResult<Value> {
    let name = p.get("name").and_then(Value::as_str).unwrap_or("before");
    let dir = baseline_dir(name)?;
    std::fs::create_dir_all(&dir).map_err(|e| ApiError::new("IO_ERROR", e.to_string()))?;
    let full = p.get("full_page").and_then(Value::as_bool).unwrap_or(false);
    let mut saved = Vec::new();
    for id in targets(p).await? {
        let info = on_ui(move || engine::info(id)).await?.ok_or_else(|| ApiError::not_found(id))?;
        let s = screenshot(id, full).await?;
        let bytes = b64()
            .decode(s["data"].as_str().unwrap_or(""))
            .map_err(|e| ApiError::new("INTERNAL", e.to_string()))?;
        let file = dir.join(format!("{}.png", baseline_key(&info)));
        std::fs::write(&file, bytes).map_err(|e| ApiError::new("IO_ERROR", e.to_string()))?;
        saved.push(json!({ "id": id, "device": info.device.name, "file": file }));
    }
    Ok(json!({ "baseline": name, "fullPage": full, "saved": saved }))
}

async fn compare(p: &Value) -> ApiResult<Value> {
    let name = p.get("name").and_then(Value::as_str).unwrap_or("before");
    let dir = baseline_dir(name)?;
    if !dir.exists() {
        return Err(ApiError::new(
            "BASELINE_NOT_FOUND",
            format!("No baseline `{name}`. Call save_baseline before making changes."),
        ));
    }
    let threshold = p.get("threshold").and_then(Value::as_u64).unwrap_or(24).min(255) as u8;
    let full = p.get("full_page").and_then(Value::as_bool).unwrap_or(false);
    let max = p.get("max_size").and_then(Value::as_u64).unwrap_or(1200) as u32;
    let mut results = Vec::new();
    for id in targets(p).await? {
        let info = on_ui(move || engine::info(id)).await?.ok_or_else(|| ApiError::not_found(id))?;
        let file = dir.join(format!("{}.png", baseline_key(&info)));
        let Ok(bytes) = std::fs::read(&file) else {
            results.push(json!({ "id": id, "device": info.device.name, "error": "no baseline image for this device/size" }));
            continue;
        };
        let before = image::load_from_memory(&bytes)
            .map_err(|e| ApiError::new("INTERNAL", e.to_string()))?
            .to_rgba8();
        let after = decode(screenshot(id, full).await?["data"].as_str().unwrap_or(""))?;
        let d = diff(&before, &after, threshold);
        let images = if p.get("include_images").and_then(Value::as_bool) == Some(true) {
            json!({ "before": encode(&fit(before.clone(), max))?, "after": encode(&fit(after.clone(), max))? })
        } else {
            Value::Null
        };
        results.push(json!({
            "images": images,
            "id": id, "device": info.device.name, "size": format!("{}×{}", info.width, info.height),
            "changedPercent": (d.percent * 100.0).round() / 100.0, "changed": d.percent > 0.01, "resized": d.resized,
            "regions": d.regions, "mimeType": "image/png", "diff": encode(&fit(d.image, max))?,
        }));
    }
    Ok(json!({ "baseline": name, "threshold": threshold, "results": results }))
}

fn list_baselines() -> ApiResult<Value> {
    let root = config::data_dir().join("baselines");
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&root) {
        for e in entries.flatten() {
            let files = std::fs::read_dir(e.path()).map(|f| f.count()).unwrap_or(0);
            out.push(json!({ "name": e.file_name().to_string_lossy(), "images": files }));
        }
    }
    Ok(json!({ "baselines": out }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_detects_change_and_normalises_size() {
        let a = RgbaImage::from_pixel(100, 80, Rgba([255, 255, 255, 255]));
        let mut b = a.clone();
        for x in 10..30 {
            for y in 10..20 {
                b.put_pixel(x, y, Rgba([0, 0, 0, 255]));
            }
        }
        let d = diff(&a, &b, 24);
        assert!((d.percent - 2.5).abs() < 0.01, "{}", d.percent);
        assert_eq!(d.regions.len(), 1);
        let big = imageops::resize(&b, 200, 160, imageops::FilterType::Nearest);
        let d2 = diff(&a, &big, 24);
        assert!(d2.resized);
        assert!(d2.percent > 1.0);
        assert_eq!(diff(&a, &a, 24).percent, 0.0);
    }

    #[test]
    fn grid_lays_out_tiles() {
        let t = |w, h| {
            (
                String::from("Device"),
                String::from("1×1"),
                RgbaImage::from_pixel(w, h, Rgba([255, 0, 0, 255])),
            )
        };
        let g = grid(vec![t(390, 844), t(1366, 768), t(820, 1180)], 2400, 400);
        assert!(g.width() <= 2400 && g.height() > 400);
    }
}
