//! Wave 2 review fixes for C2/C8: a view's own `draw.ambient` meets the flicker gate, the env contrast gate sees the
//! return and space keys, `feel`/`env` lines refuse what they used to bend, and a THM without its FONT draws.

use meowpuut_kdl::builder::{BuildError, ThmCompileError, ThmCompileOptions};
use meowpuut_script::fold::ParamOverrides;
use meowpuut_script::Code;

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

fn theme(extra: &str) -> String {
    format!("{HEAD}{PALETTES}\n{extra}")
}

fn compile(src: &str) -> Result<Vec<u8>, ThmCompileError> {
    meowpuut_kdl::builder::compile_thm(src, &ParamOverrides::default(), ThmCompileOptions::default()).map(|c| c.bytes)
}

fn code_of(src: &str) -> Option<Code> {
    match compile(src) {
        Ok(_) => None,
        Err(ThmCompileError::Gate(g)) => Some(g.code),
        Err(ThmCompileError::Build(e)) => e.code(),
        Err(other) => panic!("{other}"),
    }
}

fn ambient_view(kind: &str, speed: f32) -> String {
    theme(&format!("view backdrop {{\n  draw.push()\n  draw.ambient(\"{kind}\", {{speed: {speed}}})\n  draw.rect(0, 0, 40, 40, #3E6B6855)\n  draw.pop()\n}}\n"))
}

#[test]
fn a_views_own_ambient_meets_the_flicker_gate() {
    assert_eq!(code_of(&ambient_view("pulse", 60.0)), Some(Code::EFlk001), "pulse 60 is ~29 flashes a second");
    assert_eq!(code_of(&ambient_view("flicker", 100.0)), Some(Code::EFlk001));
    assert_eq!(code_of(&ambient_view("pulse", 1.0)), None, "a slow pulse is fine");
    assert_eq!(code_of(&ambient_view("spin", 100.0)), None, "turning is not a flash");
}

#[test]
fn the_env_contrast_gate_sees_the_return_and_space_keys() {
    // Return: the pill's white text sits on the accent; an accent pick that is white is 1:1.
    assert_eq!(code_of(&theme("env {\n  weather rain: accent #FFFFFF\n}\n")), Some(Code::EEnv002));
    // The same with the text and the accent picked by different axes.
    assert_eq!(code_of(&theme("env {\n  weather rain: accent #FFFFFF\n  daypart night: pill #3E6B68 text #FFFFFF\n}\n")), Some(Code::EEnv002));
    // Space: the keys' text on a space fill of its own.
    assert_eq!(code_of(&theme("env {\n  daypart night: keys #333333 text #FFFFFF space #FFFFFF\n}\n")), Some(Code::EEnv002));
    // A dark accent keeps the return legend readable.
    assert_eq!(code_of(&theme("env {\n  weather rain: accent #1F3F3C\n}\n")), None);
}

#[test]
fn a_keys_pick_that_sets_the_accent_owns_the_accent() {
    let both = "env {\n  daypart night: keys #222222 text #FFFFFF accent #FF5500\n  weather rain: accent #4A6FA5\n}\n";
    assert_eq!(code_of(&theme(both)), Some(Code::EEnv001));
    // Alone it is kept: the pick names the accent group, so the night accent shows.
    assert_eq!(code_of(&theme("env {\n  daypart night: keys #222222 util #111111 text #FFFFFF accent #8A3A00\n}\n")), None);
}

#[test]
fn a_cue_index_is_a_small_whole_number() {
    let known = ThmCompileOptions { sounds: vec![([1; 32], 100)], ..ThmCompileOptions::default() };
    let snd = format!("snd:{}", "01".repeat(32));
    for bad in ["255", "300", "-1", "1.9", "NaN"] {
        let src = theme(&format!("feel {{\n  sound: {snd}\n  haptic: tap 0 0.5 0.5 0.02\n  cue: letter sound {bad}\n}}\n"));
        let r = meowpuut_kdl::builder::compile_thm(&src, &ParamOverrides::default(), known.clone());
        assert!(matches!(r, Err(ThmCompileError::Build(BuildError::ThemeLine { .. }))), "sound {bad}");
        let src = theme(&format!("feel {{\n  haptic: tap 0 0.5 0.5 0.02\n  cue: letter haptic {bad}\n}}\n"));
        let r = meowpuut_kdl::builder::compile_thm(&src, &ParamOverrides::default(), known.clone());
        assert!(matches!(r, Err(ThmCompileError::Build(BuildError::ThemeLine { .. }))), "haptic {bad}");
    }
    let ok = theme(&format!("feel {{\n  sound: {snd}\n  haptic: tap 0 0.5 0.5 0.02\n  cue: letter sound 0 haptic 0\n}}\n"));
    assert!(meowpuut_kdl::builder::compile_thm(&ok, &ParamOverrides::default(), known).is_ok());
}

fn font_file() -> Option<std::path::PathBuf> {
    ["/System/Library/Fonts/Supplemental/Arial.ttf", "/Library/Fonts/Arial.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"]
        .into_iter()
        .map(std::path::PathBuf::from)
        .find(|p| p.is_file())
}

/// A THM whose `FONT` is gone (a later version a reader leaves out, or cut): the theme is whole without it and is
/// drawn in the host's own type, not refused.
#[test]
fn a_thm_without_its_font_draws_in_the_system_type() {
    use meowpuut_kdl::builder::{build_keyboard_thm, compile_thm_with_font, ThmFont};
    use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
    use meowpuut_kdl::thm::{self, Tag, Writer};
    let Some(path) = font_file() else {
        eprintln!("not run: no font file found");
        return;
    };
    let font = ThmFont { face: std::fs::read(path).expect("font"), face_index: 0, legends: true, candidates: false, extra: Default::default() };
    let with = compile_thm_with_font(&theme(""), &ParamOverrides::default(), ThmCompileOptions::default(), Some(&font)).expect("compiles").bytes;
    let t = thm::open(&with).expect("opens");
    assert!(t.section(Tag::FONT).is_some());
    // The same sections, FONT written as a version this Core does not read.
    let mut w = Writer::default();
    for s in &t.index().sections {
        let (body, v) = t.section(s.tag).expect("section");
        let required = matches!(s.tag, Tag::MODL | Tag::LAYO | Tag::HINT);
        if s.tag == Tag::FONT {
            w.section_at(Tag::FONT, 9, false, body.to_vec());
        } else {
            w.section_at(s.tag, v, required, body.to_vec());
        }
    }
    let bytes = w.finish(0);
    let cut = thm::open(&bytes).expect("an unreadable optional section is left out, not fatal");
    assert!(cut.section(Tag::FONT).is_none());
    let mut layout = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("capture"), false);
    idle_bar(&mut layout);
    let drawn = build_keyboard_thm(&cut, &layout).expect("draws without FONT").mdl;
    let plain = build_keyboard_thm(&thm::open(&compile(&theme("")).expect("compiles")).expect("opens"), &layout).expect("draws").mdl;
    // Same list in size, and no run is set from the theme's atlas (`GLYPH_RUN atlas_id 2`): the system's type.
    assert_eq!(drawn.len(), plain.len());
    let mut at = meowpuut_script::drawlist::HEADER_LEN;
    while at < drawn.len() {
        let size = usize::from(u16::from_le_bytes([drawn[at + 2], drawn[at + 3]]));
        assert!(!(drawn[at] == meowpuut_script::drawlist::OP_GLYPH_RUN && drawn[at + 4 + 12] == 2), "a run from the atlas without an atlas");
        at += size;
    }
}

/// The legacy `metrics`/`row`/`marks` keys of every imported theme compile (C3 fixed this; kept as the regression).
#[test]
fn legacy_layout_keys_compile() {
    let src = theme("layout {\n  metrics: height +0pt gap 5pt / 9pt margin 5pt\n}\n");
    assert!(compile(&src).is_ok(), "{:?}", compile(&src).err().map(|e| e.to_string()));
}

/// Third-batch review: the flicker gate reads every variant of a view, not the light bake at the snapshot box.
#[test]
fn a_view_that_flickers_only_in_the_dark_is_refused() {
    let view = |cond: &str| theme(&format!("view backdrop {{\n  if {cond} {{\n    draw.push()\n    draw.ambient(\"pulse\", {{speed: 60}})\n    draw.rect(0, 0, 40, 40, #3E6B6855)\n    draw.pop()\n  }}\n}}\n"));
    assert_eq!(code_of(&view("device.scheme == \"dark\"")), Some(Code::EFlk001), "only the dark blob carries it");
    assert_eq!(code_of(&view("device.reduceMotion")), Some(Code::EFlk001), "only the reduce-motion blob carries it");
    assert_eq!(code_of(&view("box.w > 1200")), Some(Code::EFlk001), "only the widest boxes carry it");
}

#[test]
fn one_pick_that_sets_both_sides_of_the_return_legend_is_judged_together() {
    // Pill text and accent from the same (axis, value): each alone passes against the other's base, together 1:1.
    let both = "env {\n  daypart night: pill #767676 -> #767676 text #767676\n  daypart night: accent #767676\n}\n";
    assert_eq!(code_of(&theme(both)), Some(Code::EEnv002));
}

#[test]
fn the_keys_bottom_stop_is_judged_too() {
    assert_eq!(code_of(&theme("env {\n  daypart night: keys #FFFFFF -> #000000 text #000000\n}\n")), Some(Code::EEnv002));
}
