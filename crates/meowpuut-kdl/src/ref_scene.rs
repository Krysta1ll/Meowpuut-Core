//! The per-frame math of the MDL1 v3 scene ops for the reference raster (`docs/mew/MDL1.md` §6 items 8–11):
//! `TIMELINE`, `REACT`, `TRANSITION` and `EMITTER`. Pure functions of an op payload and the frame's ages; the raster
//! applies the results. `MKDFrameState2` has no Rust type yet, so [`SceneFrame`] carries the ages these four read.

use meowpuut_script::drawlist::anim::mix_srgb;
use meowpuut_script::drawlist::FrameState;

/// The event ages of `MKDFrameState2` (§13.3) the scene ops read, in ms; `< 0` = it has not happened since the
/// keyboard appeared. `clock_ms` and the hits come from [`FrameState`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneFrame {
    pub appear_age_ms: f32,
    pub key_age_ms: f32,
    pub letter_age_ms: f32,
    pub space_age_ms: f32,
    pub return_age_ms: f32,
    pub delete_age_ms: f32,
    pub pick_age_ms: f32,
    pub mode_age_ms: f32,
    /// `< 0` = not dismissing.
    pub dismiss_age_ms: f32,
}

impl Default for SceneFrame {
    fn default() -> Self {
        Self {
            appear_age_ms: -1.0,
            key_age_ms: -1.0,
            letter_age_ms: -1.0,
            space_age_ms: -1.0,
            return_age_ms: -1.0,
            delete_age_ms: -1.0,
            pick_age_ms: -1.0,
            mode_age_ms: -1.0,
            dismiss_age_ms: -1.0,
        }
    }
}

impl SceneFrame {
    /// `idle_age_ms = key_age_ms < 0 ? appear_age_ms : key_age_ms` (§13.3).
    pub fn idle_age_ms(&self) -> f32 {
        if self.key_age_ms < 0.0 { self.appear_age_ms } else { self.key_age_ms }
    }

    /// The age of the event `trigger` names (§3.6), `None` when it has not happened. `0 always` and `10 react` are
    /// the caller's.
    pub fn event_age(&self, trigger: u8) -> Option<f32> {
        let age = match trigger {
            1 => self.appear_age_ms,
            2 => self.key_age_ms,
            3 => self.letter_age_ms,
            4 => self.space_age_ms,
            5 => self.return_age_ms,
            6 => self.delete_age_ms,
            7 => self.pick_age_ms,
            8 => self.mode_age_ms,
            _ => return None,
        };
        (age >= 0.0).then_some(age)
    }
}

fn f32_at(p: &[u8], at: usize) -> f32 {
    f32::from_le_bytes([p[at], p[at + 1], p[at + 2], p[at + 3]])
}

fn u32_at(p: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([p[at], p[at + 1], p[at + 2], p[at + 3]])
}

/// `ease(kind, t)` of LANGUAGE.md §11.2 as the shader prelude spells it; `6 hold` is the caller's.
pub fn ease(kind: u8, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match kind {
        1 => t * t * t,
        2 => {
            let u = 1.0 - t;
            1.0 - u * u * u
        }
        3 => {
            let u = 2.0 - 2.0 * t;
            if t < 0.5 { 4.0 * t * t * t } else { 1.0 - u * u * u / 2.0 }
        }
        4 => 1.0 - (4.5 * core::f32::consts::PI * t).cos() * (-6.0 * t).exp(),
        5 => {
            let (n1, d1) = (7.5625, 2.75);
            if t < 1.0 / d1 {
                n1 * t * t
            } else if t < 2.0 / d1 {
                let t = t - 1.5 / d1;
                n1 * t * t + 0.75
            } else if t < 2.5 / d1 {
                let t = t - 2.25 / d1;
                n1 * t * t + 0.9375
            } else {
                let t = t - 2.625 / d1;
                n1 * t * t + 0.984375
            }
        }
        _ => t,
    }
}

/// PCG output hash of §6 item 6 (`u32` wrapping).
pub fn hash32(n: u32) -> u32 {
    let x = n.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let x = ((x >> ((x >> 28) + 4)) ^ x).wrapping_mul(277_803_737);
    (x >> 22) ^ x
}

// --- TIMELINE ---

/// What a `TIMELINE` does to its scope at one instant; channels it has no track for keep their identity values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimelineEval {
    pub tx: f32,
    pub ty: f32,
    pub rot: f32,
    pub sx: f32,
    pub sy: f32,
    pub alpha: f32,
    /// `0xRRGGBBAA`: every fill in the scope becomes `mix_srgb(fill, rgb, a)`.
    pub tint: Option<u32>,
    pub cat_pose: Option<u8>,
    pub image_frame: Option<u8>,
}

impl Default for TimelineEval {
    fn default() -> Self {
        Self { tx: 0.0, ty: 0.0, rot: 0.0, sx: 1.0, sy: 1.0, alpha: 1.0, tint: None, cat_pose: None, image_frame: None }
    }
}

/// The `trigger` byte of a `TIMELINE` payload.
pub fn timeline_trigger(p: &[u8]) -> u8 {
    p[1]
}

/// Evaluates a `TIMELINE` payload: `age` is its trigger's age (`None` = has not fired; ignored for a live one),
/// `clock_ms` drives a live one (`fmod(clock, period)`).
pub fn eval_timeline(p: &[u8], age: Option<f32>, clock_ms: f32) -> TimelineEval {
    let (tracks, live) = (usize::from(p[0]), p[2] == 1);
    let t = if live { clock_ms.rem_euclid(f32_at(p, 4).max(1.0)) } else { age.unwrap_or(0.0).max(0.0) };
    let mut out = TimelineEval::default();
    let mut at = 12;
    for _ in 0..tracks {
        let (channel, n) = (p[at], usize::from(p[at + 1]));
        at += 4;
        let base = at;
        let key = |i: usize| (f32_at(p, base + 12 * i), u32_at(p, base + 12 * i + 4), p[base + 12 * i + 8]);
        at += 12 * n;
        let i = (0..n).rev().find(|&i| key(i).0 <= t).unwrap_or(0);
        let (t0, v0, e0) = key(i);
        let (u, next) = if i + 1 < n && t > t0 {
            let (t1, v1, _) = key(i + 1);
            let span = (t1 - t0).max(1.0e-6);
            (if e0 == 6 { 0.0 } else { ease(e0, (t - t0) / span) }, Some(v1))
        } else {
            (0.0, None)
        };
        let f = |bits: u32, nb: Option<u32>| {
            let a = f32::from_bits(bits);
            nb.map_or(a, |b| a + (f32::from_bits(b) - a) * u)
        };
        match channel {
            0 => out.tx = f(v0, next),
            1 => out.ty = f(v0, next),
            2 => out.rot = f(v0, next),
            3 => out.sx = f(v0, next),
            4 => out.sy = f(v0, next),
            5 => out.alpha = f(v0, next).clamp(0.0, 1.0),
            6 => out.tint = Some(next.map_or(v0, |v1| mix_srgb(v0, v1, u))),
            7 => out.cat_pose = Some(v0 as u8),
            _ => out.image_frame = Some(v0 as u8),
        }
    }
    out
}

// --- REACT ---

/// What the `REACT` table does at one instant: the age of each trigger-10 `TIMELINE` / `EMITTER` (by ordinal among
/// those with `trigger = 10`, in list order), and the held cat poses (`[米米莫, 莫莫]`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReactEval {
    pub timeline_age: Vec<Option<f32>>,
    pub emitter_age: Vec<Option<f32>>,
    pub cat_pose: [Option<u8>; 2],
}

/// Evaluates a `REACT` payload. An event row fires at the event's age; an idle row once the pause passes its
/// threshold (`idle_age - idle_q * 100 ms`). A target's age is the newest (smallest) firing row's.
pub fn eval_react(p: &[u8], f: &SceneFrame) -> ReactEval {
    let rows = usize::from(p[0]);
    let idle_q = [p[1], p[2], p[3]];
    let mut out = ReactEval { timeline_age: vec![None; 32], emitter_age: vec![None; 32], cat_pose: [None; 2] };
    let mut pose_age = [f32::INFINITY; 2];
    let newer = |slot: &mut Option<f32>, age: f32| *slot = Some(slot.map_or(age, |a: f32| a.min(age)));
    for row in p[4..4 + 4 * rows].chunks_exact(4) {
        let (when, arg, act, act_arg) = (row[0], row[1], row[2], row[3]);
        let (age, idle) = if when == 9 {
            (f.idle_age_ms() - f32::from(idle_q[usize::from(arg.min(2))]) * 100.0, true)
        } else {
            (f.event_age(when).unwrap_or(-1.0), false)
        };
        if age < 0.0 {
            continue;
        }
        match act {
            0 => newer(&mut out.timeline_age[usize::from(act_arg.min(31))], age),
            1 => newer(&mut out.emitter_age[usize::from(act_arg.min(31))], age),
            _ => {
                // An event row holds its pose for 1200 ms, an idle row while the pause lasts.
                let who = usize::from(act_arg >> 7);
                if (idle || age < 1200.0) && age < pose_age[who] {
                    pose_age[who] = age;
                    out.cat_pose[who] = Some(act_arg & 0x0F);
                }
            }
        }
    }
    out
}

// --- TRANSITION ---

/// An active `TRANSITION`: `p` in `0..=1` is how far it has played (1 = fully shown).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransitionEval {
    pub style: u8,
    pub p: f32,
    pub dx: f32,
    pub dy: f32,
}

/// `None` when the transition is not playing (not started, or done and shown).
pub fn eval_transition(p: &[u8], f: &SceneFrame) -> Option<TransitionEval> {
    let (kind, style, easing) = (p[0], p[1], p[2]);
    let age = match kind {
        0 => f.appear_age_ms,
        1 => f.dismiss_age_ms,
        _ => f.mode_age_ms,
    };
    if age < 0.0 {
        return None;
    }
    let shown = ease(easing, age / f32_at(p, 4).max(1.0));
    let p_now = if kind == 1 { 1.0 - shown } else { shown };
    (p_now < 1.0).then(|| TransitionEval { style, p: p_now, dx: f32_at(p, 8), dy: f32_at(p, 12) })
}

// --- EMITTER ---

/// What an `EMITTER` needs from the list and the frame to place its particles.
pub struct EmitterCtx<'a> {
    pub view: (f32, f32),
    pub frame: &'a FrameState,
    /// `(key_index, centre)` from the list's `ANIM_KEY`s.
    pub keys: &'a [(u16, (f32, f32))],
    pub bar_centre: Option<(f32, f32)>,
    /// The age of the emitter's trigger; `None` = it has not fired (a burst draws nothing).
    pub trigger_age_ms: Option<f32>,
}

/// One particle to draw: centre, edge length, straight `0xRRGGBBAA` colour, an alpha factor and a spin (rad).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmittedParticle {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub color: u32,
    pub alpha: f32,
    pub spin: f32,
}

/// The decoded head of an `EMITTER` payload.
pub struct EmitterHead {
    pub kernel: u8,
    pub trigger: u8,
    pub shape: u8,
    pub blend: u8,
    pub reference: u8,
}

pub fn emitter_head(p: &[u8]) -> EmitterHead {
    EmitterHead { kernel: p[0], trigger: p[1], shape: p[2], blend: p[3], reference: p[43] }
}

/// The particles of an `EMITTER` payload (§6 item 11). `None` for kernel 16: its `pos`/`look` are the author's GPU
/// functions, which this raster does not run (the caller lists it undrawn).
pub fn emit_particles(p: &[u8], ctx: &EmitterCtx<'_>) -> Option<Vec<EmittedParticle>> {
    let kernel = p[0];
    if kernel == 16 {
        return None;
    }
    let (trigger, count) = (p[1], u32::from(u16::from_le_bytes([p[4], p[5]])));
    let (life, size, speed, spread) = (f32_at(p, 8), f32_at(p, 12), f32_at(p, 16), f32_at(p, 20));
    let palette: [u32; 4] = std::array::from_fn(|i| u32_at(p, 24 + 4 * i));
    let (key_filter, origin) = (u16::from_le_bytes([p[40], p[41]]), p[42]);
    let (vw, vh) = ctx.view;
    let hit = ctx
        .frame
        .recent_hits
        .iter()
        .filter(|h| (0.0..=1000.0).contains(&h.age_ms))
        .min_by(|a, b| a.age_ms.total_cmp(&b.age_ms));
    let key_centre = |k: u16| ctx.keys.iter().find(|(i, _)| *i == k).map(|(_, c)| *c);
    let view_centre = (vw * 0.5, vh * 0.5);
    let at = match origin {
        0 => hit
            .map(|h| (h.norm_x * vw, h.norm_y * vh))
            .or_else(|| (key_filter != u16::MAX).then(|| key_centre(key_filter)).flatten())
            .unwrap_or(view_centre),
        1 => hit.and_then(|h| key_centre(h.key_index)).or_else(|| key_centre(key_filter)).unwrap_or(view_centre),
        3 => ctx.bar_centre.unwrap_or(view_centre),
        _ => view_centre,
    };
    let (g, sway, sway_rate, spin_rate) = match kernel {
        1 => ((0.0, 60.0), 6.0, 4.0, 0.0),
        3 => ((0.0, 30.0), 4.0, 3.0, 0.0),
        4 => ((0.0, -40.0), 0.0, 0.0, 0.0),
        5 => ((0.0, 120.0), 0.0, 0.0, 6.0),
        _ => ((0.0, 0.0), 0.0, 0.0, 0.0),
    };
    let mut out = Vec::new();
    for i in 0..count {
        let h = |k: u32| hash32(i * 4 + k) as f32 / 4_294_967_296.0;
        let age_ms = if trigger == 0 {
            (ctx.frame.clock_ms + i as f32 * life / count as f32).rem_euclid(life)
        } else {
            match ctx.trigger_age_ms {
                Some(a) => a,
                None => continue,
            }
        };
        if age_ms >= life {
            continue;
        }
        let age = age_ms * 0.001;
        let theta = -core::f32::consts::FRAC_PI_2 + (h(0) - 0.5) * spread;
        let v = speed * (0.6 + 0.4 * h(1));
        let phase = i as f32;
        let mut alpha = 1.0 - (age_ms / life).powi(2);
        if kernel == 2 {
            alpha *= 0.5 + 0.5 * (age * 20.0 + phase).sin();
        }
        out.push(EmittedParticle {
            x: at.0 + v * theta.cos() * age + 0.5 * g.0 * age * age + sway * (age * sway_rate + phase).sin(),
            y: at.1 + v * theta.sin() * age + 0.5 * g.1 * age * age,
            size: size * (0.7 + 0.6 * h(2)),
            color: palette[(i % 4) as usize],
            alpha,
            spin: age * spin_rate,
        });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timeline(trigger: u8, span: f32, tracks: &[(u8, &[(f32, u32, u8)])]) -> Vec<u8> {
        let live = trigger == 0;
        let mut p = vec![tracks.len() as u8, trigger, u8::from(live), 0];
        p.extend((if live { span } else { 0.0 }).to_le_bytes());
        p.extend((if live { 0.0 } else { span }).to_le_bytes());
        for (ch, keys) in tracks {
            p.extend([*ch, keys.len() as u8, 0, 0]);
            for (t, v, e) in *keys {
                p.extend(t.to_le_bytes());
                p.extend(v.to_le_bytes());
                p.extend([*e, 0, 0, 0]);
            }
        }
        p
    }

    #[test]
    fn a_once_timeline_holds_interpolates_and_holds() {
        let p = timeline(4, 100.0, &[(0, &[(0.0, 0.0f32.to_bits(), 0), (100.0, 10.0f32.to_bits(), 0)]), (5, &[(0.0, 1.0f32.to_bits(), 6), (100.0, 0.0f32.to_bits(), 0)])]);
        assert_eq!(eval_timeline(&p, None, 0.0).tx, 0.0, "has not fired: the first key");
        assert_eq!(eval_timeline(&p, Some(50.0), 0.0).tx, 5.0);
        assert_eq!(eval_timeline(&p, Some(5000.0), 0.0).tx, 10.0, "past the horizon: the last key");
        assert_eq!(eval_timeline(&p, Some(50.0), 0.0).alpha, 1.0, "hold keeps the segment start");
    }

    #[test]
    fn a_live_timeline_wraps_on_its_period() {
        let p = timeline(0, 1000.0, &[(2, &[(0.0, 0.0f32.to_bits(), 0), (1000.0, 1.0f32.to_bits(), 0)])]);
        assert!((eval_timeline(&p, None, 250.0).rot - 0.25).abs() < 1e-6);
        assert!((eval_timeline(&p, None, 1250.0).rot - 0.25).abs() < 1e-6);
    }

    #[test]
    fn react_ages_targets_and_holds_cat_poses() {
        // when 5 (return) -> timeline 0; idle after 3 s -> cat 莫莫 pose 3.
        let p = [2, 30, 0, 0, 5, 0, 0, 0, 9, 0, 2, 0x83];
        let f = SceneFrame { return_age_ms: 200.0, key_age_ms: 3500.0, appear_age_ms: 9000.0, ..SceneFrame::default() };
        let r = eval_react(&p, &f);
        assert_eq!(r.timeline_age[0], Some(200.0));
        assert_eq!(r.cat_pose, [None, Some(3)]);
        let quiet = eval_react(&p, &SceneFrame { key_age_ms: 100.0, ..SceneFrame::default() });
        assert_eq!((quiet.timeline_age[0], quiet.cat_pose), (None, [None, None]));
    }

    #[test]
    fn a_dismiss_plays_backwards_and_a_finished_appear_is_gone() {
        let mut p = vec![1, 0, 0, 0];
        p.extend(100.0f32.to_le_bytes());
        p.extend([0u8; 8]);
        let f = SceneFrame { dismiss_age_ms: 50.0, ..SceneFrame::default() };
        assert_eq!(eval_transition(&p, &f).map(|t| t.p), Some(0.5));
        p[0] = 0;
        assert_eq!(eval_transition(&p, &SceneFrame { appear_age_ms: 500.0, ..SceneFrame::default() }), None);
        assert_eq!(eval_transition(&p, &SceneFrame::default()), None);
    }

    #[test]
    fn hash32_is_the_pcg_of_the_spec() {
        // x = 0 * 747796405 + 2891336453 = 0xAC564B05; the next two steps are fixed arithmetic.
        let x: u32 = 2_891_336_453;
        let y = ((x >> ((x >> 28) + 4)) ^ x).wrapping_mul(277_803_737);
        assert_eq!(hash32(0), (y >> 22) ^ y);
        assert_ne!(hash32(1), hash32(2));
    }

    #[test]
    fn a_burst_emitter_draws_nothing_until_it_fires_and_ends_at_its_life() {
        let mut p = vec![1, 2, 0, 0, 8, 0, 0, 0];
        for v in [1000.0f32, 5.0, 100.0, 1.0] {
            p.extend(v.to_le_bytes());
        }
        p.extend([0u8; 16]);
        p.extend([0xFF, 0xFF, 1, 0]);
        let frame = FrameState::default();
        let ctx = |age| EmitterCtx { view: (400.0, 300.0), frame: &frame, keys: &[], bar_centre: None, trigger_age_ms: age };
        assert_eq!(emit_particles(&p, &ctx(None)).map(|v| v.len()), Some(0));
        let mid = emit_particles(&p, &ctx(Some(500.0))).expect("kernel 1");
        assert_eq!(mid.len(), 8);
        assert!(mid.iter().all(|q| (q.alpha - 0.75).abs() < 1e-6));
        assert_eq!(emit_particles(&p, &ctx(Some(1000.0))).map(|v| v.len()), Some(0));
        p[0] = 16;
        assert!(emit_particles(&p, &ctx(Some(0.0))).is_none(), "kernel 16 is the host's");
    }
}
