//! Encoders of the v3 scene ops (`MDL1.md` §3.7), plan C5b: `EMITTER`, `TIMELINE`, `REACT`, `TRANSITION`,
//! `CLIP_PATH`, `GRAD_CONIC`, and the `PATH_EX` flags. Apart from `encode.rs` and `keys.rs` so the C5a and C5b
//! `impl Encoder` blocks never land in the same file.
//!
//! The per-list budgets of §3.5 rule 6 are read back from the bytes already written ([`Encoder::scene_scan`]), so
//! these ops need no new `Encoder` fields and an `append_list` sub-list counts too. Every method writes only what
//! `validate_with_max_version(.., VERSION_V3)` accepts: numbers are clamped into range, while a malformed shape (an
//! unknown enum, a missing scope, a budget already spent) is refused, counted in `dropped_ops`, and returns `false`.
//!
//! `EMITTER` shares `ParticleShape` and `BlendMode` with `PARTICLES 0x4F` so one instanced particle drawer per host
//! serves both (plan §1).

use super::*;

const TAU: f32 = core::f32::consts::TAU;
/// `Trigger` values the encoder needs to tell apart (`MDL1.md` §3.6).
const TRIGGER_ALWAYS: u8 = 0;
const TRIGGER_MODE_CHANGE: u8 = 8;
const TRIGGER_IDLE: u8 = 9;
const TRIGGER_REACT: u8 = 10;
const EASING_MAX: u8 = 6;
/// Budgets of §3.5 rule 6.
const EMITTERS_MAX: u8 = 4;
const EMITTER_PARTICLES_MAX: u16 = 128;
const TIMELINES_MAX: u8 = 32;
const CLIP_DEPTH_MAX: u8 = 4;
/// `PATH_EX` tail flags of §3.8.
const PATH_FEATHER: u8 = 0x04;
const PATH_SHADOW: u8 = 0x08;
const PATH_SUBPATH_GRAD: u8 = 0x10;
/// Version 4: the path's shadow falls inside it.
const PATH_SHADOW_INSIDE: u8 = 0x20;

/// What the bytes written so far hold, for the version-3 budgets.
#[derive(Default)]
struct SceneScan {
    emitters: u8,
    particles: u16,
    react_emitters: u16,
    react_timelines: u16,
    react: bool,
    transitions: [bool; 3],
    timelines: u8,
    /// The innermost open scope already holds a `TIMELINE`.
    scope_timeline: bool,
}

/// One `TIMELINE` key: time, value (`f32::to_bits` for channels 0..5, the raw `u32` for 6..8) and the easing of the
/// segment it starts.
pub type TimelineKey = (f32, u32, u8);

impl Encoder {
    fn scene_scan(&self) -> SceneScan {
        let mut s = SceneScan::default();
        // Per open scope: holds a TIMELINE.
        let mut scopes: Vec<bool> = Vec::with_capacity(8);
        let mut at = HEADER_LEN;
        while at + 4 <= self.buf.len() {
            let (opcode, size) = (self.buf[at], usize::from(u16::from_le_bytes([self.buf[at + 2], self.buf[at + 3]])));
            let p = &self.buf[at + 4..at + size];
            match opcode {
                OP_PUSH => scopes.push(false),
                OP_POP => {
                    scopes.pop();
                }
                OP_TIMELINE => {
                    s.timelines += 1;
                    s.react_timelines += u16::from(p[1] == TRIGGER_REACT);
                    if let Some(top) = scopes.last_mut() {
                        *top = true;
                    }
                }
                OP_EMITTER => {
                    s.emitters += 1;
                    s.particles += u16::from_le_bytes([p[4], p[5]]);
                    s.react_emitters += u16::from(p[1] == TRIGGER_REACT);
                }
                OP_REACT => s.react = true,
                OP_TRANSITION => s.transitions[usize::from(p[0])] = true,
                _ => {}
            }
            at += size;
        }
        s.scope_timeline = scopes.last().copied().unwrap_or(false);
        s
    }

    fn refuse(&mut self) -> bool {
        self.dropped_ops = self.dropped_ops.saturating_add(1);
        false
    }

    fn mark_v3(&mut self) {
        self.version = self.version.max(VERSION_V3);
    }

    /// `EMITTER 0x57`. `kind` = `kernel` (1..5 built-in, 16 Mew fn), `trigger`, `origin` (0..3); `params` =
    /// `life_ms, size, speed, spread`. `count` is cut to what is left of the list's 128 particles. `ref_id` is the
    /// sprite (< 16) or image slot (< 20); 0 for circle and square. Kernel 16 needs `shader_id ≠ 0`, the others 0.
    #[allow(clippy::too_many_arguments)]
    pub fn emitter(
        &mut self,
        kind: [u8; 3],
        shape: ParticleShape,
        blend: BlendMode,
        count: u16,
        shader_id: u16,
        params: [f32; 4],
        palette: [u32; 4],
        key_filter: u16,
        ref_id: u8,
    ) -> bool {
        let [kernel, trigger, origin] = kind;
        let refs: u8 = match shape {
            ParticleShape::Circle | ParticleShape::Square => 1,
            ParticleShape::Sprite => crate::limits::SPRITES_WIDE as u8,
            ParticleShape::Image => IMAGE_SLOTS_V3 as u8,
        };
        let shape_ok = matches!(kernel, 1..=5 | 16)
            && (kernel == 16) == (shader_id != 0)
            && matches!(trigger, TRIGGER_ALWAYS | 2..=7 | TRIGGER_REACT)
            && origin <= 3
            && ref_id < refs;
        let scan = self.scene_scan();
        let left = EMITTER_PARTICLES_MAX - scan.particles;
        if !shape_ok || count == 0 || scan.emitters >= EMITTERS_MAX || left == 0 {
            return self.refuse();
        }
        let count = count.min(left);
        let fin = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { lo };
        // The validator reads the view from the header's 1/8 pt quantization (`ListState::view_short`).
        let quantized = |v: f32| (v * 8.0).round().clamp(1.0, f32::from(u16::MAX)) / 8.0;
        let short = quantized(self.view_w).min(quantized(self.view_h));
        let life = fin(params[0], 50.0, 4000.0);
        let size = fin(params[1], 0.5, (short / 4.0).max(0.5));
        let speed = fin(params[2], 0.0, 2000.0);
        let spread = fin(params[3], 0.0, TAU);
        // Charged as `count` particles at the kernel's largest size (`size * 1.3`, `MDL1.md` §6 item 11).
        let [a, b, c, d, _, _] = self.current_xform();
        let cost = particles::area_16ths(f32::from(count) * (size * 1.3).powi(2), a.hypot(b).max(c.hypot(d)), self.view_w, self.view_h);
        if !self.admit_blended(48, cost, 0, blend) {
            return false;
        }
        self.mark_v3();
        let pos = self.begin_op(OP_EMITTER, 0);
        self.buf.extend_from_slice(&[kernel, trigger, shape as u8, blend as u8]);
        self.push_u16(count);
        self.push_u16(shader_id);
        for v in [life, size, speed, spread] {
            self.push_f32(v);
        }
        for c in palette {
            self.push_u32(c);
        }
        self.push_u16(key_filter);
        self.buf.extend_from_slice(&[origin, ref_id]);
        self.end_op(pos);
        true
    }

    /// `TIMELINE 0x58` in the open scope (at most one per scope, 32 per list). `trigger = 0` is a live loop over
    /// `span_ms` (the period, 16..60000); any other trigger plays once over `span_ms` (the horizon, 1..10000). Each
    /// track is `(channel 0..8, keys 2..16)`; key times are clamped to be non-decreasing, start at 0 and end within
    /// the span, values into the channel's range.
    pub fn timeline(&mut self, trigger: u8, span_ms: f32, tracks: &[(u8, &[TimelineKey])]) -> bool {
        self.timeline_at(0, trigger, span_ms, tracks)
    }

    /// [`Self::timeline`] with the transform centre picked by `origin` (header byte `+7`): `0` the scope's first op's
    /// centre, `1` the newest hit (inside 1000 ms), `2` the newest hit's x with the scope centre's y, `3` the scope moved so that its first op's centre sits on the
    /// newest hit (a ripple or a bloom that grows where the key went down). No hit = `0`.
    pub fn timeline_at(&mut self, origin: u8, trigger: u8, span_ms: f32, tracks: &[(u8, &[TimelineKey])]) -> bool {
        let mut seen = 0u16;
        let tracks_ok = (1..=4).contains(&tracks.len())
            && tracks.iter().all(|&(ch, keys)| {
                let fresh = ch <= 8 && seen & (1 << ch) == 0;
                seen |= 1 << ch.min(15);
                fresh && (2..=16).contains(&keys.len()) && keys.iter().all(|k| k.2 <= EASING_MAX)
            });
        let trigger_ok = (trigger <= TRIGGER_MODE_CHANGE || trigger == TRIGGER_REACT) && origin <= 3;
        let scan = self.scene_scan();
        if !tracks_ok || !trigger_ok || self.stack.is_empty() || scan.scope_timeline || scan.timelines >= TIMELINES_MAX {
            return self.refuse();
        }
        let live = trigger == TRIGGER_ALWAYS;
        let span = if live {
            if span_ms.is_finite() { span_ms.clamp(16.0, 60_000.0) } else { 1000.0 }
        } else if span_ms.is_finite() {
            span_ms.clamp(1.0, 10_000.0)
        } else {
            1000.0
        };
        let len = 16 + tracks.iter().map(|(_, k)| 4 + 12 * k.len()).sum::<usize>();
        if !self.admit(len, 0, 0) {
            return false;
        }
        self.mark_v3();
        let pos = self.begin_op(OP_TIMELINE, 0);
        self.buf.extend_from_slice(&[tracks.len() as u8, trigger, u8::from(live), origin]);
        self.push_f32(if live { span } else { 0.0 });
        self.push_f32(if live { 0.0 } else { span });
        for &(channel, keys) in tracks {
            self.buf.extend_from_slice(&[channel, keys.len() as u8, 0, 0]);
            let mut last = 0.0f32;
            for (i, &(t, value, easing)) in keys.iter().enumerate() {
                let t = if i == 0 || !t.is_finite() { last } else { t.clamp(last, span) };
                last = t;
                self.push_f32(t);
                self.push_u32(timeline_value(channel, value));
                self.buf.extend_from_slice(&[easing, 0, 0, 0]);
            }
        }
        self.end_op(pos);
        true
    }

    /// `REACT 0x59`, once per list. `idle_q` = pause thresholds in 0.1 s (3..100, used entries first, strictly
    /// increasing, 0 = unused); each row is `when, when_arg, do, do_arg` (`MDL1.md` §3.7). A timeline or emitter row
    /// may only name a `trigger = 10` op already written, so emit the targets first.
    pub fn react(&mut self, idle_q: [u8; 3], rows: &[[u8; 4]]) -> bool {
        let used = idle_q.iter().take_while(|&&q| q != 0).count();
        let idle_ok = idle_q[used..].iter().all(|&q| q == 0)
            && idle_q[..used].iter().all(|q| (3..=100).contains(q))
            && idle_q[..used].windows(2).all(|w| w[0] < w[1]);
        let scan = self.scene_scan();
        let rows_ok = rows.iter().all(|&[when, arg, act, act_arg]| {
            let when_ok = match when {
                TRIGGER_IDLE => usize::from(arg) < used,
                2..=TRIGGER_MODE_CHANGE => arg == 0,
                _ => false,
            };
            when_ok
                && match act {
                    0 => u16::from(act_arg) < scan.react_timelines,
                    1 => u16::from(act_arg) < scan.react_emitters,
                    2 => act_arg & 0x70 == 0 && act_arg & 0x0F <= 12,
                    _ => false,
                }
        });
        if !idle_ok || !rows_ok || !(1..=32).contains(&rows.len()) || scan.react {
            return self.refuse();
        }
        if !self.admit(8 + 4 * rows.len(), 0, 0) {
            return false;
        }
        self.mark_v3();
        let pos = self.begin_op(OP_REACT, 0);
        self.buf.push(rows.len() as u8);
        self.buf.extend_from_slice(&idle_q);
        for row in rows {
            self.buf.extend_from_slice(row);
        }
        self.end_op(pos);
        true
    }

    /// `TRANSITION 0x5A`, once per `kind` (0 appear, 1 dismiss, 2 mode); `style` 0..4, `easing` 0..6,
    /// `duration_ms` clamped to 16..400.
    pub fn transition(&mut self, kind: u8, style: u8, easing: u8, duration_ms: f32, dx: f32, dy: f32) -> bool {
        if kind > 2 || style > 4 || easing > EASING_MAX || self.scene_scan().transitions[usize::from(kind)] {
            return self.refuse();
        }
        if !self.admit(20, 0, 0) {
            return false;
        }
        self.mark_v3();
        let duration = if duration_ms.is_finite() { duration_ms.clamp(16.0, 400.0) } else { 200.0 };
        let pos = self.begin_op(OP_TRANSITION, 0);
        self.buf.extend_from_slice(&[kind, style, easing, 0]);
        self.push_f32(duration);
        self.push_f32(self.clamp_coord(dx));
        self.push_f32(self.clamp_coord(dy));
        self.end_op(pos);
        true
    }

    /// `CLIP_PATH 0x5C` in the open scope: clips what follows to the path. Unlike `path_ex` a path over the verb or
    /// point caps is refused whole (a cut clip would show what it should hide). Counts toward clip depth 4.
    pub fn clip_path(&mut self, fill_rule: u8, verbs: &[u8], points: &[(f32, f32)]) -> bool {
        let needed: Option<usize> = verbs.iter().map(|&v| path_verb_points(v)).sum();
        let shape_ok = fill_rule <= 1
            && verbs.first() == Some(&PATH_VERB_MOVE)
            && verbs.len() <= crate::limits::PATH_VERBS
            && needed == Some(points.len())
            && points.len() <= crate::limits::PATH_POINTS.min(self.path_points_remaining());
        if !shape_ok || self.stack.is_empty() || self.clip_depth >= CLIP_DEPTH_MAX {
            return self.refuse();
        }
        let vpad = (verbs.len() + 3) & !3;
        if !self.admit(12 + vpad + 8 * points.len(), 0, 0) {
            return false;
        }
        self.mark_v3();
        self.path_points_used = self.path_points_used.saturating_add(points.len() as u32);
        if let Some(top) = self.stack.last_mut() {
            top.clip_ops += 1;
            self.clip_depth += 1;
        }
        let pos = self.begin_op(OP_CLIP_PATH, 0);
        self.buf.extend_from_slice(&[fill_rule, 0, 0, 0]);
        self.push_u16(verbs.len() as u16);
        self.push_u16(points.len() as u16);
        self.buf.extend_from_slice(verbs);
        self.buf.resize(self.buf.len() + vpad - verbs.len(), 0);
        for &(x, y) in points {
            self.push_f32(self.clamp_coord(x));
            self.push_f32(self.clamp_coord(y));
        }
        self.end_op(pos);
        true
    }

    /// `GRAD_CONIC 0x5D`: a sweep gradient from `start_angle` over `span` (clamped to `(0, 2π]`) around `center`,
    /// filling (or with `stroke_width > 0`, stroking) the shape box; 2..8 stops, the rest dropped as in
    /// `grad_linear`.
    #[allow(clippy::too_many_arguments)]
    pub fn grad_conic(
        &mut self,
        rect: [f32; 4],
        param: f32,
        center: (f32, f32),
        start_angle: f32,
        span: f32,
        shape: ShapeKind,
        stroke_width: f32,
        stops: &[GradStop],
    ) -> bool {
        if stops.len() < 2 {
            return self.refuse();
        }
        let n = stops.len().min(8);
        let [x, y, w, h] = rect;
        let (x, y) = (self.clamp_coord(x), self.clamp_coord(y));
        let (w, h) = (self.clamp_coord(w).max(0.0), self.clamp_coord(h).max(0.0));
        let cost = self.fill_area_q16(x, y, w, h);
        if !self.admit(44 + 8 * n, cost, 0) {
            return false;
        }
        self.mark_v3();
        let sw_q64 = if stroke_width > 0.0 { (stroke_width.clamp(0.25, 32.0) * 64.0).round() as u16 } else { 0 };
        let span = if span.is_finite() && span > 0.0 { span.min(TAU) } else { TAU };
        let fin = |v: f32| if v.is_finite() { v } else { 0.0 };
        let pos = self.begin_op(OP_GRAD_CONIC, 0);
        for v in [x, y, w, h, fin(param), self.clamp_coord(center.0), self.clamp_coord(center.1), fin(start_angle)] {
            self.push_f32(v);
        }
        self.buf.extend_from_slice(&[shape as u8, n as u8]);
        self.push_u16(sw_q64);
        self.push_f32(span);
        for st in &stops[..n] {
            self.push_u32(st.color);
            self.push_f32(st.t.clamp(0.0, 1.0));
        }
        self.end_op(pos);
        true
    }

    /// `PATH_EX 0x4B` with the version-3 tail (`MDL1.md` §3.8): `feather_pt` (0.25..16), a path shadow
    /// `(color, dx, dy, blur 0..32)`, and per-subpath gradients `(color, color_to, angle)`, one per kept `M` verb
    /// (exclusive with `opts.grad_to`). With none of the three it is `path_ex`. The path itself goes through
    /// `path_ex` (same clamps, same cut at the caps); its tail is appended to the op `path_ex` wrote.
    #[allow(clippy::too_many_arguments)]
    pub fn path_ex_v3(
        &mut self,
        color: u32,
        opts: PathExOpts,
        verbs: &[u8],
        points: &[(f32, f32)],
        feather_pt: Option<f32>,
        shadow: Option<(u32, f32, f32, f32)>,
        subpath_grads: Option<&[(u32, u32, f32)]>,
    ) -> bool {
        if feather_pt.is_none() && shadow.is_none() && subpath_grads.is_none() {
            return self.path_ex(color, opts, verbs, points);
        }
        let subpaths_in = verbs.iter().filter(|&&v| v == PATH_VERB_MOVE).count();
        if verbs.is_empty() || (opts.grad_to.is_some() && subpath_grads.is_some()) || subpath_grads.is_some_and(|g| g.len() < subpaths_in) {
            return self.refuse();
        }
        // Upper bounds of what this op adds, so the tail never lands past the byte or area budget.
        let tail_max = 4 + 16 + 12 * subpaths_in;
        let body_max = 32 + ((verbs.len() + 3) & !3) + 8 * points.len() + if opts.grad_to.is_some() { 8 } else { 0 };
        let shadow_cost = shadow.map_or(0, |(_, dx, dy, blur)| self.path_cost(points, dx, dy, blur));
        let path_cost = self.path_cost(points, 0.0, 0.0, opts.stroke_width.max(0.0) * 0.5);
        if self.buf.len().saturating_add(body_max + tail_max) > self.budget.max_bytes
            || self.area_q16.saturating_add(shadow_cost + path_cost) > self.budget.max_area_units.saturating_mul(16)
        {
            return self.refuse();
        }
        let pos = self.buf.len();
        if !self.path_ex(color, opts, verbs, points) {
            return false;
        }
        self.mark_v3();
        self.area_q16 = self.area_q16.saturating_add(shadow_cost);
        let kept = usize::from(u16::from_le_bytes([self.buf[pos + 28], self.buf[pos + 29]]));
        let subpaths = self.buf[pos + 32..pos + 32 + kept].iter().filter(|&&v| v == PATH_VERB_MOVE).count();
        let mut flags = self.buf[pos + 1];
        if let Some(f) = feather_pt {
            flags |= PATH_FEATHER;
            self.push_f32(if f.is_finite() { f.clamp(0.25, 16.0) } else { 0.25 });
        }
        if let Some((c, dx, dy, blur)) = shadow {
            flags |= PATH_SHADOW;
            self.push_u32(c);
            self.push_f32(self.clamp_coord(dx));
            self.push_f32(self.clamp_coord(dy));
            self.push_f32(if blur.is_finite() { blur.clamp(0.0, 32.0) } else { 0.0 });
        }
        if let Some(grads) = subpath_grads {
            flags |= PATH_SUBPATH_GRAD;
            for &(c, to, angle) in &grads[..subpaths] {
                self.push_u32(c);
                self.push_u32(to);
                self.push_f32(if angle.is_finite() { angle } else { 0.0 });
            }
        }
        self.buf[pos + 1] = flags;
        self.end_op(pos);
        true
    }

    /// A shadow of a path alone: what it throws on the ground under it, or with `inside` what its own edge throws into it.
    pub fn path_shadow(&mut self, verbs: &[u8], points: &[(f32, f32)], shadow: (u32, f32, f32, f32), inside: bool) -> bool {
        let pos = self.buf.len();
        // The path itself is clear; only its shadow is drawn.
        if !self.path_ex_v3(0, PathExOpts::default(), verbs, points, None, Some(shadow), None) {
            return false;
        }
        if inside {
            self.need_v4();
            self.buf[pos + 1] |= PATH_SHADOW_INSIDE;
        }
        true
    }

    /// Area of the points' box moved by `(dx, dy)` and grown by `pad` on every side.
    fn path_cost(&self, points: &[(f32, f32)], dx: f32, dy: f32, pad: f32) -> u32 {
        if points.is_empty() {
            return 16;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for &(px, py) in points {
            let (cx, cy) = (self.clamp_coord(px), self.clamp_coord(py));
            (x0, y0, x1, y1) = (x0.min(cx), y0.min(cy), x1.max(cx), y1.max(cy));
        }
        let pad = if pad.is_finite() { pad.clamp(0.0, 32.0) } else { 0.0 };
        let (dx, dy) = (self.clamp_coord(dx), self.clamp_coord(dy));
        self.fill_area_q16(x0 + dx - pad, y0 + dy - pad, (x1 - x0 + 2.0 * pad).max(1.0), (y1 - y0 + 2.0 * pad).max(1.0))
    }
}

/// A `TIMELINE` key value clamped into its channel's range (`MDL1.md` §3.7).
fn timeline_value(channel: u8, value: u32) -> u32 {
    let f = f32::from_bits(value);
    match channel {
        0..=4 => if f.is_finite() { f.clamp(-1.0e4, 1.0e4) } else { 0.0 }.to_bits(),
        5 => if f.is_finite() { f.clamp(0.0, 1.0) } else { 1.0 }.to_bits(),
        6 => value,
        7 => value.min(12),
        _ => value.min(255),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f32 = 402.0;
    const H: f32 = 297.0;

    fn enc() -> Encoder {
        Encoder::new(W, H, BudgetCfg::KEYBOARD_THEME)
    }

    fn check(e: Encoder) -> Vec<u8> {
        let bytes = e.finish();
        let hdr = validate_with_max_version(&bytes, 1 << 20, u16::MAX, VERSION_V3).expect("v3 list validates");
        assert_eq!(hdr.version, VERSION_V3);
        bytes
    }

    fn stops() -> [GradStop; 3] {
        [GradStop { color: 0xFF0000FF, t: 0.0 }, GradStop { color: 0x00FF00FF, t: 0.5 }, GradStop { color: 0x0000FFFF, t: 1.0 }]
    }

    fn emit(e: &mut Encoder, trigger: u8, count: u16) -> bool {
        e.emitter([1, trigger, 0], ParticleShape::Circle, BlendMode::SrcOver, count, 0, [800.0, 6.0, 120.0, 1.0], [1, 2, 3, 4], 0xFFFF, 0)
    }

    #[test]
    fn each_op_round_trips_through_the_validator() {
        let mut e = enc();
        assert!(emit(&mut e, 2, 24));
        assert!(e.emitter([16, TRIGGER_REACT, 1], ParticleShape::Sprite, BlendMode::PlusLighter, 8, 3, [400.0, 4.0, 0.0, TAU], [5; 4], 7, 15));
        assert!(e.push());
        let keys: [TimelineKey; 3] = [(0.0, 0.0f32.to_bits(), 3), (200.0, 12.0f32.to_bits(), 4), (500.0, 0.0f32.to_bits(), 0)];
        let tint: [TimelineKey; 2] = [(0.0, 0xFFFFFF00, 0), (500.0, 0xFF80_00FF, 6)];
        assert!(e.timeline(TRIGGER_REACT, 500.0, &[(1, &keys), (6, &tint)]));
        assert!(e.clip_path(1, &[0, 1, 1, 4], &[(10.0, 10.0), (100.0, 10.0), (50.0, 90.0)]));
        assert!(e.grad_conic([0.0, 0.0, 120.0, 80.0], 12.0, (60.0, 40.0), -1.0, TAU, ShapeKind::RRect, 0.0, &stops()));
        assert!(e.pop());
        assert!(e.push());
        assert!(e.timeline(TRIGGER_ALWAYS, 2000.0, &[(2, &[(0.0, 0.0f32.to_bits(), 0), (2000.0, TAU.to_bits(), 0)])]));
        assert!(e.pop());
        assert!(e.react([5, 30, 0], &[[2, 0, 0, 0], [TRIGGER_IDLE, 1, 1, 0], [4, 0, 2, 0x80 | 10]]));
        for kind in 0..3 {
            assert!(e.transition(kind, kind + 1, 2, 180.0, 0.0, 24.0));
        }
        let verbs = [0, 1, 1, 4, 0, 1, 1, 4];
        let pts = [(0.0, 0.0), (40.0, 0.0), (20.0, 30.0), (60.0, 0.0), (100.0, 0.0), (80.0, 30.0)];
        let grads = [(0xFF0000FF, 0x0000FFFF, 0.0), (0x00FF00FF, 0xFFFF00FF, 1.57)];
        assert!(e.path_ex_v3(0xFFFFFFFF, PathExOpts::default(), &verbs, &pts, Some(2.0), Some((0x0000_0080, 0.0, 2.0, 6.0)), Some(&grads)));
        let bytes = check(e);
        let ops = walk(&bytes);
        for op in [OP_EMITTER, OP_TIMELINE, OP_REACT, OP_TRANSITION, OP_CLIP_PATH, OP_GRAD_CONIC, OP_PATH_EX] {
            assert!(ops.contains(&op), "{op:#x} missing");
        }
    }

    /// Opcodes of a list by walking `size_bytes`.
    fn walk(bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut at = HEADER_LEN;
        while at < bytes.len() {
            out.push(bytes[at]);
            at += usize::from(u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]));
        }
        out
    }

    #[test]
    fn budgets_refuse_instead_of_writing_an_invalid_list() {
        let mut e = enc();
        assert!(emit(&mut e, 2, 100));
        assert!(emit(&mut e, 3, 100), "cut to the 28 left");
        assert!(!emit(&mut e, 4, 1), "128 particles spent");
        assert!(e.react([0; 3], &[[2, 0, 2, 3]]));
        assert!(!e.react([0; 3], &[[2, 0, 2, 3]]), "one REACT a list");
        assert!(e.transition(0, 0, 0, 1.0e9, f32::NAN, 0.0));
        assert!(!e.transition(0, 0, 0, 100.0, 0.0, 0.0), "one per kind");
        assert!(!e.timeline(2, 100.0, &[(0, &[(0.0, 0, 0), (1.0, 0, 0)])]), "outside a scope");
        assert!(!e.clip_path(0, &[0, 1, 1], &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]), "outside a scope");
        assert!(e.push());
        for _ in 0..4 {
            assert!(e.clip_path(0, &[0, 1, 1], &[(0.0, 0.0), (100.0, 0.0), (0.0, 100.0)]));
        }
        assert!(!e.clip_path(0, &[0, 1, 1], &[(0.0, 0.0), (100.0, 0.0), (0.0, 100.0)]), "clip depth 4");
        assert!(!e.timeline(5, 1.0e9, &[(5, &[(0.0, 2.0f32.to_bits(), 9), (5.0e4, 0, 0)])]), "easing 9");
        assert!(e.timeline(5, 1.0e9, &[(5, &[(0.0, 2.0f32.to_bits(), 1), (5.0e4, 0, 0)])]));
        assert!(!e.timeline(5, 100.0, &[(5, &[(0.0, 0, 0), (1.0, 0, 0)])]), "one per scope");
        assert!(e.pop());
        assert_eq!(e.dropped_ops, 8);
        check(e);
    }

    #[test]
    fn react_rows_name_only_targets_already_written() {
        let mut e = enc();
        assert!(!e.react([0; 3], &[[2, 0, 1, 0]]), "no trigger-10 emitter yet");
        assert!(emit(&mut e, TRIGGER_REACT, 4));
        assert!(!e.react([0; 3], &[[2, 0, 1, 1]]), "only ordinal 0 exists");
        assert!(!e.react([0; 3], &[[TRIGGER_IDLE, 0, 1, 0]]), "idle row without a threshold");
        assert!(!e.react([30, 5, 0], &[[2, 0, 1, 0]]), "thresholds must increase");
        assert!(e.react([5, 30, 0], &[[2, 0, 1, 0]]));
        check(e);
    }

    #[test]
    fn a_v3_op_in_a_v2_list_is_an_unknown_opcode() {
        let mut e = enc();
        assert!(e.transition(1, 0, 0, 100.0, 0.0, 0.0));
        let mut bytes = e.finish();
        assert!(validate(&bytes, 1 << 20, u16::MAX).is_ok(), "the shipped validate() takes v3 since C5a");
        assert_eq!(validate_with_max_version(&bytes, 1 << 20, u16::MAX, VERSION_V2), Err(ValidateError::UnsupportedVersion(VERSION_V3)));
        bytes[4] = VERSION_V2 as u8;
        assert_eq!(
            validate_with_max_version(&bytes, 1 << 20, u16::MAX, VERSION_V3),
            Err(ValidateError::UnknownOpcode { opcode: OP_TRANSITION })
        );
    }

    #[test]
    fn path_ex_tail_is_v3_and_plain_path_ex_stays_v2() {
        let pts = [(0.0, 0.0), (40.0, 0.0), (20.0, 30.0)];
        let mut e = enc();
        assert!(e.path_ex_v3(0xFF, PathExOpts::default(), &[0, 1, 1, 4], &pts, None, None, None));
        assert_eq!(e.finish()[4], VERSION_V2 as u8);
        let mut e = enc();
        let opts = PathExOpts { grad_to: Some((0x00FF_00FF, 0.5)), ..PathExOpts::default() };
        assert!(!e.path_ex_v3(0xFF, opts, &[0, 1, 1, 4], &pts, None, None, Some(&[(1, 2, 0.0)])), "bits 1 and 4 exclusive");
        assert!(!e.path_ex_v3(0xFF, PathExOpts::default(), &[0, 1, 1, 4], &pts, None, None, Some(&[])), "one gradient per subpath");
        assert!(e.path_ex_v3(0xFF, opts, &[0, 1, 1, 4], &pts, Some(100.0), Some((0x80, 1.0, 1.0, 99.0)), None));
        check(e);
    }

    #[test]
    fn conic_clamps_span_and_stop_count() {
        let mut e = enc();
        let many = [GradStop { color: 0xFF, t: 0.3 }; 11];
        assert!(e.grad_conic([0.0, 0.0, 50.0, 50.0], 0.0, (25.0, 25.0), 0.0, -1.0, ShapeKind::Rect, 3.0, &many));
        assert!(!e.grad_conic([0.0, 0.0, 50.0, 50.0], 0.0, (25.0, 25.0), 0.0, 1.0, ShapeKind::Rect, 0.0, &many[..1]));
        let bytes = check(e);
        assert_eq!(bytes[HEADER_LEN + 2], (44 + 8 * 8) as u8);
    }

    #[test]
    fn dial_and_near_ambients_are_v3_and_field_checked() {
        let ok = |kind: u8, bind: u8, p: [f32; 6]| {
            let mut e = enc();
            assert!(e.push());
            assert!(e.anim_ambient(kind, bind, p));
            assert!(e.pop());
            validate_with_max_version(&e.finish(), 1 << 20, u16::MAX, VERSION_V3).is_ok()
        };
        // [pivot_x, pivot_y, lo, hi, smoothing_ms, gain]
        assert!(ok(13, 4, [0.0, 0.0, -3.75, 0.61, 80.0, 1.0]));
        assert!(ok(14, 0, [30.0, 0.0, 0.1, 0.9, 0.0, 4.0]));
        assert!(!ok(13, 0, [0.0, 0.0, -1.0, 1.0, 0.0, 1.0]), "a dial needs a signal");
        assert!(!ok(13, 4, [0.0, 0.0, -7.0, 1.0, 0.0, 1.0]), "angle past one turn");
        assert!(!ok(14, 7, [0.0, 0.0, 0.1, 0.9, 0.0, 4.0]), "near reads the hit itself");
        assert!(!ok(14, 0, [0.0, 0.0, 0.1, 1.5, 0.0, 4.0]), "level above 1");
        assert!(!ok(14, 0, [0.0, 0.0, 0.1, 0.9, 5000.0, 4.0]), "smoothing past 2 s");
        assert!(!ok(15, 0, [0.0; 6]), "unknown kind rejects the list");
        let mut e = enc();
        assert!(e.push() && e.anim_ambient(14, 0, [0.0, 0.0, 0.1, 0.9, 0.0, 4.0]) && e.pop());
        let mut bytes = e.finish();
        let mut at = HEADER_LEN;
        while bytes[at] != OP_ANIM_AMBIENT {
            at += usize::from(u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]));
        }
        bytes[at + 4 + 24..at + 4 + 28].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(validate_with_max_version(&bytes, 1 << 20, u16::MAX, VERSION_V3).is_err(), "not finite");
        bytes[at + 4 + 24..at + 4 + 28].copy_from_slice(&4.0f32.to_le_bytes());
        bytes[4] = VERSION_V2 as u8;
        assert!(validate_with_max_version(&bytes, 1 << 20, u16::MAX, VERSION_V2).is_err(), "kind 14 is not a version 2 kind");
    }

    #[test]
    fn timeline_origin_is_header_byte_seven() {
        let keys: [TimelineKey; 2] = [(0.0, 1.0f32.to_bits(), 0), (300.0, 1.5f32.to_bits(), 3)];
        for origin in 0..=3u8 {
            let mut e = enc();
            assert!(e.push());
            assert!(e.timeline_at(origin, 3, 300.0, &[(3, &keys), (4, &keys)]));
            assert!(e.pop());
            let bytes = check(e);
            let mut at = HEADER_LEN;
            while bytes[at] != OP_TIMELINE {
                at += usize::from(u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]));
            }
            assert_eq!(bytes[at + 7], origin);
        }
        let mut e = enc();
        assert!(e.push());
        assert!(!e.timeline_at(4, 3, 300.0, &[(3, &keys)]), "origin 4 does not exist");
    }
}
