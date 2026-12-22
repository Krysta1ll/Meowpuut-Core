//! 字景 into `MDL1` (`docs/mew/MDL1.md` §3; normative: `docs/mew/LANGUAGE.md` §16.4):
//! a [`Sink`] that writes the binary draw list both keyboards and Nyadeco replay, and the
//! scene table behind Mew's `draw.field` (`meowpuut-script`, `limits::FIELD_*`).
//!
//! The lowering is the one `meowpuut-kdl` used inline: glyphs batch into `GLYPH_RUN`
//! (pixel atlas, family 4) per (size, colour, weight); one- and two-point dither dots on
//! their own grid pack into `PIXEL_BITS` tiles of at most 64 × 64 cells; other blocks are
//! `RECT`; an erase is `RECT` in `Clear` blend inside `PUSH..POP`. Painting order is kept:
//! a batch is flushed before any instruction of another kind, and a run of dots is cut where
//! it would paint a cell twice (「海」 does, with translucent colours: packing such a run by
//! colour changed the picture), so the replayed frame is the engine's own, pixel for pixel.
//!
//! [`Mdl1`] owns every buffer it needs and reuses them frame after frame: after the first
//! frame of a scene, drawing the next one allocates nothing.

use crate::engine::Engine;
use crate::scape::Tear;
use crate::sink::Sink;

const MAGIC: [u8; 4] = *b"MDL1";
const VERSION: u16 = 1;

const OP_RECT: u8 = 0x02;
const OP_PUSH: u8 = 0x10;
const OP_POP: u8 = 0x11;
const OP_GLYPH_RUN: u8 = 0x45;
const OP_PIXEL_BITS: u8 = 0x46;
const OP_BLEND_MODE: u8 = 0x47;
const BLEND_CLEAR: u8 = 1;

/// Glyphs in one `GLYPH_RUN` before it is cut (the wire allows 4096).
const RUN_MAX: usize = 2048;
/// Side of a `PIXEL_BITS` tile, in cells.
const TILE: u32 = 64;
/// Grid origin offset (in grid cells) so negative dot coordinates down to `-2 * TILE * size` align cleanly to tiles.
const DOT_ORIGIN: i32 = 2 * TILE as i32;
/// `GLYPH_RUN.atlas_id` of the pixel atlas and the family the replayers map to it.
const ATLAS_PIXEL: u8 = 1;
const FAMILY_PIXEL: u8 = 4;

/// What a field scene is drawn from: one of the twelve shipped places, or a web place
/// composed over a shipped base by its `@meow 8.0` scene script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldBase {
    /// Index into [`crate::scenes::ALL`]; 「海」 is 1 and draws exactly as shipped.
    Shipped(usize),
    /// A web-only place: the shipped base it is composed over; its own layers,
    /// stamps and compositions live in its scene script.
    Web { base: usize },
}

/// Every `draw.field` scene, in the wire order of `meowpuut-script`'s `FIELD_SCENE`
/// (the slug is the enum value a script writes).
pub const FIELD_SCENES: [(&str, FieldBase); 22] = [
    ("hills", FieldBase::Shipped(0)),
    ("sea", FieldBase::Shipped(1)),
    ("street", FieldBase::Shipped(2)),
    ("bamboo", FieldBase::Shipped(3)),
    ("snow", FieldBase::Shipped(4)),
    ("moon", FieldBase::Shipped(5)),
    ("fuji", FieldBase::Shipped(6)),
    ("hong-kong", FieldBase::Shipped(7)),
    ("volcano", FieldBase::Shipped(8)),
    ("desert", FieldBase::Shipped(9)),
    ("maple", FieldBase::Shipped(10)),
    ("lunar", FieldBase::Shipped(11)),
    ("estuary-scroll", FieldBase::Web { base: 1 }),
    ("rift-valley", FieldBase::Web { base: 1 }),
    ("dawn-ferry", FieldBase::Web { base: 1 }),
    ("dusk-bridge", FieldBase::Web { base: 1 }),
    ("rain-window", FieldBase::Web { base: 2 }),
    ("winter-platform", FieldBase::Web { base: 4 }),
    ("glyph-galaxy", FieldBase::Web { base: 5 }),
    ("day-poster", FieldBase::Web { base: 1 }),
    ("night-poster", FieldBase::Web { base: 5 }),
    ("first-line", FieldBase::Web { base: 0 }),
];

/// The field scene a script names, by its slug.
#[must_use]
pub fn field_scene(slug: &str) -> Option<FieldBase> {
    FIELD_SCENES.iter().find(|(s, _)| *s == slug).map(|&(_, b)| b)
}

impl FieldBase {
    /// The shipped place the engine draws.
    #[must_use]
    pub const fn place(self) -> usize {
        match self {
            FieldBase::Shipped(i) | FieldBase::Web { base: i } => i,
        }
    }
}

/// The list grew past what one `MDL1` header can count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mdl1Error {
    TooManyOps(u32),
    TooManyBytes(usize),
}

impl std::fmt::Display for Mdl1Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooManyOps(n) => write!(f, "字景 MDL1 list has {n} ops, over 65535"),
            Self::TooManyBytes(n) => write!(f, "字景 MDL1 list is {n} bytes, over u32"),
        }
    }
}

impl std::error::Error for Mdl1Error {}

/// One dither dot: grid size in points, RGBA colour, grid cell.
#[derive(Clone, Copy)]
struct Dot {
    size: u8,
    color: u32,
    gx: u32,
    gy: u32,
}

impl Dot {
    /// Tiles of one (size, colour) are written in (column, row) order of the tile grid.
    fn key(self) -> (u8, u32, u32, u32) {
        (self.size, self.color, self.gx / TILE, self.gy / TILE)
    }
}

/// `0xAARRGGBB` (the model's colours) to `MDL1`'s straight `0xRRGGBBAA`.
const fn rgba(argb: u32) -> u32 {
    (argb << 8) | (argb >> 24)
}

/// `GLYPH_RUN.weight` from the model's CSS weight.
const fn weight(css: u16) -> u8 {
    if css >= 700 {
        3
    } else if css >= 500 {
        2
    } else {
        1
    }
}

/// The `MDL1` writer: a [`Sink`] whose buffers outlive the frame.
#[derive(Default)]
pub struct Mdl1 {
    buf: Vec<u8>,
    ops: u32,
    /// Coordinates are clamped to ± this (4 × the larger view side), as every `MDL1` encoder does.
    lim: f32,
    /// Added to every coordinate: where the field stands in the view.
    off: (f64, f64),
    run: Vec<(u32, f32, f32)>,
    run_key: (i32, u32, u16),
    dots: Vec<Dot>,
    dots_erase: bool,
    /// The cells the pending dots paint, one bit each, per grid size (1 pt, 2 pt, 3 pt), rows of `cols[i]`.
    taken: [Vec<u64>; 3],
    cols: [u32; 3],
}

impl Mdl1 {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a rectangle in view coordinates packs into `OP_PIXEL_BITS` (1 pt, 2 pt, or 3 pt aligned square).
    #[must_use]
    pub fn is_dot(x: f64, y: f64, w: f64, h: f64) -> bool {
        if w != h || !(w == 1.0 || w == 2.0 || w == 3.0) {
            return false;
        }
        let min_coord = -f64::from(DOT_ORIGIN) * w;
        let max_coord = 16384.0 * w;
        x >= min_coord && y >= min_coord && x <= max_coord && y <= max_coord && x % w == 0.0 && y % w == 0.0
    }

    /// Starts a list for a view of `w` × `h` points, keeping the buffers' capacity.
    pub fn begin(&mut self, view_w: f64, view_h: f64) {
        let (vw, vh) = ((view_w as f32).clamp(1.0, 8191.0), (view_h as f32).clamp(1.0, 8191.0));
        self.buf.clear();
        self.run.clear();
        self.dots.clear();
        self.dots_erase = false;
        self.ops = 0;
        self.off = (0.0, 0.0);
        self.lim = 4.0 * vw.max(vh);
        for (i, size) in [1.0f32, 2.0, 3.0].into_iter().enumerate() {
            self.cols[i] = (vw / size).ceil() as u32;
            let cells = self.cols[i] as usize * (vh / size).ceil() as usize;
            self.taken[i].clear();
            self.taken[i].resize(cells.div_ceil(64), 0);
        }
        self.buf.extend_from_slice(&MAGIC);
        self.buf.extend_from_slice(&VERSION.to_le_bytes());
        self.buf.extend_from_slice(&[0; 6]);
        self.buf.extend_from_slice(&((vw * 8.0).round() as u16).to_le_bytes());
        self.buf.extend_from_slice(&((vh * 8.0).round() as u16).to_le_bytes());
    }

    /// Draws `eng`'s scene as a field whose top-left corner is (`x`, `y`) in the view
    /// (Mew's `draw.field`; the engine's layout gives its size). The tear is returned
    /// for the host to apply, as [`Engine::draw_scene`] does.
    pub fn field(&mut self, eng: &mut Engine, x: f64, y: f64) -> Option<Tear> {
        self.off = (x, y);
        let tear = eng.draw_scene(self);
        self.flush();
        self.off = (0.0, 0.0);
        tear
    }

    /// Closes the list and patches its header: the bytes to hand to a replayer or to
    /// `Encoder::append_list`.
    pub fn finish(&mut self) -> Result<&[u8], Mdl1Error> {
        self.flush();
        let ops = u16::try_from(self.ops).map_err(|_| Mdl1Error::TooManyOps(self.ops))?;
        let len = u32::try_from(self.buf.len()).map_err(|_| Mdl1Error::TooManyBytes(self.buf.len()))?;
        self.buf[6..8].copy_from_slice(&ops.to_le_bytes());
        self.buf[8..12].copy_from_slice(&len.to_le_bytes());
        Ok(&self.buf)
    }

    fn flush(&mut self) {
        self.flush_run();
        self.flush_dots();
    }

    fn coord(&self, v: f64) -> f32 {
        let v = v as f32;
        if v.is_finite() { v.clamp(-self.lim, self.lim) } else { 0.0 }
    }

    fn op(&mut self, opcode: u8, size: u16) {
        self.ops += 1;
        self.buf.extend_from_slice(&[opcode, 0]);
        self.buf.extend_from_slice(&size.to_le_bytes());
    }

    fn f32s(&mut self, vs: &[f32]) {
        for v in vs {
            self.buf.extend_from_slice(&v.to_le_bytes());
        }
    }

    fn put_rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: u32) {
        let (x, y) = (self.coord(x), self.coord(y));
        let (w, h) = (self.coord(w).max(0.0), self.coord(h).max(0.0));
        self.op(OP_RECT, 24);
        self.f32s(&[x, y, w, h]);
        self.buf.extend_from_slice(&color.to_le_bytes());
    }

    fn flush_run(&mut self) {
        if self.run.is_empty() {
            return;
        }
        let (size, ink, css) = self.run_key;
        let n = self.run.len();
        self.op(OP_GLYPH_RUN, (28 + 12 * n) as u16);
        self.f32s(&[(size.max(4) as f32).min(96.0)]);
        self.buf.extend_from_slice(&rgba(ink).to_le_bytes());
        self.buf.extend_from_slice(&0u32.to_le_bytes());
        self.buf.extend_from_slice(&[ATLAS_PIXEL, FAMILY_PIXEL, weight(css), 0]);
        self.buf.extend_from_slice(&(n as u16).to_le_bytes());
        self.buf.extend_from_slice(&1u16.to_le_bytes());
        self.f32s(&[0.0]);
        for i in 0..n {
            let (cp, x, y) = self.run[i];
            self.buf.extend_from_slice(&cp.to_le_bytes());
            self.f32s(&[x, y]);
        }
        self.run.clear();
    }

    fn flush_dots(&mut self) {
        if self.dots.is_empty() {
            return;
        }
        let erase = self.dots_erase;
        let mut dots = std::mem::take(&mut self.dots);
        dots.sort_unstable_by_key(|d| d.key());
        if erase {
            self.op(OP_PUSH, 4);
            self.op(OP_BLEND_MODE, 8);
            self.buf.extend_from_slice(&[BLEND_CLEAR, 0, 0, 0]);
        }
        for tile in dots.chunk_by(|a, b| a.key() == b.key()) {
            self.put_tile(tile);
        }
        if erase {
            self.op(OP_POP, 4);
        }
        for d in &dots {
            if let Some((i, bit)) = self.cell(d.size, d.gx, d.gy) {
                self.taken[i][bit / 64] &= !(1 << (bit % 64));
            }
        }
        dots.clear();
        self.dots = dots;
    }

    fn push_dot(&mut self, x: f64, y: f64, w: f64, color: u32, erase: bool) {
        self.flush_run();
        if !self.dots.is_empty() && self.dots_erase != erase {
            self.flush_dots();
        }
        self.dots_erase = erase;
        let s = w as i32;
        let (vx, vy) = ((x / w) as i32, (y / w) as i32);
        let (gx, gy) = ((vx + DOT_ORIGIN) as u32, (vy + DOT_ORIGIN) as u32);
        if let Some((i, bit)) = self.cell(w as u8, gx, gy) {
            // The flush sorts dots, so any pending dot covering the same view-coordinate region must be written first.
            let (px0, px1) = (vx * s, (vx + 1) * s);
            let (py0, py1) = (vy * s, (vy + 1) * s);
            let other = (1i32..=3).any(|os| {
                let (ox0, ox1) = (px0 / os, (px1 - 1) / os);
                let (oy0, oy1) = (py0 / os, (py1 - 1) / os);
                (oy0..=oy1).any(|oy| (ox0..=ox1).any(|ox| self.is_taken(os as u8, (ox + DOT_ORIGIN) as u32, (oy + DOT_ORIGIN) as u32)))
            });
            if other || self.taken[i][bit / 64] & (1 << (bit % 64)) != 0 {
                self.flush_dots();
            }
            self.taken[i][bit / 64] |= 1 << (bit % 64);
        }
        self.dots.push(Dot { size: w as u8, color, gx, gy });
    }

    /// The grid and bit of a dot's cell, or `None` outside the view (such dots are never cut).
    fn cell(&self, size: u8, gx: u32, gy: u32) -> Option<(usize, usize)> {
        let (vx, vy) = (gx as i32 - DOT_ORIGIN, gy as i32 - DOT_ORIGIN);
        if vx < 0 || vy < 0 {
            return None;
        }
        let i = usize::from(size - 1);
        let (vx, vy) = (vx as u32, vy as u32);
        let bit = vy as usize * self.cols[i] as usize + vx as usize;
        (vx < self.cols[i] && bit / 64 < self.taken[i].len()).then_some((i, bit))
    }

    fn is_taken(&self, size: u8, gx: u32, gy: u32) -> bool {
        self.cell(size, gx, gy).is_some_and(|(i, bit)| self.taken[i][bit / 64] & (1 << (bit % 64)) != 0)
    }

    /// One `PIXEL_BITS` op, trimmed to the tile's dots.
    fn put_tile(&mut self, tile: &[Dot]) {
        let (x0, y0, x1, y1) = tile.iter().fold((u32::MAX, u32::MAX, 0, 0), |(a, b, c, d), t| {
            (a.min(t.gx), b.min(t.gy), c.max(t.gx), d.max(t.gy))
        });
        let (cols, rows) = (x1 - x0 + 1, y1 - y0 + 1);
        let need = (cols * rows).div_ceil(8) as usize;
        let padded = (need + 3) & !3;
        let s = f64::from(tile[0].size);
        let (x, y) = (self.coord(f64::from(x0 as i32 - DOT_ORIGIN) * s), self.coord(f64::from(y0 as i32 - DOT_ORIGIN) * s));
        self.op(OP_PIXEL_BITS, (28 + padded) as u16);
        self.f32s(&[x, y, s as f32]);
        self.buf.extend_from_slice(&tile[0].color.to_le_bytes());
        self.buf.extend_from_slice(&0u32.to_le_bytes());
        self.buf.extend_from_slice(&[cols as u8, rows as u8, 0, 0]);
        let bits = self.buf.len();
        self.buf.resize(bits + padded, 0);
        for d in tile {
            let i = ((d.gy - y0) * cols + (d.gx - x0)) as usize;
            self.buf[bits + i / 8] |= 0x80 >> (i % 8);
        }
    }
}

impl Sink for Mdl1 {
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: u32) {
        let (x, y) = (x + self.off.0, y + self.off.1);
        if Self::is_dot(x, y, w, h) {
            self.push_dot(x, y, w, rgba(color), false);
            return;
        }
        self.flush();
        self.put_rect(x, y, w, h, rgba(color));
    }

    fn text(&mut self, ch: char, cx: f64, cy: f64, size: i32, _mono: bool, color: u32, weight: u16) {
        self.flush_dots();
        let key = (size, color, weight);
        if key != self.run_key || self.run.len() >= RUN_MAX {
            self.flush_run();
            self.run_key = key;
        }
        let (x, y) = (self.coord(cx + self.off.0), self.coord(cy + self.off.1));
        self.run.push((ch as u32, x, y));
    }

    fn erase(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let (x, y) = (x + self.off.0, y + self.off.1);
        if Self::is_dot(x, y, w, h) {
            self.push_dot(x, y, w, 0x0000_00FF, true);
            return;
        }
        self.flush();
        self.op(OP_PUSH, 4);
        self.op(OP_BLEND_MODE, 8);
        self.buf.extend_from_slice(&[BLEND_CLEAR, 0, 0, 0]);
        self.put_rect(x, y, w, h, 0x0000_00FF);
        self.op(OP_POP, 4);
    }

    fn layer_end(&mut self) {
        self.flush();
    }
}
