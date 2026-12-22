//! `effects { rigs }` / `rigs { … }` (plan C7b): the 8 mechanical & studio-instrument rigs
//! lowered from iOS `UgcRigCanvas` (`iOS/App/UgcRigCanvas.swift`) into MDL1 deck ops.

use super::motifs::{arc, pct_or_unit};
use super::ugc::parse_hex;
use super::*;

pub(crate) const RIG_KINDS: [&str; 8] = [
    "tapeReel",
    "gaugeDial",
    "eqBars",
    "pendulum",
    "searchlight",
    "turntable",
    "piston",
    "orbitRing",
];

pub(crate) const RIG_BINDS: [&str; 6] = ["tapCount", "wpm", "lastKeyXY", "combo", "tapPulse", "time"];

const MAX_RIGS: usize = 12;

/// One `rigs { … }` line.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Rig {
    /// Index into [`RIG_KINDS`].
    pub kind: u8,
    /// Index into [`RIG_BINDS`].
    pub bind: u8,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub gain: f32,
    pub color: (u32, u32),
    pub opacity: f32,
}

impl Rig {
    /// True when this rig emits an `ANIM_AMBIENT` using v3 binds/kinds (`tapPulse`, `lastKeyXY`, `aim`).
    pub(crate) fn writes_v3(&self) -> bool {
        // `gaugeDial` turns its needle with `dial` (13) on any bind but `time`, which has no signal to turn it.
        if self.kind == 1 {
            return self.bind != 5;
        }
        self.bind == 2 || self.bind == 4
    }

    /// True when this rig emits a live clock/signal animation (not resting-only).
    pub(crate) fn is_live(&self) -> bool {
        self.kind != 1 || self.bind != 5
    }
}

pub(crate) fn rigs_write_v3(tm: &ThemeModel) -> bool {
    !tm.v2_snapshot && tm.rigs.iter().any(Rig::writes_v3)
}

pub(crate) fn rigs_live(tm: &ThemeModel) -> bool {
    tm.rigs.iter().any(Rig::is_live)
}

/// Parses `<kind> [bind <bind>] [at <x%> <y%>] [scale <S>x] [gain <G>x] [#L [/ #D]] [@ <op%>]`.
pub(crate) fn parse_rig(line: &str) -> Result<Rig, LineProblem> {
    let bad = |t: &str| LineProblem::UnknownValue(t.into());
    let (body, opacity) = match line.rsplit_once('@') {
        Some((b, o)) => {
            let first = o.split_whitespace().next();
            let op = first
                .map(|t| pct_or_unit(t).filter(|v| v.is_finite()).ok_or_else(|| bad(t)))
                .transpose()?
                .unwrap_or(0.45);
            (b, op)
        }
        None => (line, 0.45),
    };
    let toks: Vec<&str> = body.split_whitespace().collect();
    let kind_name = *toks.first().ok_or(LineProblem::MissingValue("rig"))?;
    let kind = RIG_KINDS.iter().position(|k| *k == kind_name).ok_or_else(|| bad(kind_name))? as u8;
    let n = toks.len();
    let hex = |t: &str| parse_hex(t).is_some();
    let (color, end) = if n >= 4 && toks[n - 2] == "/" && hex(toks[n - 1]) && hex(toks[n - 3]) {
        ((parse_hex(toks[n - 3]).unwrap_or(0), parse_hex(toks[n - 1]).unwrap_or(0)), n - 3)
    } else if n >= 2 && hex(toks[n - 1]) {
        let c = parse_hex(toks[n - 1]).unwrap_or(0);
        ((c, c), n - 1)
    } else {
        ((0xC9A9_6EFF, 0xC9A9_6EFF), n)
    };
    let mut r = Rig { kind, bind: 0, x: 0.5, y: 0.5, scale: 1.0, gain: 1.0, color, opacity: opacity.clamp(0.05, 0.85) };
    let params = &toks[1..end];
    let arg = |i: usize, what: &'static str| params.get(i).copied().ok_or(LineProblem::MissingValue(what));
    let f_unit = |t: &str, unit: &str| {
        t.trim()
            .strip_suffix(unit)
            .unwrap_or(t.trim())
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| bad(t))
    };
    let mut i = 0;
    while i < params.len() {
        match params[i] {
            "bind" => {
                let b = arg(i + 1, "bind")?;
                r.bind = RIG_BINDS.iter().position(|x| *x == b).ok_or_else(|| bad(b))? as u8;
                i += 2;
            }
            "at" => {
                let tx = arg(i + 1, "x")?;
                let ty = arg(i + 2, "y")?;
                r.x = pct_or_unit(tx).filter(|v| v.is_finite()).ok_or_else(|| bad(tx))?;
                r.y = pct_or_unit(ty).filter(|v| v.is_finite()).ok_or_else(|| bad(ty))?;
                i += 3;
            }
            "scale" => {
                r.scale = f_unit(arg(i + 1, "scale")?, "x")?;
                i += 2;
            }
            "gain" => {
                r.gain = f_unit(arg(i + 1, "gain")?, "x")?;
                i += 2;
            }
            other => return Err(bad(other)),
        }
    }
    r.x = r.x.clamp(0.0, 1.0);
    r.y = r.y.clamp(0.0, 1.0);
    r.scale = r.scale.clamp(0.15, 2.0);
    r.gain = r.gain.clamp(-3.0, 3.0);
    Ok(r)
}

impl ThemeModel {
    pub(crate) fn apply_rig_line(&mut self, line: &str, later: &mut Vec<&'static str>) -> Result<(), LineProblem> {
        if let Some(read) = self.touch.apply_puppet(line) {
            return read;
        }
        let rig = parse_rig(line)?;
        if self.rigs.len() >= MAX_RIGS {
            return Err(LineProblem::UnknownValue(format!("more than {MAX_RIGS} rigs")));
        }
        if let Some(theme_keys::Kdl::Later(why)) = theme_keys::rig_kdl(RIG_KINDS[rig.kind as usize], RIG_BINDS[rig.bind as usize]) {
            later.push(why);
        }
        self.rigs.push(rig);
        Ok(())
    }
}

fn bind_signal(bind: u8) -> u8 {
    match bind {
        0 => 1, // tapCount
        1 => 2, // wpm
        2 => 7, // lastKeyXY -> lastHit
        3 => 3, // combo
        4 => 6, // tapPulse
        _ => 0, // time -> none (pure clock)
    }
}

fn bind_speed_react(bind: u8, gain: f32) -> (f32, f32) {
    match bind {
        5 => (0.65 * gain, 0.0),
        0 => (0.32 * gain, 1.04 * gain),
        _ => (0.0, gain),
    }
}

/// Emits all `rigs` onto the deck (Region 0). Returns true when any animated `ANIM_AMBIENT` op was written.
pub(crate) fn emit_rigs(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState) -> bool {
    if tm.rigs.is_empty() {
        return false;
    }
    let (w, h) = (layout.view_w, layout.view_h);
    let min_dim = w.min(h);
    let base_still = tm.v2_snapshot || scene_still(layout);
    let mut animated = false;

    // Dual tapeReel guide rollers + static tape path (`UgcRigCanvas.swift:99-121`).
    let reels: Vec<&Rig> = tm.rigs.iter().filter(|r| r.kind == 0).collect();
    if reels.len() >= 2 {
        let (r0, r1) = (reels[0], reels[1]);
        let (p0, p1) = ((r0.x * w, r0.y * h), (r1.x * w, r1.y * h));
        let rad0 = min_dim * 0.20 * r0.scale;
        let rad1 = min_dim * 0.20 * r1.scale;
        let guide_y = (p0.1 + rad0 * 0.86).max(p1.1 + rad1 * 0.86);
        let span_x = (p1.0 - p0.0).abs();
        let min_x = p0.0.min(p1.0);
        let g_left = (min_x + span_x * 0.24, guide_y);
        let g_right = (min_x + span_x * 0.76, guide_y);
        let r0_col = if layout.dark { r0.color.1 } else { r0.color.0 };
        let tape_col = with_alpha(r0_col, r0.opacity * 0.72);
        let tape_pts = [(p0.0, p0.1 + rad0 * 0.74), g_left, g_right, (p1.0, p1.1 + rad1 * 0.74)];
        let verbs = [PATH_VERB_MOVE, PATH_VERB_LINE, PATH_VERB_LINE, PATH_VERB_LINE];
        let shadow_opts = PathExOpts { stroke_width: 2.6, cap: PATH_CAP_ROUND, join: PATH_JOIN_ROUND, ..PathExOpts::default() };
        enc.path_ex(with_alpha(BLACK, 0.45), shadow_opts, &verbs, &tape_pts);
        let tape_opts = PathExOpts { stroke_width: 1.1, cap: PATH_CAP_ROUND, join: PATH_JOIN_ROUND, ..PathExOpts::default() };
        enc.path_ex(tape_col, tape_opts, &verbs, &tape_pts);
        for gp in [g_left, g_right] {
            enc.circle(gp.0, gp.1, 3.5, tape_col, FillOpts::default());
            enc.circle(gp.0, gp.1, 5.2, with_alpha(r0_col, r0.opacity * 0.72 * 0.55), FillOpts { outline_width: Some(0.8), ..FillOpts::default() });
        }
    }

    for rig in &tm.rigs {
        let col = if layout.dark { rig.color.1 } else { rig.color.0 };
        let op = rig.opacity.clamp(0.05, 0.85);
        let cx = rig.x * w;
        let cy = rig.y * h;
        let sc = rig.scale;
        let gain = rig.gain;
        // Sensitive fields never track key hit positions (`lastKeyXY`), holding resting geometry instead.
        let rig_still = base_still || (rig.bind == 2 && layout.sensitive);
        animated |= emit_one_rig(enc, rig, cx, cy, w, h, min_dim, sc, gain, col, op, rig_still);
    }
    animated
}

#[allow(clippy::too_many_arguments)]
fn emit_one_rig(
    enc: &mut Encoder,
    rig: &Rig,
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    min_dim: f32,
    sc: f32,
    gain: f32,
    col: u32,
    op: f32,
    still: bool,
) -> bool {
    let sig = bind_signal(rig.bind);
    let (speed, react) = bind_speed_react(rig.bind, gain);
    match rig.kind {
        0 => emit_tape_reel(enc, cx, cy, min_dim * 0.20 * sc, sig, speed, react, col, op, still),
        1 => {
            emit_gauge_dial(enc, cx, cy, min_dim * 0.19 * sc, sig, gain, rig.bind, col, op, still)
        }
        2 => emit_eq_bars(enc, cx, cy, w * 0.56 * sc, h * 0.16 * sc, rig.bind, sig, gain, col, op, still),
        3 => emit_pendulum(enc, cx, cy - min_dim * 0.16 * sc, min_dim * 0.30 * sc, sig, speed, gain, react, col, op, still),
        4 => emit_searchlight(enc, cx, cy, w.max(h) * 0.48 * sc, 34.0 * sc, rig.bind, sig, speed, gain, react, col, op, still),
        5 => emit_turntable(enc, cx, cy, min_dim * 0.19 * sc, sig, speed, react, col, op, still),
        6 => emit_piston(enc, cx, cy, min_dim * 0.28 * sc, sig, speed, gain, react, col, op, still),
        7 => emit_orbit_ring(enc, cx, cy, min_dim * 0.26 * sc, sig, speed, react, col, op, still),
        _ => false,
    }
}

fn with_ambient(enc: &mut Encoder, anim: Option<(u8, u8, [f32; 6])>, body: impl FnOnce(&mut Encoder)) -> bool {
    let Some((kind, bind, params)) = anim else {
        body(enc);
        return false;
    };
    if !enc.push() {
        body(enc);
        return false;
    }
    let wrote = enc.anim_ambient(kind, bind, params);
    body(enc);
    enc.pop();
    wrote
}

#[allow(clippy::too_many_arguments)]
fn emit_tape_reel(enc: &mut Encoder, cx: f32, cy: f32, r: f32, sig: u8, speed: f32, react: f32, col: u32, op: f32, still: bool) -> bool {
    let tape_r = r * 0.76;
    let hub_r = r * 0.28;
    enc.circle(cx, cy, tape_r, with_alpha(BLACK, op * 0.48), FillOpts::default());
    enc.circle(cx, cy, r, with_alpha(col, op), FillOpts { outline_width: Some(1.8), ..FillOpts::default() });
    enc.circle(cx, cy, r * 0.90, with_alpha(col, op * 0.45), FillOpts { outline_width: Some(0.75), ..FillOpts::default() });

    let anim = (!still).then_some((4u8, sig, [cx, cy, speed, 1.0, 0.0, react]));
    with_ambient(enc, anim, |enc| {
        let tau = core::f32::consts::TAU;
        for k in 0..3 {
            let a0 = k as f32 * (tau / 3.0);
            let span = 0.68f32;
            let (mut verbs, mut pts) = (Vec::new(), Vec::new());
            arc(&mut verbs, &mut pts, (cx, cy), r * 0.80, a0, a0 + span, false);
            arc(&mut verbs, &mut pts, (cx, cy), hub_r * 1.32, a0 + span, a0, true);
            verbs.push(PATH_VERB_CLOSE);
            enc.path_ex(with_alpha(col, op * 0.16), PathExOpts::default(), &verbs, &pts);
            let stroke_opts = PathExOpts { stroke_width: 1.05, cap: PATH_CAP_ROUND, join: PATH_JOIN_ROUND, ..PathExOpts::default() };
            enc.path_ex(with_alpha(col, op * 0.82), stroke_opts, &verbs, &pts);
        }
        enc.circle(cx, cy, hub_r, with_alpha(col, op * 0.26), FillOpts::default());
        enc.circle(cx, cy, hub_r, with_alpha(col, op), FillOpts { outline_width: Some(1.3), ..FillOpts::default() });
        for k in 0..3 {
            let a = k as f32 * (tau / 3.0) + 0.34;
            let (ca, sa) = (a.cos(), a.sin());
            enc.line(cx + ca * 2.5, cy + sa * 2.5, cx + ca * (hub_r * 0.72), cy + sa * (hub_r * 0.72), 1.5, with_alpha(col, op));
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn emit_gauge_dial(enc: &mut Encoder, cx: f32, cy: f32, r: f32, sig: u8, gain: f32, bind: u8, col: u32, op: f32, still: bool) -> bool {
    enc.circle(cx, cy, r, with_alpha(BLACK, op * 0.34), FillOpts::default());
    enc.circle(cx, cy, r, with_alpha(col, op * 0.85), FillOpts { outline_width: Some(1.4), ..FillOpts::default() });
    let start_deg = -215.0f32;
    let sweep_deg = 250.0f32;
    let ticks = 20;
    for i in 0..=ticks {
        let frac = i as f32 / ticks as f32;
        let rad = (start_deg + frac * sweep_deg).to_radians();
        let major = i % 5 == 0;
        let r0 = r * if major { 0.74 } else { 0.83 };
        let r1 = r * 0.93;
        let tick_col = if frac >= 0.78 {
            with_alpha(0xE052_3CFF, op)
        } else {
            with_alpha(col, op * if major { 0.95 } else { 0.55 })
        };
        let (ca, sa) = (rad.cos(), rad.sin());
        enc.line(cx + ca * r0, cy + sa * r0, cx + ca * r1, cy + sa * r1, if major { 1.35 } else { 0.75 }, tick_col);
    }
    // The needle is drawn at its rest angle (-215deg) and `dial` turns it to +35deg: 250deg at full signal, `react`
    // scaling each bind's signal to `0..1` (tapCount counts quarter-steps, wpm 50 = 1, combo 0.15 a step). A
    // `time` bind has no signal and a sensitive field's `lastKeyXY` one that follows the keys: both stay at rest.
    let react = match bind {
        0 => 0.05,
        1 => 1.0,
        3 => 0.5,
        _ => 1.0,
    } * gain.abs().max(0.1);
    let anim = (!still && bind != 5).then_some((13u8, sig, [cx, cy, 0.0, sweep_deg.to_radians(), 120.0, react]));
    let rest_rad = start_deg.to_radians();
    let (ca, sa) = (rest_rad.cos(), rest_rad.sin());
    let wrote = with_ambient(enc, anim, |enc| {
        enc.line(cx - ca * (r * 0.20), cy - sa * (r * 0.20), cx + ca * (r * 0.82), cy + sa * (r * 0.82), 1.9, with_alpha(col, (op * 1.35).min(0.95)));
    });
    enc.circle(cx, cy, 3.8, with_alpha(col, (op * 1.30).min(0.95)), FillOpts::default());
    wrote
}

#[allow(clippy::too_many_arguments)]
fn emit_eq_bars(enc: &mut Encoder, cx: f32, cy: f32, eq_w: f32, eq_h: f32, bind: u8, sig: u8, gain: f32, col: u32, op: f32, still: bool) -> bool {
    let cols = 16usize;
    let segs = 6usize;
    let gap_x = 3.0f32;
    let gap_y = 2.0f32;
    let bar_w = ((eq_w - (cols - 1) as f32 * gap_x) / cols as f32).max(3.0);
    let seg_h = ((eq_h - (segs - 1) as f32 * gap_y) / segs as f32).max(2.0);
    let total_w = cols as f32 * bar_w + (cols - 1) as f32 * gap_x;
    let total_h = segs as f32 * seg_h + (segs - 1) as f32 * gap_y;
    let x0 = cx - total_w * 0.5;
    let y_bottom = cy + total_h * 0.5;
    let y_top = y_bottom - total_h;

    for c in 0..cols {
        let bx = x0 + c as f32 * (bar_w + gap_x);
        for s in 0..segs {
            let by = y_bottom - (s + 1) as f32 * seg_h - s as f32 * gap_y;
            enc.rrect(bx, by, bar_w, seg_h, 1.2, with_alpha(col, op * 0.13), FillOpts::default());
        }
        // Row 0 stays lit at rest so the meter reads cleanly at 0 motion and with no hit.
        enc.rrect(bx, y_bottom - seg_h, bar_w, seg_h, 1.2, with_alpha(col, op * 0.65), FillOpts::default());
    }

    // C2's gate forbids `level` on signals, so the other binds run the `piston` below; `lastKeyXY` is `near` (14).
    if still || !enc.push() {
        return false;
    }
    enc.clip(x0 - 1.0, y_top - 1.0, total_w + 2.0, total_h + 2.0);
    let (speed, react) = match bind {
        5 => (0.65 * gain, 0.0),
        0 => (0.32 * gain, 1.04 * gain),
        4 => (0.25 * gain, 1.2 * gain),
        _ => (0.35 * gain, gain),
    };
    let amp = ((total_h - seg_h) / 6.0).max(0.5);
    let mut wrote = false;
    for c in 0..cols {
        let bx = x0 + c as f32 * (bar_w + gap_x);
        if enc.push() {
            wrote |= if bind == 2 {
                // Half the column's height at the hit, a Gaussian of the distance from the hit's x (gain 4 per view
                // width), smoothed over 400 ms: the swing the C2 gate lets through (0.55 · 0.13 < a flash step).
                enc.anim_ambient(14, 0, [bx + bar_w * 0.5, y_bottom, 0.0, 0.55, 400.0, 4.0])
            } else {
                enc.anim_ambient(6, sig, [bx + bar_w * 0.5, y_bottom, speed, amp, c as f32 * 0.72, react])
            };
            for s in 1..segs {
                let by = y_bottom - (s + 1) as f32 * seg_h - s as f32 * gap_y;
                let a = op * (0.62 + 0.36 * s as f32 / segs as f32);
                enc.rrect(bx, by, bar_w, seg_h, 1.2, with_alpha(col, a), FillOpts::default());
            }
            enc.pop();
        }
    }
    enc.pop();
    wrote
}

#[allow(clippy::too_many_arguments)]
fn emit_pendulum(enc: &mut Encoder, px: f32, py: f32, len: f32, sig: u8, speed: f32, gain: f32, react: f32, col: u32, op: f32, still: bool) -> bool {
    let amp = 1.5 * gain.abs().max(0.1);
    let anim = (!still).then_some((5u8, sig, [px, py, speed, amp, 0.0, react]));
    let wrote = with_ambient(enc, anim, |enc| {
        let bx = px;
        let by = py + len;
        enc.line(px, py, bx, by, 1.4, with_alpha(col, op * 0.85));
        let bob_r = (len * 0.16).max(7.0);
        enc.circle(bx, by, bob_r, with_alpha(col, op * 0.45), FillOpts::default());
        enc.circle(bx, by, bob_r, with_alpha(col, op), FillOpts { outline_width: Some(1.3), ..FillOpts::default() });
    });
    enc.circle(px, py, 3.0, with_alpha(col, op), FillOpts::default());
    wrote
}

#[allow(clippy::too_many_arguments)]
fn emit_searchlight(
    enc: &mut Encoder,
    cx: f32,
    cy: f32,
    beam_len: f32,
    half_w: f32,
    bind: u8,
    sig: u8,
    speed: f32,
    gain: f32,
    react: f32,
    col: u32,
    op: f32,
    still: bool,
) -> bool {
    let anim = if still {
        None
    } else if bind == 2 {
        // Aim cone toward `recent_hits[0]` (`MDL1.md` §6 item 6: `12 aim`, `7 lastHit`).
        Some((12u8, 7u8, [cx, cy, 0.0, 1.0, 0.0, 1.0]))
    } else {
        Some((5u8, sig, [cx, cy, speed, 1.5 * gain.abs().max(0.1), 0.0, react]))
    };
    with_ambient(enc, anim, |enc| {
        for (len_k, w_k, a_k) in [(1.0f32, 1.0f32, 0.16f32), (0.72, 0.68, 0.24), (0.45, 0.40, 0.34)] {
            let tx = cx + beam_len * len_k;
            let hw = half_w * w_k;
            enc.tri([(cx, cy), (tx, cy - hw), (tx, cy + hw)], with_alpha(col, op * a_k), FillOpts::default());
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn emit_turntable(enc: &mut Encoder, cx: f32, cy: f32, r: f32, sig: u8, speed: f32, react: f32, col: u32, op: f32, still: bool) -> bool {
    enc.circle(cx, cy, r, with_alpha(col, op * 0.14), FillOpts::default());
    enc.circle(cx, cy, r, with_alpha(col, op * 0.9), FillOpts { outline_width: Some(1.5), ..FillOpts::default() });
    for g in 1..=3 {
        let gr = r * (0.32 + g as f32 * 0.18);
        enc.circle(cx, cy, gr, with_alpha(col, op * 0.36), FillOpts { outline_width: Some(0.7), ..FillOpts::default() });
    }
    let anim = (!still).then_some((4u8, sig, [cx, cy, speed, 1.0, 0.0, react]));
    let wrote = with_ambient(enc, anim, |enc| {
        enc.circle(cx + r * 0.68, cy, 3.5, with_alpha(col, (op * 1.3).min(0.95)), FillOpts::default());
    });
    enc.circle(cx, cy, 4.0, with_alpha(col, op * 0.85), FillOpts::default());
    wrote
}

#[allow(clippy::too_many_arguments)]
fn emit_piston(enc: &mut Encoder, cx: f32, cy: f32, ph: f32, sig: u8, speed: f32, gain: f32, react: f32, col: u32, op: f32, still: bool) -> bool {
    let cyl_w = (ph * 0.28).max(14.0);
    let cyl_h = ph * 0.56;
    let cyl_y = cy - ph * 0.10;
    enc.rrect(cx - cyl_w * 0.5, cyl_y, cyl_w, cyl_h, 3.0, with_alpha(BLACK, op * 0.38), FillOpts::default());
    enc.rrect(
        cx - cyl_w * 0.5,
        cyl_y,
        cyl_w,
        cyl_h,
        3.0,
        with_alpha(col, op * 0.88),
        FillOpts { outline_width: Some(1.3), ..FillOpts::default() },
    );

    let amp = (ph * 0.22 / 6.0) * gain.abs().max(0.1);
    let anim = (!still).then_some((6u8, sig, [cx, cy, speed, amp, 0.0, react]));
    with_ambient(enc, anim, |enc| {
        enc.line(cx, cy - ph * 0.48, cx, cyl_y, 3.2, with_alpha(col, (op * 1.25).min(0.95)));
        enc.rrect(cx - cyl_w * 0.62, cy - ph * 0.50, cyl_w * 1.24, 5.0, 2.0, with_alpha(col, op), FillOpts::default());
    })
}

#[allow(clippy::too_many_arguments)]
fn emit_orbit_ring(enc: &mut Encoder, cx: f32, cy: f32, r: f32, sig: u8, speed: f32, react: f32, col: u32, op: f32, still: bool) -> bool {
    enc.circle(cx, cy, r, with_alpha(col, op * 0.65), FillOpts { outline_width: Some(0.9), ..FillOpts::default() });
    let anim = (!still).then_some((4u8, sig, [cx, cy, speed, 1.0, 0.0, react]));
    with_ambient(enc, anim, |enc| {
        let n = 36;
        for i in 0..n {
            let a = i as f32 * (core::f32::consts::TAU / n as f32);
            let major = i % 3 == 0;
            let r0 = r * if major { 0.93 } else { 0.965 };
            let (ca, sa) = (a.cos(), a.sin());
            enc.line(cx + ca * r0, cy + sa * r0, cx + ca * r, cy + sa * r, if major { 1.1 } else { 0.6 }, with_alpha(col, op * if major { 0.9 } else { 0.45 }));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rig_line_reads_like_the_legacy_grammar() {
        let r = parse_rig("tapeReel bind wpm at 32% 68% scale 1.25x gain -1.5x #C9A96E / #DFC189 @ 55%").expect("parses");
        assert_eq!((r.kind, r.bind, r.x, r.y, r.scale, r.gain, r.opacity), (0, 1, 0.32, 0.68, 1.25, -1.5, 0.55));
        assert_eq!(r.color, (0xC9A9_6EFF, 0xDFC1_89FF));
        let d = parse_rig("turntable").expect("defaults");
        assert_eq!((d.kind, d.bind, d.x, d.y, d.scale, d.gain, d.opacity), (5, 0, 0.5, 0.5, 1.0, 1.0, 0.45));
        assert!(parse_rig("unknownRig").is_err());
        assert!(parse_rig("tapeReel bind badBind").is_err());
        assert!(parse_rig("tapeReel nope 1").is_err());
    }

    #[test]
    fn every_rig_kind_and_bind_validates_and_passes_flicker_gate() {
        for kind in RIG_KINDS {
            for bind in RIG_BINDS {
                let mut tm = ThemeModel::default();
                let mut later = Vec::new();
                tm.apply_rig_line(&format!("{kind} bind {bind} at 45% 55% scale 1.1x gain 1.2x #C9A96E @ 50%"), &mut later)
                    .expect("parses");
                let layout = LayoutState { view_w: 402.0, view_h: 297.0, ..LayoutState::default() };
                let mut enc = Encoder::new(402.0, 297.0, BudgetCfg::KEYBOARD_THEME);
                let animated = emit_rigs(&mut enc, &tm, &layout);
                assert!(enc.op_count() > 0, "{kind} {bind} emitted 0 ops");
                assert_eq!(enc.dropped_ops, 0, "{kind} {bind} dropped ops");
                let mdl = enc.finish();
                let hdr = validate_with_max_version(&mdl, 1 << 20, u16::MAX, VERSION_V3)
                    .unwrap_or_else(|e| panic!("{kind} {bind}: {e:?}"));
                let expects_v3 = tm.rigs[0].writes_v3();
                assert_eq!(hdr.version >= VERSION_V3, expects_v3, "{kind} {bind} v3 mismatch");
                assert_eq!(animated, tm.rigs[0].is_live(), "{kind} {bind} animated mismatch");
                super::gates::flicker(&model::Ops::default(), &[&mdl])
                    .unwrap_or_else(|e| panic!("{kind} {bind} failed flicker gate: {e:?}"));
            }
        }
    }

    fn ambient_kinds(line: &str, sensitive: bool) -> Vec<u8> {
        let mut tm = ThemeModel::default();
        tm.apply_rig_line(line, &mut Vec::new()).expect("parses");
        let layout = LayoutState { view_w: 402.0, view_h: 297.0, sensitive, ..LayoutState::default() };
        let mut enc = Encoder::new(402.0, 297.0, BudgetCfg::KEYBOARD_THEME);
        emit_rigs(&mut enc, &tm, &layout);
        super::gates::list_ambients(&enc.finish()).iter().map(|a| a.kind).collect()
    }

    #[test]
    fn gauge_dial_turns_its_needle_and_eq_bars_follow_the_hit() {
        assert_eq!(ambient_kinds("gaugeDial bind wpm", false), [13], "needle on dial");
        assert!(ambient_kinds("gaugeDial bind time", false).is_empty(), "no signal: at rest");
        assert!(ambient_kinds("gaugeDial bind lastKeyXY", true).is_empty(), "sensitive: at rest");
        assert_eq!(ambient_kinds("gaugeDial bind wpm", true), [13], "a typing-speed needle shows no position");
        assert_eq!(ambient_kinds("eqBars bind lastKeyXY", false), [14; 16], "one near per column");
        assert!(ambient_kinds("eqBars bind lastKeyXY", true).is_empty(), "sensitive: at rest");
    }
}
