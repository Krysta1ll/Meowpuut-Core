//! The 字景 candidate window of the PC (FINAL.md §3; the prototype `design-preview/pc/c-porch`, `makeStrip`,
//! `stripLayout`, `stripQuiet`, `drawStrip`, `drawGameStrip`): a strip of landscape 72 points tall under the caret, in the
//! place the app is in. The sun (by night the moon) stands behind the selected candidate and jumps with ← → Tab in the
//! same frame; the selected word is the sun's reflection on the water, a stepped vermilion block the word is cut out of,
//! with broken light above and below it; expanded (↓), the sun's path runs down the water to the chosen word. The two
//! pixel cats walk the ridge in front of the sun, a step a key (the ground follows 60–160 ms later, when the host calls
//! [`Strip::land`]), and three seconds after the hands stop a bird settles on the selected word (`a-sill`, `?s=cand`).
//! With more contrast or less transparency (the safe drawing) the picture keeps to the sky and is still, the words are
//! on plain paper and the selection is an ink block. In front of a full-screen game it is one line on paper with only
//! the two pairs of eyes at its head ([`Strip::set_game`]).
//!
//! # The words are the platform's
//!
//! Candidates are any text in any script, so the platform sets them with its own text stack in 俐方體 11 (Cubic 11) at
//! 12 px × `k`. [`Strip::set_cells`] takes the widths it measured at 12 px (points) for each candidate's number, its
//! text and the room for the Japanese paw; [`Strip::cells`] gives back where each goes (the pens and the line's
//! baseline), the colours of its number and text and the halo round them. Rust draws everything else, the paw and the
//! reflection block the selected word sits on included. The halo is the prototype's: the text drawn again in the halo
//! colour at every offset `(a, b)·k` device pixels with `0 < a² + b² ≤ 10` (as [`crate::raster::Canvas::key_type`]).
//!
//! # Pixels
//!
//! Every coordinate is a whole point; a display draws at `k` device pixels a point, `k = argmin |12k − 14.5 × scale|`
//! ([`k_for`]: 100 % → 1; 125–200 % → 2; 250 % → 3), the same `k` for the land, the cats and the frame, rasterised by
//! [`Canvas`]. The words are then 12k px, never a fraction of the font's grid.
//!
//! # Three layers, and what a key costs
//!
//! What changes at what moment is kept apart, so a platform can show the strip as three stacked images and redraw only
//! the one that changed ([`Strip::dirty`] says which, after every call that can change one):
//!
//! * [`LAND`]: the paper, the sky, the sun or moon, the land, the ground, the air; thinned round the words (the
//!   prototype's quiet mask) and, in the safe drawing, ruled off under the ridge. Opaque. It changes when the foot comes
//!   down ([`Strip::land`]), when the type turns by itself (twice a second while the cats are awake, then never), when
//!   the sun moves to another word and when the words' room changes.
//! * [`OVER`]: the reflection block, the broken light and the sun's path, the paws and the ⇧ marks, the arrow, the
//!   stepped frame. Transparent elsewhere. It changes with the words and the selection.
//! * [`CATS`]: the cats (their paper margins and shadows) and the bird. Transparent elsewhere. A key that types changes
//!   only this layer: the cats take their step in the same frame.
//!
//! Then the platform's text goes on top. A key that types costs one [`CATS`] render (and an [`OVER`] render when the
//! words changed); [`LAND`] waits for the foot to come down. For ← → Tab, the land with the sun behind each word can be
//! drawn ahead into one long strip ([`Strip::draw_land_frame`], one frame per word side by side) after each land change,
//! so the key only moves the window over that strip by one frame (`contentsRect` on the Mac; a slice of it into the
//! layered window's bitmap on Windows) and renders the small [`OVER`] and [`CATS`] layers. `examples/render_strip.rs`
//! measures each layer.
//!
//! Like the rest of the crate: no clock (ticks and the wall clock are the caller's), no randomness, no file, no
//! `unsafe`, and no input panics (sizes and counts are clamped, widths that are not numbers are zero).

use crate::cats::{self, CatSprite};
use crate::engine::Key;
use crate::noise::{bayer, h2, round};
use crate::pools::Pools;
use crate::raster::{Canvas, MAX_K};
use crate::scape::{HeldDisc, Scape};
use crate::scenes::DiscSpec;
use crate::sink::Sink;
use crate::theme::{Colors, Layout, Poster, Theme, MAX_EXTENT};
use crate::world::{CatId, World};

/// The strip's height, collapsed, in points (the prototype's `ST`).
pub const HEIGHT: f64 = 72.0;
/// Where the ridge the cats walk on lies.
pub const RIDGE: f64 = 38.0;
/// The middle of the first line of words.
pub const ROW: f64 = 55.0;
/// From one line of words to the next, expanded.
pub const ROW_H: f64 = 22.0;
/// The margin inside the frame.
pub const PAD: f64 = 8.0;
/// Between two words.
pub const GAP: f64 = 12.0;
/// The sun's radius.
pub const SUN_R: f64 = 13.0;
/// How the place is framed in the strip (`poster: { ridge, fs: 0.36, disc: 1 }`).
pub const POSTER: Poster = Poster { ridge: RIDGE, fs: 0.36, disc: 1.0 };
/// The narrowest strip.
pub const MIN_WIDTH: f64 = 240.0;
/// The room the prototype gives the Japanese paw after a word (3 points apart, 5 pixels of 2 points).
pub const PAW_W: f64 = 13.0;
/// The room the ⇧ mark takes before each number with 注音.
pub const ZHUYIN_W: f64 = 9.0;
/// Words to a line, expanded.
pub const COLS: usize = 4;
/// The most words the strip lays out.
pub const MAX_CELLS: usize = 64;
/// The widest any one measured width is taken to be.
pub const MAX_CELL_W: f64 = 1024.0;
/// Seconds after the last key before the bird settles.
pub const BIRD_AFTER: f64 = 3.0;
/// How many points a pixel of a cat is.
pub const CAT_PX: f64 = 2.0;
/// The game's one line: its height, and where its first word begins.
pub const GAME_H: f64 = 24.0;
const GAME_X: f64 = 26.0;

/// The layers ([`Strip::dirty`], [`Strip::draw`]), bottom to top.
pub const LAND: u32 = 1;
pub const OVER: u32 = 2;
pub const CATS: u32 = 4;
pub const ALL_LAYERS: u32 = LAND | OVER | CATS;

const PAW: [(f64, f64, f64, f64); 4] = [(1.0, 2.0, 3.0, 2.0), (0.0, 1.0, 1.0, 1.0), (2.0, 0.0, 1.0, 1.0), (4.0, 1.0, 1.0, 1.0)];
const SHIFT1: [&str; 5] = ["..X..", ".X.X.", "X...X", ".X.X.", ".XXX."];
const DOWN: [&str; 3] = ["X...X", ".X.X.", "..X.."];
const UP: [&str; 3] = ["..X..", ".X.X.", "X...X"];
const BIRD: [&str; 4] = ["..XX...", ".XXXX.X", "XXXXXXX", "..X.X.."];
const MUTE_LIGHT: u32 = 0xFF7D_766B;
const MUTE_DARK: u32 = 0xFF7A_756B;
const EYE_MIMI: u32 = 0xFFF3_CF4B;
const EYE_MOMO: u32 = 0xFF8C_C6EE;
const STRIP_DISC: DiscSpec = DiscSpec { x: 0.5, y: 0.5, r: SUN_R / HEIGHT, sun: true, crescent: false, hue: None, earth: false };

/// `k`, the device pixels a point for a display of this scale (FINAL.md §3): the whole number that brings the font's 12
/// pixels nearest to 14.5 points of the system's text (`argmin |12k − 14.5 × scale|`, the smaller on a tie). Not a
/// number, zero or less: 1.
#[must_use]
pub fn k_for(scale: f64) -> u32 {
    if !scale.is_finite() || scale <= 0.0 {
        return 1;
    }
    let want = 14.5 * scale;
    let mut best = 1;
    let mut err = f64::INFINITY;
    for k in 1..=MAX_K {
        let e = (12.0 * f64::from(k) - want).abs();
        if e < err - 1e-9 {
            err = e;
            best = k;
        }
    }
    best
}

/// What the platform measured for one candidate, in points at 12 px (the font's own size, `k` = 1): its number, its
/// text, and the room for the paw after a Japanese word ([`PAW_W`]; 0 for none). Not a number or less than 0 is 0;
/// fractions are rounded up to whole points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CellIn {
    pub number: f64,
    pub text: f64,
    pub paw: f64,
}

/// Where a candidate goes and how it is drawn, in points from the strip's top-left: the cell's left edge `x` (the
/// number's pen, or the ⇧ mark's with 注音), the middle of its line `y`, its width `w`; the pens of its number and text;
/// the left of the paw Rust draws (`None` without one); the baseline of the line (`baseline · k` is a whole device pixel
/// for the strip's `k`); the rectangle a click selects it in; and the colours of its number and text and the halo round
/// them (straight ARGB; `None`: no halo).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub number_x: f64,
    pub text_x: f64,
    pub text_w: f64,
    pub paw_x: Option<f64>,
    pub baseline: f64,
    pub hit: (f64, f64, f64, f64),
    pub selected: bool,
    pub number_color: u32,
    pub text_color: u32,
    pub halo: Option<u32>,
}

/// Lays the words out (the prototype's `stripLayout`, or `drawGameStrip`'s line): the cells, the width and the height.
fn lay_out(input: &[CellIn], expanded: bool, zhuyin: bool, game: bool, min_w: f64) -> (Vec<Cell>, f64, f64) {
    let clean = |v: f64| if v.is_finite() && v > 0.0 { v.min(MAX_CELL_W).ceil() } else { 0.0 };
    let mark = if zhuyin { ZHUYIN_W } else { 0.0 };
    let cell = |c: &CellIn, x: f64, y: f64| {
        let (nw, tw, paw) = (clean(c.number) + mark, clean(c.text), clean(c.paw));
        let text_x = x + nw + 4.0;
        Cell {
            x,
            y,
            w: nw + 4.0 + tw + paw,
            number_x: x + mark,
            text_x,
            text_w: tw,
            paw_x: (paw > 0.0).then_some(text_x + tw + 3.0),
            baseline: y,
            hit: (0.0, 0.0, 0.0, 0.0),
            selected: false,
            number_color: 0,
            text_color: 0,
            halo: None,
        }
    };
    let input = &input[..input.len().min(MAX_CELLS)];
    let mut cells = Vec::with_capacity(input.len());
    let (w, h);
    if game {
        let mut x = GAME_X;
        for c in input {
            let mut it = cell(c, x, GAME_H / 2.0);
            it.hit = (it.x - GAP / 2.0, 0.0, it.w + GAP, GAME_H);
            x += it.w + GAP;
            cells.push(it);
        }
        w = x - GAP + 22.0;
        h = GAME_H;
    } else if !expanded {
        let mut x = PAD + 6.0;
        for c in input {
            let mut it = cell(c, x, ROW);
            it.hit = (it.x - GAP / 2.0, ROW - ROW_H / 2.0, it.w + GAP, ROW_H);
            x += it.w + GAP;
            cells.push(it);
        }
        w = min_w.max(x - GAP + 30.0 + PAD);
        h = HEIGHT;
    } else {
        let widest = input.iter().map(|c| cell(c, 0.0, 0.0).w).fold(30.0, f64::max);
        let col_w = widest + 18.0;
        for (k, c) in input.iter().enumerate() {
            let x = PAD + 6.0 + (k % COLS) as f64 * col_w;
            let y = ROW + (k / COLS) as f64 * ROW_H;
            let mut it = cell(c, x, y);
            it.hit = (x - 9.0, y - ROW_H / 2.0, col_w, ROW_H);
            cells.push(it);
        }
        let lines = input.len().div_ceil(COLS).max(1);
        w = min_w.max(PAD + 6.0 + COLS as f64 * col_w - 18.0 + 30.0 + PAD);
        h = HEIGHT + (lines - 1) as f64 * ROW_H + 6.0;
    }
    (cells, w.min(MAX_EXTENT), h.min(MAX_EXTENT))
}

/// The line's baseline in points for a line whose middle is `mid` at `k`: the full-width body (11 pixels, 9 above the
/// baseline) centred on the middle, as the crate's own type is ([`Canvas::key_type`]).
#[must_use]
pub fn baseline(mid: f64, k: u32) -> f64 {
    let k = i64::from(k.clamp(1, MAX_K));
    let gy = crate::raster::snap(mid * k as f64).unwrap_or(0);
    (gy - (11 * k) / 2 + 9 * k) as f64 / k as f64
}

/// The land thins round the words (the prototype's `stripQuiet`): one value for each block of two points.
fn quiet_mask(cells: &[Cell], w: f64, h: f64) -> (Vec<f32>, usize, usize) {
    let mw = (w / 2.0).ceil().max(0.0) as usize + 8;
    let mh = (h / 2.0).ceil().max(0.0) as usize + 8;
    let mut m = vec![1.0f32; mw * mh];
    for c in cells {
        let y0 = ((c.y - 16.0) / 2.0).floor() as i64;
        let y1 = ((c.y + 16.0) / 2.0).ceil() as i64;
        let x0 = ((c.x - 14.0) / 2.0).floor() as i64;
        let x1 = ((c.x + c.w + 14.0) / 2.0).ceil() as i64;
        for y in y0.max(0)..=y1.min(mh as i64 - 1) {
            for x in x0.max(0)..=x1.min(mw as i64 - 1) {
                let (xf, yf) = (x as f64 * 2.0, y as f64 * 2.0);
                let dx = (c.x - 4.0 - xf).max(xf - (c.x + c.w + 4.0)).max(0.0);
                let dy = ((yf + 1.0 - c.y).abs() - 8.0).max(0.0);
                let d = dx.hypot(dy * 1.4);
                let v = if d >= 10.0 { 1.0 } else { 0.1 + 0.9 * (d / 10.0).powf(1.6) };
                let at = y as usize * mw + x as usize;
                if (v as f32) < m[at] {
                    m[at] = v as f32;
                }
            }
        }
    }
    (m, mw, mh)
}

/// A sink that keeps blocks inside a rectangle (the cats stay inside the frame).
struct Clip<'a> {
    inner: &'a mut dyn Sink,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Sink for Clip<'_> {
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: u32) {
        let (a, b) = (x.max(self.x0), (x + w).min(self.x1));
        let (c, d) = (y.max(self.y0), (y + h).min(self.y1));
        if a < b && c < d {
            self.inner.rect(a, c, b - a, d - c, color);
        }
    }

    fn text(&mut self, ch: char, cx: f64, cy: f64, size: i32, mono: bool, color: u32, weight: u16) {
        self.inner.text(ch, cx, cy, size, mono, color, weight);
    }
}

/// The x-span (left, right) the prototype's `steppedPath(x, y, w, h, s)` covers on the point row `py`, if any.
pub(crate) fn stepped_span(x: f64, y: f64, w: f64, h: f64, s: f64, py: f64) -> Option<(f64, f64)> {
    let r = py + 0.5 - y;
    if r < 0.0 || r >= h {
        return None;
    }
    let inset = if r < s || r >= h - s {
        2.0 * s
    } else if r < 2.0 * s || r >= h - 2.0 * s {
        s
    } else {
        0.0
    };
    (w > 2.0 * inset).then_some((x + inset, x + w - inset))
}

/// The prototype's stepped block, filled: a rectangle with two steps cut at each corner.
pub(crate) fn stepped(sink: &mut dyn Sink, x: f64, y: f64, w: f64, h: f64, s: f64, color: u32) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    if w < 4.0 * s || h < 4.0 * s {
        sink.rect(x, y, w, h, color);
        return;
    }
    sink.rect(x + 2.0 * s, y, w - 4.0 * s, s, color);
    sink.rect(x + s, y + s, w - 2.0 * s, s, color);
    sink.rect(x, y + 2.0 * s, w, h - 4.0 * s, color);
    sink.rect(x + s, y + h - 2.0 * s, w - 2.0 * s, s, color);
    sink.rect(x + 2.0 * s, y + h - s, w - 4.0 * s, s, color);
}

/// The frame (`frameIt`): the stepped edge `line` points wide in the ink.
fn frame(sink: &mut dyn Sink, w: f64, h: f64, line: f64, ink: u32) {
    let rows = h.max(0.0).ceil() as i64;
    let mut start = 0;
    let mut last: Option<[Option<(f64, f64)>; 2]> = None;
    let emit = |sink: &mut dyn Sink, from: i64, to: i64, parts: [Option<(f64, f64)>; 2]| {
        for (a, b) in parts.into_iter().flatten() {
            sink.rect(a, from as f64, b - a, (to - from) as f64, ink);
        }
    };
    for py in 0..=rows {
        let parts = if py == rows {
            None
        } else {
            let row = py as f64;
            let outer = stepped_span(0.0, 0.0, w, h, 2.0, row);
            let inner = stepped_span(line, line, w - 2.0 * line, h - 2.0 * line, 2.0, row);
            Some(match (outer, inner) {
                (Some(o), None) => [Some(o), None],
                (Some(o), Some(i)) => [(i.0 > o.0).then_some((o.0, i.0)), (o.1 > i.1).then_some((i.1, o.1))],
                _ => [None, None],
            })
        };
        if parts != last {
            if let Some(p) = last {
                emit(sink, start, py, p);
            }
            start = py;
            last = parts;
        }
    }
}

/// Cuts the corners clean (`destination-in` with the stepped outline): what lies outside it is made transparent.
fn cut_corners(sink: &mut dyn Sink, w: f64, h: f64) {
    for py in (0..4).chain(((h as i64) - 4).max(4)..h as i64) {
        let row = py as f64;
        match stepped_span(0.0, 0.0, w, h, 2.0, row) {
            Some((a, b)) => {
                sink.erase(0.0, row, a, 1.0);
                sink.erase(b, row, w - b, 1.0);
            }
            None => sink.erase(0.0, row, w, 1.0),
        }
    }
}

/// Bits centred on (`cx`, `cy`), `u` points each, with a halo of a bit round each (`drawBits`).
#[allow(clippy::too_many_arguments)]
fn bits(sink: &mut dyn Sink, rows: &[&str], cx: f64, cy: f64, u: f64, ink: u32, halo: Option<u32>) {
    let w = rows.first().map_or(0, |r| r.len()) as f64;
    let x0 = f64::from(round(cx - w * u / 2.0));
    let y0 = f64::from(round(cy - rows.len() as f64 * u / 2.0));
    let on = || rows.iter().enumerate().flat_map(|(r, row)| row.bytes().enumerate().filter(|&(_, b)| b == b'X').map(move |(k, _)| (k as f64, r as f64)));
    if let Some(h) = halo {
        for (k, r) in on() {
            sink.rect(x0 + (k - 1.0) * u, y0 + (r - 1.0) * u, 3.0 * u, 3.0 * u, h);
        }
    }
    for (k, r) in on() {
        sink.rect(x0 + k * u, y0 + r * u, u, u, ink);
    }
}

/// The Japanese paw, its top-left at (`x`, `y`), in pixels of two points, with a paper margin when it has a halo.
fn paw(sink: &mut dyn Sink, x: f64, y: f64, ink: u32, halo: Option<u32>) {
    let u = 2.0;
    if let Some(h) = halo {
        for (a, d, w, hh) in PAW {
            sink.rect(x + a * u - 2.0, y + d * u - 2.0, w * u + 4.0, hh * u + 4.0, h);
        }
    }
    for (a, d, w, hh) in PAW {
        sink.rect(x + a * u, y + d * u, w * u, hh * u, ink);
    }
}

/// Mixes a value into a key.
fn mix(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(0x0100_0000_01B3).rotate_left(5)
}

fn mixf(h: u64, v: f64) -> u64 {
    mix(h, v.to_bits())
}

fn mix_str(h: u64, s: &str) -> u64 {
    s.bytes().fold(mix(h, s.len() as u64), |h, b| mix(h, u64::from(b)))
}

/// One cat as the strip places it this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Placed {
    cat: CatId,
    pose: &'static str,
    face: &'static str,
    x: f64,
    feet: f64,
    top: f64,
    night: bool,
    suit: bool,
    z: bool,
    after: Option<f64>,
}

/// The candidate window: its world, its picture, its words.
pub struct Strip {
    pools: Pools,
    world: World,
    scape: Scape,
    layout: Layout,
    input: Vec<CellIn>,
    cells: Vec<Cell>,
    width: f64,
    height: f64,
    sel: usize,
    expanded: bool,
    zhuyin: bool,
    game: bool,
    safe: bool,
    min_w: f64,
    k: u32,
    /// What the scape was framed for: the place, the level and the size.
    worn: Option<(usize, i32, u64, u64)>,
    /// What the land was last worked out for: how far it had gone, the type's turn, the place.
    prepared: Option<(u64, i32, usize)>,
    /// The key of what each layer showed when it was last drawn.
    drawn: [Option<u64>; 3],
}

impl Strip {
    /// A strip in the first place, light, at the standard level, with no words yet.
    #[must_use]
    pub fn new(pools: Pools) -> Self {
        let mut world = World::new(Theme::new(false, 1));
        world.form_fix = Some(1.0);
        let mut s = Self {
            pools,
            world,
            scape: Scape::new(),
            layout: Layout::none(),
            input: Vec::new(),
            cells: Vec::new(),
            width: MIN_WIDTH,
            height: HEIGHT,
            sel: 0,
            expanded: false,
            zhuyin: false,
            game: false,
            safe: false,
            min_w: MIN_WIDTH,
            k: 1,
            worn: None,
            prepared: None,
            drawn: [None; 3],
        };
        s.relayout();
        s
    }

    // ---- settings ---------------------------------------------------------------------------------

    /// Light or dark, the effects level (0 輕量 … 3 極致), the system's reduced motion (`still`), and the safe drawing
    /// (`safe`: more contrast or less transparency; it is also still). The safe drawing is the strip's own (as the
    /// prototype's `drawStrip`): the sky stays as it is, with its light, and the words get plain paper and an ink block;
    /// the keyboard's plain sheet ([`Theme::opaque`]) is not used here.
    pub fn set_theme(&mut self, dark: bool, level: i32, still: bool, safe: bool) {
        let w = &mut self.world;
        w.theme.level = level.clamp(0, 3);
        w.theme.dark = dark;
        let reduced = still || safe;
        if w.theme.still != reduced {
            w.theme.still = reduced;
            w.ripples.clear();
            w.motes.clear();
            w.pos = f64::from(w.target);
        }
        w.theme.opaque = false;
        w.dirty = true;
        self.prepared = None;
        if self.safe != safe {
            self.safe = safe;
            self.relayout();
        }
        self.recolor();
    }

    /// The scale of the display the strip is on (1 for 100 %, 2 for Retina…): sets `k` ([`k_for`]). Returns `k`.
    pub fn set_scale(&mut self, scale: f64) -> u32 {
        let k = k_for(scale);
        if k != self.k {
            self.k = k;
            self.relayout();
        }
        k
    }

    /// Device pixels a point.
    #[must_use]
    pub fn k(&self) -> u32 {
        self.k
    }

    /// Stay in this place (an index of [`crate::scenes::ALL`]), or `None` to follow the journey's distance.
    pub fn set_place(&mut self, place: Option<usize>) {
        self.world.journey.forced = place.map(|p| p.min(crate::scenes::ALL.len() - 1));
        self.world.scene_changed = true;
        self.world.travel();
    }

    /// How far the journey has got (the app's own number): the place, and where in it the land is.
    pub fn set_distance(&mut self, distance: i64) {
        let w = &mut self.world;
        w.distance = distance.max(0);
        w.place_at = w.distance;
        w.target = w.target.max(w.distance as i32);
        w.pos = w.pos.max(f64::from(w.target));
        w.journey.step = -1;
        w.scene_changed = true;
        w.travel();
    }

    /// The wall clock, as the caller reads it: `hm` is `hh * 100 + mm` (or -1), `now_ms` milliseconds.
    pub fn set_clock(&mut self, hm: i32, now_ms: i64) {
        self.world.clock_hm = hm;
        self.world.now_ms = now_ms;
    }

    /// The words as the platform measured them (see [`CellIn`]); the selection is kept where it can be.
    pub fn set_cells(&mut self, cells: &[CellIn]) {
        let cells = &cells[..cells.len().min(MAX_CELLS)];
        if self.input != cells {
            self.input = cells.to_vec();
            self.relayout();
        }
    }

    /// 注音: each number has the ⇧ mark before it (the numbers are typed with Shift).
    pub fn set_zhuyin(&mut self, on: bool) {
        if self.zhuyin != on {
            self.zhuyin = on;
            self.relayout();
        }
    }

    /// The narrowest the strip may be, in points ([`MIN_WIDTH`] by default).
    pub fn set_min_width(&mut self, w: f64) {
        let w = if w.is_finite() { w.clamp(0.0, MAX_EXTENT) } else { MIN_WIDTH };
        if w != self.min_w {
            self.min_w = w;
            self.relayout();
        }
    }

    /// A full-screen (borderless) game is in front: the one line on paper, nothing moves, only the eyes.
    pub fn set_game(&mut self, on: bool) {
        if self.game != on {
            self.game = on;
            self.relayout();
        }
    }

    /// Selects word `i` (← → Tab): the sun is behind it in the next frame. Past the last, the last.
    pub fn select(&mut self, i: usize) {
        let i = i.min(self.cells.len().saturating_sub(1));
        if i != self.sel {
            self.sel = i;
            self.world.other(None);
            self.recolor();
            self.hold_sun(self.sel);
        }
    }

    /// The selected word.
    #[must_use]
    pub fn selected(&self) -> usize {
        self.sel
    }

    /// Expanded (↓) or collapsed (↑).
    pub fn expand(&mut self, on: bool) {
        if self.expanded != on {
            self.expanded = on;
            self.relayout();
        }
    }

    // ---- what happens ---------------------------------------------------------------------------

    /// A key: a letter is a step of the cats, now (the ground follows when the host calls [`Strip::land`]); Space or
    /// Return with words is the choice (a step too); Delete makes one of them look aside; anything else wakes them.
    pub fn key(&mut self, kind: Key) {
        let composing = !self.cells.is_empty();
        let w = &mut self.world;
        match kind {
            Key::Letter => w.letter("", None),
            Key::Delete => w.backspace(None),
            Key::Space | Key::Return if composing => w.chosen(None),
            Key::Space => w.plain(None, false),
            Key::Return => w.plain(None, true),
            Key::Other => w.other(None),
        }
        // the strip has no storm, no firework and no birds on the bar: the prototype's picture
        w.spectacle.reset();
    }

    /// The foot comes down: the host calls this 0.6 of the time since the key before (60 to 160 ms) after a key that
    /// typed. True when the land moved ([`LAND`] is then dirty if a layer has gone a cell).
    pub fn land(&mut self) -> bool {
        let moved = self.world.land();
        self.sync();
        moved
    }

    /// One tick, twelve a second while [`Strip::busy`]. Returns the layers that want drawing again.
    pub fn step(&mut self) -> u32 {
        self.sync();
        let scape = &self.scape;
        self.world.step(&self.layout, false, scape.ready(), &|x| scape.ridge_at(x));
        self.world.spectacle.reset();
        self.dirty()
    }

    /// Whether another tick is worth taking. False: nothing will change until the next call from the platform.
    #[must_use]
    pub fn busy(&self) -> bool {
        if self.game {
            return false;
        }
        let bird_due = self.bird_allowed() && self.world.idle_seconds() < BIRD_AFTER + 0.1;
        self.world.busy() || self.world.scene_changed || bird_due
    }

    // ---- what the platform reads -----------------------------------------------------------------

    /// The strip's size in points.
    #[must_use]
    pub fn size(&self) -> (f64, f64) {
        (self.width, self.height)
    }

    /// The strip's size in device pixels at its `k` (what a buffer for [`Strip::draw`] holds).
    #[must_use]
    pub fn pixel_size(&self) -> (u32, u32) {
        let side = |v: f64| (v.ceil().max(0.0) as u32).saturating_mul(self.k).min(crate::raster::MAX_SIDE);
        (side(self.width), side(self.height))
    }

    /// The words: where each goes and in which colours.
    #[must_use]
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// The place being shown (an index of [`crate::scenes::ALL`]).
    #[must_use]
    pub fn place(&self) -> usize {
        self.world.scene
    }

    /// The world (for tests and tools).
    #[must_use]
    pub fn world(&self) -> &World {
        &self.world
    }

    /// The layers that have changed since they were last drawn.
    pub fn dirty(&mut self) -> u32 {
        let keys = self.keys();
        let mut out = 0;
        for (i, key) in keys.into_iter().enumerate() {
            if self.drawn[i] != Some(key) {
                out |= 1 << i;
            }
        }
        out
    }

    /// A transparent canvas the size of the strip at its `k`.
    #[must_use]
    pub fn canvas(&self) -> Canvas<'static> {
        Canvas::new(self.width.ceil().max(0.0) as u32, self.height.ceil().max(0.0) as u32, self.k)
    }

    // ---- drawing ------------------------------------------------------------------------------------

    /// Draws `layers` ([`LAND`], [`OVER`], [`CATS`]), bottom to top, over what `canvas` holds (draw into a transparent
    /// canvas to keep a layer by itself), and marks them drawn. The canvas is the strip's size at its `k`
    /// ([`Strip::canvas`]); any other is drawn into from its top-left.
    pub fn draw(&mut self, layers: u32, canvas: &mut Canvas) {
        let keys = self.keys();
        if layers & LAND != 0 {
            self.draw_land(canvas);
            self.drawn[0] = Some(keys[0]);
        }
        if layers & OVER != 0 {
            self.draw_over(canvas);
            self.drawn[1] = Some(keys[1]);
        }
        if layers & CATS != 0 {
            self.draw_cats(canvas);
            self.drawn[2] = Some(keys[2]);
        }
    }

    /// The land with the sun behind word `cell` instead of the selected one: one frame of the long strip a platform
    /// may draw ahead for ← → Tab (see the module documentation). Does not change what [`Strip::dirty`] says.
    pub fn draw_land_frame(&mut self, cell: usize, canvas: &mut Canvas) {
        self.sync();
        self.hold_sun(cell);
        self.draw_land(canvas);
        self.hold_sun(self.sel);
    }

    // ---- inside -----------------------------------------------------------------------------------

    fn colors(&self) -> Colors {
        Colors::of(self.world.theme.dark)
    }

    /// The sun's colour: by day the vermilion, by night the moon's white (the ink).
    fn sun(&self) -> u32 {
        let c = self.colors();
        if self.world.theme.dark {
            c.ink
        } else {
            c.red
        }
    }

    fn bird_allowed(&self) -> bool {
        !self.safe && !self.game && !self.cells.is_empty()
    }

    fn relayout(&mut self) {
        let (cells, w, h) = lay_out(&self.input, self.expanded, self.zhuyin, self.game, self.min_w);
        self.cells = cells;
        self.width = w;
        self.height = h;
        self.sel = self.sel.min(self.cells.len().saturating_sub(1));
        let (m, mw, mh) = quiet_mask(if self.game { &[] } else { &self.cells }, w, h);
        self.scape.set_quiet(m, mw, mh);
        let mut layout = Layout::new(w, h, &[], 30.0, ROW, ROW - 11.0, ROW_H);
        layout.poster = Some(POSTER);
        self.layout = layout;
        self.recolor();
        self.sync();
        self.hold_sun(self.sel);
        self.prepared = None;
    }

    /// The colours each word is drawn in.
    fn recolor(&mut self) {
        let c = self.colors();
        let mute = if self.world.theme.dark { MUTE_DARK } else { MUTE_LIGHT };
        let (safe, game, sel, k) = (self.safe, self.game, self.sel, self.k);
        for (i, cell) in self.cells.iter_mut().enumerate() {
            let on = i == sel;
            cell.selected = on;
            cell.number_color = if on { c.paper } else { mute };
            cell.text_color = if on { c.paper } else { c.ink };
            cell.halo = if on || safe || game { None } else { Some(c.paper) };
            cell.baseline = baseline(cell.y, k);
        }
    }

    /// Frames the place for the strip when the place, the level or the size is new; holds the sun and the mist round
    /// the words; works out where the land lies.
    fn sync(&mut self) {
        let want = (self.world.scene, self.world.theme.level, self.width.to_bits(), self.height.to_bits());
        // (the strip frames the place itself, so the world's "the place changed" is answered here every time)
        self.world.scene_changed = false;
        if self.worn != Some(want) {
            self.scape.wear(&self.world.theme, self.world.scene, &self.layout);
            self.world.gain = self.scape.walk_gain();
            self.world.lanes = None;
            self.worn = Some(want);
            self.prepared = None;
            self.hold_sun(self.sel);
        }
        let now = (self.world.run().to_bits(), self.world.epoch, self.world.scene);
        if self.prepared != Some(now) {
            self.scape.prepare(&self.world);
            self.prepared = Some(now);
        }
    }

    /// Holds the sun behind word `i` (or the middle when there are none).
    fn hold_sun(&mut self, i: usize) {
        let x = self.cells.get(i.min(self.cells.len().saturating_sub(1))).map_or(f64::from(round(self.width * 0.5)), |c| f64::from(round(c.x + c.w / 2.0)));
        self.scape.hold_disc(HeldDisc { spec: STRIP_DISC, x, y: RIDGE - 4.0, scale: HEIGHT / self.height.max(1.0) });
    }

    /// The sun's x now.
    fn sun_x(&self) -> f64 {
        self.scape.disc_place().0.unwrap_or(0.0)
    }

    /// The key of what each layer would show now.
    fn keys(&mut self) -> [u64; 3] {
        self.sync();
        let t = &self.world.theme;
        let w = &self.world;
        let mut base = 0xCBF2_9CE4_8422_2325u64;
        base = mix(base, u64::from(t.dark) | u64::from(t.still) << 1 | u64::from(self.safe) << 2 | u64::from(self.game) << 3 | u64::from(self.zhuyin) << 4 | u64::from(self.expanded) << 5);
        base = mixf(mixf(base, self.width), self.height);
        base = mix(base, u64::from(self.k));
        let mut cells = base;
        for c in &self.cells {
            cells = mixf(mixf(mixf(mixf(cells, c.x), c.y), c.w), c.paw_x.unwrap_or(-1.0));
        }
        let sun = mixf(cells, self.sun_x());
        // the land: the place, how far it has gone by whole cells, the type's turn, the fog, a glitch
        let mut land = mix(sun, w.scene as u64);
        land = mix(land, t.level as u64);
        land = mix(land, self.scape.land_key(w) as u64);
        land = mix(land, w.epoch as u64);
        land = mixf(land, w.fog);
        if w.tick < w.glitch {
            land = mix(land, w.tick as u64);
        }
        // over the land: the words, the selection, and (expanded) the sun's path, which turns with the type
        let mut over = mix(sun, self.sel as u64);
        if self.expanded && !self.safe {
            over = mix(over, (w.epoch >> 1) as u64);
        }
        if self.cells.is_empty() {
            over = mix(over, w.scene as u64);
        }
        // the cats and the bird
        let mut cats = mix(base, 0x9E37_79B9);
        for p in self.place_cats() {
            cats = mix(cats, p.cat as u64);
            cats = mix_str(mix_str(cats, p.pose), p.face);
            cats = mixf(mixf(mixf(cats, p.x), p.feet), p.top);
            cats = mix(cats, u64::from(p.night) | u64::from(p.suit) << 1 | u64::from(p.z) << 2);
            cats = mixf(cats, p.after.unwrap_or(f64::NAN));
            if p.z {
                cats = mix(cats, (self.z_phase() & 1) as u64);
            }
        }
        cats = mix(cats, u64::from(self.bird()));
        if let Some(c) = self.cells.get(self.sel).filter(|_| self.bird()) {
            cats = mixf(mixf(mixf(cats, c.x), c.w), c.y);
        }
        [land, over, cats]
    }

    /// The sleeping cat's ㄗ change every eight ticks, until the picture comes to rest (twenty seconds after the last key).
    fn z_phase(&self) -> i32 {
        let w = &self.world;
        let rest = w.last_move.wrapping_add(20 * crate::world::FPS);
        (if w.idle_seconds() >= 20.0 { rest } else { w.tick } / 8) & 0xFFFF
    }

    /// Whether the bird is on the selected word.
    fn bird(&self) -> bool {
        self.bird_allowed() && self.world.idle_seconds() >= BIRD_AFTER
    }

    /// Where the cats are this frame: in front of the sun, the sun at their backs; where there is no room ahead of it,
    /// they wait on the near side. None without words or in the game's line.
    fn place_cats(&self) -> Vec<Placed> {
        if self.cells.is_empty() || self.game {
            return Vec::new();
        }
        let w = &self.world;
        let sx = self.sun_x();
        let right = sx + 4.0 + 88.0 <= self.width - 30.0;
        let mx = if right { sx + 4.0 } else { sx - SUN_R - 92.0 };
        let at = |x: f64| self.scape.ridge_at(x + 20.0) + 2.0;
        let mood = w.mood.is_some() && w.tick < w.mood_until;
        // with depth the body is up a pixel while the step is in the air
        let lifted = w.theme.deep && w.pos < f64::from(w.target) && !w.theme.still && w.tick >= w.glitch && !mood;
        let suit = crate::scenes::ALL[w.scene.min(crate::scenes::ALL.len() - 1)].suit;
        [(CatId::Momo, mx), (CatId::Mimi, mx + 46.0)]
            .into_iter()
            .map(|(cat, x)| {
                let st = w.cat_state(cat);
                let hop = if st.hop { [0.0, -3.0, -5.0, -3.0, 0.0][w.tick.wrapping_sub(w.hop_at).clamp(0, 4) as usize] } else { 0.0 };
                let walking = matches!(st.pose, "walkA" | "walkB") && !mood && w.tick >= w.glitch;
                let feet = at(x) - if lifted && walking { CAT_PX } else { 0.0 };
                let top = f64::from(round(feet - cats::tall(cat) as f64 * CAT_PX + hop));
                let after = (w.tick < w.glitch).then(|| f64::from(round(x - 6.0 - 10.0 * h2(w.tick, x as i32))));
                Placed { cat, pose: st.pose, face: st.face, x: f64::from(round(x)), feet, top, night: w.theme.dark && cat == CatId::Mimi && !mood, suit, z: st.z, after }
            })
            .collect()
    }

    fn draw_land(&mut self, canvas: &mut Canvas) {
        let c = self.colors();
        let (w, h) = (self.width, self.height);
        if self.game {
            canvas.rect(0.0, 0.0, w, h, c.paper);
            cut_corners(canvas, w, h);
            return;
        }
        self.scape.draw(&self.world, &self.pools, canvas, c);
        if let Some(t) = self.scape.tear(&self.world) {
            canvas.apply_tear(&t);
        }
        if self.safe {
            // the safe drawing: the picture keeps to the sky; the words are on plain paper, ruled off
            canvas.rect(0.0, RIDGE + 2.0, w, h - RIDGE - 2.0, c.paper);
            canvas.rect(0.0, RIDGE + 2.0, w, 2.0, c.ink);
        }
        cut_corners(canvas, w, h);
    }

    fn draw_over(&mut self, canvas: &mut Canvas) {
        let c = self.colors();
        let (w, h) = (self.width, self.height);
        let sun = if self.safe { c.ink } else { self.sun() };
        if self.game {
            // the cats are only a pair of eyes at the head of the line: 米米莫's, and 莫莫's
            canvas.rect(6.0, 9.0, 2.0, 2.0, EYE_MIMI);
            canvas.rect(11.0, 9.0, 2.0, 2.0, EYE_MIMI);
            canvas.rect(6.0, 15.0, 2.0, 2.0, EYE_MOMO);
            canvas.rect(11.0, 15.0, 2.0, 2.0, EYE_MOMO);
            for cell in &self.cells {
                if cell.selected {
                    stepped(canvas, cell.x - 4.0, 3.0, cell.w + 8.0, 18.0, 2.0, sun);
                }
                self.marks(canvas, cell);
            }
            frame(canvas, w, h, 2.0, c.ink);
            cut_corners(canvas, w, h);
            return;
        }
        let epoch = self.world.epoch;
        if let Some(cs) = self.cells.get(self.sel).filter(|cs| self.expanded && cs.y > ROW && !self.safe) {
            // the sun's path on the water, down to the chosen word
            let sx = self.sun_x();
            let (top, bot) = (RIDGE + 8.0, cs.y - 10.0);
            let mut y = top;
            while y < bot {
                let t = (y - top) / (bot - top).max(1.0);
                let half = 6.0 + t * (cs.w / 2.0 - 2.0);
                let n = 2 + (t * 4.0).floor() as i32;
                let yi = y as i32;
                for k in 0..n {
                    let u = h2(yi.wrapping_mul(7).wrapping_add(k), epoch >> 1);
                    let len = 2.0 + (h2(yi, k + 9) * 6.0).floor() * 2.0;
                    let x = f64::from(round((sx - half + u * 2.0 * half) / 2.0)) * 2.0;
                    if h2(k.wrapping_mul(13).wrapping_add(yi), (epoch >> 1).wrapping_add(5)) < 0.62 {
                        canvas.rect(x, y, len, 2.0, sun);
                    }
                }
                y += 2.0;
            }
        }
        for cell in &self.cells {
            if cell.selected {
                let mid = cell.y;
                if !self.safe {
                    stepped(canvas, cell.x - 7.0, mid - 12.0, cell.w + 14.0, 24.0, 2.0, c.paper);
                    // broken light above and below: it is a reflection
                    for (dy, a, b) in [(-12.0, 0.18, 0.55), (10.0, 0.3, 0.85)] {
                        let lw = f64::from(round(cell.w * (b - a) / 2.0)) * 2.0;
                        canvas.rect(f64::from(round((cell.x + cell.w * a) / 2.0)) * 2.0, mid + dy, lw, 2.0, sun);
                    }
                }
                stepped(canvas, cell.x - 5.0, mid - 9.0, cell.w + 10.0, 18.0, 2.0, sun);
                if self.safe {
                    canvas.rect(cell.x - 3.0, mid + 6.0, cell.w + 6.0, 1.0, c.paper);
                }
            }
            self.marks(canvas, cell);
        }
        if self.cells.is_empty() {
            let name = crate::scenes::ALL[self.world.scene.min(crate::scenes::ALL.len() - 1)].name;
            let mute = if self.world.theme.dark { MUTE_DARK } else { MUTE_LIGHT };
            say(canvas, &format!("— {name} —"), 16.0, ROW, mute, Some(c.paper));
        }
        // more: the arrow, and the key that opens it
        let (ax, ay) = (w - PAD - 14.0, ROW);
        bits(canvas, if self.expanded { &UP } else { &DOWN }, ax + 4.0, ay, 2.0, c.ink, (!self.safe).then_some(c.paper));
        frame(canvas, w, h, 2.0, c.ink);
        cut_corners(canvas, w, h);
    }

    /// A word's own marks that are not type: the ⇧ before its number with 注音, the paw after a Japanese word.
    fn marks(&self, canvas: &mut Canvas, cell: &Cell) {
        if self.zhuyin {
            bits(canvas, &SHIFT1, cell.x + 3.0, cell.y, 1.0, cell.number_color, cell.halo);
        }
        if let Some(px) = cell.paw_x {
            paw(canvas, px, cell.y - 4.0, cell.text_color, cell.halo);
        }
    }

    fn draw_cats(&mut self, canvas: &mut Canvas) {
        let c = self.colors();
        let (w, h) = (self.width, self.height);
        let dark = self.world.theme.dark;
        let placed = self.place_cats();
        let low = self.scape.low_light();
        let deep = self.world.theme.deep;
        {
            let mut clip = Clip { inner: canvas, x0: 2.0, y0: 2.0, x1: w - 2.0, y1: h - 2.0 };
            for p in &placed {
                if deep {
                    // the cat's shadow: a dash under its feet, and a wedge away from the light, longer when the light is low
                    let ink = if dark { c.paper } else { c.ink };
                    let len = f64::from(round(14.0 + 30.0 * low));
                    let (x0, y0) = (round(p.x), round(p.feet));
                    for b in 0..3 {
                        for a in 0..40 {
                            let e = 1.0 - ((f64::from(a) - 20.0) / 20.0).powi(2) - f64::from(b) * 0.22;
                            if bayer(a + x0, b) < e * 0.85 {
                                clip.rect(f64::from(x0 + a), f64::from(y0 + b), 1.0, 1.0, ink);
                            }
                        }
                    }
                    for b in 0..2 {
                        let mut a = 0.0;
                        while a < len - f64::from(b) * 8.0 {
                            let x = f64::from(x0) + 6.0 - a; // the light is on the right: the shadow falls left
                            if bayer((x as i32) >> 1, b) < if a < len / 2.0 { 0.5 } else { 0.25 } {
                                clip.rect(x, f64::from(y0 + b * 2), 2.0, 2.0, ink);
                            }
                            a += 2.0;
                        }
                    }
                }
                let sprite = CatSprite { cat: p.cat, pose: p.pose, face: p.face, x: p.x, y: p.top, px: CAT_PX, eyes_only: p.night, suit: p.suit, alpha: 1.0 };
                if let Some(ax) = p.after {
                    cats::draw(&mut clip, &CatSprite { x: ax, alpha: 0.4, ..sprite }, c, dark); // an after-image
                }
                cats::draw(&mut clip, &sprite, c, dark);
            }
            if self.bird() {
                if let Some(cell) = self.cells.get(self.sel) {
                    // 鳥停在候選上：停手一會兒，一隻鳥落在選中的那個字上. On the first line the cats stand over the word, so the
                    // bird takes the end of the reflection they are not on (a-sill's place, the right end, when they wait on the left).
                    let cats_right = self.sun_x() + 4.0 + 88.0 <= w - 30.0;
                    let bx = if cell.y <= ROW && cats_right { cell.x - 1.0 } else { cell.x + cell.w - 13.0 };
                    let by = cell.y - 16.0;
                    clip.rect(bx - 2.0, by - 2.0, 18.0, 12.0, c.paper);
                    for (r, row) in BIRD.iter().enumerate() {
                        for (k, b) in row.bytes().enumerate() {
                            if b == b'X' {
                                clip.rect(bx + k as f64 * 2.0, by + r as f64 * 2.0, 2.0, 2.0, c.ink);
                            }
                        }
                    }
                    clip.rect(bx + 12.0, by + 2.0, 2.0, 2.0, c.red);
                }
            }
        }
        for p in placed.iter().filter(|p| p.z) {
            let phase = self.z_phase();
            for i in 0..3 {
                let x = p.x + 36.0 + f64::from(i) * 9.0 + f64::from((phase + i) % 2);
                canvas.key_type('ㄗ', x, p.feet - 24.0 - f64::from(i) * 10.0, 12, c.ink, Some(c.paper), None);
            }
        }
    }
}

/// The crate's own type, left-aligned from pen `x`, its line's middle at `mid` (the prototype's `say`).
fn say(canvas: &mut Canvas, text: &str, x: f64, mid: f64, ink: u32, halo: Option<u32>) {
    let mut pen = x;
    for ch in text.chars() {
        let adv = canvas.glyphs().get(ch).map_or(6.0, |g| f64::from(g.advance));
        if !ch.is_whitespace() {
            canvas.key_type(ch, pen + adv / 2.0, mid, 12, ink, halo, None);
        }
        pen += adv;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sink::DisplayList;

    #[test]
    fn stepped_blocks_and_the_frame_follow_the_path() {
        // the 18-point reflection block: two steps at each corner
        assert_eq!(stepped_span(0.0, 0.0, 30.0, 18.0, 2.0, 0.0), Some((4.0, 26.0)));
        assert_eq!(stepped_span(0.0, 0.0, 30.0, 18.0, 2.0, 2.0), Some((2.0, 28.0)));
        assert_eq!(stepped_span(0.0, 0.0, 30.0, 18.0, 2.0, 9.0), Some((0.0, 30.0)));
        assert_eq!(stepped_span(0.0, 0.0, 30.0, 18.0, 2.0, 17.0), Some((4.0, 26.0)));
        assert_eq!(stepped_span(0.0, 0.0, 30.0, 18.0, 2.0, 18.0), None);
        let mut list = DisplayList::new();
        frame(&mut list, 40.0, 30.0, 2.0, 1);
        let area: f64 = list.rects().map(|r| r.2 * r.3).sum();
        // outer stepped minus inner stepped
        let shape = |w: f64, h: f64| w * h - 2.0 * (4.0 * 2.0 + 2.0 * 2.0) * 2.0;
        assert_eq!(area, shape(40.0, 30.0) - shape(36.0, 26.0));
    }

    #[test]
    fn the_layout_is_the_prototypes() {
        let one = CellIn { number: 6.0, text: 26.0, paw: 0.0 };
        let (cells, w, h) = lay_out(&[one; 3], false, false, false, MIN_WIDTH);
        assert_eq!((cells[0].x, cells[0].y, cells[0].w), (14.0, ROW, 36.0));
        assert_eq!(cells[1].x, 14.0 + 36.0 + GAP);
        assert_eq!((cells[0].number_x, cells[0].text_x), (14.0, 24.0));
        assert_eq!((w, h), (MIN_WIDTH, HEIGHT));
        let (cells, _, h) = lay_out(&[one; 9], true, true, false, MIN_WIDTH);
        assert_eq!(cells[4].y, ROW + ROW_H);
        assert_eq!(cells[0].number_x, cells[0].x + ZHUYIN_W);
        assert_eq!(h, HEIGHT + 2.0 * ROW_H + 6.0);
        let (cells, w, h) = lay_out(&[CellIn { paw: PAW_W, ..one }], false, false, true, 0.0);
        assert_eq!((cells[0].x, cells[0].paw_x), (GAME_X, Some(GAME_X + 6.0 + 4.0 + 26.0 + 3.0)));
        assert_eq!((w, h), (GAME_X + 49.0 + 22.0, GAME_H));
    }
}
