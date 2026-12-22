//! S1: the token-level repairs of LANGUAGE.md §13, and that nothing in the
//! front end panics on hostile input.

use meowpuut_script::diag::{Code, Sink};
use meowpuut_script::lex::{classify_top_line, lex_program, lines, scan_slots, Token, TokenKind, Unit};
use meowpuut_script::norm::{rewrite, rewrite_expr};
use meowpuut_script::span::Span;
use meowpuut_script::{check, expand, fold, format, parse, ParamOverrides};

fn show(tokens: &[Token], source: &str) -> String {
    let words: Vec<String> = tokens
        .iter()
        .map(|t| match t.kind {
            TokenKind::Ident => t.span.slice(source).to_string(),
            TokenKind::Keyword(k) => k.as_str().to_string(),
            TokenKind::Number { value, unit } => format!("{value}{}", unit.map_or("", Unit::suffix)),
            TokenKind::Str { content, curly } => {
                format!("{}{:?}", if curly { "curly" } else { "" }, content.slice(source))
            }
            other => format!("{other:?}"),
        })
        .collect();
    words.join(" ")
}

/// Lexes and repairs one item; returns the tokens as text and the records.
fn item(source: &str) -> (String, Vec<Code>) {
    let mut sink = Sink::new();
    let tokens = lex_program(source, Span::new(0, source.len()), &mut sink);
    let tokens = rewrite(tokens, source, &mut sink);
    let (reported, notes) = sink.finish();
    assert!(reported.is_empty(), "{source}: {reported:?}");
    (show(&tokens, source), notes.iter().map(|d| d.code).collect())
}

/// Asserts that `written` is repaired into the tokens of `canonical`, leaving
/// exactly `records`, and that `canonical` itself needs no repair.
fn repaired(written: &str, canonical: &str, records: &[Code]) {
    let (got, notes) = item(written);
    let (want, none) = item(canonical);
    assert_eq!(got, want, "{written}");
    assert_eq!(notes, records, "{written}");
    assert_eq!(none, [], "{canonical} is already canonical");
}

/// Asserts that a text is left exactly as lexed.
fn untouched(source: &str) {
    let mut sink = Sink::new();
    let lexed = lex_program(source, Span::new(0, source.len()), &mut sink);
    let (after, notes) = item(source);
    assert_eq!(after, show(&lexed, source), "{source}");
    assert_eq!(notes, [], "{source}");
}

#[test]
fn n_nrm_004_top_level_const_and_var_are_let() {
    repaired("const tint = #fff", "let tint = #fff", &[Code::NNrm004]);
    repaired("var k = 3", "let k = 3", &[Code::NNrm004]);
    // Inside a body `var` is the language's own keyword and `const` is not repaired.
    untouched("fn f() { var k = 3\n const j = 4 }");
    untouched("let const = 3");
}

#[test]
fn n_nrm_005_function_and_def_are_fn() {
    repaired("function mist(uv, t) { return uv }", "fn mist(uv, t) { return uv }", &[Code::NNrm005]);
    repaired("def mist(uv: vec2): {\n return uv }", "fn mist(uv: vec2) {\n return uv }", &[Code::NNrm005]);
    // `def` without a brace block is not the listed shape: the `:` stays and the parser reports it.
    assert!(item("def f(a):\n  return a").0.contains("Colon"));
    untouched("fn def(a) { return function + a }");
}

#[test]
fn n_nrm_006_foreign_logic_spellings() {
    repaired(
        "fn f() { return a === b and not c or d !== e }",
        "fn f() { return a == b && !c || d != e }",
        &[Code::NNrm006; 5],
    );
    repaired("on tick { if not state.on and\n p.text or (x) { } }", "on tick { if !state.on &&\n p.text || (x) { } }", &[Code::NNrm006; 3]);
    // The same words as names are left alone.
    untouched("fn f(and, or) { let not = and.x\n return {or: 1, not: 2, and: p.not} }");
    untouched("fn f() { return a == b && !c }");
}

#[test]
fn n_nrm_007_float_constructors_are_vec_constructors() {
    repaired("let p = float2(1, 2) + float3(0, 0, 1).xy", "let p = vec2(1, 2) + vec3(0, 0, 1).xy", &[Code::NNrm007; 2]);
    repaired("let c = float4(1, 1, 1, 1)", "let c = vec4(1, 1, 1, 1)", &[Code::NNrm007]);
    untouched("let float3 = p.float2(1)");
}

#[test]
fn n_nrm_008_the_math_prefix_goes_and_pi_is_six_digits() {
    repaired("let a = Math.sin(t) + math.floor(x)", "let a = sin(t) + floor(x)", &[Code::NNrm008; 2]);
    repaired("let tau = 2 * Math.PI", "let tau = 2 * 3.14159", &[Code::NNrm008]);
    // A user's own `math` value keeps its fields.
    untouched("let a = math.x + state.math.sin(t) + Math.E");
}

#[test]
fn n_nrm_009_increments_as_statements() {
    repaired("on tick { state.n++\n i--; ++state.hits[k + 1]\n }", "on tick { state.n += 1\n i -= 1; state.hits[k + 1] += 1\n }", &[Code::NNrm009; 3]);
    // Not statements: left foreign for the parser to reject (or, in a C-style
    // `for`, to repair as a whole).
    untouched("on tick { x = i++ + 1 }");
    untouched("on tick { for (let i = 0; i < 3; i++) { } }");
    untouched("on tick { --i }");
    untouched("on tick { i += 1 }");
}

#[test]
fn n_nrm_011_a_glued_percent_is_a_fraction() {
    repaired("let c = alpha(kit.ink, 40%)", "let c = alpha(kit.ink, 0.4)", &[Code::NNrm011]);
    repaired("let a = [7%, 12.5%, 150%]", "let a = [0.07, 0.125, 1.5]", &[Code::NNrm011; 3]);
    untouched("let r = 40 % 3 + i % 2");
}

#[test]
fn n_nrm_013_elif_is_else_if() {
    repaired(
        "on tick { if a { } elif b { } elseif (c) { } else { } }",
        "on tick { if a { } else if b { } else if (c) { } else { } }",
        &[Code::NNrm013; 2],
    );
    untouched("on tick { if a { } else if b { } }");
    untouched("on tick { if a { }\n elif = 3\n let x = elif }");
}

#[test]
fn n_nrm_023_curly_quotes_delimit_a_string() {
    repaired("let m = “soft”", "let m = \"soft\"", &[Code::NNrm023]);
    untouched("let m = \"so“ft”\"");
}

#[test]
fn slot_interiors_get_the_expression_repairs_but_no_head_repairs() {
    let source = "const and Math.max(a, 40%)";
    let mut sink = Sink::new();
    let tokens = lex_program(source, Span::new(0, source.len()), &mut sink);
    let tokens = rewrite_expr(tokens, source, &mut sink);
    assert_eq!(show(&tokens, source), "const AndAnd max LParen a Comma 0.4 RParen Eof");
    let (_, notes) = sink.finish();
    assert_eq!(notes.iter().map(|d| d.code).collect::<Vec<_>>(), [Code::NNrm006, Code::NNrm008, Code::NNrm011]);
}

#[test]
fn repaired_tokens_keep_the_spans_of_what_was_written() {
    let source = "on tick { if a === b { n++ } }";
    let mut sink = Sink::new();
    let tokens = rewrite(lex_program(source, Span::new(0, source.len()), &mut sink), source, &mut sink);
    let eq = tokens.iter().find(|t| t.kind == TokenKind::EqEq).expect("==");
    assert_eq!(eq.span.slice(source), "===");
    let (_, notes) = sink.finish();
    assert_eq!(notes.iter().map(|d| d.span.slice(source)).collect::<Vec<_>>(), ["===", "++"]);
    assert!(notes.iter().all(|d| !d.message.is_empty()));
}

#[test]
fn nothing_panics_on_hostile_input_and_output_is_deterministic() {
    let seeds = [
        "@meow 8.0 for canvas\nstate { n: num = 0 }\non tick { state.n++ }\nview { draw.rect(0, 0, 40%, 1e3) }\n",
        "```meow\n@meow v8 base pixle for keybord\nlayers {\n  for i in 0..${n}% { spark: ${i * 2}deg }\n}\n```",
        "@meow 9.9\n${${${\u{0}\u{feff}“”\"\\\n#\n#12\n..5...1e+e 7x5 ++--++ === !== %)%}]",
        "@meow 7.0\n喵（）：&lt;&amp;&'`$@~^ \t\r\n elif not and or Math.PI Math. math.. float3( def f(: {",
        "@meow\n((((((((((((((((((((((((((((((((((((((((]]]]]]]]]]]]}}}}}}}}}}{{{{{{{{{{",
    ];
    let overrides = ParamOverrides::default();
    for seed in seeds {
        // Every byte range, on or off character boundaries.
        let step = (seed.len() / 40).max(1);
        for start in (0..=seed.len()).step_by(step) {
            for end in (start..=seed.len()).step_by(step) {
                let range = Span::new(start, end);
                let mut sink = Sink::new();
                let tokens = lex_program(seed, range, &mut sink);
                assert_eq!(tokens.iter().filter(|t| t.kind == TokenKind::Eof).count(), 1);
                let once = rewrite(tokens.clone(), seed, &mut sink);
                assert_eq!(once, rewrite(tokens, seed, &mut Sink::new()), "rewriting is a pure function");
                scan_slots(seed, range, &mut sink);
                for line in lines(seed, range) {
                    classify_top_line(line.slice(seed));
                }
            }
        }
        // Every prefix that is valid text, through the public pipeline.
        for end in (0..=seed.len()).filter(|&i| seed.is_char_boundary(i)) {
            let text = &seed[..end];
            let report = check(text, Some("canvas"));
            assert_eq!(report, check(text, Some("canvas")), "checking is deterministic");
            assert!(report.diagnostics.len() <= 10);
            let rendered = report.render(text);
            assert!(rendered.len() < 16_384, "rendering stays small");
            assert_eq!(parse(text).report.render(text), parse(text).report.render(text));
            // S2 built the formatter, so a prefix that parses now formats
            // (was `format(text).is_err()`); it must still be deterministic.
            assert_eq!(format(text).map(|o| o.value), format(text).map(|o| o.value));
            // S4 built folding and expansion, so a prefix that checks now
            // folds (was `is_err()`); both must still be deterministic.
            assert_eq!(fold(text, None, &overrides).map(|o| o.value), fold(text, None, &overrides).map(|o| o.value));
            assert_eq!(expand(text, None, &overrides).map(|o| o.value), expand(text, None, &overrides).map(|o| o.value));
        }
    }
}
