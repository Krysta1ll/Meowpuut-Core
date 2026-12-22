//! Shared deterministic per-frame animation math (`MKDFrameState`) and damage region tracking.
//!
//! Matches `UgcKinematicsSolver` in fixed iOS (`Sources/UgcV6Engine.swift`) and `HOSTS.md` §5.10.

use super::*;

pub const MAX_TOUCHES: usize = 4;
pub const MAX_RECENT_HITS: usize = 8;
pub const MAX_DAMAGE_RECTS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TouchSlot {
    pub key_index: u16,
    pub active: bool,
    pub down_ms: f32,
    pub up_ms: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HitEvent {
    pub norm_x: f32,
    pub norm_y: f32,
    pub age_ms: f32,
    pub key_index: u16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameState {
    pub clock_ms: f32,
    pub energy: f32,
    pub wpm: f32,
    pub combo: u32,
    pub tap_count: u32,
    pub return_age_ms: f32,
    pub space_age_ms: f32,
    pub touches: [TouchSlot; MAX_TOUCHES],
    pub recent_hits: [HitEvent; MAX_RECENT_HITS],
}

impl Default for FrameState {
    fn default() -> Self {
        Self {
            clock_ms: 0.0,
            energy: 0.0,
            wpm: 0.0,
            combo: 0,
            tap_count: 0,
            return_age_ms: -1.0,
            space_age_ms: -1.0,
            touches: [TouchSlot { key_index: 0, active: false, down_ms: 0.0, up_ms: -1.0 }; MAX_TOUCHES],
            recent_hits: [HitEvent { norm_x: -10.0, norm_y: -10.0, age_ms: -1.0, key_index: 0 }; MAX_RECENT_HITS],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvalTransform {
    pub dx: f32,
    pub dy: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub rotation_rad: f32,
    pub alpha_mul: f32,
    pub fill_color: u32,
    pub press_t: f32,
}

impl Default for EvalTransform {
    fn default() -> Self {
        Self {
            dx: 0.0,
            dy: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_rad: 0.0,
            alpha_mul: 1.0,
            fill_color: 0,
            press_t: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

fn read_f32(b: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

pub fn mix_srgb(a: u32, b: u32, t: f32) -> u32 {
    let u = t.clamp(0.0, 1.0);
    let [ar, ag, ab, aa] = unpack_rgba(a);
    let [br, bg, bb, ba] = unpack_rgba(b);
    let lerp = |x: u8, y: u8| ((x as f32 + (y as f32 - x as f32) * u).round().clamp(0.0, 255.0)) as u32;
    (lerp(ar, br) << 24) | (lerp(ag, bg) << 16) | (lerp(ab, bb) << 8) | lerp(aa, ba)
}

/// Evaluates `ANIM_KEY (0x50)` payload (68 bytes) at `frame` with zero heap allocation.
pub fn eval_anim_key(payload: &[u8], _flags: u8, frame: &FrameState) -> Option<EvalTransform> {
    if payload.len() != 68 {
        return None;
    }
    let key_index = u16::from_le_bytes([payload[0], payload[1]]);
    let norm_x = read_f32(payload, 20);
    let norm_y = read_f32(payload, 24);
    let release_ms = read_f32(payload, 28).max(1.0);
    let press_scale = read_f32(payload, 32).clamp(0.85, 1.05);
    let sink_depth = read_f32(payload, 36).max(0.0);
    let stiffness = read_f32(payload, 40);
    let damping = read_f32(payload, 44);
    let neighbor_ripple = read_f32(payload, 48).clamp(0.0, 1.0);
    let rest_fill = read_u32(payload, 56);
    let pressed_fill = read_u32(payload, 60);

    let mut press_t = 0.0f32;
    for slot in &frame.touches {
        if slot.active && slot.key_index == key_index && frame.clock_ms >= slot.down_ms {
            if slot.up_ms < 0.0 || frame.clock_ms < slot.up_ms {
                press_t = 1.0;
                break;
            } else {
                let dt = frame.clock_ms - slot.up_ms;
                let u = (dt / release_ms).clamp(0.0, 1.0);
                let inv = 1.0 - u;
                press_t = press_t.max(inv * inv * inv);
            }
        }
    }

    let mut dy = if press_t > 0.5 { sink_depth } else { sink_depth * press_t };
    if stiffness > 0.0 && sink_depth > 0.0 {
        let omega = stiffness.clamp(80.0, 600.0).sqrt();
        let zeta = damping.clamp(0.25, 1.2);
        let omega_d = omega * (1.0 - (zeta * zeta).min(0.95)).max(0.05).sqrt();
        let mut spring = 0.0f32;
        for hit in &frame.recent_hits {
            if !(0.0..850.0).contains(&hit.age_ms) {
                continue;
            }
            let age_s = hit.age_ms * 0.001;
            let dx = norm_x - hit.norm_x;
            let dy_n = (norm_y - hit.norm_y) * 0.72;
            let dist = dx.hypot(dy_n);
            if dist < 0.055 {
                spring += sink_depth * (-0.55 * zeta * omega * age_s).exp() * (0.65 * omega_d * age_s).cos() * 0.75;
            } else if neighbor_ripple > 0.01 && dist < 0.36 {
                let t_loc = age_s - 0.13 * dist;
                if t_loc > 0.0 {
                    spring += sink_depth
                        * 0.56
                        * neighbor_ripple
                        * (-5.8 * dist).exp()
                        * (-0.52 * zeta * omega * t_loc).exp()
                        * (0.55 * omega_d * t_loc).sin();
                }
            }
        }
        dy = (dy + spring).clamp(-0.45 * sink_depth, 1.25 * sink_depth);
    }

    let kin_scale = if sink_depth > 0.0 { (1.0 - dy / 85.0).clamp(0.92, 1.03) } else { 1.0 };
    let sc = kin_scale * (1.0 + (press_scale - 1.0) * press_t);
    let fill_color = mix_srgb(rest_fill, pressed_fill, press_t);

    Some(EvalTransform {
        dx: 0.0,
        dy,
        scale_x: sc,
        scale_y: sc,
        rotation_rad: 0.0,
        alpha_mul: 1.0,
        fill_color,
        press_t,
    })
}

/// Evaluates `ANIM_AMBIENT (0x51)` payload (28 bytes) at `frame`.
pub fn eval_anim_ambient(payload: &[u8], frame: &FrameState) -> Option<EvalTransform> {
    if payload.len() != 28 {
        return None;
    }
    let kind = payload[0];
    let bind = payload[1];
    let speed = read_f32(payload, 12);
    let amp = read_f32(payload, 16);
    let phase = read_f32(payload, 20);
    let react = read_f32(payload, 24);
    let signal = match bind {
        1 => frame.tap_count as f32 * 0.25,
        2 => frame.wpm * 0.02,
        3 => frame.combo as f32 * 0.15,
        4 => frame.energy,
        _ => 0.0,
    };
    let t = frame.clock_ms * 0.001 * speed + phase + signal * react;
    let mut out = EvalTransform::default();
    match kind {
        1 => {
            let s = 1.0 + 0.035 * amp * (t * 2.0).sin();
            out.scale_x = s;
            out.scale_y = s;
        }
        2 => {
            out.dx = 8.0 * amp * (t * 0.9).sin();
            out.dy = 5.0 * amp * (t * 0.7).cos();
        }
        3 => {
            out.alpha_mul = (1.0 - 0.25 * amp * (0.5 - 0.5 * (t * 3.0).cos())).clamp(0.0, 1.0);
        }
        4 => out.rotation_rad = t,
        5 => out.rotation_rad = 0.28 * amp * (t * 2.2).sin(),
        6 => out.dy = 6.0 * amp * (t * 3.0).sin().abs(),
        _ => {}
    }
    Some(out)
}

/// What `ANIM_AMBIENT` kinds 13 and 14 need beyond `FrameState` (MDL1 §6 item 6): the view size the normalised hit
/// is scaled by, and the two ages of the scene frame (`< 0` = it has not happened).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmbientCtx {
    pub view_w: f32,
    pub view_h: f32,
    pub idle_age_ms: f32,
    pub key_age_ms: f32,
}

/// The newest hit inside the 1000 ms the hit data lives (`LANGUAGE.md` §8.6 rule 5), `None` when there is none.
pub fn newest_hit(frame: &FrameState) -> Option<HitEvent> {
    frame
        .recent_hits
        .iter()
        .filter(|h| (0.0..1000.0).contains(&h.age_ms))
        .min_by(|a, b| a.age_ms.total_cmp(&b.age_ms))
        .copied()
}

/// The bind signal `s` of an ambient (`bind` 0..7); 0 for an unknown bind.
fn ambient_signal(bind: u8, frame: &FrameState, ctx: &AmbientCtx) -> f32 {
    match bind {
        1 => frame.tap_count as f32 * 0.25,
        2 => frame.wpm * 0.02,
        3 => frame.combo as f32 * 0.15,
        4 => frame.energy,
        5 => (ctx.idle_age_ms.max(0.0) / 10_000.0).clamp(0.0, 1.0),
        6 if ctx.key_age_ms >= 0.0 => (-ctx.key_age_ms / 250.0).exp(),
        7 => newest_hit(frame).map_or(0.0, |h| (1.0 - h.age_ms / 1000.0).max(0.0)),
        _ => 0.0,
    }
}

/// Evaluates `ANIM_AMBIENT` kinds 13 `dial` and 14 `near` (version 3), the two that read a signal or the newest hit
/// directly. Returns the *target* pose; a host smooths it over `phase` ms per op (first order,
/// `v += (target - v) * (1 - exp(-dt / phase))`, `phase = 0` = no smoothing). `None` for any other kind.
///
/// - `13 dial`: rotation `lo + (hi - lo) * clamp(s * reactivity, 0, 1)` with `lo = speed`, `hi = amplitude` (rad).
/// - `14 near`: `scale_y = clamp(lo + (hi - lo) * exp(-((pivot_x - hit_x) / view_w * reactivity)^2) * f, 0, 1)` with
///   `lo = speed`, `hi = amplitude`, `hit_x = norm_x * view_w` of the newest hit and `f = max(0, 1 - age_ms / 1000)`;
///   no hit = `lo`. Both about the pivot.
pub fn eval_anim_ambient_hit(payload: &[u8], frame: &FrameState, ctx: &AmbientCtx) -> Option<EvalTransform> {
    if payload.len() != 28 {
        return None;
    }
    let (kind, bind) = (payload[0], payload[1]);
    let (pivot_x, lo, hi, react) = (read_f32(payload, 4), read_f32(payload, 12), read_f32(payload, 16), read_f32(payload, 24));
    let mut out = EvalTransform::default();
    match kind {
        13 => out.rotation_rad = lo + (hi - lo) * (ambient_signal(bind, frame, ctx) * react).clamp(0.0, 1.0),
        14 => {
            let g = newest_hit(frame).map_or(0.0, |h| {
                let d = (pivot_x / ctx.view_w - h.norm_x) * react;
                (-d * d).exp() * (1.0 - h.age_ms / 1000.0).max(0.0)
            });
            out.scale_y = (lo + (hi - lo) * g).clamp(0.0, 1.0);
        }
        _ => return None,
    }
    Some(out)
}

/// Core Animation's `easeOut` timing, `cubic-bezier(0, 0, 0.58, 1)`: progress at time fraction `u`.
/// Bisection on the curve's x (monotonic for these control points) so every replayer gets the same value.
pub fn ca_ease_out(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    let bez = |t: f32, p1: f32, p2: f32| {
        let s = 1.0 - t;
        3.0 * s * s * t * p1 + 3.0 * s * t * t * p2 + t * t * t
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if bez(mid, 0.0, 0.58) < u {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bez(0.5 * (lo + hi), 0.0, 1.0)
}

/// Evaluates `ANIM_ENTRY (0x54)` payload (32 bytes) at `frame`: the group starts `(from_dx, from_dy)` off
/// its place when `key_index` goes down and eases in over `duration_ms`; no held touch on the key = at rest.
pub fn eval_anim_entry(payload: &[u8], frame: &FrameState) -> Option<EvalTransform> {
    if payload.len() != 32 {
        return None;
    }
    let key_index = u16::from_le_bytes([payload[0], payload[1]]);
    let duration_ms = read_f32(payload, 4).max(1.0);
    let (from_dx, from_dy) = (read_f32(payload, 8), read_f32(payload, 12));
    let down = frame
        .touches
        .iter()
        .filter(|s| s.active && s.key_index == key_index && s.up_ms < 0.0 && frame.clock_ms >= s.down_ms)
        .map(|s| s.down_ms)
        .reduce(f32::max);
    let left = down.map_or(0.0, |d| 1.0 - ca_ease_out((frame.clock_ms - d) / duration_ms));
    Some(EvalTransform { dx: from_dx * left, dy: from_dy * left, ..EvalTransform::default() })
}

/// Computes dirty regions (`0..=out_cap`) between two validated `MDL1` lists and `FrameState`s.
pub fn compute_damage(
    prev_mdl: &[u8],
    prev_frame: &FrameState,
    curr_mdl: &[u8],
    curr_frame: &FrameState,
    out_cap: usize,
) -> Result<Vec<DamageRect>, ValidateError> {
    let (_, prev_it) = OpIter::new_checked(prev_mdl, 1024 * 1024, 65_535)?;
    let (hdr, curr_it) = OpIter::new_checked(curr_mdl, 1024 * 1024, 65_535)?;
    let cap = out_cap.min(MAX_DAMAGE_RECTS);
    if cap == 0 {
        return Ok(Vec::new());
    }

    let mut prev_regions = [(0u32, false, DamageRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }); 4];
    for op in prev_it {
        if op.opcode == OP_LAYER_REGION && (op.payload[0] as usize) < 4 {
            let id = op.payload[0] as usize;
            prev_regions[id] = (
                read_u32(op.payload, 20),
                true,
                DamageRect {
                    x: read_f32(op.payload, 4),
                    y: read_f32(op.payload, 8),
                    w: read_f32(op.payload, 12),
                    h: read_f32(op.payload, 16),
                },
            );
        }
    }

    let mut rects = Vec::new();
    let clock_moved = (curr_frame.clock_ms - prev_frame.clock_ms).abs() > 1.0e-3;
    let mut saw_region = false;
    for op in curr_it {
        match op.opcode {
            OP_LAYER_REGION if (op.payload[0] as usize) < 4 => {
                saw_region = true;
                let id = op.payload[0] as usize;
                let animated = (op.payload[1] & 1) != 0;
                let hash = read_u32(op.payload, 20);
                let r = DamageRect {
                    x: read_f32(op.payload, 4),
                    y: read_f32(op.payload, 8),
                    w: read_f32(op.payload, 12),
                    h: read_f32(op.payload, 16),
                };
                if !prev_regions[id].1 || prev_regions[id].0 != hash || (animated && clock_moved) {
                    push_merged(&mut rects, r, cap);
                }
            }
            OP_ANIM_KEY => {
                if let (Some(a), Some(b)) = (
                    eval_anim_key(op.payload, op.flags, prev_frame),
                    eval_anim_key(op.payload, op.flags, curr_frame),
                ) {
                    if (a.press_t - b.press_t).abs() > 1.0e-3 || (a.dy - b.dy).abs() > 1.0e-2 {
                        let cx = read_f32(op.payload, 4);
                        let cy = read_f32(op.payload, 8);
                        let w = read_f32(op.payload, 12);
                        let h = read_f32(op.payload, 16);
                        let pad = 10.0;
                        push_merged(
                            &mut rects,
                            DamageRect { x: (cx - w * 0.5 - pad).max(0.0), y: (cy - h * 0.5 - pad).max(0.0), w: w + pad * 2.0, h: h + pad * 2.0 },
                            cap,
                        );
                    }
                }
            }
            OP_ANIM_ENTRY => {
                if let (Some(a), Some(b)) = (eval_anim_entry(op.payload, prev_frame), eval_anim_entry(op.payload, curr_frame)) {
                    if (a.dx - b.dx).abs() > 1.0e-3 || (a.dy - b.dy).abs() > 1.0e-3 {
                        let (fx, fy) = (read_f32(op.payload, 8).abs(), read_f32(op.payload, 12).abs());
                        let r = [read_f32(op.payload, 16), read_f32(op.payload, 20), read_f32(op.payload, 24), read_f32(op.payload, 28)];
                        push_merged(
                            &mut rects,
                            DamageRect { x: (r[0] - fx).max(0.0), y: (r[1] - fy).max(0.0), w: r[2] + fx * 2.0, h: r[3] + fy * 2.0 },
                            cap,
                        );
                    }
                }
            }
            _ => {}
        }
    }
    if !saw_region && prev_mdl != curr_mdl {
        rects.push(DamageRect { x: 0.0, y: 0.0, w: hdr.view_w(), h: hdr.view_h() });
    }
    Ok(rects)
}

fn push_merged(rects: &mut Vec<DamageRect>, r: DamageRect, cap: usize) {
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    if rects.len() < cap {
        rects.push(r);
    } else if let Some(last) = rects.last_mut() {
        let x0 = last.x.min(r.x);
        let y0 = last.y.min(r.y);
        let x1 = (last.x + last.w).max(r.x + r.w);
        let y1 = (last.y + last.h).max(r.y + r.h);
        *last = DamageRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
    }
}

#[cfg(test)]
mod hit_ambient_tests {
    use super::*;

    fn payload(kind: u8, bind: u8, px: f32, lo: f32, hi: f32, smooth: f32, react: f32) -> Vec<u8> {
        let mut v = vec![kind, bind, 0, 0];
        for f in [px, 0.0, lo, hi, smooth, react] {
            v.extend_from_slice(&f.to_le_bytes());
        }
        v
    }

    const CTX: AmbientCtx = AmbientCtx { view_w: 400.0, view_h: 200.0, idle_age_ms: -1.0, key_age_ms: -1.0 };

    fn frame_with_hit(norm_x: f32, age_ms: f32) -> FrameState {
        let mut f = FrameState::default();
        f.recent_hits[0] = HitEvent { norm_x, norm_y: 0.5, age_ms, key_index: 3 };
        f
    }

    #[test]
    fn dial_maps_the_clamped_signal_onto_lo_hi() {
        let p = payload(13, 4, 0.0, -3.75, 0.61, 0.0, 2.0);
        let rot = |energy: f32| eval_anim_ambient_hit(&p, &FrameState { energy, ..FrameState::default() }, &CTX).unwrap().rotation_rad;
        assert_eq!(rot(0.0), -3.75);
        assert!((rot(0.25) - (-3.75 + 4.36 * 0.5)).abs() < 1e-5);
        assert!((rot(0.5) - 0.61).abs() < 1e-6);
        assert!((rot(9.0) - 0.61).abs() < 1e-6, "clamped above");
    }

    #[test]
    fn near_peaks_at_the_hit_and_falls_off_with_distance() {
        let p = |x| payload(14, 0, x, 0.1, 0.9, 0.0, 4.0);
        let f = frame_with_hit(0.5, 0.0);
        let level = |x: f32| eval_anim_ambient_hit(&p(x), &f, &CTX).unwrap().scale_y;
        assert!((level(200.0) - 0.9).abs() < 1e-6);
        // d = 0.25 * 4 = 1 -> exp(-1)
        assert!((level(300.0) - (0.1 + 0.8 * (-1.0f32).exp())).abs() < 1e-5);
        assert!(level(400.0) < level(300.0));
    }

    #[test]
    fn near_rests_without_a_fresh_hit_and_fades_over_a_second() {
        let p = payload(14, 0, 200.0, 0.1, 0.9, 0.0, 4.0);
        let none = eval_anim_ambient_hit(&p, &FrameState::default(), &CTX).unwrap();
        assert_eq!(none.scale_y, 0.1);
        assert_eq!(eval_anim_ambient_hit(&p, &frame_with_hit(0.5, 1000.0), &CTX).unwrap().scale_y, 0.1, "scrubbed at 1000 ms");
        let half = eval_anim_ambient_hit(&p, &frame_with_hit(0.5, 500.0), &CTX).unwrap().scale_y;
        assert!((half - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_newest_of_several_hits_wins_and_other_kinds_are_not_ours() {
        let mut f = frame_with_hit(0.1, 400.0);
        f.recent_hits[1] = HitEvent { norm_x: 0.9, norm_y: 0.2, age_ms: 50.0, key_index: 1 };
        assert_eq!(newest_hit(&f).unwrap().norm_x, 0.9);
        assert!(eval_anim_ambient_hit(&payload(1, 0, 0.0, 0.0, 1.0, 0.0, 1.0), &f, &CTX).is_none());
    }
}
