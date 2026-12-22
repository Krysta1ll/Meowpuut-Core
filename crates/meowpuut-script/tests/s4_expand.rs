//! S4: slots and generators into legacy text through `expand()` (LANGUAGE.md
//! §2.3 C7, §3.1 rules 2–5, §14.3), the static-bound invariant of §6.4, and
//! the codes the expander owns.

mod common;

use meowpuut_script::ast::BlockName;
use meowpuut_script::expand::print::{colour, number};
use meowpuut_script::fold::{constants, ParamValue};
use meowpuut_script::{check, diag::Sink, expand, fold, host::HostId, parse, Code, Expanded, ParamOverrides, Phase};

fn with(values: &[(&str, f64)]) -> ParamOverrides {
    ParamOverrides { values: values.iter().map(|(n, v)| (n.to_string(), ParamValue::Num(*v))).collect() }
}

fn expanded(source: &str, overrides: &ParamOverrides) -> Expanded {
    expand(source, None, overrides).map(|o| o.value).unwrap_or_else(|r| panic!("does not expand:\n{}", r.render(source)))
}

fn block(x: &Expanded, name: BlockName) -> &[String] {
    x.blocks.iter().find(|b| b.name == name).map(|b| b.lines.as_slice()).unwrap_or(&[])
}

fn err_codes(source: &str) -> (Phase, Vec<Code>) {
    match expand(source, None, &ParamOverrides::default()).map(|o| o.value) {
        Ok(_) => (Phase::Expanded, Vec::new()),
        Err(r) => (r.reached, r.diagnostics.iter().map(|d| d.code).collect()),
    }
}

/// The static bound of the bake that `check` reported (0 when nothing bakes).
fn bake_bound(source: &str) -> u64 {
    check(source, None).checked.expect("checked").bounds.iter().find(|b| b.entry.starts_with("bake")).map_or(0, |b| b.fuel.worst)
}

#[test]
fn example_b_expands_to_five_motif_lines_at_peaks_4() {
    let x = expanded(common::EXAMPLE_B, &ParamOverrides::default());
    let motifs = block(&x, BlockName::Motifs);
    assert_eq!(motifs.len(), 5);
    assert_eq!(motifs[0], "mountainRange at 12.5% 82% scale 0.9x rot 0deg #337171 / #6DBABA @ 24%");
    assert_eq!(motifs[1], "mountainRange at 37.5% 82% scale 1.15x rot 0deg #337171 / #6DBABA @ 24%");
    assert_eq!(motifs[4], "moonPhase at 84% 20% scale 0.75x rot -12deg #C9A96E / #DFC189 @ 32%");
    assert_eq!(block(&x, BlockName::PaletteLight)[0], "deck: #E5F0F0 -> #D7E2E2 @ 180deg");
    assert!(x.text.starts_with("@meow 6.0\n\npalette light {\n  deck: #E5F0F0"));
    assert!(!x.text.contains("${") && !x.text.contains("for i") && !x.text.contains("deckShader"));
    assert_eq!(x.shaders.len(), 1);
    assert_eq!((x.shaders[0].block, x.shaders[0].opacity.as_deref(), x.shaders[0].function.as_str()), (BlockName::DeckShader, Some("38%"), "mist"));
    assert!(block(&x, BlockName::DeckShader).is_empty());
    // The slider moves the generators: peaks 6 drops the moon, 2 keeps it.
    for (peaks, lines) in [(6.0, 6), (2.0, 3), (3.4, 4), (99.0, 6)] {
        let x = expanded(common::EXAMPLE_B, &with(&[("peaks", peaks)]));
        assert_eq!(block(&x, BlockName::Motifs).len(), lines, "peaks = {peaks}");
    }
}

#[test]
fn a_t0_file_expands_to_itself() {
    let x = expanded(common::EXAMPLE_A, &ParamOverrides::default());
    let want = "@meow 6.0\n\nsurface {\n  material: enamel 72%\n  glass: cloud soft\n}\n\npalette light {\n  deck: #DCE8E6 -> #C8DAD7 @ 180deg\n  bar: #E7F0EE ink #1F3332 / #556E6C\n  pill: #3E6B68 -> #2E5250 text #F7FBFA\n  keys: #EAF2F0 util #D4E2DF text #1C2F2E border #A9C1BE accent #3E6B68\n}\n\nlayout { }\n\ntype { }\n";
    assert_eq!(x.text, want);
    for b in &x.blocks {
        for line in &b.lines {
            assert!(common::EXAMPLE_A.contains(&format!("  {line}\n")), "`{line}` is a source line");
        }
    }
    assert_eq!((x.fuel_used, x.shaders.len()), (0, 0));
    let based = expanded("@meow 8.0 base pixel\nlayout { }\n", &ParamOverrides::default());
    assert_eq!(based.text, "@meow 6.0 base pixel\n\nlayout { }\n");
}

#[test]
fn slots_print_by_position_kind() {
    let source = "@meow 8.0\nparams { k: num = 0.5 in 0..1 }\n\
        let tint = scheme(#102030, #405060)\n\
        keycap {\n  style: r ${k * 20}pt opacity ${k}x shadow ${12.345678}%\n}\n\
        layers {\n  stars count ${round(k * 7)} at ${1 / 3 * 100}% 50% ${alpha(#FF0000, 0.5)} @ ${k * 0}%\n}\n\
        motifs {\n  moonPhase at 10% 20% rot ${-0.0}deg ${shade(tint, 0.5)} @ 5%\n}\n";
    let x = expanded(source, &ParamOverrides::default());
    assert_eq!(block(&x, BlockName::Keycap), ["style: r 10pt opacity 50% shadow 12.3457%"]);
    assert_eq!(block(&x, BlockName::Layers), ["stars count 4 at 33.3333% 50% #FF000080 @ 0%"]);
    assert_eq!(block(&x, BlockName::Motifs), ["moonPhase at 10% 20% rot 0deg #889098 / #A0A8B0 @ 5%"]);
}

#[test]
fn numbers_and_colours_print_as_rule_4_and_5_say() {
    let cases = [(0.0, "0"), (-0.0, "0"), (12.5, "12.5"), (0.1 + 0.2, "0.3"), (1234567.0, "1234570"), (-0.000012345678, "-0.0000123457"), (1e15, "1000000000000000"), (2.0 / 3.0, "0.666667"), (100.0, "100")];
    for (v, text) in cases {
        assert_eq!(number(v), text, "{v}");
    }
    assert_eq!(colour([1.0, 0.5, 0.0, 1.0]), "#FF8000");
    assert_eq!(colour([0.0, 0.0, 0.0, 0.5]), "#00000080");
}

#[test]
fn e_gen_002_expansion_over_a_block_limit() {
    let motifs = |gen: &str, extra: &str| format!("@meow 8.0\nmotifs {{\n{extra}  for i in {gen} {{\n    moonPhase at ${{i * 10}}% 20%\n  }}\n}}\n");
    assert_eq!(err_codes(&motifs("0..9", "")), (Phase::Folded, vec![Code::EGen002]));
    assert_eq!(err_codes(&motifs("0..8", "")), (Phase::Expanded, vec![]));
    let one_more = "  moonPhase at 1% 1%\n";
    assert_eq!(err_codes(&motifs("0..8", one_more)), (Phase::Folded, vec![Code::EGen002]), "literal lines count too");
    let rigs = "@meow 8.0\nrigs {\n  for i in 0..13 { cat at ${i}% 50% }\n}\n";
    assert_eq!(err_codes(rigs).1, [Code::EGen002]);
    let layers = "@meow 8.0\nlayers {\n  for i in 0..16 { stars at ${i}% 50% }\n}\n";
    assert_eq!(err_codes(layers).1, []);
}

#[test]
fn e_slt_003_a_colour_pair_in_a_single_colour_position() {
    let bad = "@meow 8.0\nlet tint = scheme(#102030, #405060)\npalette light {\n  deck: ${tint} -> #FFFFFF @ 180deg\n}\n";
    assert_eq!(err_codes(bad), (Phase::Folded, vec![Code::ESlt003]));
    let good = "@meow 8.0\nlet tint = scheme(#102030, #405060)\nmotifs {\n  moonPhase at 1% 1% ${tint}\n}\n";
    assert_eq!(err_codes(good), (Phase::Expanded, vec![]));
    let fractional = "@meow 8.0\nlayers {\n  stars count ${2.5} at 1% 1%\n}\n";
    assert_eq!(err_codes(fractional).1, [Code::ESlt003], "a whole-number position (SPEC_NOTES 93)");
    let whole = "@meow 8.0\nlayers {\n  stars count ${floor(2.5)} at 1% 1%\n}\n";
    assert_eq!(err_codes(whole).1, []);
}

#[test]
fn nested_4096_generators_stop_mid_expansion() {
    let source = "@meow 8.0\nmotifs {\n  for i in 0..4096 {\n    for j in 0..4096 {\n      moonPhase at ${i}% ${j}%\n    }\n  }\n}\n";
    // The public pipeline refuses it before expanding: the static bound.
    assert_eq!(check(source, None).diagnostics.iter().map(|d| d.code).collect::<Vec<_>>(), [Code::EBud001]);
    // Past the check (no bounds), expansion stops at the ninth line, long
    // before the 16.7 million lines (and the fuel) a late check would need.
    let file = parse(source).file.expect("parses");
    let mut sink = Sink::new();
    let checked = meowpuut_script::check::analyze(&file, source, HostId::DEFAULT, &mut sink).expect("checks without bounds");
    let folded = constants(&checked, &ParamOverrides::default(), &mut sink).expect("folds");
    assert!(meowpuut_script::expand::expand(&checked, source, &folded, &mut sink).is_none());
    let (diagnostics, _) = sink.finish();
    assert_eq!(diagnostics.iter().map(|d| d.code).collect::<Vec<_>>(), [Code::EGen002]);
    assert_eq!(diagnostics[0].span.slice(source), "moonPhase at ${i}% ${j}%");
}

/// A program whose paths depend on its params: functions, loops, branches,
/// arrays, colours, slots and generators.
const PATHS: &str = "@meow 8.0\n\
params {\n  n: num = 3 in 0..12 step 1\n  k: num = 0.5 in 0..1\n}\n\
fn tri(m) -> num {\n  var t = 0\n  for i in 0..min(m, 12) {\n    if i % 2 == 0 { t += i } else { t -= 1 }\n  }\n  return t\n}\n\
fn pick(m) -> color {\n  return m > 5 ? hsl(k, 0.5, 0.5) : mix(#000000, #FFFFFF, k)\n}\n\
fn total(xs: [num; 4]) -> num {\n  var s = 0\n  for x in xs { s += x }\n  return s\n}\n\
let both = tri(n) + tri(n / 2)\n\
let swatch = pick(n)\n\
let row = [n, n * 2, n * 3, n * 4]\n\
let sum = total(row)\n\
layers {\n  for i in 0..n {\n    if i < 4 { stars at ${i * 8}% ${k * 100}% r ${1 + i}% ${swatch} @ ${30 + i}% }\n  }\n}\n\
keycap {\n  style: r ${tri(n)}pt\n}\n";

#[test]
fn fuel_used_never_exceeds_the_static_bound() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for (source, names) in [(common::EXAMPLE_B, ["hue", "peaks"]), (PATHS, ["k", "n"])] {
        let bound = bake_bound(source);
        assert!(bound > 0);
        for _ in 0..300 {
            let params = with(&[(names[0], next() * 1.4 - 0.2), (names[1], next() * 16.0 - 2.0)]);
            let folded = fold(source, None, &params).map(|o| o.value).unwrap_or_else(|r| panic!("{}", r.render(source)));
            let x = expanded(source, &params);
            assert!(folded.fuel_used <= x.fuel_used && x.fuel_used <= bound, "fold {} ≤ expand {} ≤ static {bound}", folded.fuel_used, x.fuel_used);
        }
    }
    let at_max = expanded(PATHS, &with(&[("n", 12.0)]));
    assert!(at_max.fuel_used * 2 > bake_bound(PATHS), "the bound is not wildly loose at the params' maximum");
}

#[test]
fn expansion_is_deterministic_and_reports_its_phase() {
    assert_eq!(expand(PATHS, None, &with(&[("k", 0.3)])).map(|o| o.value), expand(PATHS, None, &with(&[("k", 0.3)])).map(|o| o.value));
    let x = expanded(common::EXAMPLE_C, &ParamOverrides::default());
    assert_eq!((x.text.as_str(), x.blocks.len()), ("@meow 6.0\n", 0), "a widget has no legacy blocks");
    let report = expand("@meow 8.0\nlet a = kit.ink\n", None, &ParamOverrides::default()).map(|o| o.value).expect_err("does not check");
    assert_eq!(report.reached, Phase::Parsed);
    assert!(fold("@meow 7.0\nlayout { }\n", None, &ParamOverrides::default()).map(|o| o.value).is_err());
}

#[test]
fn every_deletion_and_prefix_folds_and_expands_without_panic() {
    for source in [common::EXAMPLE_B, PATHS] {
        let lines: Vec<&str> = source.lines().collect();
        let mut variants: Vec<String> = (0..lines.len())
            .map(|skip| lines.iter().enumerate().filter(|(i, _)| *i != skip).map(|(_, l)| format!("{l}\n")).collect())
            .collect();
        variants.extend((0..=source.len()).filter(|&i| source.is_char_boundary(i)).step_by(5).map(|end| source[..end].to_string()));
        for text in &variants {
            let x = expand(text, None, &ParamOverrides::default()).map(|o| o.value);
            assert_eq!(x, expand(text, None, &ParamOverrides::default()).map(|o| o.value), "expansion is deterministic");
            if let Err(report) = &x {
                assert!(report.diagnostics.len() <= 10);
            }
        }
    }
}
