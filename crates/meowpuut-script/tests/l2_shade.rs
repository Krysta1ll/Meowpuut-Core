//! The L2 emitter's cross-platform contract (AUDIT B-03, B-04): floor `mod`
//! and two-argument arctangent mean the same on every target, loops have
//! constant bounds with params baked in, and the `SHADER_DEF` bytes.

use meowpuut_script::shade::{shader_def_op, Emitted, Target};
use meowpuut_script::{bake_theme_import, ParamOverrides, ParamValue};

const SRC: &str = "@meow 8.0 for keyboard.theme

params {
  n: num = 4 in 2..6 step 1
}

palette light {
  deck: #E9EEF4
  keys: #F3F6FA text #1B2733
}

fn swirl(uv: vec2, time: num, accent: vec3) -> vec4 {
  var a = atan2(uv.y - 0.5, uv.x - 0.5)
  for i in 0..n {
    a += mod(uv.x * i, 0.3) + (uv * 2.0 % 0.5).y
  }
  return vec4(accent * a, 0.5)
}

deckShader @ 40% { use swirl }
";

fn emit(params: &ParamOverrides) -> Emitted {
    let (report, expanded, mut shaders) = bake_theme_import(SRC, params, &|_| None, &mut |_, _| Ok(()));
    assert!(!report.has_errors() && expanded.is_some(), "{:?}", report.diagnostics);
    assert_eq!(shaders.len(), 1);
    shaders.pop().unwrap()
}

#[test]
fn dialects_keep_floor_mod_atan2_and_constant_loops() {
    let s = emit(&ParamOverrides::default());
    // MSL `fmod` truncates, so MSL gets the floor-based helper; never `fmod`.
    assert!(s.msl.contains("atan2(") && s.msl.contains("mew_mod(") && !s.msl.contains("fmod"));
    for text in [&s.agsl, &s.glsl] {
        assert!(text.contains("atan((") && !text.contains("atan2") && !text.contains("mew_mod") && text.contains("mod("));
    }
    assert!(s.glsl.starts_with("#version 300 es\n") && s.agsl.contains("half4 main(float2 mew_fc)"));
    for target in Target::ALL {
        assert!(s.source(target).contains("for (int mew_n0 = 0; mew_n0 < 4; mew_n0++)"), "{}", s.source(target));
    }
    let six = emit(&ParamOverrides { values: vec![("n".into(), ParamValue::Num(6.0))] });
    assert!(six.agsl.contains("mew_n0 < 6;"));
}

#[test]
fn shader_def_layout() {
    let op = shader_def_op(7, Target::Agsl, 102, 0x3E6B_68FF, "abcde");
    assert_eq!(op.len(), 28);
    assert_eq!(op[..4], [0x49, 1, 28, 0]);
    assert_eq!(op[4..8], [7, 0, 16, 102]);
    assert_eq!(op[8..12], 0x3E6B_68FFu32.to_le_bytes());
    assert_eq!(op[12..20], [0, 1, 0, 1, 0, 1, 5, 0]);
    assert_eq!(&op[20..], b"abcde\0\0\0");
}

/// Board gap 155b0eb22af9405c: a baked `deco.*` view named its `draw.shade` target by id only,
/// so GPU replayers had no code to compile and drew nothing.
#[test]
fn baked_view_defines_draw_shade_targets_before_the_shade_op() {
    use meowpuut_script::drawlist::{view_eval::ViewEnv, BudgetCfg, HEADER_LEN, OP_SHADE, OP_SHADER_DEF};
    let src = "@meow 8.0 for deco.wallpaper

fn haze(uv: vec2, time: num, accent: vec3) -> vec4 {
  return vec4(accent, 0.3 * uv.y)
}

view {
  draw.shade(0, 0, box.w, box.h, haze)
}
";
    let env = ViewEnv { box_w: 200.0, box_h: 100.0, ..ViewEnv::default() };
    let out = meowpuut_script::bake_view_mdl(src, None, &ParamOverrides::default(), None, &env, BudgetCfg::KEYBOARD_THEME)
        .unwrap_or_else(|r| panic!("{:?}", r.diagnostics));
    let mdl = out.value;
    let mut ops = Vec::new();
    let mut at = HEADER_LEN;
    while at < mdl.len() {
        let size = usize::from(u16::from_le_bytes([mdl[at + 2], mdl[at + 3]]));
        ops.push((mdl[at], mdl[at + 1], u16::from_le_bytes([mdl[at + 4], mdl[at + 5]])));
        at += size;
    }
    let shade = ops.iter().position(|op| op.0 == OP_SHADE).expect("a SHADE op");
    let id = ops[shade].2;
    let defs: Vec<u8> = ops[..shade].iter().filter(|op| op.0 == OP_SHADER_DEF && op.2 == id).map(|op| op.1).collect();
    assert_eq!(defs, [Target::Msl.flag(), Target::Agsl.flag(), Target::Glsl.flag()]);
}

/// The emitters have no physics helpers, so the check stage must reject them
/// in a shader instead of letting emission fail with `E-SHD-006`.
#[test]
fn physics_helpers_are_not_gpu_eligible() {
    let calls = [
        "spring(uv.x, 0.0, 1.0, 100.0, 10.0, 0.016).x",
        "spring2(uv, uv, uv, 100.0, 10.0, 0.016).x",
        "integrate(uv, uv, uv, 0.016).x",
        "collideCircle(uv, 0.1, uv, 0.1).z",
        "collideBox(uv, 0.1, vec4(0.0, 0.0, 1.0, 1.0)).z",
        "bounce(uv, vec2(0.0, 1.0), 0.5).x",
    ];
    for call in calls {
        let src = format!(
            "@meow 8.0 for keyboard.theme

palette light {{
  deck: #E9EEF4
  keys: #F3F6FA text #1B2733
}}

fn glow(uv: vec2, time: num, accent: vec3) -> vec4 {{
  return vec4(accent, {call})
}}

deckShader @ 40% {{ use glow }}
"
        );
        let (report, _, shaders) =
            bake_theme_import(&src, &ParamOverrides::default(), &|_| None, &mut |_, _| Ok(()));
        let codes: Vec<&str> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"E-SHD-002"), "{call}: {codes:?}");
        assert!(!codes.contains(&"E-SHD-006") && shaders.is_empty(), "{call}: {codes:?}");
    }
}
