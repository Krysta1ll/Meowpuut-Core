//! 1.6.0 DIY skins with the shader lab's templates: the source 1.6.0 saved is refused by the THM flash gate (E-FLK-002)
//! at any setting, or (手速電漿場) does not compile, and the rebind, upgrade and install paths rewrite it to a source the
//! gate proves, saying so.
//!
//! `studio160/<template>.theme.json` is the draft as 1.6.0 stored it (the shader lab's template, iOS 656de2c, as
//! `assets.customShader` at its default opacity) and `<template>.meow` the source the 1.6.0 adapter wrote for it
//! (Core b45c95b `theme_json_to_mew`; its shader translation was unchanged until `sin` of a vector, which only
//! 手速電漿場 uses, was written per component).

use meowpuut_kdl::builder::ThmCompileError;
use meowpuut_script::Code;
use meowpuut_kdl::studio::compile_draft;
use meowpuut_script::ParamOverrides;
use meowpuut_theme_import::install::{migrate_installed, Outcome, UndrawnLine};
use meowpuut_theme_import::migrate::DiffKind;
use meowpuut_theme_import::rebind::{rebind_edited_theme_noting, Rebound};
use serde_json::Value;

const SOURCE_1_6_0: &str = include_str!("studio160/liquid-mercury.meow");
const THEME_1_6_0: &str = include_str!("studio160/liquid-mercury.theme.json");

fn refused(source: &str) -> String {
    match compile_draft(source, &ParamOverrides::default()) {
        Err(e @ ThmCompileError::Gate(_)) => e.to_string(),
        other => panic!("expected the flash gate to refuse it, got {:?}\n{source}", other.map(|_| ()).map_err(|e| e.to_string())),
    }
}

fn compiles(what: &str, source: &str) {
    if let Err(e) = compile_draft(source, &ParamOverrides::default()) {
        panic!("{what}: {e}\n{source}");
    }
}

fn repaired_fns(r: &Rebound) -> Vec<&str> {
    r.redrawn.iter().filter(|d| d.kind == DiffKind::Redrawn && d.path.starts_with("fn ")).map(|d| d.path.as_str()).collect()
}

/// The draft after a Studio edit of a key colour.
fn edited_theme() -> Vec<u8> {
    let mut v: Value = serde_json::from_str(THEME_1_6_0).unwrap();
    v["palette"]["light"]["keyChar"] = Value::from("#F7F1F3");
    serde_json::to_vec(&v).unwrap()
}

#[test]
fn the_1_6_0_source_is_refused_and_every_path_repairs_it() {
    let why = refused(SOURCE_1_6_0);
    assert!(why.contains("E-FLK-002") && why.contains("fract"), "{why}");

    for (what, json, prior) in [
        ("rebind of an unedited draft", THEME_1_6_0.as_bytes().to_vec(), SOURCE_1_6_0),
        ("rebind of an edited draft", edited_theme(), SOURCE_1_6_0),
        ("upgrade from the draft alone", THEME_1_6_0.as_bytes().to_vec(), ""),
    ] {
        let r = rebind_edited_theme_noting(&json, prior.as_bytes()).unwrap_or_else(|| panic!("{what}: refused"));
        assert_eq!(repaired_fns(&r), ["fn deckLegacy"], "{what}: {:?}", r.redrawn);
        assert!(r.source.contains("deckShader @ 85% { use deckLegacy }"), "{what}: the binding and its opacity stay\n{}", r.source);
        compiles(what, &r.source);
    }

    let compile = |s: &str| compile_draft(s, &ParamOverrides::default()).map(|_| Vec::<UndrawnLine>::new()).map_err(|e| e.to_string());
    for (what, bytes) in [("installed source", SOURCE_1_6_0), ("installed theme.json", THEME_1_6_0)] {
        let i = migrate_installed(bytes.as_bytes(), &compile);
        assert_eq!(i.outcome, Outcome::WithDiffs, "{what}: {:?}", i.outcome);
        assert!(i.diffs.iter().any(|d| d.kind == DiffKind::Redrawn && d.path == "fn deckLegacy"), "{what}: {:?}", i.diffs);
    }
}

#[test]
fn the_repair_runs_the_fastest_clock_the_gate_proves() {
    let r = rebind_edited_theme_noting(THEME_1_6_0.as_bytes(), SOURCE_1_6_0.as_bytes()).unwrap();
    assert_eq!(r.source.matches("time / 150.0").count(), 1, "{}", r.source);
    // One step faster, and the gate refuses it: the repair slows the waves no more than it must.
    refused(&r.source.replace("time / 150.0", "time / 145.0"));
    // Repairing twice changes nothing.
    let again = rebind_edited_theme_noting(THEME_1_6_0.as_bytes(), r.source.as_bytes()).unwrap();
    assert!(repaired_fns(&again).is_empty(), "{:?}", again.redrawn);
}

#[test]
fn the_match_is_on_the_tree_not_the_text() {
    // Another name (the adapter picks `deckLegacy2` beside a helper of that name), other spacing, a comment.
    let renamed = SOURCE_1_6_0
        .replace("fn deckLegacy(", "fn deckLegacy2(")
        .replace("use deckLegacy }", "use deckLegacy2 }")
        .replace("  let h: num = ripple + swell\n", "  // waves\n  let h: num = ripple   +   swell\n\n");
    refused(&renamed);
    let r = rebind_edited_theme_noting(THEME_1_6_0.as_bytes(), renamed.as_bytes()).unwrap();
    assert_eq!(repaired_fns(&r), ["fn deckLegacy2"], "{:?}", r.redrawn);
    compiles("renamed copy", &r.source);

    // A copy the author changed is theirs: it is left as written, and the gate's refusal says why.
    let edited = SOURCE_1_6_0.replace("fract(h * 4.5)", "fract(h * 4.0)");
    let r = rebind_edited_theme_noting(THEME_1_6_0.as_bytes(), edited.as_bytes()).unwrap();
    assert!(repaired_fns(&r).is_empty(), "{:?}", r.redrawn);
    assert!(r.source.contains("fract(h * 4.0)"));
}

/// b4b1466 slows a theme.json shader in the migrated source; a prior `surface` block with a `${…}` slot that the edit
/// did not touch is kept as written, and its `shader:` line must be slowed the same way.
#[test]
fn a_kept_dynamic_surface_block_gets_the_slowed_shader_line() {
    let without_custom_shader = &SOURCE_1_6_0[..SOURCE_1_6_0.find("fn deckLegacy").unwrap()];
    let prior = without_custom_shader
        .replacen("@meow 8.0 for keyboard.theme\n", "@meow 8.0 for keyboard.theme\n\nparams {\n  frost: num = 0.6 in 0..1\n}\n", 1)
        .replace("  material: glass\n", "  material: glass ${frost}x\n  shader: inkDiffusion speed 1x\n");
    refused(&prior);
    let baked = meowpuut_theme_import::import_theme(prior.as_bytes(), &[]).theme_json.expect("the prior imports");
    let r = rebind_edited_theme_noting(baked.as_bytes(), prior.as_bytes()).unwrap();
    assert!(r.source.contains("material: glass ${frost}x"), "the slot stays\n{}", r.source);
    assert!(!r.source.contains("speed 1x"), "{}", r.source);
    assert!(r.redrawn.iter().any(|d| d.path == "surface.shader.kind"), "{:?}", r.redrawn);
    compiles("kept dynamic surface", &r.source);

    // A speed the author wrote as a slot is their expression: kept, and not reported as slowed.
    let slotted = prior.replace("speed 1x", "speed ${frost}x");
    let baked = meowpuut_theme_import::import_theme(slotted.as_bytes(), &[]).theme_json.expect("the slotted prior imports");
    let r = rebind_edited_theme_noting(baked.as_bytes(), slotted.as_bytes()).unwrap();
    assert!(r.source.contains("speed ${frost}x"), "{}", r.source);
    assert!(!r.redrawn.iter().any(|d| d.path == "surface.shader.kind"), "{:?}", r.redrawn);
}

/// The other three templates: (fixture, the repair's clock divisor, the next faster divisor the gate refuses).
const TEMPLATES: [(&str, &str, &str, &str, &str); 3] = [
    ("rain-window", include_str!("studio160/rain-window.theme.json"), include_str!("studio160/rain-window.meow"), "time / 270.0", "time / 265.0"),
    ("wpm-plasma", include_str!("studio160/wpm-plasma.theme.json"), include_str!("studio160/wpm-plasma.meow"), "time / 250.0", "time / 245.0"),
    ("gravity-lens", include_str!("studio160/gravity-lens.theme.json"), include_str!("studio160/gravity-lens.meow"), "time / 24.0", "time / 23.0"),
];

fn edited(theme: &str) -> Vec<u8> {
    let mut v: Value = serde_json::from_str(theme).unwrap();
    v["palette"]["light"]["keyChar"] = Value::from("#F7F1F3");
    serde_json::to_vec(&v).unwrap()
}

#[test]
fn the_other_1_6_0_templates_are_refused_and_every_path_repairs_them() {
    for (name, theme, source, _, _) in TEMPLATES {
        if name == "wpm-plasma" {
            // 1.6.0 wrote `sin` of a `vec2`, which Mew does not take: the source never compiled.
            match compile_draft(source, &ParamOverrides::default()) {
                Err(ThmCompileError::Script(r)) => assert!(r.diagnostics.iter().any(|d| d.code == Code::ETyp002), "{:?}", r.diagnostics),
                other => panic!("{name}: {:?}", other.map(|_| ()).map_err(|e| e.to_string())),
            }
            // The translation now is per component, and the gate refuses that as written.
            let now = meowpuut_theme_import::migrate::theme_json_to_mew(theme.as_bytes()).unwrap().source;
            assert!(now.contains("deckSin2(fi * p.yx"), "{now}");
        } else {
            assert!(refused(source).contains("E-FLK-002"), "{name}");
        }
        for (what, json, prior) in [
            ("rebind of an unedited draft", theme.as_bytes().to_vec(), source),
            ("rebind of an edited draft", edited(theme), source),
            ("upgrade from the draft alone", theme.as_bytes().to_vec(), ""),
        ] {
            let r = rebind_edited_theme_noting(&json, prior.as_bytes()).unwrap_or_else(|| panic!("{name}, {what}: refused"));
            assert_eq!(repaired_fns(&r), ["fn deckLegacy"], "{name}, {what}: {:?}", r.redrawn);
            assert!(r.source.contains("deckShader @ 85% { use deckLegacy }"), "{name}, {what}: the binding and its opacity stay\n{}", r.source);
            assert!(r.source.matches("fn deckSin2").count() <= 1, "{name}, {what}: one helper\n{}", r.source);
            compiles(&format!("{name}, {what}"), &r.source);
        }
        let compile = |s: &str| compile_draft(s, &ParamOverrides::default()).map(|_| Vec::<UndrawnLine>::new()).map_err(|e| e.to_string());
        for (what, bytes) in [("installed source", source), ("installed theme.json", theme)] {
            let i = migrate_installed(bytes.as_bytes(), &compile);
            assert_eq!(i.outcome, Outcome::WithDiffs, "{name}, {what}: {:?}", i.outcome);
            assert!(i.diffs.iter().any(|d| d.kind == DiffKind::Redrawn && d.path == "fn deckLegacy"), "{name}, {what}: {:?}", i.diffs);
        }
    }
}

#[test]
fn each_template_repair_runs_the_fastest_clock_the_gate_proves() {
    for (name, theme, source, clock, faster) in TEMPLATES {
        let r = rebind_edited_theme_noting(theme.as_bytes(), source.as_bytes()).unwrap();
        assert_eq!(r.source.matches(clock).count(), 1, "{name}\n{}", r.source);
        // One step faster, and the gate refuses it: the repair slows the clock no more than it must.
        let why = refused(&r.source.replace(clock, faster));
        assert!(why.contains("E-FLK-002"), "{name}: {why}");
        let again = rebind_edited_theme_noting(theme.as_bytes(), r.source.as_bytes()).unwrap();
        assert!(repaired_fns(&again).is_empty(), "{name}: {:?}", again.redrawn);
    }
}

#[test]
fn a_template_the_author_changed_is_left_as_written() {
    for (name, theme, source, _, _) in TEMPLATES {
        let edited = source.replacen("vec3(0.", "vec3(0.0", 1);
        assert_ne!(edited, source, "{name}");
        match rebind_edited_theme_noting(theme.as_bytes(), edited.as_bytes()) {
            Some(r) => assert!(repaired_fns(&r).is_empty(), "{name}: {:?}", r.redrawn),
            // The edited 1.6.0 手速電漿場 still has its `sin` of a `vec2`: not repaired, the rebind refuses it as written.
            None => assert_eq!(name, "wpm-plasma"),
        }
    }
}

/// 手速電漿場's `fn` as translated now calls the per-component `sin` helper; with that helper edited (here quieted, which
/// the gate proves as it is) the shader is the author's: it is not rewritten, nor the helper left unused beside a new one.
#[test]
fn a_template_whose_helper_the_author_changed_is_left_as_written() {
    let (_, theme, _, _, _) = TEMPLATES[1];
    let now = meowpuut_theme_import::migrate::theme_json_to_mew(theme.as_bytes()).unwrap().source;
    let helper = "fn deckSin2(a: vec2) -> vec2 {\n  return vec2(sin(a.x), sin(a.y))\n}";
    assert!(now.contains(helper), "{now}");
    let edited = now.replacen(helper, "fn deckSin2(a: vec2) -> vec2 {\n  return vec2(0.0, 0.0) * a\n}", 1);
    compiles("the quieted helper", &edited);
    let compile = |s: &str| compile_draft(s, &ParamOverrides::default()).map(|_| Vec::<UndrawnLine>::new()).map_err(|e| e.to_string());
    let i = migrate_installed(edited.as_bytes(), &compile);
    assert!(!i.diffs.iter().any(|d| d.kind == DiffKind::Redrawn && d.path.starts_with("fn ")), "{:?}", i.diffs);
    assert!(i.source.as_deref().is_some_and(|s| !s.contains("deckSin2_")), "{:?}", i.source);
}

#[test]
fn a_refused_shader_is_reported_at_its_fn() {
    let (_, _, source, _, _) = TEMPLATES[0];
    let err = compile_draft(source, &ParamOverrides::default()).map(|_| ()).unwrap_err();
    let f = err.failure().expect("a gate refusal is one coded line");
    assert_eq!(f.code, "E-FLK-002");
    let fn_line = source.lines().position(|l| l.starts_with("fn deckLegacy")).unwrap() as u32 + 1;
    assert_eq!(f.line, Some(fn_line), "{}", f.message);
}
