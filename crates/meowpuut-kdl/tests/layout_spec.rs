//! Plan C4a: the declarative `layout {}` block parses (LAYOUT.md §2): the contract's eight examples verbatim.

use meowpuut_kdl::layout::spec::*;

#[path = "common/layout_examples.rs"]
mod layout_examples;
use layout_examples::EXAMPLES;

#[test]
fn the_eight_contract_examples_parse_to_what_they_say() {
    let specs: Vec<LayoutSpec> = EXAMPLES.iter().enumerate().map(|(i, t)| LayoutSpec::parse(t).unwrap_or_else(|e| panic!("example {}: {e}", i + 1))).collect();
    let s = |i: usize| &specs[i].top;
    assert_eq!(s(0).deck, Some(DeckKind::Split { gap_pct: 26.0, tilt_deg: 0.0 }));
    assert_eq!(s(0).stagger, Some(vec![0.0, 0.4, 1.2, 0.0]));
    assert_eq!(s(0).keys.len(), 2);
    assert_eq!(s(0).keys[0].span, Some(3.0));
    assert_eq!(s(0).keys[1].sel.half.as_deref(), Some("right"));
    assert_eq!(s(0).bar, Some(BarKind::Line { h: 46.0 }));
    assert_eq!(s(0).chevron, Some(Chevron::End));
    assert_eq!(s(1).deck, Some(DeckKind::Arc { radius: 600.0, sweep_deg: 64.0 }));
    assert!(s(1).hit_nearest);
    assert_eq!(s(1).bar, Some(BarKind::Arc { radius: 680.0, sweep_deg: 58.0 }));
    assert_eq!(s(2).gap, Some(1.0));
    assert_eq!(s(2).row_pitch, Some(2.0));
    assert_eq!(s(2).keys[1].size, Some((Len::U(0.6), Len::Row(0.6))));
    assert_eq!(s(2).keys[1].nudge, Some((Len::U(0.5), Len::Row(0.0))));
    // Example 4 is a `for keypad` block.
    assert!(specs[3].top.deck.is_none());
    let keypad = specs[3].scope_for(&[Form::Keypad]);
    assert_eq!(keypad.deck, Some(DeckKind::Keypad));
    assert_eq!(keypad.shape, Some(ShapeSpec::Circle));
    assert_eq!(keypad.chevron, Some(Chevron::None));
    assert!(specs[3].scope_for(&[Form::Pad]).deck.is_none(), "another form does not see it");
    assert_eq!(s(4).bar, Some(BarKind::Float { pct: 60.0, x: None, y: None, h: None }));
    assert_eq!(s(4).cells_wrap, Some(1));
    assert_eq!(s(4).chevron, Some(Chevron::Cat));
    assert_eq!(s(5).deck, Some(DeckKind::Hex));
    assert_eq!(s(5).cells_wrap, Some(2));
    assert_eq!(s(5).idle[0].item, 0);
    assert_eq!(s(5).idle[0].size, 30.0);
    assert_eq!(s(6).balloon.as_deref(), Some("inset"));
    assert_eq!(s(6).keys[0].legend, Some(0.8));
    assert_eq!(s(7).bar, Some(BarKind::Column { side: Side::Right, w: 64.0 }));
    assert_eq!(s(7).keys[0].sel.col, Some(Pick::Is(vec![4, 5])));
    assert_eq!(s(7).keys[1].sel.edge, Some(vec!["first".to_string(), "last".to_string()]));
}

#[test]
fn place_rotation_paths_cells_cats_and_idle_parse() {
    let spec = LayoutSpec::parse(
        "place slot=1.2: 10% 20pt 0.9u 1row rot -30 pivot 5pt 5pt z 3 // a turned key
         key class=return: shape path M 0 -20 L 20 20 L -20 20 Z
         bar: path M 0 0 C 30 -20 90 -20 120 0
         cell n=2: place 40pt 8pt 60pt 30pt rot 12
         cell: rrect 6 plate 30% tangent
         idle status: place 5% 5% 20% 30pt
         cat 莫莫: anchor key=2.4
         cat 米米莫: place 4pt -10pt 40pt rot 8
         height: 104% min 90% max 130%",
    )
    .expect("parses");
    let t = &spec.top;
    let p = &t.places[0];
    assert_eq!(p.sel.slot, Some((1, 2)));
    assert_eq!((p.x, p.y, p.w, p.h), (Len::Pct(10.0), Len::Pt(20.0), Len::U(0.9), Len::Row(1.0)));
    assert_eq!((p.rot_deg, p.pivot, p.z), (-30.0, Some((Len::Pt(5.0), Len::Pt(5.0))), 3));
    assert_eq!(t.keys[0].shape, Some(ShapeSpec::Path(vec![Verb::M(0.0, -20.0), Verb::L(20.0, 20.0), Verb::L(-20.0, 20.0), Verb::Z])));
    assert!(matches!(&t.bar, Some(BarKind::Path(v)) if v.len() == 2));
    assert_eq!(t.cell_places[0].n, 2);
    assert_eq!(t.cell_places[0].rot_deg, 12.0);
    assert!(t.cell_rules[0].tangent && t.cell_rules[0].plate_pct == Some(30.0));
    assert!(t.idle[0].place.is_some());
    assert_eq!(t.cats[0].anchor, Some(CatAnchor::Key(2, 4)));
    assert_eq!(t.cats[1].cat, 0);
    assert_eq!(spec.heights.ime.n, 104.0);
}

#[test]
fn what_the_grammar_forbids_is_an_error_with_its_line() {
    for (text, line) in [
        ("deck: grid\ndeck: spiral", 2),
        ("place slot=0.0: 1 2 3", 1),
        ("place slot=0.0: 1 2 3 4 rot 200", 1),
        ("key colour=red: fill @x", 1),
        ("bar: path M 0 0", 1).clone(),
        ("shape: path M 0 0 L 1", 1),
        ("cells: wrap 3", 1),
        ("for zhuyin {\n deck: nope }", 2),
        ("for pad {\n for zhuyin { deck: grid } }", 2),
    ] {
        let r = LayoutSpec::parse(text);
        match (text, r) {
            ("bar: path M 0 0", Ok(_)) => {}
            (_, Err(e)) => assert_eq!(e.line, line, "{text}: {e}"),
            (_, Ok(_)) => panic!("`{text}` parsed"),
        }
    }
    // A height inside a `for` block is E-LAY-015 at check time, not a parse error.
    let spec = LayoutSpec::parse("for pad { height: 110% }").expect("parses");
    assert!(spec.heights.in_for_block);
    assert!(spec.heights.check().is_err());
}

#[test]
fn a_live_comment_is_a_rule_here_and_a_comment_to_an_older_core() {
    // The new Studio's lines that Core ≤ 3293f33 (iOS 1.6.0) refuses, so it refuses the whole theme: behind `//@mew `
    // they are the same rules here, and a comment there (its parser drops everything after `//`).
    let plain = "bar: float 70%
        bar: float 70% x 10% y 5% h 80%
        cell n=1: place 5% 10% 20% 80%
        cell first: rect
        for page 0 { place slot=0.0: 30% 30% 16% 22% rot 20 z 1 }
        for page 1 {
          key slot=0.3: legend 0 fill #00000000 ink #00000000
        }";
    let live = "bar: float 70%
        //@mew bar: float 70% x 10% y 5% h 80%
        cell n=1: place 5% 10% 20% 80%
        cell first: rect
        //@mew for page 0 { place slot=0.0: 30% 30% 16% 22% rot 20 z 1 }
        //@mew for page 1 {
        //@mew   key slot=0.3: legend 0 fill #00000000 ink #00000000
        //@mew }";
    assert_eq!(LayoutSpec::parse(live).expect("live"), LayoutSpec::parse(plain).expect("plain"));
    // What an older Core keeps of it: every `//` line gone.
    let older: String = live.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
    assert_eq!(LayoutSpec::parse(&older).expect("older").top.bar, Some(BarKind::Float { pct: 70.0, x: None, y: None, h: None }));
    // Only the exact marker is live; any other comment is a comment, and a live line's errors are its line's.
    assert_eq!(LayoutSpec::parse("//@mewbar: nope\n// @mew bar: nope\n//@ bar: nope").expect("comments"), LayoutSpec::default());
    assert_eq!(LayoutSpec::parse("cells: single\n//@mew bar: nope").expect_err("live").line, 2);
    assert_eq!(LayoutSpec::parse("cells: single\n \t //@mew bar: nope").expect_err("indented live").line, 2);
}

#[test]
fn a_live_comment_is_live_only_at_the_start_of_its_line() {
    // LAYOUT.md §14.5, as both apps' Studios read it: `//@mew ` after other text on its line is an ordinary comment.
    let float70 = Some(BarKind::Float { pct: 70.0, x: None, y: None, h: None });
    for text in [
        "bar: float 70% //@mew bar: nope",
        "bar: float 70%; //@mew bar: nope",
        "bar: float 70% //@mew //@mew bar: nope",
        "bar: float 70%\ncell first: rect //@mew keep square",
        "  bar: float 70%\n//@mewbar: nope\n\t// @mew bar: nope",
    ] {
        assert_eq!(LayoutSpec::parse(text).expect(text).top.bar, float70, "{text}");
    }
    // At a line's start, after spaces or tabs or none, it is live.
    for text in ["//@mew bar: float 70%", "  //@mew bar: float 70%", "\t//@mew bar: float 70%", "cells: single\n \t//@mew bar: float 70%"] {
        assert_eq!(LayoutSpec::parse(text).expect(text).top.bar, float70, "{text}");
    }
    // Inside a block too, and a mid-line marker there hides the rest of the line like any comment.
    let paged = LayoutSpec::parse("for page 0 {\n  //@mew bar: float 70%\n}").expect("block");
    assert_eq!(paged, LayoutSpec::parse("for page 0 {\n  bar: float 70%\n}").expect("plain block"));
    assert_eq!(
        LayoutSpec::parse("for page 0 {\n  bar: float 70% //@mew bar: nope\n}").expect("block comment"),
        LayoutSpec::parse("for page 0 {\n  bar: float 70%\n}").expect("plain block")
    );
}
