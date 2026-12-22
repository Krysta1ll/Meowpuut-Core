//! Mew plan v2.1, C9: a theme's own type. The `FONT` section is cut from the font to the keyboard's characters, travels
//! in the THM, and legends and candidates the theme names are drawn from it (`GLYPH_RUN atlas_id 2`, MDL1 v3); a run
//! with a character outside the subset falls back to the system's type whole. Needs a font file on the machine.

use std::collections::BTreeSet;
use std::path::PathBuf;

use meowpuut_glyph::font::{BakeOptions, FontAtlas};
use meowpuut_kdl::builder::{bake_face, build_keyboard_thm, compile_thm, compile_thm_with_font, standard_codepoints, CandidateItem, LayoutState, ThmCompileOptions, ThmFont};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::thm::{self, Tag};
use meowpuut_script::drawlist::{validate_with_max_version, BudgetCfg, Encoder, HEADER_LEN, OP_GLYPH_RUN, OP_TEXT, VERSION_V3};
use meowpuut_script::fold::ParamOverrides;

const SOURCE: &str = include_str!("fixtures/thm/v1.meow");

fn font_file() -> Option<PathBuf> {
    [
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        "/Library/Fonts/Arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
}

fn phone() -> LayoutState {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("capture"), false);
    idle_bar(&mut l);
    l
}

/// (opcode, payload) of every op of an `MDL1` list.
fn ops(list: &[u8]) -> Vec<(u8, &[u8])> {
    let mut at = HEADER_LEN;
    let mut out = Vec::new();
    while at < list.len() {
        let size = usize::from(u16::from_le_bytes([list[at + 2], list[at + 3]]));
        out.push((list[at], &list[at + 4..at + size]));
        at += size;
    }
    out
}

fn atlas2_runs(list: &[u8]) -> usize {
    ops(list).into_iter().filter(|(op, p)| *op == OP_GLYPH_RUN && p[12] == 2).count()
}

fn texts(list: &[u8]) -> usize {
    ops(list).into_iter().filter(|(op, _)| *op == OP_TEXT).count()
}

#[test]
fn a_themes_own_type_is_baked_carried_and_drawn() {
    let Some(path) = font_file() else {
        eprintln!("not run: no font file found");
        return;
    };
    let face = std::fs::read(&path).unwrap();
    let font = ThmFont { face, face_index: 0, legends: true, candidates: true, extra: BTreeSet::new() };
    let plain = compile_thm(SOURCE, &ParamOverrides::default(), ThmCompileOptions::default()).unwrap();
    let themed = compile_thm_with_font(SOURCE, &ParamOverrides::default(), ThmCompileOptions::default(), Some(&font)).unwrap();

    // The section is in the THM, valid, and what the bake alone gives.
    let t = thm::open(&themed.bytes).expect("a THM with FONT opens");
    let tags: Vec<&str> = t.index().sections.iter().map(|s| s.tag.as_str()).collect();
    assert!(tags.contains(&"FONT") && tags.contains(&"ASST"), "{tags:?}");
    let (section, _) = t.section(Tag::FONT).unwrap();
    let (baked, missing) = bake_face(&font.face, 0, &standard_codepoints(), BakeOptions::default()).unwrap();
    assert_eq!(section, baked.section.as_slice(), "the compile carries the bake byte for byte");
    assert_eq!(themed.font_missing, missing);
    assert!(thm::open(&plain.bytes).unwrap().section(Tag::FONT).is_none());

    // Legends come from the atlas; the plain theme draws none from it and no key legend is TEXT any more.
    let mut layout = phone();
    layout.candidates = vec![
        CandidateItem { text: "ab".into(), x: 10.0, y: 6.0, w: 40.0, h: 34.0, selected: true, secondary: false },
        CandidateItem { text: "\u{8C93}ab".into(), x: 60.0, y: 6.0, w: 60.0, h: 34.0, selected: false, secondary: false },
    ];
    let drawn = build_keyboard_thm(&t, &layout).unwrap().mdl;
    // (Whether the rest of this list is valid v3 is C5a's: v3 moves particles to EMITTER.)
    assert_eq!(u16::from_le_bytes([drawn[4], drawn[5]]), 3);
    let plain_drawn = build_keyboard_thm(&thm::open(&plain.bytes).unwrap(), &layout).unwrap().mdl;
    assert_eq!(atlas2_runs(&plain_drawn), 0);
    assert!(atlas2_runs(&drawn) > layout.keys.len() / 2, "legends and the first candidate are atlas runs: {}", atlas2_runs(&drawn));
    // The candidate with a character outside the subset stays system text, whole.
    assert!(texts(&drawn) >= 1 && texts(&drawn) < texts(&plain_drawn), "{} vs {}", texts(&drawn), texts(&plain_drawn));

    // The labels hosts read aloud are the layout's, which a build never touches: same keys in, same labels out.
    let before: Vec<String> = layout.keys.iter().map(|k| k.label.clone()).collect();
    let _ = build_keyboard_thm(&t, &layout).unwrap();
    assert_eq!(before, layout.keys.iter().map(|k| k.label.clone()).collect::<Vec<_>>());

    // The snapshot stays a list an old replayer draws.
    assert!(meowpuut_kdl::builder::thm_snapshot(&t, false).is_some_and(|s| u16::from_le_bytes([s[4], s[5]]) <= 2));
}

#[test]
fn candidate_glyph_run_carries_configured_font_family_and_weight() {
    let Some(path) = font_file() else {
        eprintln!("not run: no font file found");
        return;
    };
    let face = std::fs::read(&path).unwrap();
    let font = ThmFont { face, face_index: 0, legends: true, candidates: true, extra: BTreeSet::new() };
    let src = "@meow 8.0 for keyboard.theme\ntype {\n  family: serif\n  weight: medium\n}\n";
    let themed = compile_thm_with_font(src, &ParamOverrides::default(), ThmCompileOptions::default(), Some(&font)).unwrap();
    let t = thm::open(&themed.bytes).unwrap();

    let mut layout = phone();
    layout.candidates = vec![
        CandidateItem { text: "ab".into(), x: 10.0, y: 6.0, w: 40.0, h: 34.0, selected: true, secondary: false },
        CandidateItem { text: "cd".into(), x: 60.0, y: 6.0, w: 40.0, h: 34.0, selected: false, secondary: false },
    ];
    let drawn = build_keyboard_thm(&t, &layout).unwrap().mdl;
    // Region 1 (candidate bar) emits before Region 2 (keys); first two `OP_GLYPH_RUN` ops are `"ab"` and `"cd"`.
    let cand_runs: Vec<(u8, u8)> = ops(&drawn)
        .into_iter()
        .filter(|(op, p)| *op == OP_GLYPH_RUN && p[12] == 2)
        .take(2)
        .map(|(_, p)| (p[13], p[14]))
        .collect();
    assert_eq!(cand_runs.len(), 2);
    assert_eq!(cand_runs[0], (2, 3), "selected candidate carries serif(2), semibold(3)");
    assert_eq!(cand_runs[1], (2, 2), "unselected candidate carries serif(2), medium(2)");
}

#[test]
fn atlas_2_needs_a_v3_list() {
    let mut enc = Encoder::new(320.0, 200.0, BudgetCfg::KEYBOARD_THEME);
    assert!(enc.glyph_run(17.0, 0xFF, 0, 2, 0, 1, 0, false, 0.0, &[(0x3105, 10.0, 40.0)]));
    let list = enc.finish();
    assert_eq!(u16::from_le_bytes([list[4], list[5]]), 3);
    validate_with_max_version(&list, 1 << 16, 64, VERSION_V3).expect("v3 takes atlas 2");
    assert!(validate_with_max_version(&list, 1 << 16, 64, 2).is_err(), "a v2 replayer refuses it");
    let mut enc = Encoder::new(320.0, 200.0, BudgetCfg::KEYBOARD_THEME);
    enc.glyph_run(17.0, 0xFF, 0, 1, 0, 1, 0, false, 0.0, &[(0x41, 10.0, 40.0)]);
    assert_eq!(u16::from_le_bytes([enc.finish()[4], 0]), 1);
}

#[test]
fn a_font_that_is_not_one_fails_the_compile() {
    let font = ThmFont { face: vec![0u8; 64], face_index: 0, legends: true, candidates: false, extra: BTreeSet::new() };
    let e = compile_thm_with_font(SOURCE, &ParamOverrides::default(), ThmCompileOptions::default(), Some(&font)).unwrap_err();
    assert!(e.to_string().starts_with("font:"), "{e}");
}

#[test]
fn a_font_atlas_in_a_thm_is_a_valid_font_section() {
    // The section the THM reader checks is the section the glyph crate parses.
    let Some(path) = font_file() else { return };
    let (baked, _) = bake_face(&std::fs::read(path).unwrap(), 0, &standard_codepoints(), BakeOptions::default()).unwrap();
    assert_eq!(FontAtlas::parse(&baked.section).unwrap(), baked.atlas);
}
