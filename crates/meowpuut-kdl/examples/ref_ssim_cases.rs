//! Writes the cases the reference raster is compared with the iOS Metal replayer on (`C1r`): for each, the `.mdl`,
//! the Rust raster's PNG and the frame the Metal side must replay (`.args`, `key=value` words of the macOS driver).
//!
//! `cargo run -p meowpuut-kdl --example ref_ssim_cases -- <out-dir>`
//! (`Tests/ref-ssim/README.md` says how the macOS Metal side is built and compared.)

use std::path::PathBuf;

use meowpuut_kdl::builder::{build_keyboard, LayoutState, ThemeSource};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::raster::Rasterizer;
use meowpuut_kdl::ref_scene::SceneFrame;
use meowpuut_script::drawlist::*;
use meowpuut_script::shade::Target;
use meowpuut_script::ParamOverrides;

const W: f32 = 240.0;
const H: f32 = 120.0;
const SCALE: f32 = 2.0;

struct Case {
    name: &'static str,
    mdl: Vec<u8>,
    frame: FrameState,
    scene: SceneFrame,
    args: Vec<String>,
}

fn enc() -> Encoder {
    Encoder::new(W, H, BudgetCfg::KEYBOARD_THEME)
}

fn phone() -> LayoutState {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle capture"), false);
    idle_bar(&mut l);
    l
}

/// The `SHADER_DEF`s the builder wrote for `src`: `(shader_id, target, text)`.
fn shader_defs(src: &str) -> Vec<(u16, Target, String)> {
    let mdl = build_keyboard(ThemeSource::Meow { source: src, params: &ParamOverrides::default() }, &phone()).expect("builds");
    let (_, it) = OpIter::new_checked(&mdl, 1 << 20, u16::MAX).expect("valid");
    it.filter(|op| op.opcode == OP_SHADER_DEF && op.payload[2] == 16)
        .map(|op| {
            let len = usize::from(u16::from_le_bytes([op.payload[14], op.payload[15]]));
            let target = [Target::Msl, Target::Agsl, Target::Glsl][usize::from(op.flags & 3)];
            (u16::from_le_bytes([op.payload[0], op.payload[1]]), target, String::from_utf8(op.payload[16..16 + len].to_vec()).expect("utf8"))
        })
        .collect()
}

const HEAD: &str = "@meow 8.0 for keyboard.theme
palette light {
  deck: #102040
  keys: #F3F6FA text #1B2733
  accent: #E0A030
}
";

/// A deck shader with hash noise: the GPU's `sin` of a large argument differs in the last bits and `hash` multiplies
/// that by 43758, so the pattern's contours shift a little between implementations.
const DECK_NOISE: &str = "fn sky(uv: vec2, time: num, accent: vec3, dark: num) -> vec4 {
  let n = noise2(uv * vec2(9.0, 5.0) + vec2(time * 0.3, 0.0))
  let band = smoothstep(0.35, 0.65, 0.5 + 0.5 * sin(uv.x * 12.0 + time * 1.5 + n * 3.0))
  let base = mix(vec3(0.04, 0.09, 0.22), vec3(0.10, 0.22, 0.38), uv.y)
  let c = mix(base, accent, band * n * (1.0 - dark * 0.3))
  return vec4(c, uv.x > 0.5 ? 0.9 : 0.6)
}
deckShader @ 100% { use sky }
";

/// The same kind of deck without the hash: plain `sin`, `smoothstep`, `mix`, a ternary and a counted loop.
const DECK_PLAIN: &str = "fn wave(uv: vec2, time: num, accent: vec3, dark: num) -> vec4 {
  let a = 0.5 + 0.5 * sin(uv.x * 12.0 + time * 1.5 + sin(uv.y * 7.0) * 2.0)
  let b = smoothstep(0.3, 0.7, a)
  let base = mix(vec3(0.04, 0.09, 0.22), vec3(0.10, 0.22, 0.38), uv.y)
  let c = mix(base, accent, b * (1.0 - dark * 0.3))
  return vec4(c, uv.x > 0.5 ? 0.9 : 0.6)
}
deckShader @ 100% { use wave }
";

const CAP: &str = "fn glint(keyUV: vec2, deckUV: vec2, time: num, accent: vec3) -> vec4 {
  let d = length(keyUV - vec2(0.5 + 0.3 * sin(time), 0.5))
  return vec4(mix(vec3(0.1, 0.1, 0.2), accent, smoothstep(0.6, 0.0, d)), 0.85)
}
capShader @ 100% { use glint }
";

/// Writes the theme's shader defs into `e`; returns the shader id they carry.
fn with_shaders(e: &mut Encoder, body: &str) -> u16 {
    let defs = shader_defs(&format!("{HEAD}{body}"));
    let id = defs[0].0;
    for (id, target, text) in defs {
        assert!(e.shader_def_target(id, target, 255, 0xE0A0_30FF, &text), "shader {id} {target:?}");
    }
    id
}

fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    let mut add = |name, e: Encoder, frame: FrameState, scene: SceneFrame, args: &[&str]| {
        out.push(Case { name, mdl: e.finish(), frame, scene, args: args.iter().map(|s| (*s).to_owned()).collect() });
    };
    let idle = FrameState::default();
    let none = SceneFrame::default();

    for (name, body) in [("shader_deck_noise", DECK_NOISE), ("shader_deck_plain", DECK_PLAIN)] {
        let mut e = enc();
        e.clear(0x1020_40FF);
        let id = with_shaders(&mut e, body);
        // The builder writes the deck as a SHADE_RECT over the whole view.
        e.shade_rect(id, ShapeKind::Rect, false, 0.0, 0.0, W, H, 0.0, [0.0, 0.0, 1.0, 1.0], 0xFFFF_FFFF);
        add(name, e, FrameState { clock_ms: 800.0, ..idle }, none, &["clock=800"]);
    }

    let mut e = enc();
    e.clear(0x1020_40FF);
    let id = with_shaders(&mut e, CAP);
    e.shade_rect(id, ShapeKind::RRect, false, 30.0, 30.0, 80.0, 50.0, 10.0, [0.0, 0.0, 1.0, 1.0], 0xF3F6_FAFF);
    e.shade_rect(id, ShapeKind::RRect, false, 130.0, 30.0, 80.0, 50.0, 10.0, [0.0, 0.0, 1.0, 1.0], 0xF3F6_FAFF);
    add("shader_cap", e, FrameState { clock_ms: 800.0, ..idle }, none, &["clock=800"]);

    let mut e = enc();
    e.clear(0x1020_40FF);
    assert!(e.anim_telemetry([1, 1, 1, 0], [0xFFFF_FFFF, 0x30A0_FFFF], [1.0, 400.0, 0.0]));
    let mut f = idle;
    f.recent_hits[0] = HitEvent { norm_x: 0.4, norm_y: 0.5, age_ms: 150.0, key_index: 0 };
    f.return_age_ms = 200.0;
    f.space_age_ms = 150.0;
    add("telemetry", e, f, none, &["hit=0.4,0.5,150", "return=200", "space=150"]);

    let mut e = enc();
    e.clear(0x2030_50FF);
    assert!(e.push());
    let verbs = [PATH_VERB_MOVE, PATH_VERB_LINE, PATH_VERB_LINE, PATH_VERB_LINE, PATH_VERB_LINE, PATH_VERB_CLOSE];
    let star = [(120.0, 10.0), (140.0, 50.0), (185.0, 55.0), (150.0, 85.0), (160.0, 110.0)];
    assert!(e.clip_path(0, &verbs, &star));
    e.rect(0.0, 0.0, W, H, 0xFFC8_40FF, FillOpts::default());
    assert!(e.pop());
    add("clip_path", e, idle, none, &[]);

    let mut e = enc();
    e.clear(0x1020_40FF);
    let stops = [GradStop { color: 0xFF00_00FF, t: 0.0 }, GradStop { color: 0xFFFF_00FF, t: 0.33 }, GradStop { color: 0x00FF_FFFF, t: 0.66 }, GradStop { color: 0xFF00_FFFF, t: 1.0 }];
    assert!(e.grad_conic([20.0, 10.0, 100.0, 100.0], 50.0, (70.0, 60.0), -1.2, core::f32::consts::TAU, ShapeKind::RRect, 0.0, &stops));
    assert!(e.grad_conic([130.0, 10.0, 100.0, 100.0], 50.0, (180.0, 60.0), 0.8, 4.0, ShapeKind::RRect, 0.0, &stops));
    add("grad_conic", e, idle, none, &[]);

    let mut e = enc();
    e.clear(0x1020_40FF);
    assert!(e.push());
    let keys = [(0.0f32, 0.0f32.to_bits(), 0u8), (200.0, 60.0f32.to_bits(), 0)];
    let alpha = [(0.0f32, 1.0f32.to_bits(), 0u8), (200.0, 0.5f32.to_bits(), 0)];
    assert!(e.timeline(4, 200.0, &[(0, &keys), (5, &alpha)]));
    e.rect(20.0, 40.0, 50.0, 40.0, 0xFFFF_FFFF, FillOpts::default());
    assert!(e.pop());
    add("timeline", e, idle, SceneFrame { space_age_ms: 100.0, ..none }, &["space=100"]);

    let mut e = enc();
    e.clear(0x2030_50FF);
    assert!(e.emitter([2, 2, 2], ParticleShape::Circle, BlendMode::SrcOver, 24, 0, [1000.0, 8.0, 0.0, 0.0], [0xFFFF_FFFF; 4], 0xFFFF, 0));
    add("emitter", e, idle, SceneFrame { key_age_ms: 300.0, ..none }, &["key=300"]);

    let mut e = enc();
    e.rect(0.0, 0.0, W, H, 0xFFFF_FFFF, FillOpts::default());
    e.rect(20.0, 20.0, 200.0, 80.0, 0x2040_80FF, FillOpts::default());
    assert!(e.transition(0, 0, 0, 100.0, 0.0, 0.0));
    add("transition_fade", e, idle, SceneFrame { appear_age_ms: 50.0, ..none }, &["appear=50"]);

    let mut e = enc();
    e.clear(0x1020_40FF);
    let sq = |x: f32| [(x, 20.0), (x + 70.0, 20.0), (x + 70.0, 90.0), (x, 90.0)];
    let verbs = [PATH_VERB_MOVE, PATH_VERB_LINE, PATH_VERB_LINE, PATH_VERB_LINE, PATH_VERB_CLOSE];
    assert!(e.path_ex_v3(0xFFFF_FFFF, PathExOpts::default(), &verbs, &sq(25.0), Some(6.0), Some((0x0000_00A0, 4.0, 5.0, 6.0)), None));
    let two: Vec<(f32, f32)> = sq(130.0).into_iter().take(4).collect();
    assert!(e.path_ex_v3(0xFFFF_FFFF, PathExOpts::default(), &verbs, &two, None, None, Some(&[(0xFF40_40FF, 0x4040_FFFF, 0.5)])));
    add("path_ex_tail", e, idle, none, &[]);
    out
}

fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).expect("an output directory"));
    std::fs::create_dir_all(&dir).expect("create the output directory");
    for c in cases() {
        let mut r = Rasterizer::new(W, H, SCALE, None);
        r.scene = c.scene;
        r.replay(&c.mdl, &c.frame).unwrap_or_else(|e| panic!("{}: {e:?}", c.name));
        let (w, h) = (r.width_px, r.height_px);
        let mut png = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().expect("png header");
            writer.write_image_data(&r.into_rgba8()).expect("png data");
            writer.finish().expect("png finish");
        }
        std::fs::write(dir.join(format!("{}.mdl", c.name)), &c.mdl).expect("write mdl");
        std::fs::write(dir.join(format!("{}.rust.png", c.name)), png).expect("write png");
        std::fs::write(dir.join(format!("{}.args", c.name)), c.args.join(" ")).expect("write args");
    }
}
