//! Plan C4a, the language front end: a theme's `layout {}` lines compile into `LAYO` (schema 1) and the layout solve of
//! the opened THM reads them; a line the grammar refuses is a compile error with its line.

use meowpuut_kdl::builder::{compile_thm, layout_theme_of_thm, ThmCompileError, ThmCompileOptions};
use meowpuut_kdl::layout::mli::{DeckPlan, FLAG_MIMIMO, FLAG_MOMO};
use meowpuut_kdl::layout::{mly, resolve, Idiom, LayoutInput, RowAlign, Slot, SlotClass, SlotRole};
use meowpuut_kdl::thm;
use meowpuut_script::ParamOverrides;

fn source(layout: &str) -> String {
    format!("@meow 8.0 for keyboard.theme\n\nlayout {{\n{layout}\n}}\n")
}

fn page() -> LayoutInput {
    let mut slots = Vec::new();
    for row in 0..3u8 {
        for col in 0..6u8 {
            slots.push(Slot { row, col, role: SlotRole::Character, class: SlotClass::Plain, required: true, enabled: true, has_menu: false, align: RowAlign::Centered, units: 1.0 });
        }
    }
    LayoutInput {
        host: None,
        view_w: 393.0,
        avail_h: 600.0,
        scale: 3.0,
        text_scale: 1.0,
        height_pref: 1.0,
        safe_left: 0.0,
        safe_right: 0.0,
        safe_bottom: 0.0,
        page_id: 0,
        idiom: Idiom::Phone,
        deck_plan: DeckPlan::Default,
        rows: 3,
        base_rows: 3,
        reference_columns: 6,
        flags: FLAG_MIMIMO | FLAG_MOMO,
        slots,
    }
}

fn compile(layout: &str) -> Result<Vec<u8>, ThmCompileError> {
    compile_thm(&source(layout), &ParamOverrides::default(), ThmCompileOptions::default()).map(|c| c.bytes)
}

#[test]
fn the_layout_block_rides_in_layo_and_the_opened_thm_solves_with_it() {
    let plain = compile("  metrics: height +0pt").expect("compiles");
    let split = compile("  metrics: height +0pt\n  deck: split 30%\n  bar: line 40\n  for keypad {\n    deck: keypad\n  }").expect("compiles");
    assert_ne!(plain, split, "the rules are in the THM");
    let (plain, split) = (thm::open(&plain).expect("opens"), thm::open(&split).expect("opens"));
    let (tp, ts) = (layout_theme_of_thm(&plain).expect("theme"), layout_theme_of_thm(&split).expect("theme"));
    assert!(tp.spec.is_none() && ts.spec.is_some());
    let input = page().encode();
    let (a, b) = (resolve(&input, &tp).expect("solves"), resolve(&input, &ts).expect("solves"));
    // The split deck leaves a gap in the middle that the apps' grid does not.
    let across = |l: &meowpuut_kdl::layout::Layout| l.keys[3].cx - l.keys[2].cx;
    assert!(across(&a) < 80.0 && across(&b) > 150.0, "{} vs {}", across(&a), across(&b));
    assert!((b.bar[3] - 40.0).abs() < 1e-3, "bar: line 40 is the glass height");
    mly::decode(&mly::encode(&b)).expect("legal wire form");
}

#[test]
fn the_front_end_refuses_what_the_grammar_refuses() {
    let line = |e: ThmCompileError| match e {
        ThmCompileError::Layout { line, what } => (line, what),
        other => panic!("{other:?}"),
    };
    // The block opens on line 3 of `source`; its first line is line 4.
    let (n, what) = line(compile("  deck: spiral").unwrap_err());
    assert_eq!(n, 4);
    assert!(what.contains("spiral"), "{what}");
    assert_eq!(line(compile("  metrics: height +0pt\n  place slot=0.0: 1 2 3").unwrap_err()).0, 5);
    // E-LAY-015: a height out of range, or inside a `for` block.
    assert!(compile("  height: 150%").is_err());
    assert!(compile("  for pad {\n    height: 110%\n  }").is_err());
    assert!(compile("  height: 104% min 90% max 130%").is_ok());
}

#[test]
fn a_for_form_scope_in_a_layout_block_is_not_a_generator() {
    let src = source("  deck: grid\n  for keypad {\n    deck: keypad\n    chevron: none\n  }\n  height: 104%");
    let parsed = meowpuut_script::parse(&src);
    assert!(parsed.report.diagnostics.is_empty(), "{:?}", parsed.report.diagnostics.iter().map(|d| (d.code, d.message.clone())).collect::<Vec<_>>());
}
