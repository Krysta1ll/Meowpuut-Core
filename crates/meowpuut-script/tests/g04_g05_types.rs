//! `G-04` (`image`, `asset.image`, LANGUAGE.md §9.5) and `G-05`
//! (structured `save`, `MSB1` schema hash, §4 `saveType`, §16.5a).

use meowpuut_script::check::{analyze, save::sha256};
use meowpuut_script::diag::Sink;
use meowpuut_script::host::HostId;
use meowpuut_script::{check, parse, Code, Report};

const THEME: &str = "@meow 8.0\n";
const CANVAS: &str = "@meow 8.0 for keyboard.canvas\n";

fn codes(report: &Report) -> Vec<Code> {
    report.diagnostics.iter().map(|d| d.code).collect()
}

fn errors(header: &str, body: &str) -> Vec<Code> {
    let source = format!("{header}{body}");
    let report = check(&source, None);
    codes(&report).into_iter().filter(|c| c.as_str().starts_with("E-")).collect()
}

#[test]
fn asset_image_binds_only_at_the_top_level_with_a_literal_id() {
    let id = format!("img:{}", "0a".repeat(32));
    assert_eq!(errors(THEME, &format!("let photo = asset.image(\"{id}\")\nlet w = asset.width(photo)\n")), []);
    assert_eq!(errors(CANVAS, "let photo = asset.image(\"builtin:paw_01\")\nview { }\n"), []);
    // E-AST-001: not the id shape, or not a literal.
    assert_eq!(errors(THEME, "let photo = asset.image(\"img:ABC\")\n"), [Code::EAst001]);
    assert_eq!(errors(THEME, "let photo = asset.image(\"builtin:Paw\")\n"), [Code::EAst001]);
    // E-AST-002: a fifth distinct image; a repeated id takes no new slot.
    let four = "let a = asset.image(\"builtin:a\")\nlet b = asset.image(\"builtin:b\")\nlet c = asset.image(\"builtin:c\")\nlet d = asset.image(\"builtin:d\")\n";
    assert_eq!(errors(THEME, &format!("{four}let e = asset.image(\"builtin:a\")\n")), []);
    assert_eq!(errors(THEME, &format!("{four}let e = asset.image(\"builtin:e\")\n")), [Code::EAst002]);
    // E-AST-003: inside an expression, or outside a top-level `let`.
    assert_eq!(errors(THEME, "let w = asset.width(asset.image(\"builtin:a\"))\n"), [Code::EAst003]);
    assert_eq!(errors(CANVAS, "view {\n  let p = asset.image(\"builtin:a\")\n}\n"), [Code::EAst003]);
}

#[test]
fn image_is_never_stored() {
    assert_eq!(errors(CANVAS, "state { p: image }\nview { }\n"), [Code::ETyp001]);
    assert_eq!(errors(CANVAS, "save { p: image = 0 }\nview { }\n"), [Code::ESav001]);
}

/// A `save` of `n` scalar cells in one array field and one `num` field.
fn cells(n: usize) -> String {
    let zeros = vec!["0"; n - 1].join(", ");
    format!("save {{\n  a: [num; {}] = [{zeros}]\n  b: num = 0\n}}\nview {{ }}\n", n - 1)
}

#[test]
fn save_layout_limits_are_e_sav_001() {
    assert_eq!(errors(CANVAS, &cells(256)), []);
    assert_eq!(errors(CANVAS, &cells(257)), [Code::ESav001]);
    let fields: String = (0..33).map(|i| format!("  f{i}: num = 0\n")).collect();
    assert_eq!(errors(CANVAS, &format!("save {{\n{fields}}}\nview {{ }}\n")), [Code::ESav001]);
    assert_eq!(errors(CANVAS, "save { t: text = \"hi\" }\nview { }\n"), [Code::ESav001]);
    assert_eq!(errors(CANVAS, "save { xs: list<num, 4> = [] }\nview { }\n"), [Code::ESav001]);
    let rich = "struct P { x: num, y: num }\nsave {\n  pos: P = {x: 1, y: 2}\n  mode: \"a\" | \"b\" = \"a\"\n  tint: color = #FF0000\n  v: vec3 = vec3(0)\n  best: [num; 4] = [0, 0, 0, 0]\n  lit: bool = true\n}\nview { }\n";
    let report = check(&format!("{CANVAS}{rich}"), None);
    assert!(!report.has_errors(), "{}", report.render(&format!("{CANVAS}{rich}")));
    assert_eq!(report.checked.map(|c| c.save_slots), Some(2 + 1 + 4 + 3 + 4 + 1));
}

fn schema_hash(body: &str) -> [u8; 32] {
    let source = format!("{CANVAS}{body}view {{ }}\n");
    let file = parse(&source).file.expect("parses");
    let mut sink = Sink::new();
    let checked = analyze(&file, &source, HostId::KeyboardCanvas, &mut sink).expect("checks");
    checked.save_schema_hash()
}

#[test]
fn schema_hash_ignores_formatting_and_follows_field_layout() {
    let base = schema_hash("save {\n  best: num = 0\n  pos: {x: num, y: num} = {x: 0, y: 0}\n  mode: \"a\" | \"b\" = \"a\"\n}\n");
    // Spacing, comments, defaults, a struct name and enum member order.
    let same = schema_hash(
        "struct P { x: num, y: num }\nsave {\n  best:num=12   // record\n\n  pos: P = {x: 3, y: 4}\n  mode: \"b\" | \"a\" = \"b\"\n}\n",
    );
    assert_eq!(base, same);
    let swapped = schema_hash("save {\n  pos: {x: num, y: num} = {x: 0, y: 0}\n  best: num = 0\n  mode: \"a\" | \"b\" = \"a\"\n}\n");
    assert_ne!(base, swapped);
    let inner = schema_hash("save {\n  best: num = 0\n  pos: {y: num, x: num} = {x: 0, y: 0}\n  mode: \"a\" | \"b\" = \"a\"\n}\n");
    assert_ne!(base, inner);
}

#[test]
fn sha256_matches_the_fips_vector() {
    let hex: String = sha256(b"abc").iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}
