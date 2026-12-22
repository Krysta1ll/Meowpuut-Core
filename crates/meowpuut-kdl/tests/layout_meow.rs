//! Plan C4l: the `.meow` front end of the layout language. A theme's `layout { }` block goes through the script parser,
//! into the THM's `LAYO` section and back out through `layout_theme_of_thm`; the page it solves must be byte for byte
//! the page the engine gives for the same text fed in directly. Bad layout syntax is an error with the source line.

#[path = "common/layout_examples.rs"]
mod layout_examples;
use layout_examples::EXAMPLES;
use meowpuut_kdl::builder::{layout_theme_of_thm, ThmCompileError};
use meowpuut_kdl::builtins::BUILTIN_CURRENT;
use meowpuut_kdl::layout::mli::{DeckPlan, FLAG_MIMIMO, FLAG_MOMO};
use meowpuut_kdl::layout::spec::LayoutSpec;
use meowpuut_kdl::layout::{mly, resolve, Idiom, LayoutInput, LayoutTheme, RowAlign, Slot, SlotClass, SlotRole};
use meowpuut_kdl::studio::compile_draft;
use meowpuut_kdl::thm;
use meowpuut_script::ParamOverrides;

fn slot(row: u8, col: u8, units: f32, align: RowAlign, role: SlotRole, class: SlotClass) -> Slot {
    Slot { row, col, role, class, required: true, enabled: true, has_menu: false, align, units }
}

/// The letters page: 10 / 9 / shift + 7 + delete / symbols, language, space, return.
fn letters(view_w: f32, idiom: Idiom) -> LayoutInput {
    let mut slots = Vec::new();
    let chr = (SlotRole::Character, SlotClass::Plain);
    for col in 0..10 {
        slots.push(slot(0, col, 1.0, RowAlign::Centered, chr.0, chr.1));
    }
    for col in 0..9 {
        slots.push(slot(1, col, 1.0, RowAlign::Centered, chr.0, chr.1));
    }
    for col in 0..9u8 {
        let (u, role, class) = match col {
            0 => (1.32, SlotRole::Utility, SlotClass::Shift),
            8 => (1.32, SlotRole::Utility, SlotClass::Delete),
            _ => (1.0, chr.0, chr.1),
        };
        slots.push(slot(2, col, u, RowAlign::SplitEdges, role, class));
    }
    for (col, (u, role, class)) in
        [(1.25, SlotRole::Utility, SlotClass::Page), (1.25, SlotRole::Utility, SlotClass::Lang), (0.0, SlotRole::Space, SlotClass::Space), (2.25, SlotRole::Accent, SlotClass::Return)].into_iter().enumerate()
    {
        slots.push(slot(3, col as u8, u, RowAlign::Justified, role, class));
    }
    input(view_w, idiom, 0, 4, 10, slots)
}

fn input(view_w: f32, idiom: Idiom, page_id: u16, rows: u8, refcols: u8, slots: Vec<Slot>) -> LayoutInput {
    LayoutInput {
        host: None,
        view_w,
        avail_h: 600.0,
        scale: 3.0,
        text_scale: 1.0,
        height_pref: 1.0,
        safe_left: 0.0,
        safe_right: 0.0,
        safe_bottom: 0.0,
        page_id,
        idiom,
        deck_plan: DeckPlan::Default,
        rows,
        base_rows: rows,
        reference_columns: refcols,
        flags: FLAG_MIMIMO | FLAG_MOMO,
        slots,
    }
}


fn meow_with_layout(body: &str) -> String {
    format!("{BUILTIN_CURRENT}\nlayout {{\n{body}\n}}\n")
}

fn theme_from_meow(src: &str) -> LayoutTheme {
    let bytes = compile_draft(src, &ParamOverrides::default()).unwrap_or_else(|e| panic!("compile: {e}")).bytes;
    let t = thm::open(&bytes).expect("open");
    layout_theme_of_thm(&t).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn the_eight_contract_examples_solve_identically_from_meow_and_from_text() {
    let mut compared = 0;
    for (n, text) in EXAMPLES.iter().enumerate() {
        let from_meow = theme_from_meow(&meow_with_layout(text));
        assert!(from_meow.spec.is_some(), "example {n}: the THM carries no rules");
        let direct = LayoutTheme { spec: Some(LayoutSpec::parse(text).unwrap_or_else(|e| panic!("{e}"))), ..LayoutTheme::default() };
        for (view_w, idiom) in [(393.0, Idiom::Phone), (360.0, Idiom::Phone), (852.0, Idiom::Landscape), (820.0, Idiom::Pad)] {
            let inp = letters(view_w, idiom).encode();
            let a = resolve(&inp, &from_meow).unwrap_or_else(|e| panic!("{e:?}"));
            let b = resolve(&inp, &direct).unwrap_or_else(|e| panic!("{e:?}"));
            assert_eq!(mly::encode(&a), mly::encode(&b), "example {n} @{view_w}");
            compared += 1;
        }
    }
    assert_eq!(compared, 32);
}

#[test]
fn a_theme_without_layout_rules_has_none() {
    assert!(theme_from_meow(BUILTIN_CURRENT).spec.is_none());
}

#[test]
fn rules_change_the_thm_bytes_and_comments_do_not_change_the_page() {
    let plain = compile_draft(BUILTIN_CURRENT, &ParamOverrides::default()).expect("plain").bytes;
    let a = compile_draft(&meow_with_layout("deck: split 26%"), &ParamOverrides::default()).expect("a").bytes;
    let b = compile_draft(&meow_with_layout("// split it\ndeck: split 26%"), &ParamOverrides::default()).expect("b").bytes;
    assert_ne!(plain, a);
    let inp = letters(393.0, Idiom::Phone).encode();
    let page = |bytes: &[u8]| {
        let t = layout_theme_of_thm(&thm::open(bytes).expect("open")).expect("theme");
        mly::encode(&resolve(&inp, &t).expect("resolve"))
    };
    assert_eq!(page(&a), page(&b));
}

#[test]
fn bad_layout_syntax_names_the_source_line() {
    let src = meow_with_layout("deck: grid\nbar: line 46\ndeck: sphere 3");
    let want = src.lines().position(|l| l.contains("sphere")).expect("line") + 1;
    match compile_draft(&src, &ParamOverrides::default()) {
        Err(ThmCompileError::Layout { line, what }) => {
            assert_eq!(line as usize, want, "{what}");
            assert!(!what.is_empty());
        }
        other => panic!("expected a layout error, got {other:?}"),
    }
}

#[test]
fn for_blocks_and_layout_words_are_accepted_by_the_front_end() {
    let src = meow_with_layout("deck: grid\nfor zhuyin {\n  deck: arc 600 64deg\n}\nkey slot=1.2: fill #FFEEDD\nplace slot=2.3: 10% 0.5row 1u 1row rot 15 z 2");
    let t = theme_from_meow(&src);
    assert!(t.spec.is_some());
}

/// LAYOUT.md §14.5: every path that prints a theme in its canonical form (`format`, `compile`'s canonical, the text a
/// share code carries, Studio V2's combine) keeps the `//@mew` rules of the apps' Studio save line for line as
/// written, and the page solves the same as from the saved source.
#[test]
fn every_canonical_print_keeps_the_mew_rules_and_solves_the_same_page() {
    use meowpuut_script::site::Policies;
    use meowpuut_script::studio::{combine::combine, Component, Head};
    let src = include_str!("fixtures/compat/new-studio-save.meow");
    let live = |text: &str| text.lines().filter(|l| l.trim_start().starts_with("//@mew ")).map(str::to_owned).collect::<Vec<_>>();
    let rules = live(src);
    assert_eq!(rules.len(), 5, "{src}");

    let formatted = meowpuut_script::format(src).expect("formats").value;
    let compiled = meowpuut_script::compile(src, None, &ParamOverrides::default()).canonical.expect("canonical");
    let shared = meowpuut_script::share::share_forms(src).expect("share forms").canonical;
    let combine_as = |component: Component, source: &str| {
        let mut ok = |_: &_, _: &_| Ok(());
        let policies = Policies { literal: &|_| None, contrast: &mut ok, bodies: &[] };
        combine(None, &[Head { component, source }], policies).unwrap_or_else(|e| panic!("{e:?}")).source
    };
    let whole = combine_as(Component::ThemeAll, src);
    let layout_only = format!("@meow 8.0 for keyboard.theme\n\n{}", &src[src.find("layout {").expect("layout")..]);
    let piece = combine_as(Component::ThemeLayout, &layout_only);
    assert_eq!(meowpuut_script::format(&formatted).expect("formats").value, formatted, "a fixed point");

    let stripped: String = src.lines().filter(|l| !l.trim_start().starts_with("//@mew ")).map(|l| format!("{l}\n")).collect();
    let solve = |text: &str| {
        let theme = theme_from_meow(text);
        [(393.0, Idiom::Phone), (360.0, Idiom::Phone), (852.0, Idiom::Landscape), (820.0, Idiom::Pad)]
            .map(|(w, idiom)| mly::encode(&resolve(&letters(w, idiom).encode(), &theme).unwrap_or_else(|e| panic!("{e:?}"))))
    };
    let saved = solve(src);
    assert_ne!(saved, solve(&stripped), "the `//@mew` rules move keys on page 0");
    for (path, text) in [("format", &formatted), ("compile", &compiled), ("share", &shared), ("combine theme.all", &whole), ("combine theme.layout", &piece)] {
        assert_eq!(live(text), rules, "{path}:\n{text}");
        assert!(solve(text) == saved, "{path} solves another page:\n{text}");
    }
}
