//! Plan C4b: the layout function `layout keys(k)`, the validation matrix of LAYOUT.md §8, the heights of each form
//! (D1), and the corpus of good and bad layouts whose error codes must match one by one.

#[path = "common/layout_pages.rs"]
mod layout_pages;

use std::collections::BTreeSet;
use std::path::Path;

use meowpuut_kdl::layout::compile::{compile, Compiled, Source};
use meowpuut_kdl::layout::keysfn::{Budget, KeysFn, PageSpec, EVAL_FUEL, THEME_FUEL};
use meowpuut_kdl::layout::matrix::Matrix;
use meowpuut_kdl::layout::mli::{DeckPlan, Idiom, LayoutInput};
use meowpuut_kdl::layout::spec::{Len, ShapeSpec};
use meowpuut_kdl::layout::{resolve, HeightForm, HeightRule, Heights, LayoutCode, LayoutError, LayoutTheme};

/// The matrix the corpus runs: the narrowest phone, a landscape phone and a pad, both text scales, two candidate
/// samples (the full matrix is `Matrix::full()`; it is the app's import and save check, not a unit test's).
fn matrix() -> Matrix {
    Matrix {
        widths: vec![(Idiom::Phone, 320.0, DeckPlan::Default), (Idiom::Landscape, 852.0, DeckPlan::Default), (Idiom::Pad, 744.0, DeckPlan::Default)],
        samples: vec![8, 64],
        ..Matrix::full()
    }
}

/// The pages the corpus is solved on: letters, Zhuyin (five rows), symbols, the nine-key pad.
fn corpus_pages() -> Vec<LayoutInput> {
    ["pinyin", "zhuyin", "pinyin-symbols1", "ninekey"].iter().map(|n| layout_pages::page(n)).collect()
}

// ---- the corpus --------------------------------------------------------------------------------------------------------

struct Case {
    name: String,
    layout: Option<String>,
    keys: Option<String>,
    params: Vec<(String, f64)>,
    ops_per_key: Option<u32>,
    errors: BTreeSet<String>,
    warnings: BTreeSet<String>,
}

/// The text between the braces of the block that starts with `head` at the start of a line.
fn block(text: &str, head: &str) -> Option<String> {
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with(head) && !line.trim_start().starts_with("//") {
            let open = at + line.find('{')?;
            let mut depth = 0;
            let mut end = None;
            for (i, c) in text[open..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(open + i);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            return Some(text[open + 1..end?].to_string());
        }
        at += line.len();
    }
    None
}

fn list(v: &str) -> BTreeSet<String> {
    v.split(',').map(str::trim).filter(|s| !s.is_empty() && *s != "ok" && *s != "none").map(str::to_string).collect()
}

fn corpus() -> Vec<Case> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/layout-corpus");
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())).flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "layout")).collect();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).expect("read");
            let mut case = Case {
                name: path.file_stem().expect("name").to_string_lossy().into_owned(),
                layout: block(&text, "layout {"),
                keys: block(&text, "layout keys(k)"),
                params: Vec::new(),
                ops_per_key: None,
                errors: BTreeSet::new(),
                warnings: BTreeSet::new(),
            };
            for line in text.lines() {
                let Some(rest) = line.trim().strip_prefix("//") else { continue };
                let rest = rest.trim();
                if let Some(v) = rest.strip_prefix("expect:") {
                    case.errors = list(v);
                } else if let Some(v) = rest.strip_prefix("warn:") {
                    case.warnings = list(v);
                } else if let Some(v) = rest.strip_prefix("params:") {
                    case.params = v.split(',').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().parse().expect("number"))).collect();
                } else if let Some(v) = rest.strip_prefix("ops_per_key:") {
                    case.ops_per_key = Some(v.trim().parse().expect("number"));
                }
            }
            case
        })
        .collect()
}

fn run(case: &Case) -> Compiled {
    let src = Source { layout: case.layout.as_deref(), keys: case.keys.as_deref(), params: case.params.clone(), ops_per_key: case.ops_per_key };
    compile(&src, &corpus_pages(), &matrix())
}

#[test]
fn the_corpus_error_codes_match_one_by_one() {
    let cases = corpus();
    let bad = cases.iter().filter(|c| !c.errors.is_empty()).count();
    assert!(cases.len() >= 30, "the corpus has {} layouts, the acceptance wants 30", cases.len());
    assert!(bad >= 12 && cases.len() - bad >= 10, "{bad} bad and {} good layouts: both kinds are needed", cases.len() - bad);
    let mut wrong = Vec::new();
    for case in &cases {
        let got = run(case);
        let errors: BTreeSet<String> = got.error_codes().into_iter().map(str::to_string).collect();
        let warnings: BTreeSet<String> = got.warning_codes().into_iter().map(str::to_string).collect();
        if errors != case.errors || warnings != case.warnings {
            wrong.push(format!(
                "{}: expected errors {:?} warnings {:?}, got errors {errors:?} warnings {warnings:?}\n    {}",
                case.name,
                case.errors,
                case.warnings,
                got.diags.iter().take(4).map(|d| format!("{} (line {}) {}", d.code, d.line, d.detail)).collect::<Vec<_>>().join("\n    ")
            ));
        }
    }
    assert!(wrong.is_empty(), "{} of {} layouts differ:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

// ---- the function ------------------------------------------------------------------------------------------------------

fn pages() -> Vec<PageSpec> {
    layout_pages::pages().into_iter().map(|p| PageSpec { page_id: p.page_id, slots: p.slots }).collect()
}

fn parse(body: &str) -> KeysFn {
    KeysFn::parse(body).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a_function_is_expanded_over_the_inputs_it_reads_only() {
    let by_class = parse("if k.class == space { size: 1.2u, 1row } else { size: 1u, 1row }");
    let t = by_class.expand(&pages(), &[], &mut Budget::default()).expect("expands");
    assert_eq!(by_class.reads().names(), ["class"]);
    // One entry for each class the pages have, however many keys, pages and widths there are.
    assert!(t.len() <= 9 && t.len() >= 5, "{} entries", t.len());
    assert_eq!(t.distinct(), 2, "two different outputs, stored once each");
    let by_step = parse("size: 1u + 0.1u * k.text_step, 1row");
    assert_eq!(by_step.reads().names(), ["text_step"]);
    assert_eq!(by_step.expand(&pages(), &[], &mut Budget::default()).expect("expands").len(), 7);
    let by_width = parse("breakpoints 360 400 440\nsize: 1u + 0.1u * k.bp, 1row");
    assert_eq!(by_width.expand(&pages(), &[], &mut Budget::default()).expect("expands").len(), 4);
    let nothing = parse("size: 1u, 1row");
    assert_eq!(nothing.expand(&pages(), &[], &mut Budget::default()).expect("expands").len(), 1);
}

#[test]
fn the_function_s_output_reaches_the_solved_page_and_a_place_slot_beats_it() {
    let f = parse("if k.role == accent { shape: pill }\nlegend: 0.5");
    let table = f.expand(&pages(), &[], &mut Budget::default()).expect("expands");
    let input = layout_pages::page("pinyin");
    let theme = LayoutTheme { keys: Some(table), ..LayoutTheme::default() };
    let with = resolve(&input.encode(), &theme).expect("solves");
    let without = resolve(&input.encode(), &LayoutTheme::default()).expect("solves");
    let pill = with.keys.iter().zip(&without.keys).filter(|(a, b)| (a.shape, a.shape_param) != (b.shape, b.shape_param)).count();
    assert!(pill >= 1, "the return key (accent) is drawn as a pill");
    assert!(with.keys.iter().all(|k| k.style != 0xFFFF), "every key got a legend scale");
    assert_ne!(with.layout_id, without.layout_id, "the table is part of the page's identity");
}

#[test]
fn a_function_computes_with_lengths_loops_and_parameters() {
    let f = parse(
        "param lift in 0..4 = 2\nlet base = 0.5row\nvar x = 0u\nfor i in 0..k.col { x = x + 0.1u }\nplace: x, base * (1 + params.lift), 1u, 1row rot 3 z 2",
    );
    let out = f.eval(&meowpuut_kdl::layout::keysfn::Inputs { col: 4, ..Default::default() }, &[2.0], &mut Budget::default()).expect("evaluates");
    let p = out.place.expect("a place");
    assert_eq!((p.x, p.z), (Len::U(0.4), 2));
    assert_eq!(p.y, Len::Row(1.5));
    assert_eq!(f.bake_params(&[("lift".into(), 9.0)]).expect_err("out of range").code, "E-SLT-001");
    assert_eq!(out.shape, None::<ShapeSpec>);
}

#[test]
fn a_function_over_its_fuel_is_a_typed_error_and_never_a_panic() {
    // The static bound refuses it before it runs.
    let e = KeysFn::parse("for i in 0..100 { for j in 0..100 { for q in 0..100 { size: 1u, 1row } } }").expect_err("over the bound");
    assert_eq!(e.code, "E-BUD-001");
    // A theme's total is spent by evaluations that are each within their own bound.
    let f = parse("var x = 0\nfor i in 0..4000 { x = x + i }\nsize: 1u, 1row");
    assert!(f.fuel_bound <= EVAL_FUEL);
    let mut budget = Budget { used: 0, limit: 60_000 };
    let mut failed = None;
    for col in 0..40 {
        if let Err(e) = f.eval(&meowpuut_kdl::layout::keysfn::Inputs { col, ..Default::default() }, &[], &mut budget) {
            failed = Some(e);
            break;
        }
    }
    assert_eq!(failed.expect("the theme's fuel ran out").code, "E-BUD-001");
    assert!(THEME_FUEL > EVAL_FUEL);
    // Token soup, deep nesting and long lines: an error or a result, nothing else.
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let words = ["if", "else", "for", "in", "let", "var", "place:", "size:", "k.row", "k.col", "k.class", "space", "1u", "2row", "3", "(", ")", "{", "}", ",", "..", "+", "-", "*", "/", "==", "&&", "\n", "min(", "select(", "params.x", "@tok", "%", "10%", "//"];
    for _ in 0..400 {
        let mut src = String::new();
        for _ in 0..60 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            src.push_str(words[(seed >> 33) as usize % words.len()]);
            src.push(' ');
        }
        let _ = KeysFn::parse(&src);
    }
    let deep = format!("size: {}1u{}, 1row", "(".repeat(200), ")".repeat(200));
    assert_eq!(KeysFn::parse(&deep).expect_err("too deep").code, "E-LIM-003");
}

#[test]
fn the_table_has_one_wire_form_for_one_function() {
    let f = parse("breakpoints 360 400\nif k.bp > 0 && k.edge == first { size: 1.1u, 1row }\nshape: rrect 6");
    let a = f.expand(&pages(), &[], &mut Budget::default()).expect("expands");
    let b = f.expand(&pages(), &[], &mut Budget::default()).expect("expands");
    assert_eq!(a.encode(), b.encode());
    assert!(a.encode().starts_with(b"KFN1"));
}

// ---- heights (D1) ------------------------------------------------------------------------------------------------------

fn rule(n: f32, min: f32, max: f32) -> Heights {
    Heights { ime: HeightRule { n, min, max }, ..Heights::default() }
}

fn at(page: &str, view_w: f32, idiom: Idiom, pref: f32) -> LayoutInput {
    LayoutInput { view_w, idiom, height_pref: pref, ..layout_pages::page(page) }
}

#[test]
fn the_pages_of_one_input_method_have_one_height_and_the_forms_may_differ() {
    let theme = LayoutTheme {
        heights: Heights { nine_key: Some(HeightRule { n: 112.0, min: 90.0, max: 130.0 }), float: Some(HeightRule { n: 92.0, min: 80.0, max: 110.0 }), ..rule(104.0, 90.0, 130.0) },
        ..LayoutTheme::default()
    };
    let h = |page: &str| {
        let l = resolve(&at(page, 393.0, Idiom::Phone, 1.0).encode(), &theme).expect("solves");
        (l.wanted_h, l.min_h)
    };
    // Letters, English, symbols: one height. Zhuyin's pages: one (five-row) height.
    assert_eq!(h("pinyin"), h("english"));
    assert_eq!(h("pinyin"), h("pinyin-symbols1"));
    assert_eq!(h("zhuyin"), h("zhuyin-english"));
    assert_eq!(h("zhuyin"), h("zhuyin-symbols1"));
    // The nine-key pad is its own form, with its own rule.
    let (pinyin, nine) = (h("pinyin"), h("ninekey"));
    assert!((nine.0 / pinyin.0 - 1.12 / 1.04).abs() < 0.01, "nine-key is {} of the letters' height", nine.0 / pinyin.0);
    // The number pad is not the nine-key form (§2.5: only page 0x0004 is): it follows the letters' rule.
    assert_eq!(h("ninekey-numbers"), h("pinyin"));
    let float = resolve(&at("pinyin", 320.0, Idiom::Float, 1.0).encode(), &theme).expect("solves");
    let phone = resolve(&at("pinyin", 320.0, Idiom::Phone, 1.0).encode(), &theme).expect("solves");
    assert!((float.wanted_h / phone.wanted_h - 0.92 / 1.04).abs() < 0.01);
}

#[test]
fn a_height_stays_within_80_to_140_percent_whatever_the_user_asks() {
    let default_h = resolve(&at("pinyin", 393.0, Idiom::Phone, 1.0).encode(), &LayoutTheme::default()).expect("solves").wanted_h;
    for (n, min, max) in [(100.0, 80.0, 140.0), (140.0, 80.0, 140.0), (80.0, 80.0, 140.0), (120.0, 100.0, 125.0)] {
        for pref in [0.8f32, 0.9, 1.0, 1.2, 1.4] {
            let theme = LayoutTheme { heights: rule(n, min, max), ..LayoutTheme::default() };
            let l = resolve(&at("pinyin", 393.0, Idiom::Phone, pref).encode(), &theme).expect("solves");
            let p = f64::from(l.wanted_h) / f64::from(default_h) * 100.0;
            assert!(p >= f64::from(min) - 0.2 && p <= f64::from(max) + 0.2, "{n}/{min}/{max} × {pref} gave {p:.1} %");
            assert!(p >= 79.8 && p <= 140.2, "{p:.1} % is outside 80–140");
            assert!((f64::from(l.min_h) / f64::from(default_h) * 100.0 - f64::from(min)).abs() < 0.3, "min_h follows `min`");
        }
    }
    // The app's own preference is checked at the boundary, not clamped.
    let bad = resolve(&at("pinyin", 393.0, Idiom::Phone, 1.5).encode(), &LayoutTheme::default());
    assert!(matches!(bad, Err(LayoutError::Input("height_pref"))));
    // E-LAY-015: what a theme may write.
    for (h, ok) in [(rule(150.0, 80.0, 140.0), false), (rule(100.0, 110.0, 140.0), false), (rule(100.0, 80.0, 90.0), false), (rule(79.0, 79.0, 140.0), false), (rule(104.0, 90.0, 130.0), true)] {
        assert_eq!(h.check().is_ok(), ok, "{h:?}");
    }
    assert_eq!(Heights { in_for_block: true, ..Heights::default() }.check(), Err(LayoutCode::E015));
    assert_eq!(meowpuut_kdl::layout::height_form(&at("ninekey", 393.0, Idiom::Phone, 1.0)), HeightForm::NineKey);
}

#[test]
fn the_candidate_text_scale_moves_the_candidates_and_never_the_keys() {
    use meowpuut_kdl::layout::keysfn::text_step;
    use meowpuut_kdl::layout::mlc::{self, CellIn, CellKind, CellRequest};
    // A theme whose key legends read `k.text_step`: MLI1.text_scale is the key text, so it moves them.
    let table = parse("legend: 1 - 0.04 * k.text_step").expand(&pages(), &[], &mut Budget::default()).expect("expands");
    let theme = LayoutTheme { keys: Some(table), ..LayoutTheme::default() };
    let at = |scale: f32| resolve(&LayoutInput { text_scale: scale, ..layout_pages::page("pinyin") }.encode(), &theme).expect("solves");
    let legends = |l: &meowpuut_kdl::layout::Layout| l.keys.iter().map(|k| l.styles[usize::from(k.style)].legend_q8).collect::<Vec<_>>();
    let page = at(1.0);
    assert_ne!((text_step(1.0), legends(&page)), (text_step(1.2), legends(&at(1.2))), "the rule reads the key text step");
    // Candidates at 較大 over keys at 標準: MLC1 carries the candidates' 1.2, MLI1 stays at 1.0, so the keys (and their
    // text_step) are the 標準 page's, byte for byte, whatever the candidates are laid out at.
    let before = mly_bytes(&page);
    let cells = |scale: f32| {
        let req = CellRequest { surface: 0, text_scale: scale, cells: vec![CellIn { kind: CellKind::Cand, flags: 0, natural_em: 2.0 }] };
        mlc::resolve(&page, &req.encode(), &theme).expect("lays out").cells[0].label_pt
    };
    let (smallest, small, legacy, large) = (cells(0.72), cells(0.85), cells(0.0), cells(1.2));
    assert!(smallest < small && small < legacy && legacy < large, "{smallest} {small} {legacy} {large}");
    assert_eq!(legacy, cells(1.0), "0 follows MLI1.text_scale, as hosts before the field did");
    assert_eq!(legacy, page.cell_plan.as_ref().expect("cell plan").font);
    assert!(mly_bytes(&page) == before, "laying out the candidates leaves the keys alone");
    // The bad values a host could send are refused, not clamped.
    for bad in [0.4f32, 3.5, f32::NAN, -1.0] {
        let mut b = CellRequest { surface: 0, text_scale: 1.0, cells: vec![CellIn { kind: CellKind::Cand, flags: 0, natural_em: 2.0 }] }.encode();
        b[20..24].copy_from_slice(&bad.to_le_bytes());
        assert!(CellRequest::parse(&b).is_err(), "{bad}");
    }
}

fn mly_bytes(l: &meowpuut_kdl::layout::Layout) -> Vec<u8> {
    meowpuut_kdl::layout::mly::encode(l)
}
