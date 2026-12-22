//! `keycap { spatial: … }` (C7b): the keyboard-wide gradient and zone colouring, the deterministic jitter and the
//! hand-drawn rims, as iOS `UgcSpatialResolver` and `renderKeycap` give them.

use super::*;

/// What `spatial` makes of one key.
pub(crate) struct KeySpatial {
    pub top: u32,
    pub bot: u32,
    /// The legend ink kept at 3:1 on the new fill (`None`: spatial does not touch the legend).
    pub text: Option<u32>,
    pub jitter: f32,
    pub radius_delta: f32,
}

fn rgb(c: u32) -> [f64; 3] {
    [f64::from((c >> 24) & 0xFF) / 255.0, f64::from((c >> 16) & 0xFF) / 255.0, f64::from((c >> 8) & 0xFF) / 255.0]
}

/// `UgcColorMath.mixHex`: per channel in sRGB, rounded to a byte; the alpha stays `a`'s.
fn mix(a: u32, b: u32, t: f64) -> u32 {
    let (u, (x, y)) = (t.clamp(0.0, 1.0), (rgb(a), rgb(b)));
    let ch = |i: usize| ((x[i] + (y[i] - x[i]) * u).clamp(0.0, 1.0) * 255.0).round() as u32;
    (ch(0) << 24) | (ch(1) << 16) | (ch(2) << 8) | (a & 0xFF)
}

fn sample(stops: &[u32], t: f64) -> u32 {
    match stops {
        [] => 0xFFFF_FFFF,
        [one] => *one,
        _ => {
            let u = t.clamp(0.0, 1.0) * (stops.len() - 1) as f64;
            let i = (u.floor() as usize).min(stops.len() - 2);
            mix(stops[i], stops[i + 1], u - i as f64)
        }
    }
}

fn luminance(c: u32) -> f64 {
    let lin = |v: f64| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let [r, g, b] = rgb(c);
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// `UgcColorMath.ensureContrast`.
fn ensure_contrast(fg: u32, bg: u32, min: f64) -> u32 {
    let ratio = |a: f64, b: f64| (a.max(b) + 0.05) / (a.min(b) + 0.05);
    let l_bg = luminance(bg);
    if ratio(luminance(fg), l_bg) >= min {
        return fg;
    }
    let target = if l_bg > 0.42 { 0x18_18_1E_FF } else { 0xFA_F9_FC_FF };
    (1..=10).map(|s| mix(fg, target, f64::from(s) / 10.0)).find(|&c| ratio(luminance(c), l_bg) >= min).unwrap_or(target)
}

/// FNV-1a over the key's id and `row * 31 + col`, salted: a number in `-1..=1` that is the key's, whatever the build.
fn unit(key_id: &str, row: u16, col: u16, salt: u64) -> f64 {
    let mut h: u64 = 14_695_981_039_346_656_037 ^ salt;
    for b in key_id.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(1_099_511_628_211);
    }
    h = (h ^ (i64::from(row) * 31 + i64::from(col)) as u64).wrapping_mul(1_099_511_628_211);
    f64::from((h & 0xFFFF) as u32) / 65535.0 * 2.0 - 1.0
}

/// The key's id as the overrides name it: its letter, `space`, `return`, else its legend.
fn key_id(k: &KeyMetric) -> String {
    match k.role {
        KeyRole::Space => "space".into(),
        KeyRole::Accent => "return".into(),
        _ => k.label.to_lowercase(),
    }
}

/// `None` when the theme has no `spatial` line. `grid` is the page's `(rows, cols)` (the largest row and column + 1).
pub(crate) fn resolve(tm: &ThemeModel, k: &KeyMetric, dark: bool, grid: (u16, u16), top: u32, bot: u32, text: u32) -> Option<KeySpatial> {
    let sp = tm.spatial.as_ref()?;
    let (rows, cols) = (f64::from(grid.0.max(1)), f64::from(grid.1.max(1)));
    let (nx, ny) = ((f64::from(k.col) + 0.5) / cols, (f64::from(k.row) + 0.5) / rows);
    let is_char = k.role == KeyRole::Character;
    let id = key_id(k);
    let (mut top, mut bot) = (top, bot);
    if sp.mode != 0 {
        let stops = if dark && !sp.stops_dark.is_empty() { &sp.stops_dark } else { &sp.stops_light };
        if stops.len() >= 2 {
            let t = match sp.mode {
                1 => nx,
                2 => ny,
                3 => (nx - 0.5).hypot(ny - 0.5).mul_add(1.55, 0.0).min(1.0),
                _ => nx * 0.65 + ny * 0.35,
            };
            let g = sample(stops, t);
            let strength = f64::from(sp.strength) * if is_char { 1.0 } else { 0.6 };
            (top, bot) = (mix(top, g, strength), mix(bot, g, strength));
        }
    }
    if sp.zone != 0 {
        let (row, col) = (k.row, k.col);
        let in_zone = match sp.zone {
            1 => (row + col) % 2 == 1,
            2 => is_char && nx < 0.48,
            3 => row == 1 && is_char,
            4 => ["a", "e", "i", "o", "u"].contains(&id.as_str()),
            5 => col % 2 == 1,
            _ => !is_char || row == 0 || row >= 3,
        };
        if let (true, Some((l, d))) = (in_zone, sp.zone_fill) {
            let z = if dark { d } else { l };
            (top, bot) = (mix(top, z, 0.78), mix(bot, z, 0.78));
        }
    }
    let wide = if id == "space" || id == "return" { 0.28 } else { 1.0 };
    let jitter = (f64::from(sp.jitter_angle) * unit(&id, k.row, k.col, 0xA3) * wide) as f32;
    let radius_delta = (f64::from(sp.jitter_radius) * unit(&id, k.row, k.col, 0x5F)) as f32;
    Some(KeySpatial { top, bot, text: Some(ensure_contrast(text, top, 3.0)), jitter, radius_delta })
}

/// The jitter: the key's whole scope turns about its centre.
pub(crate) fn emit_jitter(enc: &mut Encoder, k: &KeyMetric, degrees: f32) {
    if degrees.abs() < 1e-4 {
        return;
    }
    let (cx, cy) = (k.x + k.w * 0.5, k.y + k.h * 0.5);
    enc.translate(cx, cy);
    enc.rotate(degrees.to_radians());
    enc.translate(-cx, -cy);
}

/// The hand-drawn rims, over the plain one.
pub(crate) fn emit_hand_drawn(enc: &mut Encoder, tm: &ThemeModel, border: u32, plate: [f32; 4], r: f32) {
    let Some(sp) = &tm.spatial else { return };
    let [x, y, w, h] = plate;
    let inset = |d: f32| (x + d, y + d, w - 2.0 * d, h - 2.0 * d, (r - d).max(1.5));
    match sp.hand {
        1 => {
            let (ix, iy, iw, ih, ir) = inset(1.2);
            enc.silhouette(ix, iy, iw, ih, ir, with_alpha(border, 0.36), 0.65, 0.0, 0.0, tm.key_shape, 1);
        }
        2 => {
            enc.silhouette(x, y, w, h, r, with_alpha(border, 0.28), 1.8, 0.0, 0.0, tm.key_shape, 1);
        }
        3 => {
            let (ix, iy, iw, ih, ir) = inset(1.3);
            enc.silhouette(ix, iy, iw, ih, ir, with_alpha(border, 0.65), 0.95, 2.4, 2.2, tm.key_shape, 1);
        }
        _ => {}
    }
}
