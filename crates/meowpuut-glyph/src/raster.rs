//! The picture in pixels: a [`Sink`] that draws the model's instructions into a buffer at a whole
//! number of device pixels a point (`k`, FINAL.md §3's rule), with the type from the 1-bit table
//! ([`crate::glyphs`]). Nothing here asks the system for a font, reads a file or panics.
//!
//! * **Pixels** are premultiplied ARGB, one `u32` a pixel (`0xAARRGGBB`), rows top first. In memory
//!   (little endian) that is B, G, R, A: what a Windows layered window (`UpdateLayeredWindow`, a
//!   32-bit DIB) and a macOS `CGImage` with `premultipliedFirst | byteOrder32Little` take as they are.
//!   [`Canvas::to_rgba8`] gives straight RGBA for a PNG.
//! * **Rounding.** Every coordinate is first snapped to a whole point, `floor(v + 0.5)` (the
//!   model's own `round`, JavaScript's `Math.round`), and only then multiplied by `k`. A `Rect`
//!   covers points `round(x) .. round(x + w)` across and `round(y) .. round(y + h)` down, both edges
//!   rounded the same way, so neighbours meet without a seam or an overlap. The first-version picture
//!   emits whole points only (measured over every place, level and effect), so the snap changes
//!   nothing today; it is there so that a stray half point can never put a pixel off the `k` grid.
//!   Rects and erases at `k` are exactly the ones at 1 enlarged `k` times (tested).
//! * **Type** ([`TypeScale`]). `Text` is one glyph centred on its point: centred across on its
//!   advance, and down on the body of a full-width character (11 pixels, 9 of them above the
//!   baseline). The font is only ever drawn at a whole multiple `j` of its 12 pixels, each bit a
//!   whole square, so no fractional size can reach the blitter.
//!   - [`TypeScale::Device`] (the default): the glyph's size in device pixels, `size·k`, decides.
//!     From 12 up it is drawn at the largest multiple of 12 that fits in `size·k` ([`fit_multiple`]:
//!     6 point type is exact at `k` = 2, 4 point type at 3, and 10 or 11 point type at 2 is 12 pixels,
//!     not 24): a glyph is never larger than the cell the model set it in, so near land stays dense,
//!     small type in small, even pixels, as the prototype's type of that size is. (The nearest multiple
//!     drew an 11 point glyph at `k` = 2 at 24 pixels in bits of two, half again its cell, and the near
//!     land read as large black type.) A size that was not a multiple is counted in
//!     [`Stats::size_violations`]. Below 12 device pixels no glyph of the
//!     font can be drawn, so the glyph is drawn as its tone instead ([`Stats::toned`]): its em square
//!     (`size·k` pixels a side, on the same centre) in its colour, screened on the 4×4 Bayer pattern
//!     the model's screens use ([`crate::noise::bayer`], anchored to the picture's device pixels) to the
//!     share of the 12 pixel em its bitmap inks. Far type then reads as texture, as the prototype's
//!     tiny antialiased type does at 1×, and nothing is enlarged. The type is therefore not
//!     `k`-invariant: a glyph of `size` at `k` is the glyph of `size·k` at 1 (tested).
//!   - [`TypeScale::Points`]: the size in points decides (12, 24…; anything else drawn at the
//!     nearest, at least 12, and counted), each bit `j·k` pixels: the frame at `k` is exactly the
//!     frame at 1 enlarged, but the model's 4 to 8 point type comes out two to three times too large.
//!
//!   The keys' own type ([`Canvas::key_type`]) is never a tone: below 12 device pixels it is drawn at
//!   12. `mono` and `weight` are not used (one pixel face: a single centred glyph does not need a
//!   monospaced advance). A character the table lacks draws nothing and is counted
//!   ([`Stats::missing_glyphs`]).
//! * **Colour.** Source-over with straight-alpha ARGB sources; an opaque source is written as it is.
//!   `Erase` writes transparent pixels.
//! * **`LayerEnd`**: the canvas draws every instruction at once, so there is nothing to flush; it
//!   is counted.
//! * **The side outputs.** [`Canvas::apply_tear`] tears the finished scene (before the keys' own type,
//!   which stays whole); [`Canvas::key_type`] draws the keys' and candidates' type with its paper halo,
//!   cut out of the sun or moon where it lies on it ([`DiscCut`]).

use crate::glyphs::{Glyph, GlyphTable};
use crate::noise::bayer;
use crate::scape::{DiscInfo, Tear};
use crate::sink::{DisplayList, DrawOp, Sink};
use crate::theme::Colors;

/// The largest `k`.
pub const MAX_K: u32 = 16;
/// The largest side of a canvas, in device pixels.
pub const MAX_SIDE: u32 = 16_384;
/// The largest multiple of 12 pixels a glyph is drawn at.
pub const MAX_TYPE_MULTIPLE: i64 = 16;
/// Past this, a coordinate in points is read as this (far off every canvas, and no product overflows).
const FAR: f64 = (1u64 << 40) as f64;

/// How a glyph's size is held to whole multiples of the font's 12 pixels (see the module documentation).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TypeScale {
    /// The size in device pixels (`size · k`): 12, 24, 36…, and below 12 the glyph's tone.
    #[default]
    Device,
    /// The size in points: 12, 24, 36… (one pixel of the font is one point at `j` = 1), never a
    /// tone: the frame at `k` is the frame at 1 enlarged.
    Points,
}

/// What the canvas has drawn, and what it had to correct.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub rects: u64,
    pub texts: u64,
    pub erases: u64,
    pub layers: u64,
    /// Glyphs whose size was not a whole multiple of 12 and were drawn at the nearest one.
    pub size_violations: u64,
    /// Glyphs under 12 device pixels, drawn as their tone ([`TypeScale::Device`]).
    pub toned: u64,
    /// Glyphs the table does not have: drawn as nothing.
    pub missing_glyphs: u64,
    /// Instructions with a coordinate that is not a number: drawn as nothing.
    pub not_numbers: u64,
}

/// Where a glyph lands: the top-left of its ink and the side of one of its bits, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub left: i64,
    pub top: i64,
    pub block: i64,
}

/// How one glyph is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// Its bitmap; `exact`: the size asked for was a whole multiple of 12.
    Bitmap { at: Placement, exact: bool },
    /// Its tone: the em square `side` device pixels across at (`left`, `top`), screened.
    Tone { left: i64, top: i64, side: i64 },
}

/// The keys' type on the sun or moon: where a pixel of a character lies on the disc it is `lit`
/// and has no halo (or the `edge` colour, on the Earth), so the character is cut out of the disc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiscCut {
    /// Centre and radius, in points.
    pub x: f64,
    pub y: f64,
    pub r: f64,
    pub lit: u32,
    pub edge: Option<u32>,
    /// The disc's own colour: a pixel shows the disc only if it is still this colour (nothing of the
    /// land was drawn over it). `None` (the Earth, in many colours): the circle alone decides.
    pub color: Option<u32>,
}

impl DiscCut {
    /// From the engine's disc ([`crate::Engine::disc`]). `crescent`: the place's disc is a new moon
    /// (`Scape::preset().sky.disc`), which nothing is cut out of, as in the prototype.
    #[must_use]
    pub fn new(disc: &DiscInfo, colors: Colors, dark: bool, crescent: bool) -> Option<Self> {
        if crescent || disc.r.is_nan() || disc.r <= 3.0 {
            return None;
        }
        let color = if disc.earth {
            None
        } else if disc.hue != 0 {
            Some(disc.hue)
        } else if disc.sun && !dark {
            Some(colors.red)
        } else {
            Some(colors.ink)
        };
        let (lit, edge) = if disc.earth { (0xFFFF_FFFF, Some(0xFF0B_1E3F)) } else { (colors.paper, None) };
        // three points in from the rim, as the prototype: the rim's stair-steps are never cut
        Some(Self { x: disc.x, y: disc.y, r: disc.r - 3.0, lit, edge, color })
    }
}

/// The prototype's halo round the keys' type: every bit within √10 bits of a set one.
const HALO: [(i64, i64); 36] = {
    let mut out = [(0, 0); 36];
    let mut n = 0;
    let mut a = -3;
    while a <= 3 {
        let mut b = -3;
        while b <= 3 {
            if (a != 0 || b != 0) && a * a + b * b <= 10 {
                out[n] = (a, b);
                n += 1;
            }
            b += 1;
        }
        a += 1;
    }
    out
};

/// `v` snapped to a whole point (`None` for not a number).
#[must_use]
pub fn snap(v: f64) -> Option<i64> {
    if v.is_nan() {
        None
    } else {
        Some((v + 0.5).floor().clamp(-FAR, FAR) as i64)
    }
}

/// The multiple of 12 pixels `size` is drawn at, and whether it was one already.
#[must_use]
pub fn type_multiple(size: i64) -> (i64, bool) {
    let j = if size <= 0 { 1 } else { ((size + 6) / 12).clamp(1, MAX_TYPE_MULTIPLE) };
    (j, size == 12 * j)
}

/// The multiple of 12 pixels the picture's type is drawn at by device pixels ([`TypeScale::Device`]):
/// the largest that fits in `device` pixels, at least 1 (below 12 the picture draws the glyph's tone
/// instead, see [`Canvas::mark`]), and whether `device` was one already.
#[must_use]
pub fn fit_multiple(device: i64) -> (i64, bool) {
    let j = (device / 12).clamp(1, MAX_TYPE_MULTIPLE);
    (j, device == 12 * j)
}

/// A premultiplied source over a premultiplied destination.
#[must_use]
pub fn over_premultiplied(src: u32, dst: u32) -> u32 {
    let a = src >> 24;
    if a == 255 {
        return src;
    }
    if a == 0 && src == 0 {
        return dst;
    }
    let ia = 255 - a;
    let mix = |shift: u32| -> u32 { ((src >> shift) & 255) + (((dst >> shift) & 255) * ia + 127) / 255 };
    (mix(24).min(255) << 24) | (mix(16).min(255) << 16) | (mix(8).min(255) << 8) | mix(0).min(255)
}

/// A straight ARGB colour, premultiplied.
#[must_use]
pub fn premultiply(argb: u32) -> u32 {
    let a = argb >> 24;
    if a == 255 {
        return argb;
    }
    let ch = |shift: u32| (((argb >> shift) & 255) * a + 127) / 255;
    (a << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

/// A pixel buffer the model draws into.
#[derive(Clone, Debug)]
pub struct Canvas<'t> {
    /// In device pixels.
    pub width: u32,
    pub height: u32,
    /// Device pixels a point.
    pub k: u32,
    /// Premultiplied ARGB, row by row from the top.
    pub pixels: Vec<u32>,
    /// The point at the canvas's top-left (the strip above the keys is at negative y).
    pub origin: (i32, i32),
    pub type_scale: TypeScale,
    pub stats: Stats,
    glyphs: GlyphTable<'t>,
}

impl Canvas<'static> {
    /// A transparent canvas `width × height` points at `k` (1..=[`MAX_K`]) with the crate's glyph table.
    #[must_use]
    pub fn new(width: u32, height: u32, k: u32) -> Self {
        Self::with_table(width, height, k, GlyphTable::builtin())
    }
}

impl<'t> Canvas<'t> {
    /// As [`Canvas::new`], with another table.
    #[must_use]
    pub fn with_table(width: u32, height: u32, k: u32, glyphs: GlyphTable<'t>) -> Self {
        let k = k.clamp(1, MAX_K);
        let w = width.saturating_mul(k).min(MAX_SIDE);
        let h = height.saturating_mul(k).min(MAX_SIDE);
        Self {
            width: w,
            height: h,
            k,
            pixels: vec![0; w as usize * h as usize],
            origin: (0, 0),
            type_scale: TypeScale::default(),
            stats: Stats::default(),
            glyphs,
        }
    }

    /// The same canvas with its top-left at point (`x`, `y`).
    #[must_use]
    pub fn with_origin(mut self, x: i32, y: i32) -> Self {
        self.origin = (x, y);
        self
    }

    /// The glyph table the type comes from.
    #[must_use]
    pub fn glyphs(&self) -> &GlyphTable<'t> {
        &self.glyphs
    }

    /// Every pixel set to `argb` (straight).
    pub fn clear(&mut self, argb: u32) {
        self.pixels.fill(premultiply(argb));
    }

    /// Draws a frame kept as data.
    pub fn replay(&mut self, list: &DisplayList) {
        for op in &list.ops {
            match *op {
                DrawOp::Rect { x, y, w, h, color } => self.rect(x, y, w, h, color),
                DrawOp::Text { ch, cx, cy, size, mono, color, weight } => self.text(ch, cx, cy, size, mono, color, weight),
                DrawOp::Erase { x, y, w, h } => self.erase(x, y, w, h),
                DrawOp::LayerEnd => self.layer_end(),
            }
        }
    }

    /// The premultiplied pixel at (`x`, `y`), or 0 outside.
    #[must_use]
    pub fn pixel(&self, x: i64, y: i64) -> u32 {
        if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            return 0;
        }
        self.pixels.get(y as usize * self.width as usize + x as usize).copied().unwrap_or(0)
    }

    /// Straight RGBA bytes, row by row (for a PNG).
    #[must_use]
    pub fn to_rgba8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for &p in &self.pixels {
            let a = p >> 24;
            let un = |shift: u32| -> u8 { (((p >> shift) & 255) * 255 + a / 2).checked_div(a).map_or(0, |v| v.min(255) as u8) };
            out.extend_from_slice(&[un(16), un(8), un(0), a as u8]);
        }
        out
    }

    /// A rect of whole points, as device pixels `[x0, x1) × [y0, y1)` (not clipped).
    fn device_rect(&self, x: f64, y: f64, w: f64, h: f64) -> Option<(i64, i64, i64, i64)> {
        let k = i64::from(self.k);
        let (ox, oy) = (i64::from(self.origin.0), i64::from(self.origin.1));
        let x0 = snap(x)?;
        let x1 = snap(x + w)?;
        let y0 = snap(y)?;
        let y1 = snap(y + h)?;
        Some(((x0 - ox) * k, (y0 - oy) * k, (x1 - ox) * k, (y1 - oy) * k))
    }

    /// Fills device pixels `[x0, x1) × [y0, y1)`, clipped: `Some(argb)` blended over, `None` erased.
    fn fill(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, color: Option<u32>) {
        let (w, h) = (i64::from(self.width), i64::from(self.height));
        let (x0, x1, y0, y1) = (x0.clamp(0, w), x1.clamp(0, w), y0.clamp(0, h), y1.clamp(0, h));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let stride = self.width as usize;
        for y in y0 as usize..y1 as usize {
            let Some(row) = self.pixels.get_mut(y * stride + x0 as usize..y * stride + x1 as usize) else { continue };
            match color {
                None => row.fill(0),
                Some(c) if c >> 24 == 255 => row.fill(c),
                Some(c) => {
                    let src = premultiply(c);
                    for px in row {
                        *px = over_premultiplied(src, *px);
                    }
                }
            }
        }
    }

    /// How the picture's `glyph` is drawn at `size` centred on (`cx`, `cy`): its bitmap (under
    /// [`TypeScale::Device`] at the largest multiple of 12 that fits, [`fit_multiple`]), or under
    /// [`TypeScale::Device`] below 12 device pixels its tone. `None` for a centre that is not a number.
    #[must_use]
    pub fn mark(&self, glyph: &Glyph, cx: f64, cy: f64, size: i32) -> Option<Mark> {
        let k = i64::from(self.k);
        let device = i64::from(size) * k;
        if self.type_scale == TypeScale::Device && device < 12 {
            let (ox, oy) = (i64::from(self.origin.0), i64::from(self.origin.1));
            let gx = snap(cx * f64::from(self.k))? - ox * k;
            let gy = snap(cy * f64::from(self.k))? - oy * k;
            let side = device.max(0);
            return Some(Mark::Tone { left: gx - side / 2, top: gy - side / 2, side });
        }
        let (at, exact) = self.place_by(glyph, cx, cy, size, true)?;
        Some(Mark::Bitmap { at, exact })
    }

    /// Where `glyph`'s bitmap lands when drawn as the keys' type at `size` centred on (`cx`, `cy`)
    /// (at the nearest multiple of 12, [`type_multiple`]), and whether `size` was a valid one. (Under
    /// [`TypeScale::Device`] a size under 12 device pixels is placed at 12: what the keys' type does;
    /// the picture's type draws its tone instead, and is never larger than asked, see [`Canvas::mark`].)
    #[must_use]
    pub fn place(&self, glyph: &Glyph, cx: f64, cy: f64, size: i32) -> Option<(Placement, bool)> {
        self.place_by(glyph, cx, cy, size, false)
    }

    /// [`Canvas::place`], with the picture's rule for device pixels (`fit`: [`fit_multiple`]) or the keys'.
    fn place_by(&self, glyph: &Glyph, cx: f64, cy: f64, size: i32, fit: bool) -> Option<(Placement, bool)> {
        let k = i64::from(self.k);
        let (ox, oy) = (i64::from(self.origin.0), i64::from(self.origin.1));
        let m = self.glyphs.metrics;
        // (unit: device pixels per step of the grid the centre is snapped to; s: steps per bit)
        let (unit, gx, gy, s, ok) = match self.type_scale {
            TypeScale::Points => {
                let (j, ok) = type_multiple(i64::from(size));
                (k, snap(cx)? - ox, snap(cy)? - oy, j, ok)
            }
            TypeScale::Device => {
                let device = i64::from(size).saturating_mul(k);
                let (j, ok) = if fit { fit_multiple(device) } else { type_multiple(device) };
                (1, snap(cx * f64::from(self.k))? - ox * k, snap(cy * f64::from(self.k))? - oy * k, j, ok)
            }
        };
        let pen = gx - i64::from(glyph.advance) * s / 2;
        let baseline = gy - i64::from(m.body_h) * s / 2 + i64::from(m.body_top) * s;
        let left = pen + i64::from(glyph.x0) * s;
        let top = baseline - i64::from(glyph.y0) * s;
        Some((Placement { left: left * unit, top: top * unit, block: s * unit }, ok))
    }

    /// Stamps the set bits of `glyph` in `color`.
    fn blit(&mut self, glyph: &Glyph, at: Placement, color: u32) {
        let b = at.block;
        for row in 0..u32::from(glyph.h) {
            for col in 0..u32::from(glyph.w) {
                if glyph.bit(col, row) {
                    let x = at.left + i64::from(col) * b;
                    let y = at.top + i64::from(row) * b;
                    self.fill(x, y, x + b, y + b, Some(color));
                }
            }
        }
    }

    /// Screens the em square at (`left`, `top`), `side` pixels across, in `color` to the share of the
    /// 12 pixel em that `glyph` inks, on the Bayer pattern anchored to the picture's device pixels.
    fn tone(&mut self, glyph: &Glyph, left: i64, top: i64, side: i64, color: u32) {
        let em = f64::from(self.glyphs.metrics.em);
        let share = f64::from(glyph.ink()) / (em * em);
        let k = i64::from(self.k);
        let (ox, oy) = (i64::from(self.origin.0) * k, i64::from(self.origin.1) * k);
        for y in top..top + side {
            for x in left..left + side {
                // (the pattern repeats every four pixels, so the wrap to 32 bits changes nothing)
                if bayer((x + ox) as i32, (y + oy) as i32) < share {
                    self.fill(x, y, x + 1, y + 1, Some(color));
                }
            }
        }
    }

    /// The keys' own type (a legend, a candidate): `ch` in `ink` with a `halo` round it, centred on
    /// (`cx`, `cy`) at `size`. With `cut`, each bit that lies on the disc is the disc's other colour
    /// and has no halo, so the character is cut out of the sun (FINAL.md §3, the prototype's
    /// `drawPixOn`). Draw it after the scene and after [`Canvas::apply_tear`].
    #[allow(clippy::too_many_arguments)]
    pub fn key_type(&mut self, ch: char, cx: f64, cy: f64, size: i32, ink: u32, halo: Option<u32>, cut: Option<&DiscCut>) {
        self.stats.texts += 1;
        let Some(g) = self.glyphs.get(ch) else {
            self.stats.missing_glyphs += 1;
            return;
        };
        let Some((at, ok)) = self.place(&g, cx, cy, size) else {
            self.stats.not_numbers += 1;
            return;
        };
        if !ok {
            self.stats.size_violations += 1;
        }
        let set = |c: i64, r: i64| c >= 0 && r >= 0 && c < i64::from(g.w) && r < i64::from(g.h) && g.bit(c as u32, r as u32);
        let b = at.block;
        // decide every bit against the picture as it is, then paint
        let mut paint: Vec<(i64, i64, u32)> = Vec::new();
        for r in -3..i64::from(g.h) + 3 {
            for c in -3..i64::from(g.w) + 3 {
                let on = set(c, r);
                if !on && !HALO.iter().any(|&(a, d)| set(c - a, r - d)) {
                    continue;
                }
                let (x, y) = (at.left + c * b, at.top + r * b);
                let shows = cut.is_some_and(|d| self.disc_shows(d, x, y, b));
                let fill = match (on, shows) {
                    (true, true) => cut.map(|d| d.lit),
                    (true, false) => Some(ink),
                    (false, true) => cut.and_then(|d| d.edge),
                    (false, false) => halo,
                };
                if let Some(f) = fill {
                    paint.push((x, y, f));
                }
            }
        }
        for (x, y, f) in paint {
            self.fill(x, y, x + b, y + b, Some(f));
        }
    }

    /// Whether the disc shows at the bit whose top-left device pixel is (`x`, `y`), `b` wide.
    fn disc_shows(&self, d: &DiscCut, x: i64, y: i64, b: i64) -> bool {
        let k = f64::from(self.k);
        let mx = (x as f64 + b as f64 / 2.0) / k + f64::from(self.origin.0);
        let my = (y as f64 + b as f64 / 2.0) / k + f64::from(self.origin.1);
        let (dx, dy) = (mx - d.x, my - d.y);
        let inside = dx * dx + dy * dy <= d.r * d.r; // (false for a disc that is not a number)
        if !inside {
            return false;
        }
        d.color.is_none_or(|c| self.pixel(x + b / 2, y + b / 2) == premultiply(c))
    }

    /// The glitch: bands of rows shifted sideways (each laid over the picture as it then is), then
    /// one band turned to its negative (the "difference" with white: opaque, each premultiplied
    /// channel `255 − c`). Points, as the model gives them, times `k`.
    pub fn apply_tear(&mut self, tear: &Tear) {
        let k = i64::from(self.k);
        let oy = i64::from(self.origin.1);
        let (w, h) = (i64::from(self.width), i64::from(self.height));
        let stride = self.width as usize;
        for &(y, bh, dx) in &tear.bands {
            let y0 = ((i64::from(y) - oy) * k).clamp(0, h);
            let y1 = ((i64::from(y) + i64::from(bh) - oy) * k).clamp(0, h);
            let dx = i64::from(dx) * k;
            for row in y0..y1 {
                let start = row as usize * stride;
                let Some(line) = self.pixels.get(start..start + stride).map(<[u32]>::to_vec) else { continue };
                for x in 0..w {
                    let sx = x - dx;
                    if (0..w).contains(&sx) {
                        let px = &mut self.pixels[start + x as usize];
                        *px = over_premultiplied(line[sx as usize], *px);
                    }
                }
            }
        }
        let y0 = ((i64::from(tear.negative_y) - oy) * k).clamp(0, h);
        let y1 = ((i64::from(tear.negative_y) + i64::from(tear.negative_h) - oy) * k).clamp(0, h);
        for px in self.pixels.get_mut(y0 as usize * stride..y1 as usize * stride).into_iter().flatten() {
            *px = 0xFF00_0000 | (!*px & 0x00FF_FFFF);
        }
    }
}

impl Sink for Canvas<'_> {
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: u32) {
        self.stats.rects += 1;
        match self.device_rect(x, y, w, h) {
            Some((x0, y0, x1, y1)) => self.fill(x0, y0, x1, y1, Some(color)),
            None => self.stats.not_numbers += 1,
        }
    }

    fn text(&mut self, ch: char, cx: f64, cy: f64, size: i32, _mono: bool, color: u32, _weight: u16) {
        self.stats.texts += 1;
        let Some(g) = self.glyphs.get(ch) else {
            self.stats.missing_glyphs += 1;
            return;
        };
        match self.mark(&g, cx, cy, size) {
            None => self.stats.not_numbers += 1,
            Some(Mark::Bitmap { at, exact }) => {
                if !exact {
                    self.stats.size_violations += 1;
                }
                self.blit(&g, at, color);
            }
            Some(Mark::Tone { left, top, side }) => {
                self.stats.toned += 1;
                self.tone(&g, left, top, side, color);
            }
        }
    }

    fn erase(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.stats.erases += 1;
        match self.device_rect(x, y, w, h) {
            Some((x0, y0, x1, y1)) => self.fill(x0, y0, x1, y1, None),
            None => self.stats.not_numbers += 1,
        }
    }

    fn layer_end(&mut self) {
        self.stats.layers += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blending_is_source_over_in_premultiplied_pixels() {
        assert_eq!(premultiply(0x80FF_0000), 0x8080_0000);
        assert_eq!(over_premultiplied(0xFF12_3456, 0x8080_8080), 0xFF12_3456);
        assert_eq!(over_premultiplied(0, 0xFF11_2233), 0xFF11_2233);
        // half white over opaque black: mid grey, opaque
        assert_eq!(over_premultiplied(premultiply(0x80FF_FFFF), 0xFF00_0000), 0xFF80_8080);
        // over transparent: the source itself
        assert_eq!(over_premultiplied(premultiply(0x40FF_0000), 0), 0x4040_0000);
        let mut c = Canvas::new(4, 4, 1);
        c.clear(0xFF00_0000);
        c.rect(0.0, 0.0, 4.0, 4.0, 0x80FF_FFFF);
        assert_eq!(c.pixel(1, 1), 0xFF80_8080);
        assert_eq!(&c.to_rgba8()[..4], &[0x80, 0x80, 0x80, 0xFF]);
    }

    #[test]
    fn rects_snap_to_whole_points_and_meet_without_seams() {
        let mut c = Canvas::new(10, 2, 3);
        c.rect(0.0, 0.0, 2.5, 1.0, 0xFF00_00FF); // 0 .. round(2.5) = 3
        c.rect(2.5, 0.0, 2.0, 1.0, 0xFF00_FF00); // 3 .. round(4.5) = 5
        let row: Vec<u32> = (0..30).map(|x| c.pixel(x, 0)).collect();
        assert!(row[..9].iter().all(|&p| p == 0xFF00_00FF));
        assert!(row[9..15].iter().all(|&p| p == 0xFF00_FF00));
        assert!(row[15..].iter().all(|&p| p == 0));
        c.erase(1.0, 0.0, 1.0, 1.0);
        assert_eq!(c.pixel(4, 0), 0);
        // what is not a number, or past every edge, draws nothing and does not panic
        c.rect(f64::NAN, 0.0, 1.0, 1.0, 0xFFFF_FFFF);
        c.rect(-1e300, -1e300, f64::INFINITY, f64::INFINITY, 0xFF12_3456);
        c.erase(f64::INFINITY, 0.0, -5.0, f64::NAN);
        assert_eq!(c.stats.not_numbers, 2);
        assert_eq!(c.pixel(0, 1), 0xFF12_3456, "an infinite rect covers the canvas");
    }

    #[test]
    fn a_torn_band_shifts_and_the_negative_inverts() {
        let mut c = Canvas::new(8, 4, 2);
        c.clear(0xFF00_0000);
        c.rect(0.0, 0.0, 1.0, 4.0, 0xFFFF_FFFF); // a white column at x 0
        c.apply_tear(&Tear { bands: vec![(1, 1, 3)], negative_y: 3, negative_h: 1 });
        assert_eq!(c.pixel(0, 0), 0xFFFF_FFFF, "row 0 untouched");
        assert_eq!(c.pixel(6, 2), 0xFFFF_FFFF, "row 1 (device 2..4) moved 3 points right");
        assert_eq!(c.pixel(0, 2), 0xFFFF_FFFF, "and what was there stays under the shifted copy's edge");
        assert_eq!(c.pixel(0, 6), 0xFF00_0000, "the negative band: white turns black");
        assert_eq!(c.pixel(5, 7), 0xFFFF_FFFF, "and black white");
    }

    #[test]
    fn the_keys_type_is_cut_out_of_the_disc() {
        let t = GlyphTable::builtin();
        if t.get('字').is_none() {
            return; // (the table is tested on its own)
        }
        let colors = Colors::LIGHT;
        let mut c = Canvas::new(80, 40, 2);
        c.clear(colors.paper);
        // a sun at (20, 20), radius 18, in vermilion
        for y in 0..40 {
            for x in 0..40 {
                let (dx, dy) = (f64::from(x) + 0.5 - 20.0, f64::from(y) + 0.5 - 20.0);
                if dx * dx + dy * dy <= 18.0 * 18.0 {
                    c.rect(f64::from(x), f64::from(y), 1.0, 1.0, colors.red);
                }
            }
        }
        let disc = DiscInfo { x: 20.0, y: 20.0, r: 18.0, sun: true, earth: false, hue: 0 };
        let cut = DiscCut::new(&disc, colors, false, false);
        assert!(cut.is_some());
        c.key_type('字', 20.0, 20.0, 12, colors.ink, Some(colors.paper), cut.as_ref());
        c.key_type('字', 60.0, 20.0, 12, colors.ink, Some(colors.paper), cut.as_ref());
        let count = |x0: i64, x1: i64, want: u32| (0..80).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| c.pixel(x, y) == want).count();
        assert_eq!(count(0, 80, colors.ink), 0, "on the sun: no ink");
        assert!(count(0, 80, colors.paper) > 0, "on the sun the character is paper");
        assert!(count(80, 160, colors.ink) > 0, "off it, ink with its halo");
        assert!(DiscCut::new(&disc, colors, false, true).is_none(), "a new moon is not cut");
    }
}
