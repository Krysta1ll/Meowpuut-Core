//! The deck's decoration (plan C7a, the part of `surface` that lives under the keys): `layers` today.
//!
//! A port of iOS `UgcVectorLayerSprites` (`Sources/UgcKeyboardViews.swift`) into the draw list: each layer is a
//! `layers { … }` line (`LANGUAGE.md`, legacy grammar of `ugc_dsl.rs` `parse_layer_line`) drawn at the iOS
//! "paused" clock (`tSec = 12`), and `anim: breathe | pulse | drift` ride on `ANIM_AMBIENT` in a scope of their own.
//! Where the legacy motion has no MDL1 equivalent yet the layer is drawn at rest and the line is reported
//! (`W-KDL-002`), never faked.

use super::ugc::{parse_hex, Words};
use super::*;

/// `surface.layers` kinds, in the order of `ugc_schema::VECTOR_KINDS`.
const KINDS: [&str; 14] = [
    "radialGlow", "circle", "roundedRect", "line", "wave", "dots", "grid", "starfield", "aurora", "caustics", "shimmer",
    "bokeh", "scanlines", "repeatBars",
];
/// A layer's opacity never exceeds this (`UgcVectorLayerSprites`: `min(0.85, …)`).
const MAX_OPACITY: f32 = 0.85;
/// iOS draws the retained layers at this clock while paused: the snapshot the draw list carries.
const REST_T: f32 = 12.0;
const MAX_LAYERS: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LayerAnim {
    #[default]
    None,
    Breathe,
    Drift,
    Pulse,
    KeyReactive,
}

/// One `layers { … }` line. Numbers a kind does not read stay `None` and take that kind's default when drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Layer {
    pub kind: String,
    /// Light and dark colour (`0xRRGGBBAA`); the dark one is the light one when the line names one.
    pub color: (u32, u32),
    pub opacity: f32,
    pub anim: LayerAnim,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub w: Option<f32>,
    pub h: Option<f32>,
    pub radius: Option<f32>,
    pub stroke: Option<f32>,
    pub x1: Option<f32>,
    pub y1: Option<f32>,
    pub x2: Option<f32>,
    pub y2: Option<f32>,
    pub amplitude: Option<f32>,
    pub frequency: Option<f32>,
    pub phase: Option<f32>,
    pub spacing: Option<f32>,
    pub dot_radius: Option<f32>,
    pub count: Option<u32>,
    pub seed: Option<u32>,
    pub speed: Option<f32>,
    pub angle: Option<f32>,
    pub width: Option<f32>,
    /// `repeatBars`: `Some(true)` vertical, `Some(false)` horizontal.
    pub vertical: Option<bool>,
    pub metallic: Option<bool>,
}

/// A number as the legacy `parse_pct_or_unit`: `40%` is 0.4; a bare value between 2 and 150 is a percent too.
fn pct_or_unit(tok: &str) -> Option<f32> {
    let t = tok.trim();
    if let Some(p) = t.strip_suffix('%') {
        return p.parse::<f32>().ok().map(|v| v / 100.0);
    }
    let bare = t.strip_suffix('x').or_else(|| t.strip_suffix("pt")).or_else(|| t.strip_suffix("px")).unwrap_or(t);
    let v = bare.parse::<f32>().ok()?;
    Some(if v > 2.0 && v <= 150.0 { v / 100.0 } else { v })
}

fn plain(tok: &str, unit: &str) -> Option<f32> {
    tok.trim().strip_suffix(unit).unwrap_or(tok.trim()).parse().ok()
}

fn is_hex(tok: &str) -> bool {
    parse_hex(tok).is_some()
}

/// Parses one `layers { … }` line: `<kind> <params…> [#LIGHT [/ #DARK]] [@ OPACITY] [anim NAME]`.
pub(crate) fn parse_layer(line: &str) -> Result<Layer, LineProblem> {
    let bad = |t: &str| LineProblem::UnknownValue(t.into());
    let (body, op_part) = match line.rsplit_once('@') {
        Some((b, o)) => (b, Some(o)),
        None => (line, None),
    };
    let mut opacity = 0.25;
    let mut anim_word = None;
    if let Some(o) = op_part {
        let words: Vec<&str> = o.split_whitespace().collect();
        if let Some(first) = words.first() {
            opacity = pct_or_unit(first).ok_or_else(|| bad(first))?;
        }
        if words.len() >= 3 && words[1] == "anim" {
            anim_word = Some(words[2]);
        }
    }
    let toks: Vec<&str> = body.split_whitespace().collect();
    let kind = *toks.first().ok_or(LineProblem::MissingValue("layer"))?;
    if !KINDS.contains(&kind) {
        return Err(bad(kind));
    }
    let n = toks.len();
    let (color, end) = if n >= 4 && toks[n - 2] == "/" && is_hex(toks[n - 1]) && is_hex(toks[n - 3]) {
        ((parse_hex(toks[n - 3]).unwrap_or(0xFFFF_FFFF), parse_hex(toks[n - 1]).unwrap_or(0xFFFF_FFFF)), n - 3)
    } else if n >= 2 && is_hex(toks[n - 1]) {
        let c = parse_hex(toks[n - 1]).unwrap_or(0xFFFF_FFFF);
        ((c, c), n - 1)
    } else {
        ((0xFFFF_FFFF, 0xFFFF_FFFF), n)
    };
    let mut layer = Layer { kind: kind.into(), color, opacity, ..Layer::default() };
    let params = &toks[1..end];
    let arg = |i: usize, what: &'static str| params.get(i).copied().ok_or(LineProblem::MissingValue(what));
    let mut anim = anim_word;
    let is_dots = kind == "dots";
    let mut i = 0;
    while i < params.len() {
        let step = match params[i] {
            "anim" => {
                anim = Some(arg(i + 1, "anim")?);
                2
            }
            "at" => {
                layer.x = Some(pct_or_unit(arg(i + 1, "x")?).ok_or_else(|| bad(params[i + 1]))?.clamp(-0.25, 1.25));
                layer.y = Some(pct_or_unit(arg(i + 2, "y")?).ok_or_else(|| bad(params[i + 2]))?.clamp(-0.25, 1.25));
                3
            }
            "size" => {
                layer.w = Some(pct_or_unit(arg(i + 1, "w")?).ok_or_else(|| bad(params[i + 1]))?.clamp(0.02, 1.2));
                layer.h = Some(pct_or_unit(arg(i + 2, "h")?).ok_or_else(|| bad(params[i + 2]))?.clamp(0.02, 1.2));
                3
            }
            "r" | "radius" => {
                let tok = arg(i + 1, "radius")?;
                if is_dots {
                    layer.dot_radius = Some(plain(tok, "pt").ok_or_else(|| bad(tok))?.clamp(0.3, 8.0));
                } else {
                    layer.radius = Some(pct_or_unit(tok).ok_or_else(|| bad(tok))?.clamp(0.01, 1.5));
                }
                2
            }
            "stroke" => {
                let tok = arg(i + 1, "stroke")?;
                layer.stroke = Some(plain(tok, "pt").ok_or_else(|| bad(tok))?.clamp(0.0, 6.0));
                2
            }
            "from" => {
                layer.x1 = Some(pct_or_unit(arg(i + 1, "x1")?).ok_or_else(|| bad(params[i + 1]))?);
                layer.y1 = Some(pct_or_unit(arg(i + 2, "y1")?).ok_or_else(|| bad(params[i + 2]))?);
                3
            }
            "to" => {
                layer.x2 = Some(pct_or_unit(arg(i + 1, "x2")?).ok_or_else(|| bad(params[i + 1]))?);
                layer.y2 = Some(pct_or_unit(arg(i + 2, "y2")?).ok_or_else(|| bad(params[i + 2]))?);
                3
            }
            "y" => {
                layer.y = Some(pct_or_unit(arg(i + 1, "y")?).ok_or_else(|| bad(params[i + 1]))?.clamp(-0.25, 1.25));
                2
            }
            "amp" | "amplitude" => {
                layer.amplitude = Some(pct_or_unit(arg(i + 1, "amp")?).ok_or_else(|| bad(params[i + 1]))?);
                2
            }
            "freq" | "frequency" => {
                layer.frequency = Some(plain(arg(i + 1, "freq")?, "x").ok_or_else(|| bad(params[i + 1]))?);
                2
            }
            "phase" => {
                layer.phase = Some(plain(arg(i + 1, "phase")?, "rad").ok_or_else(|| bad(params[i + 1]))?);
                2
            }
            "spacing" => {
                layer.spacing = Some(pct_or_unit(arg(i + 1, "spacing")?).ok_or_else(|| bad(params[i + 1]))?);
                2
            }
            "count" => {
                layer.count = Some(arg(i + 1, "count")?.parse().map_err(|_| bad(params[i + 1]))?);
                2
            }
            "seed" => {
                layer.seed = Some(arg(i + 1, "seed")?.parse().map_err(|_| bad(params[i + 1]))?);
                2
            }
            "speed" => {
                layer.speed = Some(plain(arg(i + 1, "speed")?, "x").ok_or_else(|| bad(params[i + 1]))?);
                2
            }
            "angle" => {
                layer.angle = Some(plain(arg(i + 1, "angle")?, "deg").ok_or_else(|| bad(params[i + 1]))?);
                2
            }
            "width" => {
                layer.width = Some(pct_or_unit(arg(i + 1, "width")?).ok_or_else(|| bad(params[i + 1]))?);
                2
            }
            "vertical" => {
                layer.vertical = Some(true);
                1
            }
            "horizontal" => {
                layer.vertical = Some(false);
                1
            }
            "metallic" => {
                layer.metallic = Some(true);
                1
            }
            "flat" => {
                layer.metallic = Some(false);
                1
            }
            _ => 1,
        };
        i += step;
    }
    layer.anim = match anim {
        None | Some("none") => LayerAnim::None,
        Some("breathe") => LayerAnim::Breathe,
        Some("drift") => LayerAnim::Drift,
        Some("pulse") => LayerAnim::Pulse,
        Some("keyReactive") => LayerAnim::KeyReactive,
        Some(other) => return Err(bad(other)),
    };
    layer.opacity = layer.opacity.clamp(0.0, 1.0);
    Ok(layer)
}

/// The layer's own travel speed (`wave` with `anim: drift`, `aurora`, `caustics`, `shimmer`, `bokeh`).
pub(crate) fn layer_travel_speed(l: &Layer) -> f32 {
    match l.kind.as_str() {
        "wave" => l.speed.unwrap_or(if l.anim == LayerAnim::Drift { 0.9 } else { 0.0 }),
        "aurora" | "caustics" => l.speed.unwrap_or(0.65),
        "shimmer" => l.speed.unwrap_or(0.7),
        "bokeh" => l.speed.unwrap_or(0.6),
        _ => 0.0,
    }
}

/// Whether `layer` emits a version-3 `ANIM_AMBIENT` (kind 7 `scroll` or bind 6 `tapPulse`).
pub(crate) fn layer_uses_v3(l: &Layer) -> bool {
    l.anim == LayerAnim::KeyReactive || layer_travel_speed(l) != 0.0
}

pub(crate) fn layers_use_v3(layers: &[Layer]) -> bool {
    layers.iter().any(layer_uses_v3)
}

pub(crate) fn layers_animate(layers: &[Layer]) -> bool {
    layers.iter().any(|l| l.anim != LayerAnim::None || layer_travel_speed(l) != 0.0)
}

impl ThemeModel {
    /// One `layers { … }` line into the model (at most 16 layers).
    pub(crate) fn apply_layer_line(&mut self, line: &str, _later: &mut Vec<&'static str>) -> Result<(), LineProblem> {
        let layer = parse_layer(line)?;
        if self.layers.len() >= MAX_LAYERS {
            return Err(LineProblem::UnknownValue(format!("more than {MAX_LAYERS} layers")));
        }
        self.layers.push(layer);
        Ok(())
    }
}

/// Maximum `ANIM_AMBIENT` cycle frequency (Hz) kept strictly inside the C8 flicker gate (≤ 3 Hz).
const MAX_LAYER_HZ: f32 = 2.5;

/// iOS paints each layer into its own retained picture; here each is a few ops, in scopes when it moves:
/// an outer scope for `anim` (`breathe`/`pulse`/`drift`/`keyReactive`), and an inner v3 `scroll` scope for
/// layers with their own travel speed (`wave`/`aurora`/`caustics`/`shimmer`/`bokeh`).
/// `effects { keyLight: barStrike }` with a `repeatBars` layer to strike: each vertical rod lifts by its distance from
/// the newest key (`near`, a version-3 kind). `v2_snapshot` themes keep the rods at rest.
pub(crate) fn bar_strike(tm: &ThemeModel) -> bool {
    tm.key_light == 4 && !tm.v2_snapshot && tm.layers.iter().any(|l| l.kind == "repeatBars" && l.vertical.unwrap_or(true))
}

pub(crate) fn emit_layers(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState) {
    if tm.layers.is_empty() {
        return;
    }
    // A field that must not show where keys go down, and Reduce Motion, keep the rods still.
    let strike = bar_strike(tm) && !layout.sensitive && !layout.reduce_motion;
    let (w, h) = (layout.view_w, layout.view_h);
    for layer in &tm.layers {
        if layout.reduce_motion {
            draw_layer(enc, layer, layout, false, false);
            continue;
        }
        let spd = layer_travel_speed(layer);
        // `wave` with `anim: drift` and no explicit `speed` uses travelling scroll rather than whole-layer drift.
        let use_outer = match layer.anim {
            LayerAnim::None => false,
            LayerAnim::Drift if layer.kind == "wave" && layer.speed.is_none() => false,
            _ => true,
        };
        let scoped = use_outer && enc.push();
        match layer.anim {
            // `0.65 + 0.35 sin(2.1 t)`: alpha between 0.3 and 1.0, 3 s a turn (~0.33 Hz).
            LayerAnim::Breathe if scoped => {
                enc.anim_ambient(3, 0, [w * 0.5, h * 0.5, 0.7, 2.8, 0.0, 0.0]);
            }
            // `0.55 + 0.45 (0.5 + 0.5 sin(4.2 t))` (~0.67 Hz).
            LayerAnim::Pulse if scoped => {
                enc.anim_ambient(3, 0, [w * 0.5, h * 0.5, 1.4, 1.8, 0.0, 0.0]);
            }
            // `(0.04 w sin(0.7 t), 0.03 h cos(0.55 t))` against the ambient `drift` of `(8 a sin(0.9 t), 5 a cos(0.7 t))`.
            LayerAnim::Drift if scoped => {
                enc.anim_ambient(2, 0, [w * 0.5, h * 0.5, 0.78, w * 0.04 / 8.0, 0.0, 0.0]);
            }
            // `keyReactive`: v3 `pulse` bound to `tapPulse` (bind 6, 0 Hz steady). At rest `t = π/3` (`cos 3t = -1`)
            // dims `peak` to `rest`; on a hit `t = 0` (`cos 0 = 1`) brings it up to `peak`.
            LayerAnim::KeyReactive if scoped => {
                let peak = (layer.opacity * 1.13).min(MAX_OPACITY);
                let rest = (layer.opacity * 0.78).min(MAX_OPACITY);
                let amp = if peak > 1e-4 { (1.0 - rest / peak) / 0.25 } else { 0.0 };
                enc.anim_ambient(3, 6, [w * 0.5, h * 0.5, 0.0, amp, core::f32::consts::FRAC_PI_3, -core::f32::consts::FRAC_PI_3]);
            }
            _ => {}
        }
        let travel_scoped = spd != 0.0 && enc.push();
        if travel_scoped {
            emit_travel_ambient(enc, layer, w, h, spd);
        }
        draw_layer(enc, layer, layout, travel_scoped, strike);
        if travel_scoped {
            enc.pop();
        }
        if scoped {
            enc.pop();
        }
    }
}

fn emit_travel_ambient(enc: &mut Encoder, l: &Layer, w: f32, h: f32, spd: f32) {
    let tau = core::f32::consts::TAU;
    match l.kind.as_str() {
        "wave" | "aurora" => {
            let freq = l.frequency.unwrap_or(if l.kind == "wave" { 2.0 } else { 1.4 });
            let freq_abs = freq.abs().max(0.5);
            let period_x = w / freq_abs;
            let dir = if (spd >= 0.0) == (freq >= 0.0) { -1.0f32 } else { 1.0f32 };
            let cycle_hz = (spd.abs() / tau).clamp(0.0, MAX_LAYER_HZ);
            let phase = (REST_T * cycle_hz).rem_euclid(1.0);
            enc.anim_ambient(7, 0, [dir * period_x, 0.0, cycle_hz, 1.0, phase, 0.0]);
        }
        "shimmer" => {
            let travel = 1.6 * (w + h);
            let cycle_hz = (spd.abs() * 0.35 / 1.6).clamp(0.0, MAX_LAYER_HZ);
            let phase = (REST_T * spd.abs() * 0.35 / 1.6).rem_euclid(1.0);
            let dx = if spd >= 0.0 { travel } else { -travel };
            enc.anim_ambient(7, 0, [dx, 0.0, cycle_hz, 1.0, phase, 0.0]);
        }
        "caustics" => {
            let sp = (l.spacing.unwrap_or(0.22) * w).max(34.0);
            let tile_w = (w / sp).ceil().max(2.0) * sp;
            let dir = if spd >= 0.0 { -1.0f32 } else { 1.0f32 };
            let cycle_hz = (spd.abs() * 0.12).clamp(0.0, MAX_LAYER_HZ);
            enc.anim_ambient(7, 0, [dir * tile_w, 0.0, cycle_hz, 1.0, 0.0, 0.0]);
        }
        "bokeh" => {
            let dir = if spd >= 0.0 { -1.0f32 } else { 1.0f32 };
            let cycle_hz = (spd.abs() * 0.10).clamp(0.0, MAX_LAYER_HZ);
            enc.anim_ambient(7, 0, [dir * w, 0.0, cycle_hz, 1.0, 0.0, 0.0]);
        }
        _ => {}
    }
}

fn draw_layer(enc: &mut Encoder, l: &Layer, layout: &LayoutState, moving: bool, strike: bool) {
    let (w, h) = (layout.view_w, layout.view_h);
    let min_dim = w.min(h);
    let mut op = l.opacity.min(MAX_OPACITY);
    if l.anim == LayerAnim::KeyReactive {
        op = if layout.reduce_motion { (op * 0.78).min(MAX_OPACITY) } else { (op * 1.13).min(MAX_OPACITY) };
    }
    let base = if layout.dark { l.color.1 } else { l.color.0 };
    let color = scale_alpha(base, op);
    let clear = with_alpha(base, 0.0);
    let solid = FillOpts::default();
    let outline = |sw: Option<f32>| FillOpts { outline_width: sw.filter(|&s| s > 0.0), ..FillOpts::default() };
    match l.kind.as_str() {
        "radialGlow" => {
            let (cx, cy) = (l.x.unwrap_or(0.5) * w, l.y.unwrap_or(0.5) * h);
            let r = l.radius.unwrap_or(0.4) * w.max(h);
            let stops = [GradStop { color, t: 0.0 }, GradStop { color: clear, t: 1.0 }];
            enc.grad_radial(cx - r, cy - r, 2.0 * r, 2.0 * r, 0.0, (cx, cy), (r, r), ShapeKind::Rect, &stops);
        }
        "circle" => {
            let (cx, cy) = (l.x.unwrap_or(0.5) * w, l.y.unwrap_or(0.5) * h);
            enc.circle(cx, cy, l.radius.unwrap_or(0.1) * min_dim, color, outline(l.stroke));
        }
        "roundedRect" => {
            let (x, y) = (l.x.unwrap_or(0.0) * w, l.y.unwrap_or(0.0) * h);
            enc.rrect(x, y, l.w.unwrap_or(0.5) * w, l.h.unwrap_or(0.5) * h, l.radius.unwrap_or(0.04) * min_dim, color, outline(l.stroke));
        }
        "line" => {
            enc.line(l.x1.unwrap_or(0.0) * w, l.y1.unwrap_or(0.5) * h, l.x2.unwrap_or(1.0) * w, l.y2.unwrap_or(0.5) * h, l.stroke.unwrap_or(1.0).max(0.25), color);
        }
        "wave" => {
            let (base_y, amp) = (l.y.unwrap_or(0.75) * h, l.amplitude.unwrap_or(0.05) * h);
            let (freq, phase) = (l.frequency.unwrap_or(2.0), l.phase.unwrap_or(0.0));
            let (x_start, x_end, steps) = if moving {
                let spd = layer_travel_speed(l);
                let period_x = w / freq.abs().max(0.5);
                let dir = if (spd >= 0.0) == (freq >= 0.0) { -1.0f32 } else { 1.0f32 };
                let (xs, xe) = if dir < 0.0 { (0.0, w + period_x) } else { (-period_x, w) };
                (xs, xe, ((xe - xs) / w * 40.0).ceil().max(40.0) as usize)
            } else {
                (0.0, w, 40)
            };
            let mut verbs = vec![PATH_VERB_MOVE];
            let mut pts = vec![(x_start, h)];
            for i in 0..=steps {
                let x = x_start + i as f32 * (x_end - x_start) / steps as f32;
                verbs.push(PATH_VERB_LINE);
                pts.push((x, base_y + amp * ((x / w) * freq * core::f32::consts::TAU + phase).sin()));
            }
            verbs.extend([PATH_VERB_LINE, PATH_VERB_CLOSE]);
            pts.push((x_end, h));
            enc.path_ex(color, PathExOpts::default(), &verbs, &pts);
        }
        "dots" => {
            let sp = (l.spacing.unwrap_or(0.06) * w).max(8.0);
            let dr = l.dot_radius.unwrap_or(1.5);
            let mut y = sp * 0.5;
            while y < h {
                let mut x = sp * 0.5;
                while x < w {
                    enc.circle(x, y, dr, color, solid);
                    x += sp;
                }
                y += sp;
            }
        }
        "grid" => {
            let sp = (l.spacing.unwrap_or(0.08) * w).max(10.0);
            let sw = l.stroke.unwrap_or(0.75).max(0.25);
            let mut x = sp;
            while x < w {
                enc.line(x, 0.0, x, h, sw, color);
                x += sp;
            }
            let mut y = sp;
            while y < h {
                enc.line(0.0, y, w, y, sw, color);
                y += sp;
            }
        }
        "starfield" => {
            let n = l.count.unwrap_or(24).clamp(4, 80);
            let mut rng = u64::from(l.seed.unwrap_or(42)) ^ 0x9E37_79B9_7F4A_7C15;
            let mut next = || {
                rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                rng
            };
            for _ in 0..n {
                let sx = ((next() >> 33) & 0xFFFF) as f32 / 65535.0 * w;
                let sy = ((next() >> 33) & 0xFFFF) as f32 / 65535.0 * h;
                let sr = 1.0 + ((next() >> 33) & 0xFF) as f32 / 255.0 * 1.8;
                enc.circle(sx, sy, sr, color, solid);
            }
        }
        "aurora" => {
            let (base_y, amp) = (l.y.unwrap_or(0.34) * h, l.amplitude.unwrap_or(0.10) * h);
            let freq = l.frequency.unwrap_or(1.4);
            let spd = layer_travel_speed(l);
            let (x_start, x_end, theta, steps) = if moving {
                let period_x = w / freq.abs().max(0.5);
                let dir = if (spd >= 0.0) == (freq >= 0.0) { -1.0f32 } else { 1.0f32 };
                let (xs, xe) = if dir < 0.0 { (0.0, w + period_x) } else { (-period_x, w) };
                (xs, xe, 0.0, ((xe - xs) / w * 32.0).ceil().max(32.0) as usize)
            } else {
                (0.0, w, REST_T * spd, 32)
            };
            let peak = scale_alpha(base, op * 0.42);
            let clear_c = with_alpha(base, 0.0);
            for band in 0..3 {
                let shift = band as f32 * 1.35;
                let thick = h * (0.34 - band as f32 * 0.05);
                let y_at = |x: f32| base_y + amp * ((x / w) * freq * core::f32::consts::TAU + theta + shift).sin();
                // The band's colour runs clear -> colour -> clear across its thickness: two halves, each a
                // two-stop gradient over its own polygon.
                for (upper, (from, to)) in [(true, (clear_c, peak)), (false, (peak, clear_c))] {
                    let (lo, hi) = if upper { (-0.5, 0.0) } else { (0.0, 0.5) };
                    let mut verbs = vec![PATH_VERB_MOVE];
                    let mut pts = vec![(x_start, y_at(x_start) + lo * thick)];
                    for i in 1..=steps {
                        let x = x_start + i as f32 * (x_end - x_start) / steps as f32;
                        verbs.push(PATH_VERB_LINE);
                        pts.push((x, y_at(x) + lo * thick));
                    }
                    for i in (0..=steps).rev() {
                        let x = x_start + i as f32 * (x_end - x_start) / steps as f32;
                        verbs.push(PATH_VERB_LINE);
                        pts.push((x, y_at(x) + hi * thick));
                    }
                    verbs.push(PATH_VERB_CLOSE);
                    let opts = PathExOpts { grad_to: Some((to, core::f32::consts::FRAC_PI_2)), ..PathExOpts::default() };
                    enc.path_ex(from, opts, &verbs, &pts);
                }
            }
        }
        "caustics" => {
            let sp = (l.spacing.unwrap_or(0.22) * w).max(34.0);
            let spd = l.speed.unwrap_or(0.65);
            let rows = (h / sp) as i32 + 2;
            let (cols, tile_w, dir) = if moving {
                let c = (w / sp).ceil().max(2.0) as i32;
                (c, c as f32 * sp, if spd >= 0.0 { -1.0f32 } else { 1.0f32 })
            } else {
                ((w / sp) as i32 + 2, 0.0, 0.0)
            };
            let offsets: &[f32] = if moving { &[0.0, -dir * tile_w] } else { &[0.0] };
            for &x_off in offsets {
                for r in 0..rows {
                    for c in 0..cols {
                        let phase = (r * 7 + c * 13) as f32 * 0.72 + REST_T * spd * 0.9;
                        let cx = (c as f32 + 0.38 * phase.sin()) * sp + x_off;
                        let cy = (r as f32 + 0.34 * (phase * 0.82).cos()) * sp;
                        let rad = sp * (0.72 + 0.20 * (phase * 1.1).sin());
                        let stops = [
                            GradStop { color: scale_alpha(base, op * 0.55), t: 0.0 },
                            GradStop { color: scale_alpha(base, op * 0.16), t: 0.5 },
                            GradStop { color: clear, t: 1.0 },
                        ];
                        enc.grad_radial(cx - rad, cy - rad * 0.72, 2.0 * rad, 1.44 * rad, 0.0, (cx, cy), (rad, rad * 0.72), ShapeKind::Rect, &stops);
                    }
                }
            }
        }
        "shimmer" => {
            let spd = l.speed.unwrap_or(0.7);
            let band = l.width.unwrap_or(0.18) * w;
            let dx = l.angle.unwrap_or(30.0).to_radians().cos() * h * 0.6;
            let draw_band = |enc: &mut Encoder, pos: f32| {
                // Two halves of the sheared band, clear -> colour left to right and back.
                let (x0, x1, x2) = (pos - band * 0.5, pos, pos + band * 0.5);
                let halves = [
                    ([(x0, 0.0), (x1, 0.0), (x1 - dx, h), (x0 - dx, h)], clear, color),
                    ([(x1, 0.0), (x2, 0.0), (x2 - dx, h), (x1 - dx, h)], color, clear),
                ];
                for (quad, from, to) in halves {
                    enc.poly(&quad, from, FillOpts { grad_to: Some((to, 0.0)), ..solid });
                }
            };
            if moving {
                let travel = 1.6 * (w + h);
                let (pos0, scroll_dx) = if spd >= 0.0 { (-0.3 * (w + h), travel) } else { (1.3 * (w + h), -travel) };
                draw_band(enc, pos0);
                draw_band(enc, pos0 - scroll_dx);
            } else {
                let pos = ((REST_T * spd * 0.35) % 1.6 - 0.3) * (w + h);
                draw_band(enc, pos);
            }
        }
        "bokeh" => {
            let n = l.count.unwrap_or(12).clamp(4, 32);
            let spd = l.speed.unwrap_or(0.6);
            let mut rng = u64::from(l.seed.unwrap_or(17)) ^ 0xA076_1D64_78BD_642F;
            let mut next = || {
                rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                rng
            };
            let dir = if spd >= 0.0 { -1.0f32 } else { 1.0f32 };
            let offsets: &[f32] = if moving { &[0.0, -dir * w] } else { &[0.0] };
            for i in 0..n {
                let bx = ((next() >> 33) & 0xFFFF) as f32 / 65535.0 * w;
                let by = ((next() >> 33) & 0xFFFF) as f32 / 65535.0 * h;
                let br = 8.0 + ((next() >> 33) & 0xFF) as f32 / 255.0 * 18.0;
                let (ox, oy) = ((REST_T * spd + i as f32 * 1.3).sin() * 10.0, (REST_T * spd * 0.8 + i as f32 * 1.9).cos() * 7.0);
                for &x_off in offsets {
                    let (cx, cy) = (bx + ox + x_off, by + oy);
                    let stops = [
                        GradStop { color, t: 0.0 },
                        GradStop { color: scale_alpha(base, op * 0.15), t: 0.5 },
                        GradStop { color: clear, t: 1.0 },
                    ];
                    enc.grad_radial(cx - br, cy - br, 2.0 * br, 2.0 * br, 0.0, (cx, cy), (br, br), ShapeKind::Rect, &stops);
                }
            }
        }
        "scanlines" => {
            let sp = (l.spacing.unwrap_or(0.03) * h).max(3.0);
            let sw = l.stroke.unwrap_or(1.0).max(0.25);
            let mut y = 1.0;
            while y < h {
                enc.line(0.0, y, w, y, sw, color);
                y += sp;
            }
        }
        "repeatBars" => draw_repeat_bars(enc, l, w, h, op, base, strike),
        _ => {}
    }
}

/// iOS `drawRepeatBars` at rest (no bar strike): metallic bars with grooves and eyelets, or flat bars.
fn draw_repeat_bars(enc: &mut Encoder, l: &Layer, w: f32, h: f32, op: f32, base: u32, strike: bool) {
    let n = l.count.unwrap_or(14).clamp(4, 24);
    let (rx, ry) = (l.x.unwrap_or(0.06) * w, l.y.unwrap_or(0.24) * h);
    let (rw, rh) = (l.w.unwrap_or(0.88) * w, l.h.unwrap_or(0.72) * h);
    let sw = l.stroke.unwrap_or(2.2).max(0.5);
    let vertical = l.vertical.unwrap_or(true);
    let metallic = l.metallic.unwrap_or(true);
    for i in 0..n {
        let frac = i as f32 / (n - 1) as f32;
        if !vertical {
            enc.rrect(rx, ry + frac * rh - sw * 0.5, rw, sw, sw * 0.5, scale_alpha(base, op), FillOpts::default());
            continue;
        }
        let bx = rx + frac * rw;
        // A rod near the newest key is kicked up: `near` shortens it toward its top by up to 18 % (1.0 -> 0.82, smoothed
        // over 200 ms, under the flicker gate's step), the eyelet at the top staying put.
        let kicked = strike && enc.push();
        if kicked {
            enc.anim_ambient(14, 0, [bx, ry, 1.0, 0.82, 200.0, 4.0]);
        }
        if !metallic {
            enc.rrect(bx - sw * 0.5, ry, sw, rh, sw * 0.5, scale_alpha(base, op), FillOpts::default());
            if kicked {
                enc.pop();
            }
            continue;
        }
        let groove = [
            GradStop { color: with_alpha(BLACK, 0.0), t: 0.0 },
            GradStop { color: with_alpha(BLACK, 0.55), t: 0.35 },
            GradStop { color: with_alpha(BLACK, 0.55), t: 0.65 },
            GradStop { color: with_alpha(BLACK, 0.0), t: 1.0 },
        ];
        enc.grad_linear(bx - sw * 1.05, ry, sw * 2.1, rh, sw, (bx, ry), (bx, ry + rh), ShapeKind::RRect, 0.0, &groove);
        let metal = [
            GradStop { color: with_alpha(BLACK, op * 0.8), t: 0.0 },
            GradStop { color: scale_alpha(base, (op * 0.85).min(0.9)), t: 0.33 },
            GradStop { color: with_alpha(WHITE, (op * 0.38).min(0.65)), t: 0.66 },
            GradStop { color: with_alpha(BLACK, op * 0.75), t: 1.0 },
        ];
        enc.grad_linear(bx - sw * 0.5, ry, sw, rh, sw * 0.5, (bx - sw * 0.5, ry + rh * 0.5), (bx + sw * 0.5, ry + rh * 0.5), ShapeKind::RRect, 0.0, &metal);
        let ring = sw * 1.15;
        enc.circle(bx, ry + 2.0 + ring, ring, with_alpha(BLACK, 0.75), FillOpts::default());
        enc.circle(bx, ry + 2.0 + ring, ring, with_alpha(WHITE, op * 0.55), FillOpts { outline_width: Some(0.9), ..FillOpts::default() });
        if kicked {
            enc.pop();
        }
    }
}

// --- circadian ---

/// `surface { circadian }`: a wash over the deck that follows the hour (iOS `UgcCircadianResolver`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Circadian {
    pub warmth: f32,
    pub dawn: u32,
    pub noon: u32,
    pub dusk: u32,
    pub night: u32,
}

impl Default for Circadian {
    fn default() -> Self {
        Self { warmth: 0.5, dawn: 0xFDE2_E4FF, noon: 0xE0F2_FEFF, dusk: 0xFED7_AAFF, night: 0x1E29_3BFF }
    }
}

fn mix_rgb(a: u32, b: u32, t: f32) -> u32 {
    let u = t.clamp(0.0, 1.0);
    let ch = |shift: u32| {
        let (x, y) = (((a >> shift) & 0xFF) as f32, ((b >> shift) & 0xFF) as f32);
        ((x + (y - x) * u).round().clamp(0.0, 255.0) as u32) << shift
    };
    ch(24) | ch(16) | ch(8) | 0xFF
}

impl Circadian {
    /// The wash colour, its opacity, and the `lightAngle` delta (degrees) at `hour` (0..24), iOS `resolve`.
    pub(crate) fn at(&self, hour: f32) -> (u32, f32, f32) {
        let h = hour.rem_euclid(24.0);
        let w = self.warmth.clamp(0.0, 1.0);
        let (tint, angle_delta) = if (5.0..9.5).contains(&h) {
            let t = (h - 5.0) / 4.5;
            (mix_rgb(self.dawn, self.noon, ((t - 0.5) * 2.0).max(0.0)), -28.0 * (1.0 - t))
        } else if (9.5..16.5).contains(&h) {
            let t = (h - 9.5) / 7.0;
            (mix_rgb(self.noon, self.dusk, ((t - 0.75) * 4.0).max(0.0)), (t - 0.5) * 18.0)
        } else if (16.5..20.5).contains(&h) {
            let t = (h - 16.5) / 4.0;
            (mix_rgb(self.dusk, self.night, ((t - 0.55) / 0.45).max(0.0)), 24.0 + t * 18.0)
        } else {
            let progress = if h >= 20.5 { (h - 20.5) / 8.5 } else { (h + 3.5) / 8.5 };
            (mix_rgb(self.night, self.dawn, ((progress - 0.78) / 0.22).max(0.0)), 42.0)
        };
        (tint, 0.06 + w * 0.16, angle_delta * w)
    }
}

impl ThemeModel {
    /// `circadian: [on | off] [warmth N] [dawn #C] [noon #C] [dusk #C] [night #C]` (`ugc_dsl.rs`).
    pub(crate) fn apply_circadian(&mut self, w: &mut Words<'_>) -> Result<(), LineProblem> {
        let first = w.peek().ok_or(LineProblem::MissingValue("circadian"))?;
        if matches!(first, "off" | "false" | "none") {
            w.next();
            self.circadian = None;
            return Ok(());
        }
        let mut c = Circadian::default();
        if matches!(first, "on" | "true") {
            w.next();
        }
        while let Some(word) = w.next() {
            let colour = |w: &mut Words<'_>| w.hex("circadian");
            match word {
                "warmth" | "shift" => c.warmth = pct_or_unit(w.value("warmth")?).ok_or_else(|| LineProblem::UnknownValue(word.into()))?.clamp(0.0, 1.0),
                "dawn" => c.dawn = colour(w)?,
                "noon" | "day" => c.noon = colour(w)?,
                "dusk" | "sunset" => c.dusk = colour(w)?,
                "night" | "midnight" => c.night = colour(w)?,
                other => return Err(LineProblem::UnknownValue(other.into())),
            }
        }
        self.circadian = Some(c);
        Ok(())
    }
}

/// The wash over the deck, under the material texture (iOS draws it between the layers and `UgcDeckMaterial`).
pub(crate) fn emit_circadian(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState, deck_r: f32, deck_shape: ShapeKind) {
    let Some(c) = &tm.circadian else { return };
    let (tint, wash, _) = c.at(layout.hour);
    let color = with_alpha(tint, wash);
    let stops = [GradStop { color, t: 0.0 }, GradStop { color, t: 1.0 }];
    enc.grad_linear(0.0, 0.0, layout.view_w, layout.view_h, deck_r, (0.0, 0.0), (0.0, layout.view_h), deck_shape, 0.0, &stops);
}

#[cfg(test)]
mod circadian_tests {
    use super::*;

    #[test]
    fn the_wash_follows_the_hour_like_ios() {
        let c = Circadian::default();
        // 07:15 is t = 0.5 of dawn: no mix yet; 08:45 is t = 0.83: a third of the way to noon.
        assert_eq!(c.at(7.25).0, c.dawn);
        assert_eq!(c.at(12.0).0, c.noon);
        assert_eq!(c.at(3.0).0, c.night, "small hours");
        let (_, wash, _) = c.at(12.0);
        assert!((wash - 0.14).abs() < 1e-6);
        assert_eq!(c.at(30.0).0, c.at(6.0).0, "hours wrap");
        let dusk = c.at(19.0).0;
        assert_ne!(dusk, c.dusk);
        assert_ne!(dusk, c.night);
        // lightAngleDelta follows iOS UgcCircadianResolver (scaled by warmth = 0.5).
        assert!((c.at(5.0).2 - (-14.0)).abs() < 1e-5);
        assert!(c.at(13.0).2.abs() < 1e-5);
        assert!((c.at(18.5).2 - 16.5).abs() < 1e-5);
        assert!((c.at(2.0).2 - 21.0).abs() < 1e-5);
        let cool = Circadian { warmth: 0.0, ..c };
        assert_eq!(cool.at(2.0).2, 0.0);
    }

    #[test]
    fn circadian_shifts_keycap_light_angle() {
        let src = "@meow 8.0 for keyboard.theme
surface { circadian: on warmth 100% }
palette light {
  deck: #102040
  keys: #F3F6FA text #1B2733
}
keycap {
  sculpt: depth 4 skirt #333333 light 315
}
";
        let mut layout = LayoutState { view_w: 402.0, view_h: 297.0, hour: 5.0, ..LayoutState::default() };
        layout.keys.push(crate::builder::KeyMetric {
            id: "a".into(),
            label: "A".into(),
            hint: String::new(),
            pinyin_hint: String::new(),
            x: 10.0,
            y: 100.0,
            w: 34.0,
            h: 43.0,
            corner_radius: 8.5,
            row: 0,
            col: 0,
            role: crate::builder::KeyRole::Character,
            icon_id: 0,
            has_menu_dot: false,
            dimmed: false,
            label_pt: 0.0,
        });
        let at_dawn = crate::builder::build_keyboard(crate::builder::ThemeSource::Meow { source: src, params: &meowpuut_script::ParamOverrides::default() }, &layout).expect("builds");
        layout.hour = 2.0;
        let at_night = crate::builder::build_keyboard(crate::builder::ThemeSource::Meow { source: src, params: &meowpuut_script::ParamOverrides::default() }, &layout).expect("builds");
        assert_ne!(at_dawn, at_night, "lightAngleDelta must shift keycap skirt_dx");
    }

    #[test]
    fn a_circadian_line_sets_or_clears_it() {
        let mut m = ThemeModel::default();
        let line = |m: &mut ThemeModel, s: &str| m.apply_circadian(&mut Words::new(s));
        line(&mut m, " on warmth 80% dawn #FFEEDD night #101820").expect("parses");
        let c = m.circadian.expect("set");
        assert_eq!((c.warmth, c.dawn, c.night, c.noon), (0.8, 0xFFEE_DDFF, 0x1018_20FF, Circadian::default().noon));
        line(&mut m, " off").expect("parses");
        assert!(m.circadian.is_none());
        assert!(line(&mut m, " on sunrise #FFFFFF").is_err());
    }

    #[test]
    fn it_draws_one_wash_and_nothing_when_off() {
        let layout = LayoutState { view_w: 402.0, view_h: 297.0, hour: 12.0, ..LayoutState::default() };
        let mut tm = ThemeModel::default();
        let mut e = Encoder::new(402.0, 297.0, BudgetCfg::KEYBOARD_THEME);
        emit_circadian(&mut e, &tm, &layout, 0.0, ShapeKind::Rect);
        assert_eq!(e.op_count(), 0);
        tm.circadian = Some(Circadian::default());
        emit_circadian(&mut e, &tm, &layout, 0.0, ShapeKind::Rect);
        assert_eq!(e.op_count(), 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layer_line_reads_like_the_legacy_grammar() {
        let l = parse_layer("radialGlow at 50% 30% r 42% #E0A030 / #FFD27A @ 28% anim breathe").expect("parses");
        assert_eq!((l.kind.as_str(), l.x, l.y, l.radius), ("radialGlow", Some(0.5), Some(0.3), Some(0.42)));
        assert_eq!(l.color, (0xE0A0_30FF, 0xFFD2_7AFF));
        assert_eq!((l.opacity, l.anim), (0.28, LayerAnim::Breathe));
        let d = parse_layer("dots spacing 8% r 2 #FFFFFF @ 12%").expect("parses");
        assert_eq!((d.spacing, d.dot_radius, d.radius), (Some(0.08), Some(2.0), None));
        let b = parse_layer("repeatBars at 6% 24% size 88% 72% count 10 stroke 2.2 vertical metallic #C9A96E @ 40%").expect("parses");
        assert_eq!((b.count, b.vertical, b.metallic), (Some(10), Some(true), Some(true)));
        assert!(parse_layer("mountains #FFFFFF").is_err(), "not one of the 14 kinds");
        assert!(parse_layer("circle at 50% #FFFFFF anim sway").is_err());
        assert!(parse_layer("circle at 50%").is_err(), "at wants two numbers");
    }

    fn enc() -> Encoder {
        Encoder::new(402.0, 297.0, BudgetCfg::KEYBOARD_THEME)
    }

    /// Every kind draws something valid, alone and in the three motion scopes.
    #[test]
    fn every_kind_draws_and_the_list_validates() {
        let lines = [
            "radialGlow at 50% 30% r 40% #E0A030 @ 30%",
            "circle at 20% 70% r 12% stroke 2 #FFFFFF @ 20%",
            "roundedRect at 10% 10% size 40% 20% r 3% #FFFFFF @ 15%",
            "line from 0% 20% to 100% 80% stroke 1.5 #FFFFFF @ 25%",
            "wave y 75% amp 5% freq 2 #3E6B68 @ 30%",
            "dots spacing 6% r 1.5 #FFFFFF @ 10%",
            "grid spacing 8% stroke 0.75 #FFFFFF @ 8%",
            "starfield count 30 seed 7 #FFFFFF @ 40%",
            "aurora y 34% amp 10% freq 1.4 #5EEAD4 @ 40%",
            "caustics spacing 22% #7DD3FC @ 25%",
            "shimmer width 18% angle 30 #FFFFFF @ 20%",
            "bokeh count 12 seed 3 #FDE68A @ 30%",
            "scanlines spacing 3% stroke 1 #000000 @ 12%",
            "repeatBars count 10 #C9A96E @ 40%",
        ];
        for (i, line) in lines.iter().enumerate() {
            for anim in ["", " anim breathe", " anim pulse", " anim drift", " anim keyReactive"] {
                let mut tm = ThemeModel::default();
                let mut later = Vec::new();
                tm.apply_layer_line(&format!("{line}{anim}"), &mut later).unwrap_or_else(|e| panic!("{line}: {e:?}"));
                assert!(later.is_empty(), "{line}{anim}: unexpected undrawn {later:?}");
                for (dark, reduce_motion) in [(false, false), (true, false), (false, true)] {
                    let layout = LayoutState { view_w: 402.0, view_h: 297.0, dark, reduce_motion, ..LayoutState::default() };
                    let mut e = enc();
                    emit_layers(&mut e, &tm, &layout);
                    assert!(e.op_count() >= 1, "layer {i} `{line}`{anim} drew nothing");
                    let bytes = e.finish();
                    meowpuut_script::drawlist::validate_with_max_version(&bytes, 1 << 20, u16::MAX, VERSION_V3)
                        .unwrap_or_else(|e| panic!("{line}{anim}: {e:?}"));
                }
            }
        }
    }

    #[test]
    fn travelling_and_key_reactive_layers_emit_v3_ambients() {
        let mut tm = ThemeModel::default();
        let mut later = Vec::new();
        for l in [
            "aurora y 34% amp 10% freq 1.4 speed 1.2 #5EEAD4 @ 40%",
            "caustics spacing 22% speed -0.8 #7DD3FC @ 25%",
            "shimmer width 18% angle 30 speed 20.0 #FFFFFF @ 20%",
            "bokeh count 8 seed 3 speed 0.6 #FDE68A @ 30%",
            "wave y 75% amp 5% freq 2 #3E6B68 @ 30% anim drift",
            "circle at 50% 50% r 10% #FFFFFF @ 40% anim keyReactive",
        ] {
            tm.apply_layer_line(l, &mut later).expect("parses");
        }
        assert!(later.is_empty());
        assert!(layers_use_v3(&tm.layers));
        let layout = LayoutState { view_w: 402.0, view_h: 297.0, ..LayoutState::default() };
        let mut e = enc();
        emit_layers(&mut e, &tm, &layout);
        let bytes = e.finish();
        assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), VERSION_V3);
        let (_, ops) = meowpuut_script::drawlist::OpIter::new_checked(&bytes, 1 << 20, u16::MAX).expect("valid v3");
        let mut kinds = Vec::new();
        for op in ops {
            if op.opcode == meowpuut_script::drawlist::OP_ANIM_AMBIENT {
                let speed = f32::from_le_bytes([op.payload[12], op.payload[13], op.payload[14], op.payload[15]]);
                assert!(speed <= MAX_LAYER_HZ + 1e-6, "speed {speed} exceeds flicker gate");
                kinds.push((op.payload[0], op.payload[1]));
            }
        }
        assert!(kinds.contains(&(3, 6)), "missing keyReactive tapPulse ambient: {kinds:?}");
        assert_eq!(kinds.iter().filter(|&&(k, _)| k == 7).count(), 5, "expected 5 scroll ambients: {kinds:?}");
    }

    #[test]
    fn bar_strike_kicks_each_rod_by_its_distance_from_the_newest_key_and_rests_when_sensitive() {
        let tm = ThemeModel { key_light: 4, layers: vec![parse_layer("repeatBars count 10 vertical metallic #C9A96E @ 40%").expect("parses")], ..ThemeModel::default() };
        assert!(bar_strike(&tm));
        let near = |tm: &ThemeModel, layout: &LayoutState| {
            let mut e = enc();
            emit_layers(&mut e, tm, layout);
            let bytes = e.finish();
            let (hdr, kinds) = (validate_with_max_version(&bytes, 1 << 20, u16::MAX, VERSION_V3).expect("valid"), crate::builder::gates::list_ambients(&bytes));
            (hdr.version, kinds.iter().filter(|a| a.kind == 14).count())
        };
        let layout = LayoutState { view_w: 402.0, view_h: 297.0, ..LayoutState::default() };
        assert_eq!(near(&tm, &layout), (VERSION_V3, 10), "a `near` per rod");
        assert_eq!(near(&tm, &LayoutState { sensitive: true, ..layout.clone() }).1, 0, "sensitive: at rest");
        assert_eq!(near(&tm, &LayoutState { reduce_motion: true, ..layout.clone() }).1, 0, "reduce motion: at rest");
        let flat = ThemeModel { key_light: 0, ..tm.clone() };
        assert!(!bar_strike(&flat) && near(&flat, &layout).1 == 0);
        let horizontal = ThemeModel { layers: vec![parse_layer("repeatBars count 10 horizontal #C9A96E @ 40%").expect("parses")], ..tm.clone() };
        assert!(!bar_strike(&horizontal), "horizontal rods are not kicked");
        let mut e = enc();
        emit_layers(&mut e, &tm, &layout);
        crate::builder::gates::flicker(&model::Ops::default(), &[&e.finish()]).expect("the gate lets the kicks through");
    }

    #[test]
    fn the_starfield_is_the_ios_lcg() {
        let tm = ThemeModel { layers: vec![parse_layer("starfield count 4 seed 42 #FFFFFF @ 40%").expect("parses")], ..ThemeModel::default() };
        let layout = LayoutState { view_w: 100.0, view_h: 100.0, ..LayoutState::default() };
        let mut e = Encoder::new(100.0, 100.0, BudgetCfg::KEYBOARD_THEME);
        emit_layers(&mut e, &tm, &layout);
        let bytes = e.finish();
        let first = f32::from_le_bytes(bytes[HEADER_LEN + 4..HEADER_LEN + 8].try_into().expect("4 bytes"));
        let mut rng = 42u64 ^ 0x9E37_79B9_7F4A_7C15;
        rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let expect = ((rng >> 33) & 0xFFFF) as f32 / 65535.0 * 100.0;
        assert!((first - expect).abs() < 1e-3, "{first} vs {expect}");
    }

    #[test]
    fn more_than_sixteen_layers_is_refused() {
        let mut tm = ThemeModel::default();
        for _ in 0..16 {
            tm.apply_layer_line("circle at 50% 50% #FFFFFF @ 10%", &mut Vec::new()).expect("room");
        }
        assert!(tm.apply_layer_line("circle at 50% 50% #FFFFFF @ 10%", &mut Vec::new()).is_err());
    }
}

#[cfg(test)]
mod through_the_build {
    use crate::builder::{build_keyboard, LayoutState, ThemeSource};
    use meowpuut_script::ParamOverrides;

    const SRC: &str = "@meow 8.0 for keyboard.theme
palette light {
  deck: #102040
  keys: #F3F6FA text #1B2733
  accent: #E0A030
}
layers {
  radialGlow at 50% 30% r 40% #E0A030 @ 30% anim breathe
  starfield count 20 seed 9 #FFFFFF @ 40%
  aurora y 30% amp 8% #5EEAD4 @ 40% anim drift
}
";

    fn build(src: &str) -> Vec<u8> {
        let layout = LayoutState { view_w: 402.0, view_h: 297.0, ..LayoutState::default() };
        build_keyboard(ThemeSource::Meow { source: src, params: &ParamOverrides::default() }, &layout).expect("builds")
    }

    #[test]
    fn layers_in_the_source_reach_the_draw_list() {
        let with = build(SRC);
        let without = build(&SRC.replace("layers {", "undrawnx {").split("undrawnx").next().expect("head").to_string());
        assert!(with.len() > without.len() + 200, "{} vs {}", with.len(), without.len());
        meowpuut_script::drawlist::validate_with_max_version(&with, 1 << 20, u16::MAX, meowpuut_script::drawlist::VERSION_V3).expect("valid");
        // The motion scopes are there: breathe, aurora drift, and aurora's own scroll.
        let mut at = meowpuut_script::drawlist::HEADER_LEN;
        let mut ambient = 0;
        while at < with.len() {
            ambient += usize::from(with[at] == meowpuut_script::drawlist::OP_ANIM_AMBIENT);
            at += usize::from(u16::from_le_bytes([with[at + 2], with[at + 3]]));
        }
        assert_eq!(ambient, 3);
    }

    #[test]
    fn v3_layers_zero_legacy_particles_in_full_build() {
        let src = "@meow 8.0 for keyboard.theme
palette light {
  deck: #102040
  keys: #F3F6FA text #1B2733
  accent: #E0A030
}
effects {
  particles: petal density 0.8
}
layers {
  aurora y 30% amp 8% #5EEAD4 @ 40%
  circle at 50% 50% r 10% #FFFFFF @ 40% anim keyReactive
}
";
        let mut layout = LayoutState { view_w: 402.0, view_h: 297.0, ..LayoutState::default() };
        layout.keys.push(crate::builder::KeyMetric {
            id: "a".into(),
            label: "A".into(),
            hint: String::new(),
            pinyin_hint: String::new(),
            x: 10.0,
            y: 100.0,
            w: 34.0,
            h: 43.0,
            corner_radius: 8.5,
            row: 0,
            col: 0,
            role: crate::builder::KeyRole::Character,
            icon_id: 0,
            has_menu_dot: false,
            dimmed: false,
            label_pt: 0.0,
        });
        let built = build_keyboard(ThemeSource::Meow { source: src, params: &ParamOverrides::default() }, &layout).expect("builds");
        meowpuut_script::drawlist::validate_with_max_version(&built, 1 << 20, u16::MAX, meowpuut_script::drawlist::VERSION_V3).expect("v3 valid with zeroed particle bits");
    }

    #[test]
    fn a_bad_layer_line_names_its_line() {
        let bad = SRC.replace("starfield count 20 seed 9", "mountains count 20");
        let layout = LayoutState { view_w: 402.0, view_h: 297.0, ..LayoutState::default() };
        let err = build_keyboard(ThemeSource::Meow { source: &bad, params: &ParamOverrides::default() }, &layout).expect_err("an unknown kind");
        assert!(format!("{err:?}").contains("mountains"), "{err:?}");
    }
}
