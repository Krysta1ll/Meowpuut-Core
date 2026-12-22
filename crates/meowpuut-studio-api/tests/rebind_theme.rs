//! `rebind_theme` on a skin with a source: a refused edit comes back with the reason, never an empty list.

use meowpuut_studio_api::dispatch;
use serde_json::{json, Value};

const SOURCE: &str = "@meow 8.0 for keyboard.theme\n\n\
palette light {\n  deck: #EFE6DE -> #E3D9D0 @ 180deg\n  bar: #F4EEE8 ink #2B2520 / #7A7068\n  pill: #3E6B68 -> #2E5250 text #FFFFFF\n  keys: #F6F1EC util #E4DCD4 text #2B2520 border #CFC5BB accent #3E6B68\n}\n\n\
layout {\n  place slot=0.0: 5% 0row 1u 1row\n}\n";

fn ask(req: Value) -> Value {
    let a = dispatch(req.to_string().as_bytes());
    assert_eq!(a.code, 0, "{}", a.body);
    a.body
}

#[test]
fn a_key_colour_under_the_contrast_floor_says_why() {
    let parsed = ask(json!({ "op": "parse_theme", "source": SOURCE }));
    assert_eq!(parsed["ok"], true, "{parsed}");
    let mut tj: Value = serde_json::from_str(parsed["theme_json"].as_str().expect("theme_json")).expect("theme_json parses");
    // Dark keys under the source's dark legend text: under the import's contrast floor.
    tj["palette"]["light"]["keyChar"] = json!("#123456");
    let rebound = ask(json!({ "op": "rebind_theme", "theme_json": tj.to_string(), "source": SOURCE }));
    assert_eq!(rebound["ok"], false, "{rebound}");
    let diagnostics = rebound["diagnostics"].as_array().expect("diagnostics");
    // The edited theme's own refusal, naming the pair, not a generic one.
    assert!(
        diagnostics.iter().any(|d| d["code"] == "E-IMP-002" && d["severity"] == "error" && d["message"].as_str().is_some_and(|m| m.contains("keyText/keyChar contrast"))),
        "{rebound}"
    );

    // The same edit with a colour that clears the floor still rebinds.
    tj["palette"]["light"]["keyChar"] = json!("#F0F2F4");
    let ok = ask(json!({ "op": "rebind_theme", "theme_json": tj.to_string(), "source": SOURCE }));
    assert_eq!(ok["ok"], true, "{ok}");
}

/// A pair the save refuses (`ugc_schema` `check_c`, here light legends on light utility keys at 1.37:1) is refused by
/// the rebind too, with the save's reason, though the legends clear the character keys.
#[test]
fn a_rebind_refuses_the_pairs_a_save_refuses() {
    let parsed = ask(json!({ "op": "parse_theme", "source": SOURCE }));
    let mut tj: Value = serde_json::from_str(parsed["theme_json"].as_str().expect("theme_json")).expect("theme_json parses");
    let light = &mut tj["palette"]["light"];
    light["keyText"] = json!("#FAFBFD");
    light["keyUtility"] = json!("#D9D9D6");
    light["keyChar"] = json!("#2457A0");
    let rebound = ask(json!({ "op": "rebind_theme", "theme_json": tj.to_string(), "source": SOURCE }));
    assert_eq!(rebound["ok"], false, "{rebound}");
    assert!(
        rebound["diagnostics"].as_array().expect("diagnostics").iter().any(|d| d["code"] == "E-IMP-002"
            && d["severity"] == "error"
            && d["message"].as_str().is_some_and(|m| m.contains("keyText/keyUtility contrast 1.37"))),
        "{rebound}"
    );
}

/// A draft that is not a theme.json object is a malformed theme (E-IMP-002), not a bad parameter override (E-IMP-001).
#[test]
fn a_theme_json_that_does_not_convert_is_a_malformed_theme() {
    let rebound = ask(json!({ "op": "rebind_theme", "theme_json": "[1, 2]", "source": SOURCE }));
    assert_eq!(rebound["ok"], false, "{rebound}");
    let d = &rebound["diagnostics"][0];
    assert!(d["code"] == "E-IMP-002" && d["severity"] == "error" && d["title_zh"] == "主題格式無效", "{rebound}");
}

/// A 1.6.0 DIY skin with the 液態水銀面 shader rebinds to a source the flash gate proves, and the answer says what was
/// redrawn, so the app can tell the user instead of the shader changing without a word.
#[test]
fn a_rewritten_1_6_0_shader_is_listed_as_redrawn() {
    let theme = include_str!("../../meowpuut-theme-import/tests/studio160/liquid-mercury.theme.json");
    let source = include_str!("../../meowpuut-theme-import/tests/studio160/liquid-mercury.meow");
    let rebound = ask(json!({ "op": "rebind_theme", "theme_json": theme, "source": source }));
    assert_eq!(rebound["ok"], true, "{rebound}");
    let redrawn = rebound["redrawn"].as_array().expect("redrawn");
    assert!(redrawn.iter().any(|d| d["path"] == "fn deckLegacy" && d["kind"] == "redrawn"), "{rebound}");
    assert!(!rebound["source"].as_str().unwrap().contains("fract("), "{rebound}");
}

/// A motion background picked in the Studio reaches the program when the app gives the file's hash and size, and the
/// app hears which file it did not give.
#[test]
fn a_motion_background_reaches_the_source_with_the_apps_media() {
    let parsed = ask(json!({ "op": "parse_theme", "source": SOURCE }));
    let mut tj: Value = serde_json::from_str(parsed["theme_json"].as_str().expect("theme_json")).expect("theme_json parses");
    tj["assets"] = json!({ "motionBg": { "file": "bg_motion.gif", "kind": "gif", "scrimOpacity": 0.3 } });
    let hex = "a1".repeat(32);
    let media = json!({ "bg_motion.gif": { "sha256": hex, "px": [2, 2] } });
    let rebound = ask(json!({ "op": "rebind_theme", "theme_json": tj.to_string(), "source": SOURCE, "media": media }));
    assert_eq!(rebound["ok"], true, "{rebound}");
    let source = rebound["source"].as_str().expect("source");
    assert!(source.contains(&format!("motionBg: img:{hex} gif scrim 30% px 2 2")), "{source}");
    assert!(source.contains("place slot=0.0: 5% 0row 1u 1row"), "the program's layout stays");

    let missing = ask(json!({ "op": "rebind_theme", "theme_json": tj.to_string(), "source": SOURCE, "media": {} }));
    assert_eq!(missing["ok"], false, "{missing}");
    assert!(missing["diagnostics"][0]["message"].as_str().is_some_and(|m| m.contains("assets.motionBg") && m.contains("bg_motion.gif")), "{missing}");

    let malformed = dispatch(json!({ "op": "rebind_theme", "theme_json": tj.to_string(), "source": SOURCE, "media": { "bg_motion.gif": { "sha256": "ab" } } }).to_string().as_bytes());
    assert_ne!(malformed.code, 0, "a malformed media document is a bad request");
}

/// A shared theme travels without its media files: `share_source` takes the media lines out, so the receiver compiles
/// the whole program (without the motion background, as before 1.6.2 wrote the line), not nothing.
#[test]
fn a_shared_source_leaves_the_media_out_and_still_compiles_without_the_files() {
    use meowpuut_kdl::builder::{compile_thm, ThmCompileError, ThmCompileOptions};
    use meowpuut_script::ParamOverrides;

    let parsed = ask(json!({ "op": "parse_theme", "source": SOURCE }));
    let mut tj: Value = serde_json::from_str(parsed["theme_json"].as_str().expect("theme_json")).expect("theme_json parses");
    tj["assets"] = json!({
        "motionBg": { "file": "bg_motion.gif", "kind": "gif", "scrimOpacity": 0.3 },
        "spaceMark": { "image": "mark.png", "size": [24, 24] },
    });
    let media = json!({
        "bg_motion.gif": { "sha256": "a1".repeat(32), "px": [2, 2] },
        "mark.png": { "sha256": "c3".repeat(32), "px": [48, 48] },
    });
    let rebound = ask(json!({ "op": "rebind_theme", "theme_json": tj.to_string(), "source": SOURCE, "media": media }));
    let with_media = rebound["source"].as_str().expect("source");
    // The receiver has no files: the line it cannot measure fails the flicker gate, and the whole program with it.
    let no_files = || ThmCompileOptions::default();
    assert!(matches!(compile_thm(with_media, &ParamOverrides::default(), no_files()), Err(ThmCompileError::Gate(_))), "{with_media}");

    let shared = ask(json!({ "op": "share_source", "source": with_media }));
    assert_eq!(shared["ok"], true, "{shared}");
    let shared = shared["source"].as_str().expect("source");
    compile_thm(shared, &ParamOverrides::default(), no_files()).unwrap_or_else(|e| panic!("the shared program compiles without files: {e}\n{shared}"));
    // Only the media lines went: every other line of the program is there, in order.
    let kept: Vec<&str> = with_media.lines().filter(|l| !["motionBg:", "spaceMark:"].iter().any(|k| l.trim_start().starts_with(k))).collect();
    assert_eq!(shared.lines().collect::<Vec<_>>(), kept, "{shared}");
    assert!(shared.contains("place slot=0.0: 5% 0row 1u 1row"), "{shared}");

    // A source with no media is shared as written; one that does not parse is said so.
    assert_eq!(ask(json!({ "op": "share_source", "source": SOURCE }))["source"], SOURCE);
    assert_eq!(ask(json!({ "op": "share_source", "source": "@meow 8.0 for keyboard.theme\n\nsurface {\n" }))["ok"], false);
}

/// A source can arrive naming media that did not come along (another app, an older one, a hand-written one):
/// `received_source` takes out exactly the lines whose file this device lacks, and the rest of the program installs.
#[test]
fn a_received_source_loses_only_the_media_lines_whose_files_are_missing() {
    use meowpuut_kdl::builder::{compile_thm, ThmCompileOptions};

    let (mark, motion) = ("c3".repeat(32), "a1".repeat(32));
    let mark_line = format!("  spaceMark: img:{mark} size 24 24 px 48 48 // mine\n");
    let motion_line = format!("  motionBg: img:{motion} gif scrim 30% px 2 2\n");
    let source = format!("{SOURCE}\nsurface {{\n{mark_line}{motion_line}  leftEnd: none\n}}\n");
    let received = |src: &str, have: Value| ask(json!({ "op": "received_source", "source": src, "have": have }));

    let none = received(&source, json!([]));
    assert_eq!(none["named"], json!([mark, motion]), "the files the program names: {none}");
    let kept = none["source"].as_str().expect("source");
    assert!(!kept.contains("img:") && kept.contains("leftEnd: none"), "{kept}");
    compile_thm(kept, &Default::default(), ThmCompileOptions::default()).unwrap_or_else(|e| panic!("the rest compiles: {e}\n{kept}"));

    let some = received(&source, json!([mark]));
    assert_eq!(some["source"].as_str(), Some(source.replacen(&motion_line, "", 1).as_str()), "only the missing file's line goes");
    assert_eq!(received(&source, json!([mark, motion]))["source"], source, "nothing is missing: as written");

    // In the reply it was pasted from too.
    let wrapped = format!("here you go\r\n\r\n```meow\n{source}\n```\nbye");
    assert_eq!(received(&wrapped, json!([mark]))["source"].as_str(), Some(wrapped.replacen(&motion_line, "", 1).as_str()));

    assert_eq!(received("@meow 8.0 for keyboard.theme\n\nsurface {\n", json!([]))["ok"], false);
    assert_ne!(dispatch(json!({ "op": "received_source", "source": source, "have": ["ab"] }).to_string().as_bytes()).code, 0, "a hash is 64 hex digits");
}
