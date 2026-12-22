//! `MDL1` binary draw-list encoder, `fmt` string formatter, and WCAG 2.3.1
//! grid/full-canvas flash rate limiter (`CANVAS.md` §8.6, `LANGUAGE.md` §16.4–§16.4a).
//!
//! Per Owner Intent ("動態背景不能為了降低性能消耗而停下來"), when a `view` exceeds
//! 3 flashes/second across >= 8 of the 8x4 grid cells (or full canvas), the limiter
//! **clamps colour luminance/red-saturation deltas** in the emitted `MDL1` stream
//! rather than dropping frames or freezing animations.

use std::fmt::Write;

use crate::drawlist::particles::{self, PARTICLES_BLEND_AT, PARTICLES_COLOR_AT, PARTICLES_HEAD, PARTICLE_STRIDE};
use crate::drawlist::{particle_color, BlendMode, Particle, ParticleShape, ShapeKind, OP_BLEND_MODE, OP_PARTICLES, OP_SHADE_RECT, VERSION_V2};
use crate::fold::math::{pow, total};
use crate::limits::{
    A11Y_GLYPHS, CLIP_DEPTH, NUMBER_GLYPHS_PER_VIEW, PARTICLE_INSTANCES_PER_VIEW, POLY_POINTS, SHADE_RECTS, SPRITES_WIDE,
    TRANSFORM_DEPTH,
};

pub const MDL_MAGIC: [u8; 4] = *b"MDL1";
pub const MDL_VERSION: u16 = crate::drawlist::VERSION;
pub const MDL_HEADER_BYTES: usize = 16;

const RASTER_W: usize = 96;
const RASTER_H: usize = 48;
const GRID_COLS: usize = 8;
const GRID_ROWS: usize = 4;
const GRID_CELLS: usize = GRID_COLS * GRID_ROWS;
const CELL_W: usize = RASTER_W / GRID_COLS;
const CELL_H: usize = RASTER_H / GRID_ROWS;
const HISTORY_CAP: usize = 128;

/// Per-view encoding and budget configuration.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ViewLimits {
    pub view_w: f32,
    pub view_h: f32,
    pub max_ops: u16,
    pub max_area_units: u32,
    pub max_glyphs: u32,
    pub max_path_points: u32,
    pub is_canvas: bool,
    pub kit_font: u8,
    pub text_box_max_size: f32,
    /// Half the side the `SPRITE` op charges per unit of scale, per sprite index: the longer
    /// side of a wide sprite (CANVAS-LIMITS G-3), never below the 16 every older sprite
    /// was charged at, so their area costs stay what they were.
    pub sprite_half: [u8; crate::limits::SPRITES_WIDE],
    /// Each program sprite's mean colour under the current kit ([`crate::mbc::SpriteDef::mean_rgba`]).
    pub sprite_mean: [u32; crate::limits::SPRITES_WIDE],
    /// `draw.glyphRow`'s per-run key, from the host seed ([`crate::zj::row_glyph`]).
    pub glyph_key: u32,
}

impl Default for ViewLimits {
    fn default() -> Self {
        Self {
            view_w: 320.0,
            view_h: 160.0,
            max_ops: 384,
            max_area_units: 384,
            max_glyphs: 96,
            max_path_points: crate::limits::PATH_VIEW_POINTS_DEFAULT,
            is_canvas: true,
            kit_font: 0,
            text_box_max_size: crate::text::TEXT_BOX_SIZE_MAX_CANVAS,
            sprite_half: [8; crate::limits::SPRITES_WIDE],
            sprite_mean: [0; crate::limits::SPRITES_WIDE],
            glyph_key: 0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ScopeState {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    tx: f32,
    ty: f32,
    alpha: f32,
    clip_x0: f32,
    clip_y0: f32,
    clip_x1: f32,
    clip_y1: f32,
    added_clip: bool,
    blend: BlendMode,
    blend_op_offset: Option<u32>,
}

impl ScopeState {
    fn root(w: f32, h: f32) -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            tx: 0.0,
            ty: 0.0,
            alpha: 1.0,
            clip_x0: 0.0,
            clip_y0: 0.0,
            clip_x1: w,
            clip_y1: h,
            added_clip: false,
            blend: BlendMode::SrcOver,
            blend_op_offset: None,
        }
    }

    fn map_pt(&self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x + self.c * y + self.tx, self.b * x + self.d * y + self.ty)
    }

    fn linear_scale(&self) -> f32 {
        let sx = (self.a * self.a + self.b * self.b).sqrt();
        let sy = (self.c * self.c + self.d * self.d).sqrt();
        sx.max(sy).max(1.0 / 64.0)
    }

    fn clipped_aabb(&self, pts: &[(f32, f32)]) -> (f32, f32, f32, f32) {
        let mut x0 = f32::INFINITY;
        let mut y0 = f32::INFINITY;
        let mut x1 = f32::NEG_INFINITY;
        let mut y1 = f32::NEG_INFINITY;
        for &(px, py) in pts {
            let (mx, my) = self.map_pt(px, py);
            x0 = x0.min(mx);
            y0 = y0.min(my);
            x1 = x1.max(mx);
            y1 = y1.max(my);
        }
        (
            x0.max(self.clip_x0),
            y0.max(self.clip_y0),
            x1.min(self.clip_x1),
            y1.min(self.clip_y1),
        )
    }
}

/// Deterministic advance width in logical points (`HOSTS.md` §3.1 `draw.textWidth`),
/// identical across Rust, Swift, and Kotlin `MDL1` replayers.
pub fn text_width(text: &str, size_pt: f32) -> f32 {
    crate::drawlist::text_width(text, size_pt)
}

/// Formats a Mew `fmt` template (`{}`, `{:0N}` for `N` in `1..=6`, `{:.N}` for `N` in `0..=2`,
/// plus `\n` hard newlines per `CANVAS.md` §8.10) with up to 4 numeric arguments clamped to `±999_999`.
pub fn format_text_into(template: &str, args: &[f64; 4], out: &mut String) {
    out.clear();
    let bytes = template.as_bytes();
    let mut i = 0;
    let mut arg_idx = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1] == b'n' {
            out.push('\n');
            i += 2;
            continue;
        }
        if bytes[i] == b'{' {
            if let Some(rel_end) = template[i + 1..].find('}') {
                let spec = &template[i + 1..i + 1 + rel_end];
                let raw = args.get(arg_idx).copied().unwrap_or(0.0);
                let val = total(raw).clamp(-999_999.0, 999_999.0);
                write_placeholder(spec, val, out);
                arg_idx += 1;
                i += rel_end + 2;
                continue;
            }
        }
        let ch = template[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
}

fn write_placeholder(spec: &str, val: f64, out: &mut String) {
    if spec.is_empty() || spec == ":.0" {
        let mut rounded = val.round() as i64;
        if rounded == 0 {
            rounded = 0;
        }
        let _ = write!(out, "{rounded}");
    } else if let Some(w_str) = spec.strip_prefix(":0") {
        let width = w_str.parse::<usize>().unwrap_or(1).clamp(1, 6);
        let rounded = val.round() as i64;
        if rounded < 0 {
            let pad = width.saturating_sub(1).max(1);
            let _ = write!(out, "-{:0pad$}", -rounded, pad = pad);
        } else {
            let _ = write!(out, "{rounded:0width$}", width = width);
        }
    } else if let Some(p_str) = spec.strip_prefix(":.") {
        let prec = p_str.parse::<usize>().unwrap_or(0).min(2);
        if prec == 0 {
            let _ = write!(out, "{}", val.round() as i64);
        } else {
            let scale = if prec == 1 { 10.0 } else { 100.0 };
            let scaled = (val * scale).round() as i64;
            let div = if prec == 1 { 10 } else { 100 };
            let sign = if scaled < 0 { "-" } else { "" };
            let abs = scaled.unsigned_abs();
            let _ = write!(out, "{sign}{}.{:0prec$}", abs / div, abs % div, prec = prec);
        }
    } else {
        let _ = write!(out, "{}", val.round() as i64);
    }
}

pub fn pack_rgba(r: f64, g: f64, b: f64, a: f64) -> u32 {
    let ch = |v: f64| (total(v).clamp(0.0, 1.0) * 255.0).round() as u32;
    (ch(r) << 24) | (ch(g) << 16) | (ch(b) << 8) | ch(a)
}

const fn unpack_rgba(c: u32) -> [u8; 4] {
    [(c >> 24) as u8, (c >> 16) as u8, (c >> 8) as u8, c as u8]
}

#[derive(Clone, Copy, Debug)]
struct ColorPatch {
    offset: u32,
    rx0: u8,
    ry0: u8,
    rx1: u8,
    ry1: u8,
    is_clear: bool,
    blend: BlendMode,
    alpha: f32,
    blend_op_offset: Option<u32>,
    /// G-07: set when the patch is the two ramp colours of a `PARTICLES` op.
    ramp: Option<Ramp>,
    /// Set for an op with no colour field of its own (`SPRITE`, `CAT`).
    stand_in: Option<StandIn>,
    /// Share of the box the colour covers (`1` for fills; a mask's or a glyph row's ink less).
    cover: f32,
}

/// What the limiter knows of an op without a colour field: its mean colour, painted over
/// its box, and the box. When a clamp must change that colour, the op is rewritten in place
/// as a `RECT` of the same size in the clamped colour, so the flash is limited like any
/// other (`L§16.4a`; CANVAS-LIMITS G-3).
#[derive(Clone, Copy, Debug)]
struct StandIn {
    op_at: u32,
    mean: u32,
    rect: [f32; 4],
}

/// G-07: what the limiter needs to repaint one `PARTICLES` op: its span in
/// `particle_boxes` and the offset of its own blend byte.
#[derive(Clone, Copy, Debug)]
struct Ramp {
    first: u32,
    len: u32,
    blend_byte: u32,
}

/// One particle on the limiter raster, with the part of the box it covers.
#[derive(Clone, Copy, Debug)]
struct ParticleBox {
    rx0: u8,
    ry0: u8,
    rx1: u8,
    ry1: u8,
    t: f32,
    cover: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct PathStyle {
    color: u32,
    stroke_w: f32,
    fill_rule: u8,
    cap: u8,
    join: u8,
    dashed: u8,
    miter: f32,
    dash_on: f32,
    dash_off: f32,
    grad_to: Option<(u32, f32)>,
}

/// Reusable, zero-steady-state-allocation `MDL1` builder for `view` execution.
#[derive(Clone, Debug)]
pub struct Mdl1Builder {
    limits: ViewLimits,
    version: u16,
    buf: Vec<u8>,
    text_scratch: String,
    patches: Vec<ColorPatch>,
    particle_boxes: Vec<ParticleBox>,
    raster: Box<[[u8; 4]; RASTER_W * RASTER_H]>,
    stack: [ScopeState; (TRANSFORM_DEPTH as usize) + 1],
    stack_len: usize,
    clip_depth: u8,
    op_count: u16,
    area_16ths: u32,
    max_area_16ths: u32,
    glyphs: u32,
    /// `draw.glyphRow` cells drawn this view (CANVAS-LIMITS G-2).
    glyph_cells: u32,
    digit_glyphs: u32,
    path_points_used: u32,
    path_open: bool,
    path_invalid: bool,
    path_capped: bool,
    path_style: PathStyle,
    path_verbs: Vec<u8>,
    path_points: Vec<(f32, f32)>,
    has_shade: bool,
    /// `draw.shadeShape` instances drawn this view.
    shade_rects: u32,
    has_a11y: bool,
    defined_images: u8,
    pub dropped_ops: bool,
    pub dropped_area: bool,
    pub r_drw_001: bool,
}

impl Default for Mdl1Builder {
    fn default() -> Self {
        Self::new()
    }
}

impl Mdl1Builder {
    pub fn new() -> Self {
        let limits = ViewLimits::default();
        let root = ScopeState::root(limits.view_w, limits.view_h);
        Self {
            limits,
            version: MDL_VERSION,
            buf: Vec::with_capacity(16 * 1024),
            text_scratch: String::with_capacity(256),
            patches: Vec::with_capacity(384),
            particle_boxes: Vec::with_capacity(PARTICLE_INSTANCES_PER_VIEW as usize),
            raster: Box::new([[0u8; 4]; RASTER_W * RASTER_H]),
            stack: [root; (TRANSFORM_DEPTH as usize) + 1],
            stack_len: 1,
            clip_depth: 0,
            op_count: 0,
            area_16ths: 0,
            max_area_16ths: limits.max_area_units.saturating_mul(16),
            glyphs: 0,
            glyph_cells: 0,
            digit_glyphs: 0,
            path_points_used: 0,
            path_open: false,
            path_invalid: false,
            path_capped: false,
            path_style: PathStyle::default(),
            path_verbs: Vec::with_capacity(64),
            path_points: Vec::with_capacity(128),
            has_shade: false,
            shade_rects: 0,
            has_a11y: false,
            defined_images: 0,
            dropped_ops: false,
            dropped_area: false,
            r_drw_001: false,
        }
    }

    pub fn begin(&mut self, limits: ViewLimits) {
        let vw = limits.view_w.max(1.0);
        let vh = limits.view_h.max(1.0);
        self.limits = ViewLimits { view_w: vw, view_h: vh, ..limits };
        self.version = MDL_VERSION;
        self.buf.clear();
        self.patches.clear();
        self.particle_boxes.clear();
        self.raster.fill([0, 0, 0, 0]);
        self.stack[0] = ScopeState::root(vw, vh);
        self.stack_len = 1;
        self.clip_depth = 0;
        self.op_count = 0;
        self.area_16ths = 0;
        self.max_area_16ths = limits.max_area_units.saturating_mul(16);
        self.glyphs = 0;
        self.glyph_cells = 0;
        self.digit_glyphs = 0;
        self.path_points_used = 0;
        self.path_open = false;
        self.path_invalid = false;
        self.path_capped = false;
        self.path_verbs.clear();
        self.path_points.clear();
        self.has_shade = false;
        self.shade_rects = 0;
        self.has_a11y = false;
        self.defined_images = 0;
        self.dropped_ops = false;
        self.dropped_area = false;
        self.r_drw_001 = false;

        let w_q = (vw * 8.0).round().clamp(1.0, f32::from(u16::MAX)) as u16;
        let h_q = (vh * 8.0).round().clamp(1.0, f32::from(u16::MAX)) as u16;
        self.buf.extend_from_slice(&MDL_MAGIC);
        self.buf.extend_from_slice(&MDL_VERSION.to_le_bytes());
        self.buf.extend_from_slice(&0u16.to_le_bytes());
        self.buf.extend_from_slice(&(MDL_HEADER_BYTES as u32).to_le_bytes());
        self.buf.extend_from_slice(&w_q.to_le_bytes());
        self.buf.extend_from_slice(&h_q.to_le_bytes());
    }

    fn cur(&self) -> ScopeState {
        self.stack[self.stack_len - 1]
    }

    fn push_depth(&self) -> u16 {
        (self.stack_len - 1) as u16
    }

    fn has_op_room(&mut self, extra_pops: u16) -> bool {
        let needed = self.op_count.saturating_add(self.push_depth()).saturating_add(1 + extra_pops);
        if needed > self.limits.max_ops {
            self.dropped_ops = true;
            false
        } else {
            true
        }
    }

    fn charge_area_16ths(&mut self, cost: u32) -> bool {
        self.charge_area_blended(cost, self.cur().blend)
    }

    /// [`Self::charge_area_16ths`] for an op that composites with `blend`.
    fn charge_area_blended(&mut self, cost: u32, blend: BlendMode) -> bool {
        if cost == 0 {
            return true;
        }
        let scaled = cost.saturating_mul(blend.area_multiplier());
        let next = self.area_16ths.saturating_add(scaled);
        if next > self.max_area_16ths {
            self.dropped_area = true;
            false
        } else {
            self.area_16ths = next;
            true
        }
    }

    fn unit_area(&self) -> f32 {
        (self.limits.view_w * self.limits.view_h) / 64.0
    }

    fn fill_cost_16ths(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> u32 {
        let w = (x1 - x0).max(0.0);
        let h = (y1 - y0).max(0.0);
        let units = (w * h / self.unit_area()).ceil().max(1.0) as u32;
        units.saturating_mul(16)
    }

    fn sub_cost_16ths(&self, raw_area: f32) -> u32 {
        let sub_unit = self.unit_area() / 16.0;
        (raw_area.max(0.0) / sub_unit).ceil().max(1.0) as u32
    }

    fn clamp_coord(&self, v: f64) -> f32 {
        let m = 4.0 * self.limits.view_w.max(self.limits.view_h);
        (total(v) as f32).clamp(-m, m)
    }

    fn clamp_ext(&self, v: f64) -> f32 {
        let m = 8.0 * self.limits.view_w.max(self.limits.view_h);
        (total(v) as f32).clamp(0.0, m)
    }

    fn clamp_text_size(&self, v: f64) -> f32 {
        let (lo, hi) = if self.limits.is_canvas { (8.0, 40.0) } else { (6.0, 96.0) };
        (total(v) as f32).clamp(lo, hi)
    }

    fn raster_box(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> (u8, u8, u8, u8) {
        let sx = RASTER_W as f32 / self.limits.view_w;
        let sy = RASTER_H as f32 / self.limits.view_h;
        let rx0 = (x0 * sx).floor().clamp(0.0, RASTER_W as f32) as u8;
        let ry0 = (y0 * sy).floor().clamp(0.0, RASTER_H as f32) as u8;
        let rx1 = (x1 * sx).ceil().clamp(0.0, RASTER_W as f32) as u8;
        let ry1 = (y1 * sy).ceil().clamp(0.0, RASTER_H as f32) as u8;
        (rx0, ry0, rx1.max(rx0), ry1.max(ry0))
    }

    fn paint_raster(&mut self, rx0: u8, ry0: u8, rx1: u8, ry1: u8, color: u32, is_clear: bool) {
        let cur = self.cur();
        paint_raster_with(&mut self.raster, rx0, ry0, rx1, ry1, color, is_clear, cur.blend, cur.alpha, 1.0);
    }

    fn write_op_head(&mut self, opcode: u8, flags: u8, payload_len: usize) {
        let size_bytes = (4 + payload_len) as u16;
        self.buf.push(opcode);
        self.buf.push(flags);
        self.buf.extend_from_slice(&size_bytes.to_le_bytes());
        self.op_count += 1;
    }

    fn write_color(&mut self, color: u32, rx0: u8, ry0: u8, rx1: u8, ry1: u8, is_clear: bool) {
        let offset = self.buf.len() as u32;
        let cur = self.cur();
        self.buf.extend_from_slice(&color.to_le_bytes());
        self.patches.push(ColorPatch {
            offset,
            rx0,
            ry0,
            rx1,
            ry1,
            is_clear,
            blend: cur.blend,
            alpha: cur.alpha,
            blend_op_offset: cur.blend_op_offset,
            ramp: None,
            stand_in: None,
            cover: 1.0,
        });
        self.paint_raster(rx0, ry0, rx1, ry1, color, is_clear);
    }

    /// [`Self::write_color`] for ink that covers only `cover` of its box (a mask, a glyph row).
    fn write_color_cover(&mut self, color: u32, raster: (u8, u8, u8, u8), cover: f32) {
        let (rx0, ry0, rx1, ry1) = raster;
        let offset = self.buf.len() as u32;
        let cur = self.cur();
        self.buf.extend_from_slice(&color.to_le_bytes());
        self.patches.push(ColorPatch {
            offset,
            rx0,
            ry0,
            rx1,
            ry1,
            is_clear: false,
            blend: cur.blend,
            alpha: cur.alpha,
            blend_op_offset: cur.blend_op_offset,
            ramp: None,
            stand_in: None,
            cover,
        });
        paint_raster_with(&mut self.raster, rx0, ry0, rx1, ry1, color, false, cur.blend, cur.alpha, cover);
    }

    /// Records the op that starts at `op_at` (20-byte payload, no colour field) for the flash
    /// limiter as `mean` over `rect` (local units, the same space `RECT` uses).
    fn stand_in(&mut self, op_at: usize, mean: u32, rect: [f32; 4], raster: (u8, u8, u8, u8)) {
        let cur = self.cur();
        let (rx0, ry0, rx1, ry1) = raster;
        self.patches.push(ColorPatch {
            offset: 0,
            rx0,
            ry0,
            rx1,
            ry1,
            is_clear: false,
            blend: cur.blend,
            alpha: cur.alpha,
            blend_op_offset: cur.blend_op_offset,
            ramp: None,
            stand_in: Some(StandIn { op_at: op_at as u32, mean, rect }),
            cover: 1.0,
        });
        self.paint_raster(rx0, ry0, rx1, ry1, mean, false);
    }

    fn write_fill_ext(
        &mut self,
        flags: u8,
        ext_regs: &[f64],
        rx0: u8,
        ry0: u8,
        rx1: u8,
        ry1: u8,
    ) {
        let mut at = 0usize;
        if flags & 0x01 != 0 {
            let ow = (total(ext_regs[at]) as f32).clamp(0.25, 32.0);
            self.buf.extend_from_slice(&ow.to_le_bytes());
            at += 1;
        }
        if flags & 0x02 != 0 {
            let col_to = pack_rgba(ext_regs[at], ext_regs[at + 1], ext_regs[at + 2], ext_regs[at + 3]);
            let angle = (total(ext_regs[at + 4]) as f32).clamp(-1e4, 1e4);
            self.write_color(col_to, rx0, ry0, rx1, ry1, false);
            self.buf.extend_from_slice(&angle.to_le_bytes());
        }
    }
}

impl Mdl1Builder {
    /// G-07: emits `PARTICLES` for `DRAWPX`. `args` is shape, ref, colour,
    /// end colour, blend (negative takes the scope's mode); `pool` is the
    /// live `Particle` cells, 7 per particle.
    pub fn emit_particles(&mut self, args: &[f64], pool: &[f64]) {
        let count = pool.len() / 7;
        if count == 0 {
            return;
        }
        if self.particle_boxes.len() + count > PARTICLE_INSTANCES_PER_VIEW as usize || !self.has_op_room(0) {
            self.dropped_ops = true;
            return;
        }
        // The registers are untyped cells of an untrusted module.
        let shape = match total(args[0]).round().clamp(0.0, 2.0) as u8 {
            0 => ParticleShape::Circle,
            1 => ParticleShape::Square,
            _ => ParticleShape::Sprite,
        };
        let ref_id = match shape {
            ParticleShape::Sprite => total(args[1]).round().clamp(0.0, (SPRITES_WIDE - 1) as f64) as u16,
            _ => 0,
        };
        let color0 = pack_rgba(args[2], args[3], args[4], args[5]);
        let color1 = pack_rgba(args[6], args[7], args[8], args[9]);
        let scope = self.cur();
        let mode = total(args[10]).round();
        let explicit = (mode >= 0.0).then(|| BlendMode::from_u8(mode.min(15.0) as u8).expect("clamped 0..=15"));
        let blend = explicit.unwrap_or(scope.blend);
        let (vw, vh) = (self.limits.view_w, self.limits.view_h);
        let instance = |cells: &[f64]| {
            let (age, life) = (total(cells[4]), total(cells[5]));
            let t = if life > 0.0 { age / life } else { 1.0 };
            Particle { x: total(cells[0]) as f32, y: total(cells[1]) as f32, size: total(cells[6]) as f32, t: t as f32 }
                .clamped(vw, vh)
        };
        let sum: f32 = pool.chunks_exact(7).map(|c| instance(c).size.powi(2)).sum();
        let cost = particles::area_16ths(sum, scope.linear_scale(), vw, vh);
        if !self.charge_area_blended(cost, blend) {
            return;
        }
        self.version = self.version.max(VERSION_V2);
        self.write_op_head(OP_PARTICLES, 0, PARTICLES_HEAD + PARTICLE_STRIDE * count);
        let payload = self.buf.len() as u32;
        particles::write_head(&mut self.buf, shape, blend, count as u16, ref_id, color0, color1);
        let first = self.particle_boxes.len();
        let (sx, sy) = (RASTER_W as f32 / vw, RASTER_H as f32 / vh);
        let mut union = (RASTER_W as u8, RASTER_H as u8, 0u8, 0u8);
        for cells in pool.chunks_exact(7) {
            let p = instance(cells);
            p.write(&mut self.buf);
            let h = p.size * 0.5;
            let (x0, y0, x1, y1) =
                scope.clipped_aabb(&[(p.x - h, p.y - h), (p.x + h, p.y - h), (p.x - h, p.y + h), (p.x + h, p.y + h)]);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let (rx0, ry0, rx1, ry1) = self.raster_box(x0, y0, x1, y1);
            let pixels = f32::from(rx1 - rx0) * f32::from(ry1 - ry0);
            if pixels == 0.0 {
                continue;
            }
            let cover = ((x1 - x0) * sx * (y1 - y0) * sy / pixels).min(1.0);
            union = (union.0.min(rx0), union.1.min(ry0), union.2.max(rx1), union.3.max(ry1));
            self.particle_boxes.push(ParticleBox { rx0, ry0, rx1, ry1, t: p.t, cover });
        }
        let len = self.particle_boxes.len() - first;
        if len == 0 {
            return;
        }
        let blend_byte = payload + PARTICLES_BLEND_AT as u32;
        paint_particles(&mut self.raster, &self.particle_boxes[first..], color0, color1, blend, scope.alpha);
        self.patches.push(ColorPatch {
            offset: payload + PARTICLES_COLOR_AT as u32,
            rx0: union.0,
            ry0: union.1,
            rx1: union.2,
            ry1: union.3,
            is_clear: false,
            blend,
            alpha: scope.alpha,
            blend_op_offset: if explicit.is_some() { Some(blend_byte) } else { scope.blend_op_offset },
            ramp: Some(Ramp { first: first as u32, len: len as u32, blend_byte }),
            stand_in: None,
            cover: 1.0,
        });
    }

    /// Emits a single `MBC1` `DRAW` (`0x60`) op (`b = opcode`, `c = flags/count`, `regs = r[a..a+arity)`).
    /// `resolve_str` resolves a template register cell into a UTF-8 slice (`None` on bad handle).
    pub fn emit_draw<'a>(
        &mut self,
        opcode: u8,
        c_byte: u8,
        regs: &[f64],
        resolve_str: impl Fn(f64) -> Option<&'a str>,
    ) -> Result<(), ()> {
        let min_side = self.limits.view_w.min(self.limits.view_h);
        match opcode {
            0x01 => {
                if !self.has_op_room(0) || !self.charge_area_16ths(64 * 16) {
                    return Ok(());
                }
                let col = pack_rgba(regs[0], regs[1], regs[2], regs[3]);
                self.write_op_head(0x01, 0, 4);
                self.write_color(col, 0, 0, RASTER_W as u8, RASTER_H as u8, true);
            }
            0x02 | 0x03 => {
                let (x, y) = (self.clamp_coord(regs[0]), self.clamp_coord(regs[1]));
                let (w, h) = (self.clamp_ext(regs[2]), self.clamp_ext(regs[3]));
                let (x0, y0, x1, y1) =
                    self.cur().clipped_aabb(&[(x, y), (x + w, y), (x, y + h), (x + w, y + h)]);
                if !self.has_op_room(0) || !self.charge_area_16ths(self.fill_cost_16ths(x0, y0, x1, y1)) {
                    return Ok(());
                }
                let (rx0, ry0, rx1, ry1) = self.raster_box(x0, y0, x1, y1);
                let mask = if opcode == 0x03 { 0x07 } else { 0x03 };
                let flags = c_byte & mask;
                let ext_bytes = (if flags & 0x01 != 0 { 4 } else { 0 })
                    + (if flags & 0x02 != 0 { 8 } else { 0 });
                if opcode == 0x02 {
                    let col = pack_rgba(regs[4], regs[5], regs[6], regs[7]);
                    self.write_op_head(0x02, flags, 20 + ext_bytes);
                    for f in [x, y, w, h] {
                        self.buf.extend_from_slice(&f.to_le_bytes());
                    }
                    self.write_color(col, rx0, ry0, rx1, ry1, false);
                    self.write_fill_ext(flags, &regs[8..], rx0, ry0, rx1, ry1);
                } else {
                    let rad = self.clamp_ext(regs[4]);
                    let col = pack_rgba(regs[5], regs[6], regs[7], regs[8]);
                    self.write_op_head(0x03, flags, 24 + ext_bytes);
                    for f in [x, y, w, h, rad] {
                        self.buf.extend_from_slice(&f.to_le_bytes());
                    }
                    self.write_color(col, rx0, ry0, rx1, ry1, false);
                    self.write_fill_ext(flags, &regs[9..], rx0, ry0, rx1, ry1);
                }
            }
            0x04 | 0x05 => {
                let (cx, cy) = (self.clamp_coord(regs[0]), self.clamp_coord(regs[1]));
                let (rx, ry, c_off) = if opcode == 0x04 {
                    let r = self.clamp_ext(regs[2]);
                    (r, r, 3)
                } else {
                    (self.clamp_ext(regs[2]), self.clamp_ext(regs[3]), 4)
                };
                let (x0, y0, x1, y1) = self.cur().clipped_aabb(&[
                    (cx - rx, cy - ry),
                    (cx + rx, cy - ry),
                    (cx - rx, cy + ry),
                    (cx + rx, cy + ry),
                ]);
                if !self.has_op_room(0) || !self.charge_area_16ths(self.fill_cost_16ths(x0, y0, x1, y1)) {
                    return Ok(());
                }
                let flags = c_byte & 0x03;
                let ext_bytes = (if flags & 0x01 != 0 { 4 } else { 0 })
                    + (if flags & 0x02 != 0 { 8 } else { 0 });
                let col = pack_rgba(regs[c_off], regs[c_off + 1], regs[c_off + 2], regs[c_off + 3]);
                let (rx0, ry0, rx1, ry1) = self.raster_box(x0, y0, x1, y1);
                if opcode == 0x04 {
                    self.write_op_head(0x04, flags, 16 + ext_bytes);
                    for f in [cx, cy, rx] {
                        self.buf.extend_from_slice(&f.to_le_bytes());
                    }
                } else {
                    self.write_op_head(0x05, flags, 20 + ext_bytes);
                    for f in [cx, cy, rx, ry] {
                        self.buf.extend_from_slice(&f.to_le_bytes());
                    }
                }
                self.write_color(col, rx0, ry0, rx1, ry1, false);
                self.write_fill_ext(flags, &regs[c_off + 4..], rx0, ry0, rx1, ry1);
            }
            0x06 => {
                let (x0, y0) = (self.clamp_coord(regs[0]), self.clamp_coord(regs[1]));
                let (x1, y1) = (self.clamp_coord(regs[2]), self.clamp_coord(regs[3]));
                let width = (total(regs[4]) as f32).clamp(0.25, 32.0);
                let len = ((x1 - x0).hypot(y1 - y0)) + width;
                let sc = self.cur().linear_scale();
                let cost = self.sub_cost_16ths(len * width * sc * sc);
                if !self.has_op_room(0) || !self.charge_area_16ths(cost) {
                    return Ok(());
                }
                let (ax0, ay0, ax1, ay1) = self.cur().clipped_aabb(&[(x0, y0), (x1, y1)]);
                let (rx0, ry0, rx1, ry1) = self.raster_box(ax0 - width, ay0 - width, ax1 + width, ay1 + width);
                let col = pack_rgba(regs[5], regs[6], regs[7], regs[8]);
                self.write_op_head(0x06, 0, 24);
                for f in [x0, y0, x1, y1, width] {
                    self.buf.extend_from_slice(&f.to_le_bytes());
                }
                self.write_color(col, rx0, ry0, rx1, ry1, false);
            }
            0x07 => {
                let pts = [
                    (self.clamp_coord(regs[0]), self.clamp_coord(regs[1])),
                    (self.clamp_coord(regs[2]), self.clamp_coord(regs[3])),
                    (self.clamp_coord(regs[4]), self.clamp_coord(regs[5])),
                ];
                let (x0, y0, x1, y1) = self.cur().clipped_aabb(&pts);
                if !self.has_op_room(0) || !self.charge_area_16ths(self.fill_cost_16ths(x0, y0, x1, y1)) {
                    return Ok(());
                }
                let flags = c_byte & 0x03;
                let ext_bytes = (if flags & 0x01 != 0 { 4 } else { 0 })
                    + (if flags & 0x02 != 0 { 8 } else { 0 });
                let col = pack_rgba(regs[6], regs[7], regs[8], regs[9]);
                let (rx0, ry0, rx1, ry1) = self.raster_box(x0, y0, x1, y1);
                self.write_op_head(0x07, flags, 28 + ext_bytes);
                for (px, py) in pts {
                    self.buf.extend_from_slice(&px.to_le_bytes());
                    self.buf.extend_from_slice(&py.to_le_bytes());
                }
                self.write_color(col, rx0, ry0, rx1, ry1, false);
                self.write_fill_ext(flags, &regs[10..], rx0, ry0, rx1, ry1);
            }
            0x08 => {
                let n = usize::from(c_byte).clamp(3, POLY_POINTS as usize);
                let mut pts = [(0.0f32, 0.0f32); POLY_POINTS as usize];
                for (i, slot) in pts[..n].iter_mut().enumerate() {
                    *slot = (self.clamp_coord(regs[2 * i]), self.clamp_coord(regs[2 * i + 1]));
                }
                let (x0, y0, x1, y1) = self.cur().clipped_aabb(&pts[..n]);
                if !self.has_op_room(0) || !self.charge_area_16ths(self.fill_cost_16ths(x0, y0, x1, y1)) {
                    return Ok(());
                }
                let c_off = 2 * n;
                let col = pack_rgba(regs[c_off], regs[c_off + 1], regs[c_off + 2], regs[c_off + 3]);
                let (rx0, ry0, rx1, ry1) = self.raster_box(x0, y0, x1, y1);
                self.write_op_head(0x08, 0, 8 + 8 * n);
                self.buf.extend_from_slice(&(n as u16).to_le_bytes());
                self.buf.extend_from_slice(&0u16.to_le_bytes());
                for &(px, py) in &pts[..n] {
                    self.buf.extend_from_slice(&px.to_le_bytes());
                    self.buf.extend_from_slice(&py.to_le_bytes());
                }
                self.write_color(col, rx0, ry0, rx1, ry1, false);
            }
            0x09 => {
                let (cx, cy) = (self.clamp_coord(regs[0]), self.clamp_coord(regs[1]));
                let r = self.clamp_ext(regs[2]);
                let a0 = (total(regs[3]) as f32).clamp(-1e4, 1e4);
                let a1 = (total(regs[4]) as f32).clamp(-1e4, 1e4);
                let width = (total(regs[5]) as f32).clamp(0.25, 32.0);
                let sweep = (a1 - a0).abs().min(std::f32::consts::TAU);
                let sc = self.cur().linear_scale();
                let cost = self.sub_cost_16ths((r * sweep + width) * width * sc * sc);
                if !self.has_op_room(0) || !self.charge_area_16ths(cost) {
                    return Ok(());
                }
                let (x0, y0, x1, y1) =
                    self.cur().clipped_aabb(&[(cx - r, cy - r), (cx + r, cy + r)]);
                let (rx0, ry0, rx1, ry1) = self.raster_box(x0, y0, x1, y1);
                let col = pack_rgba(regs[6], regs[7], regs[8], regs[9]);
                self.write_op_head(0x09, 0, 28);
                for f in [cx, cy, r, a0, a1, width] {
                    self.buf.extend_from_slice(&f.to_le_bytes());
                }
                self.write_color(col, rx0, ry0, rx1, ry1, false);
            }
            _ => return self.emit_draw_rest(opcode, c_byte, min_side, regs, resolve_str),
        }
        Ok(())
    }
}

impl Mdl1Builder {
    fn emit_draw_rest<'a>(
        &mut self,
        opcode: u8,
        c_byte: u8,
        min_side: f32,
        regs: &[f64],
        resolve_str: impl Fn(f64) -> Option<&'a str>,
    ) -> Result<(), ()> {
        match opcode {
            0x0A => {
                let tpl = resolve_str(regs[9]).ok_or(())?;
                let args = [regs[10], regs[11], regs[12], regs[13]];
                let mut formatted = std::mem::take(&mut self.text_scratch);
                format_text_into(tpl, &args, &mut formatted);
                let g_count = formatted.chars().count() as u32;
                let d_count = formatted.chars().filter(|c| c.is_ascii_digit()).count() as u32;
                if self.glyphs.saturating_add(g_count) > self.limits.max_glyphs
                    || self.digit_glyphs.saturating_add(d_count) > NUMBER_GLYPHS_PER_VIEW
                {
                    self.dropped_ops = true;
                    self.text_scratch = formatted;
                    return Ok(());
                }
                let (x, y) = (self.clamp_coord(regs[0]), self.clamp_coord(regs[1]));
                let size = self.clamp_text_size(regs[2]);
                let sc = self.cur().linear_scale();
                let cost = self.sub_cost_16ths((g_count.max(1) as f32) * 0.72 * size * size * sc * sc);
                if !self.has_op_room(0) || !self.charge_area_16ths(cost) {
                    self.text_scratch = formatted;
                    return Ok(());
                }
                self.glyphs += g_count;
                self.digit_glyphs += d_count;

                let fam = ((c_byte >> 2) & 0x07).min(4);
                let base = (c_byte & 0x03).min(2);
                let flags = (c_byte & 0x20) | (fam << 2) | base;
                let align = (total(regs[7]).round().clamp(0.0, 2.0)) as u8;
                let weight = (total(regs[8]).round().clamp(0.0, 3.0)) as u8;
                let tw = text_width(&formatted, size);
                let x_left = match align {
                    1 => x - 0.5 * tw,
                    2 => x - tw,
                    _ => x,
                };
                let (ax0, ay0, ax1, ay1) = self.cur().clipped_aabb(&[
                    (x_left, y - size),
                    (x_left + tw, y + 0.25 * size),
                ]);
                let (rx0, ry0, rx1, ry1) = self.raster_box(ax0, ay0, ax1, ay1);
                let col = pack_rgba(regs[3], regs[4], regs[5], regs[6]);
                let utf8 = formatted.as_bytes();
                let len = utf8.len().min(u16::MAX as usize);
                let padded = (len + 3) & !3;
                self.write_op_head(0x0A, flags, 20 + padded);
                for f in [x, y, size] {
                    self.buf.extend_from_slice(&f.to_le_bytes());
                }
                self.write_color(col, rx0, ry0, rx1, ry1, false);
                self.buf.push(align);
                self.buf.push(weight);
                self.buf.extend_from_slice(&(len as u16).to_le_bytes());
                self.buf.extend_from_slice(&utf8[..len]);
                self.buf.resize(self.buf.len() + (padded - len), 0);
                self.text_scratch = formatted;
            }
            0x4C => {
                let tpl = resolve_str(regs[15]).ok_or(())?;
                let args = [regs[16], regs[17], regs[18], regs[19]];
                let mut formatted = std::mem::take(&mut self.text_scratch);
                format_text_into(tpl, &args, &mut formatted);
                if formatted.is_empty() {
                    self.text_scratch = formatted;
                    return Ok(());
                }
                let (x, y) = (self.clamp_coord(regs[0]), self.clamp_coord(regs[1]));
                let (w, h) = (self.clamp_ext(regs[2]), self.clamp_ext(regs[3]));
                let size = total(regs[4]) as f32;
                let line_h_mult = total(regs[5]) as f32;
                let col = pack_rgba(regs[6], regs[7], regs[8], regs[9]);
                let weight = if total(regs[10]).round() >= 1.0 { 3u8 } else { 1u8 };
                let align = total(regs[11]).round().clamp(0.0, 3.0) as u8;
                let valign = total(regs[12]).round().clamp(0.0, 2.0) as u8;
                let overflow = if total(regs[13]).round() >= 1.0 {
                    crate::text::Overflow::Ellipsis
                } else {
                    crate::text::Overflow::Clip
                };
                let max_lines = total(regs[14])
                    .round()
                    .clamp(1.0, crate::limits::TEXT_BOX_LINES as f64) as usize;
                let span_n = usize::from(c_byte).min(crate::limits::TEXT_BOX_SPANS);
                let mut in_spans = Vec::with_capacity(span_n);
                for si in 0..span_n {
                    let s = &regs[20 + 8 * si..20 + 8 * (si + 1)];
                    in_spans.push(crate::text::InputSpan {
                        from: total(s[0]).max(0.0).floor() as usize,
                        to: total(s[1]).max(0.0).floor() as usize,
                        color: pack_rgba(s[2], s[3], s[4], s[5]),
                        weight: if total(s[6]).round() >= 1.0 { 3 } else { 1 },
                        style: (total(s[7]).round().clamp(0.0, 7.0) as u8) & 0x07,
                    });
                }
                let layout = crate::text::layout_text_box(
                    &formatted,
                    w,
                    Some(h),
                    size,
                    line_h_mult,
                    max_lines,
                    overflow,
                    &in_spans,
                    self.limits.text_box_max_size,
                );
                if layout.line_starts.is_empty() {
                    self.text_scratch = formatted;
                    return Ok(());
                }
                let g_count = layout.utf8.chars().count() as u32;
                let d_count = layout.utf8.chars().filter(|c| c.is_ascii_digit()).count() as u32;
                if self.glyphs.saturating_add(g_count) > self.limits.max_glyphs
                    || self.digit_glyphs.saturating_add(d_count) > NUMBER_GLYPHS_PER_VIEW
                {
                    self.dropped_ops = true;
                    self.text_scratch = formatted;
                    return Ok(());
                }
                let (ax0, ay0, ax1, ay1) =
                    self.cur().clipped_aabb(&[(x, y), (x + w, y), (x, y + h), (x + w, y + h)]);
                let cost = self.fill_cost_16ths(ax0, ay0, ax1, ay1);
                if !self.has_op_room(0) || !self.charge_area_16ths(cost) {
                    self.text_scratch = formatted;
                    return Ok(());
                }
                self.glyphs += g_count;
                self.digit_glyphs += d_count;
                self.version = crate::drawlist::VERSION_V2;

                let (rx0, ry0, rx1, ry1) = self.raster_box(ax0, ay0, ax1, ay1);
                let line_n = layout.line_starts.len();
                let out_span_n = layout.spans.len();
                let utf8 = layout.utf8.as_bytes();
                let line_pad = (2 * line_n + 3) & !3;
                let utf8_pad = (utf8.len() + 3) & !3;
                self.write_op_head(0x4C, 0, 40 + line_pad + 12 * out_span_n + utf8_pad);
                for f in [x, y, w, h, layout.size, layout.line_h] {
                    self.buf.extend_from_slice(&f.to_le_bytes());
                }
                self.write_color(col, rx0, ry0, rx1, ry1, false);
                self.buf.extend_from_slice(&[
                    align,
                    valign,
                    weight,
                    self.limits.kit_font.min(4),
                    line_n as u8,
                    overflow as u8,
                    out_span_n as u8,
                    0,
                ]);
                self.buf.extend_from_slice(&(utf8.len() as u16).to_le_bytes());
                self.buf.extend_from_slice(&0u16.to_le_bytes());
                for &off in &layout.line_starts {
                    self.buf.extend_from_slice(&off.to_le_bytes());
                }
                if (line_n & 1) != 0 {
                    self.buf.extend_from_slice(&0u16.to_le_bytes());
                }
                for sp in &layout.spans {
                    self.buf.extend_from_slice(&sp.start.to_le_bytes());
                    self.buf.extend_from_slice(&sp.end.to_le_bytes());
                    self.write_color(sp.color, rx0, ry0, rx1, ry1, false);
                    self.buf.push(sp.weight.min(3));
                    self.buf.push(sp.style & 0x07);
                    self.buf.extend_from_slice(&0u16.to_le_bytes());
                }
                self.buf.extend_from_slice(utf8);
                self.buf.resize(self.buf.len() + (utf8_pad - utf8.len()), 0);
                self.text_scratch = formatted;
            }
            0x0B => {
                let id = total(regs[0]).round().clamp(0.0, f64::from(u16::MAX)) as u16;
                let sflags = total(regs[1]).round().clamp(0.0, f64::from(u16::MAX)) as u16;
                let (cx, cy) = (self.clamp_coord(regs[2]), self.clamp_coord(regs[3]));
                let side = self.limits.sprite_half.get(usize::from(id)).map_or(16.0, |&h| 2.0 * f32::from(h));
                let max_scale = (2.0 * min_side / side).max(0.25);
                let scale = (total(regs[4]) as f32).clamp(0.0, max_scale);
                let rot = (total(regs[5]) as f32).clamp(-1e4, 1e4);
                let half_px = self.limits.sprite_half.get(usize::from(id)).copied().unwrap_or(8);
                let half = f32::from(half_px) * scale;
                let (x0, y0, x1, y1) =
                    self.cur().clipped_aabb(&[(cx - half, cy - half), (cx + half, cy + half)]);
                if !self.has_op_room(0) || !self.charge_area_16ths(self.fill_cost_16ths(x0, y0, x1, y1)) {
                    return Ok(());
                }
                let mean = self.limits.sprite_mean.get(usize::from(id)).copied().unwrap_or(0);
                let raster = self.raster_box(x0, y0, x1, y1);
                self.stand_in(self.buf.len(), mean, [cx - half, cy - half, 2.0 * half, 2.0 * half], raster);
                self.write_op_head(0x0B, 0, 20);
                self.buf.extend_from_slice(&id.to_le_bytes());
                self.buf.extend_from_slice(&sflags.to_le_bytes());
                for f in [cx, cy, scale, rot] {
                    self.buf.extend_from_slice(&f.to_le_bytes());
                }
            }
            0x0C => {
                let who = total(regs[0]).round().clamp(0.0, 1.0) as u8;
                let pose = total(regs[1]).round().clamp(0.0, 12.0) as u8;
                let cflags = total(regs[2]).round().clamp(0.0, f64::from(u16::MAX)) as u16;
                let (cx, cy) = (self.clamp_coord(regs[3]), self.clamp_coord(regs[4]));
                let size = (total(regs[5]) as f32).clamp(0.0, 2.0 * min_side);
                let rot = (total(regs[6]) as f32).clamp(-1e4, 1e4);
                let half = 0.5 * size;
                let (x0, y0, x1, y1) =
                    self.cur().clipped_aabb(&[(cx - half, cy - half), (cx + half, cy + half)]);
                if !self.has_op_room(0) || !self.charge_area_16ths(self.fill_cost_16ths(x0, y0, x1, y1)) {
                    return Ok(());
                }
                // The host draws the brand cats from its own art; about 60% of the box is cat,
                // 米米莫 dark fur, 莫莫 cream.
                let mean = if who == 0 { 0x2B27_2599 } else { 0xF4E6_D399 };
                let raster = self.raster_box(x0, y0, x1, y1);
                self.stand_in(self.buf.len(), mean, [cx - half, cy - half, size, size], raster);
                self.write_op_head(0x0C, 0, 20);
                self.buf.push(who);
                self.buf.push(pose);
                self.buf.extend_from_slice(&cflags.to_le_bytes());
                for f in [cx, cy, size, rot] {
                    self.buf.extend_from_slice(&f.to_le_bytes());
                }
            }
            0x0D => {
                let id = total(regs[0]).round().clamp(0.0, 30.0) as u16;
                let iflags = total(regs[1]).round().clamp(0.0, f64::from(u16::MAX)) as u16;
                let (cx, cy) = (self.clamp_coord(regs[2]), self.clamp_coord(regs[3]));
                let size = (total(regs[4]) as f32).clamp(0.0, 2.0 * min_side);
                let sc = self.cur().linear_scale();
                let cost = self.sub_cost_16ths(size * size * sc * sc);
                if !self.has_op_room(0) || !self.charge_area_16ths(cost) {
                    return Ok(());
                }
                let half = 0.5 * size;
                let (x0, y0, x1, y1) =
                    self.cur().clipped_aabb(&[(cx - half, cy - half), (cx + half, cy + half)]);
                let (rx0, ry0, rx1, ry1) = self.raster_box(x0, y0, x1, y1);
                let col = pack_rgba(regs[5], regs[6], regs[7], regs[8]);
                self.write_op_head(0x0D, 0, 20);
                self.buf.extend_from_slice(&id.to_le_bytes());
                self.buf.extend_from_slice(&iflags.to_le_bytes());
                for f in [cx, cy, size] {
                    self.buf.extend_from_slice(&f.to_le_bytes());
                }
                self.write_color(col, rx0, ry0, rx1, ry1, false);
            }
            0x0E => {
                if self.has_shade {
                    self.dropped_ops = true;
                    return Ok(());
                }
                let id = total(regs[0]).round().clamp(0.0, f64::from(u16::MAX)) as u16;
                let (x, y) = (self.clamp_coord(regs[1]), self.clamp_coord(regs[2]));
                let (w, h) = (self.clamp_ext(regs[3]), self.clamp_ext(regs[4]));
                let (x0, y0, x1, y1) =
                    self.cur().clipped_aabb(&[(x, y), (x + w, y), (x, y + h), (x + w, y + h)]);
                if !self.has_op_room(0) || !self.charge_area_16ths(self.fill_cost_16ths(x0, y0, x1, y1)) {
                    return Ok(());
                }
                self.has_shade = true;
                self.write_op_head(0x0E, 0, 20);
                self.buf.extend_from_slice(&id.to_le_bytes());
                self.buf.extend_from_slice(&0u16.to_le_bytes());
                for f in [x, y, w, h] {
                    self.buf.extend_from_slice(&f.to_le_bytes());
                }
            }
            OP_SHADE_RECT => {
                if self.shade_rects >= SHADE_RECTS {
                    self.dropped_ops = true;
                    return Ok(());
                }
                let id = total(regs[0]).round().clamp(0.0, f64::from(u16::MAX)) as u16;
                let shape = ShapeKind::from_u8(total(regs[1]).round().clamp(0.0, 255.0) as u8).unwrap_or(ShapeKind::Squircle);
                let (x, y) = (self.clamp_coord(regs[2]), self.clamp_coord(regs[3]));
                let (w, h) = (self.clamp_ext(regs[4]), self.clamp_ext(regs[5]));
                let r = (total(regs[6]) as f32).clamp(0.0, 0.5 * w.min(h));
                let (x0, y0, x1, y1) =
                    self.cur().clipped_aabb(&[(x, y), (x + w, y), (x, y + h), (x + w, y + h)]);
                if !self.has_op_room(0) || !self.charge_area_16ths(self.fill_cost_16ths(x0, y0, x1, y1)) {
                    return Ok(());
                }
                self.shade_rects += 1;
                self.write_op_head(OP_SHADE_RECT, 0, 44);
                self.buf.extend_from_slice(&id.to_le_bytes());
                self.buf.push(shape as u8);
                self.buf.push(0);
                for f in [x, y, w, h, r] {
                    self.buf.extend_from_slice(&f.to_le_bytes());
                }
                for v in &regs[7..11] {
                    self.buf.extend_from_slice(&(total(*v) as f32).to_le_bytes());
                }
                self.buf.extend_from_slice(&pack_rgba(regs[11], regs[12], regs[13], regs[14]).to_le_bytes());
            }
            _ => return self.emit_scope_or_live(opcode, c_byte, regs, resolve_str),
        }
        Ok(())
    }
}

impl Mdl1Builder {
    fn emit_scope_or_live<'a>(
        &mut self,
        opcode: u8,
        c_byte: u8,
        regs: &[f64],
        resolve_str: impl Fn(f64) -> Option<&'a str>,
    ) -> Result<(), ()> {
        match opcode {
            0x10 => {
                if self.stack_len > TRANSFORM_DEPTH as usize || !self.has_op_room(1) {
                    self.dropped_ops = true;
                    return Ok(());
                }
                let mut next = self.cur();
                next.added_clip = false;
                self.stack[self.stack_len] = next;
                self.stack_len += 1;
                self.write_op_head(0x10, 0, 0);
            }
            0x11 => {
                if self.stack_len <= 1 {
                    return Ok(());
                }
                if self.cur().added_clip {
                    self.clip_depth = self.clip_depth.saturating_sub(1);
                }
                self.stack_len -= 1;
                self.write_op_head(0x11, 0, 0);
            }
            0x12 => {
                if self.stack_len <= 1 || !self.has_op_room(0) {
                    return Ok(());
                }
                let clamp_m = |v: f64| (total(v) as f32).clamp(-1e4, 1e4);
                let (mut a, mut b, mut c, mut d) =
                    (clamp_m(regs[0]), clamp_m(regs[1]), clamp_m(regs[2]), clamp_m(regs[3]));
                let sx = (a * a + b * b).sqrt();
                if sx > 0.0 {
                    let s = sx.clamp(1.0 / 64.0, 64.0) / sx;
                    a *= s;
                    b *= s;
                } else {
                    a = 1.0 / 64.0;
                }
                let sy = (c * c + d * d).sqrt();
                if sy > 0.0 {
                    let s = sy.clamp(1.0 / 64.0, 64.0) / sy;
                    c *= s;
                    d *= s;
                } else {
                    d = 1.0 / 64.0;
                }
                let (tx, ty) = (self.clamp_coord(regs[4]), self.clamp_coord(regs[5]));
                let p = self.cur();
                let top = &mut self.stack[self.stack_len - 1];
                top.a = p.a * a + p.c * b;
                top.b = p.b * a + p.d * b;
                top.c = p.a * c + p.c * d;
                top.d = p.b * c + p.d * d;
                top.tx = p.a * tx + p.c * ty + p.tx;
                top.ty = p.b * tx + p.d * ty + p.ty;
                self.write_op_head(0x12, 0, 24);
                for f in [a, b, c, d, tx, ty] {
                    self.buf.extend_from_slice(&f.to_le_bytes());
                }
            }
            0x13 => {
                if self.stack_len <= 1 || !self.has_op_room(0) {
                    return Ok(());
                }
                let alpha = (total(regs[0]) as f32).clamp(0.0, 1.0);
                self.stack[self.stack_len - 1].alpha *= alpha;
                self.write_op_head(0x13, 0, 4);
                self.buf.extend_from_slice(&alpha.to_le_bytes());
            }
            0x14 => {
                if self.stack_len <= 1 || self.clip_depth >= CLIP_DEPTH as u8 || !self.has_op_room(0) {
                    return Ok(());
                }
                let (x, y) = (self.clamp_coord(regs[0]), self.clamp_coord(regs[1]));
                let (w, h) = (self.clamp_ext(regs[2]), self.clamp_ext(regs[3]));
                let (cx0, cy0, cx1, cy1) =
                    self.cur().clipped_aabb(&[(x, y), (x + w, y), (x, y + h), (x + w, y + h)]);
                let top = &mut self.stack[self.stack_len - 1];
                top.clip_x0 = cx0;
                top.clip_y0 = cy0;
                top.clip_x1 = cx1;
                top.clip_y1 = cy1;
                if !top.added_clip {
                    top.added_clip = true;
                    self.clip_depth += 1;
                }
                self.write_op_head(0x14, 0, 16);
                for f in [x, y, w, h] {
                    self.buf.extend_from_slice(&f.to_le_bytes());
                }
            }
            // G-06: BLEND_MODE 0x47 (modes 0..=15; modes >= 4 upgrade MDL1 header to v2)
            OP_BLEND_MODE => {
                if self.stack_len <= 1 || !self.has_op_room(0) {
                    return Ok(());
                }
                let mode_u8 = total(regs[0]).round().clamp(0.0, 15.0) as u8;
                let mode = BlendMode::from_u8(mode_u8).expect("clamped 0..=15");
                if mode.requires_v2() {
                    self.version = self.version.max(VERSION_V2);
                }
                self.write_op_head(OP_BLEND_MODE, 0, 4);
                let mode_offset = self.buf.len() as u32;
                self.buf.extend_from_slice(&[mode_u8, 0, 0, 0]);
                let top = &mut self.stack[self.stack_len - 1];
                top.blend = mode;
                top.blend_op_offset = Some(mode_offset);
            }
            0x20 | 0x21 => {
                let (x, y) = (self.clamp_coord(regs[0]), self.clamp_coord(regs[1]));
                let size = (total(regs[2]) as f32).clamp(4.0, 96.0);
                let sc = self.cur().linear_scale();
                let cost = self.sub_cost_16ths(8.0 * 0.72 * size * size * sc * sc);
                if !self.has_op_room(0) || !self.charge_area_16ths(cost) {
                    return Ok(());
                }
                let (ax0, ay0, ax1, ay1) =
                    self.cur().clipped_aabb(&[(x, y - size), (x + 4.8 * size, y + 0.25 * size)]);
                let (rx0, ry0, rx1, ry1) = self.raster_box(ax0, ay0, ax1, ay1);
                let col = pack_rgba(regs[3], regs[4], regs[5], regs[6]);
                if opcode == 0x20 {
                    let fmt = total(regs[7]).round().clamp(0.0, 4.0) as u8;
                    let align = total(regs[8]).round().clamp(0.0, 2.0) as u8;
                    let weight = total(regs[9]).round().clamp(0.0, 1.0) as u8;
                    let baseline = (c_byte & 0x03).min(2);
                    self.write_op_head(0x20, 0, 20);
                    for f in [x, y, size] {
                        self.buf.extend_from_slice(&f.to_le_bytes());
                    }
                    self.write_color(col, rx0, ry0, rx1, ry1, false);
                    self.buf.extend_from_slice(&[fmt, align, weight, baseline]);
                } else {
                    let until = total(regs[7]);
                    let align = total(regs[8]).round().clamp(0.0, 2.0) as u8;
                    let weight = total(regs[9]).round().clamp(0.0, 1.0) as u8;
                    self.write_op_head(0x21, 0, 28);
                    for f in [x, y, size] {
                        self.buf.extend_from_slice(&f.to_le_bytes());
                    }
                    self.write_color(col, rx0, ry0, rx1, ry1, false);
                    self.buf.extend_from_slice(&until.to_le_bytes());
                    self.buf.extend_from_slice(&[align, weight, 0, 0]);
                }
            }
            0x22 => {
                let (x, y) = (self.clamp_coord(regs[0]), self.clamp_coord(regs[1]));
                let (w, h) = (self.clamp_ext(regs[2]), self.clamp_ext(regs[3]));
                let sc = self.cur().linear_scale();
                let cost = self.sub_cost_16ths(w * h * sc * sc);
                if !self.has_op_room(0) || !self.charge_area_16ths(cost) {
                    return Ok(());
                }
                let (ax0, ay0, ax1, ay1) =
                    self.cur().clipped_aabb(&[(x, y), (x + w, y), (x, y + h), (x + w, y + h)]);
                let (rx0, ry0, rx1, ry1) = self.raster_box(ax0, ay0, ax1, ay1);
                let col = pack_rgba(regs[4], regs[5], regs[6], regs[7]);
                let from = total(regs[8]);
                let until = total(regs[9]);
                self.write_op_head(0x22, 0, 36);
                for f in [x, y, w, h] {
                    self.buf.extend_from_slice(&f.to_le_bytes());
                }
                self.write_color(col, rx0, ry0, rx1, ry1, false);
                self.buf.extend_from_slice(&from.to_le_bytes());
                self.buf.extend_from_slice(&until.to_le_bytes());
            }
            0x30 => {
                if self.has_a11y {
                    return Ok(());
                }
                let tpl = resolve_str(regs[0]).ok_or(())?;
                let args = [regs[1], regs[2], regs[3], regs[4]];
                let mut formatted = std::mem::take(&mut self.text_scratch);
                format_text_into(tpl, &args, &mut formatted);
                truncate_a11y(&mut formatted);
                let g_count = formatted.chars().count() as u32;
                if self.glyphs.saturating_add(g_count) > self.limits.max_glyphs || !self.has_op_room(0) {
                    self.dropped_ops = true;
                    self.text_scratch = formatted;
                    return Ok(());
                }
                self.glyphs += g_count;
                self.has_a11y = true;
                let has_val = u8::from(regs[5] != 0.0);
                let val = total(regs[6]).round().clamp(-999_999.0, 999_999.0) as i32;
                let utf8 = formatted.as_bytes();
                let len = utf8.len();
                let padded = (len + 3) & !3;
                self.write_op_head(0x30, 0, 8 + padded);
                self.buf.extend_from_slice(&(len as u16).to_le_bytes());
                self.buf.push(has_val);
                self.buf.push(0);
                self.buf.extend_from_slice(&val.to_le_bytes());
                self.buf.extend_from_slice(utf8);
                self.buf.resize(self.buf.len() + (padded - len), 0);
                self.text_scratch = formatted;
            }
            0x4B => self.emit_path_subop(c_byte, regs)?,
            0x46 => self.emit_zj(c_byte, regs),
            0x45 => self.emit_glyph_row(regs),
            _ => return Err(()),
        }
        Ok(())
    }

    /// CANVAS-LIMITS G-2: `draw.glyphRow` as one `GLYPH_RUN` in the pixel atlas (`atlas_id 1`),
    /// glyphs centred on `(x + i·step, y + dy_i)`. Its cells count against the view's glyph-cell
    /// budget, not the text glyph budget: the glyphs come from a decorative pool and the
    /// program cannot choose them ([`crate::zj::row_glyph`]).
    fn emit_glyph_row(&mut self, regs: &[f64]) {
        let pool = crate::zj::POOLS[crate::zj::wire_from_ordinal(crate::zj::POOL_NAMES, total(regs[0]))].1;
        let (x, y) = (self.clamp_coord(regs[1]), self.clamp_coord(regs[2]));
        let n = total(regs[3]).round().clamp(0.0, f64::from(crate::limits::GLYPH_ROW_MAX)) as u32;
        let step = (total(regs[4]) as f32).clamp(-96.0, 96.0);
        let size = (total(regs[5]) as f32).clamp(4.0, 48.0);
        let ink = pack_rgba(regs[6], regs[7], regs[8], regs[9]);
        let halo = pack_rgba(regs[10], regs[11], regs[12], regs[13]);
        let seed = total(regs[14]).round().clamp(0.0, f64::from(u16::MAX)) as u32;
        let jitter = total(regs[15]).round().clamp(0.0, 4.0) as u32;
        if n == 0 {
            return;
        }
        if self.glyph_cells + n > crate::limits::GLYPH_CELLS_PER_VIEW {
            self.dropped_ops = true;
            return;
        }
        let (half, j) = (size / 2.0, jitter as f32);
        let x_end = x + step * (n - 1) as f32;
        let (x0, y0, x1, y1) = self.cur().clipped_aabb(&[
            (x.min(x_end) - half, y - half - j),
            (x.max(x_end) + half, y + half + j),
        ]);
        let cost = ((n as f32 * 0.72 * size * size / self.unit_area()) * 16.0).ceil().max(1.0) as u32;
        if !self.has_op_room(0) || !self.charge_area_16ths(cost) {
            return;
        }
        self.glyph_cells += n;
        let raster = self.raster_box(x0, y0, x1, y1);
        // Pixel glyphs fill about a third of their cells; a row with gaps fills less of its box.
        let cover = (0.35 * n as f32 * size / (step.abs() * (n - 1) as f32 + size)).min(0.35);
        self.write_op_head(crate::drawlist::OP_GLYPH_RUN, 0, 24 + 12 * n as usize);
        self.buf.extend_from_slice(&size.to_le_bytes());
        self.write_color_cover(ink, raster, cover);
        self.write_color_cover(halo, raster, if halo & 0xFF == 0 { 0.0 } else { cover });
        let halo_mode = u8::from(halo & 0xFF != 0);
        self.buf.extend_from_slice(&[1, 0, 0, halo_mode]);
        self.buf.extend_from_slice(&(n as u16).to_le_bytes());
        self.buf.extend_from_slice(&1u16.to_le_bytes());
        self.buf.extend_from_slice(&1.0f32.to_le_bytes());
        for i in 0..n {
            let (glyph, dy) = crate::zj::row_glyph(pool, self.limits.glyph_key, seed, i, jitter);
            self.buf.extend_from_slice(&u32::from(glyph).to_le_bytes());
            self.buf.extend_from_slice(&(x + step * i as f32).to_le_bytes());
            self.buf.extend_from_slice(&(y + dy as f32).to_le_bytes());
        }
    }

    /// CANVAS-LIMITS G-4/G-5: `draw.zjCat` (`c = 0`) and `draw.zjStamp` (`c = 1`). The picture
    /// is drawn whole or not at all: `PUSH`, one `XFORM` (centre, turn, scale, mirror), one
    /// `PIXEL_BITS` per colour at `bit_size` 1, `POP`. Its box is charged once, since the
    /// colour masks tile it without overlap.
    fn emit_zj(&mut self, c_byte: u8, regs: &[f64]) {
        let pick = |v: f64, names: &[&str]| crate::zj::wire_from_ordinal(names, total(v));
        let colour = |r: &[f64]| pack_rgba(r[0], r[1], r[2], r[3]);
        let (pic, flip, at) = if c_byte == 0 {
            let suit = regs[4] != 0.0;
            let pic = crate::zj::cat(
                // `CAT` is a host enum table: its ordinal is its index.
                total(regs[0]).round().clamp(0.0, 1.0) as usize,
                pick(regs[1], crate::zj::POSES),
                pick(regs[2], crate::zj::FACES),
                suit,
                colour(&regs[9..13]),
                colour(&regs[13..17]),
            );
            (pic, regs[3] != 0.0, 5)
        } else {
            let window = colour(&regs[14..18]);
            let pic = crate::zj::stamp(
                pick(regs[0], crate::zj::STAMPS),
                colour(&regs[6..10]),
                colour(&regs[10..14]),
                (window & 0xFF != 0).then_some(window),
            );
            (pic, regs[1] != 0.0, 2)
        };
        let Some(pic) = pic else { return };
        let (cx, cy) = (self.clamp_coord(regs[at]), self.clamp_coord(regs[at + 1]));
        let min_side = self.limits.view_w.min(self.limits.view_h);
        let scale = (total(regs[at + 2]) as f32).clamp(1.0 / 64.0, (2.0 * min_side / 16.0).max(1.0 / 64.0));
        let rot = (total(regs[at + 3]) as f32).clamp(-1e4, 1e4);
        let (sin, cos) = rot.sin_cos();
        let fx = if flip { -1.0 } else { 1.0 };
        let (a, b, c, d) = (cos * scale * fx, sin * scale * fx, -sin * scale, cos * scale);
        let (hw, hh) = (f32::from(pic.w) / 2.0, f32::from(pic.h) / 2.0);
        let corners = [(-hw, -hh), (hw, -hh), (-hw, hh), (hw, hh)].map(|(x, y)| (a * x + c * y + cx, b * x + d * y + cy));
        let (x0, y0, x1, y1) = self.cur().clipped_aabb(&corners);
        let layers = pic.layers.len() as u16;
        if self.stack_len > TRANSFORM_DEPTH as usize || !self.has_op_room(layers + 2) {
            self.dropped_ops = true;
            return;
        }
        if !self.charge_area_16ths(self.fill_cost_16ths(x0, y0, x1, y1)) {
            return;
        }
        let (rx0, ry0, rx1, ry1) = self.raster_box(x0, y0, x1, y1);
        let xform = [a, b, c, d, cx, cy].map(f64::from);
        let no_str = |_: f64| None::<&str>;
        self.emit_scope_or_live(0x10, 0, &[], no_str).expect("PUSH");
        self.emit_scope_or_live(0x12, 0, &xform, no_str).expect("XFORM");
        let bytes = (usize::from(pic.w) * usize::from(pic.h)).div_ceil(8);
        let padded = (bytes + 3) & !3;
        for layer in &pic.layers {
            self.write_op_head(crate::drawlist::OP_PIXEL_BITS, 0, 24 + padded);
            for f in [-hw, -hh, 1.0] {
                self.buf.extend_from_slice(&f.to_le_bytes());
            }
            let set: u32 = layer.bits.iter().map(|b| b.count_ones()).sum();
            let cover = set as f32 / (f32::from(pic.w) * f32::from(pic.h));
            self.write_color_cover(layer.rgba, (rx0, ry0, rx1, ry1), cover);
            self.buf.extend_from_slice(&0u32.to_le_bytes());
            self.buf.extend_from_slice(&[pic.w, pic.h, 0, 0]);
            self.buf.extend_from_slice(&layer.bits);
            self.buf.resize(self.buf.len() + (padded - bytes), 0);
        }
        self.emit_scope_or_live(0x11, 0, &[], no_str).expect("POP");
    }

    /// G-08: `DRAW 0x4B` (`PATH_EX`) sub-ops: begin, verbs (`move/line/quad/cubic/close`), end.
    fn emit_path_subop(&mut self, c_byte: u8, regs: &[f64]) -> Result<(), ()> {
        use super::format::{
            PATH_DRAW_BEGIN_GRAD, PATH_DRAW_BEGIN_SOLID, PATH_DRAW_CLOSE, PATH_DRAW_CUBIC,
            PATH_DRAW_END, PATH_DRAW_LINE, PATH_DRAW_MOVE, PATH_DRAW_QUAD,
        };
        match c_byte {
            PATH_DRAW_BEGIN_SOLID | PATH_DRAW_BEGIN_GRAD => {
                if self.path_open {
                    return Ok(());
                }
                let color = pack_rgba(regs[0], regs[1], regs[2], regs[3]);
                let raw_w = total(regs[4]) as f32;
                let stroke_w = if raw_w > 0.0 { raw_w.clamp(0.25, 32.0) } else { 0.0 };
                let fill_rule = (total(regs[5]).round() as i64).clamp(0, 1) as u8;
                let cap = (total(regs[6]).round() as i64).clamp(0, 2) as u8;
                let join = (total(regs[7]).round() as i64).clamp(0, 2) as u8;
                let miter = (total(regs[8]) as f32).clamp(1.0, 10.0);
                let raw_on = total(regs[9]) as f32;
                let raw_off = total(regs[10]) as f32;
                let (dashed, dash_on, dash_off) = if raw_on == 0.0 && raw_off == 0.0 {
                    (0u8, 0.0f32, 0.0f32)
                } else {
                    (1u8, raw_on.clamp(0.5, 256.0), raw_off.clamp(0.5, 256.0))
                };
                let grad_to = if c_byte == PATH_DRAW_BEGIN_GRAD {
                    let to = pack_rgba(regs[11], regs[12], regs[13], regs[14]);
                    let angle = total(regs[15]) as f32;
                    Some((to, angle))
                } else {
                    None
                };
                self.path_style = PathStyle {
                    color,
                    stroke_w,
                    fill_rule,
                    cap,
                    join,
                    dashed,
                    miter,
                    dash_on,
                    dash_off,
                    grad_to,
                };
                self.path_verbs.clear();
                self.path_points.clear();
                self.path_open = true;
                self.path_invalid = false;
                self.path_capped = false;
            }
            PATH_DRAW_MOVE | PATH_DRAW_LINE | PATH_DRAW_QUAD | PATH_DRAW_CUBIC | PATH_DRAW_CLOSE => {
                if !self.path_open || self.path_invalid || self.path_capped {
                    return Ok(());
                }
                let verb = c_byte - PATH_DRAW_MOVE;
                if self.path_verbs.is_empty() && verb != crate::drawlist::PATH_VERB_MOVE {
                    self.path_invalid = true;
                    self.r_drw_001 = true;
                    return Ok(());
                }
                let n = crate::drawlist::path_verb_points(verb).ok_or(())?;
                let view_rem = self.limits.max_path_points.saturating_sub(self.path_points_used) as usize;
                let max_pts = crate::limits::PATH_POINTS.min(view_rem);
                if self.path_verbs.len() >= crate::limits::PATH_VERBS || self.path_points.len() + n > max_pts {
                    self.path_capped = true;
                    return Ok(());
                }
                self.path_verbs.push(verb);
                for i in 0..n {
                    let x = self.clamp_coord(regs[i * 2]);
                    let y = self.clamp_coord(regs[i * 2 + 1]);
                    self.path_points.push((x, y));
                }
            }
            PATH_DRAW_END => {
                if !self.path_open {
                    return Ok(());
                }
                self.path_open = false;
                if self.path_invalid || self.path_verbs.is_empty() {
                    return Ok(());
                }
                let st = self.path_style;
                let cur = self.cur();
                let (mut x0, mut y0, mut x1, mut y1) = cur.clipped_aabb(&self.path_points);
                if st.stroke_w > 0.0 {
                    let pad = st.stroke_w * 0.5 * cur.linear_scale();
                    x0 = (x0 - pad).max(cur.clip_x0);
                    y0 = (y0 - pad).max(cur.clip_y0);
                    x1 = (x1 + pad).min(cur.clip_x1);
                    y1 = (y1 + pad).min(cur.clip_y1);
                }
                if !self.has_op_room(0) || !self.charge_area_16ths(self.fill_cost_16ths(x0, y0, x1, y1)) {
                    return Ok(());
                }
                let (rx0, ry0, rx1, ry1) = self.raster_box(x0, y0, x1, y1);
                let v = self.path_verbs.len();
                let p = self.path_points.len();
                let vpad = (v + 3) & !3;
                let (flags, grad_bytes) = if st.grad_to.is_some() { (0x02u8, 8usize) } else { (0u8, 0usize) };
                self.version = self.version.max(VERSION_V2);
                self.path_points_used = self.path_points_used.saturating_add(p as u32);
                self.write_op_head(crate::drawlist::OP_PATH_EX, flags, 28 + vpad + 8 * p + grad_bytes);
                self.write_color(st.color, rx0, ry0, rx1, ry1, false);
                self.buf.extend_from_slice(&st.stroke_w.to_le_bytes());
                self.buf.extend_from_slice(&[st.fill_rule, st.cap, st.join, st.dashed]);
                self.buf.extend_from_slice(&st.miter.to_le_bytes());
                self.buf.extend_from_slice(&st.dash_on.to_le_bytes());
                self.buf.extend_from_slice(&st.dash_off.to_le_bytes());
                self.buf.extend_from_slice(&(v as u16).to_le_bytes());
                self.buf.extend_from_slice(&(p as u16).to_le_bytes());
                self.buf.extend_from_slice(&self.path_verbs);
                self.buf.resize(self.buf.len() + (vpad - v), 0);
                for &(px, py) in &self.path_points {
                    self.buf.extend_from_slice(&px.to_le_bytes());
                    self.buf.extend_from_slice(&py.to_le_bytes());
                }
                if let Some((to_col, angle)) = st.grad_to {
                    self.write_color(to_col, rx0, ry0, rx1, ry1, false);
                    self.buf.extend_from_slice(&angle.to_le_bytes());
                }
            }
            _ => return Err(()),
        }
        Ok(())
    }

    /// Emits `IMAGE_DEF (0x4E)` (once per slot) + `IMAGE (0x4D)` for present slots,
    /// or the neutral-grey placeholder (`#808080`, `L§9.5`) for missing slots.
    pub fn emit_draw_image(&mut self, regs: &[f64], images: &crate::host::ImageSlotTable) {
        let slot_f = total(regs[0]).round();
        let slot = if (0.0..4.0).contains(&slot_f) { slot_f as u16 } else { u16::MAX };
        let fit = total(regs[1]).round().clamp(0.0, 2.0) as u8;
        let sampling = total(regs[2]).round().clamp(0.0, 1.0) as u8;
        let (x, y) = (self.clamp_coord(regs[3]), self.clamp_coord(regs[4]));
        let (w, h) = (self.clamp_ext(regs[5]), self.clamp_ext(regs[6]));
        let u0 = (total(regs[7]) as f32).clamp(0.0, 1.0);
        let v0 = (total(regs[8]) as f32).clamp(0.0, 1.0);
        let u1 = (total(regs[9]) as f32).clamp(0.0, 1.0);
        let v1 = (total(regs[10]) as f32).clamp(0.0, 1.0);
        let alpha = (total(regs[11]) as f32).clamp(0.0, 1.0);
        let max_r = (w.min(h) * 0.5).max(0.0);
        let radius = (total(regs[12]) as f32).clamp(0.0, max_r);

        let (x0, y0, x1, y1) =
            self.cur().clipped_aabb(&[(x, y), (x + w, y), (x, y + h), (x + w, y + h)]);
        let cost = self.fill_cost_16ths(x0, y0, x1, y1);
        let (rx0, ry0, rx1, ry1) = self.raster_box(x0, y0, x1, y1);

        if let Some(entry) = images.get(slot).filter(|s| s.present) {
            let bit = 1u8 << (entry.slot as u8);
            let need_def = self.defined_images & bit == 0;
            let extra = u16::from(need_def);
            if !self.has_op_room(extra) || !self.charge_area_16ths(cost) {
                return;
            }
            if need_def {
                self.defined_images |= bit;
                self.write_op_head(crate::drawlist::OP_IMAGE_DEF, 0, 40);
                self.buf.extend_from_slice(&entry.slot.to_le_bytes());
                self.buf.extend_from_slice(&entry.width_px.to_le_bytes());
                self.buf.extend_from_slice(&entry.height_px.to_le_bytes());
                self.buf.extend_from_slice(&0u16.to_le_bytes());
                self.buf.extend_from_slice(&entry.sha256);
            }
            self.version = self.version.max(VERSION_V2);
            self.write_op_head(crate::drawlist::OP_IMAGE, 0, 44);
            self.buf.extend_from_slice(&entry.slot.to_le_bytes());
            self.buf.push(fit);
            self.buf.push(sampling);
            for f in [x, y, w, h, u0, v0, u1, v1, alpha, radius] {
                self.buf.extend_from_slice(&f.to_le_bytes());
            }
            let a_u32 = (alpha * 255.0).round() as u32;
            let approx = (crate::host::MISSING_IMAGE_PLACEHOLDER_RGBA & 0xFFFF_FF00) | a_u32;
            self.paint_raster(rx0, ry0, rx1, ry1, approx, false);
        } else {
            if !self.has_op_room(0) || !self.charge_area_16ths(cost) {
                return;
            }
            let a_u32 = (alpha * 255.0).round() as u32;
            let col = (crate::host::MISSING_IMAGE_PLACEHOLDER_RGBA & 0xFFFF_FF00) | a_u32;
            if radius > 0.0 {
                self.write_op_head(0x03, 0, 24);
                for f in [x, y, w, h, radius] {
                    self.buf.extend_from_slice(&f.to_le_bytes());
                }
            } else {
                self.write_op_head(0x02, 0, 20);
                for f in [x, y, w, h] {
                    self.buf.extend_from_slice(&f.to_le_bytes());
                }
            }
            self.write_color(col, rx0, ry0, rx1, ry1, false);
        }
    }

    /// Closes any unbalanced `PUSH` scopes, runs the flash limiter (clamping
    /// colour deltas in-place if needed), finalizes the `MDL1` header, and
    /// returns `(mdl1_bytes, flash_clamped)`.
    pub fn finish(&mut self, limiter: &mut FlickerLimiter, dt_sec: f64) -> (&[u8], bool) {
        self.path_open = false;
        while self.stack_len > 1 {
            self.stack_len -= 1;
            self.write_op_head(0x11, 0, 0);
        }
        let byte_len = self.buf.len() as u32;
        self.buf[4..6].copy_from_slice(&self.version.to_le_bytes());
        self.buf[6..8].copy_from_slice(&self.op_count.to_le_bytes());
        self.buf[8..12].copy_from_slice(&byte_len.to_le_bytes());

        let clamped = limiter.enforce_and_clamp(
            &mut self.buf,
            &self.patches,
            &self.particle_boxes,
            &mut self.raster,
            dt_sec,
        );
        (&self.buf, clamped)
    }
}

fn truncate_a11y(s: &mut String) {
    let mut end = s.len();
    for (count, (idx, ch)) in s.char_indices().enumerate() {
        if count >= A11Y_GLYPHS as usize || idx + ch.len_utf8() > 192 {
            end = idx;
            break;
        }
    }
    s.truncate(end);
}

#[derive(Clone, Copy, Default, Debug)]
struct CellState {
    lum: f32,
    sat_red: bool,
    rgb: [u8; 3],
}

#[derive(Clone, Copy, Debug)]
struct FrameRecord {
    t_sec: f64,
    y_dir: [i8; GRID_CELLS],
    red_flip: u32,
    mean_dir: i8,
}

impl Default for FrameRecord {
    fn default() -> Self {
        Self {
            t_sec: 0.0,
            y_dir: [0; GRID_CELLS],
            red_flip: 0,
            mean_dir: 0,
        }
    }
}

/// Sliding 1-second 8x4-cell + full-canvas flash rate limiter (`CANVAS.md` §8.6).
#[derive(Clone, Debug)]
pub struct FlickerLimiter {
    initialized: bool,
    /// Per cell, the state at the last luminance extremum (the anchor): a transition is a
    /// swing of ≥ 0.1 from it, however many frames the swing is spread over.
    prev_cells: [CellState; GRID_CELLS],
    /// Direction of each cell's last counted transition; a cell moving on in that direction
    /// carries its anchor with it instead of counting again.
    last_dir: [i8; GRID_CELLS],
    last_mean_dir: i8,
    prev_mean_lum: f32,
    prev_mean_rgb: [u8; 3],
    history: [FrameRecord; HISTORY_CAP],
    head: usize,
    len: usize,
    clock_s: f64,
}

impl Default for FlickerLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl FlickerLimiter {
    pub fn new() -> Self {
        Self {
            initialized: false,
            prev_cells: [CellState::default(); GRID_CELLS],
            last_dir: [0; GRID_CELLS],
            last_mean_dir: 0,
            prev_mean_lum: 0.0,
            prev_mean_rgb: [0, 0, 0],
            history: [FrameRecord::default(); HISTORY_CAP],
            head: 0,
            len: 0,
            clock_s: 0.0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    fn enforce_and_clamp(
        &mut self,
        mdl_buf: &mut [u8],
        patches: &[ColorPatch],
        boxes: &[ParticleBox],
        raster: &mut [[u8; 4]; RASTER_W * RASTER_H],
        dt_sec: f64,
    ) -> bool {
        let dt = if dt_sec.is_finite() && dt_sec > 0.0 { dt_sec } else { 1.0 / 30.0 };
        self.clock_s += dt;
        self.prune_window();

        let (mut cells, mut mean_lum, mut mean_rgb) = measure_raster(raster);
        if !self.initialized {
            self.initialized = true;
            self.prev_cells = cells;
            self.prev_mean_lum = mean_lum;
            self.prev_mean_rgb = mean_rgb;
            return false;
        }

        let mut cand = self.diff_against_prev(&cells, mean_lum);
        let clamped = if self.would_exceed_budget(&cand) {
            self.clamp_mdl_colors(mdl_buf, patches, boxes, raster);
            let measured = measure_raster(raster);
            cells = measured.0;
            mean_lum = measured.1;
            mean_rgb = measured.2;
            cand = self.diff_against_prev(&cells, mean_lum);
            true
        } else {
            false
        };

        self.push_record(cand);
        // Anchors move only to a new extremum (WCAG counts swings, not frame-to-frame steps):
        // a ramp of sub-0.1 steps still counts once it has swung 0.1, whatever the frame rate.
        let onward = |dir: i8, anchor: f32, cur: f32| (dir > 0 && cur > anchor) || (dir < 0 && cur < anchor);
        for i in 0..GRID_CELLS {
            let flipped = (cand.red_flip & (1 << i)) != 0;
            if cand.y_dir[i] != 0 {
                self.last_dir[i] = cand.y_dir[i];
            }
            if cand.y_dir[i] != 0 || flipped || onward(self.last_dir[i], self.prev_cells[i].lum, cells[i].lum) {
                self.prev_cells[i] = cells[i];
            }
        }
        if cand.mean_dir != 0 {
            self.last_mean_dir = cand.mean_dir;
        }
        if cand.mean_dir != 0 || onward(self.last_mean_dir, self.prev_mean_lum, mean_lum) {
            self.prev_mean_lum = mean_lum;
            self.prev_mean_rgb = mean_rgb;
        }
        clamped
    }

    fn prune_window(&mut self) {
        let cutoff = self.clock_s - 1.0;
        while self.len > 0 {
            let idx = (self.head + HISTORY_CAP - self.len) % HISTORY_CAP;
            if self.history[idx].t_sec <= cutoff {
                self.len -= 1;
            } else {
                break;
            }
        }
    }

    fn push_record(&mut self, rec: FrameRecord) {
        self.history[self.head] = rec;
        self.head = (self.head + 1) % HISTORY_CAP;
        if self.len < HISTORY_CAP {
            self.len += 1;
        }
    }

    fn diff_against_prev(&self, cells: &[CellState; GRID_CELLS], mean_lum: f32) -> FrameRecord {
        let mut rec = FrameRecord { t_sec: self.clock_s, ..FrameRecord::default() };
        for (i, cur) in cells.iter().enumerate() {
            let prev = self.prev_cells[i];
            rec.y_dir[i] = lum_transition(prev.lum, cur.lum);
            if prev.sat_red != cur.sat_red {
                rec.red_flip |= 1u32 << i;
            }
        }
        rec.mean_dir = lum_transition(self.prev_mean_lum, mean_lum);
        rec
    }

    fn would_exceed_budget(&self, cand: &FrameRecord) -> bool {
        let mut bad_cells = 0usize;
        for cell in 0..GRID_CELLS {
            let mut last_dir: i8 = 0;
            let mut lum_alt = 0u32;
            let mut red_flips = 0u32;
            for k in (1..=self.len).rev() {
                let r = &self.history[(self.head + HISTORY_CAP - k) % HISTORY_CAP];
                let d = r.y_dir[cell];
                if d != 0 && d != last_dir {
                    lum_alt += 1;
                    last_dir = d;
                }
                if (r.red_flip & (1u32 << cell)) != 0 {
                    red_flips += 1;
                }
            }
            let cd = cand.y_dir[cell];
            if cd != 0 && cd != last_dir {
                lum_alt += 1;
            }
            if (cand.red_flip & (1u32 << cell)) != 0 {
                red_flips += 1;
            }
            if lum_alt >= 6 || red_flips >= 6 {
                bad_cells += 1;
            }
        }
        if bad_cells >= 8 {
            return true;
        }
        let mut last_mean: i8 = 0;
        let mut mean_alt = 0u32;
        for k in (1..=self.len).rev() {
            let d = self.history[(self.head + HISTORY_CAP - k) % HISTORY_CAP].mean_dir;
            if d != 0 && d != last_mean {
                mean_alt += 1;
                last_mean = d;
            }
        }
        if cand.mean_dir != 0 && cand.mean_dir != last_mean {
            mean_alt += 1;
        }
        mean_alt >= 6
    }

    fn clamp_mdl_colors(
        &self,
        mdl_buf: &mut [u8],
        patches: &[ColorPatch],
        boxes: &[ParticleBox],
        raster: &mut [[u8; 4]; RASTER_W * RASTER_H],
    ) {
        // A downgraded Clear scope is recorded by rewriting its shared BLEND_MODE byte to SrcOver;
        // every pass reads that byte, so all patches of the scope (earlier and later) get the nop
        // colour. Downgrades only grow, so dry passes reach a fixpoint before colours are written.
        while let Some(boff) = self.clamp_pass(mdl_buf, patches, boxes, raster, false) {
            mdl_buf[boff as usize] = BlendMode::SrcOver as u8;
        }
        let late = self.clamp_pass(mdl_buf, patches, boxes, raster, true);
        assert!(late.is_none(), "flicker clamp: write pass downgraded scope at {late:?} after fixpoint");
    }

    /// Paints `raster` with clamped colours (written to `mdl_buf` only when `write`); returns the
    /// BLEND_MODE offset of the first Clear scope that must be downgraded, aborting the pass.
    fn clamp_pass(
        &self,
        mdl_buf: &mut [u8],
        patches: &[ColorPatch],
        boxes: &[ParticleBox],
        raster: &mut [[u8; 4]; RASTER_W * RASTER_H],
        write: bool,
    ) -> Option<u32> {
        raster.fill([0, 0, 0, 0]);
        for p in patches {
            let off = p.offset as usize;
            let read = |buf: &[u8], at: usize| u32::from_le_bytes([buf[at], buf[at + 1], buf[at + 2], buf[at + 3]]);
            let colors = if p.ramp.is_some() { 2 } else { 1 };
            let orig = match p.stand_in {
                Some(si) => [si.mean, 0],
                None => [read(mdl_buf, off), if colors == 2 { read(mdl_buf, off + 4) } else { 0 }],
            };
            let ref_rgb = self.ref_rgb_for_patch(p);
            let (clamped, eff_blend) = if p.is_clear || p.blend == BlendMode::SrcOver {
                (orig.map(|c| clamp_rgba_toward(c, ref_rgb)), p.blend)
            } else if p.blend == BlendMode::Clear {
                let boff = p.blend_op_offset.expect("non-SrcOver patch always records its BLEND_MODE offset");
                let nop = (u32::from(ref_rgb[0]) << 24)
                    | (u32::from(ref_rgb[1]) << 16)
                    | (u32::from(ref_rgb[2]) << 8);
                if mdl_buf[boff as usize] == BlendMode::SrcOver as u8 {
                    ([nop; 2], BlendMode::SrcOver)
                } else {
                    let dst_avg = avg_raster_pre(raster, p.rx0, p.ry0, p.rx1, p.ry1);
                    let out = BlendMode::Clear.composite([0.0; 4], dst_avg, 1.0);
                    if !color_within_delta(pre_to_u8_rgb(out), ref_rgb) {
                        return Some(boff);
                    }
                    (orig, BlendMode::Clear)
                }
            } else {
                let dst_avg = avg_raster_pre(raster, p.rx0, p.ry0, p.rx1, p.ry1);
                (orig.map(|c| clamp_blended_rgba(c, p.blend, p.alpha, dst_avg, ref_rgb)), p.blend)
            };
            if write && p.stand_in.is_some() {
                let si = p.stand_in.expect("checked");
                if clamped[0] != si.mean {
                    let at = si.op_at as usize;
                    mdl_buf[at] = crate::drawlist::OP_RECT;
                    mdl_buf[at + 1] = 0;
                    for (i, f) in si.rect.iter().enumerate() {
                        mdl_buf[at + 4 + 4 * i..at + 8 + 4 * i].copy_from_slice(&f.to_le_bytes());
                    }
                    mdl_buf[at + 20..at + 24].copy_from_slice(&clamped[0].to_le_bytes());
                }
            } else if write {
                for (i, c) in clamped.iter().take(colors).enumerate() {
                    mdl_buf[off + 4 * i..off + 4 * i + 4].copy_from_slice(&c.to_le_bytes());
                }
            }
            match p.ramp {
                Some(r) => {
                    // A particle op carries its own copy of the mode: a
                    // downgraded `clear` is rewritten there too.
                    if write && eff_blend != p.blend {
                        mdl_buf[r.blend_byte as usize] = eff_blend as u8;
                    }
                    let span = &boxes[r.first as usize..(r.first + r.len) as usize];
                    paint_particles(raster, span, clamped[0], clamped[1], eff_blend, p.alpha);
                }
                None => paint_raster_with(raster, p.rx0, p.ry0, p.rx1, p.ry1, clamped[0], p.is_clear, eff_blend, p.alpha, p.cover),
            }
        }
        None
    }

    fn ref_rgb_for_patch(&self, p: &ColorPatch) -> [u8; 3] {
        if p.is_clear || p.rx0 >= p.rx1 || p.ry0 >= p.ry1 {
            return self.prev_mean_rgb;
        }
        let cx0 = (usize::from(p.rx0) / CELL_W).min(GRID_COLS - 1);
        let cx1 = (usize::from(p.rx1.saturating_sub(1)) / CELL_W).min(GRID_COLS - 1);
        let cy0 = (usize::from(p.ry0) / CELL_H).min(GRID_ROWS - 1);
        let cy1 = (usize::from(p.ry1.saturating_sub(1)) / CELL_H).min(GRID_ROWS - 1);
        let (mut sr, mut sg, mut sb, mut n) = (0u32, 0u32, 0u32, 0u32);
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                let rgb = self.prev_cells[cy * GRID_COLS + cx].rgb;
                sr += u32::from(rgb[0]);
                sg += u32::from(rgb[1]);
                sb += u32::from(rgb[2]);
                n += 1;
            }
        }
        if n == 0 {
            self.prev_mean_rgb
        } else {
            [((sr + n / 2) / n) as u8, ((sg + n / 2) / n) as u8, ((sb + n / 2) / n) as u8]
        }
    }
}

fn srgb_to_linear(u: u8) -> f32 {
    let c = f64::from(u) / 255.0;
    if c <= 0.04045 {
        (c / 12.92) as f32
    } else {
        pow((c + 0.055) / 1.055, 2.4) as f32
    }
}

fn rel_lum(r: u8, g: u8, b: u8) -> f32 {
    0.2126 * srgb_to_linear(r) + 0.7152 * srgb_to_linear(g) + 0.0722 * srgb_to_linear(b)
}

fn is_sat_red(r: u8, g: u8, b: u8) -> bool {
    let sum = u32::from(r) + u32::from(g) + u32::from(b);
    r >= 50 && sum > 0 && u32::from(r) * 5 >= sum * 4
}

fn lum_transition(prev: f32, cur: f32) -> i8 {
    let diff = cur - prev;
    if diff.abs() >= 0.10 && prev.min(cur) < 0.80 {
        if diff > 0.0 { 1 } else { -1 }
    } else {
        0
    }
}

fn clamp_rgba_toward(src_rgba: u32, ref_rgb: [u8; 3]) -> u32 {
    let [sr, sg, sb, sa] = unpack_rgba(src_rgba);
    let ref_lum = rel_lum(ref_rgb[0], ref_rgb[1], ref_rgb[2]);
    let ref_red = is_sat_red(ref_rgb[0], ref_rgb[1], ref_rgb[2]);
    let blend = |t: f32| -> [u8; 3] {
        let ch = |a: u8, b: u8| {
            (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round().clamp(0.0, 255.0) as u8
        };
        [ch(ref_rgb[0], sr), ch(ref_rgb[1], sg), ch(ref_rgb[2], sb)]
    };
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    let ok = |rgb: [u8; 3]| -> bool {
        (rel_lum(rgb[0], rgb[1], rgb[2]) - ref_lum).abs() <= 0.06
            && is_sat_red(rgb[0], rgb[1], rgb[2]) == ref_red
    };
    if ok([sr, sg, sb]) {
        return src_rgba;
    }
    for _ in 0..8 {
        let mid = 0.5 * (lo + hi);
        if ok(blend(mid)) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let [r, g, b] = blend(lo);
    (u32::from(r) << 24) | (u32::from(g) << 16) | (u32::from(b) << 8) | u32::from(sa)
}

#[allow(clippy::too_many_arguments)]
fn paint_raster_with(
    raster: &mut [[u8; 4]; RASTER_W * RASTER_H],
    rx0: u8,
    ry0: u8,
    rx1: u8,
    ry1: u8,
    color: u32,
    is_clear: bool,
    blend: BlendMode,
    scope_alpha: f32,
    cover: f32,
) {
    let [sr, sg, sb, sa] = unpack_rgba(color);
    if is_clear {
        let a = f32::from(sa) / 255.0;
        let px = [
            (f32::from(sr) * a).round() as u8,
            (f32::from(sg) * a).round() as u8,
            (f32::from(sb) * a).round() as u8,
            sa,
        ];
        raster.fill(px);
        return;
    }
    let a = ((f32::from(sa) / 255.0) * scope_alpha).clamp(0.0, 1.0);
    if a == 0.0 && !matches!(blend, BlendMode::Clear | BlendMode::Mask) {
        return;
    }
    let src_pre = [
        (f32::from(sr) / 255.0) * a,
        (f32::from(sg) / 255.0) * a,
        (f32::from(sb) / 255.0) * a,
        a,
    ];
    for y in usize::from(ry0)..usize::from(ry1) {
        let row = y * RASTER_W;
        for x in usize::from(rx0)..usize::from(rx1) {
            let dst = raster[row + x];
            let dst_pre = [
                f32::from(dst[0]) / 255.0,
                f32::from(dst[1]) / 255.0,
                f32::from(dst[2]) / 255.0,
                f32::from(dst[3]) / 255.0,
            ];
            let out = blend.composite(src_pre, dst_pre, cover);
            raster[row + x] = [
                (out[0] * 255.0).round().clamp(0.0, 255.0) as u8,
                (out[1] * 255.0).round().clamp(0.0, 255.0) as u8,
                (out[2] * 255.0).round().clamp(0.0, 255.0) as u8,
                (out[3] * 255.0).round().clamp(0.0, 255.0) as u8,
            ];
        }
    }
}

fn paint_particles(
    raster: &mut [[u8; 4]; RASTER_W * RASTER_H],
    boxes: &[ParticleBox],
    color0: u32,
    color1: u32,
    blend: BlendMode,
    scope_alpha: f32,
) {
    for b in boxes {
        let color = particle_color(color0, color1, b.t);
        paint_raster_with(raster, b.rx0, b.ry0, b.rx1, b.ry1, color, false, blend, scope_alpha, b.cover);
    }
}

fn avg_raster_pre(
    raster: &[[u8; 4]; RASTER_W * RASTER_H],
    rx0: u8,
    ry0: u8,
    rx1: u8,
    ry1: u8,
) -> [f32; 4] {
    if rx0 >= rx1 || ry0 >= ry1 {
        return [0.0; 4];
    }
    let (mut r, mut g, mut b, mut a, mut n) = (0u32, 0u32, 0u32, 0u32, 0u32);
    for y in usize::from(ry0)..usize::from(ry1) {
        let row = y * RASTER_W;
        for x in usize::from(rx0)..usize::from(rx1) {
            let px = raster[row + x];
            r += u32::from(px[0]);
            g += u32::from(px[1]);
            b += u32::from(px[2]);
            a += u32::from(px[3]);
            n += 1;
        }
    }
    let denom = (n as f32) * 255.0;
    [r as f32 / denom, g as f32 / denom, b as f32 / denom, a as f32 / denom]
}

fn pre_to_u8_rgb(px: [f32; 4]) -> [u8; 3] {
    [
        (px[0] * 255.0).round().clamp(0.0, 255.0) as u8,
        (px[1] * 255.0).round().clamp(0.0, 255.0) as u8,
        (px[2] * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn color_within_delta(rgb: [u8; 3], ref_rgb: [u8; 3]) -> bool {
    let ref_lum = rel_lum(ref_rgb[0], ref_rgb[1], ref_rgb[2]);
    let ref_red = is_sat_red(ref_rgb[0], ref_rgb[1], ref_rgb[2]);
    (rel_lum(rgb[0], rgb[1], rgb[2]) - ref_lum).abs() <= 0.06
        && is_sat_red(rgb[0], rgb[1], rgb[2]) == ref_red
}

/// Clamps a non-`SrcOver` op's source alpha so its **post-compositing** result
/// over `dst_avg` stays within the WCAG flash tolerance of `ref_rgb` (`CANVAS.md` §8.6).
fn clamp_blended_rgba(
    src_rgba: u32,
    blend: BlendMode,
    scope_alpha: f32,
    dst_avg: [f32; 4],
    ref_rgb: [u8; 3],
) -> u32 {
    let [sr, sg, sb, sa] = unpack_rgba(src_rgba);
    let eval_at_alpha = |a_u8: u8| -> [u8; 3] {
        let a = ((f32::from(a_u8) / 255.0) * scope_alpha).clamp(0.0, 1.0);
        let src_pre = [
            (f32::from(sr) / 255.0) * a,
            (f32::from(sg) / 255.0) * a,
            (f32::from(sb) / 255.0) * a,
            a,
        ];
        pre_to_u8_rgb(blend.composite(src_pre, dst_avg, 1.0))
    };
    if color_within_delta(eval_at_alpha(sa), ref_rgb) {
        return src_rgba;
    }
    // Identity alpha leaves dst unchanged: 255 for Mask (d * as), 0 for all other modes.
    let identity_a = if blend == BlendMode::Mask { 255.0f32 } else { 0.0f32 };
    let target_a = f32::from(sa);
    let alpha_at = |t: f32| -> u8 {
        (identity_a + (target_a - identity_a) * t).round().clamp(0.0, 255.0) as u8
    };
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    for _ in 0..8 {
        let mid = 0.5 * (lo + hi);
        if color_within_delta(eval_at_alpha(alpha_at(mid)), ref_rgb) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let a = alpha_at(lo);
    (u32::from(sr) << 24) | (u32::from(sg) << 16) | (u32::from(sb) << 8) | u32::from(a)
}

fn measure_raster(
    raster: &[[u8; 4]; RASTER_W * RASTER_H],
) -> ([CellState; GRID_CELLS], f32, [u8; 3]) {
    let mut cells = [CellState::default(); GRID_CELLS];
    let (mut total_r, mut total_g, mut total_b) = (0u32, 0u32, 0u32);
    let mut total_lum = 0.0f32;
    let cell_px = (CELL_W * CELL_H) as u32;
    for cy in 0..GRID_ROWS {
        for cx in 0..GRID_COLS {
            let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
            for dy in 0..CELL_H {
                let row = (cy * CELL_H + dy) * RASTER_W + cx * CELL_W;
                for dx in 0..CELL_W {
                    let px = raster[row + dx];
                    sr += u32::from(px[0]);
                    sg += u32::from(px[1]);
                    sb += u32::from(px[2]);
                }
            }
            let mr = ((sr + cell_px / 2) / cell_px) as u8;
            let mg = ((sg + cell_px / 2) / cell_px) as u8;
            let mb = ((sb + cell_px / 2) / cell_px) as u8;
            let lum = rel_lum(mr, mg, mb);
            cells[cy * GRID_COLS + cx] = CellState {
                lum,
                sat_red: is_sat_red(mr, mg, mb),
                rgb: [mr, mg, mb],
            };
            total_r += u32::from(mr);
            total_g += u32::from(mg);
            total_b += u32::from(mb);
            total_lum += lum;
        }
    }
    let n = GRID_CELLS as u32;
    let mean_rgb = [
        ((total_r + n / 2) / n) as u8,
        ((total_g + n / 2) / n) as u8,
        ((total_b + n / 2) / n) as u8,
    ];
    (cells, total_lum / (GRID_CELLS as f32), mean_rgb)
}
