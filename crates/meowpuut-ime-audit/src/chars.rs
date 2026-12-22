//! Checks A (every common character typeable alone), D (readings coverage) and E (script and
//! variant of what is shown), all over single-syllable typing.
//!
//! Bar of A, per (character, reading, scheme, script, toned or not), judged on the list the engine
//! shows. A candidate before the character *has no claim* to its place when it is a single character
//! rarer than it by both frequency sources: 现代汉语频率词典 counts (Unihan kHanyuPinlu: the reading's
//! count for the character, all readings for the candidate) and how often the engine's own corpus has
//! the character in any word (`Evidence::in_text`; for the customary reading only, as it counts
//! forms). Both are counts of Simplified text: in Traditional output neither is known for a character
//! that shares its Simplified form (于 於, `Evidence::shares_form`). Words and anything as frequent by
//! either source keep their place. The character's *fair
//! rank* is its rank without the candidates that have no claim. Two candidate pages (14) are
//! reachable, so: beyond 14 with fair rank ≤ 14 = buried (the 濕 signature: behind ~200 characters no
//! corpus counts); beyond 14 and more than a page (7) later than its fair rank = late; not listed at all
//! when typed with its tone = unlisted. Buried and unlisted are S1 on a reading people use (the
//! customary one, or any the frequency dictionary counts), S2 on a reading only dictionaries give;
//! late is S2. The frequency dictionary is of 1980s text: a buried reading other than the customary
//! one is S1 only if the lexicon's words also read the character so at least `SECONDARY_MIN_SHARE` of
//! the time (`ReadingUse`; 盛 cheng2 is 1 % of 盛's words, 盛饭): below that people type its words, not
//! the character alone. Unlisted readings are not judged so: the lexicon lacking a reading is what
//! that finding is about.
//!
//! E, over every list typed for A and D: a candidate with a character of the other script (S2):
//! Traditional output with a character that is only a Simplified form (`Variants::simplified_only`),
//! Simplified output with a Traditional form of a 通用规范汉字表 character that the table does not hold
//! itself (後 for 后). And, for review (S3), a single character within reach (14) outside the
//! script's standard set shown before a standard variant of it (緥 before 褓 in Simplified): Unihan's
//! semantic variants also pair words in use of their own (崗 岡, 饋 匱), so this alone is no failure.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use crate::engine::{Scheme, Script, Typed, Typist};
use crate::keys::{pinyin_keys, zhuyin_keys, Syllable};
use crate::out::{Report, Severity};
use crate::rank::Evidence;
use crate::refs::{CharRef, Refs};

pub const REACHABLE: usize = 14;
const PAGE: usize = 7;
/// One in twenty uses of the character in words.
const SECONDARY_MIN_SHARE: f64 = 0.05;

/// How much the lexicon's words read each character so, per script, as the build's `reading_use` weighs
/// them: every word of two or more characters in native-pinyin.tsv, weighted e^(weight/700).
pub struct ReadingUse(HashMap<(Script, char), HashMap<Syllable, f64>>);

impl ReadingUse {
    pub fn load(lexicon: &Path) -> Self {
        let path = lexicon.join("native-pinyin.tsv");
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut seen = HashSet::new();
        let mut use_ = HashMap::<(Script, char), HashMap<Syllable, f64>>::new();
        // A format tag line, the reading rows, then the context section.
        for line in text.lines().skip(1).take_while(|l| *l != "# context") {
            let f: Vec<&str> = line.split('\t').collect();
            let [_, reading, hant, hans, weight, ..] = f[..] else { panic!("{}: bad row {line:?}", path.display()) };
            if hans.chars().count() < 2 {
                continue;
            }
            // Initials rows (shm for 盛名) and the lue spelling of lve rows are the same word again.
            let Some(syllables) = split_reading(reading) else { continue };
            if syllables.len() != hans.chars().count() || !seen.insert((hant, hans, reading.replace("ue", "ve"))) {
                continue;
            }
            let weight: f64 = weight.parse().unwrap_or_else(|_| panic!("{}: bad weight {line:?}", path.display()));
            let w = (weight / 700.0).exp();
            for (script, text) in [(Script::Traditional, hant), (Script::Simplified, hans)] {
                for (ch, s) in text.chars().zip(&syllables) {
                    *use_.entry((script, ch)).or_default().entry(s.clone()).or_default() += w;
                }
            }
        }
        ReadingUse(use_)
    }

    fn share(&self, script: Script, ch: char, reading: &Syllable) -> f64 {
        let Some(readings) = self.0.get(&(script, ch)) else { return 0.0 };
        readings.get(reading).copied().unwrap_or(0.0) / readings.values().sum::<f64>()
    }
}

/// `sheng4ming2` → its syllables; None for an initials row (`sh4m2`).
fn split_reading(reading: &str) -> Option<Vec<Syllable>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, b) in reading.bytes().enumerate() {
        if b.is_ascii_digit() {
            let s = Syllable::parse(&reading[start..=i])?;
            if !s.sound.bytes().any(|b| b"aeiouv".contains(&b)) {
                return None;
            }
            out.push(s);
            start = i + 1;
        }
    }
    (start == reading.len()).then_some(out)
}

pub const HEADER: &str = "scheme\tscript\tkeys\tchar\treading\trank\tfair_rank\tcounts\tshown_first\tset_aside";

fn keys(scheme: Scheme, syllable: &Syllable, toned: bool) -> Option<String> {
    match scheme {
        Scheme::Pinyin => Some(pinyin_keys(syllable, toned)),
        Scheme::Zhuyin => zhuyin_keys(syllable, toned),
    }
}

pub fn in_set(c: &CharRef, script: Script) -> bool {
    match script { Script::Simplified => c.tgh1, Script::Traditional => c.hant }
}

/// The candidates before the character at 1-based `rank` that are rarer by every known source
/// (`mine` = its reference and engine counts, None where not known): set aside, they give its fair rank.
fn no_claim<'a>(refs: &Refs, evidence: &Evidence, script: Script, typed: &'a Typed, rank: usize, mine: (Option<u32>, Option<u64>)) -> Vec<&'a str> {
    if mine == (None, None) {
        return Vec::new();
    }
    typed.candidates[..rank - 1].iter().map(String::as_str).filter(|text| {
        let mut it = text.chars();
        let (Some(x), None) = (it.next(), it.next()) else { return false };
        // A reference character whose count is not known keeps its place; one outside the reference
        // sets counts 0 there.
        let rarer_by_ref = match (mine.0, refs.get(x)) {
            (None, _) => true,
            (Some(m), None) => 0 < m,
            (Some(m), Some(r)) => !evidence.shares_form(x, script) && r.pinlu.as_ref().is_some_and(|p| p.values().sum::<u32>() < m),
        };
        rarer_by_ref && mine.1.is_none_or(|m| evidence.in_text(x, script).is_some_and(|n| n < m))
    }).collect()
}

pub fn check_a_d(refs: &Refs, evidence: &Evidence, reading_use: &ReadingUse, typist: &mut Typist, report: &mut Report) {
    report.declare("A", HEADER);
    report.declare("D", HEADER);
    let mut items = 0u64;
    for script in Script::ALL {
        for scheme in Scheme::ALL {
            for c in refs.chars.iter().filter(|c| in_set(c, script)) {
                let ch = c.ch.to_string();
                for (i, r) in c.readings(scheme, script).iter().enumerate() {
                    let customary = i == 0;
                    // A reading people use: counted by the frequency dictionary, or customary where the
                    // dictionary does not know the form.
                    let used = c.count(scheme, r).map_or(customary, |n| n > 0);
                    let used_alone = used && (customary || reading_use.share(script, c.ch, r) >= SECONDARY_MIN_SHARE);
                    for toned in [true, false] {
                        let Some(keys) = keys(scheme, r, toned) else {
                            report.add("D", Severity::S3, "D.unspellable", vec![
                                scheme.name().into(), script.name().into(), String::new(), ch.clone(),
                                r.numbered(), String::new(), String::new(), String::new(), String::new(), String::new(),
                            ]);
                            continue;
                        };
                        items += 1;
                        let typed = typist.typed(scheme, script, &keys);
                        let rank = typed.rank(&ch);
                        let by_ref = if evidence.shares_form(c.ch, script) { None }
                            else if toned { c.count(scheme, r) } else { c.count_sound(&r.sound) };
                        // Toneless keys of a sound already judged with another tone of this character.
                        if !toned && c.readings(scheme, script)[..i].iter().any(|x| x.sound == r.sound) {
                            continue;
                        }
                        // The corpus counts a written form, so it speaks for the customary reading only.
                        let by_engine = (customary || c.readings(scheme, script).len() == 1).then(|| evidence.in_text(c.ch, script)).flatten();
                        let aside = rank.map_or(Vec::new(), |n| no_claim(refs, evidence, script, &typed, n, (by_ref, by_engine)));
                        let fair = rank.map(|n| n - aside.len());
                        let row = |rank: Option<usize>| vec![
                            scheme.name().into(), script.name().into(), format!("{keys:?}"), ch.clone(), r.numbered(),
                            rank.map_or("-".into(), |r| r.to_string()), fair.map_or("-".into(), |r| r.to_string()),
                            format!("{}/{}", by_ref.map_or("-".into(), |n| n.to_string()), by_engine.map_or("-".into(), |n| n.to_string())),
                            typed.top(5), aside.join(" "),
                        ];
                        if let Some(at) = typed.refused {
                            report.add("D", Severity::S1, "D.key-refused", {
                                let mut f = row(rank);
                                f[2] = format!("{keys:?} refused at {at}");
                                f
                            });
                        }
                        report.hist(format!(
                            "A {} {} {} {}", scheme.name(), script.name(),
                            if toned { "toned" } else { "toneless" }, if customary { "customary" } else { "other" },
                        )).add(rank);
                        let owed = |used| if used { Severity::S1 } else { Severity::S2 };
                        let finding = match (rank, fair) {
                            (None, _) if toned => Some((owed(used), "A.unlisted")),
                            (Some(n), Some(fair)) if n > REACHABLE && fair <= REACHABLE => Some((owed(used_alone), "A.buried")),
                            (Some(n), Some(fair)) if n > REACHABLE && n > fair + PAGE => Some((Severity::S2, "A.late")),
                            _ => None,
                        };
                        if let Some((severity, kind)) = finding {
                            report.add("A", severity, kind, row(rank));
                        }
                    }
                }
            }
        }
    }
    report.numbers.insert("A.items".into(), items as f64);
    check_d_syllables(refs, typist, report);
}

/// D: every syllable of the 8,105 + 4,808 characters gives candidates, toned and toneless; `lve`
/// spelled `lue` (what most Pinyin keyboards accept) finds the same first candidate.
fn check_d_syllables(refs: &Refs, typist: &mut Typist, report: &mut Report) {
    let mut syllables: BTreeMap<Syllable, bool> = BTreeMap::new();
    for c in &refs.chars {
        for r in c.all_readings() {
            *syllables.entry(r.clone()).or_default() |= c.tgh1 || c.hant;
        }
    }
    for (r, common) in &syllables {
        for scheme in Scheme::ALL {
            for script in Script::ALL {
                for toned in [true, false] {
                    let Some(keys) = keys(scheme, r, toned) else { continue };
                    let typed = typist.typed(scheme, script, &keys);
                    if typed.candidates.is_empty() {
                        report.add("D", if *common { Severity::S1 } else { Severity::S2 }, "D.zero", vec![
                            scheme.name().into(), script.name().into(), format!("{keys:?}"), String::new(),
                            r.numbered(), "-".into(), String::new(), String::new(), String::new(), String::new(),
                        ]);
                    }
                }
            }
        }
        if let Some(rest) = r.sound.strip_prefix("lv").or_else(|| r.sound.strip_prefix("nv")) {
            if rest.starts_with('e') {
                let alt = format!("{}u{rest}", &r.sound[..1]);
                for script in Script::ALL {
                    let want = typist.typed(Scheme::Pinyin, script, &r.sound);
                    let got = typist.typed(Scheme::Pinyin, script, &alt);
                    if want.candidates.first() != got.candidates.first() {
                        report.add("D", Severity::S3, "D.ue-spelling", vec![
                            "pinyin".into(), script.name().into(), format!("{alt:?}"), String::new(), r.numbered(),
                            "-".into(), String::new(), String::new(), got.top(5), String::new(),
                        ]);
                    }
                }
            }
        }
    }
    report.numbers.insert("D.syllables".into(), syllables.len() as f64);
}

pub const E_HEADER: &str = "scheme\tscript\tkeys\tcandidate\trank\tcharacter\tstandard\tstandard_rank";

/// E over everything typed so far: a Traditional session never shows a Simplified-only character
/// (湿), and a Simplified session never a Traditional-only one whose Simplified form is in 通用规范汉字表
/// (濕; a character whose Simplified forms are all outside it has no standard Simplified spelling, so
/// showing it as is is right). Within the two reachable pages, a non-standard variant (not in the
/// script's standard list) never ranks above the standard form it stands for (溼 / 濕).
pub fn check_e(refs: &Refs, typist: &Typist, report: &mut Report) {
    report.declare("E", E_HEADER);
    // (script, candidate) → (rank, scheme, keys, character): one row per distinct candidate, best rank.
    let mut wrong: BTreeMap<(Script, String), (usize, Scheme, String, char)> = BTreeMap::new();
    let mut variant: BTreeMap<(Script, char, char), (usize, usize, Scheme, String)> = BTreeMap::new();
    for ((scheme, script, keys), typed) in typist.all() {
        for (i, text) in typed.candidates.iter().enumerate() {
            let bad = text.chars().find(|&ch| match script {
                Script::Traditional => refs.variants.simplified_only(ch),
                Script::Simplified => refs.variants.traditional_only(ch)
                    && !refs.get(ch).is_some_and(|r| r.tgh)
                    && refs.variants.simplified[&ch].iter().any(|&s| refs.get(s).is_some_and(|r| r.tgh)),
            });
            if let Some(ch) = bad {
                let e = wrong.entry((*script, text.clone())).or_insert((i + 1, *scheme, keys.clone(), ch));
                if i + 1 < e.0 { *e = (i + 1, *scheme, keys.clone(), ch); }
            }
            let mut it = text.chars();
            let (Some(ch), None) = (it.next(), it.next()) else { continue };
            if i >= REACHABLE { continue; }
            let standard = |c: char| refs.get(c).is_some_and(|r| match script {
                Script::Traditional => r.hant,
                Script::Simplified => r.tgh,
            });
            if standard(ch) { continue; }
            for &alt in refs.variants.alternates.get(&ch).into_iter().flatten() {
                if !standard(alt) { continue; }
                let alt_rank = typed.rank(&alt.to_string());
                if alt_rank.is_some_and(|r| r > i + 1) {
                    variant.entry((*script, ch, alt)).or_insert((i + 1, alt_rank.unwrap_or(0), *scheme, keys.clone()));
                }
            }
        }
    }
    for ((script, text), (rank, scheme, keys, ch)) in wrong {
        report.add("E", Severity::S2, "E.wrong-script", vec![
            scheme.name().into(), script.name().into(), format!("{keys:?}"), text, rank.to_string(), ch.to_string(),
            String::new(), String::new(),
        ]);
    }
    for ((script, ch, alt), (rank, alt_rank, scheme, keys)) in variant {
        report.add("E", Severity::S3, "E.variant-first", vec![
            scheme.name().into(), script.name().into(), format!("{keys:?}"), ch.to_string(), rank.to_string(),
            ch.to_string(), alt.to_string(), if alt_rank == 0 { "-".into() } else { alt_rank.to_string() },
        ]);
    }
}
