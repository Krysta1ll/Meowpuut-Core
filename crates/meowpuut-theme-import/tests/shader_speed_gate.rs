//! B7: every built-in shader setting the theme.json schema admits (and the Studio sliders offer) reaches a Mew
//! source the THM flash gate proves, through both rebind paths; and the adapter slows a shader no further than the
//! gate needs (`meowpuut_kdl::shader_proof::builtin_proof` is the table the adapter mirrors).

use meowpuut_kdl::builder::ThmCompileError;
use meowpuut_kdl::shader_proof::{builtin_proof, TV_LIMIT};
use meowpuut_kdl::studio::compile_draft;
use meowpuut_script::ParamOverrides;
use meowpuut_skin::ugc_schema::{default_theme_json, validate_and_rewrite};
use meowpuut_theme_import::migrate::{builtin_speed_max, theme_json_to_mew, SHADER_SPEED_MAX};
use meowpuut_theme_import::rebind::rebind_edited_theme;
use serde_json::{json, Value};

const KINDS: [(&str, u8); 5] = [("liquidGlass", 1), ("waterRipple", 2), ("inkDiffusion", 3), ("filmRelief", 4), ("iridescentSilk", 5)];

/// A schema-valid theme.json with this shader, as the Studio stores it (the schema fills the absent fields).
fn theme(kind: &str, intensity: Option<f64>, speed: Option<f64>) -> Vec<u8> {
    let mut v: Value = serde_json::from_str(&default_theme_json("shader_gate", "Shader").unwrap()).unwrap();
    let mut sh = json!({"kind": kind, "scale": 1.0});
    if let Some(i) = intensity {
        sh["intensity"] = json!(i);
    }
    if let Some(s) = speed {
        sh["speed"] = json!(s);
    }
    v["surface"]["shader"] = sh;
    let rewritten = validate_and_rewrite(&serde_json::to_vec(&v).unwrap(), &[]).unwrap_or_else(|e| panic!("{kind}: schema refuses {e:?}"));
    rewritten.files.into_iter().find(|(name, _)| name == "theme.json").expect("theme.json").1
}

/// The `speed` and intensity the surface's `shader:` line writes (the builder's defaults when absent).
fn written(source: &str) -> (f32, f32) {
    let line = source.lines().map(str::trim).find(|l| l.starts_with("shader:")).expect("a shader line");
    let words: Vec<&str> = line.split_whitespace().collect();
    let num = |w: &str| w.trim_end_matches('x').parse::<f32>().unwrap();
    let speed = words.iter().position(|w| *w == "speed").map_or(1.0, |i| num(words[i + 1]));
    let intensity = words.get(2).filter(|w| w.ends_with('x')).map_or(1.0, |w| num(w));
    (speed, intensity)
}

fn q8(v: f32) -> f32 {
    (v.clamp(0.0, 64.0) * 256.0).round() / 256.0
}

fn compiles(kind: &str, what: &str, source: &str) {
    if let Err(e) = compile_draft(source, &ParamOverrides::default()) {
        panic!("{kind} {what}: the gate refuses the rebound source: {e}\n{source}");
    }
}

#[test]
fn every_schema_shader_setting_rebinds_to_a_source_the_gate_proves() {
    // The schema default (fields absent), and the slider extremes (intensity 0..1.5, speed 0.1..2.5), plus a speed
    // just past inkDiffusion's limit that the encoder's q8 rounding would carry over it.
    let mut cases = vec![(None, None)];
    for intensity in [0.0, 1.5] {
        for speed in [0.1, 2.5] {
            cases.push((Some(intensity), Some(speed)));
        }
    }
    cases.push((Some(1.0), Some(0.252)));
    // The prior a Studio skin has once it carries a Mew source: an `@meow 8.0` theme with a Mew-only item.
    let base = theme_json_to_mew(&theme("filmRelief", None, None)).unwrap().source;
    let (header, rest) = base.split_once('\n').unwrap();
    let prior = format!("{header}\n\nparams {{\n  glow: num = 0.5 in 0..1\n}}\n{rest}");
    for (name, kind) in KINDS {
        for &(intensity, speed) in &cases {
            let json = theme(name, intensity, speed);
            let what = format!("intensity {intensity:?} speed {speed:?}");
            let upgraded = rebind_edited_theme(&json, b"").unwrap_or_else(|| panic!("{name} {what}: upgrade refused"));
            compiles(name, &what, &upgraded);
            let rebound = rebind_edited_theme(&json, prior.as_bytes()).unwrap_or_else(|| panic!("{name} {what}: rebind refused"));
            compiles(name, &what, &rebound);

            // Slowed only as far as the gate needs: one q8 step faster would be refused.
            let asked = speed.map_or(1.0, |s| s as f32);
            let (got, k) = written(&rebound);
            let proven = |s: f32| builtin_proof(kind, 1.0, q8(s), q8(k), 1.0).is_ok_and(|p| p.tv_per_s <= TV_LIMIT);
            assert!(proven(got), "{name} {what}: writes speed {got}");
            if got != asked {
                assert!(got < asked && !proven(got + 1.0 / 256.0), "{name} {what}: slowed to {got}, more than the gate needs");
            }
        }
    }
}

#[test]
fn a_slowed_shader_is_listed_as_redrawn() {
    let m = theme_json_to_mew(&theme("inkDiffusion", None, None)).unwrap();
    assert_eq!(written(&m.source).0, 0.25, "{}", m.source);
    assert!(m.diffs.iter().any(|d| d.path == "surface.shader.kind" && d.why.contains("flash")), "{:?}", m.diffs);
    // The speed the schema stored is the one the gate refuses (what 1.6.0 wrote).
    let as_stored = m.source.replace("speed 0.25x", "speed 1x");
    let refused = compile_draft(&as_stored, &ParamOverrides::default());
    assert!(matches!(refused, Err(ThmCompileError::Gate(_))), "{:?}", refused.err());
    // A speed the gate proves is written as given, with nothing listed for it.
    let m = theme_json_to_mew(&theme("waterRipple", None, Some(0.25))).unwrap();
    assert_eq!(written(&m.source).0, 0.25);
    assert!(!m.diffs.iter().any(|d| d.path == "surface.shader.kind"), "{:?}", m.diffs);
}

#[test]
fn the_speed_slider_ends_where_the_gate_does() {
    // The Studio's intensity slider runs 0.1..1.5; its speed slider ends at `builtin_speed_max`, which `theme_json_to_mew`
    // writes unslowed and the gate proves, and one q8 step past it (under the schema's 2.5) the gate refuses.
    for (name, kind) in KINDS {
        for step in 0..=56 {
            let intensity = f64::from(100 + 25 * step) / 1000.0;
            let max = builtin_speed_max(name, intensity).unwrap_or_else(|| panic!("{name} at {intensity}: no max"));
            let k = q8(intensity as f32);
            let proven = |s: f32| builtin_proof(kind, 1.0, q8(s), k, 1.0).is_ok();
            assert!(proven(max), "{name} at {intensity}: the max {max} is refused");
            assert!(max as f64 == SHADER_SPEED_MAX || !proven(max + 1.0 / 256.0), "{name} at {intensity}: {max} is not the fastest");
            // The schema keeps three decimals, under a q8 step: the conversion writes it as stored, unslowed.
            let m = theme_json_to_mew(&theme(name, Some(intensity), Some(f64::from(max)))).unwrap();
            assert!(!m.diffs.iter().any(|d| d.path == "surface.shader.kind"), "{name} at {intensity}: {:?}", m.diffs);
            assert_eq!(q8(written(&m.source).0), max, "{name} at {intensity}: {}", m.source);
        }
    }
    assert_eq!(builtin_speed_max("sparkles", 1.0), None);
    assert_eq!(builtin_speed_max("liquidGlass", 5.0), None);
}
