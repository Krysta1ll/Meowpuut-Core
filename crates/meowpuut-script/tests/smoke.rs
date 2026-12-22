//! Foundation smoke test: the shared tables are complete and consistent, and
//! the public entry points take any input without panicking.

use meowpuut_script::ast::{BlockName, ITEM_KEYWORDS};
use meowpuut_script::diag::{Code, Diagnostic, Severity, Sink};
use meowpuut_script::host::{self, HostId};
use meowpuut_script::span::{LineIndex, Span};
use meowpuut_script::ty::Type;
use meowpuut_script::{limits, ParamOverrides, Phase};

#[test]
fn code_catalogue_is_the_whole_of_section_12_3() {
    let mut seen = std::collections::BTreeSet::new();
    for &code in Code::ALL {
        let text = code.as_str();
        assert!(seen.insert(text), "{text} is listed twice");
        assert_eq!(Code::from_text(text), Some(code));
        assert!(!code.summary().is_empty());
        let shape_ok = match code.severity() {
            Severity::Runtime => text.starts_with("R-") && text.len() >= 6,
            _ => {
                let parts: Vec<&str> = text.split('-').collect();
                parts.len() == 3
                    && matches!(parts[0], "E" | "W" | "N")
                    && parts[2].len() == 3
                    && parts[2].bytes().all(|b| b.is_ascii_digit())
            }
        };
        assert!(shape_ok, "{text} does not have the catalogue's shape");
        // The severity column agrees with the code's letter.
        let letter = match code.severity() {
            Severity::Error => 'E',
            Severity::Warning => 'W',
            Severity::Note => 'N',
            Severity::Runtime => 'R',
        };
        assert!(text.starts_with(letter), "{text} has severity {:?}", code.severity());
    }
    assert!(Code::from_text("N-MIG-701").is_none(), "the 7.0 migration codes stay unused");
}

#[test]
fn host_names_round_trip_and_aliases_resolve() {
    for &host in &HostId::ALL {
        let resolved = host::resolve(host.id()).expect("canonical ID");
        assert_eq!(resolved.host, host);
        assert!(!resolved.via_alias);
    }
    let canvas = host::resolve("canvas").expect("alias");
    assert_eq!(canvas.host, HostId::KeyboardCanvas);
    assert!(canvas.via_alias);
    assert!(host::resolve("deco.weather").is_none());
}

#[test]
fn new_item_keywords_never_collide_with_legacy_block_names() {
    // Compatibility rule C3.
    for keyword in ITEM_KEYWORDS {
        assert_eq!(BlockName::from_head(keyword), None, "`{keyword}` is a legacy block name");
    }
    assert_eq!(BlockName::from_head("Palette   LIGHT"), Some(BlockName::PaletteLight));
    assert_eq!(BlockName::from_head("shader"), Some(BlockName::DeckShader));
    assert_eq!(BlockName::from_head("font"), Some(BlockName::Type));
    assert_eq!(BlockName::from_head("palette light extra"), None);
}

#[test]
fn type_sizes_saturate_instead_of_overflowing() {
    // [[[[num;256];256];256];256] is 2^32 slots: over u32, so it saturates.
    let mut bomb = Type::Num;
    for _ in 0..4 {
        bomb = Type::Array(Box::new(bomb), 256);
    }
    assert_eq!(bomb.slots(), u32::MAX);
    assert!(bomb.slots() > limits::VALUE_SLOTS);
    assert_eq!(bomb.depth(), 4);
    assert_eq!(Type::List(Box::new(Type::Color), 4).slots(), 17);
    assert_eq!(Type::Text.slots(), 5);
}

#[test]
fn sink_is_bounded_and_ordered() {
    let mut sink = Sink::new();
    for i in (0..25usize).rev() {
        sink.push(Diagnostic::new(Code::ENam001, Span::new(i, i + 1), "unknown name"));
    }
    sink.push(Diagnostic::new(Code::NNrm006, Span::at(3), "`===` became `==`"));
    assert!(sink.has_errors());
    assert!(sink.is_full());
    assert_eq!(sink.dropped(), 15);
    let (reported, notes) = sink.finish();
    assert_eq!(reported.len(), limits::DIAGNOSTICS);
    assert!(reported.windows(2).all(|w| w[0].span.start <= w[1].span.start));
    assert_eq!(notes.len(), 1);
}

#[test]
fn positions_count_characters_not_bytes() {
    let source = "@meow 8.0\nlet 喵 = 1\n";
    let index = LineIndex::new(source);
    let offset = source.find('=').expect("has =") as u32;
    let at = index.line_col(source, offset);
    assert_eq!((at.line, at.col), (2, 7));
    assert_eq!(index.line_span(source, 2).map(|s| s.slice(source)), Some("let 喵 = 1"));
    assert_eq!(index.line_col(source, u32::MAX).line, 3);
    assert_eq!(Span::new(9, 2).slice(source), "eow 8.0");
}

#[test]
fn entry_points_agree_on_parse_and_bake_outcomes() {
    let nasty = ["", "@meow 8.0\n", "\u{0}\u{feff}{{{{", "@meow 7.0\nview {", "```meow\n@meow\n```"];
    for source in nasty {
        // A file that parses has a tree and a canonical form.
        let parsed = meowpuut_script::parse(source);
        assert_eq!(parsed.file.is_some(), parsed.report.reached == Phase::Parsed);
        assert_eq!(meowpuut_script::format(source).map(|o| o.value).is_ok(), parsed.file.is_some());
        // S4 built folding and expansion: they succeed exactly when the file
        // checks for the default host (was: never).
        let checks = meowpuut_script::check(source, None).reached == Phase::Checked;
        assert_eq!(meowpuut_script::fold(source, None, &ParamOverrides::default()).map(|o| o.value).is_ok(), checks);
        assert_eq!(meowpuut_script::expand(source, None, &ParamOverrides::default()).map(|o| o.value).is_ok(), checks);
    }
}
