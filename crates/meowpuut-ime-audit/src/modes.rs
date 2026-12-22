//! Check G (session memory) and H (the other modes this engine exposes).
//!
//! G: the engine's own memory is the composition context (`set_segment_context`, the word picked by
//! `choose` that ranks the next one through the pair table). After choosing rare candidates, committing
//! and setting contexts, `clear()` must give back exactly the candidates of a fresh session. Learned
//! choices kept across compositions (ChoiceMemory) live in the keyboards, not in this crate.
//!
//! H, from the code (crates/meowpuut-core/src): nine-key typing (`Session::new_nine_key`), English words
//! (`english.rs`, attached to Pinyin), Japanese (`japanese.rs`, mimo_jp.bin), the hand-kept Latin words
//! inside Pinyin (Resources/Lexicon/latin.tsv) and next-word association (`predict.rs`). Punctuation,
//! number and symbol keys are mapped by the keyboards (Symbols.swift / Kotlin), not by this engine.

use std::path::Path;

use meowpuut_core::english::Suggestions;
use meowpuut_core::japanese::{JapaneseLexicon, JapaneseMode, JapaneseQuery};
use meowpuut_core::predict::Predictor;
use meowpuut_core::Session;

use crate::engine::{type_keys, Engine, Scheme, Script};
use crate::keys::{nine_key_digits, pinyin_keys, zhuyin_keys};
use crate::out::{Report, Severity};
use crate::refs::{CharRef, Refs};

pub const HEADER: &str = "mode\tscript\tkeys\texpected\trank\tdetail";
const SAMPLE: usize = 300;

/// The most frequent reference characters of a script set (by their customary reading's count).
fn common(refs: &Refs, script: Script, n: usize) -> Vec<&CharRef> {
    let mut chars: Vec<&CharRef> = refs.chars.iter()
        .filter(|c| if script == Script::Simplified { c.tgh1 } else { c.hant })
        .collect();
    chars.sort_by_key(|c| (std::cmp::Reverse(c.count(Scheme::Pinyin, c.primary(Scheme::Pinyin, script)).unwrap_or(0)), c.ch));
    chars.truncate(n);
    chars
}

fn row(mode: &str, script: Script, keys: &str, expected: &str, rank: Option<usize>, detail: String) -> Vec<String> {
    vec![mode.into(), script.name().into(), format!("{keys:?}"), expected.into(), rank.map_or("-".into(), |r| r.to_string()), detail]
}

pub fn check_g(refs: &Refs, engine: &Engine, report: &mut Report) {
    report.declare("G", HEADER);
    let mut checked = 0u64;
    for scheme in Scheme::ALL {
        for script in Script::ALL {
            let mut fresh = engine.session(scheme, script);
            let mut used = engine.session(scheme, script);
            for c in common(refs, script, SAMPLE) {
                let r = c.primary(scheme, script);
                let Some(keys) = (match scheme { Scheme::Pinyin => Some(pinyin_keys(r, true)), Scheme::Zhuyin => zhuyin_keys(r, true) }) else { continue };
                let baseline = type_keys(&mut fresh, &keys);
                // Learn: pick a rare homophone twice, then a two-syllable composition word by word,
                // switch script and back, set a context.
                for pick in [9usize, 12] {
                    used.clear();
                    for k in keys.bytes() { used.key(i32::from(k)); }
                    used.choose(pick.min(used.candidate_count().saturating_sub(1)));
                }
                used.clear();
                for k in keys.bytes().chain(keys.bytes()) { used.key(i32::from(k)); }
                used.choose(0);
                used.commit();
                used.set_simplified(script != Script::Simplified);
                used.set_simplified(script == Script::Simplified);
                used.set_segment_context(&c.ch.to_string());
                used.clear();
                let after = type_keys(&mut used, &keys);
                checked += 1;
                if after.candidates != baseline.candidates {
                    let ch = c.ch.to_string();
                    let (before_rank, after_rank) = (baseline.rank(&ch), after.rank(&ch));
                    let lost = before_rank.is_some_and(|b| b <= crate::chars::REACHABLE) && after_rank.is_none_or(|a| a > crate::chars::REACHABLE);
                    report.add("G", if lost { Severity::S1 } else { Severity::S2 }, "G.memory-after-clear", row(
                        scheme.name(), script, &keys, &ch, after_rank,
                        format!("fresh #{:?}: {} | after clear: {}", before_rank, baseline.top(7), after.top(7)),
                    ));
                }
            }
        }
    }
    report.numbers.insert("G.checked".into(), checked as f64);
}

pub fn check_h(refs: &Refs, engine: &Engine, lexicon_dir: &Path, report: &mut Report) {
    report.declare("H", HEADER);
    nine_key(refs, engine, report);
    english(engine, report);
    japanese(lexicon_dir, report);
    latin(engine, report);
    association(refs, engine, report);
}

/// Nine-key: each common character by its customary reading's digits (rank reported) and with the
/// syllable picked from the syllable bar (typed as upper-case letters, how the keyboards lock it).
fn nine_key(refs: &Refs, engine: &Engine, report: &mut Report) {
    for script in Script::ALL {
        let mut s = Session::new_nine_key(engine.pinyin.clone()).expect("Pinyin lexicon");
        s.set_simplified(script == Script::Simplified);
        let mut pinyin = engine.session(Scheme::Pinyin, script);
        let chars: Vec<&CharRef> = refs.chars.iter().filter(|c| if script == Script::Simplified { c.tgh1 } else { c.hant }).collect();
        for c in chars {
            let ch = c.ch.to_string();
            let sound = &c.primary(Scheme::Pinyin, script).sound;
            let digits = nine_key_digits(sound);
            let locked = sound.to_ascii_uppercase();
            let by_digits = type_keys(&mut s, &digits);
            let by_syllable = type_keys(&mut s, &locked);
            report.hist(format!("H nine-key digits {}", script.name())).add(by_digits.rank(&ch));
            report.hist(format!("H nine-key syllable {}", script.name())).add(by_syllable.rank(&ch));
            let plain = type_keys(&mut pinyin, sound);
            let (want, got) = (plain.rank(&ch), by_syllable.rank(&ch));
            // The locked syllable must list the character no later than plain Pinyin letters do.
            if got.is_none() || (want.is_some() && got.unwrap() > want.unwrap().max(crate::chars::REACHABLE)) {
                report.add("H", if got.is_none() { Severity::S1 } else { Severity::S2 }, "H.nine-key-syllable",
                    row("nine-key", script, &locked, &ch, got, format!("pinyin {sound:?} #{want:?}; shown {}", by_syllable.top(5))));
            }
        }
    }
}

/// English: the 1,000 heaviest offered words of mimo_en.bin complete to themselves (top 3).
fn english(engine: &Engine, report: &mut Report) {
    let english = engine.pinyin.english().expect("mimo_en.bin attached to Pinyin");
    let mut rows: Vec<usize> = (0..english.len()).filter(|&r| english.offered(r)).collect();
    rows.sort_by_key(|&r| (std::cmp::Reverse(english.weight(r)), r));
    let mut out = Suggestions::new();
    for &r in rows.iter().take(1000) {
        let word = english.spelling(r);
        english.complete(word, "", 0, &mut out);
        let rank = (0..out.len()).position(|i| out.text(i) == word).map(|i| i + 1);
        report.hist("H english complete".into()).add(rank);
        if rank.is_none_or(|r| r > 3) {
            let shown: Vec<&str> = (0..out.len().min(5)).map(|i| out.text(i)).collect();
            report.add("H", Severity::S2, "H.english-complete", row("english", Script::Simplified, word, word, rank, shown.join(" ")));
        }
    }
}

/// Japanese: every reviewed word (Resources/Lexicon/japanese-reviewed.tsv) by its romaji, top 5.
fn japanese(lexicon_dir: &Path, report: &mut Report) {
    let path = lexicon_dir.join("mimo_jp.bin");
    let bytes: &'static [u8] = Box::leak(std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).into_boxed_slice());
    let lexicon = JapaneseLexicon::from_static(bytes).expect("mimo_jp.bin invalid");
    let reviewed = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Resources/Lexicon/japanese-reviewed.tsv"))
        .expect("Resources/Lexicon/japanese-reviewed.tsv");
    let mut query = JapaneseQuery::new();
    for line in reviewed.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let f: Vec<&str> = line.split('|').collect();
        assert!(f.len() >= 3, "japanese-reviewed.tsv: {line:?}");
        let (surface, romaji) = (f[1], f[2]);
        let n = query.lookup(&lexicon, romaji, JapaneseMode::Japanese, 32);
        let rank = (0..n).position(|i| query.text(i) == surface).map(|i| i + 1);
        report.hist("H japanese reviewed".into()).add(rank);
        if rank.is_none_or(|r| r > 5) {
            let shown: Vec<&str> = (0..n.min(5)).map(|i| query.text(i)).collect();
            report.add("H", Severity::S2, "H.japanese", row("japanese", Script::Traditional, romaji, surface, rank, shown.join(" ")));
        }
    }
}

/// Latin words kept by hand appear when typed in Pinyin (any letter case of the spelling).
fn latin(engine: &Engine, report: &mut Report) {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Resources/Lexicon/latin.tsv"))
        .expect("Resources/Lexicon/latin.tsv");
    let mut pinyin = engine.session(Scheme::Pinyin, Script::Traditional);
    for word in text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let keys = word.to_ascii_lowercase();
        if !keys.bytes().all(|b| b.is_ascii_lowercase()) { continue; }
        let typed = type_keys(&mut pinyin, &keys);
        let rank = typed.rank(word);
        report.hist("H latin".into()).add(rank);
        if rank.is_none() {
            report.add("H", Severity::S2, "H.latin", row("latin", Script::Traditional, &keys, word, None, typed.top(5)));
        }
    }
}

/// Association: after each of the 300 most common characters, `Predictor::predict` lists something.
fn association(refs: &Refs, engine: &Engine, report: &mut Report) {
    let mut predictor = Predictor::new();
    for script in Script::ALL {
        for c in common(refs, script, SAMPLE) {
            let n = predictor.predict(&engine.pinyin, &c.ch.to_string(), script == Script::Simplified, 10);
            report.hist(format!("H association {}", script.name())).add(if n > 0 { Some(1) } else { None });
        }
    }
}
