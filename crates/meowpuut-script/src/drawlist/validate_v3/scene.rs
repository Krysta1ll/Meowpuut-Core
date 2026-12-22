//! `MDL1` v3 scene ops (`MDL1.md` §3.6–§3.7), plan C5b: `EMITTER 0x57`, `TIMELINE 0x58`, `REACT 0x59`,
//! `TRANSITION 0x5A`, `CLIP_PATH 0x5C`, `GRAD_CONIC 0x5D`.

use super::*;

const TAU: f32 = core::f32::consts::TAU;
/// `Trigger` values (`MDL1.md` §3.6).
const TRIGGER_ALWAYS: u8 = 0;
const TRIGGER_MODE_CHANGE: u8 = 8;
const TRIGGER_IDLE: u8 = 9;
const TRIGGER_REACT: u8 = 10;

/// `CLIP_PATH 0x5C` body (the caller handles the scope and the clip depth).
pub(in crate::drawlist) fn check_clip_path(
    flags: u8,
    payload: &[u8],
    max_coord: f32,
    list: &mut ListState,
    bad: ValidateError,
) -> Result<(), ValidateError> {
    if flags != 0 || payload.len() < 8 || payload[0] > 1 || payload[1..4] != [0, 0, 0] {
        return Err(bad);
    }
    let end = check_path_body(payload, 8, usize::from(u16_at(payload, 4)), usize::from(u16_at(payload, 6)), max_coord, list, bad)?;
    if end != payload.len() {
        return Err(bad);
    }
    Ok(())
}

/// One scene op after `check_new_op` admitted it; `scope` is the innermost `PUSH` scope (0 when none is open).
pub(super) fn check_scene_op(
    opcode: u8,
    size_bytes: u16,
    payload: &[u8],
    scope: usize,
    list: &mut ListState,
    bad: ValidateError,
) -> Result<(), ValidateError> {
    match opcode {
    OP_EMITTER => {
        if payload.len() != 44 {
            return Err(bad);
        }
        let (kernel, trigger, shape) = (payload[0], payload[1], payload[2]);
        let count = u16_at(payload, 4);
        let shader_id = u16_at(payload, 6);
        let (life, size, speed, spread) = (f32_at(payload, 8), f32_at(payload, 12), f32_at(payload, 16), f32_at(payload, 20));
        let refs: u8 = match shape {
            0 | 1 => 1,
            2 => 16,
            3 => IMAGE_SLOTS_V3 as u8,
            _ => 0,
        };
        let ok = matches!(kernel, 1..=5 | 16)
            && (kernel == 16) == (shader_id != 0)
            && matches!(trigger, TRIGGER_ALWAYS | 2..=7 | TRIGGER_REACT)
            && BlendMode::from_u8(payload[3]).is_some()
            && (1..=128).contains(&count)
            && (50.0..=4000.0).contains(&life)
            && (0.5..=size_cap(list.view_short)).contains(&size)
            && (0.0..=2000.0).contains(&speed)
            && (0.0..=TAU).contains(&spread)
            && payload[42] <= 3
            && payload[43] < refs;
        if !ok {
            return Err(bad);
        }
        list.emitters += 1;
        list.particles += count;
        if list.emitters > 4 || list.particles > 128 {
            return Err(ValidateError::ExceedsHostLimit);
        }
        if trigger == TRIGGER_REACT {
            list.react_emitters += 1;
        }
    }
    OP_TIMELINE => {
        check_timeline(payload, bad)?;
        if list.scope_timeline[scope] {
            return Err(ValidateError::ExceedsHostLimit);
        }
        list.scope_timeline[scope] = true;
        list.timelines += 1;
        if list.timelines > 32 {
            return Err(ValidateError::ExceedsHostLimit);
        }
        if payload[1] == TRIGGER_REACT {
            list.react_timelines += 1;
        }
    }
    OP_REACT => {
        if payload.len() < 4 {
            return Err(bad);
        }
        let rows = usize::from(payload[0]);
        if !(1..=32).contains(&rows) || payload.len() != 4 + 4 * rows {
            return Err(bad);
        }
        let idle = &payload[1..4];
        let used = idle.iter().take_while(|&&q| q != 0).count();
        let idle_ok = idle[used..].iter().all(|&q| q == 0)
            && idle[..used].iter().all(|q| (3..=100).contains(q))
            && idle[..used].windows(2).all(|w| w[0] < w[1]);
        if !idle_ok {
            return Err(bad);
        }
        let (mut timelines, mut emitters) = (0u16, 0u16);
        for &[when, arg, act, act_arg] in payload[4..].as_chunks::<4>().0 {
            let when_ok = match when {
                TRIGGER_IDLE => usize::from(arg) < used,
                2..=TRIGGER_MODE_CHANGE => arg == 0,
                _ => false,
            };
            let act_ok = match act {
                0 => {
                    timelines = timelines.max(u16::from(act_arg) + 1);
                    true
                }
                1 => {
                    emitters = emitters.max(u16::from(act_arg) + 1);
                    true
                }
                2 => act_arg & 0x70 == 0 && act_arg & 0x0F <= 12,
                _ => false,
            };
            if !when_ok || !act_ok {
                return Err(bad);
            }
        }
        if list.react.is_some() {
            return Err(ValidateError::ExceedsHostLimit);
        }
        list.react = Some((size_bytes, timelines, emitters));
    }
    OP_TRANSITION => {
        if payload.len() != 16 {
            return Err(bad);
        }
        let kind = usize::from(payload[0]);
        let duration = f32_at(payload, 4);
        let ok = kind <= 2
            && payload[1] <= 4
            && payload[2] <= EASING_MAX
            && payload[3] == 0
            && (16.0..=400.0).contains(&duration)
            && finite(payload, 8, 2);
        if !ok {
            return Err(bad);
        }
        if list.transitions[kind] {
            return Err(ValidateError::ExceedsHostLimit);
        }
        list.transitions[kind] = true;
    }
    OP_GRAD_CONIC => {
        if payload.len() < 40 {
            return Err(bad);
        }
        let stops = usize::from(payload[33]);
        let span = f32_at(payload, 36);
        let ok = finite(payload, 0, 8)
            && f32_at(payload, 8) >= 0.0
            && f32_at(payload, 12) >= 0.0
            && ShapeKind::from_u8(payload[32]).is_some()
            && (2..=8).contains(&stops)
            && span > 0.0
            && span <= TAU
            && payload.len() == 40 + 8 * stops
            && (0..stops).all(|i| f32_at(payload, 44 + 8 * i).is_finite());
        if !ok {
            return Err(bad);
        }
    }
        _ => return Err(ValidateError::UnknownOpcode { opcode }),
    }
    Ok(())
}

/// Particle size cap of `EMITTER`: a quarter of the view's short side, as `PARTICLES`.
fn size_cap(view_short: f32) -> f32 {
    (view_short / 4.0).max(0.5)
}

/// `TIMELINE 0x58` structure (`MDL1.md` §3.7): head, tracks, keys.
fn check_timeline(payload: &[u8], bad: ValidateError) -> Result<(), ValidateError> {
    if payload.len() < 12 {
        return Err(bad);
    }
    let (tracks, trigger, mode) = (usize::from(payload[0]), payload[1], payload[2]);
    let (period, horizon) = (f32_at(payload, 4), f32_at(payload, 8));
    let live = mode == 1;
    let head_ok = (1..=4).contains(&tracks)
        && mode <= 1
        && payload[3] <= 3
        && (trigger <= TRIGGER_MODE_CHANGE || trigger == TRIGGER_REACT)
        && live == (trigger == TRIGGER_ALWAYS)
        && if live {
            (16.0..=60_000.0).contains(&period) && horizon.to_bits() == 0
        } else {
            period.to_bits() == 0 && (1.0..=10_000.0).contains(&horizon)
        };
    if !head_ok {
        return Err(bad);
    }
    let limit = if live { period } else { horizon };
    let mut seen_channels = 0u16;
    let mut at = 12;
    for _ in 0..tracks {
        if payload.len() < at + 4 {
            return Err(bad);
        }
        let (channel, keys) = (payload[at], usize::from(payload[at + 1]));
        if channel > 8 || seen_channels & (1 << channel) != 0 || !(2..=16).contains(&keys) || u16_at(payload, at + 2) != 0 {
            return Err(bad);
        }
        seen_channels |= 1 << channel;
        at += 4;
        if payload.len() < at + 12 * keys {
            return Err(bad);
        }
        let mut last = 0.0f32;
        for k in 0..keys {
            let key = &payload[at + 12 * k..at + 12 * k + 12];
            let t = f32_at(key, 0);
            let value_ok = match channel {
                0..=4 => f32_at(key, 4).is_finite(),
                5 => (0.0..=1.0).contains(&f32_at(key, 4)),
                6 => true,
                7 => u32::from_le_bytes([key[4], key[5], key[6], key[7]]) <= 12,
                _ => u32::from_le_bytes([key[4], key[5], key[6], key[7]]) <= 255,
            };
            let t_ok = t.is_finite() && if k == 0 { t.to_bits() == 0 } else { t >= last } && t <= limit;
            if !value_ok || !t_ok || key[8] > EASING_MAX || key[9..12] != [0, 0, 0] {
                return Err(bad);
            }
            last = t;
        }
        at += 12 * keys;
    }
    if at != payload.len() {
        return Err(bad);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-op v3 list (`ops` already framed), optionally inside one `PUSH..POP`.
    fn list(op: &[u8], scoped: bool) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&MAGIC);
        b.extend_from_slice(&VERSION_V3.to_le_bytes());
        b.extend_from_slice(&(if scoped { 3u16 } else { 1 }).to_le_bytes());
        b.extend_from_slice(&[0; 4]);
        b.extend_from_slice(&((402 * 8) as u16).to_le_bytes());
        b.extend_from_slice(&((297 * 8) as u16).to_le_bytes());
        if scoped {
            b.extend_from_slice(&[OP_PUSH, 0, 4, 0]);
        }
        b.extend_from_slice(op);
        if scoped {
            b.extend_from_slice(&[OP_POP, 0, 4, 0]);
        }
        let len = b.len() as u32;
        b[8..12].copy_from_slice(&len.to_le_bytes());
        b
    }

    fn op(opcode: u8, payload: &[u8]) -> Vec<u8> {
        let mut o = vec![opcode, 0];
        o.extend_from_slice(&((4 + payload.len()) as u16).to_le_bytes());
        o.extend_from_slice(payload);
        o
    }

    fn run(op: &[u8], scoped: bool) -> Result<(), ValidateError> {
        validate_with_max_version(&list(op, scoped), 1 << 20, u16::MAX, VERSION_V3).map(|_| ())
    }

    fn f(v: &[f32]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }

    fn emitter() -> Vec<u8> {
        let mut p = vec![1, 2, 0, 0, 16, 0, 0, 0];
        p.extend(f(&[500.0, 4.0, 100.0, 1.0]));
        p.extend([0u8; 16]);
        p.extend([0xFF, 0xFF, 0, 0]);
        p
    }

    fn timeline() -> Vec<u8> {
        let mut p = vec![1, 2, 0, 0];
        p.extend(f(&[0.0, 300.0]));
        p.extend([5, 2, 0, 0]);
        for t in [0.0f32, 300.0] {
            p.extend(f(&[t, 1.0]));
            p.extend([0; 4]);
        }
        p
    }

    /// Each field of each op: the good payload passes, and one byte or value out of its range rejects the list.
    #[test]
    fn every_field_range_is_enforced() {
        let bad = |opcode: u8, p: &[u8]| Err(ValidateError::BadPayloadSize { opcode, size_bytes: (4 + p.len()) as u16 });
        assert_eq!(run(&op(OP_EMITTER, &emitter()), false), Ok(()));
        for (at, v) in [(0usize, 0u8), (0, 6), (1, 1), (1, 9), (2, 4), (3, 16), (4, 0), (4, 129), (42, 4), (43, 1)] {
            let mut p = emitter();
            p[at] = v;
            assert_eq!(run(&op(OP_EMITTER, &p), false), bad(OP_EMITTER, &p), "EMITTER +{} = {v}", at + 4);
        }
        for (at, v) in [(8usize, 49.0f32), (12, 0.25), (12, 75.0), (16, 2001.0), (20, 6.3), (8, f32::NAN)] {
            let mut p = emitter();
            p[at..at + 4].copy_from_slice(&v.to_le_bytes());
            assert_eq!(run(&op(OP_EMITTER, &p), false), bad(OP_EMITTER, &p), "EMITTER +{} = {v}", at + 4);
        }
        let mut k16 = emitter();
        k16[0] = 16;
        assert_eq!(run(&op(OP_EMITTER, &k16), false), bad(OP_EMITTER, &k16), "kernel 16 without a shader");

        assert_eq!(run(&op(OP_TIMELINE, &timeline()), true), Ok(()));
        assert_eq!(
            run(&op(OP_TIMELINE, &timeline()), false),
            Err(ValidateError::ScopedOpOutsidePush { opcode: OP_TIMELINE })
        );
        for (at, v) in [(0usize, 0u8), (1, 9), (1, 0), (2, 1), (12, 9), (13, 1), (13, 17), (24, 7)] {
            let mut p = timeline();
            p[at] = v;
            assert!(run(&op(OP_TIMELINE, &p), true).is_err(), "TIMELINE +{} = {v}", at + 4);
        }
        for (at, v) in [(16usize, 1.0f32), (20, 1.5), (28, 301.0), (8, 0.0)] {
            let mut p = timeline();
            p[at..at + 4].copy_from_slice(&v.to_le_bytes());
            assert!(run(&op(OP_TIMELINE, &p), true).is_err(), "TIMELINE +{} = {v}", at + 4);
        }

        let react = [1, 5, 0, 0, 9, 0, 2, 3];
        assert_eq!(run(&op(OP_REACT, &react), false), Ok(()));
        for (at, v) in [(0usize, 0u8), (1, 2), (1, 101), (2, 4), (4, 1), (4, 10), (5, 1), (6, 3), (7, 0x13), (7, 0x0D)] {
            let mut p = react;
            p[at] = v;
            assert!(run(&op(OP_REACT, &p), false).is_err(), "REACT +{} = {v}", at + 4);
        }
        let mut dangling = react;
        dangling[6] = 0;
        assert!(run(&op(OP_REACT, &dangling), false).is_err(), "a timeline ordinal with no trigger-10 TIMELINE");

        let mut tr = vec![2, 4, 6, 0];
        tr.extend(f(&[400.0, 0.0, -8.0]));
        assert_eq!(run(&op(OP_TRANSITION, &tr), false), Ok(()));
        for (at, v) in [(0usize, 3u8), (1, 5), (2, 7), (3, 1)] {
            let mut p = tr.clone();
            p[at] = v;
            assert_eq!(run(&op(OP_TRANSITION, &p), false), bad(OP_TRANSITION, &p));
        }
        let mut long = tr.clone();
        long[4..8].copy_from_slice(&401.0f32.to_le_bytes());
        assert_eq!(run(&op(OP_TRANSITION, &long), false), bad(OP_TRANSITION, &long));

        let mut cp = vec![1, 0, 0, 0, 3, 0, 2, 0, 0, 1, 4, 0];
        cp.extend(f(&[0.0, 0.0, 10.0, 10.0]));
        assert_eq!(run(&op(OP_CLIP_PATH, &cp), true), Ok(()));
        assert_eq!(run(&op(OP_CLIP_PATH, &cp), false), Err(ValidateError::ScopedOpOutsidePush { opcode: OP_CLIP_PATH }));
        for (at, v) in [(0usize, 2u8), (1, 1), (8, 1), (11, 1)] {
            let mut p = cp.clone();
            p[at] = v;
            assert!(run(&op(OP_CLIP_PATH, &p), true).is_err(), "CLIP_PATH +{} = {v}", at + 4);
        }

        let mut gc = f(&[0.0, 0.0, 50.0, 50.0, 4.0, 25.0, 25.0, 0.0]);
        gc.extend([1, 2, 0, 0]);
        gc.extend(f(&[core::f32::consts::TAU]));
        gc.extend([0xFF, 0, 0, 0xFF]);
        gc.extend(f(&[0.0]));
        gc.extend([0, 0, 0xFF, 0xFF]);
        gc.extend(f(&[1.0]));
        assert_eq!(run(&op(OP_GRAD_CONIC, &gc), false), Ok(()));
        for (at, v) in [(32usize, 8u8), (33, 1), (33, 3)] {
            let mut p = gc.clone();
            p[at] = v;
            assert!(run(&op(OP_GRAD_CONIC, &p), false).is_err(), "GRAD_CONIC +{} = {v}", at + 4);
        }
        for (at, v) in [(36usize, 0.0f32), (36, 6.3), (8, -1.0), (20, f32::INFINITY), (52, f32::NAN)] {
            let mut p = gc.clone();
            p[at..at + 4].copy_from_slice(&v.to_le_bytes());
            assert_eq!(run(&op(OP_GRAD_CONIC, &p), false), bad(OP_GRAD_CONIC, &p), "GRAD_CONIC +{} = {v}", at + 4);
        }
    }

    #[test]
    fn a_nonzero_header_flag_rejects_every_scene_op() {
        for (opcode, p, scoped) in [(OP_EMITTER, emitter(), false), (OP_TIMELINE, timeline(), true)] {
            let mut o = op(opcode, &p);
            o[1] = 1;
            assert!(run(&o, scoped).is_err());
        }
    }
}
