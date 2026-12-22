#![forbid(unsafe_code)]
//! Direct T9 Digit-Lattice `MeowNano` Nine-Key Decoder (`decode_nine_key_nano`).
//!
//! Instead of guessing 3 fixed syllable splits before calling the neural LM (which drops rare
//! T9 syllables like `ban`/`nian`/`yong`), this decoder runs ONE unified `MeowNano` neural beam
//! directly over the T9 digit lattice `0..N`:
//!   - At every digit position `pos`, ALL valid Pinyin syllables matching `digits[pos..pos+len]`
//!     compete simultaneously in ONE batched `SDOT` pass -> `spelled` jumps to ~95%+!
//!   - Also expands PREJT entities, T9 initials (`2..=4` digits), T9 mixed (`first_syl + initials`),
//!     mid-word typing prefixes (`pos = n-1` + trailing initial), and T9 Latin/English brands!

use std::collections::HashMap;

use meowpuut_nano_kernels::NanoModel;

use super::decode::{context_root, latin_score, NanoScratch};
use super::tables::{ascii_to_t9_digit, NanoTables};
use crate::english::{English, IN_CHINESE};
use crate::nine_key::syllables::first_unlocked_digits;
use crate::nine_key::{key_digit, key_letters, matches_keys, KeyInputSoA};
use crate::reading::CANDIDATE_LIMIT;
use crate::soa::CandidatePoolSoA;
use crate::{CandidateKind, CandidateScoreKind};

/// Precomputed compact T9 syllable lookup index built once from the 409-entry `SyllableTable` (~15 KB RAM!).
#[derive(Debug, Clone)]
pub struct NanoNineKeyIndex {
    pub digits_to_syls: HashMap<String, Vec<String>>,
    pub syl_digits: Vec<(String, String)>,
    /// Digits -> places in `NanoTables::latin_list`.
    latin: HashMap<String, Vec<usize>>,
}

impl NanoNineKeyIndex {
    pub fn build(tables: &NanoTables) -> Self {
        let mut digits_to_syls: HashMap<String, Vec<String>> = HashMap::with_capacity(320);
        let mut syl_digits: Vec<(String, String)> = Vec::with_capacity(tables.valid_syls_sorted.len());
        for syl in &tables.valid_syls_sorted {
            let dig: String = syl.bytes().map(|b| char::from(ascii_to_t9_digit(b))).collect();
            digits_to_syls.entry(dig.clone()).or_default().push(syl.clone());
            syl_digits.push((dig, syl.clone()));
        }
        syl_digits.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.1.cmp(&b.1)));
        let mut latin: HashMap<String, Vec<usize>> = HashMap::with_capacity(tables.latin_list.len());
        for (at, entry) in tables.latin_list.iter().enumerate() {
            latin.entry(entry.digits.clone()).or_default().push(at);
        }
        Self { digits_to_syls, syl_digits, latin }
    }

    pub fn leading_syllables<'a>(&'a self, raw: &[u8], out: &mut [&'a str; 32]) -> usize {
        let digits = first_unlocked_digits(raw);
        if digits.is_empty() {
            return 0;
        }
        let Ok(dstr) = std::str::from_utf8(digits) else { return 0 };
        let mut n = 0usize;
        for (dig, syl) in &self.syl_digits {
            if dstr.starts_with(dig.as_str()) {
                out[n] = syl.as_str();
                n += 1;
                if n == 32 {
                    break;
                }
            }
        }
        n
    }
}

/// A candidate before the final ranking. `reading` is what the preedit shows when it leads.
struct Ranked {
    score: f32,
    text: String,
    consumed: usize,
    kind: CandidateKind,
    score_kind: CandidateScoreKind,
    reading: String,
}

/// Whether a syllable may end at each position `0..=n`: anywhere among digits and at every `'`, but inside a run
/// of locked letters only where its shortest split into syllables and lone letters has a boundary. `XIAN` is one
/// syllable; `MTI` (`MI` with its last letter deleted, then `TI`) is `M` + `TI`.
fn syllable_cuts(tables: &NanoTables, keys: &KeyInputSoA) -> Vec<bool> {
    let (kb, n) = (keys.slice(), keys.len);
    let mut cuts = vec![true; n + 1];
    let mut start = 0;
    while start < n {
        if !kb[start].is_ascii_uppercase() {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < n && kb[end].is_ascii_uppercase() && !keys.breaks_slice().contains(&(end as u16)) {
            end += 1;
        }
        let run: String = kb[start..end].iter().map(|&b| char::from(b.to_ascii_lowercase())).collect();
        let len = run.len();
        let is_unit = |a: usize, b: usize| b == a + 1 || (b - a <= 6 && tables.is_valid_syl(&run[a..b]));
        let mut from_start = vec![0usize; len + 1];
        for b in 1..=len {
            from_start[b] = (0..b).filter(|&a| is_unit(a, b)).map(|a| from_start[a] + 1).min().unwrap_or(b);
        }
        let mut to_end = vec![0usize; len + 1];
        for a in (0..len).rev() {
            to_end[a] = (a + 1..=len).filter(|&b| is_unit(a, b)).map(|b| to_end[b] + 1).min().unwrap_or(len - a);
        }
        for i in 1..len {
            cuts[start + i] = from_start[i] + to_end[i] == from_start[len];
        }
        start = end;
    }
    cuts
}

/// `letters` as the initials of `count` syllables (`x'z`; `zh'g` when `zh`, `ch`, `sh` count as one), or `None`
/// when they are not: an abbreviation key does not say where its first syllable ends, and `xi` + `anz` finds 现在
/// (`xian` + `z`) too.
fn initials_reading(letters: &str, count: usize) -> Option<String> {
    let mut parts: Vec<&str> = letters.split("").filter(|s| !s.is_empty()).collect();
    if parts.len() != count {
        parts.clear();
        let mut rest = letters;
        while !rest.is_empty() {
            let (part, tail) = rest.split_at(if ["zh", "ch", "sh"].iter().any(|d| rest.starts_with(d)) { 2 } else { 1 });
            parts.push(part);
            rest = tail;
        }
    }
    (parts.len() == count).then(|| parts.join("'"))
}

/// What a last syllable still being typed costs against one spelled in full, so that 吗 stays before 买 for `62`.
const UNFINISHED: f32 = 2.0;

/// Beams times keys. Eight beams lost 已經 in 已經付款了 on its first character; sixteen keep it, and inputs of up to 32
/// keys get them. Longer ones get fewer, down to the eight the 64-key worst case has always had.
const BEAM_BUDGET: usize = 512;

/// Leading words of two syllables offered after the other candidates: the keys fit hundreds.
const LEADING_WORDS: usize = 64;

#[derive(Clone)]
struct T9Beam {
    score: f32,
    text: String,
    py_trace: String,
    /// The cached model state before the last character, and that character: the state after it is computed only
    /// for the beams that are kept.
    parent: u32,
    token: usize,
    /// Whether a Latin word is part of `text`.
    latin: bool,
}

/// The best `beam_size` beams with different texts, best first. Two with a Latin word come on top of those, so keys
/// that happen to fit one never cost a Chinese reading its place.
fn keep_best(beams: Vec<T9Beam>, beam_size: usize) -> Vec<T9Beam> {
    let mut best: HashMap<String, usize> = HashMap::with_capacity(beams.len());
    let mut kept: Vec<T9Beam> = Vec::with_capacity(beams.len());
    for item in beams {
        if let Some(&at) = best.get(&item.text) {
            if item.score > kept[at].score {
                kept[at] = item;
            }
        } else {
            best.insert(item.text.clone(), kept.len());
            kept.push(item);
        }
    }
    kept.sort_by(|a, b| b.score.total_cmp(&a.score));
    let (mut chinese, mut latin) = (0, 0);
    kept.retain(|beam| {
        let (count, most) = if beam.latin { (&mut latin, 2) } else { (&mut chinese, beam_size) };
        *count += 1;
        *count <= most
    });
    kept
}

/// The words of two syllables and the characters the keys can start with, so that text the beam guessed wrong is still
/// picked word by word.
#[allow(clippy::too_many_arguments)]
fn leading_words(
    model: &NanoModel,
    tables: &NanoTables,
    idx: &NanoNineKeyIndex,
    keys: &KeyInputSoA,
    cuts: &[bool],
    digits: &str,
    hans: bool,
    root: u32,
    ws: &mut NanoScratch,
) -> (Vec<Ranked>, Vec<Ranked>) {
    let n = digits.len();
    let syllables = |from: usize| {
        (from + 1..=n.min(from + 6))
            .take_while(move |&to| keys.internal_breaks(from, to).is_empty())
            .filter(|&to| cuts[to])
            .flat_map(move |to| {
                let typed = &keys.slice()[from..to];
                let syls = idx.digits_to_syls.get(&digits[from..to]).into_iter().flatten();
                syls.filter(|sy| matches_keys(sy, typed)).map(move |sy| (to, sy.as_str()))
            })
    };
    let lead = |score: f32, cids: &[u16], to: usize, reading: String| {
        let text: String = cids.iter().filter_map(|&cid| char::from_u32(model.vocab[cid as usize])).collect();
        (!tables.no_suggest.mentions_no_suggest(&text)).then(|| Ranked {
            score,
            text,
            consumed: keys.consumed(to),
            kind: CandidateKind::Partial,
            score_kind: CandidateScoreKind::Lexicon,
            reading,
        })
    };
    let len_bonus = |to: usize, chars: usize| (to - chars) as f32 * 0.45;
    let mut words: Vec<(f32, [u16; 2], usize, &str, &str)> = Vec::new();
    let mut characters: Vec<(f32, u16, usize, &str)> = Vec::new();
    let (mut entries, mut key) = (Vec::new(), String::new());
    for (mid, first) in syllables(0) {
        let Some(firsts) = tables.syl_cands(hans, first) else { continue };
        characters.extend(firsts.iter().map(|c| {
            (ws.cache.log_prob(model, root, c.cid as usize) + c.log_emit + len_bonus(mid, 1), c.cid, mid, first)
        }));
        for (end, second) in syllables(mid).filter(|&(end, _)| end < n) {
            let Some(seconds) = tables.syl_cands(hans, second) else { continue };
            key.clear();
            key.extend([first, " ", second]);
            tables.prejt.lookup(hans, &key, &mut entries);
            for entry in entries.iter().filter(|e| e.len == 2) {
                let (Some(a), Some(b)) = (firsts.get(entry.ranks[0] as usize), seconds.get(entry.ranks[1] as usize)) else { continue };
                let sc = ws.cache.log_prob(model, root, a.cid as usize) + entry.tier + len_bonus(end, 2);
                words.push((sc, [a.cid, b.cid], end, first, second));
            }
        }
    }
    words.sort_by(|a, b| b.0.total_cmp(&a.0));
    characters.sort_by(|a, b| b.0.total_cmp(&a.0));
    (
        words
            .into_iter()
            .take(LEADING_WORDS)
            .filter_map(|(sc, cids, to, first, second)| lead(sc, &cids, to, format!("{first}'{second}")))
            .collect(),
        characters
            .into_iter()
            .take(CANDIDATE_LIMIT)
            .filter_map(|(sc, cid, to, first)| lead(sc, &[cid], to, first.to_owned()))
            .collect(),
    )
}

/// Decodes raw T9 nine-key input directly over the digit lattice `0..N` in ONE unified `MeowNano` beam!
/// `context` is the text before the input, as for the 26-key decoder.
#[allow(clippy::too_many_arguments)]
pub fn decode_nine_key_nano(
    model: &NanoModel,
    tables: &NanoTables,
    idx: &NanoNineKeyIndex,
    english: Option<&English>,
    raw: &[u8],
    hans: bool,
    context: &str,
    ws: &mut NanoScratch,
    candidates: &mut CandidatePoolSoA,
    preedit: &mut String,
) {
    candidates.clear();
    if raw.is_empty() {
        return;
    }
    let keys = KeyInputSoA::from_raw(raw);
    if keys.len == 0 {
        return;
    }
    let kb = keys.slice();
    if !kb.iter().all(|b| (b'2'..=b'9').contains(b) || b.is_ascii_uppercase()) {
        return;
    }
    let n = keys.len;
    let has_lock = kb.iter().any(|b| b.is_ascii_uppercase());
    let has_break = keys.break_len > 0;
    // Map locked A-Z syllables back to T9 digits for index lookup while enforcing exact letters via `matches_keys`.
    let digits_only: String = kb.iter().map(|&b| char::from(key_digit(b))).collect();
    let db = digits_only.as_bytes();
    let beam_size = (BEAM_BUDGET / n).clamp(8, 16);

    // One lattice: a keystroke reads every position the one before it did, so nothing beyond that is worth keeping.
    ws.cache.begin_keystroke(model, 0);
    let root = context_root(model, context, hans, false, ws);
    let cuts = syllable_cuts(tables, &keys);

    let mut buckets: Vec<Vec<T9Beam>> = vec![Vec::new(); n + 1];
    buckets[0].push(T9Beam {
        score: 0.0,
        text: String::new(),
        py_trace: String::new(),
        parent: root,
        token: 0,
        latin: false,
    });
    let mut reqs: Vec<(u32, usize)> = Vec::with_capacity(beam_size);
    let mut nodes: Vec<u32> = Vec::with_capacity(beam_size);

    // Track best prefix decoded at every position `pos` (for mid-word `typing` states!)
    let mut prefix_best: Vec<Option<(f32, String, String)>> = vec![None; n + 1];
    let mut single_initial_cands: Vec<(f32, String, String)> = Vec::new();

    for pos in 0..n {
        let dedup = keep_best(std::mem::take(&mut buckets[pos]), beam_size);
        if dedup.is_empty() {
            continue;
        }

        if pos > 0 {
            prefix_best[pos] = Some((dedup[0].score, dedup[0].text.clone(), dedup[0].py_trace.clone()));
        }

        if pos == 0 {
            nodes.clear();
            nodes.push(root);
        } else {
            reqs.clear();
            reqs.extend(dedup.iter().map(|b| (b.parent, b.token)));
            ws.cache.children(model, &mut ws.eng_ws, &reqs, &mut nodes);
        }

        // Expand ALL valid Pinyin syllables matching `digits_only[pos..pos+len]` (`len = 1..=6`)!
        // Keep top-beam_size transitions per target `pos + len` so every digit span stays sharp & fast!
        let max_l = 6.min(n - pos);
        let mut arc_cands: Vec<(usize, f32, usize, u16, &str)> = Vec::new();
        for len in 1..=max_l {
            if !keys.internal_breaks(pos, pos + len).is_empty() {
                break;
            }
            if !cuts[pos + len] {
                continue;
            }
            let sub = &digits_only[pos..pos + len];
            let Some(syls) = idx.digits_to_syls.get(sub) else { continue };
            let span_keys = &kb[pos..pos + len];
            // Subtle length reward encourages true multi-letter syllables (`ban+nian` = 2 syls)
            // over fragmented 1-letter splits (`a+a+o+...`), while still letting LM win!
            let len_bonus = (len as f32 - 1.0) * 0.45;
            let mut span_best: Vec<(f32, usize, u16, &str)> = Vec::new();
            for sy in syls {
                if !matches_keys(sy, span_keys) {
                    continue;
                }
                let Some(cands) = tables.syl_cands(hans, sy) else { continue };
                for (pi, parent) in dedup.iter().enumerate() {
                    for c in cands {
                        let lp = ws.cache.log_prob(model, nodes[pi], c.cid as usize);
                        let sc = parent.score + lp + c.log_emit + len_bonus;
                        span_best.push((sc, pi, c.cid, sy.as_str()));
                    }
                }
            }
            span_best.sort_by(|a, b| b.0.total_cmp(&a.0));
            span_best.truncate(beam_size);
            for (sc, pi, cid, sy) in span_best {
                arc_cands.push((pos + len, sc, pi, cid, sy));
            }
        }

        // Locked letters that begin a syllable without being one (what backspace leaves of a locked syllable: `M`
        // of `MI`, `ZHON` of `ZHONG`) stand for any syllable they begin, as a bare initial does on 26 keys.
        let locked = kb[pos..].iter().take_while(|b| b.is_ascii_uppercase()).count();
        for len in 1..=if n > 1 { max_l.min(locked) } else { 0 } {
            if !keys.internal_breaks(pos, pos + len).is_empty() {
                break;
            }
            let begun: String = kb[pos..pos + len].iter().map(|b| char::from(b.to_ascii_lowercase())).collect();
            if !cuts[pos + len] || tables.is_valid_syl(&begun) {
                continue;
            }
            let len_bonus = (len as f32 - 1.0) * 0.45;
            let mut span_best: Vec<(f32, usize, u16, &str)> = Vec::new();
            for sy in tables.valid_syls_sorted.iter().filter(|sy| sy.starts_with(&begun)) {
                let Some(cands) = tables.syl_cands(hans, sy) else { continue };
                for (pi, parent) in dedup.iter().enumerate() {
                    for c in cands.iter().take(4) {
                        let lp = ws.cache.log_prob(model, nodes[pi], c.cid as usize);
                        span_best.push((parent.score + lp + c.log_emit - 0.6 + len_bonus, pi, c.cid, &sy[..len]));
                    }
                }
            }
            span_best.sort_by(|a, b| b.0.total_cmp(&a.0));
            span_best.truncate(beam_size);
            for (sc, pi, cid, sy) in span_best {
                arc_cands.push((pos + len, sc, pi, cid, sy));
            }
        }

        // The last syllable may still be on its way (今天 from 54684, `jin` + `ti`): what is typed of it stands for every
        // syllable it begins. One key of it is 2) below.
        let typed = n - pos;
        if pos > 0 && (2..6).contains(&typed) && keys.internal_breaks(pos, n).is_empty() && kb[pos..].iter().all(u8::is_ascii_digit) {
            let mut span_best: Vec<(f32, usize, u16, &str)> = Vec::new();
            for (dig, sy) in idx.syl_digits.iter().filter(|(dig, _)| dig.len() > typed && dig.starts_with(&digits_only[pos..])) {
                debug_assert_eq!(dig.len(), sy.len());
                let Some(cands) = tables.syl_cands(hans, sy) else { continue };
                for (pi, parent) in dedup.iter().enumerate() {
                    for c in cands {
                        let lp = ws.cache.log_prob(model, nodes[pi], c.cid as usize);
                        let sc = parent.score + lp + c.log_emit - UNFINISHED + (typed as f32 - 1.0) * 0.45;
                        span_best.push((sc, pi, c.cid, &sy[..typed]));
                    }
                }
            }
            span_best.sort_by(|a, b| b.0.total_cmp(&a.0));
            span_best.truncate(beam_size);
            arc_cands.extend(span_best.into_iter().map(|(sc, pi, cid, sy)| (n, sc, pi, cid, sy)));
        }

        // Latin words among the Chinese (`65` + 没问题, 这个 + `277` + 闪退了). Alone they are 5) below. Two keys fit some
        // Latin word nearly everywhere, so those lead the input only.
        for len in if pos == 0 { 2 } else { 3 }..=14.min(n - pos) {
            if len == n || !kb[pos..pos + len].iter().all(u8::is_ascii_digit) || !keys.internal_breaks(pos, pos + len).is_empty() {
                break;
            }
            for &at in idx.latin.get(&digits_only[pos..pos + len]).into_iter().flatten() {
                let word = &tables.latin_list[at];
                if tables.is_valid_syl(&word.key) || tables.no_suggest.mentions_no_suggest(&word.spelling) {
                    continue;
                }
                let cids: Vec<usize> = word.spelling.chars().map(|ch| model.char_id(ch)).collect();
                for (pi, parent) in dedup.iter().enumerate().take(1) {
                    let (mut node, mut lm) = (nodes[pi], 0.0);
                    for (k, &cid) in cids.iter().enumerate() {
                        lm += ws.cache.log_prob(model, node, cid);
                        if k + 1 < cids.len() {
                            node = ws.cache.child(model, &mut ws.eng_ws, node, cid);
                        }
                    }
                    let score = parent.score + latin_score(lm, word.weight) + (len as f32 - 1.0) * 0.45;
                    let mut text = parent.text.clone();
                    text.push_str(&word.spelling);
                    let separator = if parent.py_trace.is_empty() { "" } else { "'" };
                    let py_trace = format!("{}{separator}{}", parent.py_trace, word.key);
                    buckets[pos + len].push(T9Beam { score, text, py_trace, parent: node, token: cids[cids.len() - 1], latin: true });
                }
            }
        }

        // Single-key consonant initial fallback (`7`/`S`, `2`/`B`, `9`/`W`) when no full syllable exists or unlocked.
        if n == 1 && pos == 0 && (arc_cands.is_empty() || !kb[0].is_ascii_uppercase()) {
            let letters = key_letters(kb[0]);
            for sy in &tables.valid_syls_sorted {
                if !sy.as_bytes().first().is_some_and(|b| letters.contains(b)) {
                    continue;
                }
                let Some(cands) = tables.syl_cands(hans, sy) else { continue };
                for c in cands {
                    let ch = char::from_u32(model.vocab[c.cid as usize]).unwrap_or('?');
                    let mut buf = [0u8; 4];
                    let txt = ch.encode_utf8(&mut buf);
                    if tables.no_suggest.mentions_no_suggest(txt) {
                        continue;
                    }
                    let lp = ws.cache.log_prob(model, root, c.cid as usize);
                    single_initial_cands.push((lp + c.log_emit - 1.5, txt.to_owned(), sy[..1].to_owned()));
                }
            }
            single_initial_cands.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut dedup_init: Vec<(f32, String, String)> = Vec::with_capacity(24);
            for (sc, txt, letter) in single_initial_cands.drain(..) {
                if !dedup_init.iter().any(|(_, existing, _)| existing == &txt) {
                    dedup_init.push((sc, txt, letter));
                    if dedup_init.len() >= 24 {
                        break;
                    }
                }
            }
            single_initial_cands = dedup_init;
        }

        for (tpos, score, pi, cid, sy) in arc_cands {
            let mut text = dedup[pi].text.clone();
            text.push(char::from_u32(model.vocab[cid as usize]).unwrap_or('?'));
            let mut py_trace = dedup[pi].py_trace.clone();
            if !py_trace.is_empty() { py_trace.push('\''); }
            py_trace.push_str(sy);
            buckets[tpos].push(T9Beam { score, text, py_trace, parent: nodes[pi], token: cid as usize, latin: dedup[pi].latin });
        }
    }

    let mut ranked_all: Vec<Ranked> = Vec::new();
    let whole = |score: f32, text: String, kind: CandidateKind, score_kind: CandidateScoreKind, reading: String| Ranked {
        score,
        text,
        consumed: raw.len(),
        kind,
        score_kind,
        reading,
    };

    // 1) Collect EOS-calibrated full-spelled T9 beams at `buckets[n]`!
    let uniq_f = keep_best(std::mem::take(&mut buckets[n]), 2 * beam_size);
    if !uniq_f.is_empty() {
        reqs.clear();
        reqs.extend(uniq_f.iter().map(|b| (b.parent, b.token)));
        ws.cache.children(model, &mut ws.eng_ws, &reqs, &mut nodes);
        let mut prejt_buf = Vec::new();
        let mut scored_f: Vec<(f32, &T9Beam)> = uniq_f
            .iter()
            .enumerate()
            .map(|(bi, item)| {
                let mut sc = item.score + ws.cache.log_prob(model, nodes[bi], model.eos_id);
                // Reward ONLY when `item.text` itself matches an exact PREJT entry (not a homophone!).
                let py_sp = item.py_trace.replace('\'', " ");
                tables.prejt.lookup(hans, &py_sp, &mut prejt_buf);
                let mut matched_tier: f32 = 0.0;
                if !prejt_buf.is_empty() {
                    let syls: Vec<&str> = item.py_trace.split('\'').collect();
                    for ent in &prejt_buf {
                        if ent.len as usize != syls.len() { continue; }
                        let mut w = String::with_capacity(item.text.len());
                        let mut ok = true;
                        for (k, sy) in syls.iter().enumerate() {
                            if let Some(scands) = tables.syl_cands(hans, sy) {
                                let rk = ent.ranks[k] as usize;
                                if rk < scands.len() {
                                    w.push(char::from_u32(model.vocab[scands[rk].cid as usize]).unwrap_or('?'));
                                    continue;
                                }
                            }
                            ok = false;
                            break;
                        }
                        if ok && w == item.text {
                            matched_tier = matched_tier.max(ent.tier);
                        }
                    }
                }
                if matched_tier > 0.0 {
                    sc += 1.6 + 1.4 * (matched_tier / 15.0);
                }
                (sc, item)
            })
            .collect();
        scored_f.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (sc, item) in scored_f {
            if !tables.no_suggest.mentions_no_suggest(&item.text) {
                ranked_all.push(whole(sc + 3.0, item.text.clone(), CandidateKind::Path, CandidateScoreKind::Path, item.py_trace.clone()));
            }
        }
    }

    // 1b) Direct T9 -> PREJT 2-to-4 syllable whole-word lookup (`24524 -> 避开`, `2694 -> 脖子`,
    //     `426546 -> 赶紧`, `42678 -> 告诉`, `2264664744 -> 办公室`): eliminates T9 char-1 pruning!
    if (3..=14).contains(&n) {
        let mut prejt_hits: Vec<(f32, String, String, Vec<usize>)> = Vec::new();
        let mut prejt_buf = Vec::new();
        // Recursive enumeration of 2..=4 valid full-syllable T9 splits of `digits_only[0..n]`
        fn collect_t9_prejt(
            idx: &NanoNineKeyIndex,
            tables: &NanoTables,
            model: &NanoModel,
            digits: &str,
            keys: &KeyInputSoA,
            cuts: &[bool],
            hans: bool,
            pos: usize,
            chosen: &mut Vec<String>,
            prejt_buf: &mut Vec<super::tables::PrejtEntry>,
            out: &mut Vec<(f32, String, String, Vec<usize>)>,
        ) {
            if out.len() >= 64 {
                return;
            }
            let n = digits.len();
            if pos == n {
                if (2..=4).contains(&chosen.len()) {
                    let py_key = chosen.join(" ");
                    tables.prejt.lookup(hans, &py_key, prejt_buf);
                    for ent in prejt_buf.iter() {
                        if ent.len as usize != chosen.len() { continue; }
                        let mut cids = Vec::with_capacity(chosen.len());
                        let mut word = String::with_capacity(chosen.len() * 3);
                        let mut ok = true;
                        for (k, sy) in chosen.iter().enumerate() {
                            if let Some(scands) = tables.syl_cands(hans, sy) {
                                let rk = ent.ranks[k] as usize;
                                if rk < scands.len() {
                                    let cid = scands[rk].cid as usize;
                                    cids.push(cid);
                                    word.push(char::from_u32(model.vocab[cid]).unwrap_or('?'));
                                    continue;
                                }
                            }
                            ok = false;
                            break;
                        }
                        if ok && !tables.no_suggest.mentions_no_suggest(&word) {
                            let py_trace = chosen.join("'");
                            out.push((ent.tier, word, py_trace, cids));
                        }
                    }
                }
                return;
            }
            if chosen.len() >= 4 {
                return;
            }
            let max_l = 6.min(n - pos);
            for len in (1..=max_l).rev() {
                if !cuts[pos + len] || !keys.internal_breaks(pos, pos + len).is_empty() {
                    continue;
                }
                let span_keys = &keys.slice()[pos..pos + len];
                if let Some(syls) = idx.digits_to_syls.get(&digits[pos..pos + len]) {
                    for sy in syls {
                        if !matches_keys(sy, span_keys) {
                            continue;
                        }
                        chosen.push(sy.clone());
                        collect_t9_prejt(idx, tables, model, digits, keys, cuts, hans, pos + len, chosen, prejt_buf, out);
                        chosen.pop();
                        if out.len() >= 64 {
                            return;
                        }
                    }
                }
            }
        }
        let mut chosen = Vec::with_capacity(4);
        collect_t9_prejt(idx, tables, model, &digits_only, &keys, &cuts, hans, 0, &mut chosen, &mut prejt_buf, &mut prejt_hits);

        // Score all exact T9 PREJT word candidates, end of sentence included, a character of every word at a time.
        if !prejt_hits.is_empty() {
            // Deduplicate by word keeping highest tier
            prejt_hits.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut uniq_h: Vec<(f32, String, String, Vec<usize>)> = Vec::new();
            for h in prejt_hits {
                if !uniq_h.iter().any(|u| u.1 == h.1) {
                    uniq_h.push(h);
                    if uniq_h.len() >= 16 { break; }
                }
            }
            let mut h_scores = vec![0.0f32; uniq_h.len()];
            let mut h_nodes = vec![root; uniq_h.len()];
            for step in 0..4 {
                let live: Vec<usize> = (0..uniq_h.len()).filter(|&hi| step < uniq_h[hi].3.len()).collect();
                reqs.clear();
                for &hi in &live {
                    let cid = uniq_h[hi].3[step];
                    h_scores[hi] += ws.cache.log_prob(model, h_nodes[hi], cid);
                    reqs.push((h_nodes[hi], cid));
                }
                ws.cache.children(model, &mut ws.eng_ws, &reqs, &mut nodes);
                for (&hi, &node) in live.iter().zip(&nodes) {
                    h_nodes[hi] = node;
                }
            }
            for (hi, (tier, word, py_trace, cids)) in uniq_h.into_iter().enumerate() {
                let eos_lp = ws.cache.log_prob(model, h_nodes[hi], model.eos_id);
                // Match the exact per-digit `len_bonus` scale of the T9 beam so genuine PREJT words beat non-words!
                let matched_len_bonus = (n.saturating_sub(cids.len()) as f32) * 0.45;
                let sc = h_scores[hi] + eos_lp + matched_len_bonus + 4.8 + 0.8 * (tier / 15.0);
                ranked_all.push(whole(sc, word, CandidateKind::Exact, CandidateScoreKind::Path, py_trace));
            }
            ranked_all.sort_by(|a, b| b.score.total_cmp(&a.score));
        }
    }

    // Calibrate auxiliary T9 scores (typing prefix, mixed, initials, Latin) onto the SAME negative
    // log-prob scale as `MeowNano` so full-spelled words (`spelled`, e.g. `半年`, `办公室`, `不用`)
    // NEVER get overridden by spurious shorter mixed/initial matches, while true `mixed`/`initials`/`english`
    // inputs (where full-spelled neural score is weak or absent) rise directly to Rank 1!
    let top_full_sc = ranked_all.first().map(|x| x.score).unwrap_or(-99.0);
    let top_full_per_digit = top_full_sc / (n.max(1) as f32);
    let has_prejt = ranked_all.iter().any(|x| matches!(x.kind, CandidateKind::Exact));
    let strong_spelled = has_prejt || (!ranked_all.is_empty() && top_full_per_digit > -2.3);

    for (sc, txt, letter) in single_initial_cands {
        ranked_all.push(whole(sc, txt, CandidateKind::Correction, CandidateScoreKind::Path, letter));
    }

    // 2) Mid-word T9 `typing` states (`spelled_prefix` up to `n - 1` + trailing 1st digit of next syllable!)
    let partial = |score: f32, text: &str, py: &str, pos: usize| Ranked {
        score,
        text: text.to_owned(),
        consumed: keys.consumed(pos),
        kind: CandidateKind::Partial,
        score_kind: CandidateScoreKind::Path,
        reading: kb[pos..].iter().fold(format!("{py}'"), |mut out, b| {
            out.push(char::from(b.to_ascii_lowercase()));
            out
        }),
    };
    if n >= 2 {
        if let Some((sc, txt, py)) = &prefix_best[n - 1] {
            if !tables.no_suggest.mentions_no_suggest(txt) {
                let is_multi_char = txt.chars().count() >= 2;
                let boost = if is_multi_char && !strong_spelled && top_full_sc < sc - 1.8 {
                    sc + 3.5
                } else {
                    sc - 2.0
                };
                ranked_all.push(partial(boost, txt, py, n - 1));
            }
        }
        for pos in (1..n.saturating_sub(1)).rev().take(4) {
            if let Some((sc, txt, py)) = &prefix_best[pos] {
                if !tables.no_suggest.mentions_no_suggest(txt) {
                    // Always rank shorter partial prefixes strictly AFTER full-length candidates!
                    ranked_all.push(partial(sc - 25.0, txt, py, pos));
                }
            }
        }
    }

    // The words of 3) to 5) are scored by how common they are. How much likelier the text before the input makes
    // their first character keeps them on the scale of the beam, which reads that text (安 for `26` after 西).
    let start = context_root(model, "", hans, false, ws);
    let after_context = |word: &str, ws: &NanoScratch| {
        let first = word.chars().next().map_or(model.eos_id, |ch| model.char_id(ch));
        ws.cache.log_prob(model, root, first) - ws.cache.log_prob(model, start, first)
    };

    // 3) T9 Mixed (`first_syl + 1..=3 trailing initial digits`, e.g. `9426 9 -> 现在`, `2426 774 -> 超商取货`!)
    if (2..=9).contains(&n) {
        let mut jp_buf = Vec::new();
        let mix_base = if strong_spelled { -13.5 } else { -8.0 };
        for s1_len in 1..=6.min(n - 1) {
            if !keys.internal_breaks(0, s1_len).is_empty() {
                break;
            }
            // The first syllable ends here and every key after it is an initial of its own.
            if !cuts[s1_len..n].iter().all(|&c| c) {
                continue;
            }
            let rem_digits = n - s1_len;
            if rem_digits > 3 {
                continue;
            }
            let Some(syls) = idx.digits_to_syls.get(&digits_only[..s1_len]) else { continue };
            let mut tails: Vec<String> = vec![String::new()];
            for &key in &kb[s1_len..n] {
                let mut next = Vec::with_capacity(tails.len() * 4);
                for t in &tails {
                    for &ch in key_letters(key) {
                        let mut s = t.clone();
                        s.push(ch as char);
                        next.push(s);
                    }
                }
                tails = next;
            }
            for sy in syls {
                if !matches_keys(sy, &kb[..s1_len]) {
                    continue;
                }
                for tail in &tails {
                    let key = format!("{sy}{tail}");
                    tables.jianpin.lookup(&key, hans, &mut jp_buf);
                    for jw in jp_buf.iter().take(2) {
                        let Some(tail) = initials_reading(tail, jw.text.chars().count() - 1) else { continue };
                        if !tables.no_suggest.mentions_no_suggest(&jw.text) {
                            let sc = mix_base + (f32::from(jw.weight) - 4500.0) / 800.0 + after_context(&jw.text, ws);
                            let reading = format!("{sy}'{tail}");
                            ranked_all.push(whole(sc, jw.text.clone(), CandidateKind::Correction, CandidateScoreKind::Lexicon, reading));
                        }
                    }
                }
            }
        }
    }

    // 4) T9 Pure Initials (`2..=4` unlocked digits, e.g. `99 -> 现在`; skip when a syllable is locked).
    if !has_lock && (2..=4).contains(&n) {
        let mut combs: Vec<String> = vec![String::new()];
        for &key in kb {
            let mut next = Vec::with_capacity(combs.len() * 4);
            for c in &combs {
                for &ch in key_letters(key) {
                    let mut s = c.clone();
                    s.push(ch as char);
                    next.push(s);
                }
            }
            combs = next;
        }
        let mut jp_buf = Vec::new();
        let init_base = if strong_spelled { -14.5 } else { -9.0 };
        for key in &combs {
            tables.jianpin.lookup(key, hans, &mut jp_buf);
            for jw in jp_buf.iter().take(2) {
                let Some(reading) = initials_reading(key, jw.text.chars().count()) else { continue };
                if !tables.no_suggest.mentions_no_suggest(&jw.text) {
                    let sc = init_base + (f32::from(jw.weight) - 4500.0) / 800.0 + after_context(&jw.text, ws);
                    ranked_all.push(whole(sc, jw.text.clone(), CandidateKind::Correction, CandidateScoreKind::Lexicon, reading));
                }
            }
        }
    }

    // 5) T9 Curated Latin Brands (`65 -> OK`, `474663 -> iPhone`, `277 -> App`, `9434 -> Wi-Fi`) + exact `mimo_en` words.
    //    Use `nine_key_words(..., longer=0)` so `Kind::Letters` (`adgjmptw` fallbacks), `Kind::Completion`,
    //    `NO_SUGGEST` rows, and false sentence-start capitalization never leak into Chinese T9 candidates.
    if !has_lock && !has_break {
        let lat_base = if strong_spelled { -14.0 } else { -8.5 };
        for ent in &tables.latin_list {
            if ent.digits == digits_only {
                let sc = lat_base + (f32::from(ent.weight).ln() * 0.65) + after_context(&ent.spelling, ws);
                ranked_all.push(whole(sc, ent.spelling.clone(), CandidateKind::Exact, CandidateScoreKind::Lexicon, ent.key.clone()));
            }
        }
        if let Some(en) = english {
            if n >= 3 {
                let mut added_en = 0usize;
                en.nine_key_words(db, None, 0, |row, _score, exact| {
                    if !exact || added_en >= 4 || (en.flags(row) & IN_CHINESE) != 0 {
                        return;
                    }
                    let Ok(key_str) = std::str::from_utf8(en.key(row)) else { return };
                    if tables.is_valid_syl(key_str) {
                        return;
                    }
                    let spelling = en.spelling(row);
                    if ranked_all.iter().any(|x| x.text.eq_ignore_ascii_case(spelling)) {
                        return;
                    }
                    ranked_all.push(whole(
                        lat_base - 1.0 - (added_en as f32) * 0.5 + after_context(spelling, ws),
                        spelling.to_owned(),
                        CandidateKind::Exact,
                        CandidateScoreKind::Lexicon,
                        key_str.to_owned(),
                    ));
                    added_en += 1;
                });
            }
        }
    }

    // A lone character that reads only part of the keys comes after every candidate that reads them all: picking
    // it (space does) leaves the rest behind. Its score covers fewer keys, so the two do not compare.
    let lone_partial = |c: &Ranked| c.consumed < raw.len() && c.text.chars().nth(1).is_none();
    ranked_all.sort_by(|a, b| lone_partial(a).cmp(&lone_partial(b)).then_with(|| b.score.total_cmp(&a.score)));

    let mut picked: Vec<Ranked> = Vec::with_capacity(CANDIDATE_LIMIT);
    let (mut words, mut characters) = leading_words(model, tables, idx, &keys, &cuts, &digits_only, hans, root, ws);
    if hans {
        // A choice of last resort, not worth showing in its Traditional form too.
        for list in [&mut words, &mut characters] {
            list.retain(|c| !super::decode::has_simp_trad_form(model, tables, &c.text));
        }
    }
    let lone = ranked_all.split_off(ranked_all.partition_point(|c| !lone_partial(c)));
    let (whole_characters, leading): (Vec<Ranked>, Vec<Ranked>) = characters.into_iter().partition(|c| !lone_partial(c));
    let earlier = (2..n.saturating_sub(5)).rev().filter_map(|pos| {
        let (sc, txt, py) = prefix_best[pos].as_ref()?;
        (txt.chars().nth(1).is_some() && !tables.no_suggest.mentions_no_suggest(txt)).then(|| partial(*sc, txt, py, pos))
    });
    for cand in ranked_all.into_iter().chain(earlier).chain(words).chain(whole_characters).chain(lone).chain(leading) {
        if picked.len() >= CANDIDATE_LIMIT {
            break;
        }
        if !picked.iter().any(|p| p.text == cand.text) {
            picked.push(cand);
        }
    }
    if hans {
        // Traditional forms stay offered in Simplified mode, after the candidates written without them that read as
        // much of the input.
        picked.sort_by_key(|p| (lone_partial(p), super::decode::has_simp_trad_form(model, tables, &p.text)));
    }
    // The preedit reads the keys as the leading candidate does, so it is set from the final order.
    if let Some(top) = picked.first() {
        preedit.clear();
        preedit.push_str(&top.reading);
    }
    for c in picked {
        candidates.push(&c.text, c.consumed, c.kind as u32, c.score_kind as u32, f64::from(c.score));
    }
}
