//! Shaders an earlier Studio wrote that the THM flash gate can never prove, recognised by their syntax tree and
//! rewritten to the closest look the gate does prove.
//!
//! 1.6.0's shader lab (iOS 656de2c `UgcShaderLabTemplate`) saved a template's code as `assets.customShader`, and the
//! adapter (`legacy_shader`) wrote it into the source as a `fn` bound by `deckShader`. Four of its templates never
//! build a THM: `meowpuut_kdl::shader_proof` refuses 液態水銀面, 雨夜霓虹窗 and 星際引力環 (E-FLK-002), and 手速電漿場
//! did not compile (`sin` of a `vec2`; `legacy_shader` now writes it per component, and the gate refuses that too).
//! Studio edits of such a theme never draw, and the keyboard keeps the theme.json look. The gate is the WCAG 2.3.1
//! bound and stays as it is; the shader changes, as little as the gate allows: each repair keeps the template's
//! picture and slows its clock to the fastest step the gate proves.
//!
//! A `fn` is matched by its canonical form (`meowpuut_script::fmt`), so spacing, comments and the name the adapter
//! picked (`deckLegacy`, or `deckLegacy2` beside a helper of that name) do not matter, and an edited copy is left
//! alone. This crate cannot run the gate (`meowpuut-kdl` depends on it); `tests/legacy_shader_repair.rs` holds the
//! repaired text to the gate and to the original speed.

use std::sync::OnceLock;

use meowpuut_script::ast::{File, Header, Item, ItemKind};
use meowpuut_script::fmt::{print, FmtOptions};
use meowpuut_script::span::Span;

use crate::migrate::{Diff, DiffKind};

/// One 1.6.0 shader lab template as the adapter wrote it, and its repair.
struct Known {
    /// The `fn` as a saved source holds it (named `deckLegacy`).
    from: &'static str,
    /// The repair, named `deckLegacy`; [`SIN2`] in it is the per-component `sin` helper.
    to: &'static str,
    why: &'static str,
}

/// The name the repairs call the per-component `sin` by (`legacy_shader`'s helper for `sin` of a `vec2`).
const SIN2: &str = "deckSin2";
/// That helper, as `legacy_shader` writes it.
const SIN2_FN: &str = "fn deckSin2(a: vec2) -> vec2 {\n  return vec2(sin(a.x), sin(a.y))\n}";

const LIQUID_MERCURY_1_6_0: &str = "fn deckLegacy(uv: vec2, time: num, hitUV: vec2, hitAge: num, tapCount: num, accent: vec3) -> vec4 {
  let d: vec2 = (uv - hitUV) * vec2(1.55, 1.0)
  let dist: num = length(d)
  let ripple: num = sin(dist * 36.0 - time * 3.2 - tapCount * 0.35) * exp(-dist * 3.2) * (0.35 + 0.65 * exp(-hitAge * 1.4))
  let swell: num = sin(uv.x * 9.0 + time * 0.65) * cos(uv.y * 7.0 - time * 0.52) * 0.25
  let h: num = ripple + swell
  let spec: num = pow(clamp(0.55 + h * 1.35, 0.0, 1.0), 5.0)
  let contour: num = smoothstep(0.06, 0.0, abs(fract(h * 4.5) - 0.5))
  let chrome: vec3 = mix(vec3(0.62, 0.67, 0.74), vec3(0.98, 0.99, 1.0), spec)
  let col: vec3 = mix(chrome, accent, 0.22)
  return vec4(col, clamp(spec * 0.42 + contour * 0.14, 0.0, 0.56))
}";

/// The contour lines go: a band narrow enough to read as a line changes faster on a tap than the gate's tap pass
/// admits at any clock speed, and a band wide enough to pass is no longer a line. The chrome waves stay and run on a
/// clock slowed to 1/150, the fastest step the gate proves for them (its red bound decides: 1/145 is refused).
const LIQUID_MERCURY_REPAIRED: &str = "fn deckLegacy(uv: vec2, time: num, hitUV: vec2, hitAge: num, tapCount: num, accent: vec3) -> vec4 {
  // 1.6.0 液態水銀面：拿掉等高線、波紋放慢，才能通過閃爍安全檢查
  let d: vec2 = (uv - hitUV) * vec2(1.55, 1.0)
  let dist: num = length(d)
  let t: num = time / 150.0
  let ripple: num = sin(dist * 36.0 - t * 3.2 - tapCount * 0.35) * exp(-dist * 3.2) * (0.35 + 0.65 * exp(-hitAge * 1.4))
  let swell: num = sin(uv.x * 9.0 + t * 0.65) * cos(uv.y * 7.0 - t * 0.52) * 0.25
  let h: num = ripple + swell
  let spec: num = pow(clamp(0.55 + h * 1.35, 0.0, 1.0), 5.0)
  let chrome: vec3 = mix(vec3(0.62, 0.67, 0.74), vec3(0.98, 0.99, 1.0), spec)
  let col: vec3 = mix(chrome, accent, 0.22)
  return vec4(col, clamp(spec * 0.42, 0.0, 0.56))
}";

const RAIN_WINDOW_1_6_0: &str = "fn deckLegacy(uv: vec2, time: num, hitUV: vec2, hitAge: num, wpm: num, accent: vec3) -> vec4 {
  let p: vec2 = uv * vec2(14.0, 5.5)
  let colId: num = floor(p.x)
  let seed: num = fract(sin(colId * 91.7) * 43758.5)
  let speed: num = 0.45 + seed * 0.55 + wpm * 0.35
  let yShift: num = p.y + time * speed + seed * 6.28
  var cell: vec2 = fract(vec2(p.x, yShift)) - 0.5
  cell.x += sin(time * 1.4 + seed * 12.0) * 0.12
  let drop: num = smoothstep(0.24, 0.05, length(cell * vec2(1.15, 0.85)))
  let trail: num = smoothstep(0.11, 0.0, abs(cell.x)) * smoothstep(-0.05, 0.45, cell.y) * 0.42
  let dHit: num = distance(uv, hitUV)
  let ring: num = exp(-abs(dHit - hitAge * 0.65) * 20.0) * exp(-hitAge * 2.2) * 0.55
  let bokeh: num = exp(-distance(uv, vec2(0.26, 0.30)) * 5.2) * 0.25 + exp(-distance(uv, vec2(0.76, 0.38)) * 4.8) * 0.22
  let warm: vec3 = mix(accent, vec3(0.98, 0.84, 0.62), 0.45)
  let rgb_: vec3 = warm * (bokeh + (drop + trail) * 0.72) + vec3(0.75, 0.88, 1.0) * (drop * 0.45 + ring)
  let alpha_: num = clamp(bokeh * 0.55 + (drop + trail) * 0.52 + ring, 0.0, 0.68)
  return vec4(rgb_, alpha_)
}";

/// Its drops fall at `time * speed` with `speed` growing with `wpm`, which the template meant as 0..1 heat and the
/// keyboard passes as words a minute (iOS `energy * 75`): there they fall dozens of cells a second, a strobe. `wpm` is
/// held to 1, and the clock slowed to 1/270, the fastest step the gate proves (its red bound decides: 1/265 is refused).
const RAIN_WINDOW_REPAIRED: &str = "fn deckLegacy(uv: vec2, time: num, hitUV: vec2, hitAge: num, wpm: num, accent: vec3) -> vec4 {
  // 1.6.0 雨夜霓虹窗：雨滴放慢、手速只算到 1，才能通過閃爍安全檢查
  let slow: num = time / 270.0
  let p: vec2 = uv * vec2(14.0, 5.5)
  let colId: num = floor(p.x)
  let seed: num = fract(sin(colId * 91.7) * 43758.5)
  let speed: num = 0.45 + seed * 0.55 + min(wpm, 1.0) * 0.35
  let yShift: num = p.y + slow * speed + seed * 6.28
  var cell: vec2 = fract(vec2(p.x, yShift)) - 0.5
  cell.x += sin(slow * 1.4 + seed * 12.0) * 0.12
  let drop: num = smoothstep(0.24, 0.05, length(cell * vec2(1.15, 0.85)))
  let trail: num = smoothstep(0.11, 0.0, abs(cell.x)) * smoothstep(-0.05, 0.45, cell.y) * 0.42
  let dHit: num = distance(uv, hitUV)
  let ring: num = exp(-abs(dHit - hitAge * 0.65) * 20.0) * exp(-hitAge * 2.2) * 0.55
  let bokeh: num = exp(-distance(uv, vec2(0.26, 0.30)) * 5.2) * 0.25 + exp(-distance(uv, vec2(0.76, 0.38)) * 4.8) * 0.22
  let warm: vec3 = mix(accent, vec3(0.98, 0.84, 0.62), 0.45)
  let rgb_: vec3 = warm * (bokeh + (drop + trail) * 0.72) + vec3(0.75, 0.88, 1.0) * (drop * 0.45 + ring)
  let alpha_: num = clamp(bokeh * 0.55 + (drop + trail) * 0.52 + ring, 0.0, 0.68)
  return vec4(rgb_, alpha_)
}";

/// As 1.6.0 wrote it: `sin` of a `vec2`, which Metal takes per component and Mew does not (E-TYP-002), so it never
/// compiled. `legacy_shader` now writes [`SIN2_FN`] for it; [`wpm_plasma_now`] is that translation.
const WPM_PLASMA_1_6_0: &str = "fn deckLegacy(uv: vec2, time: num, hitUV: vec2, hitAge: num, wpm: num, combo: num, accent: vec3) -> vec4 {
  var p: vec2 = (uv - 0.5) * vec2(3.4, 2.2)
  let energy: num = 0.35 + wpm * 0.85 + combo * 0.35
  let t: num = time * (0.45 + wpm * 1.15)
  for i in 0..4 {
    let fi: num = i + 1.0
    p += 0.32 / fi * sin(fi * p.yx * 1.65 + vec2(t, -t * 0.82))
  }
  let field: num = 0.5 + 0.5 * sin(p.x * 2.4 + p.y * 2.1)
  let ridge: num = pow(clamp(field, 0.0, 1.0), 2.4)
  let pulse: num = exp(-distance(uv, hitUV) * 5.5) * exp(-hitAge * 2.8) * 0.45
  let cold: vec3 = mix(vec3(0.16, 0.32, 0.56), accent, 0.45)
  let hot: vec3 = mix(accent, vec3(0.98, 0.78, 0.48), clamp(wpm + 0.25, 0.0, 1.0))
  let col: vec3 = mix(cold, hot, ridge)
  return vec4(col, clamp((ridge * 0.36 * energy) + pulse, 0.0, 0.62))
}";

/// Its waves run on `time * (0.45 + wpm * 1.15)` and its alpha grows with `wpm` and `combo`, meant as 0..1 and passed
/// as words a minute and a tap count: both are held to 1, and the clock slowed to 1/250, the fastest step the gate
/// proves (its red bound decides: 1/245 is refused).
const WPM_PLASMA_REPAIRED: &str = "fn deckLegacy(uv: vec2, time: num, hitUV: vec2, hitAge: num, wpm: num, combo: num, accent: vec3) -> vec4 {
  // 1.6.0 手速電漿場：手速與連擊只算到 1、波紋放慢，才能通過閃爍安全檢查
  let w: num = min(wpm, 1.0)
  var p: vec2 = (uv - 0.5) * vec2(3.4, 2.2)
  let energy: num = 0.35 + w * 0.85 + min(combo, 1.0) * 0.35
  let t: num = time / 250.0 * (0.45 + w * 1.15)
  for i in 0..4 {
    let fi: num = i + 1.0
    p += 0.32 / fi * deckSin2(fi * p.yx * 1.65 + vec2(t, -t * 0.82))
  }
  let field: num = 0.5 + 0.5 * sin(p.x * 2.4 + p.y * 2.1)
  let ridge: num = pow(clamp(field, 0.0, 1.0), 2.4)
  let pulse: num = exp(-distance(uv, hitUV) * 5.5) * exp(-hitAge * 2.8) * 0.45
  let cold: vec3 = mix(vec3(0.16, 0.32, 0.56), accent, 0.45)
  let hot: vec3 = mix(accent, vec3(0.98, 0.78, 0.48), clamp(wpm + 0.25, 0.0, 1.0))
  let col: vec3 = mix(cold, hot, ridge)
  return vec4(col, clamp((ridge * 0.36 * energy) + pulse, 0.0, 0.62))
}";

const GRAVITY_LENS_1_6_0: &str = "fn deckLegacy(uv: vec2, time: num, hitUV: vec2, hitAge: num, wpm: num, accent: vec3) -> vec4 {
  let center: vec2 = mix(vec2(0.5, 0.52), hitUV, exp(-hitAge * 1.2) * 0.65)
  let rel: vec2 = (uv - center) * vec2(1.55, 1.0)
  let r: num = max(length(rel), 0.03)
  let warped: vec2 = uv + (rel / (r * r + 0.06)) * (0.014 + 0.012 * wpm)
  let gx: num = smoothstep(0.035, 0.0, abs(fract(warped.x * 12.0 + time * 0.05) - 0.5))
  let gy: num = smoothstep(0.035, 0.0, abs(fract(warped.y * 8.0) - 0.5))
  let photonRing: num = exp(-abs(r - 0.19) * 32.0) * (0.65 + 0.35 * sin(atan2(rel.y, rel.x) * 3.0 - time * 2.2))
  let accretion: num = exp(-abs(r - 0.23) * 14.0) * 0.32
  let gold: vec3 = mix(accent, vec3(0.96, 0.84, 0.58), 0.55)
  let col: vec3 = gold * (photonRing + accretion + (gx + gy) * 0.22)
  return vec4(col, clamp(photonRing * 0.62 + accretion + (gx + gy) * 0.12, 0.0, 0.65))
}";

/// The lens centre follows the last tap, and the warp divides by a distance to it: the gate cannot bound that division
/// on a tap at any clock speed, so the centre stays where the template rests it. The grid and ring turn on a clock
/// slowed to 1/24, the fastest step the gate proves (its red bound decides: 1/23 is refused).
const GRAVITY_LENS_REPAIRED: &str = "fn deckLegacy(uv: vec2, time: num, wpm: num, accent: vec3) -> vec4 {
  // 1.6.0 星際引力環：環心不再跟著落點移動、轉動放慢，才能通過閃爍安全檢查
  let slow: num = time / 24.0
  let center: vec2 = vec2(0.5, 0.52)
  let rel: vec2 = (uv - center) * vec2(1.55, 1.0)
  let r: num = max(length(rel), 0.03)
  let warped: vec2 = uv + (rel / (r * r + 0.06)) * (0.014 + 0.012 * wpm)
  let gx: num = smoothstep(0.035, 0.0, abs(fract(warped.x * 12.0 + slow * 0.05) - 0.5))
  let gy: num = smoothstep(0.035, 0.0, abs(fract(warped.y * 8.0) - 0.5))
  let photonRing: num = exp(-abs(r - 0.19) * 32.0) * (0.65 + 0.35 * sin(atan2(rel.y, rel.x) * 3.0 - slow * 2.2))
  let accretion: num = exp(-abs(r - 0.23) * 14.0) * 0.32
  let gold: vec3 = mix(accent, vec3(0.96, 0.84, 0.58), 0.55)
  let col: vec3 = gold * (photonRing + accretion + (gx + gy) * 0.22)
  return vec4(col, clamp(photonRing * 0.62 + accretion + (gx + gy) * 0.12, 0.0, 0.65))
}";

/// The 1.6.0 shader lab templates (iOS 656de2c `UgcShaderLabTemplate`) the gate refuses, and their repairs.
fn known() -> [Known; 5] {
    [
        Known { from: LIQUID_MERCURY_1_6_0, to: LIQUID_MERCURY_REPAIRED, why: "1.6.0's 液態水銀面 shader cannot pass the flash gate (its contour lines are `fract` of a wave that \
             follows the clock): the contour lines are left out and the waves move at 1/150 of their speed, the fastest the gate proves" },
        Known { from: RAIN_WINDOW_1_6_0, to: RAIN_WINDOW_REPAIRED, why: "1.6.0's 雨夜霓虹窗 shader cannot pass the flash gate (its drops speed up with the typing speed \
             without limit): the typing speed counts up to 1 and the drops fall at 1/270 of their speed, the fastest the gate proves" },
        Known { from: WPM_PLASMA_1_6_0, to: WPM_PLASMA_REPAIRED, why: "1.6.0's 手速電漿場 shader did not compile (`sin` of a `vec2`) and cannot pass the flash gate \
             (its waves and glow grow with the typing speed without limit): the typing speed and combo count up to 1 and the waves move at 1/250 of their speed, the fastest the gate proves" },
        Known { from: wpm_plasma_now(), to: WPM_PLASMA_REPAIRED, why: "1.6.0's 手速電漿場 shader cannot pass the flash gate (its waves and glow grow with the typing \
             speed without limit): the typing speed and combo count up to 1 and the waves move at 1/250 of their speed, the fastest the gate proves" },
        Known { from: GRAVITY_LENS_1_6_0, to: GRAVITY_LENS_REPAIRED, why: "1.6.0's 星際引力環 shader cannot pass the flash gate (its lens follows each tap through a \
             division the gate cannot bound): the lens stays centred and the grid and ring turn at 1/24 of their speed, the fastest the gate proves" },
    ]
}

/// [`WPM_PLASMA_1_6_0`] as `legacy_shader` translates the template now, with [`SIN2_FN`] beside it.
fn wpm_plasma_now() -> &'static str {
    static NOW: OnceLock<String> = OnceLock::new();
    NOW.get_or_init(|| WPM_PLASMA_1_6_0.replacen("0.32 / fi * sin(fi * p.yx", &format!("0.32 / fi * {SIN2}(fi * p.yx"), 1))
}

/// The name every candidate is printed under, so the adapter's choice of name does not decide the match.
const MATCH_NAME: &str = "deckLegacy";

/// A source with its known-unprovable shaders rewritten, and one [`DiffKind::Redrawn`] entry (`fn <name>`) per `fn`.
pub(crate) struct Repaired {
    pub(crate) source: String,
    pub(crate) diffs: Vec<Diff>,
}

/// The canonical text of one `fn` item, under [`MATCH_NAME`] and a fixed header.
fn canonical(item: &Item, expr_count: u32, loop_count: u32, source: &str) -> Option<String> {
    let ItemKind::Fn(f) = &item.kind else { return None };
    let mut f = f.clone();
    f.name.name = MATCH_NAME.into();
    let header = Header { span: Span::at(0), version: None, base: None, host: None };
    let one = File { header, items: vec![Item { span: item.span, kind: ItemKind::Fn(f) }], trailing: None, expr_count, loop_count };
    Some(print(&one, source, &FmtOptions::default()))
}

/// The canonical text of a lone `fn` written as `text`.
fn canonical_text(text: &str) -> String {
    let source = format!("@meow 8.0 for keyboard.theme\n\n{text}\n");
    let file = meowpuut_script::parse(&source).file.expect("a known 1.6.0 fn parses");
    canonical(&file.items[0], file.expr_count, file.loop_count, &source).expect("it is a fn")
}

fn canonical_known() -> &'static [String] {
    static CANONICAL: OnceLock<Vec<String>> = OnceLock::new();
    CANONICAL.get_or_init(|| known().iter().map(|k| canonical_text(k.from)).collect())
}

/// Rewrites every `fn` of `source` that is a known 1.6.0 shader the gate refuses; `None` when there is none (or the
/// source does not parse, which the caller's own verification reports).
pub(crate) fn repair(source: &str) -> Option<Repaired> {
    let file = meowpuut_script::parse(source).file?;
    let fn_names: Vec<&str> = file.items.iter().filter_map(|item| if let ItemKind::Fn(f) = &item.kind { Some(f.name.name.as_str()) } else { None }).collect();
    // The per-component `sin` exactly as `legacy_shader` wrote it. A known `fn` that calls [`SIN2`] means what the
    // template meant only beside this one: with the helper edited, the shader is the author's, and is left as written.
    let has_sin2 = file.items.iter().any(|item| matches!(&item.kind, ItemKind::Fn(f) if f.name.name == SIN2) && canonical(item, file.expr_count, file.loop_count, source).is_some_and(|t| t == canonical_text(&SIN2_FN.replacen(SIN2, MATCH_NAME, 1))));
    let all = known();
    let mut hits: Vec<(Span, &str, usize)> = file
        .items
        .iter()
        .filter_map(|item| {
            let ItemKind::Fn(f) = &item.kind else { return None };
            let text = canonical(item, file.expr_count, file.loop_count, source)?;
            let at = canonical_known().iter().position(|k| *k == text)?;
            (has_sin2 || !all[at].from.contains(SIN2)).then_some((item.span, f.name.name.as_str(), at))
        })
        .collect();
    if hits.is_empty() {
        return None;
    }
    // A repair that calls the per-component `sin` needs it beside it: the one `legacy_shader` wrote, else a new one
    // under a name the source does not use.
    let mut sin2 = SIN2.to_string();
    while !has_sin2 && fn_names.contains(&sin2.as_str()) {
        sin2.push('_');
    }
    let mut sin2_written = has_sin2;
    hits.sort_by_key(|(span, _, _)| span.start);
    let mut out = String::with_capacity(source.len() + 256);
    let mut diffs = Vec::with_capacity(hits.len());
    let mut at = 0;
    for (span, name, which) in hits {
        out.push_str(&source[at..span.start as usize]);
        let k = &all[which];
        let rest = k.to.strip_prefix("fn deckLegacy").expect("a repair is written as deckLegacy");
        if rest.contains(SIN2) {
            if !sin2_written {
                out.push_str(&SIN2_FN.replacen(SIN2, &sin2, 1));
                out.push_str("\n\n");
                sin2_written = true;
            }
            out.push_str(&format!("fn {name}{}", rest.replace(SIN2, &sin2)));
        } else {
            out.push_str(&format!("fn {name}{rest}"));
        }
        at = span.end as usize;
        diffs.push(Diff { path: format!("fn {name}"), kind: DiffKind::Redrawn, why: k.why.into() });
    }
    out.push_str(&source[at..]);
    Some(Repaired { source: out, diffs })
}
