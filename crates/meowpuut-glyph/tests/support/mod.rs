//! What the parity tests share: the reference files and the prototype's keyboard.
#![allow(dead_code)]

use meowpuut_glyph::{seam, Layout};
use serde_json::Value;

/// A reference file of `tests/data`, parsed.
pub fn reference(name: &str) -> Value {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

pub fn f(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap_or_else(|| panic!("{key} in {v}"))
}

pub fn i(v: &Value, key: &str) -> i64 {
    v[key].as_i64().unwrap_or_else(|| f(v, key) as i64)
}

pub fn b(v: &Value, key: &str) -> bool {
    v[key].as_bool().unwrap_or_else(|| panic!("{key} in {v}"))
}

pub fn arr<'a>(v: &'a Value, key: &str) -> &'a Vec<Value> {
    v[key].as_array().unwrap_or_else(|| panic!("{key} in {v}"))
}

/// The prototype's keyboard: 393 by 298, the cats' ridge at 150 (the 32 point legend makes the first gap's feet 152),
/// and no floor under the skyline's ridge.
pub fn prototype() -> Layout {
    Layout { skyline_floor: 0.0, ..Layout::new(393.0, 298.0, &[109.0, 163.0, 217.0, 271.0], 32.0, 57.0, 34.0, 46.0) }
}

/// The prototype's keyboard with a strip above it (`lift`) or sky inside it (`inset`).
pub fn with_seam(lift: f64, inset: f64) -> Layout {
    Layout { lift, inset, ..prototype() }
}

/// The shipped seam: no height added, fourteen points of sky.
pub fn shipped() -> Layout {
    with_seam(seam::LIFT, seam::INSET)
}

#[track_caller]
pub fn near(what: &str, expected: f64, actual: f64, tolerance: f64) {
    assert!((expected - actual).abs() <= tolerance, "{what}: expected {expected} got {actual} (tolerance {tolerance})");
}

/// A picture as pixels, one to the point, for comparing what is seen: blocks are laid source-over, an erase makes them
/// transparent, and a glyph is a solid box of half its size round its centre (enough to see what covers what; not its shape).
pub fn pixels(ops: &[meowpuut_glyph::DrawOp], width: f64, top: f64, bottom: f64) -> Vec<u32> {
    use meowpuut_glyph::DrawOp;
    let (w, h) = (width.ceil() as i64, (bottom - top).ceil() as i64);
    let mut out = vec![0u32; (w * h).max(0) as usize];
    let mut fill = |x0: f64, y0: f64, x1: f64, y1: f64, color: Option<u32>| {
        let (xa, xb) = ((x0.round() as i64).max(0), (x1.round() as i64).min(w));
        let (ya, yb) = (((y0 - top).round() as i64).max(0), ((y1 - top).round() as i64).min(h));
        for y in ya..yb {
            for x in xa..xb {
                let at = (y * w + x) as usize;
                out[at] = match color {
                    None => 0,
                    Some(c) => over(c, out[at]),
                };
            }
        }
    };
    for op in ops {
        match *op {
            DrawOp::Rect { x, y, w, h, color } => fill(x, y, x + w, y + h, Some(color)),
            DrawOp::Erase { x, y, w, h } => fill(x, y, x + w, y + h, None),
            DrawOp::Text { cx, cy, size, color, .. } => {
                let r = f64::from(size) / 4.0;
                fill(cx - r, cy - r, cx + r, cy + r, Some(color));
            }
            DrawOp::LayerEnd => {}
        }
    }
    out
}

/// `src` laid over `dst`, both ARGB, straight alpha.
fn over(src: u32, dst: u32) -> u32 {
    let sa = f64::from(src >> 24) / 255.0;
    if sa >= 1.0 {
        return src;
    }
    let da = f64::from(dst >> 24) / 255.0;
    let oa = sa + da * (1.0 - sa);
    if oa <= 0.0 {
        return 0;
    }
    let ch = |s: u32| {
        let (a, b) = (f64::from((src >> s) & 255), f64::from((dst >> s) & 255));
        (((a * sa + b * da * (1.0 - sa)) / oa).round() as u32).min(255) << s
    };
    (((oa * 255.0).round() as u32) << 24) | ch(16) | ch(8) | ch(0)
}
