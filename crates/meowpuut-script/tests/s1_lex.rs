//! S1: the three lexical layers (LANGUAGE.md §3, §4 rules 6 and 8).

use meowpuut_script::ast::{BlockName, SlotUnit};
use meowpuut_script::diag::{Code, Sink};
use meowpuut_script::lex::{
    classify_top_line, lex_program, lines, pixel_row, scan_slots, sprite_size, ItemStart, RawSegment,
    SpriteSize, Token, TokenKind, TopLine, Unit,
};
use meowpuut_script::span::Span;

/// Lexes a whole text; returns the tokens and the codes reported.
fn lex(source: &str) -> (Vec<Token>, Vec<Code>) {
    let mut sink = Sink::new();
    let tokens = lex_program(source, Span::new(0, source.len()), &mut sink);
    let (reported, notes) = sink.finish();
    (tokens, reported.iter().chain(&notes).map(|d| d.code).collect())
}

/// The tokens as text, one word each: enough to compare token streams.
fn show(source: &str) -> String {
    let words: Vec<String> = lex(source)
        .0
        .iter()
        .map(|t| match t.kind {
            TokenKind::Ident => format!("id:{}", t.span.slice(source)),
            TokenKind::Keyword(k) => format!("kw:{}", k.as_str()),
            TokenKind::Number { value, unit } => {
                format!("{value}{}", unit.map_or("", Unit::suffix))
            }
            TokenKind::Color(c) => format!("#{:08X}", c.0),
            TokenKind::Str { content, curly } => {
                format!("{}{:?}", if curly { "curly" } else { "" }, content.slice(source))
            }
            other => format!("{other:?}"),
        })
        .collect();
    words.join(" ")
}

fn codes(source: &str) -> Vec<Code> {
    lex(source).1
}

#[test]
fn a_handler_lexes_into_keywords_names_numbers_and_operators() {
    let source = "on tick {\n  for i in 0..3 { state.x += .5 * 1e3 } // spin\n  if a <= b && !c || d != e { return -1 }\n}";
    assert_eq!(
        show(source),
        "kw:on id:tick LBrace Newline \
         kw:for id:i kw:in 0 DotDot 3 LBrace kw:state Dot id:x PlusAssign 0.5 Star 1000 RBrace Newline \
         kw:if id:a Le id:b AndAnd Bang id:c OrOr id:d NotEq id:e LBrace kw:return Minus 1 RBrace Newline \
         RBrace Eof"
    );
    assert_eq!(codes(source), []);
    assert_eq!(show("fn f(a: num) -> vec2 { a ? b : c; x = [1, 2][0] % 2 | 3 }"),
        "kw:fn id:f LParen id:a Colon kw:num RParen Arrow kw:vec2 LBrace id:a Question id:b Colon id:c Semi \
         id:x Assign LBracket 1 Comma 2 RBracket LBracket 0 RBracket Percent 2 Pipe 3 RBrace Eof");
}

#[test]
fn every_range_ends_with_exactly_one_eof_and_spans_point_into_the_source() {
    let source = "@meow 8.0\nlet tint = #3E6B68\n";
    let from = source.find("let").expect("let");
    let mut sink = Sink::new();
    let tokens = lex_program(source, Span::new(from, source.len()), &mut sink);
    assert_eq!(tokens.iter().filter(|t| t.kind == TokenKind::Eof).count(), 1);
    assert_eq!(tokens.last().map(|t| t.kind), Some(TokenKind::Eof));
    assert_eq!(tokens[1].span.slice(source), "tint");
    // A range that is reversed, out of bounds or inside a character is empty.
    for range in [Span::new(4, 400), Span { start: 9, end: 2 }, Span::new(1, 2)] {
        let tokens = lex_program("let 喵", range, &mut sink);
        assert_eq!(tokens.last().map(|t| t.kind), Some(TokenKind::Eof));
    }
    assert_eq!(lex_program("喵", Span::new(1, 2), &mut sink).len(), 1);
}

#[test]
fn numbers_take_the_exponent_then_one_of_five_units_and_dotdot_wins() {
    assert_eq!(show("12 0.5 .5 1e3 2E-2 1.5e+2"), "12 0.5 0.5 1000 0.02 150 Eof");
    assert_eq!(show("90deg 250ms 2s 1min 4pt"), "90deg 250ms 2s 1min 4pt Eof");
    assert_eq!(show("0..1 a[1..n] 2.5..3.5"),
        "0 DotDot 1 id:a LBracket 1 DotDot id:n RBracket 2.5 DotDot 3.5 Eof");
    assert_eq!(show("1.x"), "1 Dot id:x Eof", "`1.` is not a number");
    assert_eq!(codes("12 0.5 .5 1e3 90deg 250ms 2s 1min 4pt 0..1"), []);
    assert_eq!(Unit::Deg.to_base(180.0), std::f64::consts::PI);
    assert_eq!(Unit::Ms.to_base(250.0), 0.25);
    // A literal too large for the language saturates instead of becoming infinite.
    assert_eq!(show("1e999 9e15"), "1000000000000000 1000000000000000 Eof");
}

#[test]
fn e_lex_003_is_a_letter_glued_to_a_number() {
    for bad in ["12px", "7x5", "3em", "2e", "0x1F", "5sec", "1.5degrees"] {
        assert_eq!(codes(bad), [Code::ELex003], "{bad}");
        assert!(matches!(lex(bad).0[0].kind, TokenKind::Number { unit: None, .. }), "{bad} still gives a number");
    }
    for good in ["12pt", "12 px", "5s", "1e3", "3 * x"] {
        assert_eq!(codes(good), [], "{good}");
    }
}

#[test]
fn colours_have_3_4_6_or_8_hex_digits_and_hash_is_never_a_comment() {
    assert_eq!(show("#abc #1234 #3E6B68 #3e6b6880"), "#AABBCCFF #11223344 #3E6B68FF #3E6B6880 Eof");
    assert_eq!(codes("let c = #fff // white"), []);
    for bad in ["#12345", "#ab", "#xyz", "#1234567", "#12G", "#"] {
        assert_eq!(codes(bad), [Code::ELex004], "{bad}");
    }
    // `# a comment` is one error for the whole line, not a cascade.
    assert_eq!(codes("# sets the tint\nlet c = #fff"), [Code::ELex004]);
    assert_eq!(show("# sets the tint\nlet c = 1"), "kw:let id:c Assign 1 Eof");
}

#[test]
fn strings_have_no_escapes_end_on_their_line_and_hold_24_scalars() {
    assert_eq!(show("mode: \"soft\" | \"hard\""), "id:mode Colon \"soft\" Pipe \"hard\" Eof");
    assert_eq!(show("“neon” ”glow”"), "curly\"neon\" curly\"glow\" Eof");
    assert_eq!(show(r#""a\b""#), r#""a\\b" Eof"#, "a backslash is an ordinary character");
    let limit = "喵".repeat(24);
    assert_eq!(codes(&format!("\"{limit}\"")), [], "24 scalars, 72 bytes");
    assert_eq!(codes(&format!("\"{limit}!\"")), [Code::ELex002]);
    assert_eq!(codes("let s = \"open\nlet t = 1"), [Code::ELex002]);
    assert_eq!(show("let s = \"open\nlet t = 1"), "kw:let id:s Assign \"open\" Newline kw:let id:t Assign 1 Eof");
    assert_eq!(codes("\"\""), []);
}

#[test]
fn e_lex_001_names_the_ascii_character_to_use() {
    let fix = |source: &str| {
        let mut sink = Sink::new();
        lex_program(source, Span::new(0, source.len()), &mut sink);
        let (reported, _) = sink.finish();
        assert_eq!(reported.len(), 1, "{source}");
        assert_eq!(reported[0].code, Code::ELex001);
        reported[0].fix.clone().unwrap_or_default()
    };
    assert_eq!(fix("f（x)"), "replace `（` with the ASCII character `(`.");
    assert_eq!(fix("{a：1}"), "replace `：` with the ASCII character `:`.");
    assert_eq!(fix("a &lt; b"), "replace `&lt;` with `<`.");
    assert_eq!(show("a &lt; b"), "id:a id:b Eof");
    assert_eq!(fix("a & b"), "write `&&` for logical and.");
    assert!(fix("let 喵喵喵 = 1").contains("ASCII letters"), "a run of characters is one diagnostic");
    assert!(fix("x = @y").contains("remove the `@`"));
    for good in ["f(x)", "{a: 1}", "a < b && c", "\"喵（）\""] {
        assert_eq!(codes(good), [], "{good}");
    }
}

#[test]
fn an_identifier_over_32_characters_is_e_lim_004() {
    let name = "a".repeat(32);
    assert_eq!(codes(&format!("let {name} = 1")), []);
    assert_eq!(codes(&format!("let {name}b = 1")), [Code::ELim004]);
    assert_eq!(lex(&format!("{name}b")).0[0].kind, TokenKind::Ident, "it is still a token");
}

#[test]
fn a_glued_percent_before_a_closer_is_a_suffix_and_otherwise_the_operator() {
    assert_eq!(show("alpha(c, 40%)"), "id:alpha LParen id:c Comma 40 PercentSuffix RParen Eof");
    assert_eq!(show("[10%, 20%]; x = 5%  // half\ny = 5%"),
        "LBracket 10 PercentSuffix Comma 20 PercentSuffix RBracket Semi id:x Assign 5 PercentSuffix Newline \
         id:y Assign 5 PercentSuffix Eof");
    assert_eq!(show("{ a: 7% }"), "LBrace id:a Colon 7 PercentSuffix RBrace Eof");
    for operator in ["i % 2", "40 % 3", "40%3", "40% n", "n%)", "40ms%)"] {
        assert!(!show(operator).contains("PercentSuffix"), "{operator}");
        assert!(show(operator).contains("Percent"), "{operator}");
    }
}

#[test]
fn line_breaks_are_tokens_only_outside_parentheses_and_brackets() {
    assert_eq!(show("\n\nf(1,\n  2)\n\n\n[a,\nb]\nx\n"),
        "id:f LParen 1 Comma 2 RParen Newline LBracket id:a Comma id:b RBracket Newline id:x Newline Eof");
    assert_eq!(show("a // one\n// two\nb"), "id:a Newline id:b Eof");
    // A stray closer does not make the depth negative.
    assert_eq!(show(")\na\nb"), "RParen Newline id:a Newline id:b Eof");
}

#[test]
fn foreign_spellings_get_their_own_kinds_for_the_normaliser() {
    assert_eq!(show("a === b !== c; i++; --j"),
        "id:a ForeignEqEqEq id:b ForeignNotEqEq id:c Semi id:i ForeignIncr Semi ForeignDecr id:j Eof");
    assert_eq!(codes("a === b; i++"), [], "the lexer only labels them");
}

#[test]
fn top_level_lines_are_classified_by_shape_as_rule_6_says() {
    use ItemStart as S;
    let item = |text: &str| match classify_top_line(text) {
        TopLine::Item(start) => Some(start),
        _ => None,
    };
    for (text, start) in [
        ("surface {", S::Block(BlockName::Surface)),
        ("Palette   LIGHT {", S::Block(BlockName::PaletteLight)),
        ("deckShader @ 38% {", S::Block(BlockName::DeckShader)),
        ("layout { }", S::Block(BlockName::Layout)),
        ("keys { cap: round }", S::Block(BlockName::Keycap)),
        ("cart {", S::Cart),
        ("kit { accent: #3E6B68 }", S::Kit),
        ("params {", S::Params),
        ("state {", S::State),
        ("save { best: num = 0 }", S::Save),
        ("struct Ball { pos: vec2, vel: vec2 }", S::Struct),
        ("fn mist(uv: vec2, time: num) -> vec4 {", S::Fn),
        ("fn area(r: {w: num, h: num}) {", S::Fn),
        ("on tick {", S::On),
        ("on press(p) {", S::On),
        ("on start() {", S::On),
        ("view {", S::View),
        ("  view small {", S::View),
        ("sprite cat 7x5 [kit.ink, kit.accent] {", S::Sprite),
        ("let tint = #3E6B68", S::Let),
        ("let speed: num = 0.5", S::Let),
        ("const tint = #fff", S::LetAlias),
        ("var k = 3", S::LetAlias),
        ("function mist(uv) {", S::FnAlias),
        ("def mist(uv): {", S::FnAlias),
        ("needs: draw, time", S::Needs),
        ("needs { draw time }", S::Needs),
    ] {
        assert_eq!(item(text), Some(start), "{text}");
    }
    // Chat that starts with a keyword is not an item (the specification's four).
    for chat in [
        "let me know if you want changes",
        "on iOS this looks best {",
        "view this as a starting point",
        "for best results use dark mode",
        "let x == 3",
        "cart",
        "state of the art {",
        "weather {",
        "fn {",
        "sprite cat 7 x 5 {",
        "Hope you like it!",
    ] {
        assert_eq!(classify_top_line(chat), TopLine::Other, "{chat}");
    }
    assert_eq!(classify_top_line("   \t"), TopLine::Blank);
    assert_eq!(classify_top_line("// note"), TopLine::Comment);
    assert_eq!(classify_top_line("  # note"), TopLine::Comment);

    assert!(S::Let.is_program_layer() && S::View.is_program_layer() && S::FnAlias.is_program_layer());
    assert!(!S::Cart.is_program_layer() && !S::Kit.is_program_layer());
    assert!(!S::Block(BlockName::Layers).is_program_layer());
    assert!(S::Cart.is_new_construct() && !S::Block(BlockName::Type).is_new_construct());
    assert_eq!(S::LetAlias.repair(), Some(Code::NNrm004));
    assert_eq!(S::Fn.repair(), None);
}

#[test]
fn lines_are_spans_without_their_line_endings() {
    let source = "a\r\n\nbc\n";
    let texts: Vec<&str> =
        lines(source, Span::new(0, source.len())).iter().map(|s| s.slice(source)).collect();
    assert_eq!(texts, ["a", "", "bc"]);
    assert_eq!(lines(source, Span::new(4, 6)).iter().map(|s| s.slice(source)).collect::<Vec<_>>(), ["bc"]);
    assert_eq!(lines(source, Span::new(3, 99)), []);
    assert_eq!(lines("", Span::new(0, 0)), []);
}

#[test]
fn slots_are_cut_out_of_a_declaration_line_with_their_units() {
    let source = "  spark: ${20 + 3 * k}% at ${tilt}deg size ${ {w: 2}.w }x #fff ${a}foo";
    let mut sink = Sink::new();
    let segments = scan_slots(source, Span::new(0, source.len()), &mut sink);
    let shown: Vec<String> = segments
        .iter()
        .map(|s| match s {
            RawSegment::Raw(span) => format!("raw[{}]", span.slice(source)),
            RawSegment::Slot { span, inner, unit } => format!(
                "slot[{}|{}|{}]",
                span.slice(source),
                inner.slice(source),
                unit.as_ref().map_or("-", |u| u.node.suffix())
            ),
        })
        .collect();
    assert_eq!(
        shown,
        [
            "raw[  spark: ]",
            "slot[${20 + 3 * k}%|20 + 3 * k|%]",
            "raw[ at ]",
            "slot[${tilt}deg|tilt|deg]",
            "raw[ size ]",
            "slot[${ {w: 2}.w }x| {w: 2}.w |x]",
            "raw[ #fff ]",
            "slot[${a}|a|-]",
            "raw[foo]",
        ]
    );
    assert!(sink.finish().0.is_empty());
    assert_eq!(SlotUnit::ALL.len(), 8);

    // A brace inside a string does not close the slot; a slot must close on its line.
    let mut sink = Sink::new();
    let quoted = "x: ${ pick(\"}\") }";
    assert_eq!(scan_slots(quoted, Span::new(0, quoted.len()), &mut sink).len(), 2);
    assert!(sink.finish().0.is_empty());

    let mut sink = Sink::new();
    let open = "x: ${ 1 + {a: 2}.a";
    let segments = scan_slots(open, Span::new(0, open.len()), &mut sink);
    assert_eq!(segments, [RawSegment::Raw(Span::new(0, open.len()))]);
    assert_eq!(sink.finish().0.iter().map(|d| d.code).collect::<Vec<_>>(), [Code::ESyn003]);
}

#[test]
fn the_sprite_layer_reads_sizes_and_pixel_rows() {
    assert_eq!(sprite_size("7x5"), Some(SpriteSize { w: 7, h: 5 }));
    assert_eq!(sprite_size("16x16"), Some(SpriteSize { w: 16, h: 16 }));
    assert_eq!(sprite_size("99999999x1"), Some(SpriteSize { w: u16::MAX, h: 1 }));
    for bad in ["7 x 5", "7x", "x5", "7X5", "7x5x2", "-7x5", ""] {
        assert_eq!(sprite_size(bad), None, "{bad}");
    }
    assert_eq!(pixel_row("  .11..1.  "), Some(vec![0, 1, 1, 0, 0, 1, 0]));
    assert_eq!(pixel_row("1234567"), Some(vec![1, 2, 3, 4, 5, 6, 7]));
    // CANVAS-LIMITS G-3: up to 15 colours, `8`, `9`, then `a`–`f`.
    assert_eq!(pixel_row("89abcdef"), Some(vec![8, 9, 10, 11, 12, 13, 14, 15]));
    for bad in ["", "   ", ".1 1.", ".0.", ".g.", ".A.", "// row", "}"] {
        assert_eq!(pixel_row(bad), None, "{bad}");
    }
}
