//! Fabric emitter snapshots: the functions of PET_OUTFIT §2.10 and OUTFITS
//! §1.6, lowered to the four targets and compared with the checked-in text
//! under `tests/golden/fabric/` (`MEW_BLESS=1` rewrites it). The same files
//! feed the GPU golden render (`tools/fabric_golden/`).
//!
//! The `outfit`/`fabric`/`wear` blocks are parsed by `pet.outfit`
//! (mew-outfit-core); until then each example keeps its `params` and `fn`s
//! verbatim and the fabric table names the bound functions.

use std::path::PathBuf;

use super::{emit_fabrics, Target};
use crate::ParamOverrides;

/// (fabric, color fn, relief fn).
type Binding = (&'static str, &'static str, Option<&'static str>);

/// (outfit, its params + fns, its fabrics).
const EXAMPLES: [(&str, &str, &[Binding]); 6] = [
    (
        "sweater",
        "params {
  stripe: color = #C8553D
  ground: color = #F1E6D2
}

fn stripes(uv: vec2, side: num) -> color {
  let band = step(0.5, fract(uv.y / 1.6))
  let base = mix(ground, stripe, band)
  return side > 0.5 ? shade(ground, -0.08) : base
}

fn rib(uv: vec2) -> num {
  return 0.5 + 0.5 * sin(uv.x * 3.14159 * 2.0 / 0.35)
}
",
        &[("knit", "stripes", Some("rib")), ("cuffKnit", "stripes", Some("rib"))],
    ),
    (
        "beret",
        "fn felt(uv: vec2) -> color { return mix(#5B6E8C, #66799A, noise2(uv * 0.8) * 0.5) }
fn nap(uv: vec2) -> num { return noise2(uv * 6.0) }
",
        &[("wool", "felt", Some("nap"))],
    ),
    (
        "scarf",
        "fn check(uv: vec2) -> color {
  let a = step(0.5, fract(uv.x / 2.0))
  let b = step(0.5, fract(uv.y / 2.0))
  return mix(#B8443A, #8E2F2A, 0.5 * (a + b))
}
fn twill(uv: vec2) -> num { return 0.5 + 0.5 * sin((uv.x + uv.y) * 18.0) }
",
        &[("plaid", "check", Some("twill"))],
    ),
    (
        "bow",
        "fn ribbon(uv: vec2, side: num) -> color { return side > 0.5 ? #D9B24A : #F0CC5C }
",
        &[("satin", "ribbon", None)],
    ),
    (
        "cape",
        "fn rain(uv: vec2, side: num) -> color { return side > 0.5 ? #E8E2D4 : #E3B23C }
fn dots(uv: vec2) -> color {
  let d = length(fract(uv / 1.2) - vec2(0.5))
  return mix(#F4F0E6, #E3B23C, step(0.22, d))
}
",
        &[("vinylShell", "rain", None), ("lining", "dots", None)],
    ),
    (
        "socks",
        "fn sock(panelUV: vec2) -> color { return panelUV.y > 0.78 ? #F2EEE6 : #7A9A6B }
fn rib(uv: vec2) -> num { return 0.5 + 0.5 * sin(uv.x * 6.28318 / 0.3) }
",
        &[("knit", "sock", Some("rib"))],
    ),
];

fn extension(t: Target) -> &'static str {
    match t {
        Target::Msl => "metal",
        Target::Agsl => "agsl",
        Target::Glsl => "glsl",
        Target::Godot => "gdshaderinc",
    }
}

#[test]
fn fabric_snapshots() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/fabric/src");
    let bless = std::env::var_os("MEW_BLESS").is_some();
    let mut stale = Vec::new();
    for (outfit, fns, fabrics) in EXAMPLES {
        let src = format!("@meow 8.0 for keyboard.theme\n\n{fns}");
        let program = crate::parse_view(&src, None).unwrap_or_else(|r| panic!("{outfit}: {r:?}"));
        let view = program.check().unwrap_or_else(|r| panic!("{outfit}: {r:?}"));
        let index = |name: &str| view.checked.globals.fns.iter().position(|f| f.name.name == name).expect("fabric fn exists");
        let table: Vec<(usize, Option<usize>)> = fabrics.iter().map(|(_, c, r)| (index(c), r.map(index))).collect();
        let lowered = emit_fabrics(&view.checked, &ParamOverrides::default(), &table).unwrap_or_else(|d| panic!("{outfit}: {d:?}"));
        for ((fabric, ..), text) in fabrics.iter().zip(&lowered) {
            assert!(text.kit.is_empty());
            for t in Target::FABRIC {
                let path = dir.join(format!("{outfit}_{fabric}.{}", extension(t)));
                if bless {
                    std::fs::create_dir_all(&dir).expect("create the snapshot folder");
                    std::fs::write(&path, text.source(t)).expect("write a snapshot");
                } else if std::fs::read_to_string(&path).ok().as_deref() != Some(text.source(t)) {
                    stale.push(path.display().to_string());
                }
            }
        }
    }
    assert!(stale.is_empty(), "fabric text differs (MEW_BLESS=1 rewrites): {stale:#?}");
}

#[test]
fn kit_reads_become_uniforms() {
    let src = "@meow 8.0 for keyboard.theme\n\nfn k(uv: vec2) -> color { return mix(kit.deck, kit.ink, step(0.5, uv.x)) }\n";
    let program = crate::parse_view(src, None).expect("parses");
    let view = program.check().expect("checks");
    let f = view.checked.globals.fns.iter().position(|f| f.name.name == "k").expect("k");
    let fabric = emit_fabrics(&view.checked, &ParamOverrides::default(), &[(f, None)]).expect("lowers").pop().expect("one");
    assert_eq!(fabric.kit, ["deck", "ink"]);
    assert!(fabric.godot.starts_with("uniform vec4 mew_kit_deck : source_color;\nuniform vec4 mew_kit_ink : source_color;\n"));
    assert!(fabric.glsl.contains("uniform vec4 mew_kit_deck;\n") && !fabric.msl.contains("uniform"));
    assert!(fabric.godot.contains("float mew_fabric_relief(vec2 uv, vec2 panel_uv, float panel, float side, float cat) {\n    return 0.0;"));
}

/// Dev diary `2026-12-06-theme-shader-nested-helper-missing`: a function that
/// only a helper calls (and the prelude helper it uses) must be in every
/// target's text, for shader programs and fabrics alike.
#[test]
fn helpers_called_by_helpers_are_emitted() {
    let src = "@meow 8.0 for keyboard.theme

fn leaf(q: vec2) -> num { return noise2(q * 4.0) }
fn mid(q: vec2) -> num { return leaf(q) * 0.5 }
fn deck(uv: vec2, time: num) -> vec4 { return vec4(vec3(mid(uv)), 1.0) }
fn cloth(uv: vec2) -> color { return mix(#203040, #405060, mid(uv)) }

deckShader { use deck }
";
    let program = crate::parse_view(src, None).expect("parses");
    let view = program.check().expect("checks");
    let emitted = super::emit(&view.checked, &ParamOverrides::default()).expect("lowers");
    let [deck] = emitted.as_slice() else { panic!("one deck shader, got {}", emitted.len()) };
    let cloth = view.checked.globals.fns.iter().position(|f| f.name.name == "cloth").expect("cloth");
    let fabric = emit_fabrics(&view.checked, &ParamOverrides::default(), &[(cloth, None)]).expect("lowers").pop().expect("one");
    for target in Target::ALL {
        for text in [deck.source(target), fabric.source(target)] {
            for defined in ["float f_leaf(", "float f_mid(", "float mew_h2(", "float mew_hash("] {
                assert_eq!(text.matches(defined).count(), 1, "{} text defines `{defined}` once:\n{text}", target.name());
            }
        }
    }
}
