//! S1: the repair-friendly rendering of LANGUAGE.md §12.1 and did-you-mean.

use meowpuut_script::diag::{render, suggest, Code, Diagnostic, Note};
use meowpuut_script::span::{LineIndex, Span};
use meowpuut_script::check;

#[test]
fn e_ver_003_renders_as_the_specification_prints_it() {
    let source = "@meow 7.0\nsurface {\n}\n";
    let expected = "\
E-VER-003  line 1, col 7: `@meow 7.0` was an unreleased draft and is not supported
    1 | @meow 7.0
      |       ^^^
  expected: `@meow 8.0` (or a 2.1-6.0 header for a plain theme)
  fix: rewrite this script as `@meow 8.0`; replace `deckMode`, `effects.stage` and `effects.canvas` with a `for keyboard.canvas` program (`cart`, `state`, `on`, `view`).
";
    assert_eq!(check(source, None).render(source), expected);
}

#[test]
fn a_diagnostic_has_the_six_line_shape_with_the_caret_under_the_span() {
    let source = "state { score: num = 0 }\non tick {\n  if socre > save.best { save.best = state.score }\n}\n";
    let at = source.find("socre").expect("has the typo");
    let d = Diagnostic::new(Code::ENam001, Span::new(at, at + 5), "unknown name `socre`")
        .expected("a local, a `state.` field, a top-level `let`, a param or a builtin")
        .did_you_mean("`state.score` (state, line 1)")
        .fix("replace `socre` with `state.score`.");
    let expected = "\
E-NAM-001  line 3, col 6: unknown name `socre`
    3 |   if socre > save.best { save.best = state.score }
      |      ^^^^^
  expected: a local, a `state.` field, a top-level `let`, a param or a builtin
  did you mean: `state.score` (state, line 1)
  fix: replace `socre` with `state.score`.
";
    assert_eq!(render::render(&d, source, &LineIndex::new(source)), expected);
}

#[test]
fn a_budget_diagnostic_has_the_hot_spot_shape() {
    let source = "@meow 8.0 for canvas\nview {\n}\n";
    let d = Diagnostic::new(
        Code::EBud001,
        Span::new(21, 25),
        "`view` worst case is 131 400 fuel; budget for keyboard.canvas is 40 000",
    )
    .note(Note::HotSpot {
        span: Span::new(21, 25),
        text: "line 42 `for i in 0..600` x line 43 `for j in 0..12`".into(),
    })
    .fix("lower the loop bounds, or compute this in `on tick` and store the result in state.");
    let expected = "\
E-BUD-001  line 2: `view` worst case is 131 400 fuel; budget for keyboard.canvas is 40 000
   hot spot: line 42 `for i in 0..600` x line 43 `for j in 0..12`
  fix: lower the loop bounds, or compute this in `on tick` and store the result in state.
";
    assert_eq!(render::render(&d, source, &LineIndex::new(source)), expected);
}

#[test]
fn rendering_is_bounded_and_aligned_on_hostile_lines() {
    // A 50 000 character line is shown as a window around the span.
    let long = format!("@meow 8.0 for {} nope\n", "x".repeat(50_000));
    let text = check(&long, None).render(&long);
    assert!(text.starts_with("E-HST-001  line 1, col 15: unknown host"));
    assert!(text.len() < 2_000, "rendered {} bytes", text.len());

    // Tabs before the span are answered with tabs; control characters are blanked.
    let source = "\t\tlet\u{7} x = 1";
    let d = Diagnostic::new(Code::ESyn001, Span::new(7, 8), "here");
    let out = render::render(&d, source, &LineIndex::new(source));
    assert_eq!(out, "E-SYN-001  line 1, col 8: here\n    1 | \t\tlet  x = 1\n      | \t\t     ^\n");

    // A span past the end of the text still renders.
    let d = Diagnostic::new(Code::ESyn003, Span::new(900, 950), "unbalanced");
    assert!(render::render(&d, "a\nb", &LineIndex::new("a\nb")).starts_with("E-SYN-003  line 2, col 2"));
}

#[test]
fn suggestions_are_close_deterministic_and_bounded() {
    let names = ["state", "score", "store", "scope"];
    assert_eq!(suggest("socre", &names), Some("score"));
    assert_eq!(suggest("scor", &names), Some("score"));
    // Equal distance: the candidate that comes first wins.
    assert_eq!(suggest("scoxe", &names), Some("score"));
    assert_eq!(suggest("scoxe", &["scope", "score"]), Some("scope"));
    // Not close, exact, or too short to guess.
    assert_eq!(suggest("velocity", &names), None);
    assert_eq!(suggest("score", &["score"]), None);
    assert_eq!(suggest("x", &["y", "xs"]), None);
    assert_eq!(suggest("ab", &["abcd"]), None);
    assert_eq!(suggest(&"a".repeat(5_000), &names), None);
    // Only the first 256 candidates are compared.
    let mut many = vec!["zzzzzz"; 256];
    many.push("score");
    assert_eq!(suggest("socre", &many), None);
    many[255] = "score";
    assert_eq!(suggest("socre", &many), Some("score"));
}

#[test]
fn an_error_after_ten_warnings_still_reaches_the_report() {
    use meowpuut_script::diag::{Code, Diagnostic, Sink};
    use meowpuut_script::span::Span;

    let mut sink = Sink::new();
    for line in 0..10 {
        sink.push(Diagnostic::new(Code::WCon001, Span::at(line), "sample failed"));
    }
    sink.push(Diagnostic::new(Code::EBud001, Span::at(10), "over budget"));
    assert_eq!(sink.dropped(), 1);
    let (reported, _) = sink.finish();
    assert_eq!(reported.len(), 10);
    assert!(reported.iter().any(|d| d.code == Code::EBud001));
}
