//! Check B, rank sanity against the engine's own frequency evidence: the corpus unigram counts the
//! lexicon build reads (DataSources/mimo-pairs counts, Simplified forms). A character listed after the
//! first page must not sit below a character that is ≥ 100× rarer there by both counts: as a word of
//! its own (what the count blend weighs) and in any word (what one syllable is typed for, and what
//! the build's evidence order ranks by). The 濕 signature: 4,461 evidence, weight 1, below characters
//! counted 0 either way. Rarer by one count only is no inversion: 膊 (胳膊) is seldom a word of its
//! own. Counts are smoothed by +1.
//!
//! A count belongs to a written form, not a reading, so only characters with one reading for the
//! typed keys (one sound when toneless, one toned syllable when toned) are judged as the victim. The
//! corpus is Simplified text, so a character it writes as another one (瞭 著 → 了 着) has no count of
//! its own in Simplified output, nor in Traditional output one whose Simplified form other Traditional
//! characters share (迴 回 → 回, 于 於 → 于): the corpus merged them, and 现代汉语频率词典 too
//! (`Evidence::shares_form`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use meowpuut_core::Lexicon;

use crate::engine::{Engine, Scheme, Script, Typist};
use crate::keys::Syllable;
use crate::out::{Report, Severity};
use crate::refs::Refs;

const RATIO: u64 = 100;
const PAGE: usize = 7;

pub const HEADER: &str = "scheme\tscript\tkeys\tchar\trank\tcounts\trarer_char\trarer_rank\trarer_counts";

fn one_char(text: &str) -> Option<char> {
    let mut it = text.chars();
    match (it.next(), it.next()) { (Some(c), None) => Some(c), _ => None }
}

/// The engine's own frequency evidence (DataSources/mimo-pairs counts, by Simplified form via the
/// lexicon's `simplified_char`): how often the corpus has the character as a word of its own, and in
/// any word. 0 when the corpus never has it; None when not known (merged with another character).
pub struct Evidence {
    counts: HashMap<char, (u64, u64)>,
    lexicon: Arc<Lexicon>,
    /// Characters of the Traditional set whose Simplified form another one has too.
    shared: HashSet<char>,
}

impl Evidence {
    pub fn new(engine: &Engine, refs: &Refs, counts: HashMap<char, (u64, u64)>) -> Self {
        let lexicon = engine.pinyin.clone();
        let mut by_form: HashMap<char, Vec<char>> = HashMap::new();
        for c in refs.chars.iter().filter(|c| c.hant) {
            if let Some(s) = one_char(lexicon.simplified_char(&c.ch.to_string())) {
                by_form.entry(s).or_default().push(c.ch);
            }
        }
        let shared = by_form.into_values().filter(|chars| chars.len() > 1).flatten().collect();
        Evidence { counts, lexicon, shared }
    }
    /// As a word of its own (the unigram count the count blend weighs) and in any word.
    pub fn counts(&self, ch: char, script: Script) -> Option<(u64, u64)> {
        let form = one_char(self.lexicon.simplified_char(&ch.to_string()));
        match script {
            Script::Simplified if form != Some(ch) => None,
            Script::Traditional if self.shares_form(ch, script) => None,
            _ => Some(form.and_then(|s| self.counts.get(&s)).copied().unwrap_or((0, 0))),
        }
    }
    /// In Traditional output, one of the Traditional characters that Simplified text writes alike (于 於):
    /// no count of Simplified text is its own.
    pub fn shares_form(&self, ch: char, script: Script) -> bool {
        script == Script::Traditional && self.shared.contains(&ch)
    }
    /// In any word.
    pub fn in_text(&self, ch: char, script: Script) -> Option<u64> {
        self.counts(ch, script).map(|c| c.1)
    }
}

pub fn check_b(refs: &Refs, evidence: &Evidence, typist: &Typist, report: &mut Report) {
    report.declare("B", HEADER);
    // Victim rule: the reading(s) of the character, for a toned key sequence and for a toneless one.
    let single_reading = |ch: char, toned: Option<&Syllable>, sound: &str| -> bool {
        let Some(r) = refs.get(ch) else { return false };
        let all = || r.all_readings();
        match toned {
            Some(s) => all().all(|x| x == s),
            None => all().all(|x| x.sound == sound),
        }
    };
    // One row per (scheme, script, victim): the worst inversion seen.
    let mut worst: BTreeMap<(Scheme, &str, char), Vec<String>> = BTreeMap::new();
    let mut judged = 0u64;
    let readings = readings_by_keys(refs);
    for ((scheme, script, keys), typed) in typist.all() {
        let Some((toned, sound)) = readings.get(&(*scheme, keys.clone())) else { continue };
        let singles: Vec<(usize, char, (u64, u64))> = typed.candidates.iter().enumerate()
            .filter_map(|(i, t)| one_char(t).and_then(|c| evidence.counts(c, *script).map(|n| (i + 1, c, n)))).collect();
        let rarer = |m: u64, n: u64| (m + 1) * RATIO <= n + 1;
        for (j, &(rank, ch, n)) in singles.iter().enumerate() {
            if rank <= PAGE || !single_reading(ch, toned.as_ref(), sound) {
                continue;
            }
            judged += 1;
            let Some(&(r, c, m)) = singles[..j].iter()
                .filter(|(_, _, m)| rarer(m.0, n.0) && rarer(m.1, n.1))
                .min_by_key(|(r, _, m)| (m.1, m.0, *r)) else { continue };
            let key = (*scheme, script.name(), ch);
            let row = vec![
                scheme.name().into(), script.name().into(), format!("{keys:?}"), ch.to_string(), rank.to_string(),
                format!("{}/{}", n.0, n.1), c.to_string(), r.to_string(), format!("{}/{}", m.0, m.1),
            ];
            let replace = worst.get(&key).is_none_or(|old| old[4].parse::<usize>().unwrap() < rank);
            if replace { worst.insert(key, row); }
        }
    }
    for (_, row) in worst {
        let rank: usize = row[4].parse().unwrap();
        report.add("B", if rank > crate::chars::REACHABLE { Severity::S2 } else { Severity::S3 }, "B.inversion", row);
    }
    report.numbers.insert("B.judged".into(), judged as f64);
}

/// The single reading each single-syllable key sequence spells: the toned syllable (keys ending in a
/// tone) or the toneless sound.
fn readings_by_keys(refs: &Refs) -> HashMap<(Scheme, String), (Option<Syllable>, String)> {
    let mut map = HashMap::new();
    for r in refs.chars.iter().flat_map(|c| c.all_readings()) {
        for scheme in Scheme::ALL {
            for toned in [true, false] {
                let keys = match scheme {
                    Scheme::Pinyin => Some(crate::keys::pinyin_keys(r, toned)),
                    Scheme::Zhuyin => crate::keys::zhuyin_keys(r, toned),
                };
                if let Some(keys) = keys {
                    map.insert((scheme, keys), (toned.then(|| r.clone()), r.sound.clone()));
                }
            }
        }
    }
    map
}
