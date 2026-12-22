//! Shared `256 x 256` R8 pixel-font atlas (`MPGT` Cubic 11 + Fusion Pixel 12) and
//! deterministic anti-aliased reference glyph/icon/cat art for `MDL1` conformance & posters.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use meowpuut_glyph::GlyphTable;

use crate::shapes::polygon_sdf;

pub const PIXEL_ATLAS_SIDE: usize = 256;
pub const PIXEL_ATLAS_LEN: usize = PIXEL_ATLAS_SIDE * PIXEL_ATLAS_SIDE;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PixelGlyphEntry {
    pub u_px: u16,
    pub v_px: u16,
    pub w_px: u8,
    pub h_px: u8,
    pub x_offset: i8,
    pub y_offset: i8,
    pub advance_px: u8,
}

struct PackedPixelAtlas {
    r8: Vec<u8>,
    map: BTreeMap<u32, PixelGlyphEntry>,
}

static PIXEL_ATLAS: OnceLock<PackedPixelAtlas> = OnceLock::new();

fn build_pixel_atlas() -> PackedPixelAtlas {
    let table = GlyphTable::builtin();
    let mut r8 = vec![0u8; PIXEL_ATLAS_LEN];
    let mut map = BTreeMap::new();
    let mut pen_x = 1usize;
    let mut pen_y = 1usize;
    let mut row_h = 0usize;

    // Pack ASCII + common CJK/kana/punctuation used by candidates, legends, and 字景 pools.
    let mut chars: Vec<char> = (' '..='~').collect();
    for cp in 0x00A0u32..=0x9FFFu32 {
        if let Some(ch) = char::from_u32(cp) {
            if table.get(ch).is_some() {
                chars.push(ch);
            }
        }
    }
    for cp in 0xFF01u32..=0xFF60u32 {
        if let Some(ch) = char::from_u32(cp) {
            if table.get(ch).is_some() {
                chars.push(ch);
            }
        }
    }

    for ch in chars {
        if map.contains_key(&(ch as u32)) {
            continue;
        }
        let Some(g) = table.get(ch) else { continue; };
        let gw = usize::from(g.w);
        let gh = usize::from(g.h);
        if gw == 0 || gh == 0 {
            map.insert(ch as u32, PixelGlyphEntry {
                u_px: 0, v_px: 0, w_px: 0, h_px: 0,
                x_offset: g.x0, y_offset: g.y0, advance_px: g.advance,
            });
            continue;
        }
        if pen_x + gw + 1 > PIXEL_ATLAS_SIDE {
            pen_x = 1;
            pen_y += row_h + 1;
            row_h = 0;
        }
        if pen_y + gh + 1 > PIXEL_ATLAS_SIDE {
            break;
        }
        for ry in 0..gh {
            for rx in 0..gw {
                if g.bit(rx as u32, ry as u32) {
                    r8[(pen_y + ry) * PIXEL_ATLAS_SIDE + (pen_x + rx)] = 255;
                }
            }
        }
        map.insert(ch as u32, PixelGlyphEntry {
            u_px: pen_x as u16,
            v_px: pen_y as u16,
            w_px: g.w,
            h_px: g.h,
            x_offset: g.x0,
            y_offset: g.y0,
            advance_px: g.advance,
        });
        pen_x += gw + 1;
        row_h = row_h.max(gh);
    }
    PackedPixelAtlas { r8, map }
}

pub fn pixel_atlas_r8() -> &'static [u8] {
    &PIXEL_ATLAS.get_or_init(build_pixel_atlas).r8
}

pub fn lookup_pixel_glyph(codepoint: u32) -> Option<PixelGlyphEntry> {
    if let Some(&entry) = PIXEL_ATLAS.get_or_init(build_pixel_atlas).map.get(&codepoint) {
        return Some(entry);
    }
    // Fallback direct lookup in MPGT when outside the pre-packed 256x256 sheet.
    let ch = char::from_u32(codepoint)?;
    let g = GlyphTable::builtin().get(ch)?;
    Some(PixelGlyphEntry {
        u_px: u16::MAX,
        v_px: u16::MAX,
        w_px: g.w,
        h_px: g.h,
        x_offset: g.x0,
        y_offset: g.y0,
        advance_px: g.advance,
    })
}

/// Centre-line polygons of the shift arrow and the delete tag, in units of the icon size about its centre.
const SHIFT_ARROW: [(f32, f32); 7] = [(0.0, -0.359), (0.451, 0.072), (0.183, 0.072), (0.183, 0.374), (-0.183, 0.374), (-0.183, 0.072), (-0.451, 0.072)];
const DELETE_TAG: [(f32, f32); 5] = [(-0.410, 0.0), (-0.091, -0.307), (0.403, -0.307), (0.403, 0.307), (-0.091, 0.307)];

/// Evaluates anti-aliased stroke distance for crisp reference keyboard icons (`0x80..0x89` & `0..30`).
pub fn icon_coverage(icon_id: u16, lx: f32, ly: f32, size: f32, scale: f32) -> f32 {
    if size <= 1.0 {
        return 0.0;
    }
    let u = (lx / size) - 0.5;
    let v = (ly / size) - 0.5;
    let stroke = (0.075f32).max(1.2 / (size * scale));
    let seg = |ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
        let ex = bx - ax;
        let ey = by - ay;
        let wx = u - ax;
        let wy = v - ay;
        let t = ((wx * ex + wy * ey) / (ex * ex + ey * ey).max(1.0e-6)).clamp(0.0, 1.0);
        (wx - ex * t).hypot(wy - ey * t)
    };
    // The iOS keycap symbols (`shift`, `shift.fill`, `capslock.fill`, `delete.left`, regular weight at point
    // size `size`): centre lines are rounded polygons, fit to goldens-ios (mean coverage error < 0.013).
    let symbol_stroke = (0.077f32).max(1.2 / (size * scale));
    let shift = |u: f32, v: f32| polygon_sdf(&SHIFT_ARROW, u, v) - 0.030;
    let d = match icon_id {
        0x80 => shift(u, v).abs() - symbol_stroke * 0.5,
        0x81 => shift(u, v) - symbol_stroke * 0.5,
        // A filled arrow at 86 %, raised over a bar.
        0x82 => (shift(u / 0.86, (v + 0.08) / 0.86) * 0.86).min(seg(-0.157, 0.40, 0.157, 0.40) - 0.025) - symbol_stroke * 0.5,
        0x83 => {
            let tag = (polygon_sdf(&DELETE_TAG, u, v) - 0.094).abs();
            let x_d = seg(-0.080, -0.163, 0.246, 0.163).min(seg(-0.080, 0.163, 0.246, -0.163));
            tag.min(x_d) - symbol_stroke * 0.5
        }
        // 0x84 return (bent arrow)
        0x84 => {
            seg(0.26, -0.24, 0.26, 0.06)
                .min(seg(0.26, 0.06, -0.26, 0.06))
                .min(seg(-0.26, 0.06, -0.10, -0.10))
                .min(seg(-0.26, 0.06, -0.10, 0.22))
                - stroke * 0.5
        }
        // 0x85 globe, 0x86 emoji
        0x85 | 0x86 => {
            let ring = (u.hypot(v) - 0.34).abs();
            if icon_id == 0x85 {
                ring.min(seg(-0.33, 0.0, 0.33, 0.0)).min(seg(0.0, -0.33, 0.0, 0.33)) - stroke * 0.45
            } else {
                let eyes = ((u + 0.12).hypot(v + 0.08) - 0.03).min(((u - 0.12).hypot(v + 0.08)) - 0.03);
                let smile = if v > 0.02 { (u.hypot(v - 0.02) - 0.16).abs() } else { 10.0 };
                (ring - stroke * 0.45).min(eyes).min(smile - stroke * 0.45)
            }
        }
        // 0x87 dismiss chevron
        0x87 => seg(-0.22, -0.08, 0.0, 0.14).min(seg(0.0, 0.14, 0.22, -0.08)) - stroke * 0.55,
        // Mew generic icons (paw, heart, star, circle fallback)
        19 => {
            let pad = (u.hypot(v - 0.08) - 0.14).min((u + 0.15).hypot(v + 0.12) - 0.065)
                .min((u - 0.15).hypot(v + 0.12) - 0.065)
                .min(u.hypot(v + 0.18) - 0.065);
            pad
        }
        _ => (u.hypot(v) - 0.30).abs() - stroke * 0.5,
    };
    (0.5 - d * size * scale).clamp(0.0, 1.0)
}

/// Samples reference UI glyph (`atlas_id = 0`) at normalized cell `(u, v)` in `[0..1] x [0..1]`.
/// Uses smooth bilinear + thresholded SDF upsampling over `MPGT` so golden tests are crisp,
/// anti-aliased, and 100% deterministic across macOS, Linux, iOS, and Android.
pub fn sample_ref_glyph(ch: char, u: f32, v: f32, bold: bool) -> f32 {
    ref_glyph(ch).map_or(0.0, |g| sample_glyph(&g, u, v, bold))
}

/// The reference glyph of `ch`: looked up once per character, not once per pixel (parsing the table is the dearest
/// thing a text pixel can do).
pub fn ref_glyph(ch: char) -> Option<meowpuut_glyph::glyphs::Glyph<'static>> {
    GlyphTable::builtin().get(ch)
}

/// [`sample_ref_glyph`] on a glyph already looked up.
pub fn sample_glyph(g: &meowpuut_glyph::glyphs::Glyph<'_>, u: f32, v: f32, bold: bool) -> f32 {
    if g.w == 0 || g.h == 0 {
        return 0.0;
    }
    let adv = f32::from(g.advance.max(1));
    let px = u * adv - f32::from(g.x0);
    let py = v * 12.0 - (9.0 - f32::from(g.y0));
    if px < -1.0 || py < -1.0 || px > f32::from(g.w) + 1.0 || py > f32::from(g.h) + 1.0 {
        return 0.0;
    }
    let fx = px - 0.5;
    let fy = py - 0.5;
    let x0 = fx.floor() as i32;
    let y0 = fy.floor() as i32;
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let bit = |x: i32, y: i32| -> f32 {
        if x < 0 || y < 0 || x >= i32::from(g.w) || y >= i32::from(g.h) {
            0.0
        } else if g.bit(x as u32, y as u32) {
            1.0
        } else {
            0.0
        }
    };
    let b00 = bit(x0, y0);
    let b10 = bit(x0 + 1, y0);
    let b01 = bit(x0, y0 + 1);
    let b11 = bit(x0 + 1, y0 + 1);
    let val = (b00 * (1.0 - tx) + b10 * tx) * (1.0 - ty) + (b01 * (1.0 - tx) + b11 * tx) * ty;
    let lo = if bold { 0.24 } else { 0.34 };
    let hi = if bold { 0.58 } else { 0.66 };
    ((val - lo) / (hi - lo)).clamp(0.0, 1.0)
}

/// Deterministic reference silhouette + colouring for `CAT (0x0C)`:
/// - `who == 0` (米米莫): black coat (`#1F1E24`), bright yellow eyes (`#F4C842`)
/// - `who == 1` (莫莫): cream colour-point body (`#F5ECD8`), warm brown mask/ears (`#6B4B3A`), blue eyes (`#4D94E6`)
/// Returns straight-alpha `0xRRGGBBAA` (`0` outside).
pub fn sample_cat(who: u8, _pose: u8, u: f32, v: f32) -> u32 {
    let x = (u - 0.5) * 2.0;
    let y = (v - 0.5) * 2.0;
    // Seated cat: rounded body + head + two pointed ears.
    let body = (x / 0.52).hypot((y - 0.28) / 0.46) - 1.0;
    let head = (x / 0.44).hypot((y + 0.20) / 0.36) - 1.0;
    let ear_l = ((x + 0.26) / 0.16).hypot((y + 0.52) / 0.22) - 1.0;
    let ear_r = ((x - 0.26) / 0.16).hypot((y + 0.52) / 0.22) - 1.0;
    let d = body.min(head).min(ear_l).min(ear_r);
    if d > 0.04 {
        return 0;
    }
    let cov = ((0.04 - d) * 25.0).clamp(0.0, 1.0);
    let a = (cov * 255.0).round() as u32;
    let eye_l = (x + 0.15).hypot(y + 0.20) < 0.075;
    let eye_r = (x - 0.15).hypot(y + 0.20) < 0.075;
    let rgb: u32 = if who == 0 {
        // 米米莫: black coat, yellow eyes
        if eye_l || eye_r { 0xF4C842 } else { 0x1F1E24 }
    } else {
        // 莫莫: cream colour-point, brown mask/ears, blue eyes
        if eye_l || eye_r {
            0x4D94E6
        } else if ear_l < 0.0 || ear_r < 0.0 || x.hypot(y + 0.16) < 0.24 {
            0x6B4B3A
        } else {
            0xF5ECD8
        }
    };
    (rgb << 8) | a
}
