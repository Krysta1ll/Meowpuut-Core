//! S2: the canonical formatter (LANGUAGE.md §13). The invariant is
//! `format(format(x)) == format(x)`, held on the four examples of §4.1–§4.4,
//! on every repair the parser makes, and on damaged copies of the examples.

use meowpuut_script::fmt::{print, FmtOptions};
use meowpuut_script::ast::ItemKind;
use meowpuut_script::host::{Cap, CapSet};
use meowpuut_script::{format, parse, Code, Phase};

mod common;

use common::{EXAMPLES, EXAMPLE_A, EXAMPLE_B};


/// Formats `source` and checks that the result is a fixed point (it
/// formats to itself and needs no repair) and reads back as the same tree.
fn canonical(source: &str) -> String {
    let once = format(source).map(|o| o.value).unwrap_or_else(|r| panic!("{source}\n{}", r.render(source)));
    let again = format(&once).map(|o| o.value).unwrap_or_else(|r| panic!("{once}\n{}", r.render(&once)));
    assert_eq!(again, once, "formatting is idempotent");
    let report = parse(&once).report;
    assert_eq!(report.diagnostics.len() + report.notes.len(), 0, "{once}");
    assert_eq!(shape(&once), shape(source), "the same tree:\n{source}\n---\n{once}");
    once
}

/// The items of a parsed file with every span and expression id erased,
/// as a sorted list: the tree, minus positions and item order (which the
/// formatter changes on purpose).
fn shape(source: &str) -> Vec<String> {
    let file = parse(source).file.unwrap_or_else(|| panic!("parses:\n{source}"));
    // S3: the formatter maintains `cart { needs }` from the checker (§8.2),
    // so that entry (and a `cart` holding nothing else) is not compared.
    let mut items: Vec<String> = file
        .items
        .iter()
        .filter_map(|item| match &item.kind {
            ItemKind::Cart(block) => {
                let mut block = block.clone();
                block.entries.retain(|e| e.key.name != "needs");
                (!block.entries.is_empty()).then(|| erase(&format!("{:?}", ItemKind::Cart(block))))
            }
            kind => Some(erase(&format!("{kind:?}"))),
        })
        .collect();
    items.sort();
    items
}

fn erase(debug: &str) -> String {
    let mut out = String::new();
    let mut rest = debug;
    loop {
        let span = rest.find("Span { start: ");
        let id = rest.find("ExprId(");
        let (at, close) = match (span, id) {
            (Some(s), Some(i)) if i < s => (i, ')'),
            (Some(s), _) => (s, '}'),
            (None, Some(i)) => (i, ')'),
            (None, None) => break,
        };
        out.push_str(&rest[..at]);
        out.push('_');
        rest = rest[at..].find(close).map_or("", |end| &rest[at + end + 1..]);
    }
    out.push_str(rest);
    out
}

/// `format(x)` reads back as the tree `x` was read as.
fn same_tree(source: &str) {
    let once = format(source).map(|o| o.value).unwrap_or_else(|r| panic!("{source}\n{}", r.render(source)));
    assert_eq!(shape(&once), shape(source), "{source}\n---\n{once}");
}

#[test]
fn the_four_examples_parse_clean_and_format_to_a_fixed_point() {
    for source in EXAMPLES {
        let parsed = parse(source);
        assert_eq!(parsed.report.reached, Phase::Parsed);
        assert!(parsed.report.diagnostics.is_empty() && parsed.report.notes.is_empty(), "{source}");
        canonical(source);
    }
    // §4.1 is canonical once its header names the default host (§2.1).
    assert_eq!(canonical(EXAMPLE_A), EXAMPLE_A.replacen("@meow 8.0\n", "@meow 8.0 for keyboard.theme\n", 1));
}

#[test]
fn example_b_is_reordered_with_shaders_after_functions() {
    let expected = r##"@meow 8.0 for keyboard.theme

params {
  hue: num = 0.5 in 0..1
  peaks: num = 4 in 2..6 step 1
}

let paper = hsl(hue, 0.28, 0.92)
let ink = hsl(hue, 0.3, 0.15)
let tint = scheme(hsl(hue, 0.38, 0.32), hsl(hue, 0.36, 0.58))

palette light {
  deck: ${paper} -> ${shade(paper, -0.06)} @ 180deg
  bar: ${shade(paper, 0.03)} ink ${ink} / ${mix(ink, paper, 0.35)}
  pill: #3E6B68 -> #2E5250 text ${paper}
  keys: ${shade(paper, 0.04)} util ${shade(paper, -0.08)} text ${ink} border ${mix(ink, paper, 0.7)} accent #3E6B68
}

motifs {
  for i in 0..peaks {
    mountainRange at ${(i + 0.5) / peaks * 100}% 82% scale ${0.9 + 0.25 * (i % 2)}x rot 0deg ${tint} @ 24%
  }
  if peaks <= 4 {
    moonPhase at 84% 20% scale 0.75x rot -12deg #C9A96E / #DFC189 @ 32%
  }
}

layout { }
type { }

fn mist(uv: vec2, time: num, accent: vec3) -> vec4 {
  var v = 0
  for i in 0..3 {
    let k = 1.7 + i * 1.3
    v += sin(uv.x * k + time * 0.3 + cos(uv.y * k * 0.8)) / k
  }
  return vec4(mix(accent, vec3(1), 0.2 + 0.2 * v), 0.4)
}

deckShader @ 38% { use mist }
"##;
    assert_eq!(canonical(EXAMPLE_B), expected);
}

#[test]
fn items_are_ordered_by_group_and_stable_within_one() {
    let source = "@meow 8.0\nview { }\non b { }\non a { }\ncapShader { use g }\nfn g() { }\nstate { n: num = 0 }\nsave { s: num = 0 }\nlayers { }\nsprite d 1x1 [kit.ink] {\n  1\n}\nlet y = 2\nlet x = 1\nstruct P { x: num }\nparams { p: num = 1 }\nkit { ink: #000 }\ncart { rate: 30 }\n";
    let heads: Vec<String> = canonical(source)
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with(' ') && !l.starts_with('}'))
        .map(str::to_string)
        .collect();
    assert_eq!(
        heads,
        [
            "@meow 8.0 for keyboard.theme", "cart {", "kit {", "params {", "struct P { x: num }", "let y = 2", "let x = 1",
            "sprite d 1x1 [kit.ink] {", "layers { }", "save {", "state {", "fn g() { }", "capShader { use g }",
            "on b { }", "on a { }", "view { }"
        ]
    );
}

#[test]
fn parentheses_are_the_fewest_that_keep_the_tree() {
    let source = "@meow 8.0\nlet v = (-(-x)) + (-(1 - 2)) - ((3 - 4) * (!(!b)))\nlet w = ((a ? b : c) ? d : e)\nlet q = a ? (b ? c : d) : (e ? f : g)\nlet r = ((a < b) == (c < d))\nlet s = (a + b).x + (-a).y + (f(x))(y)[(0)]\nlet t = (a - (b - c)) + ((a - b) - c) + (a * (b / c))\nlet u = (a || b) && (c || (d && e))\n";
    let expected = "@meow 8.0 for keyboard.theme\n\nlet v = -(-x) + -(1 - 2) - (3 - 4) * !(!b)\nlet w = (a ? b : c) ? d : e\nlet q = a ? b ? c : d : e ? f : g\nlet r = (a < b) == (c < d)\nlet s = (a + b).x + (-a).y + f(x)(y)[0]\nlet t = a - (b - c) + (a - b - c) + a * (b / c)\nlet u = (a || b) && (c || d && e)\n";
    assert_eq!(canonical(source), expected);
    // Rule 1: a record literal in a header keeps (or gets) its parentheses.
    let header = "@meow 8.0\non tick {\n  if ({a: 1}).a == 1 { f({b: 2}) }\n  for x in ({a: [1]}).a { }\n}\n";
    let formatted = canonical(header);
    assert!(formatted.contains("if ({a: 1}).a == 1 {"), "{formatted}");
    assert!(formatted.contains("for x in ({a: [1]}).a { }"), "{formatted}");
}

#[test]
fn literals_print_in_one_spelling() {
    let source = "@meow 8.0\nlet c = #abc\nlet d = #11223344\nlet e = 1.50\nlet f = 0.000001\nlet g = 1e15\nlet h = 2.5e-3s\nlet i = 90deg\nlet j = “curly”\nlet k = 40%\n";
    let expected = "@meow 8.0 for keyboard.theme\n\nlet c = #AABBCC\nlet d = #11223344\nlet e = 1.5\nlet f = 0.000001\nlet g = 1000000000000000\nlet h = 0.0025s\nlet i = 90deg\nlet j = \"curly\"\nlet k = 0.4\n";
    assert_eq!(canonical(source), expected);
}

#[test]
fn every_repair_formats_to_its_canonical_spelling() {
    let cases = [
        ("```meow\n@meow v8 for canvas\non tick() { state.n++ }\n```\nEnjoy!", "@meow 8.0 for keyboard.canvas\n\non tick {\n  state.n += 1\n}\n"),
        ("@meow 8.0\nconst k = 3\nvar m = 2\n", "@meow 8.0 for keyboard.theme\n\nlet k = 3\nlet m = 2\n"),
        ("@meow 8.0\nfunction f(a) { return a === 1 and not b }\n", "@meow 8.0 for keyboard.theme\n\nfn f(a) {\n  return a == 1 && !b\n}\n"),
        ("@meow 8.0\ndef g(a): {\n  return Math.sin(a) * Math.PI\n}\n", "@meow 8.0 for keyboard.theme\n\nfn g(a) {\n  return sin(a) * 3.14159\n}\n"),
        ("@meow 8.0\nlet p = float2(1, 2)\n", "@meow 8.0 for keyboard.theme\n\nlet p = vec2(1, 2)\n"),
        ("@meow 8.0\non tick {\n  for (let i = 0; i <= 3; i++) { f(i) }\n}\n", "@meow 8.0 for keyboard.theme\n\non tick {\n  for i in 0..3 + 1 {\n    f(i)\n  }\n}\n"),
        ("@meow 8.0\non tick {\n  a = 1  b = 2;;\n}\n", "@meow 8.0 for keyboard.theme\n\non tick {\n  a = 1\n  b = 2\n}\n"),
        ("@meow 8.0\non tick {\n  if a { } elif b { } elseif c { }\n}\n", "@meow 8.0 for keyboard.theme\n\non tick {\n  if a { } else if b { } else if c { }\n}\n"),
        ("@meow 8.0\nlet x = if a { 1 } else { 2 }\n", "@meow 8.0 for keyboard.theme\n\nlet x = a ? 1 : 2\n"),
        ("@meow 8.0\nfn f(a, b,) { }\n", "@meow 8.0 for keyboard.theme\n\nfn f(a, b) { }\n"),
        ("@meow 8.0\nstate {\n  n: int = 0\n  m: enum(\"a\", \"b\") = \"a\"\n}\n", "@meow 8.0 for keyboard.theme\n\nstate {\n  n: num = 0\n  m: \"a\" | \"b\" = \"a\"\n}\n"),
        ("@meow 8.0\nneeds: draw, kit\nview { }\n", "@meow 8.0 for keyboard.theme\n\ncart {\n  needs: draw, kit\n}\n\nview { }\n"),
        ("@meow 8.0\nneeds {\n  draw // to draw\n  kit\n}\ncart { rate: 30 }\n", "@meow 8.0 for keyboard.theme\n\ncart {\n  rate: 30\n  needs: draw kit\n}\n"),
    ];
    for (written, expected) in cases {
        assert_eq!(canonical(written), expected, "{written}");
    }
}

#[test]
fn legacy_lines_keep_their_text_and_lose_their_comments() {
    let source = "@meow 8.0\nkeycap {   # the caps\n  radius: 12pt   // round\n  artisan space { motif paw accent #FF8800 }\n}\nmotifs { for i in 0..2 { spark at ${ i*10 }% 50% } }\ndeckShader {\n  float4 meowShader(float2 uv) {\n    return float4(1); // keep me\n  }\n}\n";
    let expected = "@meow 8.0 for keyboard.theme\n\nkeycap {\n  radius: 12pt\n  artisan space { motif paw accent #FF8800 }\n}\n\nmotifs {\n  for i in 0..2 {\n    spark at ${i * 10}% 50%\n  }\n}\n\ndeckShader {\n  float4 meowShader(float2 uv) {\n    return float4(1); // keep me\n  }\n}\n";
    assert_eq!(canonical(source), expected);
}

#[test]
fn layout_mew_lines_are_rules_and_keep_their_text_and_place() {
    // LAYOUT.md §14.5: a `//@mew ` with only blanks before it on its line (or after `layout {`) is a rule to Core. It
    // stays as written, on its own line at the indent around it; any other comment, a `//@mew ` after text included,
    // goes.
    let source = "@meow 8.0 for keyboard.theme
layout { //@mew bar: float 70% x 10% y 5% h 80%
  bar: float 70%   // the old Core's bar
\t//@mew for page 0 {
    //@mew   place slot=0.0: 2% 4% 7% 18% rot 20 z 1   
  //@mew }
  for landscape {
      //@mew key slot=0.3: legend 0
    place slot=0.0: 5% 0row 1u 1row
  }
  cell first: rect //@mew cell first: pill
  //@mew cells: single
}

palette light {
  keys: #FFFFFF // a //@mew here is a comment
  //@mew keys: #000000
}

layout {
  //@mew for page 1 { place slot=0.0: 1% 1% 1u 1row }
}
";
    let expected = "@meow 8.0 for keyboard.theme

layout {
  //@mew bar: float 70% x 10% y 5% h 80%
  bar: float 70%
  //@mew for page 0 {
  //@mew   place slot=0.0: 2% 4% 7% 18% rot 20 z 1
  //@mew }
  for landscape {
    //@mew key slot=0.3: legend 0
    place slot=0.0: 5% 0row 1u 1row
  }
  cell first: rect
  //@mew cells: single
}

palette light {
  keys: #FFFFFF
}

layout {
  //@mew for page 1 { place slot=0.0: 1% 1% 1u 1row }
}
";
    assert_eq!(canonical(source), expected);
    // A `//@mew` line is part of the program: the canonical form tells a change to one apart.
    assert_ne!(canonical(&source.replace("rot 20", "rot 30")), expected);
}

#[test]
fn the_inferred_needs_is_written_back_into_cart() {
    let source = "@meow 8.0 for keyboard.canvas\ncart {\n  rate: 30\n  needs: draw\n}\nview { }\n";
    let file = parse(source).file.expect("parsed");
    let needs = CapSet::of(&[Cap::Time, Cap::Draw, Cap::Kit]);
    let written = print(&file, source, &FmtOptions { needs: Some(needs) });
    assert_eq!(written, "@meow 8.0 for keyboard.canvas\n\ncart {\n  rate: 30\n  needs: draw kit time\n}\n\nview { }\n");
    // No cart: one is made; an empty set removes the entry.
    let bare = "@meow 8.0\nview { }\n";
    let file = parse(bare).file.expect("parsed");
    let made = print(&file, bare, &FmtOptions { needs: Some(CapSet::of(&[Cap::Draw])) });
    assert_eq!(made, "@meow 8.0 for keyboard.theme\n\ncart {\n  needs: draw\n}\n\nview { }\n");
    let file = parse(source).file.expect("parsed");
    let none = print(&file, source, &FmtOptions { needs: Some(CapSet::EMPTY) });
    assert_eq!(none, "@meow 8.0 for keyboard.canvas\n\ncart {\n  rate: 30\n}\n\nview { }\n");
    // S3: `format` checks the file, finds `draw` unused (`W-CAP-002`) and
    // writes back the inferred, empty set.
    assert_eq!(format(source).map(|o| o.value).expect("formats"), none);
}

#[test]
fn only_a_clean_n_path_file_formats() {
    assert!(format("@meow 6.0\nlayout { }\n").map(|o| o.value).is_err(), "a legacy file is not ours to format");
    assert!(format("@meow 8.0 for nowhere\nlayout { }\n").map(|o| o.value).is_err(), "a header error stops formatting");
    let err = format("@meow 8.0\nlet x =\n").map(|o| o.value).expect_err("a syntax error stops formatting");
    assert!(err.diagnostics.iter().any(|d| d.code == Code::ESyn001));
    assert_eq!(err.reached, Phase::Routed);
}

#[test]
fn damaged_examples_never_panic_and_format_to_a_fixed_point_when_they_parse() {
    let mut variants: Vec<String> = Vec::new();
    for source in EXAMPLES {
        let lines: Vec<&str> = source.lines().collect();
        for skip in 0..lines.len() {
            let mut kept = lines.clone();
            kept.remove(skip);
            variants.push(kept.join("\n"));
        }
        for end in (0..=source.len()).filter(|&i| source.is_char_boundary(i)).step_by(7) {
            variants.push(source[..end].to_string());
        }
    }
    let mut formatted = 0usize;
    for text in &variants {
        let parsed = parse(text);
        assert_eq!(parsed, parse(text), "parsing is deterministic");
        assert!(parsed.report.diagnostics.len() <= 10);
        assert_eq!(parsed.file.is_some(), parsed.report.reached == Phase::Parsed);
        if let Ok(once) = format(text).map(|o| o.value) {
            formatted += 1;
            assert_eq!(format(&once).map(|o| o.value).as_ref(), Ok(&once), "not a fixed point:\n{text}\n---\n{once}");
            same_tree(text);
        }
    }
    assert!(formatted > variants.len() / 4, "most damaged copies still parse ({formatted} of {})", variants.len());
}

#[test]
fn random_token_soup_never_panics_and_formats_to_a_fixed_point() {
    const PIECES: [&str; 81] = [
        "let ", "x", " = ", "{", "}", "(", ")", "[", "]", "\n", "\n", "\n", " ", "  ", "if ", "for ", " in ", "..",
        "1", "0.5", "#fff", "\"s\"", " + ", "-", " * ", " < ", ">", " == ", " ? ", ": ", ", ", ";", ".", "on tick ",
        "view ", "fn f(", "state ", "layers {", "${", "sprite s 2x2 [kit.ink] {\n", "1.\n", ".1\n", "cart {",
        "needs: ", "use ", "// c\n", "list<num, 2>", "num", " else ", "return ", "%", "!", "struct S {",
        "params {", "save {", "deckShader {", "float4 meowShader(", "a: ", "def ", "elif ", "++", "===", "“q”",
        "motifs {\n", "  spark at ${i}% 1%\n", "kit.ink", "state.n", "draw.rect(", "40%", "# x\n", "@ 38% ", "while ",
        "palette light {\n", "  deck: ${x} / #000\n", "}\n", "for i in 0..2 {\n", "if a {\n",
        "  artisan space { motif x }\n", "kit {\n", "  ink: #000 // c\n", "needs {\n",
    ];
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = move || {
        // xorshift64*: a fixed sequence, so a failure always reproduces.
        seed ^= seed >> 12;
        seed ^= seed << 25;
        seed ^= seed >> 27;
        seed.wrapping_mul(0x2545_F491_4F6C_DD1D)
    };
    let mut formatted = 0usize;
    for _ in 0..4000 {
        let mut text = String::from("@meow 8.0 for keyboard.canvas\n");
        let len = next() % 60;
        for _ in 0..len {
            text.push_str(PIECES[(next() % PIECES.len() as u64) as usize]);
        }
        let parsed = parse(&text);
        assert!(parsed.report.diagnostics.len() <= 10);
        let _ = meowpuut_script::check(&text, None);
        if let Ok(once) = format(&text).map(|o| o.value) {
            formatted += 1;
            assert_eq!(format(&once).map(|o| o.value).as_ref(), Ok(&once), "not a fixed point:\n{text}\n---\n{once}");
            same_tree(&text);
        }
    }
    assert!(formatted > 100, "the soup should parse now and then ({formatted})");
}
