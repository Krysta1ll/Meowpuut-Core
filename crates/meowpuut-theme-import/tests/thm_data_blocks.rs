//! `feel`, `hint` and `env` are `THM1` data the shipping 6.0 decoder does not know. The contrast rule must
//! not reject a theme for them in any form the expander prints: with lines, empty (`feel { }`), or with an
//! opacity head (`feel @ 50% { … }`).

use meowpuut_script::host::HostId;
use meowpuut_script::site::{verify, Policies};
use meowpuut_theme_import::{contrast_policy, literal_policy};

const BASE: &str = include_str!("../../../skins/builtin/centenary.meow");

fn with(extra: &str) -> String {
    format!("{BASE}\n{extra}\n")
}

/// The contrast rule is what `site::verify` runs with the app importer's policies (the site and `mew.wasm`).
#[test]
fn the_contrast_rule_accepts_a_thm_data_block_in_any_printed_form() {
    for extra in [
        "hint {\n  rate: 30\n}",
        "hint {}",
        "feel {}",
        "env {}",
        "feel @ 50% {\n  haptic: tap 0 0.6 0.4 0.03\n  cue: return haptic 0\n}",
    ] {
        let mut contrast = contrast_policy;
        let out = verify(&with(extra), HostId::KeyboardTheme, Policies { literal: &literal_policy, contrast: &mut contrast, bodies: &[] })
            .unwrap_or_else(|r| panic!("`{extra}` rejected: {:?}", r.diagnostics.iter().map(|d| (d.code.to_string(), d.message.clone())).collect::<Vec<_>>()));
        assert!(out.report.diagnostics.is_empty(), "`{extra}`: {:?}", out.report.diagnostics.iter().map(|d| d.message.clone()).collect::<Vec<_>>());
    }
}

// --- the import itself (iOS `mpl_import_theme`, Android `importThemeJson`): `feel`, `env` and `hint` are not a reason to
// refuse a whole theme. They are THM1 data: the 6.0 theme.json has no place for them, so the import hands the 6.0 decoder the
// text without them, says so, and the `@meow 8.0` source (which compiles to the THM) keeps them.

use meowpuut_theme_import::import_theme;

const FEEL: &str = "feel {\n  haptic: tap 0 0.6 0.4 0.03\n  cue: return haptic 0\n}";
const ENV: &str = "env {\n  daypart night: bar #2F2A26 ink #F4EEE8 / #A89E95\n}";
const HINT: &str = "hint {\n  rate: 30\n}";

fn errors(r: &meowpuut_theme_import::ImportResult) -> Vec<String> {
    r.diagnostics.iter().filter(|d| d.severity == "error").map(|d| format!("{}: {}", d.code, d.message)).collect()
}

/// The case that stopped the release: `E-IMP-002 unknown block "feel"`.
#[test]
fn an_eight_oh_theme_with_feel_env_or_hint_imports() {
    let plain = import_theme(BASE.as_bytes(), &[]);
    assert!(plain.ok && errors(&plain).is_empty(), "the base theme imports: {:?}", errors(&plain));
    for (name, extra) in [("feel", FEEL), ("env", ENV), ("hint", HINT), ("all three", &format!("{FEEL}\n{ENV}\n{HINT}")[..])] {
        let r = import_theme(with(extra).as_bytes(), &[]);
        assert!(r.ok && errors(&r).is_empty(), "{name}: {:?}", errors(&r));
        // the theme.json is the same one the plain theme gives: the THM-only blocks add nothing to it and take nothing away
        assert_eq!(r.theme_json, plain.theme_json, "{name}: the theme.json is the plain theme's");
        // The program's THM has the blocks: the notice is the conversion's, not "the keyboard does not draw this yet".
        assert!(r.diagnostics.iter().all(|d| d.code != "W-KDL-002"), "{name}: {:?}", r.diagnostics);
        let said: Vec<&str> = r.diagnostics.iter().filter(|d| d.code == "W-IMP-004").map(|d| d.message.as_str()).collect();
        assert_eq!(said.len(), 1, "{name}: says once that theme.json does not carry them: {said:?}");
        for block in ["feel", "env", "hint"] {
            assert_eq!(said[0].contains(block), name == block || name == "all three", "{name}: names {block}");
        }
    }
}

/// An empty block, and one with an opacity head, in every form the expander prints.
#[test]
fn every_printed_form_of_the_blocks_imports() {
    for extra in ["hint {}", "feel {}", "env {}", "feel @ 50% {\n  haptic: tap 0 0.6 0.4 0.03\n  cue: return haptic 0\n}"] {
        let r = import_theme(with(extra).as_bytes(), &[]);
        assert!(r.ok && errors(&r).is_empty(), "`{extra}`: {:?}", errors(&r));
    }
}

/// A theme that is not one of the three blocks' still fails as it did: they are the only blocks let through.
#[test]
fn an_unknown_block_is_still_refused() {
    let r = import_theme(with("sparkle {\n  rate: 30\n}").as_bytes(), &[]);
    assert!(!r.ok || !errors(&r).is_empty(), "an unknown block must not import");
}
