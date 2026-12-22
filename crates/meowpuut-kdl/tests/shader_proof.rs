//! The static shader proof over shaders written in Mew and lowered the way the compile lowers them: the library shaders
//! pass at their defaults, the review's strobes are refused with a way out.

use meowpuut_kdl::builder::{build_keyboard, ThemeSource};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::ref_shader::Program;
use meowpuut_kdl::shader_proof::{prove, ShaderProof, ShaderRefusal, TV_LIMIT};
use meowpuut_script::drawlist::{OpIter, OP_SHADER_DEF};
use meowpuut_script::fold::ParamOverrides;

const HEAD: &str = "@meow 8.0 for keyboard.theme\n\n";
const PALETTES: &str = "palette light {
  deck: #EFE6DE -> #E3D9D0 @ 180deg
  bar: #F4EEE8 ink #2B2520 / #7A7068
  pill: #3E6B68 -> #2E5250 text #FFFFFF
  keys: #F6F1EC util #E4DCD4 text #2B2520 border #CFC5BB accent #3E6B68
}

palette dark {
  deck: #26221F -> #1D1A18 @ 180deg
  bar: #2F2A26 ink #F4EEE8 / #A89E95
  pill: #6E9C98 -> #4F7C78 text #FFFFFF
  keys: #3A342F util #2F2A26 text #F4EEE8 border #4A433D accent #6E9C98
}
";

/// Every custom shader the theme's list carries, as parsed GLSL (the GLSL ES 3.00 copy, the one the reference raster runs).
fn shaders(extra: &str) -> Vec<Program> {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle"), false);
    idle_bar(&mut l);
    let src = format!("{HEAD}{PALETTES}\n{extra}");
    let mdl = build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &l).expect("builds");
    let (_, ops) = OpIter::new_checked(&mdl, 1 << 22, u16::MAX).expect("valid");
    ops.filter(|o| o.opcode == OP_SHADER_DEF && o.payload[2] == 16 && o.flags & 3 == 2)
        .map(|o| {
            let len = usize::from(u16::from_le_bytes([o.payload[14], o.payload[15]]));
            Program::parse(std::str::from_utf8(&o.payload[16..16 + len]).expect("utf8")).expect("parses")
        })
        .collect()
}

fn proofs(extra: &str) -> Vec<Result<ShaderProof, ShaderRefusal>> {
    let found = shaders(extra);
    assert!(!found.is_empty(), "the theme carries a custom shader");
    found.iter().map(prove).collect()
}

const MIST: &str = "fn mist(uv: vec2, time: num, accent: vec3) -> vec4 {
  var v = 0.0
  for i in 0..3 {
    let k = 1.7 + i * 1.3
    v += sin(uv.x * k + time * 0.3 + cos(uv.y * k * 0.8)) / k
  }
  return vec4(mix(accent, vec3(1.0), 0.2 + 0.2 * v), 0.4)
}
deckShader @ 38% { use mist }
";

const RIPPLE: &str = "fn ripple(uv: vec2, time: num, hitUV: vec2, hitAge: num, accent: vec3) -> vec4 {
  let d = distance(uv, hitUV)
  let ring = 1.0 - smoothstep(0.0, 0.03, abs(d - hitAge * 0.6))
  let fade = clamp(1.0 - hitAge * 1.6, 0.0, 1.0)
  let drift = 0.5 + 0.5 * sin(uv.x * 6.0 + time * 0.4)
  return vec4(mix(accent, vec3(1.0), 0.3 * drift), 0.10 + 0.5 * ring * fade)
}
fn glaze(keyUV: vec2, time: num, pressAge: num, keyColor: vec3, accent: vec3) -> vec4 {
  let band = 0.5 + 0.5 * sin((keyUV.x + keyUV.y) * 5.0 + time * 0.6)
  let lift = clamp(1.0 - pressAge * 3.0, 0.0, 1.0)
  return vec4(mix(keyColor, accent, 0.25 * band + 0.5 * lift), 0.5)
}
deckShader @ 36% { use ripple }
capShader @ 40% { use glaze }
";

const ECHO: &str = "fn echo(uv: vec2, time: num, hitUV: vec2, hitAge: num, combo: num, accent: vec3) -> vec4 {
  let d = distance(uv, hitUV)
  let ring = (1.0 - smoothstep(0.0, 0.035, abs(d - hitAge * 0.6))) * exp(-hitAge * 3.0)
  var drizzle = 0.0
  for i in 0..3 {
    let k = 2.0 + i * 1.5
    drizzle += sin(uv.x * k + time * 0.4 + cos(uv.y * k)) / k
  }
  let base = mix(accent, vec3(1.0), 0.25 + 0.15 * drizzle)
  let lift = ring * (0.35 + 0.35 * combo)
  return vec4(base + vec3(lift), 0.30 + 0.25 * ring)
}
fn glaze(keyUV: vec2, deckUV: vec2, pressAge: num, keyColor: vec3, accent: vec3) -> vec4 {
  let p = deckUV * 9.0 + keyUV * 2.4
  let crack = abs(sin(p.x * 3.1 + cos(p.y * 2.7)) * cos(p.y * 2.9 - sin(p.x * 2.3)))
  let vein = 1.0 - smoothstep(0.0, 0.06, crack)
  let sheen = exp(-pressAge * 4.0) * 0.25
  return vec4(mix(keyColor, accent, vein * 0.38) + vec3(sheen), 0.42)
}
deckShader @ 40% { use echo }
capShader @ 42% { use glaze }
";

#[test]
fn the_library_shaders_pass_at_their_defaults() {
    for (name, src) in [("mist", MIST), ("ripple + glaze", RIPPLE), ("echo + glaze", ECHO)] {
        for p in proofs(src) {
            let p = p.unwrap_or_else(|e| panic!("{name}: {e}"));
            println!("{name}: tv {:.3} drift {:.3} sweeps {:.2} taps {} clock {}", p.tv_per_s, p.drift_per_s, p.sweeps_per_s, p.reads_taps, p.uses_clock);
            assert!(p.tv_per_s < TV_LIMIT);
        }
    }
}

#[test]
fn the_strobes_of_the_review_are_refused_in_mew_source() {
    for (name, body) in [
        ("step(sin(time * 40))", "let s = step(0.0, sin(time * 40.0))\n  return vec4(s, s, s, 1.0)"),
        ("30 Hz alias", "let s = step(0.0, sin(time * 188.49556 + 1.0))\n  return vec4(s, s, s, 1.0)"),
        ("late burst", "let gate = step(0.5, fract(time * 0.1))\n  let s = step(0.0, sin(time * 40.0)) * gate\n  return vec4(s, s, s, 1.0)"),
    ] {
        let src = format!("fn strobe(uv: vec2, time: num) -> vec4 {{\n  {body}\n}}\ndeckShader {{ use strobe }}\n");
        for p in proofs(&src) {
            assert!(matches!(p, Err(ShaderRefusal::Unprovable(_))), "{name}: {p:?}");
        }
    }
}

#[test]
fn a_scroll_is_admitted_slow_and_refused_fast() {
    let scroll = |k: &str, e0: &str, e1: &str| {
        format!("fn scroll(uv: vec2, time: num) -> vec4 {{\n  let v = smoothstep({e0}, {e1}, fract(time * {k} + uv.x * 3.0))\n  return vec4(v, v, v, 1.0)\n}}\ndeckShader {{ use scroll }}\n")
    };
    let slow = proofs(&scroll("0.1", "0.0", "1.0")).remove(0).expect("a slow wide scroll is admitted");
    assert!((slow.sweeps_per_s - 0.1).abs() < 1e-6, "{slow:?}");
    assert!(matches!(proofs(&scroll("4.0", "0.0", "1.0")).remove(0), Err(ShaderRefusal::TooFast { .. })));
}

#[test]
fn smoothstep_checks_edges_per_vector_component() {
    let edge_taint = "fn s(uv: vec2, time: num) -> vec4 {
  let e0 = vec3(0.0, 0.0, 0.0)
  let e1 = vec3(1.0, 0.5 + 0.2 * sin(time), 1.0)
  let v = smoothstep(e0, e1, vec3(uv.x, uv.x, uv.x))
  return vec4(v.x, v.y, v.z, 1.0)
}
deckShader { use s }
";
    assert!(matches!(proofs(edge_taint).remove(0), Err(ShaderRefusal::Unprovable(_))));

    // One lane whose edges meet is a step there, whatever the other lanes do.
    let meeting_lane = "fn s(uv: vec2, time: num) -> vec4 {
  let e0 = vec3(0.1, 0.5, 0.1)
  let e1 = vec3(0.9, 0.5, 0.9)
  let v = smoothstep(e0, e1, vec3(0.5, fract(time * 0.1 + uv.x), 0.5))
  return vec4(v.x, v.y, v.z, 1.0)
}
deckShader { use s }
";
    assert!(matches!(proofs(meeting_lane).remove(0), Err(ShaderRefusal::Unprovable(_))));
    // A lane with reversed constant edges is the mirrored smoothstep, proven like the other lanes.
    let reversed_lane = "fn s(uv: vec2, time: num) -> vec4 {
  let e0 = vec3(0.0, 1.0, 0.0)
  let e1 = vec3(1.0, 0.0, 1.0)
  let v = smoothstep(e0, e1, vec3(0.5, fract(time * 0.05 + uv.x * 2.0), 0.5))
  return vec4(v.x, v.y, v.z, 1.0)
}
deckShader { use s }
";
    let res = proofs(reversed_lane).remove(0);
    assert!(res.is_ok(), "a reversed lane is the mirrored smoothstep: {res:?}");

    let valid_vec = "fn s(uv: vec2, time: num) -> vec4 {
  let e0 = vec3(0.0, 0.0, 0.0)
  let e1 = vec3(1.0, 1.0, 1.0)
  let v = smoothstep(e0, e1, vec3(fract(time * 0.05 + uv.x * 2.0), 0.5, 0.5))
  return vec4(v.x, v.y, v.z, 1.0)
}
deckShader { use s }
";
    let res = proofs(valid_vec).remove(0);
    assert!(res.is_ok(), "valid vector smoothstep must pass: {res:?}");
}

#[test]
fn saturated_red_and_srgb_gamma_are_enforced_with_sym_exemptions() {
    // Slow enough by Rec.709 luminance (0.2126 * lin_d <= 0.5), but > RED_TV_LIMIT (0.35).
    let sat_red = "fn r(uv: vec2, time: num) -> vec4 {
  let c = 0.40 + 0.25 * sin(time * 1.5)
  return vec4(c, 0.0, 0.0, 1.0)
}
deckShader { use r }
";
    let res = proofs(sat_red).remove(0);
    assert!(matches!(res, Err(ShaderRefusal::TooFast { .. })), "saturated red must fail RED_TV_LIMIT: {res:?}");

    // Unrelated low green does not mimic achromatic white (`sym(R) != sym(G)` and R_hi >= 4*(G_lo+B_lo)).
    let sat_red_distinct_sym = "fn rs(uv: vec2, time: num) -> vec4 {
  let red = 0.45 + 0.25 * sin(time * 1.4)
  let grn = 0.01 + 0.005 * cos(time * 0.5)
  return vec4(red, grn, 0.0, 1.0)
}
deckShader { use rs }
";
    let res = proofs(sat_red_distinct_sym).remove(0);
    assert!(matches!(res, Err(ShaderRefusal::TooFast { .. })), "distinct-sym red must fail RED_TV_LIMIT: {res:?}");

    // Linear slope = 0.18 * 1.7 = 0.306 (< 0.5), but near white sRGB gamma_lip(0.92) ~= 2.037 pushes TV > 0.5.
    let near_white = "fn w(uv: vec2, time: num) -> vec4 {
  let v = 0.82 + 0.18 * sin(time * 1.7)
  return vec4(v, v, v, 1.0)
}
deckShader { use w }
";
    let res = proofs(near_white).remove(0);
    assert!(matches!(res, Err(ShaderRefusal::TooFast { .. })), "gamma convexity near white must fail: {res:?}");

    // True achromatic grey shares sym across R and G: exempt from RED_TV_LIMIT when luminance TV <= 0.5.
    let achromatic_grey = "fn g(uv: vec2, time: num) -> vec4 {
  let v = 0.55 + 0.1 * sin(time * 1.8)
  return vec4(v, v, v, 1.0)
}
deckShader { use g }
";
    let res = proofs(achromatic_grey).remove(0);
    assert!(res.is_ok(), "achromatic grey within luminance limit must pass: {res:?}");
}

#[test]
fn tap_and_hold_age_strobes_are_refused_by_proof() {
    let hold_strobe = "fn h(keyUV: vec2, pressAge: num) -> vec4 {
  let v = 0.5 + 0.5 * sin(pressAge * 4.0)
  return vec4(v, v, v, 1.0)
}
capShader @ 100% { use h }
";
    assert!(matches!(proofs(hold_strobe).remove(0), Err(ShaderRefusal::TooFast { .. })));

    let tap_sine_30hz = "fn s(uv: vec2, hitAge: num) -> vec4 {
  let v = 0.5 + 0.5 * sin(hitAge * 188.5)
  return vec4(v, v, v, 1.0)
}
deckShader @ 100% { use s }
";
    assert!(matches!(proofs(tap_sine_30hz).remove(0), Err(ShaderRefusal::Unprovable(_))));

    let tap_razor = "fn s(uv: vec2, hitAge: num) -> vec4 {
  let v = smoothstep(0.1, 0.105, hitAge)
  return vec4(v, v, v, 1.0)
}
deckShader @ 100% { use s }
";
    assert!(matches!(proofs(tap_razor).remove(0), Err(ShaderRefusal::Unprovable(_))));

    let tap_exp = "fn s(uv: vec2, hitAge: num) -> vec4 {
  let v = clamp(exp(hitAge * 50.0 - 50.0), 0.0, 1.0)
  return vec4(v, v, v, 1.0)
}
deckShader @ 100% { use s }
";
    assert!(matches!(proofs(tap_exp).remove(0), Err(ShaderRefusal::Unprovable(_))));

    let tap_sliver = "fn s(uv: vec2, hitAge: num) -> vec4 {
  let v = max(0.0, 0.001 - hitAge) * 1000.0
  return vec4(v, v, v, 1.0)
}
deckShader @ 100% { use s }
";
    assert!(proofs(tap_sliver).remove(0).is_err());
}

#[test]
fn sym_spoof_ops_keep_distinct_channels_without_red_exemption() {
    let same_mod = "fn m(uv: vec2, time: num) -> vec4 {
  let v = 0.1 * mod(time * 4.0, 1.0)
  return vec4(v, v, 0.0, 1.0)
}
deckShader @ 100% { use m }
";
    assert!(proofs(same_mod).remove(0).is_ok());

    let mod_spoof = "fn m(uv: vec2, time: num) -> vec4 {
  let r = 0.1 * mod(time * 4.0, 1.0)
  let g = 0.1 * mod(time * 4.0, 0.001)
  return vec4(r, g, 0.0, 1.0)
}
deckShader @ 100% { use m }
";
    let res = proofs(mod_spoof).remove(0);
    assert!(matches!(res, Err(ShaderRefusal::TooFast { .. })), "distinct mod periods must fail RED_TV_LIMIT: {res:?}");

    let pow_spoof = "fn p(uv: vec2, time: num) -> vec4 {
  let s = 0.2 + 0.2 * sin(time * 2.0)
  return vec4(pow(s, 1.0), pow(s, 2.0), 0.0, 1.0)
}
deckShader @ 100% { use p }
";
    let res = proofs(pow_spoof).remove(0);
    assert!(matches!(res, Err(ShaderRefusal::TooFast { .. })), "distinct pow exponents must fail RED_TV_LIMIT: {res:?}");

    let len4_spoof = "fn l(uv: vec2, time: num) -> vec4 {
  let s = 0.15 + 0.15 * sin(time * 2.0)
  let r = length(vec4(s, 0.0, 0.0, 0.1))
  let g = length(vec4(s, 0.0, 0.0, 0.9))
  return vec4(r, g, 0.0, 1.0)
}
deckShader @ 100% { use l }
";
    let res = proofs(len4_spoof).remove(0);
    assert!(matches!(res, Err(ShaderRefusal::TooFast { .. })), "distinct 4th vec4 component in length must fail RED_TV_LIMIT: {res:?}");
}

#[test]
fn low_brightness_saturated_red_is_caught_by_srgb_variation_bound() {
    let low_bright_red = "fn r(uv: vec2, time: num) -> vec4 {
  return vec4(0.08 + 0.04 * sin(time * 45.0), 0.0, 0.0, 1.0)
}
deckShader @ 100% { use r }
";
    let res = proofs(low_bright_red).remove(0);
    assert!(matches!(res, Err(ShaderRefusal::TooFast { .. })), "low-brightness red sRGB swing must fail RED_TV_LIMIT: {res:?}");
}

#[test]
fn discontinuous_tap_step_sawtooth_and_comparisons_are_refused() {
    let step_razor = "fn s(uv: vec2, hitAge: num) -> vec4 {
  let v = step(0.055, hitAge) - step(0.057, hitAge)
  return vec4(v, v, v, 1.0)
}
deckShader @ 100% { use s }
";
    let tap_fract = "fn f(uv: vec2, hitAge: num) -> vec4 {
  let v = fract(hitAge * 2.0)
  return vec4(v, v, v, 1.0)
}
deckShader @ 100% { use f }
";
    let tap_cmp = "fn c(uv: vec2, hitAge: num) -> vec4 {
  let v = hitAge > 0.055 ? 1.0 : 0.0
  return vec4(v, v, v, 1.0)
}
deckShader @ 100% { use c }
";
    let tap_mod = "fn m(uv: vec2, hitAge: num) -> vec4 {
  let v = mod(hitAge, 0.25)
  return vec4(v, v, v, 1.0)
}
deckShader @ 100% { use m }
";
    for (name, src) in [("step", step_razor), ("fract", tap_fract), ("cmp", tap_cmp), ("mod", tap_mod)] {
        let res = proofs(src).remove(0);
        assert!(matches!(res, Err(ShaderRefusal::Unprovable(ref m)) if m.contains("alias-free")), "{name}: {res:?}");
    }

    let untainted_step_with_tap = "fn ok(uv: vec2, hitAge: num) -> vec4 {
  let mask = step(0.12, max(uv.x, uv.y))
  let glow = (1.0 - smoothstep(0.0, 0.3, hitAge)) * mask
  return vec4(glow, glow, glow, 1.0)
}
deckShader @ 100% { use ok }
";
    assert!(proofs(untainted_step_with_tap).remove(0).is_ok());
}
