//! S4: the expanded text goes through the unmodified legacy parser
//! (`meowpuut-skin`'s `ugc_dsl.rs`), as compatibility
//! rule C7 says it will. For §4.1 this is §18 test 2 (header swap gives the
//! same JSON); for §4.2 the generators and slots arrive as the legacy schema
//! expects them. Validation, contrast and the safety gate are not run here.
//!
//! Runs only with `--features legacy-differential` (see `Cargo.toml`).
#![cfg(feature = "legacy-differential")]

mod common;

use meowpuut_script::fold::ParamValue;
use meowpuut_script::{expand, ParamOverrides};
use meowpuut_skin::ugc_dsl::parse_meow_script_to_json;

fn json(text: &str) -> String {
    let bytes = parse_meow_script_to_json(text).unwrap_or_else(|e| panic!("legacy parser refused:\n{text}\n{e:?}"));
    String::from_utf8(bytes).expect("JSON is UTF-8")
}

fn expanded_text(source: &str, values: &[(&str, f64)]) -> String {
    let params = ParamOverrides { values: values.iter().map(|(n, v)| (n.to_string(), ParamValue::Num(*v))).collect() };
    expand(source, None, &params).map(|o| o.value).unwrap_or_else(|r| panic!("{}", r.render(source))).text
}

#[test]
fn a_t0_file_gives_the_same_json_as_its_6_0_original() {
    let original = common::EXAMPLE_A.replacen("@meow 8.0", "@meow 6.0", 1);
    assert_eq!(json(&expanded_text(common::EXAMPLE_A, &[])), json(&original));
    let old = include_str!("corpus/legacy/ugc_theme-01.meow");
    let new = include_str!("corpus/legacy/ugc_theme-01-as8.meow");
    assert_eq!(json(&expanded_text(new, &[])), json(old));
}

#[test]
fn example_b_reaches_the_legacy_schema_as_written() {
    let out = json(&expanded_text(common::EXAMPLE_B, &[]));
    assert_eq!(out.matches("\"kind\":\"mountainRange\"").count(), 4);
    assert_eq!(out.matches("\"kind\":\"moonPhase\"").count(), 1);
    for x in ["\"x\":0.125", "\"x\":0.375", "\"x\":0.625", "\"x\":0.875"] {
        assert!(out.contains(x), "percent positions arrive as fractions: {x}");
    }
    assert!(out.contains("\"scale\":1.15") && out.contains("\"darkColor\":\"#6DBABA\""));
    for (hue, peaks) in [(0.0, 2.0), (0.33, 3.0), (0.71, 5.0), (1.0, 6.0)] {
        let out = json(&expanded_text(common::EXAMPLE_B, &[("hue", hue), ("peaks", peaks)]));
        let want = if peaks <= 4.0 { peaks as usize + 1 } else { peaks as usize };
        let motifs = out.matches("\"kind\":\"mountainRange\"").count() + out.matches("\"kind\":\"moonPhase\"").count();
        assert_eq!(motifs, want, "hue {hue}, peaks {peaks}");
    }
}

/// Review: the slot position table is a copy of legacy-parser knowledge.
/// Every corpus program that expands for `keyboard.theme` (docs and site,
/// every `${…}` position the documentation uses) is handed, expanded at
/// its defaults, to the unmodified legacy parser, which must accept it.
#[test]
fn every_corpus_theme_expansion_is_accepted_by_the_legacy_parser() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus");
    let mut fed = 0;
    for group in ["docs", "site"] {
        let mut paths: Vec<_> = std::fs::read_dir(root.join(group)).expect("corpus").flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths.iter().filter(|p| p.extension().is_some_and(|e| e == "meow")) {
            let source = std::fs::read_to_string(path).expect("case");
            let Ok(out) = expand(&source, None, &ParamOverrides::default()) else { continue };
            if out.report.host != Some(meowpuut_script::host::HostId::KeyboardTheme) {
                continue;
            }
            if let Err(e) = parse_meow_script_to_json(&out.value.text) {
                panic!("{}: legacy parser refused the expansion:\n{}\n{e:?}", path.display(), out.value.text);
            }
            fed += 1;
        }
    }
    eprintln!("{fed} theme expansions accepted by the legacy parser");
    assert!(fed >= 10, "only {fed} theme cases expanded");
}

#[test]
fn every_8_0_block_alias_is_accepted_by_the_legacy_parser() {
    for (alias, name) in meowpuut_script::ast::BlockName::ALIASES {
        let old = format!("@meow 6.0\npalette {{\n  deck: #FFFFFF\n}}\n{alias} {{ }}\n");
        let current = old.replacen("6.0", "8.0", 1);
        let canonical = old.replace(&format!("\n{alias} {{ }}"), &format!("\n{} {{ }}", name.canonical()));
        assert_eq!(json(&old), json(&canonical), "{alias}");
        assert_eq!(json(&expanded_text(&current, &[])), json(&old), "{alias}");
    }
}

/// Replace each marked position by a single slot, with literals at all the
/// other positions. Compare the legacy JSON to a separately written literal.
#[test]
fn supported_slot_readers_match_literal_legacy_json() {
    let cases = [
        ("palette light", "deck: C -> C @ D"),
        ("palette dark", "bar: C ink C / C"),
        ("palette", "pill: C -> C text C"),
        ("palette", "keys: C util C text C border C accent C"),
        ("surface", "material: enamel P"),
        ("surface", "shader: mist speed X scale X #FFFFFF / C"),
        ("surface", "circadian: on warmth P shift P dawn C noon C day C dusk C sunset C night C midnight C"),
        ("keycap", "style: r T radius T border T opacity P shadow P"),
        ("keycap", "r T border T opacity P shadow P"),
        ("keycap", "sculpt: depth T skirt C / C light D subsurface P"),
        ("keycap", "sculpt: skirt K"),
        ("keycap", "artisan space { accent K color C / C resin P depth P }"),
        ("keycap", "override space { fill C -> C fill2 C text C border C glow C r T radius T }"),
        ("motifs", "spark at P P scale X rot D rotation D angle D C / C @ P"),
        ("motifs", "spark K"),
        ("rigs", "ribbon bind tap at P P scale X gain X C / C @ P"),
        ("rigs", "ribbon K"),
        ("layers", "wave at P P size P P from P P to P P r P radius P stroke T y P amp P amplitude P spacing P width P freq X frequency X speed X phase R count I seed I angle D anim drift metallic C / C @ P"),
        ("layers", "wave K"),
        ("layers", "dots r T radius T"),
        ("layers", "polka r T radius T"),
        ("layers", "halftone r T radius T"),
    ];
    let markers = [
        ("P", "${0.375}x", "37.5%"), ("X", "${1.25}x", "1.25x"),
        ("D", "${23}deg", "23deg"), ("T", "${3.5}pt", "3.5pt"),
        ("R", "${0.75}rad", "0.75rad"), ("I", "${7}", "7"),
        ("C", "${#2367AD}", "#2367AD"), ("K", "${scheme(#2367AD, #F1ABCD)}", "#2367AD / #F1ABCD"),
    ];
    let mut checked = 0;
    for (block, line) in cases {
        let tokens: Vec<_> = line.split_whitespace().collect();
        let theme = |version: &str, slot_at: Option<usize>| {
            let words: Vec<_> = tokens.iter().enumerate().map(|(i, &word)| {
                markers.iter().find(|m| m.0 == word).map_or(word, |m| if slot_at == Some(i) { m.1 } else { m.2 })
            }).collect();
            format!("@meow {version}\npalette {{\n  deck: #FFFFFF\n}}\n{block} {{\n  {}\n}}\n", words.join(" "))
        };
        let literal = json(&theme("6.0", None));
        for (i, word) in tokens.iter().enumerate() {
            if markers.iter().any(|m| m.0 == *word) {
                let current = theme("8.0", Some(i));
                assert_eq!(json(&expanded_text(&current, &[])), literal, "{current}");
                checked += 1;
            }
        }
    }
    eprintln!("{checked} slot positions matched literal legacy JSON");
}
