//! `MDL1` binary encoder with geometry clamping, op/glyph limits, and 1/16-unit area metering.

mod keys;
mod motion;
mod scene;

pub use keys::{KeyFx, PopoverStyle, PopoverTarget, ShadeKey, SHADE_KEYS_MAX};

use super::particles::{PARTICLES_HEAD, PARTICLE_STRIDE};
use super::*;
use crate::limits::{PARTICLES_MAX, PARTICLE_INSTANCES_PER_VIEW};

#[derive(Clone, Copy, Debug)]
pub struct BudgetCfg {
    pub max_bytes: usize,
    pub max_ops: u16,
    pub max_area_units: u32,
    pub max_glyphs: u32,
}

impl BudgetCfg {
    pub const KEYBOARD_THEME: Self = Self {
        max_bytes: 1024 * 1024,
        max_ops: 65_535,
        max_area_units: 16_384,
        max_glyphs: 32_768,
    };

    pub const WIDGET_VIEW: Self = Self {
        max_bytes: 32 * 1024,
        max_ops: 256,
        max_area_units: 768,
        max_glyphs: 256,
    };
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FillOpts {
    pub outline_width: Option<f32>,
    pub grad_to: Option<(u32, f32)>,
    pub squircle: bool,
}

/// Options for `MDL1` v2 `PATH_EX 0x4B` (`CANVAS.md` §8.9, `LANGUAGE.md` §16.4b).
#[derive(Clone, Copy, Debug)]
pub struct PathExOpts {
    pub stroke_width: f32,
    pub fill_rule: u8,
    pub cap: u8,
    pub join: u8,
    pub miter_limit: f32,
    pub dash: (f32, f32),
    pub grad_to: Option<(u32, f32)>,
}

impl Default for PathExOpts {
    fn default() -> Self {
        Self {
            stroke_width: 0.0,
            fill_rule: PATH_FILL_NONZERO,
            cap: PATH_CAP_BUTT,
            join: PATH_JOIN_MITER,
            miter_limit: 4.0,
            dash: (0.0, 0.0),
            grad_to: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradStop {
    pub color: u32,
    pub t: f32,
}

/// Options for `Encoder::text_box` (`TEXT_BOX 0x4C`, `CANVAS.md` §8.10, `LANGUAGE.md` §16.4b).
#[derive(Clone, Debug)]
pub struct TextBoxOpts<'a> {
    pub size: f32,
    /// `lineHeight` multiplier (`0.8..=3.0`, default `1.25`).
    pub line_height: f32,
    pub color: u32,
    /// `0=left, 1=center, 2=right, 3=justify`.
    pub align: u8,
    /// `0=top, 1=middle, 2=bottom`.
    pub valign: u8,
    /// `0=light, 1=regular, 2=medium, 3=semibold/bold`.
    pub weight: u8,
    /// `KIT_FONTS` ordinal (`0..=4`).
    pub family: u8,
    pub overflow: crate::text::Overflow,
    pub max_lines: u8,
    /// Maximum allowed font size (`40.0` for canvas/non-text hosts, `96.0` for `text` hosts).
    pub max_size: f32,
    pub spans: &'a [crate::text::InputSpan],
}

impl Default for TextBoxOpts<'_> {
    fn default() -> Self {
        Self {
            size: crate::text::DEFAULT_TEXT_BOX_SIZE,
            line_height: crate::text::DEFAULT_LINE_HEIGHT,
            color: 0x0000_00FF,
            align: 0,
            valign: 0,
            weight: 1,
            family: 0,
            overflow: crate::text::Overflow::Clip,
            max_lines: crate::limits::TEXT_BOX_LINES as u8,
            max_size: crate::text::TEXT_BOX_SIZE_MAX_TEXT_HOST,
            spans: &[],
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct StackFrame {
    xform: [f32; 6],
    clip: [f32; 4],
    /// `CLIP` + `CLIP_PATH` ops this scope wrote: the validator counts clip depth per op (`MDL1.md` §3.2 `CLIP`).
    clip_ops: u8,
    blend: BlendMode,
}

pub struct Encoder {
    buf: Vec<u8>,
    version: u16,
    view_w: f32,
    view_h: f32,
    budget: BudgetCfg,
    op_count: u16,
    area_q16: u32,
    glyph_count: u32,
    path_points_used: u32,
    max_path_points: u32,
    particle_count: u32,
    a11y_emitted: bool,
    /// Bit per image slot (`IMAGE_SLOTS_V3` of them).
    defined_images: u32,
    stack: Vec<StackFrame>,
    clip_depth: u8,
    pub dropped_ops: u32,
    pub dropped_area: u32,
    /// Paths cut off by the per-path verb or point cap or the per-view point cap (the kept prefix was drawn).
    pub cut_paths: u32,
    pub r_drw_001: u32,
}

impl Encoder {
    pub fn new(view_w: f32, view_h: f32, budget: BudgetCfg) -> Self {
        let vw = view_w.clamp(1.0, 8191.0);
        let vh = view_h.clamp(1.0, 8191.0);
        let mut buf = Vec::with_capacity(1024);
        buf.extend_from_slice(&MAGIC);
        buf.extend_from_slice(&VERSION.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&(HEADER_LEN as u32).to_le_bytes());
        let wq = (vw * 8.0).round().clamp(1.0, u16::MAX as f32) as u16;
        let hq = (vh * 8.0).round().clamp(1.0, u16::MAX as f32) as u16;
        buf.extend_from_slice(&wq.to_le_bytes());
        buf.extend_from_slice(&hq.to_le_bytes());
        Self {
            buf,
            version: VERSION,
            view_w: vw,
            view_h: vh,
            budget,
            op_count: 0,
            area_q16: 0,
            glyph_count: 0,
            path_points_used: 0,
            max_path_points: crate::limits::PATH_VIEW_POINTS_DEFAULT,
            particle_count: 0,
            a11y_emitted: false,
            defined_images: 0,
            stack: Vec::with_capacity(8),
            clip_depth: 0,
            dropped_ops: 0,
            dropped_area: 0,
            cut_paths: 0,
            r_drw_001: 0,
        }
    }

    /// What this list left out to stay in its budget, in words, or `None` when it drew everything it was given.
    #[must_use]
    pub fn over_budget(&self) -> Option<String> {
        let mut parts = Vec::new();
        if self.dropped_ops > 0 {
            parts.push(format!(
                "{} draw ops left out past {} ops / {} bytes / {} glyphs",
                self.dropped_ops, self.budget.max_ops, self.budget.max_bytes, self.budget.max_glyphs
            ));
        }
        if self.dropped_area > 0 {
            parts.push(format!("{} draw ops left out past the area budget of {} units", self.dropped_area, self.budget.max_area_units));
        }
        if self.cut_paths > 0 {
            parts.push(format!(
                "{} paths cut off past {} verbs / {} points a path or {} points a view",
                self.cut_paths,
                crate::limits::PATH_VERBS,
                crate::limits::PATH_POINTS,
                self.max_path_points
            ));
        }
        (!parts.is_empty()).then(|| parts.join("; "))
    }

    pub fn set_max_path_points(&mut self, cap: u32) {
        self.max_path_points = cap.min(crate::limits::PATH_VIEW_POINTS_DEFAULT);
    }

    pub fn path_points_remaining(&self) -> usize {
        self.max_path_points.saturating_sub(self.path_points_used) as usize
    }

    pub fn op_count(&self) -> u16 {
        self.op_count
    }

    pub fn view_size(&self) -> (f32, f32) {
        (self.view_w, self.view_h)
    }

    /// Bytes encoded so far (header counts not yet patched); hosts hash region spans from it.
    pub fn encoded(&self) -> &[u8] {
        &self.buf
    }

    /// Appends every op of a validated sub-list (e.g. a T1 `view backdrop` or `draw.field`).
    /// The sub-list's own encoder already enforced its area/glyph budget.
    pub fn append_list(&mut self, sub: &[u8]) -> Result<(), ValidateError> {
        self.append_view(sub, |_, _, _| {}).map(|_| ())
    }

    /// [`Self::append_list`] with `legend(self, (x, y), colour)` in place of every [`LEGEND_MARK`]. True when
    /// there was one. A list that is no key's view has none to place.
    pub fn append_view(&mut self, sub: &[u8], mut legend: impl FnMut(&mut Self, (f32, f32), u32)) -> Result<bool, ValidateError> {
        let (header, iter) = OpIter::new_checked(sub, self.budget.max_bytes, self.budget.max_ops)?;
        let (mut p_cur, mut p_max, mut c_cur, mut c_max) = (0usize, 0usize, 0u8, 0u8);
        let mut c_stack = [0u8; 8];
        for op in iter {
            match op.opcode {
                OP_PUSH => {
                    c_stack[p_cur] = 0;
                    p_cur += 1;
                    p_max = p_max.max(p_cur);
                }
                OP_POP => {
                    p_cur -= 1;
                    c_cur = c_cur.saturating_sub(c_stack[p_cur]);
                }
                OP_CLIP | OP_CLIP_PATH => {
                    c_cur += 1;
                    c_stack[p_cur - 1] += 1;
                    c_max = c_max.max(c_cur);
                }
                _ => {}
            }
        }
        if self.stack.len() + p_max > 8 {
            return Err(ValidateError::StackOverflow);
        }
        if self.clip_depth + c_max > 4 {
            return Err(ValidateError::ClipDepthOverflow);
        }
        let fits_ops = u32::from(self.op_count) + u32::from(header.op_count) <= u32::from(self.budget.max_ops);
        if !fits_ops || self.buf.len() + sub.len() - HEADER_LEN > self.budget.max_bytes {
            self.dropped_ops += u32::from(header.op_count);
            return Ok(false);
        }
        let (mut from, mut at, mut marked) = (HEADER_LEN, HEADER_LEN, false);
        for op in OpIter::new_checked(sub, self.budget.max_bytes, self.budget.max_ops)?.1 {
            let next = at + 4 + op.payload.len();
            if op.opcode == OP_TEXT && op.payload[18..20] == [LEGEND_MARK.len() as u8, 0] && op.payload[20..].starts_with(LEGEND_MARK.as_bytes()) {
                self.buf.extend_from_slice(&sub[from..at]);
                let num = |i: usize| f32::from_le_bytes(op.payload[i..i + 4].try_into().expect("validated"));
                legend(self, (num(0), num(4)), u32::from_le_bytes(op.payload[12..16].try_into().expect("validated")));
                (from, marked) = (next, true);
            } else if op.opcode == OP_IMAGE_DEF && !self.declares(op.payload[0]) {
                self.buf.extend_from_slice(&sub[from..at]);
                from = next;
            } else {
                self.op_count += 1;
            }
            at = next;
        }
        self.buf.extend_from_slice(&sub[from..]);
        if header.version >= VERSION_V3 {
            self.need_v3();
        }
        if header.version >= VERSION_V4 {
            self.need_v4();
        }
        self.version = self.version.max(header.version);
        Ok(marked)
    }

    /// Takes note of an `IMAGE_DEF` for `slot`; false when this list has one already (each key's view brings its own).
    fn declares(&mut self, slot: u8) -> bool {
        let bit = 1u32 << slot;
        let new = self.defined_images & bit == 0;
        self.defined_images |= bit;
        new
    }

    pub fn finish(mut self) -> Vec<u8> {
        while !self.stack.is_empty() {
            let _ = self.pop();
        }
        self.declare_first();
        let len = self.buf.len() as u32;
        self.buf[4..6].copy_from_slice(&self.version.to_le_bytes());
        self.buf[6..8].copy_from_slice(&self.op_count.to_le_bytes());
        self.buf[8..12].copy_from_slice(&len.to_le_bytes());
        self.buf
    }

    /// Moves every `IMAGE_DEF` after the first `POSE` in front of the first `PUSH`: a player skips a scope that shows
    /// nothing, and what the scope declared with it.
    fn declare_first(&mut self) {
        if self.defined_images == 0 {
            return;
        }
        let (mut open, mut posed, mut defs) = (None, false, Vec::new());
        let mut at = HEADER_LEN;
        while at < self.buf.len() {
            let next = at + usize::from(u16::from_le_bytes([self.buf[at + 2], self.buf[at + 3]]));
            match self.buf[at] {
                OP_PUSH => open = open.or(Some(at)),
                OP_POSE => posed = true,
                OP_IMAGE_DEF if posed => defs.push(at..next),
                _ => {}
            }
            at = next;
        }
        let Some(open) = open else { return };
        let moved: Vec<u8> = defs.iter().flat_map(|d| self.buf[d.clone()].to_vec()).collect();
        for d in defs.into_iter().rev() {
            self.buf.drain(d);
        }
        self.buf.splice(open..open, moved);
    }

    fn clamp_coord(&self, v: f32) -> f32 {
        let lim = 4.0 * self.view_w.max(self.view_h);
        if v.is_finite() { v.clamp(-lim, lim) } else { 0.0 }
    }

    fn clamp_stroke(v: f32) -> f32 {
        if v.is_finite() { v.clamp(0.25, 32.0) } else { 1.0 }
    }

    fn current_xform(&self) -> [f32; 6] {
        self.stack.last().map_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], |f| f.xform)
    }

    fn current_clip(&self) -> [f32; 4] {
        self.stack.last().map_or([0.0, 0.0, self.view_w, self.view_h], |f| f.clip)
    }

    fn current_blend(&self) -> BlendMode {
        self.stack.last().map_or(BlendMode::SrcOver, |f| f.blend)
    }

    fn fill_area_q16(&self, x: f32, y: f32, w: f32, h: f32) -> u32 {
        let [a, b, c, d, tx, ty] = self.current_xform();
        let corners = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)];
        let (mut x0, mut y0) = (f32::INFINITY, f32::INFINITY);
        let (mut x1, mut y1) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        for (px, py) in corners {
            let qx = a * px + c * py + tx;
            let qy = b * px + d * py + ty;
            x0 = x0.min(qx);
            y0 = y0.min(qy);
            x1 = x1.max(qx);
            y1 = y1.max(qy);
        }
        let [cx, cy, cw, ch] = self.current_clip();
        let ix0 = x0.max(cx).max(0.0);
        let iy0 = y0.max(cy).max(0.0);
        let ix1 = x1.min(cx + cw).min(self.view_w);
        let iy1 = y1.min(cy + ch).min(self.view_h);
        let area = (ix1 - ix0).max(0.0) * (iy1 - iy0).max(0.0);
        let unit_area = (self.view_w * self.view_h / 64.0).max(1.0);
        let units = (area / unit_area).ceil().max(1.0) as u32;
        units.saturating_mul(16)
    }

    fn admit(&mut self, add_bytes: usize, cost_q16: u32, add_glyphs: u32) -> bool {
        self.admit_blended(add_bytes, cost_q16, add_glyphs, self.current_blend())
    }

    /// [`Self::admit`] for an op that composites with `blend`.
    fn admit_blended(&mut self, add_bytes: usize, cost_q16: u32, add_glyphs: u32, blend: BlendMode) -> bool {
        if self.op_count == u16::MAX
            || self.op_count >= self.budget.max_ops
            || self.buf.len().saturating_add(add_bytes) > self.budget.max_bytes
            || self.glyph_count.saturating_add(add_glyphs) > self.budget.max_glyphs
        {
            self.dropped_ops = self.dropped_ops.saturating_add(1);
            return false;
        }
        let scaled_q16 = cost_q16.saturating_mul(blend.area_multiplier());
        let max_q16 = self.budget.max_area_units.saturating_mul(16);
        if scaled_q16 > 0 && self.area_q16.saturating_add(scaled_q16) > max_q16 {
            self.dropped_area = self.dropped_area.saturating_add(1);
            return false;
        }
        self.area_q16 = self.area_q16.saturating_add(scaled_q16);
        self.glyph_count = self.glyph_count.saturating_add(add_glyphs);
        self.op_count += 1;
        true
    }

    fn begin_op(&mut self, opcode: u8, flags: u8) -> usize {
        let pos = self.buf.len();
        self.buf.extend_from_slice(&[opcode, flags, 0, 0]);
        pos
    }

    fn end_op(&mut self, pos: usize) {
        while (self.buf.len() - pos) % 4 != 0 {
            self.buf.push(0);
        }
        let size = (self.buf.len() - pos) as u16;
        self.buf[pos + 2..pos + 4].copy_from_slice(&size.to_le_bytes());
    }

    fn push_f32(&mut self, v: f32) {
        let clean = if v.is_finite() { v } else { 0.0 };
        self.buf.extend_from_slice(&clean.to_le_bytes());
    }

    fn push_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn push_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn fill_flags_and_ext(opts: FillOpts, allow_squircle: bool) -> (u8, usize) {
        let mut flags = 0u8;
        let mut ext = 0usize;
        if opts.outline_width.is_some_and(|w| w > 0.0) {
            flags |= FLAG_OUTLINE;
            ext += 4;
        }
        if opts.grad_to.is_some() {
            flags |= FLAG_LINEAR_GRAD;
            ext += 8;
        }
        if allow_squircle && opts.squircle {
            flags |= FLAG_SQUIRCLE;
        }
        (flags, ext)
    }

    fn write_fill_ext(&mut self, opts: FillOpts) {
        if let Some(w) = opts.outline_width.filter(|&w| w > 0.0) {
            self.push_f32(Self::clamp_stroke(w));
        }
        if let Some((to, angle)) = opts.grad_to {
            self.push_u32(to);
            self.push_f32(if angle.is_finite() { angle } else { core::f32::consts::FRAC_PI_2 });
        }
    }

    pub fn clear(&mut self, color: u32) -> bool {
        let cost = self.fill_area_q16(0.0, 0.0, self.view_w, self.view_h);
        if !self.admit(8, cost, 0) { return false; }
        let pos = self.begin_op(OP_CLEAR, 0);
        self.push_u32(color);
        self.end_op(pos);
        true
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: u32, opts: FillOpts) -> bool {
        let (x, y) = (self.clamp_coord(x), self.clamp_coord(y));
        let (w, h) = (self.clamp_coord(w).max(0.0), self.clamp_coord(h).max(0.0));
        let (flags, ext) = Self::fill_flags_and_ext(opts, false);
        let cost = self.fill_area_q16(x, y, w, h);
        if !self.admit(24 + ext, cost, 0) { return false; }
        let pos = self.begin_op(OP_RECT, flags);
        for v in [x, y, w, h] { self.push_f32(v); }
        self.push_u32(color);
        self.write_fill_ext(opts);
        self.end_op(pos);
        true
    }

    pub fn rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32, opts: FillOpts) -> bool {
        let (x, y) = (self.clamp_coord(x), self.clamp_coord(y));
        let (w, h) = (self.clamp_coord(w).max(0.0), self.clamp_coord(h).max(0.0));
        let r = r.clamp(0.0, w.min(h) * 0.5);
        let (flags, ext) = Self::fill_flags_and_ext(opts, true);
        let cost = self.fill_area_q16(x, y, w, h);
        if !self.admit(28 + ext, cost, 0) { return false; }
        let pos = self.begin_op(OP_RRECT, flags);
        for v in [x, y, w, h, r] { self.push_f32(v); }
        self.push_u32(color);
        self.write_fill_ext(opts);
        self.end_op(pos);
        true
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, color: u32, opts: FillOpts) -> bool {
        let (cx, cy) = (self.clamp_coord(cx), self.clamp_coord(cy));
        let r = self.clamp_coord(r).max(0.0);
        let (flags, ext) = Self::fill_flags_and_ext(opts, false);
        let cost = self.fill_area_q16(cx - r, cy - r, r * 2.0, r * 2.0);
        if !self.admit(20 + ext, cost, 0) { return false; }
        let pos = self.begin_op(OP_CIRCLE, flags);
        for v in [cx, cy, r] { self.push_f32(v); }
        self.push_u32(color);
        self.write_fill_ext(opts);
        self.end_op(pos);
        true
    }

    pub fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, color: u32, opts: FillOpts) -> bool {
        let (cx, cy) = (self.clamp_coord(cx), self.clamp_coord(cy));
        let (rx, ry) = (self.clamp_coord(rx).max(0.0), self.clamp_coord(ry).max(0.0));
        let (flags, ext) = Self::fill_flags_and_ext(opts, false);
        let cost = self.fill_area_q16(cx - rx, cy - ry, rx * 2.0, ry * 2.0);
        if !self.admit(24 + ext, cost, 0) { return false; }
        let pos = self.begin_op(OP_ELLIPSE, flags);
        for v in [cx, cy, rx, ry] { self.push_f32(v); }
        self.push_u32(color);
        self.write_fill_ext(opts);
        self.end_op(pos);
        true
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, color: u32) -> bool {
        let (x0, y0, x1, y1) = (self.clamp_coord(x0), self.clamp_coord(y0), self.clamp_coord(x1), self.clamp_coord(y1));
        let w = Self::clamp_stroke(width);
        let len = (x1 - x0).hypot(y1 - y0);
        let unit_area = (self.view_w * self.view_h / 64.0).max(1.0);
        let cost = (((len + w) * w / unit_area) * 16.0).ceil().max(1.0) as u32;
        if !self.admit(28, cost, 0) { return false; }
        let pos = self.begin_op(OP_LINE, 0);
        for v in [x0, y0, x1, y1, w] { self.push_f32(v); }
        self.push_u32(color);
        self.end_op(pos);
        true
    }

    pub fn tri(&mut self, pts: [(f32, f32); 3], color: u32, opts: FillOpts) -> bool {
        let p = pts.map(|(x, y)| (self.clamp_coord(x), self.clamp_coord(y)));
        let x0 = p[0].0.min(p[1].0).min(p[2].0);
        let y0 = p[0].1.min(p[1].1).min(p[2].1);
        let x1 = p[0].0.max(p[1].0).max(p[2].0);
        let y1 = p[0].1.max(p[1].1).max(p[2].1);
        let (flags, ext) = Self::fill_flags_and_ext(opts, false);
        let cost = self.fill_area_q16(x0, y0, x1 - x0, y1 - y0);
        if !self.admit(32 + ext, cost, 0) { return false; }
        let pos = self.begin_op(OP_TRI, flags);
        for (px, py) in p { self.push_f32(px); self.push_f32(py); }
        self.push_u32(color);
        self.write_fill_ext(opts);
        self.end_op(pos);
        true
    }

    pub fn poly(&mut self, pts: &[(f32, f32)], color: u32, opts: FillOpts) -> bool {
        if pts.len() < 3 { return false; }
        let n = pts.len().min(16);
        let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for &(x, y) in &pts[..n] {
            let (cx, cy) = (self.clamp_coord(x), self.clamp_coord(y));
            x0 = x0.min(cx); y0 = y0.min(cy); x1 = x1.max(cx); y1 = y1.max(cy);
        }
        let (flags, ext) = Self::fill_flags_and_ext(opts, false);
        let cost = self.fill_area_q16(x0, y0, x1 - x0, y1 - y0);
        if !self.admit(12 + 8 * n + ext, cost, 0) { return false; }
        let pos = self.begin_op(OP_POLY, flags);
        self.push_u16(n as u16);
        self.push_u16(0);
        for &(x, y) in &pts[..n] {
            self.push_f32(self.clamp_coord(x));
            self.push_f32(self.clamp_coord(y));
        }
        self.push_u32(color);
        self.write_fill_ext(opts);
        self.end_op(pos);
        true
    }

    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32, width: f32, color: u32) -> bool {
        let (cx, cy) = (self.clamp_coord(cx), self.clamp_coord(cy));
        let r = self.clamp_coord(r).max(0.0);
        let w = Self::clamp_stroke(width);
        let span = (a1 - a0).abs().min(core::f32::consts::TAU);
        let unit_area = (self.view_w * self.view_h / 64.0).max(1.0);
        let cost = (((r * span + w) * w / unit_area) * 16.0).ceil().max(1.0) as u32;
        if !self.admit(32, cost, 0) { return false; }
        let pos = self.begin_op(OP_ARC, 0);
        for v in [cx, cy, r, a0, a1, w] { self.push_f32(v); }
        self.push_u32(color);
        self.end_op(pos);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        color: u32,
        align: u8,
        baseline: u8,
        weight: u8,
        font_family: u8,
        pixel_atlas: bool,
    ) -> bool {
        self.text_spaced(text, x, y, size, color, align, baseline, weight, font_family, pixel_atlas, 0.0)
    }

    /// [`Self::text`] with `spacing` pt after every letter.
    #[allow(clippy::too_many_arguments)]
    pub fn text_spaced(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        color: u32,
        align: u8,
        baseline: u8,
        weight: u8,
        font_family: u8,
        pixel_atlas: bool,
        spacing: f32,
    ) -> bool {
        if text.is_empty() { return true; }
        let bytes = text.as_bytes();
        if bytes.len() > 4096 { return false; }
        let s = size.clamp(4.0, 96.0);
        let glyphs = text.chars().count() as u32;
        let unit_area = (self.view_w * self.view_h / 64.0).max(1.0);
        let cost = ((glyphs as f32 * 0.72 * s * s / unit_area) * 16.0).ceil().max(1.0) as u32;
        let padded = (bytes.len() + 3) & !3;
        let spaced = spacing != 0.0;
        if !self.admit(24 + padded + if spaced { 4 } else { 0 }, cost, glyphs) { return false; }
        if spaced || weight > TEXT_WEIGHT_MAX[0] {
            self.need_v4();
        }
        let flags = if spaced { TEXT_FLAG_SPACED } else { 0 }
            | (baseline.min(2) & 0x03)
            | ((font_family.min(4) & 0x07) << 2)
            | if pixel_atlas { TEXT_FLAG_PIXEL_ATLAS } else { 0 };
        let pos = self.begin_op(OP_TEXT, flags);
        for v in [self.clamp_coord(x), self.clamp_coord(y), s] { self.push_f32(v); }
        self.push_u32(color);
        self.buf.push(align.min(2));
        self.buf.push(weight.min(TEXT_WEIGHT_MAX[1]));
        self.push_u16(bytes.len() as u16);
        self.buf.extend_from_slice(bytes);
        if spaced {
            self.buf.resize(pos + 24 + padded, 0);
            self.push_f32(spacing.clamp(-32.0, 32.0));
        }
        self.end_op(pos);
        true
    }

    /// Encodes a deterministic laid-out multi-line text box (`OP_TEXT_BOX 0x4C`, `MDL1` v2).
    pub fn text_box(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        opts: TextBoxOpts<'_>,
    ) -> bool {
        if text.is_empty() {
            return true;
        }
        let x = self.clamp_coord(x);
        let y = self.clamp_coord(y);
        let w = self.clamp_coord(w).max(0.0);
        let h = self.clamp_coord(h).max(0.0);
        let layout = crate::text::layout_text_box(
            text,
            w,
            Some(h),
            opts.size,
            opts.line_height,
            usize::from(opts.max_lines),
            opts.overflow,
            opts.spans,
            opts.max_size,
        );
        if layout.line_starts.is_empty() {
            return true;
        }
        let line_n = layout.line_starts.len();
        let span_n = layout.spans.len();
        let bytes = layout.utf8.as_bytes();
        let line_pad = (2 * line_n + 3) & !3;
        let utf8_pad = (bytes.len() + 3) & !3;
        let total_size = 44 + line_pad + 12 * span_n + utf8_pad;
        let glyphs = layout.utf8.chars().count() as u32;
        let cost = self.fill_area_q16(x, y, w, h);
        if !self.admit(total_size, cost, glyphs) {
            return false;
        }
        self.version = VERSION_V2;
        let pos = self.begin_op(OP_TEXT_BOX, 0);
        for v in [x, y, w, h, layout.size, layout.line_h] {
            self.push_f32(v);
        }
        self.push_u32(opts.color);
        self.buf.push(opts.align.min(3));
        self.buf.push(opts.valign.min(2));
        self.buf.push(opts.weight.min(3));
        self.buf.push(opts.family.min(4));
        self.buf.push(line_n as u8);
        self.buf.push(opts.overflow as u8);
        self.buf.push(span_n as u8);
        self.buf.push(0); // pad
        self.push_u16(bytes.len() as u16);
        self.push_u16(0); // pad
        for &off in &layout.line_starts {
            self.push_u16(off);
        }
        if (line_n & 1) != 0 {
            self.push_u16(0);
        }
        for sp in &layout.spans {
            self.push_u16(sp.start);
            self.push_u16(sp.end);
            self.push_u32(sp.color);
            self.buf.push(sp.weight.min(3));
            self.buf.push(sp.style & 0x07);
            self.push_u16(0);
        }
        self.buf.extend_from_slice(bytes);
        self.end_op(pos);
        true
    }

    pub fn sprite(&mut self, id: u16, flags: u16, cx: f32, cy: f32, scale: f32, rot: f32) -> bool {
        let short = self.view_w.min(self.view_h) * 2.0;
        let side = (16.0 * scale.abs()).min(short);
        let cost = self.fill_area_q16(cx - side * 0.5, cy - side * 0.5, side, side);
        if !self.admit(24, cost, 0) { return false; }
        let pos = self.begin_op(OP_SPRITE, 0);
        self.push_u16(id);
        self.push_u16(flags);
        for v in [self.clamp_coord(cx), self.clamp_coord(cy), scale.clamp(0.0625, 64.0), rot] {
            self.push_f32(v);
        }
        self.end_op(pos);
        true
    }

    pub fn cat(&mut self, who: u8, pose: u8, cat_flags: u16, cx: f32, cy: f32, size: f32, rot: f32) -> bool {
        let s = size.clamp(4.0, self.view_w.min(self.view_h) * 2.0);
        let w = s * super::cat_aspect(who.min(1), pose.min(12), cat_flags);
        let cost = self.fill_area_q16(cx - w * 0.5, cy - s * 0.5, w, s);
        if !self.admit(24, cost, 0) { return false; }
        let pos = self.begin_op(OP_CAT, 0);
        self.buf.push(who.min(1));
        self.buf.push(pose.min(12));
        self.push_u16(cat_flags);
        for v in [self.clamp_coord(cx), self.clamp_coord(cy), s, rot] { self.push_f32(v); }
        self.end_op(pos);
        true
    }

    pub fn icon(&mut self, icon_id: u16, icon_flags: u16, cx: f32, cy: f32, size: f32, color: u32) -> bool {
        let s = size.clamp(4.0, self.view_w.min(self.view_h) * 2.0);
        let unit_area = (self.view_w * self.view_h / 64.0).max(1.0);
        let cost = (((s * s) / unit_area) * 16.0).ceil().max(1.0) as u32;
        if !self.admit(24, cost, 0) { return false; }
        let pos = self.begin_op(OP_ICON, 0);
        self.push_u16(icon_id);
        self.push_u16(icon_flags);
        for v in [self.clamp_coord(cx), self.clamp_coord(cy), s] { self.push_f32(v); }
        self.push_u32(color);
        self.end_op(pos);
        true
    }

    pub fn shade(&mut self, shader_id: u16, x: f32, y: f32, w: f32, h: f32) -> bool {
        let (x, y) = (self.clamp_coord(x), self.clamp_coord(y));
        let (w, h) = (self.clamp_coord(w).max(0.0), self.clamp_coord(h).max(0.0));
        let cost = self.fill_area_q16(x, y, w, h);
        if !self.admit(24, cost, 0) { return false; }
        let pos = self.begin_op(OP_SHADE, 0);
        self.push_u16(shader_id);
        self.push_u16(0);
        for v in [x, y, w, h] { self.push_f32(v); }
        self.end_op(pos);
        true
    }

    pub fn push(&mut self) -> bool {
        // Reserve 4 bytes for the matching POP as well.
        if self.stack.len() >= 8 || self.op_count.saturating_add(2) > self.budget.max_ops
            || self.buf.len().saturating_add(8) > self.budget.max_bytes
        {
            self.dropped_ops = self.dropped_ops.saturating_add(1);
            return false;
        }
        let frame = StackFrame {
            xform: self.current_xform(),
            clip: self.current_clip(),
            clip_ops: 0,
            blend: self.current_blend(),
        };
        self.stack.push(frame);
        self.op_count += 1;
        let pos = self.begin_op(OP_PUSH, 0);
        self.end_op(pos);
        true
    }

    pub fn pop(&mut self) -> bool {
        let Some(top) = self.stack.pop() else { return false; };
        if top.clip_ops > 0 {
            self.clip_depth = self.clip_depth.saturating_sub(top.clip_ops);
        }
        self.op_count += 1;
        let pos = self.begin_op(OP_POP, 0);
        self.end_op(pos);
        true
    }

    pub fn xform(&mut self, m: [f32; 6]) -> bool {
        if self.stack.is_empty() || !self.admit(28, 0, 0) { return false; }
        let clamped = m.map(|v| if v.is_finite() { v.clamp(-1.0e4, 1.0e4) } else { 0.0 });
        if let Some(top) = self.stack.last_mut() {
            let [a0, b0, c0, d0, tx0, ty0] = top.xform;
            let [a1, b1, c1, d1, tx1, ty1] = clamped;
            top.xform = [
                a0 * a1 + c0 * b1,
                b0 * a1 + d0 * b1,
                a0 * c1 + c0 * d1,
                b0 * c1 + d0 * d1,
                a0 * tx1 + c0 * ty1 + tx0,
                b0 * tx1 + d0 * ty1 + ty0,
            ];
        }
        let pos = self.begin_op(OP_XFORM, 0);
        for v in clamped { self.push_f32(v); }
        self.end_op(pos);
        true
    }

    pub fn translate(&mut self, dx: f32, dy: f32) -> bool {
        self.xform([1.0, 0.0, 0.0, 1.0, dx, dy])
    }

    pub fn rotate(&mut self, rad: f32) -> bool {
        let (s, c) = rad.sin_cos();
        self.xform([c, s, -s, c, 0.0, 0.0])
    }

    pub fn scale(&mut self, sx: f32, sy: f32) -> bool {
        let sx = sx.clamp(1.0 / 64.0, 64.0);
        let sy = sy.clamp(1.0 / 64.0, 64.0);
        self.xform([sx, 0.0, 0.0, sy, 0.0, 0.0])
    }

    pub fn alpha(&mut self, a: f32) -> bool {
        if self.stack.is_empty() || !self.admit(8, 0, 0) { return false; }
        let pos = self.begin_op(OP_ALPHA, 0);
        self.push_f32(a.clamp(0.0, 1.0));
        self.end_op(pos);
        true
    }

    pub fn clip(&mut self, x: f32, y: f32, w: f32, h: f32) -> bool {
        if self.stack.is_empty() || self.clip_depth >= 4 || !self.admit(20, 0, 0) {
            return false;
        }
        let (x, y) = (self.clamp_coord(x), self.clamp_coord(y));
        let (w, h) = (self.clamp_coord(w).max(0.0), self.clamp_coord(h).max(0.0));
        if let Some(top) = self.stack.last_mut() {
            let [cx, cy, cw, ch] = top.clip;
            let nx0 = cx.max(x);
            let ny0 = cy.max(y);
            let nx1 = (cx + cw).min(x + w);
            let ny1 = (cy + ch).min(y + h);
            top.clip = [nx0, ny0, (nx1 - nx0).max(0.0), (ny1 - ny0).max(0.0)];
            top.clip_ops += 1;
            self.clip_depth += 1;
        }
        let pos = self.begin_op(OP_CLIP, 0);
        for v in [x, y, w, h] { self.push_f32(v); }
        self.end_op(pos);
        true
    }

    /// G-07: one `PARTICLES` op. `blend: None` takes the scope's mode. Drawing
    /// an empty pool emits nothing.
    pub fn particles(
        &mut self,
        shape: ParticleShape,
        ref_id: u16,
        blend: Option<BlendMode>,
        color0: u32,
        color1: u32,
        pool: &[Particle],
    ) -> bool {
        assert!(pool.len() <= PARTICLES_MAX as usize, "draw.particles: a pool of {} particles", pool.len());
        if pool.is_empty() {
            return true;
        }
        let count = pool.len() as u32;
        if self.particle_count + count > PARTICLE_INSTANCES_PER_VIEW {
            self.dropped_ops = self.dropped_ops.saturating_add(1);
            return false;
        }
        let blend = blend.unwrap_or_else(|| self.current_blend());
        let (vw, vh) = (self.view_w, self.view_h);
        let sum: f32 = pool.iter().map(|p| p.clamped(vw, vh).size.powi(2)).sum();
        let [a, b, c, d, _, _] = self.current_xform();
        let scale = a.hypot(b).max(c.hypot(d));
        let len = 4 + PARTICLES_HEAD + PARTICLE_STRIDE * pool.len();
        if !self.admit_blended(len, particles::area_16ths(sum, scale, vw, vh), 0, blend) {
            return false;
        }
        self.particle_count += count;
        self.version = self.version.max(VERSION_V2);
        let pos = self.begin_op(OP_PARTICLES, 0);
        particles::write_head(&mut self.buf, shape, blend, count as u16, ref_id, color0, color1);
        for p in pool {
            p.clamped(vw, vh).write(&mut self.buf);
        }
        self.end_op(pos);
        true
    }

    pub fn blend_mode(&mut self, mode: BlendMode) -> bool {
        if self.stack.is_empty() || !self.admit(8, 0, 0) { return false; }
        if let Some(top) = self.stack.last_mut() {
            top.blend = mode;
        }
        if mode.requires_v2() {
            self.version = self.version.max(VERSION_V2);
        }
        let pos = self.begin_op(OP_BLEND_MODE, 0);
        self.buf.extend_from_slice(&[mode as u8, 0, 0, 0]);
        self.end_op(pos);
        true
    }

    /// Emits `IMAGE_DEF (0x4E, 44 bytes)` once per slot per draw list (`L§16.4b`).
    /// Calling it again for the same slot is a no-op returning `true`.
    pub fn image_def(&mut self, slot: u16, w_px: u16, h_px: u16, sha256: [u8; 32]) -> bool {
        self.image_def_kind(slot, w_px, h_px, sha256, ImageKind::Still)
    }

    /// `IMAGE_DEF` of an animated asset the host plays as a stream (version 3, `MDL1.md` §3.8): `w_px`/`h_px` are one
    /// decoded frame (longest side [`crate::limits::STREAM_IMAGE_MAX_SIDE`]).
    pub fn image_def_stream(&mut self, slot: u16, w_px: u16, h_px: u16, sha256: [u8; 32]) -> bool {
        let side = crate::limits::STREAM_IMAGE_MAX_SIDE as u16;
        if w_px > side || h_px > side {
            return false;
        }
        self.image_def_kind(slot, w_px, h_px, sha256, ImageKind::Playing)
    }

    fn image_def_kind(&mut self, slot: u16, w_px: u16, h_px: u16, sha256: [u8; 32], kind: ImageKind) -> bool {
        let max_side = crate::limits::IMAGE_MAX_SIDE as u16;
        if usize::from(slot) >= IMAGE_SLOTS_V3
            || w_px == 0
            || h_px == 0
            || w_px > max_side
            || h_px > max_side
        {
            return false;
        }
        let bit = 1u32 << slot;
        if self.defined_images & bit != 0 {
            return true;
        }
        if !self.admit(44, 0, 0) {
            return false;
        }
        self.defined_images |= bit;
        self.version = self.version.max(VERSION_V2);
        self.need_v3_if(usize::from(slot) >= crate::limits::IMAGES || kind != ImageKind::Still);
        let pos = self.begin_op(OP_IMAGE_DEF, 0);
        self.push_u16(slot);
        self.push_u16(w_px);
        self.push_u16(h_px);
        self.push_u16(u16::from(kind as u8));
        self.buf.extend_from_slice(&sha256);
        self.end_op(pos);
        true
    }

    /// Emits `IMAGE (0x4D, 48 bytes)` referencing a slot already defined via [`Self::image_def`].
    #[allow(clippy::too_many_arguments)]
    pub fn image(
        &mut self,
        slot: u16,
        fit: ImageFit,
        sampling: ImageSampling,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        src_uv: [f32; 4],
        alpha: f32,
        radius: f32,
    ) -> bool {
        if usize::from(slot) >= IMAGE_SLOTS_V3 {
            return false;
        }
        if self.defined_images & (1u32 << slot) == 0 {
            return false;
        }
        let (x, y) = (self.clamp_coord(x), self.clamp_coord(y));
        let (w, h) = (self.clamp_coord(w).max(0.0), self.clamp_coord(h).max(0.0));
        let clamp_uv = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        let u0 = clamp_uv(src_uv[0]);
        let v0 = clamp_uv(src_uv[1]);
        let u1 = clamp_uv(src_uv[2]);
        let v1 = clamp_uv(src_uv[3]);
        let alpha = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 1.0 };
        let max_r = (w.min(h) * 0.5).max(0.0);
        let radius = if radius.is_finite() { radius.clamp(0.0, max_r) } else { 0.0 };
        let cost = self.fill_area_q16(x, y, w, h);
        if !self.admit(48, cost, 0) {
            return false;
        }
        self.version = self.version.max(VERSION_V2);
        let pos = self.begin_op(OP_IMAGE, 0);
        self.push_u16(slot);
        self.buf.push(fit as u8);
        self.buf.push(sampling as u8);
        for v in [x, y, w, h, u0, v0, u1, v1, alpha, radius] {
            self.push_f32(v);
        }
        self.end_op(pos);
        true
    }

    /// Draws the neutral-grey placeholder (`#808080`, `L§9.5`) for a missing `img:` slot.
    pub fn image_placeholder(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        alpha: f32,
        radius: f32,
    ) -> bool {
        let a = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 1.0 };
        let color = (crate::host::MISSING_IMAGE_PLACEHOLDER_RGBA & 0xFFFF_FF00)
            | ((a * 255.0).round() as u32);
        if radius.is_finite() && radius > 0.0 {
            self.rrect(x, y, w, h, radius, color, FillOpts::default())
        } else {
            self.rect(x, y, w, h, color, FillOpts::default())
        }
    }

    pub fn live_clock(&mut self, x: f32, y: f32, size: f32, color: u32, fmt: u8, align: u8, weight: u8, baseline: u8) -> bool {
        let s = size.clamp(6.0, 96.0);
        let unit_area = (self.view_w * self.view_h / 64.0).max(1.0);
        let cost = ((8.0 * 0.72 * s * s / unit_area) * 16.0).ceil().max(1.0) as u32;
        if !self.admit(24, cost, 8) { return false; }
        let pos = self.begin_op(OP_LIVE_CLOCK, 0);
        for v in [self.clamp_coord(x), self.clamp_coord(y), s] { self.push_f32(v); }
        self.push_u32(color);
        self.buf.extend_from_slice(&[fmt, align.min(2), weight.min(3), baseline.min(2)]);
        self.end_op(pos);
        true
    }

    pub fn live_timer(&mut self, x: f32, y: f32, size: f32, color: u32, until: f64, align: u8, weight: u8) -> bool {
        let s = size.clamp(6.0, 96.0);
        let unit_area = (self.view_w * self.view_h / 64.0).max(1.0);
        let cost = ((8.0 * 0.72 * s * s / unit_area) * 16.0).ceil().max(1.0) as u32;
        if !self.admit(32, cost, 8) { return false; }
        let pos = self.begin_op(OP_LIVE_TIMER, 0);
        for v in [self.clamp_coord(x), self.clamp_coord(y), s] { self.push_f32(v); }
        self.push_u32(color);
        self.buf.extend_from_slice(&until.to_le_bytes());
        self.buf.extend_from_slice(&[align.min(2), weight.min(3), 0, 0]);
        self.end_op(pos);
        true
    }

    pub fn live_progress(&mut self, x: f32, y: f32, w: f32, h: f32, color: u32, from: f64, until: f64) -> bool {
        let (x, y) = (self.clamp_coord(x), self.clamp_coord(y));
        let (w, h) = (self.clamp_coord(w).max(0.0), self.clamp_coord(h).max(0.0));
        let cost = self.fill_area_q16(x, y, w, h);
        if !self.admit(40, cost, 0) { return false; }
        let pos = self.begin_op(OP_LIVE_PROGRESS, 0);
        for v in [x, y, w, h] { self.push_f32(v); }
        self.push_u32(color);
        self.buf.extend_from_slice(&from.to_le_bytes());
        self.buf.extend_from_slice(&until.to_le_bytes());
        self.push_u32(0);
        self.end_op(pos);
        true
    }

    pub fn a11y(&mut self, text: &str, value: Option<i32>) -> bool {
        if self.a11y_emitted { return false; }
        let bytes = text.as_bytes();
        let glyphs = text.chars().count() as u32;
        if bytes.len() > 192 || glyphs > 48 { return false; }
        let padded = (bytes.len() + 3) & !3;
        if !self.admit(12 + padded, 0, glyphs) { return false; }
        self.a11y_emitted = true;
        let pos = self.begin_op(OP_A11Y, 0);
        self.push_u16(bytes.len() as u16);
        self.buf.push(u8::from(value.is_some()));
        self.buf.push(0);
        self.buf.extend_from_slice(&value.unwrap_or(0).to_le_bytes());
        self.buf.extend_from_slice(bytes);
        self.end_op(pos);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn grad_linear(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        param: f32,
        p0: (f32, f32),
        p1: (f32, f32),
        shape: ShapeKind,
        stroke_width: f32,
        stops: &[GradStop],
    ) -> bool {
        if stops.len() < 2 { return false; }
        let n = stops.len().min(8);
        let (x, y) = (self.clamp_coord(x), self.clamp_coord(y));
        let (w, h) = (self.clamp_coord(w).max(0.0), self.clamp_coord(h).max(0.0));
        let cost = self.fill_area_q16(x, y, w, h);
        if !self.admit(44 + 8 * n, cost, 0) { return false; }
        let sw_q64 = if stroke_width > 0.0 {
            (stroke_width.clamp(0.25, 32.0) * 64.0).round() as u16
        } else {
            0
        };
        let pos = self.begin_op(OP_GRAD_LINEAR, 0);
        for v in [x, y, w, h, param, p0.0, p0.1, p1.0, p1.1] { self.push_f32(v); }
        self.buf.push(shape as u8);
        self.buf.push(n as u8);
        self.push_u16(sw_q64);
        for st in &stops[..n] {
            self.push_u32(st.color);
            self.push_f32(st.t.clamp(0.0, 1.0));
        }
        self.end_op(pos);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn grad_radial(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        param: f32,
        center: (f32, f32),
        radii: (f32, f32),
        shape: ShapeKind,
        stops: &[GradStop],
    ) -> bool {
        if stops.len() < 2 { return false; }
        let n = stops.len().min(6);
        let (x, y) = (self.clamp_coord(x), self.clamp_coord(y));
        let (w, h) = (self.clamp_coord(w).max(0.0), self.clamp_coord(h).max(0.0));
        let cost = self.fill_area_q16(x, y, w, h);
        if !self.admit(44 + 8 * n, cost, 0) { return false; }
        let pos = self.begin_op(OP_GRAD_RADIAL, 0);
        for v in [x, y, w, h, param, center.0, center.1, radii.0.max(0.5), radii.1.max(0.5)] {
            self.push_f32(v);
        }
        self.buf.push(shape as u8);
        self.buf.push(n as u8);
        self.push_u16(0);
        for st in &stops[..n] {
            self.push_u32(st.color);
            self.push_f32(st.t.clamp(0.0, 1.0));
        }
        self.end_op(pos);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn silhouette(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        param: f32,
        color: u32,
        stroke_width: f32,
        dash_on: f32,
        dash_off: f32,
        shape: ShapeKind,
        stroke_mode: u8,
    ) -> bool {
        let (x, y) = (self.clamp_coord(x), self.clamp_coord(y));
        let (w, h) = (self.clamp_coord(w).max(0.0), self.clamp_coord(h).max(0.0));
        let sw = if stroke_mode == 0 { 0.0 } else { Self::clamp_stroke(stroke_width) };
        let cost = self.fill_area_q16(x - sw, y - sw, w + sw * 2.0, h + sw * 2.0);
        if !self.admit(44, cost, 0) { return false; }
        let pos = self.begin_op(OP_SILHOUETTE, 0);
        for v in [x, y, w, h, param] { self.push_f32(v); }
        self.push_u32(color);
        for v in [sw, dash_on.max(0.0), dash_off.max(0.0)] { self.push_f32(v); }
        self.buf.extend_from_slice(&[shape as u8, stroke_mode.min(2), 0, 0]);
        self.end_op(pos);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn shadow_drop(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        param: f32,
        dx: f32,
        dy: f32,
        blur_radius: f32,
        color: u32,
        shape: ShapeKind,
        cutout_interior: bool,
    ) -> bool {
        self.shadow(x, y, w, h, param, dx, dy, blur_radius, color, shape, u8::from(cutout_interior))
    }

    /// `SHADOW_DROP` with `part` = 0 the whole shadow, [`SHADOW_CUTOUT`] only what shows around the shape, or
    /// [`SHADOW_INSIDE`] the shadow its edge throws inward.
    #[allow(clippy::too_many_arguments)]
    pub fn shadow(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        param: f32,
        dx: f32,
        dy: f32,
        blur_radius: f32,
        color: u32,
        shape: ShapeKind,
        part: u8,
    ) -> bool {
        let (x, y) = (self.clamp_coord(x), self.clamp_coord(y));
        let (w, h) = (self.clamp_coord(w).max(0.0), self.clamp_coord(h).max(0.0));
        let blur = blur_radius.clamp(0.0, 32.0);
        let inside = part == SHADOW_INSIDE;
        let (pad, ox, oy) = if inside { (0.0, 0.0, 0.0) } else { (blur * 2.0, dx, dy) };
        let cost = self.fill_area_q16(x + ox - pad, y + oy - pad, w + pad * 2.0, h + pad * 2.0);
        if !self.admit(44, cost, 0) { return false; }
        if inside {
            self.need_v4();
        }
        let pos = self.begin_op(OP_SHADOW_DROP, 0);
        for v in [x, y, w, h, param, dx, dy, blur] { self.push_f32(v); }
        self.push_u32(color);
        self.buf.extend_from_slice(&[shape as u8, part.min(SHADOW_INSIDE), 0, 0]);
        self.end_op(pos);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn material_backdrop(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        param: f32,
        tint_color: u32,
        material: MaterialKind,
        shape: ShapeKind,
        blur_px: u8,
        mat_flags: u8,
    ) -> bool {
        let (x, y) = (self.clamp_coord(x), self.clamp_coord(y));
        let (w, h) = (self.clamp_coord(w).max(0.0), self.clamp_coord(h).max(0.0));
        let cost = self.fill_area_q16(x, y, w, h);
        if !self.admit(32, cost, 0) { return false; }
        let pos = self.begin_op(OP_MATERIAL_BACKDROP, 0);
        for v in [x, y, w, h, param] { self.push_f32(v); }
        self.push_u32(tint_color);
        self.buf.extend_from_slice(&[material as u8, shape as u8, blur_px, mat_flags]);
        self.end_op(pos);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn glyph_run(
        &mut self,
        size: f32,
        ink_color: u32,
        halo_color: u32,
        atlas_id: u8,
        font_family: u8,
        weight: u8,
        halo_mode: u8,
        centered: bool,
        halo_param: f32,
        glyphs: &[(u32, f32, f32)],
    ) -> bool {
        if glyphs.is_empty() { return true; }
        let n = glyphs.len().min(4096);
        let s = size.clamp(4.0, 96.0);
        let unit_area = (self.view_w * self.view_h / 64.0).max(1.0);
        let cost = ((n as f32 * 0.72 * s * s / unit_area) * 16.0).ceil().max(1.0) as u32;
        if !self.admit(28 + 12 * n, cost, n as u32) { return false; }
        self.need_v3_if(atlas_id >= 2);
        let pos = self.begin_op(OP_GLYPH_RUN, 0);
        self.push_f32(s);
        self.push_u32(ink_color);
        self.push_u32(halo_color);
        self.buf.extend_from_slice(&[atlas_id.min(2), font_family.min(4), weight.min(3), halo_mode.min(2)]);
        self.push_u16(n as u16);
        self.push_u16(u16::from(centered));
        self.push_f32(halo_param.max(0.0));
        for &(cp, gx, gy) in &glyphs[..n] {
            self.push_u32(cp);
            self.push_f32(self.clamp_coord(gx));
            self.push_f32(self.clamp_coord(gy));
        }
        self.end_op(pos);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn pixel_bits(
        &mut self,
        x: f32,
        y: f32,
        bit_size: f32,
        ink_color: u32,
        halo_color: u32,
        cols: u8,
        rows: u8,
        halo_bits: u8,
        bit_flags: u8,
        bits: &[u8],
    ) -> bool {
        if !(1..=64).contains(&cols) || !(1..=64).contains(&rows) { return false; }
        let need = (usize::from(cols) * usize::from(rows)).div_ceil(8);
        if bits.len() < need { return false; }
        let bs = bit_size.clamp(0.25, 16.0);
        let cost = self.fill_area_q16(x, y, f32::from(cols) * bs, f32::from(rows) * bs);
        let padded = (need + 3) & !3;
        if !self.admit(28 + padded, cost, 1) { return false; }
        let pos = self.begin_op(OP_PIXEL_BITS, 0);
        for v in [self.clamp_coord(x), self.clamp_coord(y), bs] { self.push_f32(v); }
        self.push_u32(ink_color);
        self.push_u32(halo_color);
        self.buf.extend_from_slice(&[cols, rows, halo_bits, bit_flags]);
        self.buf.extend_from_slice(&bits[..need]);
        self.end_op(pos);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn shade_rect(
        &mut self,
        shader_id: u16,
        shape: ShapeKind,
        is_util: bool,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        param: f32,
        uv: [f32; 4],
        key_color: u32,
    ) -> bool {
        let (x, y) = (self.clamp_coord(x), self.clamp_coord(y));
        let (w, h) = (self.clamp_coord(w).max(0.0), self.clamp_coord(h).max(0.0));
        let cost = self.fill_area_q16(x, y, w, h);
        if !self.admit(48, cost, 0) { return false; }
        let pos = self.begin_op(OP_SHADE_RECT, 0);
        self.push_u16(shader_id);
        self.buf.push(shape as u8);
        self.buf.push(u8::from(is_util));
        for v in [x, y, w, h, param, uv[0], uv[1], uv[2], uv[3]] { self.push_f32(v); }
        self.push_u32(key_color);
        self.end_op(pos);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn shader_def(
        &mut self,
        shader_id: u16,
        shader_kind: u8,
        opacity_u8: u8,
        accent_color: u32,
        speed: f32,
        intensity: f32,
        scale: f32,
        code: &str,
    ) -> bool {
        let bytes = code.as_bytes();
        if bytes.len() > 8192 { return false; }
        let padded = (bytes.len() + 3) & !3;
        if !self.admit(20 + padded, 0, 0) { return false; }
        let q8 = |v: f32| (v.clamp(0.0, 64.0) * 256.0).round() as u16;
        let pos = self.begin_op(OP_SHADER_DEF, 0);
        self.push_u16(shader_id);
        self.buf.push(shader_kind);
        self.buf.push(opacity_u8);
        self.push_u32(accent_color);
        self.push_u16(q8(speed));
        self.push_u16(q8(intensity));
        self.push_u16(q8(scale));
        self.push_u16(bytes.len() as u16);
        self.buf.extend_from_slice(bytes);
        self.end_op(pos);
        true
    }

    /// Emits one target's lowered Mew L2 shader (`shader_kind = 16`, `flags` bits 0..1 = target).
    pub fn shader_def_target(
        &mut self,
        shader_id: u16,
        target: crate::shade::Target,
        opacity_u8: u8,
        accent_color: u32,
        code: &str,
    ) -> bool {
        let bytes = code.as_bytes();
        if bytes.len() > crate::shade::CODE_LIMIT { return false; }
        let padded = (bytes.len() + 3) & !3;
        if !self.admit(20 + padded, 0, 0) { return false; }
        let pos = self.begin_op(OP_SHADER_DEF, target.flag());
        self.push_u16(shader_id);
        self.buf.push(crate::shade::SHADER_KIND_MEW);
        self.buf.push(opacity_u8);
        self.push_u32(accent_color);
        for w in [256u16, 256, 256, bytes.len() as u16] {
            self.push_u16(w);
        }
        self.buf.extend_from_slice(bytes);
        self.end_op(pos);
        true
    }

    pub fn path_bezier(
        &mut self,
        color: u32,
        stroke_width: f32,
        even_odd: bool,
        verbs: &[u8],
        points: &[(f32, f32)],
    ) -> bool {
        if verbs.is_empty() || verbs.len() > 64 || points.len() > 192 { return false; }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for &(px, py) in points {
            let (cx, cy) = (self.clamp_coord(px), self.clamp_coord(py));
            x0 = x0.min(cx); y0 = y0.min(cy); x1 = x1.max(cx); y1 = y1.max(cy);
        }
        let cost = if points.is_empty() { 16 } else { self.fill_area_q16(x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0)) };
        let vpad = (verbs.len() + 3) & !3;
        if !self.admit(16 + vpad + 8 * points.len(), cost, 0) { return false; }
        let pos = self.begin_op(OP_PATH_BEZIER, u8::from(even_odd));
        self.push_u32(color);
        self.push_f32(if stroke_width > 0.0 { Self::clamp_stroke(stroke_width) } else { 0.0 });
        self.push_u16(verbs.len() as u16);
        self.push_u16(points.len() as u16);
        self.buf.extend_from_slice(verbs);
        for _ in verbs.len()..vpad { self.buf.push(0); }
        for &(px, py) in points {
            self.push_f32(self.clamp_coord(px));
            self.push_f32(self.clamp_coord(py));
        }
        self.end_op(pos);
        true
    }

    /// Emits `MDL1` v2 `PATH_EX 0x4B` (`CANVAS.md` §8.9, `LANGUAGE.md` §16.4b).
    /// First verb not `move` drops this op only and increments `r_drw_001` (`R-DRW-001`).
    /// Verbs past the per-path (1024 verbs / 3072 points) or per-view point cap are dropped
    /// while keeping the valid collected prefix.
    pub fn path_ex(
        &mut self,
        color: u32,
        opts: PathExOpts,
        verbs: &[u8],
        points: &[(f32, f32)],
    ) -> bool {
        if verbs.is_empty() {
            return true;
        }
        if verbs[0] != PATH_VERB_MOVE {
            self.r_drw_001 = self.r_drw_001.saturating_add(1);
            return false;
        }
        let view_rem = self.path_points_remaining();
        let max_pts = crate::limits::PATH_POINTS.min(view_rem);
        let mut keep_v = 0usize;
        let mut keep_p = 0usize;
        let mut capped = false;
        for &v in verbs {
            if keep_v >= crate::limits::PATH_VERBS {
                capped = true;
                break;
            }
            let Some(n) = path_verb_points(v) else {
                break;
            };
            if keep_p + n > max_pts {
                capped = true;
                break;
            }
            if keep_p + n > points.len() {
                break;
            }
            keep_v += 1;
            keep_p += n;
        }
        if capped {
            self.cut_paths = self.cut_paths.saturating_add(1);
        }
        if keep_v == 0 {
            return false;
        }

        let sw = if opts.stroke_width.is_finite() && opts.stroke_width > 0.0 {
            Self::clamp_stroke(opts.stroke_width)
        } else {
            0.0
        };
        let fill_rule = opts.fill_rule.min(1);
        let cap = opts.cap.min(2);
        let join = opts.join.min(2);
        let miter = if opts.miter_limit.is_finite() { opts.miter_limit.clamp(1.0, 10.0) } else { 4.0 };
        let (dashed, dash_on, dash_off) = {
            let (on, off) = (
                if opts.dash.0.is_finite() { opts.dash.0 } else { 0.0 },
                if opts.dash.1.is_finite() { opts.dash.1 } else { 0.0 },
            );
            if on == 0.0 && off == 0.0 {
                (0u8, 0.0f32, 0.0f32)
            } else {
                (1u8, on.clamp(0.5, 256.0), off.clamp(0.5, 256.0))
            }
        };

        let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for &(px, py) in &points[..keep_p] {
            let (cx, cy) = (self.clamp_coord(px), self.clamp_coord(py));
            x0 = x0.min(cx);
            y0 = y0.min(cy);
            x1 = x1.max(cx);
            y1 = y1.max(cy);
        }
        let pad = sw * 0.5;
        let cost = if keep_p == 0 {
            16
        } else {
            self.fill_area_q16(x0 - pad, y0 - pad, (x1 - x0 + sw).max(1.0), (y1 - y0 + sw).max(1.0))
        };
        let vpad = (keep_v + 3) & !3;
        let (flags, grad_bytes) = if opts.grad_to.is_some() { (FLAG_LINEAR_GRAD, 8usize) } else { (0u8, 0usize) };
        if !self.admit(32 + vpad + 8 * keep_p + grad_bytes, cost, 0) {
            return false;
        }
        self.version = self.version.max(VERSION_V2);
        self.path_points_used = self.path_points_used.saturating_add(keep_p as u32);

        let pos = self.begin_op(OP_PATH_EX, flags);
        self.push_u32(color);
        self.push_f32(sw);
        self.buf.extend_from_slice(&[fill_rule, cap, join, dashed]);
        self.push_f32(miter);
        self.push_f32(dash_on);
        self.push_f32(dash_off);
        self.push_u16(keep_v as u16);
        self.push_u16(keep_p as u16);
        self.buf.extend_from_slice(&verbs[..keep_v]);
        for _ in keep_v..vpad {
            self.buf.push(0);
        }
        for &(px, py) in &points[..keep_p] {
            self.push_f32(self.clamp_coord(px));
            self.push_f32(self.clamp_coord(py));
        }
        if let Some((to, angle)) = opts.grad_to {
            self.push_u32(to);
            self.push_f32(if angle.is_finite() { angle } else { 0.0 });
        }
        self.end_op(pos);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn anim_key(
        &mut self,
        op_flags: u8,
        key_index: u16,
        press_style: u8,
        press_effect: u8,
        geom: [f32; 6],
        timing: [f32; 7],
        colors: [u32; 3],
    ) -> bool {
        if self.stack.is_empty() || !self.admit(72, 0, 0) { return false; }
        self.check_v3_anim_key(op_flags);
        let pos = self.begin_op(OP_ANIM_KEY, op_flags & 0x1F);
        self.push_u16(key_index);
        self.buf.push(press_style);
        self.buf.push(press_effect);
        for v in geom { self.push_f32(v); }
        for v in timing { self.push_f32(v); }
        for c in colors { self.push_u32(c); }
        self.end_op(pos);
        true
    }

    pub fn anim_ambient(&mut self, anim_kind: u8, bind_signal: u8, params: [f32; 6]) -> bool {
        if self.stack.is_empty() || !self.admit(32, 0, 0) { return false; }
        self.need_v3_if(anim_kind > 6 || bind_signal > 4);
        let pos = self.begin_op(OP_ANIM_AMBIENT, 0);
        self.buf.extend_from_slice(&[anim_kind, bind_signal, 0, 0]);
        for v in params { self.push_f32(v); }
        self.end_op(pos);
        true
    }

    /// `ANIM_ENTRY 0x54`: the open group starts `from` (dx, dy pt) off its place when `key_index` goes
    /// down and eases in over `duration_ms`; `bounds` (x, y, w, h) is the group at rest, for damage.
    pub fn anim_entry(&mut self, key_index: u16, duration_ms: f32, from: (f32, f32), bounds: [f32; 4]) -> bool {
        if self.stack.is_empty() || !self.admit(36, 0, 0) { return false; }
        let pos = self.begin_op(OP_ANIM_ENTRY, 0);
        self.push_u16(key_index);
        self.push_u16(0);
        for v in [duration_ms, from.0, from.1] { self.push_f32(v); }
        for v in bounds { self.push_f32(v); }
        self.end_op(pos);
        true
    }

    pub fn anim_telemetry(&mut self, kinds: [u8; 4], colors: [u32; 2], params: [f32; 3]) -> bool {
        if !self.admit(28, 0, 0) { return false; }
        self.check_v3_telemetry(kinds, params[2]);
        let pos = self.begin_op(OP_ANIM_TELEMETRY, 0);
        self.buf.extend_from_slice(&kinds);
        for c in colors { self.push_u32(c); }
        for v in params { self.push_f32(v); }
        self.end_op(pos);
        true
    }

    pub fn layer_region(&mut self, region_id: u8, animated: bool, op_span: u16, rect: [f32; 4], content_hash: u32) -> bool {
        if !self.admit(28, 0, 0) { return false; }
        let pos = self.begin_op(OP_LAYER_REGION, 0);
        self.buf.push(region_id.min(3));
        self.buf.push(u8::from(animated));
        self.push_u16(op_span);
        for v in rect { self.push_f32(v); }
        self.push_u32(content_hash);
        self.end_op(pos);
        true
    }
}
