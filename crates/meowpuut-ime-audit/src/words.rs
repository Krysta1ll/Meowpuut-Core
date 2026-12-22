//! Check C, common words: a cited frequency list (most frequent first) with dictionary readings. Each
//! word typed by its full reading (Pinyin letters without tones; Zhuyin with tone keys) must come first
//! or within the first 5; listed nowhere = S1, later than 5 = S2. Abbreviations (簡拼: the first letter
//! of each Pinyin syllable, the first symbol of each Zhuyin syllable; engine: abbrev.rs and the lexicon's
//! initials rows) are reported as a rank distribution, findings only for the 1,000 most frequent words.
//!
//! A word with several dictionary readings counts by its best reading.

use crate::engine::{Scheme, Script, Typist};
use crate::keys::{pinyin_keys, zhuyin_keys, zhuyin_symbols};
use crate::out::{Report, Severity};
use crate::refs::WordRef;

pub const HEADER: &str = "scheme\tscript\tkeys\tword\tfrequency_rank\tcorpus_count\trank\tshown_first";
const FIRST: usize = 5;
const ABBREVIATION_FINDINGS: usize = 1000;

fn full_keys(word: &WordRef, scheme: Scheme) -> Option<String> {
    match scheme {
        Scheme::Pinyin => Some(word.syllables.iter().map(|s| pinyin_keys(s, false)).collect()),
        Scheme::Zhuyin => word.syllables.iter().map(|s| zhuyin_keys(s, true)).collect(),
    }
}

fn abbreviated_keys(word: &WordRef, scheme: Scheme) -> Option<String> {
    match scheme {
        Scheme::Pinyin => Some(word.syllables.iter().map(|s| &s.sound[..1]).collect()),
        Scheme::Zhuyin => word.syllables.iter()
            .map(|s| {
                let first = zhuyin_symbols(s, false)?[0];
                let i = meowpuut_core::reading::SYMBOLS.iter().position(|x| *x == first)?;
                Some(char::from(meowpuut_core::reading::KEYS[i]))
            })
            .collect(),
    }
}

pub fn check_c(words: &[WordRef], typist: &mut Typist, report: &mut Report) {
    report.declare("C", HEADER);
    // Group the rows of one word (several readings) — they are adjacent, same text and count.
    let mut groups: Vec<&[WordRef]> = Vec::new();
    let mut start = 0;
    for i in 1..=words.len() {
        if i == words.len() || words[i].simplified != words[start].simplified {
            groups.push(&words[start..i]);
            start = i;
        }
    }
    report.numbers.insert("C.words".into(), groups.len() as f64);
    for (frequency_rank, group) in groups.iter().enumerate() {
        let frequency_rank = frequency_rank + 1;
        for scheme in Scheme::ALL {
            for script in Script::ALL {
                let text = |w: &WordRef| if script == Script::Simplified { w.simplified.clone() } else { w.traditional.clone() };
                for (kind, keys_of) in [("full", full_keys as fn(&WordRef, Scheme) -> Option<String>), ("abbreviated", abbreviated_keys)] {
                    // Best rank over the word's readings, with what that reading's keys showed.
                    let mut best: Option<(Option<usize>, String, String)> = None;
                    for w in group.iter() {
                        let Some(keys) = keys_of(w, scheme) else { continue };
                        let typed = typist.typed(scheme, script, &keys);
                        let rank = typed.rank(&text(w));
                        let better = match &best {
                            None => true,
                            Some((old, _, _)) => rank.is_some() && old.is_none_or(|o| rank.unwrap() < o),
                        };
                        if better { best = Some((rank, keys, typed.top(5))); }
                    }
                    let Some((rank, keys, top)) = best else { continue };
                    report.hist(format!("C {kind} {} {}", scheme.name(), script.name())).add(rank);
                    let finding = match (kind, rank) {
                        ("full", None) => Some((Severity::S1, "C.unlisted")),
                        ("full", Some(r)) if r > FIRST => Some((Severity::S2, "C.late")),
                        ("abbreviated", r) if frequency_rank <= ABBREVIATION_FINDINGS && r.is_none_or(|r| r > crate::chars::REACHABLE) => {
                            Some((Severity::S3, "C.abbreviation-late"))
                        }
                        _ => None,
                    };
                    if let Some((severity, k)) = finding {
                        report.add("C", severity, k, vec![
                            scheme.name().into(), script.name().into(), format!("{keys:?}"), text(&group[0]),
                            frequency_rank.to_string(), group[0].count.to_string(), rank.map_or("-".into(), |r| r.to_string()), top,
                        ]);
                    }
                }
            }
        }
    }
}
