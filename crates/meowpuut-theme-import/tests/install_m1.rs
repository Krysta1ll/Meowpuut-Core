//! M1: installed themes of every kind go in as Mew, the original kept, the rest listed.

use meowpuut_kdl::builder::{compile_thm, ThmCompileOptions};
use meowpuut_script::ParamOverrides;
use meowpuut_theme_import::install::{migrate_installed, Outcome, OriginalKind, UndrawnLine};
use meowpuut_theme_import::migrate::DiffKind;
use serde_json::json;

fn compile(source: &str) -> Result<Vec<UndrawnLine>, String> {
    compile_thm(source, &ParamOverrides::default(), ThmCompileOptions::default())
        .map(|c| c.undrawn.into_iter().map(|u| UndrawnLine { block: u.block.to_string(), line: u.line, why: u.why.to_string() }).collect())
        .map_err(|e| e.to_string())
}

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn a_theme_json_goes_in_as_mew_with_c7_waits_named() {
    let bytes = std::fs::read(root().join("crates/meowpuut-theme-import/tests/migrate/every-key.json")).unwrap();
    let i = migrate_installed(&bytes, &compile);
    assert_eq!(i.original.kind, OriginalKind::ThemeJson);
    assert_eq!(i.original.bytes, bytes, "the original is kept as installed");
    assert!(i.source.is_some() && i.outcome == Outcome::WithDiffs, "{:?}", i.outcome);
    let pending: Vec<&str> = i.diffs.iter().filter(|d| d.kind == DiffKind::PendingC7).map(|d| d.path.as_str()).collect();
    // Since C7b + C5b the rigs and scenes draw in full; what still waits is named, not dropped.
    assert!(!pending.iter().any(|p| p.starts_with("rigs.") || p.starts_with("effects.scene")), "{pending:?}");
    // The surface images travel beside the source until the host binds their hashes.
    for want in ["assets.leftEnd", "assets.rightEnd", "assets.spaceMark", "assets.motionBg"] {
        assert!(i.diffs.iter().any(|d| d.path == want && d.kind == DiffKind::Beside), "{want}");
    }
    // (Layers and motifs are drawn since C7a; what is still waiting is named, not dropped.)
    assert!(pending.iter().any(|p| p.starts_with("effects.press")), "{pending:?}");
    // Nothing is dropped without a name: every diff has a path and a reason.
    assert!(i.diffs.iter().all(|d| !d.path.is_empty() && !d.why.is_empty()));
}

#[test]
fn the_default_theme_goes_in_with_nothing_left_over_but_its_record() {
    let t = meowpuut_skin::ugc_schema::default_theme_json("plain", "plain").unwrap();
    let i = migrate_installed(t.as_bytes(), &compile);
    assert!(matches!(i.outcome, Outcome::Converted | Outcome::WithDiffs), "{:?}", i.outcome);
    assert!(i.diffs.iter().all(|d| d.kind != DiffKind::PendingC7), "{:?}", i.diffs);
}

#[test]
fn a_6_x_script_and_an_8_0_source_go_in() {
    let theme: serde_json::Value = serde_json::from_str(&meowpuut_skin::ugc_schema::default_theme_json("six", "six").unwrap()).unwrap();
    let six = meowpuut_skin::ugc_dsl::format_canonical_theme(&theme).unwrap();
    let i = migrate_installed(six.as_bytes(), &compile);
    assert_eq!(i.original.kind, OriginalKind::MeowLegacy);
    assert!(i.source.as_deref().is_some_and(|s| s.starts_with("@meow 8.0")), "{:?}", i.outcome);

    let eight = std::fs::read(root().join("skins/builtin/classic.meow")).unwrap();
    let i = migrate_installed(&eight, &compile);
    assert_eq!(i.original.kind, OriginalKind::Meow8);
    assert_eq!(i.source.as_deref(), Some(String::from_utf8_lossy(&eight).trim()));
}

#[test]
fn a_signed_skin_goes_in_through_its_palette_and_lists_what_it_adds() {
    let p = |paper: &str, ink: &str| json!({"paper": paper, "paper2": paper, "ink": ink, "inkSecondary": "#6A5A60", "pill": ["#8A5566", "#7E4B5A"], "pillText": "#FFFFFF", "stamp": "#C98A9A", "accent": "#7E4B5A"});
    let k = |c: &str, u: &str, t: &str| json!({"character": c, "utility": u, "text": t});
    let manifest = json!({
        "schema": 1, "id": "plum", "rev": 1, "serial": "0123456789abcdef",
        "names": {"hant": "梅", "hans": "梅", "ja": "梅", "en": "Plum"},
        "base": "classic", "festivals": "suppress",
        "palette": {"light": p("#F7EEF0", "#2E2226"), "dark": p("#2A1F23", "#F7EEF0"), "contrastPill": "#7E4B5A"},
        "glass": {"shape": "cloud", "lockShape": true, "strength": "soft", "deckTint": 0.06},
        "keys": {"tint": 0.1, "rim": true, "particles": {"kind": "petal", "light": ["#E8839B"], "dark": ["#F4A8B8"]}, "spaceMark": {"image": "mark", "size": [24, 24]}, "light": k("#FFFFFF", "#EBDDE1", "#2E2226"), "dark": k("#4A3A40", "#35282D", "#F7EEF0")},
        "cats": {"seating": "edges", "sprites": {}, "trim": {"image": "t", "size": [10, 10], "caps": [1, 1, 1, 1], "safeText": [1, 1, 1, 1]}},
        "sounds": {"files": {"key": ["key-a"]}, "gainDb": -3}
    });
    let i = migrate_installed(manifest.to_string().as_bytes(), &compile);
    assert_eq!(i.original.kind, OriginalKind::SignedSkin);
    assert!(i.source.is_some(), "{:?}", i.outcome);
    let paths: Vec<&str> = i.diffs.iter().map(|d| d.path.as_str()).collect();
    for want in ["glass.deckTint", "keys.tint", "cats.trim", "sounds", "keys.rim", "palette.light.stamp", "palette.dark.stamp", "assets.spaceMark"] {
        assert!(paths.contains(&want), "{want} missing from {paths:?}");
    }
    assert!(i.source.unwrap().contains("#7E4B5A"), "the skin's own pill reaches the source");
}

#[test]
fn what_cannot_be_read_installs_on_the_legacy_path_with_its_original() {
    let i = migrate_installed(b"\x00not a theme", &compile);
    assert!(matches!(i.outcome, Outcome::Legacy(_)));
    assert!(i.source.is_none());
    assert_eq!(i.original.bytes, b"\x00not a theme");
    let broken = migrate_installed(br#"{"meta":{"schema":2}}"#, &|_| Err("does not build".into()));
    assert!(matches!(&broken.outcome, Outcome::Legacy(w) if w.contains("does not build")));
}

#[test]
fn a_script_is_read_by_its_header_version_and_cleaned_of_its_fence() {
    let eight = std::fs::read_to_string(root().join("skins/builtin/classic.meow")).unwrap();
    let fenced = format!("here is my theme:\n```meow\n{}\n```\nenjoy", eight.trim());
    let i = migrate_installed(fenced.as_bytes(), &compile);
    assert_eq!(i.original.kind, OriginalKind::Meow8);
    assert_eq!(i.source.as_deref(), Some(eight.trim()), "the fence and the chat are gone from the source");
    assert_eq!(i.original.bytes, fenced.as_bytes(), "and the original keeps them");
    // A version-like word in a comment on a legacy header does not make it 8.0.
    let theme: serde_json::Value = serde_json::from_str(&meowpuut_skin::ugc_schema::default_theme_json("six", "six").unwrap()).unwrap();
    let six = meowpuut_skin::ugc_dsl::format_canonical_theme(&theme).unwrap();
    let marked = six.replacen("@meow", "@meow", 1).replacen('\n', " # ported from 8.0\n", 1);
    let i = migrate_installed(marked.as_bytes(), &compile);
    assert_eq!(i.original.kind, OriginalKind::MeowLegacy, "{marked}");
}

#[test]
fn the_hosts_hashes_turn_the_surface_images_into_lines_the_build_takes() {
    use meowpuut_theme_import::install::bind_images;
    let bytes = std::fs::read(root().join("crates/meowpuut-theme-import/tests/migrate/every-key.json")).unwrap();
    let i = migrate_installed(&bytes, &compile);
    let known = |stem: &str| -> Option<([u8; 32], (u16, u16))> { matches!(stem, "mark" | "left" | "right").then(|| ([stem.len() as u8; 32], (48, 48))) };
    let bound = bind_images(i.source.as_deref().unwrap(), &i.assets, &known).expect("the converted source parses");
    for line in ["spaceMark: img:", "leftEnd: img:", "rightEnd: img:"] {
        assert!(bound.contains(line), "{line} missing from the bound source");
    }
    // The list builds from the source, and so does the THM: its static snapshot (MDL1 v2) leaves the images out.
    assert!(compile(&bound).is_ok(), "the bound source compiles: {:?}", compile(&bound).err());
    let built = meowpuut_kdl::builder::build_keyboard(
        meowpuut_kdl::builder::ThemeSource::Meow { source: &bound, params: &ParamOverrides::default() },
        &meowpuut_kdl::builder::LayoutState::default(),
    );
    assert!(built.is_ok(), "the bound source builds: {:?}", built.err());
    // An image the host cannot find is left out, not guessed.
    assert_eq!(bind_images(i.source.as_deref().unwrap(), &i.assets, &|_| None), i.source);
}

/// A theme that really flashes (a whole-view flash on every Return, measured on the replayed pixels) is not converted,
/// and says why: the original stays as installed, the outcome is `Legacy` with the gate's words, and the diffs the
/// conversion found are kept. waterPond (thin rings, far under the area a general flash needs) converts.
#[test]
fn a_scene_that_flashes_is_kept_legacy_with_the_reason_named() {
    let text = std::fs::read_to_string(root().join("crates/meowpuut-theme-import/tests/migrate/every-key.json")).unwrap();
    assert!(text.contains("waterPond"));
    assert!(text.contains("carriageSweep"));
    let flashing = text.replace("carriageSweep", "flash").into_bytes();
    let i = migrate_installed(&flashing, &compile);
    assert_eq!(i.original.bytes, flashing, "the original is kept as installed");
    assert!(i.source.is_none());
    match &i.outcome {
        Outcome::Legacy(why) => assert!(why.contains("E-FLK-001") && why.contains("flashes"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert!(!i.diffs.is_empty(), "what the conversion found is kept beside the refusal");
}
