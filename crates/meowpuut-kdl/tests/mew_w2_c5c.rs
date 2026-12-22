//! Wave-2 batch 8 (privacy): in a sensitive field (`LayoutState.sensitive`) the finished list holds nothing that follows
//! a hit or a key, whoever wrote it (`meowpuut_script::drawlist::sensitive`). One test for each way it used to leak.

use meowpuut_kdl::builder::{build_keyboard, compile_thm, BuildError, LayoutState, MotionFrame, MotionMeasure, ThemeSource, ThmCompileError, ThmCompileOptions};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_script::drawlist::{OpIter, OP_ANIM_AMBIENT, OP_ANIM_KEY, OP_ANIM_TELEMETRY};
use meowpuut_script::fold::ParamOverrides;

const BASE: &str = "@meow 8.0 for keyboard.theme

surface {
  material: enamel 72%
  glass: cloud soft
}

palette light {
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

fn phone(sensitive: bool) -> LayoutState {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle capture"), false);
    idle_bar(&mut l);
    l.sensitive = sensitive;
    l.effects_tier = 2;
    l
}

fn build(extra: &str, sensitive: bool) -> Vec<u8> {
    let src = format!("{BASE}{extra}");
    build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &phone(sensitive)).expect("builds")
}

fn ops(mdl: &[u8]) -> Vec<(u8, u8, Vec<u8>)> {
    let (_, it) = OpIter::new_checked(mdl, 1 << 20, u16::MAX).expect("valid");
    it.map(|o| (o.opcode, o.flags, o.payload.to_vec())).collect()
}

fn f(p: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(p[at..at + 4].try_into().unwrap())
}

/// hole 2: a version-2 theme's press particles ride on `ANIM_KEY` flags and `ANIM_TELEMETRY`'s particle fields.
#[test]
fn version_two_press_particles_are_gone_in_a_password_field() {
    let particles = "effects {\n  particles: petal density 1.0x\n}\n";
    let open = ops(&build(particles, false));
    assert!(open.iter().any(|(op, flags, _)| *op == OP_ANIM_KEY && *flags & 0x1F != 0), "particles on a normal field");
    assert!(open.iter().any(|(op, _, p)| *op == OP_ANIM_TELEMETRY && (p[3] != 0 || f(p, 20) != 0.0)));
    let shut = ops(&build(particles, true));
    assert!(shut.iter().filter(|(op, ..)| *op == OP_ANIM_KEY).all(|(_, flags, _)| *flags & 0x1F == 0));
    assert!(shut.iter().filter(|(op, ..)| *op == OP_ANIM_TELEMETRY).all(|(_, _, p)| p[3] == 0 && f(p, 20) == 0.0));
}

/// hole 3: the author's own views (backdrop, overlay, key views) are appended as they are written.
#[test]
fn an_authors_view_cannot_aim_at_the_last_tap_in_a_password_field() {
    let aim = "draw.push()\n  draw.ambient(\"aim\", {bind: \"lastHit\", amp: 1.0, px: 60, py: 60})\n  draw.rect(50, 50, 20, 4, #FF0000)\n  draw.pop()\n";
    let views = format!("view overlay {{\n  {aim}}}\nview backdrop {{\n  {aim}}}\nview keycap {{\n  {aim}}}\n");
    let swing = |mdl: &[u8]| ops(mdl).into_iter().filter(|(op, _, p)| *op == OP_ANIM_AMBIENT && p[0] == 12).map(|(_, _, p)| f(&p, 16)).collect::<Vec<_>>();
    let open = swing(&build(&views, false));
    assert!(open.len() >= 3 && open.iter().all(|&a| a == 1.0), "{open:?}: the needle swings on a normal field");
    let shut = swing(&build(&views, true));
    assert_eq!(shut.len(), open.len(), "the needle is still drawn, at rest");
    assert!(shut.iter().all(|&a| a == 0.0), "{shut:?}");
}

/// The same views with another signal bound to a level or a scroll: unbound, at what no hit draws.
#[test]
fn any_ambient_bound_to_the_last_tap_is_unbound() {
    let view = "view overlay {\n  draw.push()\n  draw.ambient(\"level\", {bind: \"lastHit\", amp: 1.0})\n  draw.rect(0, 0, 4, 20, #FF0000)\n  draw.pop()\n  draw.push()\n  draw.ambient(\"scroll\", {bind: \"lastHit\", react: 2.0})\n  draw.rect(0, 0, 4, 20, #00FF00)\n  draw.pop()\n}\n";
    let shut = ops(&build(view, true));
    let ambients: Vec<_> = shut.iter().filter(|(op, ..)| *op == OP_ANIM_AMBIENT).collect();
    assert_eq!(ambients.len(), 2);
    assert!(ambients.iter().all(|(_, _, p)| p[1] == 0 && f(p, 24) == 0.0));
}

const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn motion_theme(tail: &str) -> String {
    format!("{BASE}surface {{\n  motionBg: img:{SHA} webp {tail} px 480 300\n}}\n")
}

/// batch 8, motionBg 1: `delta nan%` used to pass the gate at any rate.
#[test]
fn a_non_finite_motion_bg_number_is_refused_when_it_is_read() {
    for tail in ["fps 60 delta nan%", "fps 60 delta nan", "fps nan delta 5%", "scrim nan%"] {
        let src = motion_theme(tail);
        let r = build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &phone(false));
        assert!(matches!(r, Err(BuildError::ThemeLine { .. })), "{tail}: {:?}", r.map(|l| l.len()));
    }
}

/// batch 8, motionBg 2: the gate reads the asset's measured frames; the author's `fps` and `delta` are for display.
#[test]
fn the_gate_judges_the_measured_frames_and_not_the_declared_numbers() {
    let src = motion_theme("fps 2 delta 0%");
    let sha = {
        let mut out = [0u8; 32];
        out.fill(0xAA);
        out
    };
    let compile = |measure: Option<MotionMeasure>| {
        let opts = ThmCompileOptions { motion_bg: measure.map(|m| vec![(sha, m)]).unwrap_or_default(), ..ThmCompileOptions::default() };
        compile_thm(&src, &ParamOverrides::default(), opts)
    };
    let frames = |steps: &[(f32, f32)]| MotionMeasure { frames: steps.iter().map(|&(delay_ms, luminance)| MotionFrame { delay_ms, luminance }).collect() };
    // declared "2 fps, 0 %", measured a 10 Hz black/white strobe: refused
    assert!(matches!(compile(Some(frames(&[(50.0, 0.0), (50.0, 1.0)]))), Err(ThmCompileError::Gate(_))));
    // nothing measured: refused
    assert!(matches!(compile(None), Err(ThmCompileError::Gate(_))));
    // measured gentle (one flash a second): compiles, whatever was declared
    let ok = compile(Some(frames(&[(500.0, 0.2), (500.0, 0.9)])));
    assert!(ok.is_ok(), "{:?}", ok.err());
    let loud = motion_theme("fps 60 delta 100%");
    let gentle = ThmCompileOptions { motion_bg: vec![(sha, frames(&[(500.0, 0.2), (500.0, 0.9)]))], ..ThmCompileOptions::default() };
    assert!(compile_thm(&loud, &ParamOverrides::default(), gentle).is_ok(), "a loud declaration over gentle frames is not judged");
}

// --- what the hit-following rigs and scenes write, run through the one filter on their own ---

use meowpuut_script::drawlist::{sensitive::strip_hit_following, OP_TIMELINE};

/// Every op of `list` that still follows a hit, as words (empty = nothing does).
fn hit_following(list: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    for (op, _, p) in ops(list) {
        match op {
            OP_ANIM_AMBIENT => {
                let (kind, bind, lo, hi) = (p[0], p[1], f(&p, 12), f(&p, 16));
                if (kind == 12 && hi != 0.0) || ((kind == 13 && bind == 7 || kind == 14) && hi != lo) || (!matches!(kind, 12..=14) && bind == 7) {
                    out.push(format!("ambient {kind} on bind {bind}"));
                }
            }
            OP_TIMELINE if (1..=3).contains(&p[3]) => out.push(format!("timeline origin {}", p[3])),
            _ => {}
        }
    }
    out
}

/// `rigs`/`scene` themes the C5b line writes, each of which moves with the newest hit on a normal field. Each one: the
/// list really has the hit-following op (the test bites), and the one filter leaves none.
#[test]
fn every_rig_and_scene_that_follows_a_hit_is_at_rest_after_the_filter() {
    let cases: [(&str, &str, &str); 6] = [
        ("gaugeDial needle (dial, lastHit)", "rigs {\n  gaugeDial bind lastKeyXY\n}\n", "ambient 13 on bind 7"),
        ("eqBars (near)", "rigs {\n  eqBars bind lastKeyXY\n}\n", "ambient 14 on bind 0"),
        ("typewriterRig hammer (aim) and rods (near)", "effects {\n  scene: typewriterRig\n}\n", "ambient 12 on bind 7"),
        ("inkWash (timeline origin 3)", "effects {\n  scene: inkWash\n}\n", "timeline origin 3"),
        ("waterPond (timeline origin 3)", "effects {\n  scene: waterPond\n}\n", "timeline origin 3"),
        ("searchlight (aim)", "rigs {\n  searchlight bind lastKeyXY at 50% 80%\n}\n", "ambient 12 on bind 7"),
    ];
    for (name, theme, expect) in cases {
        let mut list = build(theme, false);
        let before = hit_following(&list);
        assert!(before.iter().any(|w| w == expect), "{name}: the normal list should hold `{expect}`, it holds {before:?}");
        strip_hit_following(&mut list).expect("walks");
        assert!(hit_following(&list).is_empty(), "{name}: still follows a hit: {:?}", hit_following(&list));
        // and the keyboard built for a sensitive field is the same list, whichever way it got there
        let sensitive = build(theme, true);
        assert!(hit_following(&sensitive).is_empty(), "{name}: a sensitive field's list");
    }
}
