//! The flash gate's verdict cache: a compile of a scene the gate has already judged returns the same answer without
//! replaying it, and a cancelled compile is never a verdict.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use meowpuut_kdl::builder::{compile_thm, CancelCheck, ThmCompileError, ThmCompileOptions};
use meowpuut_script::fold::ParamOverrides;
use meowpuut_script::Code;

/// `keys` differs per test so no other test of this binary measures the same scene first.
fn theme(keys: &str, extra: &str) -> String {
    format!(
        "@meow 8.0 for keyboard.theme\n\npalette light {{\n  deck: #EFE6DE -> #E3D9D0 @ 180deg\n  bar: #F4EEE8 ink #2B2520 / #7A7068\n  pill: #3E6B68 -> #2E5250 text #FFFFFF\n  keys: {keys} util #E4DCD4 text #2B2520 border #CFC5BB accent #3E6B68\n}}\n\npalette dark {{\n  deck: #26221F -> #1D1A18 @ 180deg\n  bar: #2F2A26 ink #F4EEE8 / #A89E95\n  pill: #6E9C98 -> #4F7C78 text #FFFFFF\n  keys: #3A342F util #2F2A26 text #F4EEE8 border #4A433D accent #6E9C98\n}}\n\n{extra}"
    )
}

/// The compile's answer (bytes, or the refusal as text) and how often it asked the cancel check: every replay of the
/// gate asks it, a verdict found in the cache asks it once.
fn compile_counting(src: &str, cancel: bool) -> (Result<Vec<u8>, String>, usize) {
    let polls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&polls);
    let opts = ThmCompileOptions {
        cancel: Some(CancelCheck(Arc::new(move || {
            seen.fetch_add(1, Ordering::Relaxed);
            cancel
        }))),
        ..ThmCompileOptions::default()
    };
    let r = compile_thm(src, &ParamOverrides::default(), opts).map(|c| c.bytes).map_err(|e| match e {
        ThmCompileError::Gate(g) => format!("{}: {}", g.code, g.why),
        other => format!("{other:?}"),
    });
    (r, polls.load(Ordering::Relaxed))
}

#[test]
fn a_scene_judged_before_gets_the_same_verdict_without_a_replay() {
    let passes = theme("#F6F1EA", "effects {\n  triggers: return burst space energyBar\n}\n");
    let (cold, cold_polls) = compile_counting(&passes, false);
    let (warm, warm_polls) = compile_counting(&passes, false);
    assert!(cold.is_ok(), "{cold:?}");
    assert_eq!(cold, warm);
    assert!(warm_polls > 0, "a cached verdict still asks the cancel check");
    assert!(warm_polls * 20 < cold_polls, "warm {warm_polls} polls vs cold {cold_polls}: the scene was replayed again");

    // A refusal is remembered as a refusal, with the same reason.
    let refused = theme("#F6F1EB", "effects {\n  triggers: return flash\n}\n");
    let (cold, cold_polls) = compile_counting(&refused, false);
    let (warm, warm_polls) = compile_counting(&refused, false);
    assert!(cold.as_ref().is_err_and(|e| e.starts_with("E-FLK-001")), "{cold:?}");
    assert_eq!(cold, warm);
    assert!(warm_polls < cold_polls, "warm {warm_polls} polls vs cold {cold_polls}");

    // A key colour the gate replays is a different scene: measured again, never answered from the other's verdict.
    let (other, other_polls) = compile_counting(&theme("#F6F1EC", "effects {\n  triggers: return burst space energyBar\n}\n"), false);
    assert!(other.is_ok(), "{other:?}");
    assert!(other_polls > warm_polls * 20, "{other_polls} polls");
}

#[test]
fn a_cancelled_compile_is_refused_unjudged_and_not_remembered() {
    let src = theme("#F6F1ED", "effects {\n  triggers: return burst\n}\n");
    match compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions { cancel: Some(CancelCheck(Arc::new(|| true))), ..ThmCompileOptions::default() }) {
        Err(ThmCompileError::Gate(g)) => assert_eq!(g.code, Code::EBud002),
        other => panic!("{:?}", other.map(|c| c.bytes.len())),
    }
    // The next compile replays the scene: the cancelled one left no verdict behind.
    let (r, polls) = compile_counting(&src, false);
    assert!(r.is_ok(), "{r:?}");
    let (_, warm_polls) = compile_counting(&src, false);
    assert!(polls > warm_polls * 20, "after a cancel {polls} polls, warm {warm_polls}");
    // A verdict in the cache does not outrun a cancel either.
    match compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions { cancel: Some(CancelCheck(Arc::new(|| true))), ..ThmCompileOptions::default() }) {
        Err(ThmCompileError::Gate(g)) => assert_eq!(g.code, Code::EBud002),
        other => panic!("{:?}", other.map(|c| c.bytes.len())),
    }
}

/// Wall clock of heavy compiles, cold and then warm. `FLASH_TIMING_SKINS` is a `:`-separated list of `.meow` files
/// (the apps' treasure skins are the heavy ones):
/// `FLASH_TIMING_SKINS=a.meow:b.meow cargo test -p meowpuut-kdl --test flash_verdict_cache -- --ignored --nocapture`.
#[test]
#[ignore = "timing only"]
fn time_compile_cold_then_warm() {
    let skins = std::env::var("FLASH_TIMING_SKINS").unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../skins/showcase/rain_pond.meow").to_string());
    for path in skins.split(':') {
        let src = std::fs::read_to_string(path).expect("skin file");
        let mut results = Vec::new();
        for run in ["cold", "warm"] {
            let t = std::time::Instant::now();
            let r = compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions::default());
            println!("{path} {run}: {:?} {}", t.elapsed(), r.as_ref().map_or_else(|e| format!("{e:?}").chars().take(100).collect(), |c| format!("ok {} bytes", c.bytes.len())));
            results.push(r.map(|c| c.bytes).map_err(|e| format!("{e:?}")));
        }
        assert_eq!(results[0], results[1], "{path}: the warm compile differs from the cold one");
        // A key placed by hand: the gate replays a fixed capture layout, so the scene is the one already judged.
        if let Some(moved) = src.find("layout {\n").map(|at| format!("{}  place slot=0.0: 5% 0row 1u 1row\n{}", &src[..at + 9], &src[at + 9..])) {
            let t = std::time::Instant::now();
            let r = compile_thm(&moved, &ParamOverrides::default(), ThmCompileOptions::default());
            println!("{path} key moved: {:?} {}", t.elapsed(), r.as_ref().map_or_else(|e| format!("{e:?}").chars().take(100).collect(), |c| format!("ok {} bytes", c.bytes.len())));
        }
    }
}
