//! The compile-time gates of plan C8, run by the main app's compile and never in the keyboard: flicker (at most
//! three flashes a second, LANGUAGE.md §16.4a) and legibility under every env pick. They read the theme model, so a
//! timeline or ambient a later package fills is judged the same way.

use meowpuut_script::Code;

use super::model::*;
use super::*;

/// Why a gate refused the theme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gate {
    pub code: Code,
    pub why: String,
    /// The line of the source that wrote what was refused, when the compile can tell (a refused shader's `fn`).
    pub line: Option<u32>,
}

/// Most flashes (a rise and a fall of luminance or alpha) in any one second.
pub const MAX_FLASHES_PER_S: f32 = 3.0;
/// WCAG contrast of a legend on its fill, under every env pick (the same 4.5:1 the import normalizer asks for).
pub const MIN_CONTRAST: f64 = 4.5;

/// Sample spacing of a timeline's signal, in ms; every key time (and just either side of it) is sampled too.
const SAMPLE_MS: f32 = 4.0;
/// A change of at least this much of the full range, then the opposite one, is a flash (WCAG 2.3.1: 10 % of the
/// relative luminance); applied to what is on screen where the signal is a colour or an alpha, see [`Signal`].
pub(crate) const FLASH_STEP: f32 = 0.1;
/// A moving or growing layer counts when it travels at least this far (pt).
const MOVE_STEP_PT: f32 = 32.0;
/// The tap intervals a tap-triggered play is judged at: 10 taps a second down to 1, in steps fine enough that no play
/// can be flat at all of them (a 25 ms step is under the shortest feature a timeline key can hold for a visible change).
const RETRIGGER_MIN_MS: f32 = 100.0;
const RETRIGGER_MAX_MS: f32 = 1000.0;
const RETRIGGER_STEP_MS: f32 = 25.0;

fn srgb_to_linear(s: f32) -> f32 {
    if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
}

/// The most the alpha-and-colour ambients a theme can run flash in one second, from `t = clock * speed + phase +
/// signal * react` (MDL1.md §6). `Err` when the rate cannot be bounded (a phase swept by a typing signal): a safety
/// gate that cannot prove a rate refuses.
fn ambient_flashes(a: &Ambient) -> Result<f32, String> {
    let (speed, amplitude, react) = (a.params[2].abs(), a.params[3].abs(), a.params[5]);
    // 14 near: a level that jumps from `lo` to `hi` at every tap (`params[2]` = lo, `[3]` = hi, `[4]` = smoothing ms). The
    // host's first-order smoothing passes a 3 Hz flash train (the gate's limit) at 1 / sqrt(1 + (2π·3·τ)²), so the swing
    // that is left must stay under a flash step. 13 dial turns a shape and changes no colour or alpha: nothing to flash.
    if a.kind == 14 {
        let tau_s = a.params[4].max(0.0) / 1000.0;
        let left = (a.params[3] - a.params[2]).abs() / (1.0 + (3.0 * std::f32::consts::TAU * tau_s).powi(2)).sqrt();
        return if left >= FLASH_STEP { Err("a `near` ambient jumps at every tap; raise its smoothing or lower its swing".into()) } else { Ok(0.0) };
    }
    if amplitude == 0.0 {
        return Ok(0.0);
    }
    let tau = std::f32::consts::TAU;
    match a.kind {
        // pulse: alpha cos(3t); hue: sin(t) reaches +A·π and −A·π, a luminance cycle per revolution of hue, 2A of
        // them per sine cycle (at least 2 once the shift is visible); flicker: a new value 4 times per unit of t;
        // squash: sin(3t) on the scale.
        3 | 8 | 9 | 11 if a.bind != 0 && react != 0.0 => Err(format!("ambient kind {} is driven by a typing signal through `react`; its rate cannot be bounded", a.kind)),
        3 => Ok(if 0.5 * amplitude < FLASH_STEP { 0.0 } else { 3.0 * speed / tau }),
        9 => Ok(if amplitude < 0.15 { 0.0 } else { speed / tau * 2.0 * amplitude.max(1.0) }),
        8 => Ok(if 1.2 * amplitude < FLASH_STEP { 0.0 } else { 4.0 * speed }),
        11 => Ok(if 0.24 * amplitude < FLASH_STEP { 0.0 } else { 3.0 * speed / tau }),
        // level: a scale that follows a signal. Every signal falls back to its start with a tap (idle age to 0), so the
        // layer drops by up to min(1, amplitude) at the typing rate: refused from a 10 % drop on, for any bind.
        10 if a.bind != 0 && amplitude.min(1.0) >= FLASH_STEP => Err("a `level` ambient follows a signal that a tap resets; its jumps cannot be bounded".into()),
        _ => Ok(0.0),
    }
}

fn luminance(c: u32) -> f32 {
    let lin = |v: u32| {
        let s = v as f32 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c >> 24) + 0.7152 * lin((c >> 16) & 0xFF) + 0.0722 * lin((c >> 8) & 0xFF)
}

/// WCAG 2 contrast ratio of two `0xRRGGBBAA` colours (alpha ignored: a legend sits on an opaque plate).
#[must_use]
pub fn contrast_ratio(a: u32, b: u32) -> f64 {
    let (la, lb) = (f64::from(luminance(a)), f64::from(luminance(b)));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Flashes in the busiest second of a sampled signal. A flash is a change of at least `step` in one direction and then
/// one of at least `step` back, measured from the last extremum (so a ramp built of small steps and tiny reversals
/// still counts, and an overshooting easing is judged on the curve it draws). Two transitions are one flash.
fn busiest_second(ts: &[f32], values: &[f32], step: f32) -> f32 {
    busiest_second_dark(ts, values, step, None)
}

/// [`busiest_second`] on a relative-luminance series: a change counts only when the darker side is below `dark_limit`
/// (WCAG 2.3.1: a pair of changes both above 0.80 is not a general flash).
pub(crate) fn busiest_second_dark(ts: &[f32], values: &[f32], step: f32, dark_limit: Option<f32>) -> f32 {
    let qualifies = |a: f32, b: f32| dark_limit.is_none_or(|d| a.min(b) < d);
    let mut transitions: Vec<f32> = Vec::new();
    let (mut extremum, mut dir) = (values.first().copied().unwrap_or(0.0), 0i8);
    for (&t, &v) in ts.iter().zip(values) {
        match dir {
            0 => {
                if (v - extremum).abs() >= step && qualifies(extremum, v) {
                    dir = if v > extremum { 1 } else { -1 };
                    transitions.push(t);
                    extremum = v;
                }
            }
            1 => {
                if v > extremum {
                    extremum = v;
                } else if extremum - v >= step && qualifies(extremum, v) {
                    dir = -1;
                    transitions.push(t);
                    extremum = v;
                }
            }
            _ => {
                if v < extremum {
                    extremum = v;
                } else if v - extremum >= step && qualifies(extremum, v) {
                    dir = 1;
                    transitions.push(t);
                    extremum = v;
                }
            }
        }
    }
    let mut best = 0usize;
    for (i, &t0) in transitions.iter().enumerate() {
        best = best.max(transitions[i..].iter().take_while(|&&t| t - t0 < 1000.0).count());
    }
    best as f32 / 2.0
}

/// How often the value changes at all in the busiest second, for a flipbook (`imageFrame`): each change is half a flash.
fn busiest_changes(ts: &[f32], values: &[f32]) -> f32 {
    let changes: Vec<f32> = ts.windows(2).zip(values.windows(2)).filter(|(_, v)| v[0].round() != v[1].round()).map(|(t, _)| t[1]).collect();
    let mut best = 0usize;
    for (i, &t0) in changes.iter().enumerate() {
        best = best.max(changes[i..].iter().take_while(|&&t| t - t0 < 1000.0).count());
    }
    best as f32 / 2.0
}

/// The time grid a timeline is judged on: a live one is laid out over a whole second plus a period (and at least
/// two periods), the seam at each wrap included; a once one over its horizon.
fn grid(t: &Timeline, keys: &[f32]) -> (Vec<f32>, f32) {
    // One rule, the emitter's (`emit/fx.rs`): a timeline is live exactly when its trigger is 0, and then its span is the
    // period (the encoder clamps it to 16..60000 ms); `Timeline.mode` is not read, so a pair that disagrees cannot
    // slip past the gate by being judged as the other kind.
    let live = t.trigger == 0;
    // The encoder's clamps (`encode/scene.rs timeline_at`), a non-finite span included: it writes 1000 ms for those.
    let live_period = if t.period_ms.is_finite() { t.period_ms.clamp(16.0, 60_000.0) } else { 1000.0 };
    let once_span = if t.horizon_ms.is_finite() { t.horizon_ms.clamp(1.0, 10_000.0) } else { 1000.0 };
    let (span, period) = if live { (live_period.mul_add(2.0, 0.0).max(1000.0 + live_period).min(120_000.0), live_period) } else { (once_span, 0.0) };
    let dt = SAMPLE_MS.max(span / 30_000.0);
    let mut ts: Vec<f32> = (0..=((span / dt) as usize)).map(|i| i as f32 * dt).collect();
    let copies = if live { (span / period).ceil() as usize + 1 } else { 1 };
    for c in 0..copies {
        let base = c as f32 * period;
        for &k in keys.iter().chain(std::iter::once(&0.0)).chain(std::iter::once(&period)) {
            for off in [-0.01, 0.0, 0.01] {
                let x = base + k + off;
                if (0.0..=span).contains(&x) {
                    ts.push(x);
                }
            }
        }
    }
    ts.sort_by(f32::total_cmp);
    ts.dedup();
    (ts, period)
}

fn lerp_colour(a: u32, b: u32, u: f32) -> [f32; 4] {
    let ch = |c: u32, sh: u32| ((c >> sh) & 0xFF) as f32 / 255.0;
    [24, 16, 8, 0].map(|sh| ch(a, sh) + (ch(b, sh) - ch(a, sh)) * u)
}

/// The value of a track at `x` ms: the keys' segments eased as the renderer does, held before the first and after the
/// last. Channels 0..=5 and 8 are numbers; 6 (tint) is the colour as `[r, g, b, a]`.
fn at(track: &Track, x: f32) -> [f32; 4] {
    // The encoder's own clamps of what a key holds, so the gate judges what is written (a non-finite value is 0, or 1
    // for alpha).
    let clean: Vec<TimelineKey> = track
        .keys
        .iter()
        .map(|k| {
            let f = f32::from_bits(k.value);
            let t = f32::from_bits(k.t_ms_bits);
            let value = match track.channel {
                0..=4 => if f.is_finite() { f.clamp(-1.0e4, 1.0e4) } else { 0.0 }.to_bits(),
                5 => if f.is_finite() { f.clamp(0.0, 1.0) } else { 1.0 }.to_bits(),
                6 => k.value,
                _ => k.value,
            };
            TimelineKey { t_ms_bits: if t.is_finite() { t } else { 0.0 }.to_bits(), value, easing: k.easing }
        })
        .collect();
    let keys = &clean;
    let time = |k: &TimelineKey| f32::from_bits(k.t_ms_bits);
    let val = |k: &TimelineKey| if track.channel == 6 { lerp_colour(k.value, k.value, 0.0) } else { [f32::from_bits(k.value), 0.0, 0.0, 0.0] };
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else { return [0.0; 4] };
    if x <= time(first) {
        return val(first);
    }
    if x >= time(last) {
        return val(last);
    }
    let i = keys.windows(2).position(|w| x >= time(&w[0]) && x < time(&w[1])).unwrap_or(0);
    let (k0, k1) = (&keys[i], &keys[i + 1]);
    let span = time(k1) - time(k0);
    let raw = if span > 0.0 { (x - time(k0)) / span } else { 1.0 };
    // `6 hold`: the segment keeps its start value until the next key.
    let u = if k0.easing == 6 { 0.0 } else { crate::ref_scene::ease(k0.easing, raw) };
    if track.channel == 6 {
        lerp_colour(k0.value, k1.value, u)
    } else {
        let (a, b) = (f32::from_bits(k0.value), f32::from_bits(k1.value));
        [a + (b - a) * u, 0.0, 0.0, 0.0]
    }
}

/// A `once` timeline on a typing trigger (any key, letter, space, return, delete, pick, react) restarts with every tap.
/// It is judged played through once over its whole horizon, and restarted at every tap interval from
/// [`RETRIGGER_MIN_MS`] to [`RETRIGGER_MAX_MS`] (cut short, the jump back to its first key included), and the worst
/// counts: a play built to be flat at one interval flashes at the next. Appear and mode changes happen too rarely to
/// count as restarts.
fn track_flashes(t: &Timeline, track: &Track) -> f32 {
    let mut worst = track_flashes_of(t, track);
    if matches!(t.trigger, 2..=7 | 10) {
        let mut interval = RETRIGGER_MIN_MS;
        while interval <= RETRIGGER_MAX_MS {
            let restarted = Timeline { trigger: 0, mode: 1, period_ms: interval, ..t.clone() };
            worst = worst.max(track_flashes_of(&restarted, track));
            interval += RETRIGGER_STEP_MS;
        }
    }
    worst
}

/// Flashes a timeline track makes in its busiest second. Judged on what the viewer sees where that is known and on
/// the worst case where it is not: an alpha on both its own value and its sRGB-blended luminance (white over black);
/// a tint (`mix_srgb(fill, tint, a)`) over a black and a white fill, in luminance and in each colour channel (so a
/// colour-only flash counts); scales as alpha; a move of a layer by [`MOVE_STEP_PT`]; an image flipbook by its frame
/// changes.
fn track_flashes_of(t: &Timeline, track: &Track) -> f32 {
    let key_times: Vec<f32> = track.keys.iter().map(|k| f32::from_bits(k.t_ms_bits)).collect();
    let (ts, period) = grid(t, &key_times);
    let samples: Vec<[f32; 4]> = ts.iter().map(|&x| at(track, if period > 0.0 { x.rem_euclid(period) } else { x })).collect();
    let series = |f: &dyn Fn(&[f32; 4]) -> f32| -> Vec<f32> { samples.iter().map(f).collect() };
    match track.channel {
        // Alpha over every backdrop it can meet: its own value, light content over dark (linear(a)) and dark content
        // over light (linear(1 - a)); a small alpha of black on white is a bigger luminance step than it looks.
        5 => busiest_second(&ts, &series(&|v| v[0]), FLASH_STEP)
            .max(busiest_second(&ts, &series(&|v| srgb_to_linear(v[0].clamp(0.0, 1.0))), FLASH_STEP))
            .max(busiest_second(&ts, &series(&|v| srgb_to_linear(1.0 - v[0].clamp(0.0, 1.0))), FLASH_STEP)),
        3 | 4 => busiest_second(&ts, &series(&|v| v[0].clamp(0.0, 2.0)), FLASH_STEP),
        0 | 1 | 2 => busiest_second(&ts, &series(&|v| v[0]), if track.channel == 2 { 0.5 } else { MOVE_STEP_PT }),
        8 => busiest_changes(&ts, &series(&|v| v[0])),
        6 => {
            let mut worst = 0.0f32;
            for fill in [0.0f32, 1.0] {
                // mix_srgb(fill, tint.rgb, tint.a), per channel; luminance from the linear values.
                let mixed = |v: &[f32; 4], c: usize| fill + (v[c] - fill) * v[3];
                worst = worst.max(busiest_second(&ts, &series(&|v| 0.2126 * srgb_to_linear(mixed(v, 0)) + 0.7152 * srgb_to_linear(mixed(v, 1)) + 0.0722 * srgb_to_linear(mixed(v, 2))), FLASH_STEP));
                for c in 0..3 {
                    worst = worst.max(busiest_second(&ts, &series(&|v| mixed(v, c)), FLASH_STEP));
                }
            }
            worst
        }
        // catPose (7) is a pose index, not light.
        _ => 0.0,
    }
}

/// `ANIM_AMBIENT` ops of a drawn list (a view's `draw.ambient`) as the model's [`Ambient`]s: `kind`, `bind`, and the
/// six `f32` parameters (pivot x/y, speed, amplitude, phase, reactivity).
pub(crate) fn list_ambients(list: &[u8]) -> Vec<Ambient> {
    use meowpuut_script::drawlist::{BudgetCfg, OpIter, OP_ANIM_AMBIENT};
    let cfg = BudgetCfg::KEYBOARD_THEME;
    let Ok((_, ops)) = OpIter::new_checked_max(list, cfg.max_bytes * 8, u16::MAX, 4) else { return Vec::new() };
    ops.filter(|op| op.opcode == OP_ANIM_AMBIENT && op.payload.len() >= 28)
        .map(|op| {
            let f = |i: usize| f32::from_le_bytes([op.payload[4 + 4 * i], op.payload[5 + 4 * i], op.payload[6 + 4 * i], op.payload[7 + 4 * i]]);
            Ambient { target: 0, kind: op.payload[0], bind: op.payload[1], params: [f(0), f(1), f(2), f(3), f(4), f(5)] }
        })
        .collect()
}

/// The flash meter could not do its work: refused, with its reason (a budget overrun is E-BUD, the rest E-FLK).
pub(crate) fn meter_error(e: &super::flash::MeterError) -> Gate {
    use super::flash::MeterError;
    let code = match e {
        MeterError::Budget => Code::EBud001,
        MeterError::Cancelled => Code::EBud002,
        MeterError::Shader(_) => Code::EFlk002,
        _ => Code::EFlk001,
    };
    Gate { code, why: e.to_string(), line: None }
}

/// What the meter found of one list: over three general or red flashes a second is refused, with where and how.
pub(crate) fn verdict(v: &super::flash::Verdict, where_: &str) -> Result<(), Gate> {
    let rate = v.report.worst();
    if rate > MAX_FLASHES_PER_S {
        let kind = if v.report.red_per_s > v.report.general_per_s { "red flashes" } else { "flashes" };
        return Err(Gate {
            code: Code::EFlk001,
            why: format!("the keyboard {where_} makes over {:.0} {kind} a second over at least {:.0} % of its picture {} (at most {MAX_FLASHES_PER_S})", rate.floor(), super::flash::AREA_SHARE * 100.0, v.when),
            line: None,
        });
    }
    Ok(())
}

/// What a timeline's trigger is called to the author.
fn trigger_name(trigger: u8) -> String {
    match trigger {
        0 => "a looping animation".into(),
        1 => "the appear animation".into(),
        2 => "an effect on every key".into(),
        3 => "an effect on every letter".into(),
        4 => "the Space key's effect (`triggers: space …`)".into(),
        5 => "the Return key's effect (`triggers: return …`)".into(),
        6 => "the Delete key's effect".into(),
        7 => "an effect on every picked candidate".into(),
        8 => "the mode-change animation".into(),
        n => format!("an animation on trigger {n}"),
    }
}

/// Flicker: what one variant of the theme (its model's ambients and timelines, and everything the drawn `lists` carry:
/// a view's `draw.ambient`, and the `TIMELINE`s and `EMITTER`s the emitters themselves write into the deck and the
/// overlay) flashes in a second, summed (stacked sources over one area add), is at most [`MAX_FLASHES_PER_S`]. A
/// source whose rate cannot be bounded is refused; the message names the sources, worst first.
pub(crate) fn flicker(ops: &Ops, lists: &[&[u8]]) -> Result<(), Gate> {
    let refuse = |why: String| Gate { code: Code::EFlk001, why, line: None };
    // A list the gate cannot read is a list it cannot vouch for.
    let cfg = meowpuut_script::drawlist::BudgetCfg::KEYBOARD_THEME;
    if lists.iter().any(|l| !l.is_empty() && meowpuut_script::drawlist::validate_with_max_version(l, cfg.max_bytes * 8, u16::MAX, 4).is_err()) {
        return Err(refuse("a drawn list of the theme could not be read to check it for flashing".into()));
    }
    let from_lists: Vec<Ambient> = lists.iter().flat_map(|l| list_ambients(l)).collect();
    let mut sources: Vec<(String, f32)> = Vec::new();
    for a in ops.ambients.iter().chain(&from_lists) {
        sources.push((format!("ambient kind {}", a.kind), ambient_flashes(a).map_err(refuse)?));
    }
    for t in &ops.timelines {
        // The tracks of one timeline move one layer together: its busiest track is its flash; timelines add.
        let rate = t.tracks.iter().map(|track| track_flashes(t, track)).fold(0.0f32, f32::max);
        sources.push((trigger_name(t.trigger), rate));
    }
    let total: f32 = sources.iter().map(|s| s.1).sum();
    if total > MAX_FLASHES_PER_S {
        sources.sort_by(|a, b| b.1.total_cmp(&a.1));
        let worst: Vec<String> = sources.iter().filter(|s| s.1 > 0.0).take(3).map(|(n, r)| format!("{n} {r:.1}")).collect();
        return Err(refuse(format!(
            "the theme flashes {total:.1} times a second at the worst typing pace (1 to 10 keys a second; at most {MAX_FLASHES_PER_S}): {}",
            worst.join(", ")
        )));
    }
    Ok(())
}

/// Palette groups (indexes into `PALETTE_GROUPS`).
const BAR: u8 = 1;
const PILL: u8 = 2;
const KEYS: u8 = 3;
const ACCENT: u8 = 4;

/// A legend and the fill it sits on, with the groups they come from (equal when both lie in one group).
struct Pair {
    what: &'static str,
    fg_group: u8,
    bg_group: u8,
    colours: fn(&TonePalette) -> (u32, u32),
}

/// What the keyboard draws a legend on: keys text on the character, utility and space keys; the bar's ink on its
/// bar; the pill's text on the pill; and the return key's legend, which is the pill's text on the accent.
const PAIRS: [Pair; 10] = [
    Pair { what: "keys text on keys", fg_group: KEYS, bg_group: KEYS, colours: |p| (p.key_text, p.key_char) },
    Pair { what: "keys text on util", fg_group: KEYS, bg_group: KEYS, colours: |p| (p.key_text, p.key_util) },
    Pair { what: "keys text on keys bottom", fg_group: KEYS, bg_group: KEYS, colours: |p| (p.key_text, p.key_char_bot) },
    Pair { what: "keys text on util bottom", fg_group: KEYS, bg_group: KEYS, colours: |p| (p.key_text, p.key_util_bot) },
    Pair { what: "keys text on space", fg_group: KEYS, bg_group: KEYS, colours: |p| (p.key_text, p.key_space.unwrap_or(p.key_char)) },
    Pair { what: "bar ink on bar", fg_group: BAR, bg_group: BAR, colours: |p| (p.ink, p.bar_bg) },
    Pair { what: "pill text on pill top", fg_group: PILL, bg_group: PILL, colours: |p| (p.pill_text, p.pill_top) },
    Pair { what: "pill text on pill bottom", fg_group: PILL, bg_group: PILL, colours: |p| (p.pill_text, p.pill_bot) },
    Pair { what: "return legend (pill text) on accent", fg_group: PILL, bg_group: ACCENT, colours: |p| (p.pill_text, p.accent) },
    Pair { what: "return legend (pill text) on accent bottom", fg_group: PILL, bg_group: ACCENT, colours: |p| (p.pill_text, p.accent_bot) },
];

/// Legibility under env. A pair inside one group depends on one axis, so each pick is a corner. A pair across two
/// groups (the return key: the pill's text on the accent) can have each group picked by a different axis, so every
/// combination of a pick on one side with a pick (or none) on the other, from different axes, is judged.
pub(crate) fn env_contrast(m: &ThemeModel) -> Result<(), Gate> {
    for (tone, base, of) in [("light", &m.light, true), ("dark", &m.dark, false)] {
        for pair in &PAIRS {
            let touching = |g: u8| std::iter::once(None).chain(m.env_picks.iter().filter(move |p| p.groups.contains(&g)).map(Some)).collect::<Vec<_>>();
            let (fgs, bgs) = (touching(pair.fg_group), if pair.bg_group == pair.fg_group { vec![None] } else { touching(pair.bg_group) });
            for fg in &fgs {
                for bg in &bgs {
                    if fg.is_none() && bg.is_none() {
                        continue;
                    }
                    // Two values of one axis never hold at once; the same pick on both sides holds together.
                    if let (Some(a), Some(b)) = (fg, bg) {
                        if a.axis == b.axis && a.value != b.value {
                            continue;
                        }
                    }
                    let mut worn = base.clone();
                    for (pick, group) in [(fg, pair.fg_group), (bg, pair.bg_group)] {
                        if let Some(p) = pick {
                            worn.take_group(if of { &p.light } else { &p.dark }, group);
                        }
                    }
                    let (c_fg, c_bg) = (pair.colours)(&worn);
                    let ratio = contrast_ratio(c_fg, c_bg);
                    // A pick answers for what it makes worse: a pair the theme itself already leaves under the
                    // limit (judged by the import normalizer) is not the pick's doing while the pick keeps it there.
                    let (b_fg, b_bg) = (pair.colours)(base);
                    if ratio < MIN_CONTRAST && ratio < contrast_ratio(b_fg, b_bg) {
                        let by = |p: &Option<&EnvPick>| p.map_or(String::new(), |p| format!(" axis {} value {}", p.axis, p.value));
                        return Err(Gate {
                            code: Code::EEnv002,
                            why: format!("{} is {ratio:.2}:1 in the {tone} tone under env{}{} (at least {MIN_CONTRAST}:1)", pair.what, by(fg), by(bg)),
                            line: None,
                        });
                    }
                }
            }
        }
    }
    Ok(())
}

/// What the compile measured of one animated `motionBg` asset: one entry per frame, the frame's display time and the
/// mean relative luminance of the frame (0..1, from the decoded pixels at any reduced size).
#[derive(Clone, Debug, PartialEq)]
pub struct MotionMeasure {
    pub frames: Vec<MotionFrame>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionFrame {
    pub delay_ms: f32,
    pub luminance: f32,
}

impl MotionMeasure {
    /// The frames a second the asset really runs at, and its largest luminance step between two frames in a row
    /// (the loop's last-to-first step too): what the author's declared `fps` and `delta` are shown beside.
    pub fn rate_and_step(&self) -> (f32, f32) {
        let total: f32 = self.frames.iter().map(|f| f.delay_ms.max(1.0)).sum();
        let n = self.frames.len();
        let step = (0..n).map(|i| (self.frames[(i + 1) % n].luminance - self.frames[i].luminance).abs()).fold(0.0, f32::max);
        (if total > 0.0 { 1000.0 * n as f32 / total } else { 0.0 }, step)
    }

    /// The most flashes in any one second of the looped animation: a flash is a rise and a fall (or the reverse) of at
    /// least [`FLASH_STEP`] of the relative luminance (WCAG 2.3.1), so the count is the opposing big steps in a 1 s window
    /// halved. Steps smaller than the threshold between frames add up as one when they run the same way (a slow fade
    /// is not a flash train) and a small step back does not clear them; a delay under 1 ms counts as 1.
    pub fn max_flashes_per_s(&self) -> f32 {
        let n = self.frames.len();
        if n < 2 {
            return 0.0;
        }
        // Enough laps of the loop to fill a 1 s window twice over, so the wrap from the last frame to the first is seen;
        // then the one flash counter every signal goes through (changes measured from the last extremum, small
        // notches in a run do not clear it).
        let total: f32 = self.frames.iter().map(|f| f.delay_ms.max(1.0)).sum();
        let laps = (2000.0 / total).ceil() as usize + 1;
        let (mut ts, mut values) = (Vec::new(), Vec::new());
        let mut t = 0.0f32;
        for _ in 0..laps {
            for f in &self.frames {
                ts.push(t);
                values.push(f.luminance);
                t += f.delay_ms.max(1.0);
            }
        }
        busiest_second(&ts, &values, FLASH_STEP)
    }
}

/// `motionBg` is a `gif` or `webp` the host streams: its frames are not in the list. The flicker gate judges what the
/// compile **measured** of the asset's own frames (their delays and luminance), never what the author declared: a
/// theme shared by a stranger can declare anything. More than [`MAX_FLASHES_PER_S`] flashes in a second is refused; an
/// asset with nothing measured is refused too (a safety gate that cannot prove a rate refuses).
pub(crate) fn motion_bg(m: &ThemeModel, measured: Option<&MotionMeasure>) -> Result<(), Gate> {
    let Some(bg) = &m.motion_bg else { return Ok(()) };
    let Some(measured) = measured else {
        return Err(Gate {
            code: Code::EFlk001,
            why: "motionBg is an animation the compiler could not read frame by frame; it cannot show that it stays within 3 flashes a second".into(),
            line: None,
        });
    };
    let flashes = measured.max_flashes_per_s();
    if flashes > MAX_FLASHES_PER_S {
        let (fps, step) = measured.rate_and_step();
        return Err(Gate {
            code: Code::EFlk001,
            why: format!(
                "motionBg flashes {flashes} times a second (it runs at {fps:.1} frames a second with a luminance step of {:.0} %; the theme says {} fps, {} %): at most {MAX_FLASHES_PER_S}",
                step * 100.0,
                bg.fps.map_or("-".into(), |v| format!("{v}")),
                bg.delta.map_or("-".into(), |v| format!("{:.0}", v * 100.0)),
            ),
            line: None,
        });
    }
    Ok(())
}

/// The model's own gates, on the lists the theme draws as a whole in the one environment the compile baked.
pub(crate) fn check(m: &ThemeModel, lists: &[&[u8]]) -> Result<(), Gate> {
    flicker(&m.ops, lists)?;
    env_contrast(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flicker_ops(ops: &Ops) -> Result<(), Gate> {
        flicker(ops, &[])
    }

    fn ambient(kind: u8, speed: f32) -> Ops {
        Ops { ambients: vec![Ambient { target: 0, kind, bind: 0, params: [0.0, 0.0, speed, 1.0, 0.0, 0.0] }], ..Ops::default() }
    }

    fn alpha_timeline(mode: u8, period_ms: f32, keys: &[(f32, f32)]) -> Ops {
        let keys = keys.iter().map(|&(t, v)| TimelineKey { t_ms_bits: t.to_bits(), value: v.to_bits(), easing: 0 }).collect();
        Ops { timelines: vec![Timeline { target: 0, trigger: u8::from(mode == 0), mode, period_ms, horizon_ms: period_ms, tracks: vec![Track { channel: 5, keys }] }], ..Ops::default() }
    }

    #[test]
    fn a_flicker_ambient_is_held_to_three_changes_a_second() {
        // flicker draws a new value 4 times per unit of t: 0.75 is the fastest that stays within 3 a second.
        assert!(flicker_ops(&ambient(8, 0.75)).is_ok());
        let over = flicker_ops(&ambient(8, 1.0)).unwrap_err();
        assert_eq!(over.code, Code::EFlk001);
        // A pulse is one flash per cycle: cos(3t) at speed 6 is ~2.9 Hz, at speed 7 ~3.3 Hz.
        assert!(flicker_ops(&ambient(3, 6.0)).is_ok());
        assert_eq!(flicker_ops(&ambient(3, 7.0)).unwrap_err().code, Code::EFlk001);
        // Motion that does not change luminance is not a flash.
        assert!(flicker_ops(&ambient(4, 50.0)).is_ok());
    }

    #[test]
    fn a_timeline_cannot_flash_its_alpha_faster_than_three_times_a_second() {
        // 4 full cycles (1 → 0 → 1) in one second.
        let busy: Vec<(f32, f32)> = (0..=8).map(|i| (i as f32 * 125.0, if i % 2 == 0 { 1.0 } else { 0.0 })).collect();
        assert_eq!(flicker_ops(&alpha_timeline(0, 1000.0, &busy)).unwrap_err().code, Code::EFlk001);
        // 2 cycles in a second pass; so does a slow fade of 1.5 cycles over 4 s.
        let calm: Vec<(f32, f32)> = (0..=4).map(|i| (i as f32 * 250.0, if i % 2 == 0 { 1.0 } else { 0.0 })).collect();
        assert!(flicker_ops(&alpha_timeline(0, 1000.0, &calm)).is_ok());
        let slow = [(0.0, 1.0), (1000.0, 0.0), (2000.0, 1.0), (3000.0, 0.0), (4000.0, 1.0)];
        assert!(flicker_ops(&alpha_timeline(1, 4000.0, &slow)).is_ok());
        // A live timeline repeats: a flash across the seam counts. Peaks at the start and end of a 600 ms period
        // make 2 cycles per period in its second pass, 3.33 per second.
        let seam = [(0.0, 1.0), (150.0, 0.0), (300.0, 1.0), (450.0, 0.0), (600.0, 1.0)];
        assert_eq!(flicker_ops(&alpha_timeline(1, 600.0, &seam)).unwrap_err().code, Code::EFlk001);
    }

    fn live(period_ms: f32, keys: &[(f32, f32)]) -> Ops {
        alpha_timeline(1, period_ms, keys)
    }

    /// Wave shapes the first counter could not see: held values, the loop's jump, periods shorter than a second.
    #[test]
    fn hostile_timelines_are_all_refused() {
        // A 5 Hz square wave: every key is held (no direction change between two keys).
        let square: Vec<(f32, f32)> = (0..8).flat_map(|i| [(i as f32 * 100.0, (1 - i % 2) as f32), (i as f32 * 100.0 + 99.0, (1 - i % 2) as f32)]).collect();
        assert_eq!(flicker_ops(&live(800.0, &square)).unwrap_err().code, Code::EFlk001, "square");
        // A sawtooth: 1 → 0 over 100 ms, then the wrap back to 1, 10 times a second.
        assert_eq!(flicker_ops(&live(100.0, &[(0.0, 1.0), (100.0, 0.0)])).unwrap_err().code, Code::EFlk001, "sawtooth");
        // A 250 ms period: 4 flashes a second although a period holds one.
        assert_eq!(flicker_ops(&live(250.0, &[(0.0, 1.0), (125.0, 0.0), (250.0, 1.0)])).unwrap_err().code, Code::EFlk001, "250 ms");
        // A 100 ms period on and off.
        assert_eq!(flicker_ops(&live(100.0, &[(0.0, 1.0), (50.0, 0.0), (100.0, 1.0)])).unwrap_err().code, Code::EFlk001, "100 ms");
        // Pulse and flicker ambients far over the limit.
        assert_eq!(flicker_ops(&ambient(3, 60.0)).unwrap_err().code, Code::EFlk001, "pulse 60");
        assert_eq!(flicker_ops(&ambient(8, 100.0)).unwrap_err().code, Code::EFlk001, "flicker 100");
        // Slow and gentle things stay: a 2 s breath, a held plateau, a 3 Hz wave, a change under 10 %.
        assert!(flicker_ops(&live(2000.0, &[(0.0, 1.0), (1000.0, 0.4), (2000.0, 1.0)])).is_ok());
        assert!(flicker_ops(&live(5000.0, &[(0.0, 1.0), (2500.0, 1.0)])).is_ok());
        assert!(flicker_ops(&live(340.0, &[(0.0, 1.0), (170.0, 0.0), (340.0, 1.0)])).is_ok(), "just under 3 Hz");
        assert!(flicker_ops(&live(100.0, &[(0.0, 0.5), (50.0, 0.45), (100.0, 0.5)])).is_ok(), "5 % in the middle is not a flash");
    }

    fn track(mode: u8, period_ms: f32, channel: u8, keys: Vec<TimelineKey>) -> Ops {
        Ops { timelines: vec![Timeline { target: 0, trigger: u8::from(mode == 0), mode, period_ms, horizon_ms: period_ms, tracks: vec![Track { channel, keys }] }], ..Ops::default() }
    }

    fn num(t: f32, v: f32, easing: u8) -> TimelineKey {
        TimelineKey { t_ms_bits: t.to_bits(), value: v.to_bits(), easing }
    }

    fn colour(t: f32, rgba: u32) -> TimelineKey {
        TimelineKey { t_ms_bits: t.to_bits(), value: rgba, easing: 0 }
    }

    fn refused(ops: &Ops, why: &str) {
        assert_eq!(flicker_ops(ops).unwrap_err().code, Code::EFlk001, "{why}");
    }

    /// Third-batch review: the counter measures the signal the renderer draws, not the keys.
    #[test]
    fn the_signal_is_measured_as_drawn() {
        // An out-bounce dips 25 % of its segment and comes back: 340 ms period, ~6 flashes a second.
        refused(&track(1, 340.0, 5, vec![num(0.0, 0.0, 5), num(340.0, 1.0, 0)]), "bounce easing");
        // A ramp of +0.09 / -0.01 steps swings alpha 0 to 0.33 each 150 ms with no run of 10 %.
        let mut ramp = vec![num(0.0, 0.0, 0)];
        for i in 0..7 {
            let base = 0.09 * (i + 1) as f32 - 0.01 * i as f32;
            ramp.push(num(5.0 * (2 * i + 1) as f32, base, 0));
            ramp.push(num(5.0 * (2 * i + 2) as f32, base - 0.01, 0));
        }
        ramp.push(num(100.0, 0.0, 0));
        refused(&track(1, 150.0, 5, ramp), "micro-reversal ramp");
        // Alpha steps of 5 % are 10 % of luminance near white (sRGB blending): 0.905 / 0.955 at 10 Hz.
        refused(&track(1, 100.0, 5, vec![num(0.0, 0.905, 0), num(50.0, 0.955, 0), num(100.0, 0.905, 0)]), "small alpha at the top");
        // A flipbook flipping every 16 ms, and a layer scaled to nothing and back at 10 Hz.
        refused(&track(1, 32.0, 8, vec![num(0.0, 0.0, 6), num(16.0, 1.0, 6), num(32.0, 0.0, 6)]), "imageFrame");
        refused(&track(1, 100.0, 3, vec![num(0.0, 1.0, 0), num(50.0, 0.0, 0), num(100.0, 1.0, 0)]), "scale to zero");
        refused(&track(1, 100.0, 0, vec![num(0.0, 0.0, 0), num(50.0, 80.0, 0), num(100.0, 0.0, 0)]), "a layer shaken 80 pt");
    }

    /// A tint is mixed over the fill: no tint and a black tint are far apart, and colours flash at equal luminance.
    #[test]
    fn a_tint_is_judged_on_what_it_does_to_a_fill() {
        refused(&track(1, 100.0, 6, vec![colour(0.0, 0x000000FF), colour(50.0, 0x00000000), colour(100.0, 0x000000FF)]), "black tint on and off");
        refused(&track(1, 100.0, 6, vec![colour(0.0, 0xFF0000FF), colour(50.0, 0x00A000FF), colour(100.0, 0xFF0000FF)]), "red and green");
        assert!(flicker_ops(&track(1, 4000.0, 6, vec![colour(0.0, 0x000000FF), colour(2000.0, 0x00000000), colour(4000.0, 0x000000FF)])).is_ok(), "a slow tint is fine");
    }

    /// Ambients: a phase swept by a typing signal cannot be bounded; hue luminance cycles twice per sine; sources add.
    #[test]
    fn near_and_dial_are_judged() {
        let near = |lo: f32, hi: f32, smooth: f32| Ops { ambients: vec![Ambient { target: 0, kind: 14, bind: 0, params: [0.0, 0.0, lo, hi, smooth, 4.0] }], ..Ops::default() };
        let dial = Ops { ambients: vec![Ambient { target: 0, kind: 13, bind: 4, params: [0.0, 0.0, -3.7, 0.6, 0.0, 1.0] }], ..Ops::default() };
        assert!(flicker_ops(&dial).is_ok(), "a needle turns, it changes no luminance");
        assert_eq!(flicker_ops(&near(0.0, 1.0, 0.0)).unwrap_err().code, Code::EFlk001, "an unsmoothed full-height jump per tap");
        assert_eq!(flicker_ops(&near(1.0, 0.0, 0.0)).unwrap_err().code, Code::EFlk001, "hi < lo is the same swing");
        assert!(flicker_ops(&near(0.1, 0.15, 0.0)).is_ok(), "a swing under the step");
        // 0.5 swing, tau 200 ms: 0.5 / sqrt(1 + (2π·3·0.2)²) = 0.126 -> still over; tau 400 ms: 0.065 -> passes.
        assert!(flicker_ops(&near(0.0, 0.5, 200.0)).is_err());
        assert!(flicker_ops(&near(0.0, 0.5, 400.0)).is_ok());
    }

    #[test]
    fn ambients_are_bounded_or_refused() {
        let bound = |kind, bind, speed: f32, amp: f32, react: f32| Ops { ambients: vec![Ambient { target: 0, kind, bind, params: [0.0, 0.0, speed, amp, 0.0, react] }], ..Ops::default() };
        refused(&bound(3, 4, 0.0, 4.0, 10_000.0), "pulse driven by energy through react");
        refused(&bound(9, 0, 18.0, 1.0, 0.0), "hue at speed 18 is ~5.7 luminance cycles a second");
        refused(&bound(10, 6, 0.0, 1.0, 0.0), "level on tap pulse");
        refused(&bound(10, 5, 0.0, 1.0, 0.0), "level on idle age: a tap drops it to 0");
        assert!(flicker_ops(&bound(10, 5, 0.0, 0.05, 0.0)).is_ok(), "a swing under the step");
        assert!(flicker_ops(&bound(9, 0, 3.0, 1.0, 0.0)).is_ok(), "a slow hue turn");
        let two = Ops { ambients: vec![bound(3, 0, 6.0, 1.0, 0.0).ambients[0].clone(), bound(3, 0, 6.0, 1.0, 0.0).ambients[0].clone()], ..Ops::default() };
        refused(&two, "two pulses at 2.9 Hz stack to 5.7");
    }

    /// Fourth review: level on any signal, squash driven by react, dark-on-light alpha, tap-retriggered once plays.
    #[test]
    fn the_fourth_review_counterexamples_are_refused() {
        let amb = |kind, bind, speed: f32, amp: f32, react: f32| Ops { ambients: vec![Ambient { target: 0, kind, bind, params: [0.0, 0.0, speed, amp, 0.0, react] }], ..Ops::default() };
        refused(&amb(10, 5, 0.0, 1000.0, 0.0), "level on idleAge at a huge amplitude");
        refused(&amb(10, 6, 0.0, 0.12, 0.0), "level on tapPulse, 12 % steps");
        assert!(flicker_ops(&amb(10, 5, 0.0, 0.05, 0.0)).is_ok(), "a 5 % level swing is under the step");
        refused(&amb(11, 1, 0.0, 1.0, 100.0), "squash driven by tap count through react");
        // Black content over white at alpha 0.05 / 0.10: luminance 0.89 to 0.79, 10 Hz.
        refused(&track(1, 100.0, 5, vec![num(0.0, 0.05, 0), num(50.0, 0.10, 0), num(100.0, 0.05, 0)]), "dark over light");
        // A once fade-in on a key press restarts with every tap; the same on `appear` plays once.
        let once = |trigger| {
            let mut o = track(0, 60.0, 5, vec![num(0.0, 0.0, 0), num(60.0, 1.0, 0)]);
            o.timelines[0].trigger = trigger;
            o.timelines[0].horizon_ms = 60.0;
            o
        };
        refused(&once(2), "a tap-triggered play");
        // Batch 5: a play that is flat for 200 ms and then flips every 20 ms to 600 ms: the 166 ms restart never reaches
        // the flips, the single play must still be judged over its whole horizon.
        let late: Vec<TimelineKey> = std::iter::once(num(0.0, 0.0, 6)).chain((0..21).map(|i| num(200.0 + 20.0 * i as f32, (i % 2) as f32, 6))).collect();
        let mut late = track(0, 700.0, 5, late);
        late.timelines[0].horizon_ms = 700.0;
        late.timelines[0].trigger = 2;
        refused(&late, "late flips of a tap-triggered play");
        late.timelines[0].trigger = 1;
        refused(&late, "the same on appear");
        assert!(flicker_ops(&once(1)).is_ok(), "appear plays once");
    }

    /// Batch 6: `mode` and `trigger` disagree. The emitter reads the trigger (0 = live); so does the gate.
    #[test]
    fn mode_and_trigger_that_disagree_are_judged_as_the_emitter_plays_them() {
        let square = vec![num(0.0, 1.0, 0), num(50.0, 0.0, 0), num(100.0, 1.0, 0)];
        // A: mode says once over 1 ms, trigger 0 plays it live with a 100 ms period.
        let mut a = track(0, 100.0, 5, square.clone());
        a.timelines[0].trigger = 0;
        a.timelines[0].horizon_ms = 1.0;
        refused(&a, "mode once, trigger 0");
        // B: mode says live with no period, trigger 2 restarts a once play of 100 ms on every key.
        let mut b = track(1, 0.0, 5, square);
        b.timelines[0].trigger = 2;
        b.timelines[0].horizon_ms = 100.0;
        refused(&b, "mode live, trigger 2");
    }

    /// Batch 8: a non-finite span is 1000 ms in the encoder; the gate must read it the same way.
    #[test]
    fn a_non_finite_span_is_read_as_the_encoder_clamps_it() {
        // Alternating every 62.5 ms over a second: 8 flashes a second once the loop is the 1000 ms the encoder writes.
        let square: Vec<(f32, f32)> = (0..=16).map(|i| (i as f32 * 62.5, (i % 2) as f32)).collect();
        let keys = |ks: &[(f32, f32)]| ks.iter().map(|&(t, v)| num(t, v, 6)).collect::<Vec<_>>();
        let mut live = track(1, f32::NAN, 5, keys(&square));
        refused(&live, "live, NaN period");
        live.timelines[0].period_ms = f32::INFINITY;
        refused(&live, "live, infinite period");
        // A once play on `appear` with an infinite horizon (written as 1000 ms): flips every 20 ms for 600 ms.
        let late: Vec<(f32, f32)> = (0..30).map(|i| (i as f32 * 20.0, (i % 2) as f32)).collect();
        let mut once = track(0, 0.0, 5, keys(&late));
        once.timelines[0].trigger = 1;
        once.timelines[0].horizon_ms = f32::INFINITY;
        refused(&once, "once, infinite horizon");
        once.timelines[0].horizon_ms = f32::NAN;
        refused(&once, "once, NaN horizon");
    }

    /// Batch 9 (hits): a bloom flat for 200 ms looks quiet at one restart interval and flashes at ordinary typing speed.
    #[test]
    fn a_tap_play_is_judged_at_every_restart_interval() {
        let bloom = vec![num(0.0, 0.0, 0), num(200.0, 0.0, 0), num(400.0, 1.0, 0), num(900.0, 0.0, 0)];
        let mut ops = track(0, 900.0, 5, bloom);
        ops.timelines[0].trigger = 2;
        ops.timelines[0].horizon_ms = 900.0;
        refused(&ops, "keys every 250-400 ms cut the bloom at a visible alpha each time");
        ops.timelines[0].trigger = 1;
        assert!(flicker_ops(&ops).is_ok(), "played once on appear it is one rise and one fall");
    }

    /// Batch 9 (motionBg): a small step back does not clear the swing built so far.
    #[test]
    fn motion_bg_notches_do_not_hide_a_strobe() {
        let notched = frames(&[(20.0, 0.0), (20.0, 0.08), (20.0, 0.07), (20.0, 0.15), (20.0, 0.07), (20.0, 0.08)]);
        assert!(notched.max_flashes_per_s() > MAX_FLASHES_PER_S, "{}", notched.max_flashes_per_s());
    }

    #[test]
    fn a_dark_pair_is_not_a_flash() {
        // 0.85 <-> 0.97 changes by 12 %, but both sides are above the 0.80 line: not a general flash (WCAG 2.3.1).
        let ts: Vec<f32> = (0..40).map(|i| i as f32 * 20.0).collect();
        let bright: Vec<f32> = (0..40).map(|i| if i % 2 == 0 { 0.85 } else { 0.97 }).collect();
        assert_eq!(busiest_second_dark(&ts, &bright, FLASH_STEP, Some(0.8)), 0.0);
        assert!(busiest_second_dark(&ts, &bright, FLASH_STEP, None) > MAX_FLASHES_PER_S, "without the line it would count");
        let dim: Vec<f32> = (0..40).map(|i| if i % 2 == 0 { 0.5 } else { 0.7 }).collect();
        assert!(busiest_second_dark(&ts, &dim, FLASH_STEP, Some(0.8)) > MAX_FLASHES_PER_S);
    }

    #[test]
    fn contrast_is_wcag() {
        assert!((contrast_ratio(0x000000FF, 0xFFFFFFFF) - 21.0).abs() < 1e-6);
        assert!((contrast_ratio(0x777777FF, 0x777777FF) - 1.0).abs() < 1e-9);
        assert!(contrast_ratio(0x767676FF, 0xFFFFFFFF) > 4.5 && contrast_ratio(0x777777FF, 0xFFFFFFFF) < 4.6);
    }

    fn frames(steps: &[(f32, f32)]) -> MotionMeasure {
        MotionMeasure { frames: steps.iter().map(|&(delay_ms, luminance)| MotionFrame { delay_ms, luminance }).collect() }
    }

    fn with_bg(declared_fps: Option<f32>, declared_delta: Option<f32>) -> ThemeModel {
        use crate::builder::chassis_assets::MotionBg;
        ThemeModel {
            motion_bg: Some(MotionBg { sha256: [1; 32], kind: "webp".into(), scrim_opacity: 0.3, rest_frame: 0, fps: declared_fps, delta: declared_delta, w_px: 480, h_px: 300, rest_still: None }),
            ..ThemeModel::default()
        }
    }

    #[test]
    fn a_streamed_background_is_judged_by_its_own_frames_not_its_authors_word() {
        assert!(motion_bg(&ThemeModel::default(), None).is_ok(), "no motionBg, nothing to judge");
        // a 10 Hz strobe between black and white, declared as a gentle 2 fps: the declaration changes nothing
        let strobe = frames(&[(50.0, 0.0), (50.0, 1.0)]);
        assert!(strobe.max_flashes_per_s() > 3.0);
        assert_eq!(motion_bg(&with_bg(Some(2.0), Some(0.0)), Some(&strobe)).unwrap_err().code, Code::EFlk001);
        // a slow fade, declared as a strobe: judged by what it does
        let fade = frames(&[(100.0, 0.0), (100.0, 0.05), (100.0, 0.10), (100.0, 0.15), (100.0, 0.2), (100.0, 0.1)]);
        assert!(motion_bg(&with_bg(Some(60.0), Some(1.0)), Some(&fade)).is_ok());
        // one flash a second is fine
        let slow = frames(&[(500.0, 0.0), (500.0, 1.0)]);
        assert!(slow.max_flashes_per_s() <= 3.0);
        assert!(motion_bg(&with_bg(None, None), Some(&slow)).is_ok());
        // nothing measured: refused, whatever it declares
        assert_eq!(motion_bg(&with_bg(Some(1.0), Some(0.0)), None).unwrap_err().code, Code::EFlk001);
    }

    #[test]
    fn the_measure_counts_the_wrap_of_the_loop_and_reads_a_single_frame_as_still() {
        assert_eq!(frames(&[(100.0, 0.5)]).max_flashes_per_s(), 0.0);
        // black, white, black, white at 100 ms: the loop's last step (white to black) is a flash too
        let m = frames(&[(100.0, 0.0), (100.0, 1.0), (100.0, 0.0), (100.0, 1.0)]);
        assert!(m.max_flashes_per_s() >= 4.0, "{}", m.max_flashes_per_s());
        let (fps, step) = m.rate_and_step();
        assert_eq!((fps, step), (10.0, 1.0));
    }
}
