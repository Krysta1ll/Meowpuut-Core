//! Where the picture goes: a flat list of instructions (平面指令), in points, with
//! ARGB colours (Kotlin `GlyphSink`). The model never sees a pixel; a renderer
//! turns these into an RGBA buffer (see the crate documentation's plan).

/// The receiver of the picture, instruction by instruction, in painting order.
pub trait Sink {
    /// A solid block, `color` ARGB (alpha may be less than opaque).
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: u32);

    /// One glyph, centred on (`cx`, `cy`); `size` in points; `mono`: set in the
    /// monospaced face; `weight` 400 regular, 500, 700 heavy.
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, ch: char, cx: f64, cy: f64, size: i32, mono: bool, color: u32, weight: u16);

    /// Makes the block transparent (the seam thins the paper into what is behind the keyboard).
    fn erase(&mut self, _x: f64, _y: f64, _w: f64, _h: f64) {}

    /// One layer of the picture is finished: a sink that gathers its glyphs to draw them in one go draws them now.
    fn layer_end(&mut self) {}
}

/// One instruction.
#[derive(Clone, Debug, PartialEq)]
pub enum DrawOp {
    Rect { x: f64, y: f64, w: f64, h: f64, color: u32 },
    Text { ch: char, cx: f64, cy: f64, size: i32, mono: bool, color: u32, weight: u16 },
    Erase { x: f64, y: f64, w: f64, h: f64 },
    LayerEnd,
}

/// A sink that keeps every instruction, in order: the frame as data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DisplayList {
    pub ops: Vec<DrawOp>,
}

impl DisplayList {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The solid blocks, as (x, y, w, h, color).
    pub fn rects(&self) -> impl Iterator<Item = (f64, f64, f64, f64, u32)> + '_ {
        self.ops.iter().filter_map(|op| match *op {
            DrawOp::Rect { x, y, w, h, color } => Some((x, y, w, h, color)),
            _ => None,
        })
    }

    /// The glyphs, as (ch, cx, cy, size, color).
    pub fn texts(&self) -> impl Iterator<Item = (char, f64, f64, i32, u32)> + '_ {
        self.ops.iter().filter_map(|op| match *op {
            DrawOp::Text { ch, cx, cy, size, color, .. } => Some((ch, cx, cy, size, color)),
            _ => None,
        })
    }

    /// The erased blocks, as (x, y, w, h).
    pub fn erases(&self) -> impl Iterator<Item = (f64, f64, f64, f64)> + '_ {
        self.ops.iter().filter_map(|op| match *op {
            DrawOp::Erase { x, y, w, h } => Some((x, y, w, h)),
            _ => None,
        })
    }
}

impl Sink for DisplayList {
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: u32) {
        self.ops.push(DrawOp::Rect { x, y, w, h, color });
    }

    fn text(&mut self, ch: char, cx: f64, cy: f64, size: i32, mono: bool, color: u32, weight: u16) {
        self.ops.push(DrawOp::Text { ch, cx, cy, size, mono, color, weight });
    }

    fn erase(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.ops.push(DrawOp::Erase { x, y, w, h });
    }

    fn layer_end(&mut self) {
        self.ops.push(DrawOp::LayerEnd);
    }
}
