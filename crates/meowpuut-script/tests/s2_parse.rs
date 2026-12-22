//! S2: the parser (LANGUAGE.md §3.2, §3.4, §4, §9.4, §12.1, §13). Every code
//! the parser owns is produced by a real snippet, and a near miss does not
//! produce it.

use meowpuut_script::ast::{
    BlockName, CartValue, DeclBody, DeclNode, DeclSegment, ExprKind, ForIter, ItemKind, SlotUnit, StmtKind,
};
use meowpuut_script::{parse, Code, Phase};

/// Every code the parse leaves, errors and warnings first, then records.
fn codes(source: &str) -> Vec<Code> {
    let report = parse(source).report;
    report.diagnostics.iter().chain(&report.notes).map(|d| d.code).collect()
}

/// Asserts that `source` parses into a tree with no diagnostic at all.
fn clean(source: &str) {
    let parsed = parse(source);
    assert_eq!(codes(source), [], "{source}");
    assert_eq!(parsed.report.reached, Phase::Parsed, "{source}");
    assert!(parsed.file.is_some());
}

fn head(code: Code, source: &str) -> String {
    let report = parse(source).report;
    let d = report.diagnostics.iter().chain(&report.notes).find(|d| d.code == code).expect("the code");
    d.span.slice(source).to_string()
}

#[test]
fn a_file_with_every_item_form_parses_into_its_tree() {
    let source = "@meow 8.0 for keyboard.canvas\n\
        cart { needs: draw kit; rate: 30 }\n\
        kit {\n  deck: #F6F1E7 / #1B1F24 // paper\n}\n\
        params {\n  hue: num = 0.5 in 0..1 step 0.1\n}\n\
        struct P { x: num, y: num, }\n\
        let k = hue * 2\n\
        sprite dot 2x2 [kit.ink] {\n  1.\n  .1\n}\n\
        motifs {\n  for i in 0..3 {\n    spark at ${i * 10}% 50%\n  }\n}\n\
        save { best: num = 0 }\n\
        state {\n  ps: list<P, 4>\n  n: num = 0\n}\n\
        fn f(a, b: vec2) -> num { return a + b.x }\n\
        deckShader @ 38% { use f }\n\
        on press(p) { state.n += 1 }\n\
        view { draw.clear(kit.deck) }\n";
    clean(source);
    let file = parse(source).file.expect("parsed");
    let kinds: Vec<&str> = file
        .items
        .iter()
        .map(|item| match &item.kind {
            ItemKind::Decl(_) => "decl",
            ItemKind::Cart(_) => "cart",
            ItemKind::Kit(_) => "kit",
            ItemKind::Params(_) => "params",
            ItemKind::Struct(_) => "struct",
            ItemKind::Let(_) => "let",
            ItemKind::Fn(_) => "fn",
            ItemKind::State(_) => "state",
            ItemKind::Save(_) => "save",
            ItemKind::Sprite(_) => "sprite",
            ItemKind::Handler(_) => "on",
            ItemKind::View(_) => "view",
            ItemKind::Pet(_) => "pet",
        })
        .collect();
    assert_eq!(
        kinds,
        ["cart", "kit", "params", "struct", "let", "sprite", "decl", "save", "state", "fn", "decl", "on", "view"]
    );
    let Some(ItemKind::Cart(cart)) = file.items.first().map(|i| &i.kind) else { panic!("cart first") };
    assert_eq!(cart.entries.iter().map(|e| e.key.name.as_str()).collect::<Vec<_>>(), ["needs", "rate"]);
    assert!(matches!(&cart.entries[0].parsed, CartValue::Words(words) if words == &["draw", "kit"]));
    assert_eq!(cart.entries[1].parsed, CartValue::Integer(30));
    let ItemKind::Kit(kit) = &file.items[1].kind else { panic!("kit second") };
    assert!(matches!(&kit.entries[0].parsed, CartValue::Colors { dark: Some(_), .. }));
    let Some(ItemKind::Decl(motifs)) = file.items.get(6).map(|i| &i.kind) else { panic!("motifs") };
    assert_eq!(motifs.name.node, BlockName::Motifs);
    let DeclBody::Lines(nodes) = &motifs.body else { panic!("lines") };
    let [DeclNode::For(generator)] = nodes.as_slice() else { panic!("one generator") };
    let [DeclNode::Line(line)] = generator.body.as_slice() else { panic!("one line") };
    let slot = line.segments.iter().find_map(|s| match s {
        DeclSegment::Slot(slot) => Some(slot),
        DeclSegment::Raw(_) => None,
    });
    assert_eq!(slot.and_then(|s| s.unit.as_ref()).map(|u| u.node), Some(SlotUnit::Percent));
    let Some(ItemKind::Decl(shader)) = file.items.get(10).map(|i| &i.kind) else { panic!("shader") };
    assert!(matches!(&shader.body, DeclBody::Lines(n) if matches!(n.as_slice(), [DeclNode::Use(name)] if name.name == "f")));
    assert_eq!(shader.opacity.as_ref().map(|o| (o.node, o.span.slice(source))), Some((38.0, "38%")));
    assert!(file.trailing.is_none());
}

#[test]
fn a_c_shader_body_is_kept_raw() {
    let source = "@meow 8.0\ndeckShader @ 50% {\n  float4  meowShader (float2 uv) {\n    return float4(1); // }\n  }\n}\n";
    clean(source);
    let file = parse(source).file.expect("parsed");
    let Some(ItemKind::Decl(block)) = file.items.first().map(|i| &i.kind) else { panic!("block") };
    let DeclBody::LegacyShader(raw) = block.body else { panic!("raw C body") };
    assert!(raw.slice(source).contains("return float4(1);"));
    // In another block, the same text is legacy lines.
    let other = source.replace("deckShader", "layers");
    let file = parse(&other).file.expect("parsed");
    assert!(matches!(&file.items.first().map(|i| &i.kind), Some(ItemKind::Decl(b)) if matches!(b.body, DeclBody::Lines(_))));
}

#[test]
fn e_syn_001_expected_a_token() {
    assert_eq!(codes("@meow 8.0\nlet x =\n"), [Code::ESyn001]);
    assert_eq!(codes("@meow 8.0\nfn foo {\n}\n"), [Code::ESyn001], "a known keyword with a malformed head");
    assert_eq!(codes("@meow 8.0\nkit {\n  deck #fff\n}\n"), [Code::ESyn001]);
    assert_eq!(codes("@meow 8.0\nsave { best: [num; 2] }\n"), [Code::ESyn001], "a `save` field needs a default");
    assert_eq!(codes("@meow 8.0\nlayout { } type { }\n"), [Code::ESyn001], "one item per line");
    assert_eq!(codes("@meow 8.0\nlayout {// gap\n}\n"), [Code::ESyn001], "a comment once on its own line");
    assert_eq!(codes("@meow 8.0\nlayout { } } {\n"), [Code::ESyn003]);
    clean("@meow 8.0\nlet x = 1\nfn foo() { }\nkit {\n  deck: #fff\n}\nsave { best: num = 0 }\n");
}

#[test]
fn e_syn_002_is_reported_once_for_brace_less_blocks() {
    let python = "@meow 8.0\non tick:\n  state.n += 1\nview:\n  draw.clear(kit.deck)\non start {\n  if a:\n    f()\n}\n";
    assert_eq!(codes(python), [Code::ESyn002]);
    assert_eq!(codes("@meow 8.0\nlayers {\n  for i in 0..3:\n    a\n}\n"), [Code::ESyn002]);
    clean("@meow 8.0\non tick {\n  state.n += 1\n}\n");
    // Chat that ends in a colon is not a block.
    assert_eq!(codes("@meow 8.0\nlayout { }\non iOS:\n"), [Code::WSyn008]);
}

#[test]
fn e_syn_003_unbalanced_braces_seal_the_cascade() {
    let open = "@meow 8.0\non tick {\n  f()\nview {\n  g(\n";
    assert_eq!(codes(open), [Code::ESyn003]);
    assert_eq!(codes("@meow 8.0\n}\nview { x = ) }\n"), [Code::ESyn003]);
    assert_eq!(codes("@meow 8.0\nview {\n  f()\n}}\nlet x = )\n"), [Code::ESyn003]);
    // An unclosed `(` gives up on its item only; the next item is still read.
    assert_eq!(codes("@meow 8.0\nview {\n  draw.rect(\n}\non tick {\n  x = )\n}\n"), [Code::ESyn003, Code::ESyn001]);
    assert_eq!(codes("@meow 8.0\nlayers {\n  a ${x\n}\n"), [Code::ESyn003]);
    assert_eq!(codes("@meow 8.0\nsprite s 1x1 [kit.ink] {\n  1\nview {\n  f()\n}\n"), [Code::ESyn003]);
    assert_eq!(head(Code::ESyn003, "@meow 8.0\nview {\n  draw.rect(1,\n}\n"), "(");
    clean("@meow 8.0\non tick {\n  f()\n}\nview {\n  g()\n}\n");
}

#[test]
fn e_syn_004_unknown_item_with_a_suggestion() {
    let source = "@meow 8.0\npallete light {\n  deck: #fff\n}\n";
    assert_eq!(codes(source), [Code::ESyn004]);
    let report = parse(source).report;
    assert_eq!(report.diagnostics[0].did_you_mean.as_deref(), Some("`palette light`"));
    clean("@meow 8.0\npalette light {\n  deck: #fff\n}\n");
}

#[test]
fn e_syn_005_record_literal_in_a_header() {
    assert_eq!(codes("@meow 8.0\non tick {\n  if {a: 1}.a == 1 { f() }\n}\n"), [Code::ESyn005]);
    assert_eq!(codes("@meow 8.0\non tick {\n  for x in {a: [1]}.a { f(x) }\n}\n"), [Code::ESyn005]);
    clean("@meow 8.0\non tick {\n  if ({a: 1}).a == 1 { f({b: 2}) }\n}\n");
}

#[test]
fn e_syn_006_an_expression_is_not_a_statement() {
    assert_eq!(codes("@meow 8.0\non tick {\n  a + b\n  f()\n  c\n}\n"), [Code::ESyn006, Code::ESyn006]);
    clean("@meow 8.0\non tick {\n  f(a + b)\n  state.xs.push(1)\n}\n");
}

#[test]
fn e_syn_007_comparisons_do_not_chain() {
    assert_eq!(codes("@meow 8.0\nlet ok = a < b < c\n"), [Code::ESyn007]);
    assert_eq!(codes("@meow 8.0\nlet ok = a == b != c\n"), [Code::ESyn007]);
    clean("@meow 8.0\nlet ok = a < b && b < c\nlet eq = (a < b) == (c < d)\n");
}

#[test]
fn w_syn_008_the_script_ends_at_the_first_chat_line() {
    let source = "@meow 8.0\nlayout { }\nThanks! Here is more:\nview {\n}\ntype { }\n";
    assert_eq!(codes(source), [Code::WSyn008]);
    let parsed = parse(source);
    assert_eq!(parsed.report.reached, Phase::Parsed, "a warning does not stop the pipeline");
    let file = parsed.file.expect("parsed");
    assert_eq!(file.items.len(), 1);
    assert_eq!(file.trailing.map(|t| t.dropped_items), Some(2));
    assert!(parsed.report.diagnostics[0].message.contains("2 item(s)"));
    // Chat before the first item, comments and blank lines are not the end.
    clean("@meow 8.0\nHere you go.\n\n# a comment\n// another\nlayout { }\n\ntype { }\n");
}

#[test]
fn e_tir_003_reserved_constructs() {
    assert_eq!(codes("@meow 8.0\non tick {\n  loop { }\n  match x { }\n}\n"), [Code::ETir003, Code::ETir003]);
    assert_eq!(codes("@meow 8.0\nlet m = match\n"), [Code::ETir003]);
    clean("@meow 8.0\non tick {\n  for i in 0..3 {\n    if done { break }\n  }\n}\n");
}

#[test]
fn e_spr_001_sprite_size_rows_and_width() {
    let wrong = "@meow 8.0\nsprite snack 7x5 [kit.accent, kit.deck] {\n  .11..1.\n  1111.11\n  121111\n  1111.11\n}\n";
    assert_eq!(codes(wrong), [Code::ESpr001, Code::ESpr001]);
    assert_eq!(codes("@meow 8.0\nsprite big 33x2 [kit.ink] {\n  1\n}\n"), [Code::ESpr001]);
    assert_eq!(codes("@meow 8.0\nsprite gap 3x1 [kit.ink] {\n  1 1\n}\n"), [Code::ESpr001]);
    assert_eq!(codes("@meow 8.0\nsprite odd 2x1 [kit.ink] {\n  1g\n}\n"), [Code::ESpr001]);
    // §9.4, verbatim, with a comment line.
    clean("@meow 8.0\nsprite snack 7x5 [kit.accent, kit.deck] {\n  .11..1.\n  1111.11\n  // the middle\n  1211111\n  1111.11\n  .11..1.\n}\n");
}

#[test]
fn e_lim_002_too_many_program_tokens() {
    let many = |n: usize| format!("@meow 8.0\nlet a = [{}]\n", vec!["1"; n].join(","));
    assert_eq!(codes(&many(12_100)), [Code::ELim002]);
    clean(&many(11_900));
}

#[test]
fn e_lim_003_blocks_and_expressions_too_deep() {
    let blocks = |n: usize| format!("@meow 8.0\nfn g() {{\n{}f(){}}}\n", "if a {\n".repeat(n), "}\n".repeat(n));
    assert_eq!(codes(&blocks(16)), [Code::ELim003]);
    clean(&blocks(15));
    let parens = |n: usize| format!("@meow 8.0\nlet x = {}1{}\n", "(".repeat(n), ")".repeat(n));
    assert_eq!(codes(&parens(40)), [Code::ELim003]);
    clean(&parens(30));
    // The tree's depth counts too: a long sum is a deep tree.
    assert_eq!(codes(&format!("@meow 8.0\nlet x = 1{}\n", " + 1".repeat(40))), [Code::ELim003]);
    assert_eq!(codes(&format!("@meow 8.0\nlet x = a{}\n", ".b".repeat(40))), [Code::ELim003]);
    clean(&format!("@meow 8.0\nlet x = 1{}\n", " + 1".repeat(30)));
}

#[test]
fn e_lim_004_too_many_syntax_nodes() {
    // Legacy lines are no program tokens, so only the node count stops this.
    let lines = |n: usize| format!("@meow 8.0\nlayers {{\n{}}}\n", "a\n".repeat(n));
    assert_eq!(codes(&lines(64_001)), [Code::ELim004]);
    clean(&lines(63_990));
}

#[test]
fn e_lim_005_types_nest_at_most_four_deep() {
    assert_eq!(codes("@meow 8.0\nstate { a: [[[[[num; 2]; 2]; 2]; 2]; 2] }\n"), [Code::ELim005]);
    assert_eq!(codes("@meow 8.0\nstruct S { a: {b: {c: {d: [num; 2]}}} }\n"), [Code::ELim005], "a struct is a record");
    clean("@meow 8.0\nstate { a: [[[[num; 2]; 2]; 2]; 2] }\nstruct S { a: {b: {c: num}} }\n");
}

#[test]
fn reserved_words_and_computed_param_defaults() {
    // Owned by the checker's list (E-NAM-005, E-EFF-004), but only the
    // parser can see these two.
    assert_eq!(codes("@meow 8.0\nlet for = 3\nlet y = num\n"), [Code::ENam005, Code::ENam005]);
    assert_eq!(codes("@meow 8.0\nparams {\n  hue: num = 0.5 * 2 in 0..1\n}\n"), [Code::EEff004]);
    assert_eq!(head(Code::EEff004, "@meow 8.0\nparams {\n  c: color = kit.ink\n}\n"), "kit.ink");
    // Rule 7: reserved words are field names and record keys.
    clean("@meow 8.0\nlet r = {text: 1, for: 2}.for + p.color\nparams {\n  lo: num = -1 in -2..2\n}\n");
}

#[test]
fn n_nrm_010_c_style_for() {
    let source = "@meow 8.0\non tick {\n  for (let i = 0; i <= 3; i++) { f(i) }\n}\n";
    assert_eq!(codes(source), [Code::NNrm010]);
    let file = parse(source).file.expect("parsed");
    let Some(ItemKind::Handler(h)) = file.items.first().map(|i| &i.kind) else { panic!("handler") };
    let Some(StmtKind::For { iter: ForIter::Range { hi, .. }, .. }) = h.body.stmts.first().map(|s| &s.kind) else {
        panic!("range for")
    };
    assert!(matches!(hi.kind, ExprKind::Binary { .. }), "`<=` adds one to the bound");
    assert_eq!(codes("@meow 8.0\non tick {\n  for (let i = 0; i < n; i += 2) { }\n}\n"), [Code::ESyn001]);
    clean("@meow 8.0\non tick {\n  for i in 0..4 { f(i) }\n}\n");
}

#[test]
fn n_nrm_012_two_statements_on_one_line() {
    assert_eq!(codes("@meow 8.0\non tick {\n  a = 1  b = 2\n}\n"), [Code::NNrm012]);
    clean("@meow 8.0\non tick {\n  a = 1; b = 2\n}\n");
}

#[test]
fn n_nrm_014_if_as_a_value() {
    assert_eq!(codes("@meow 8.0\nlet x = if a { 1 } else { 2 }\n"), [Code::NNrm014]);
    assert_eq!(codes("@meow 8.0\nlet x = if a { 1 }\n"), [Code::ESyn001], "a value needs both branches");
    clean("@meow 8.0\nlet x = a ? 1 : 2\n");
}

#[test]
fn n_nrm_015_trailing_commas_and_extra_semicolons() {
    assert_eq!(codes("@meow 8.0\nfn f(a, b,) { }\n"), [Code::NNrm015]);
    assert_eq!(codes("@meow 8.0\nstate { r: {x: num,} }\n"), [Code::NNrm015]);
    assert_eq!(codes("@meow 8.0\non tick {\n  f();;\n}\n"), [Code::NNrm015]);
    assert_eq!(codes("@meow 8.0\nsprite s 1x1 [kit.ink,] {\n  1\n}\n"), [Code::NNrm015]);
    // Where the grammar has `[ "," ]`, or one `;` after a statement, nothing
    // is repaired.
    clean("@meow 8.0\nstruct P { x: num, }\non tick {\n  f(1, 2,);\n  g([1, 2,], {a: 1,})\n}\n");
}

#[test]
fn n_nrm_016_and_017_foreign_type_spellings() {
    assert_eq!(codes("@meow 8.0\nstate {\n  n: int = 0\n  s: string = \"a\"\n}\n"), [Code::NNrm016, Code::NNrm016]);
    assert_eq!(codes("@meow 8.0\nstate { m: enum(\"a\", \"b\") = \"a\" }\n"), [Code::NNrm017]);
    // A struct of that name keeps it.
    clean("@meow 8.0\nstruct int { x: num }\nstate {\n  p: int\n  m: \"a\" | \"b\" = \"a\"\n}\n");
}

#[test]
fn n_nrm_018_empty_event_parentheses() {
    assert_eq!(codes("@meow 8.0\non tick() { }\n"), [Code::NNrm018]);
    clean("@meow 8.0\non press(p) { }\non tick { }\n");
}

#[test]
fn n_nrm_019_top_level_needs_moves_into_cart() {
    let source = "@meow 8.0 for keyboard.canvas\nneeds: draw, kit\nview { }\n";
    assert_eq!(codes(source), [Code::NNrm019]);
    let file = parse(source).file.expect("parsed");
    let Some(ItemKind::Cart(cart)) = file.items.first().map(|i| &i.kind) else { panic!("a cart was made") };
    assert_eq!(cart.entries.first().map(|e| e.value.slice(source)), Some("draw, kit"));
    // Into an existing cart.
    let both = "@meow 8.0\ncart {\n  rate: 30\n}\nneeds {\n  draw\n}\n";
    assert_eq!(codes(both), [Code::NNrm019]);
    let file = parse(both).file.expect("parsed");
    assert_eq!(file.items.len(), 1);
    clean("@meow 8.0\ncart {\n  needs: draw kit\n}\n");
}

#[test]
fn lexical_errors_and_token_repairs_come_through_the_parser() {
    let source = "@meow 8.0\nlet s = \"open\nlet t = 3px\nlet u = #12\nlet v = 1；\n";
    assert_eq!(codes(source), [Code::ELex002, Code::ELex003, Code::ELex004, Code::ELex001]);
    let slot = "@meow 8.0\nlayers {\n  a ${x === 1 and y}\n}\n";
    assert_eq!(codes(slot), [Code::NNrm006, Code::NNrm006]);
}

#[test]
fn independent_errors_are_all_reported_in_one_run() {
    let source = "@meow 8.0\nfn f() {\n  return a < b < c\n  x = )\n}\nview { y = ] }\nlet z = (1\nkit {\n  oops\n}\n";
    assert_eq!(codes(source), [Code::ESyn007, Code::ESyn001, Code::ESyn001, Code::ESyn003, Code::ESyn001]);
    let parsed = parse(source);
    assert!(parsed.file.is_none());
    assert_eq!(parsed.report.reached, Phase::Routed);
    // At most ten, however many there are.
    let many = format!("@meow 8.0\non tick {{\n{}}}\n", "  a + b\n".repeat(30));
    assert_eq!(codes(&many).len(), 10);
}
