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

use meowpuut_nano_kernels::{shared_pool, NanoModel};

use super::decode::NanoScratch;
use super::tables::{ascii_to_t9_digit, NanoTables};
use crate::english::English;
use crate::reading::CANDIDATE_LIMIT;
use crate::soa::CandidatePoolSoA;
use crate::{CandidateKind, CandidateScoreKind};

/// Precomputed compact T9 syllable lookup index built once from the 409-entry `SyllableTable` (~15 KB RAM!).
#[derive(Debug, Clone)]
pub struct NanoNineKeyIndex {
    pub digits_to_syls: HashMap<String, Vec<String>>,
    pub syl_digits: Vec<(String, String)>,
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
        Self { digits_to_syls, syl_digits }
    }

    pub fn leading_syllables<'a>(&'a self, raw: &[u8], out: &mut [&'a str; 32]) -> usize {
        let digits: Vec<u8> = raw.iter().copied().filter(|b| (b'2'..=b'9').contains(b)).collect();
        if digits.is_empty() {
            return 0;
        }
        let Ok(dstr) = std::str::from_utf8(&digits) else { return 0 };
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

#[inline]
fn digit_letters(d: u8) -> &'static [u8] {
    match d {
        b'2' => b"abc",
        b'3' => b"def",
        b'4' => b"ghi",
        b'5' => b"jkl",
        b'6' => b"mno",
        b'7' => b"pqrs",
        b'8' => b"tuv",
        b'9' => b"wxyz",
        _ => b"",
    }
}

#[derive(Clone)]
struct T9Beam {
    score: f32,
    text: String,
    py_trace: String,
    out_vec: Vec<f32>,
    states: Vec<f32>,
}

/// Decodes raw T9 nine-key input directly over the digit lattice `0..N` in ONE unified `MeowNano` beam!
#[allow(clippy::too_many_arguments)]
pub fn decode_nine_key_nano(
    model: &NanoModel,
    tables: &NanoTables,
    idx: &NanoNineKeyIndex,
    english: Option<&English>,
    raw: &[u8],
    hans: bool,
    ws: &mut NanoScratch,
    candidates: &mut CandidatePoolSoA,
    preedit: &mut String,
) {
    candidates.clear();
    if raw.is_empty() {
        return;
    }
    let digits_only: String = raw.iter().copied().filter(|b| (b'2'..=b'9').contains(b)).map(char::from).collect();
    if digits_only.is_empty() {
        return;
    }

    let n = digits_only.len();
    let db = digits_only.as_bytes();
    let d = model.d;
    let v = model.v;
    let ld = model.l * d;
    let pool = shared_pool();
    let beam_size = 8usize;

    let bos = if hans { model.bos_s } else { model.bos_t };
    let mut init_states = vec![0.0f32; ld];
    let mut init_out = vec![0.0f32; d];
    model.step_batch(&[bos], &mut init_states, &mut init_out, &mut ws.eng_ws, None);

    let mut buckets: Vec<Vec<T9Beam>> = vec![Vec::new(); n + 1];
    buckets[0].push(T9Beam {
        score: 0.0,
        text: String::new(),
        py_trace: String::new(),
        out_vec: init_out,
        states: init_states,
    });

    // Scratch buffers for batched head/step over T9 digit lattice
    let mut parent_outs = vec![0.0f32; beam_size * d];
    let mut parent_logits = vec![0.0f32; beam_size * v];
    let mut parent_lse = vec![0.0f32; beam_size];
    let mut step_tids: Vec<usize> = Vec::with_capacity(beam_size * 4);
    let mut step_states: Vec<f32> = Vec::with_capacity(beam_size * 4 * ld);
    let mut step_outs: Vec<f32> = Vec::with_capacity(beam_size * 4 * d);

    // Track best prefix decoded at every position `pos` (for mid-word `typing` states!)
    let mut prefix_best: Vec<Option<(f32, String, String)>> = vec![None; n + 1];

    for pos in 0..n {
        let mut cur = std::mem::take(&mut buckets[pos]);
        if cur.is_empty() {
            continue;
        }
        let mut best_map: HashMap<String, usize> = HashMap::with_capacity(cur.len());
        let mut dedup: Vec<T9Beam> = Vec::with_capacity(cur.len());
        for item in cur.drain(..) {
            if let Some(&di) = best_map.get(&item.text) {
                if item.score > dedup[di].score {
                    dedup[di] = item;
                }
            } else {
                best_map.insert(item.text.clone(), dedup.len());
                dedup.push(item);
            }
        }
        dedup.sort_by(|a, b| b.score.total_cmp(&a.score));
        dedup.truncate(beam_size);
        let nb = dedup.len();

        if pos > 0 {
            prefix_best[pos] = Some((dedup[0].score, dedup[0].text.clone(), dedup[0].py_trace.clone()));
        }

        for (pi, p) in dedup.iter().enumerate() {
            parent_outs[pi * d..(pi + 1) * d].copy_from_slice(&p.out_vec);
        }
        model.head_lse_batch(
            &parent_outs[..nb * d],
            nb,
            &mut parent_logits[..nb * v],
            &mut parent_lse[..nb],
            &mut ws.eng_ws,
            pool,
        );

        // Expand ALL valid Pinyin syllables matching `digits_only[pos..pos+len]` (`len = 1..=6`)!
        // Keep top-beam_size transitions per target `pos + len` so every digit span stays sharp & fast!
        let max_l = 6.min(n - pos);
        let mut arc_cands: Vec<(usize, f32, usize, u16, &str)> = Vec::new();
        for len in 1..=max_l {
            let sub = &digits_only[pos..pos + len];
            let Some(syls) = idx.digits_to_syls.get(sub) else { continue };
            // Subtle length reward encourages true multi-letter syllables (`ban+nian` = 2 syls)
            // over fragmented 1-letter splits (`a+a+o+...`), while still letting LM win!
            let len_bonus = (len as f32 - 1.0) * 0.45;
            let mut span_best: Vec<(f32, usize, u16, &str)> = Vec::new();
            for sy in syls {
                let Some(cands) = tables.syl_cands(hans, sy) else { continue };
                for (pi, parent) in dedup.iter().enumerate() {
                    let lbase = pi * v;
                    let lse = parent_lse[pi];
                    for c in cands {
                        let lp = parent_logits[lbase + c.cid as usize] - lse;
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

        if !arc_cands.is_empty() {
            let na = arc_cands.len();
            step_tids.clear();
            step_states.resize(na * ld, 0.0);
            step_outs.resize(na * d, 0.0);
            for (ai, &(_, _, pi, cid, _)) in arc_cands.iter().enumerate() {
                step_tids.push(cid as usize);
                step_states[ai * ld..(ai + 1) * ld].copy_from_slice(&dedup[pi].states);
            }
            model.step_batch(&step_tids, &mut step_states[..na * ld], &mut step_outs[..na * d], &mut ws.eng_ws, pool);
            for (ai, &(tpos, sc, pi, cid, sy)) in arc_cands.iter().enumerate() {
                let ch = char::from_u32(model.vocab[cid as usize]).unwrap_or('?');
                let mut txt = dedup[pi].text.clone();
                txt.push(ch);
                let mut py = dedup[pi].py_trace.clone();
                if !py.is_empty() { py.push('\''); }
                py.push_str(sy);
                buckets[tpos].push(T9Beam {
                    score: sc,
                    text: txt,
                    py_trace: py,
                    out_vec: step_outs[ai * d..(ai + 1) * d].to_vec(),
                    states: step_states[ai * ld..(ai + 1) * ld].to_vec(),
                });
            }
        }
    }

    let mut ranked_all: Vec<(f32, String, usize, u32, u32)> = Vec::new();
    let mut best_preedit = String::new();

    // 1) Collect EOS-calibrated full-spelled T9 beams at `buckets[n]`!
    let mut finals = std::mem::take(&mut buckets[n]);
    if !finals.is_empty() {
        let mut best_f: HashMap<String, usize> = HashMap::with_capacity(finals.len());
        let mut uniq_f: Vec<T9Beam> = Vec::with_capacity(finals.len());
        for item in finals.drain(..) {
            if let Some(&fi) = best_f.get(&item.text) {
                if item.score > uniq_f[fi].score {
                    uniq_f[fi] = item;
                }
            } else {
                best_f.insert(item.text.clone(), uniq_f.len());
                uniq_f.push(item);
            }
        }
        uniq_f.sort_by(|a, b| b.score.total_cmp(&a.score));
        uniq_f.truncate(beam_size);
        let nf = uniq_f.len();
        for (bi, item) in uniq_f.iter().enumerate() {
            parent_outs[bi * d..(bi + 1) * d].copy_from_slice(&item.out_vec);
        }
        model.head_lse_batch(&parent_outs[..nf * d], nf, &mut parent_logits[..nf * v], &mut parent_lse[..nf], &mut ws.eng_ws, pool);
        let mut prejt_buf = Vec::new();
        let mut scored_f: Vec<(f32, &T9Beam)> = uniq_f
            .iter()
            .enumerate()
            .map(|(bi, item)| {
                let mut sc = item.score + (parent_logits[bi * v + model.eos_id] - parent_lse[bi]);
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
        if let Some((_, top)) = scored_f.first() {
            best_preedit = top.py_trace.clone();
        }
        for (sc, item) in scored_f {
            if !tables.no_suggest.mentions_no_suggest(&item.text) {
                ranked_all.push((sc + 3.0, item.text.clone(), raw.len(), CandidateKind::Path as u32, CandidateScoreKind::Path as u32));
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
                if let Some(syls) = idx.digits_to_syls.get(&digits[pos..pos + len]) {
                    for sy in syls {
                        chosen.push(sy.clone());
                        collect_t9_prejt(idx, tables, model, digits, hans, pos + len, chosen, prejt_buf, out);
                        chosen.pop();
                        if out.len() >= 64 {
                            return;
                        }
                    }
                }
            }
        }
        let mut chosen = Vec::with_capacity(4);
        collect_t9_prejt(idx, tables, model, &digits_only, hans, 0, &mut chosen, &mut prejt_buf, &mut prejt_hits);

        // Score all exact T9 PREJT word candidates in ONE batched MeowNano pass (including EOS)!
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
            let nh = uniq_h.len();
            let mut h_states = vec![0.0f32; nh * ld];
            let mut h_outs = vec![0.0f32; nh * d];
            let mut h_logits = vec![0.0f32; nh * v];
            let mut h_lse = vec![0.0f32; nh];
            let mut h_scores = vec![0.0f32; nh];
            let bos_ids = vec![bos; nh];
            model.step_batch(&bos_ids, &mut h_states, &mut h_outs, &mut ws.eng_ws, pool);

            let max_c = uniq_h.iter().map(|h| h.3.len()).max().unwrap_or(0);
            let mut h_eos = vec![0.0f32; nh];
            for step in 0..=max_c {
                model.head_lse_batch(&h_outs, nh, &mut h_logits, &mut h_lse, &mut ws.eng_ws, pool);
                let mut tids = Vec::with_capacity(nh);
                let mut any_step = false;
                for (hi, h) in uniq_h.iter().enumerate() {
                    if step < h.3.len() {
                        let cid = h.3[step];
                        h_scores[hi] += h_logits[hi * v + cid] - h_lse[hi];
                        tids.push(cid);
                        any_step = true;
                    } else if step == h.3.len() {
                        // Record exact EOS log-prob immediately after the word's final character!
                        h_eos[hi] = h_logits[hi * v + model.eos_id] - h_lse[hi];
                        tids.push(model.eos_id);
                    } else {
                        tids.push(model.eos_id);
                    }
                }
                if any_step {
                    model.step_batch(&tids, &mut h_states, &mut h_outs, &mut ws.eng_ws, pool);
                }
            }
            for (hi, (tier, word, py_trace, cids)) in uniq_h.into_iter().enumerate() {
                let eos_lp = h_eos[hi];
                // Match the exact per-digit `len_bonus` scale of the T9 beam so genuine PREJT words beat non-words!
                let matched_len_bonus = (n.saturating_sub(cids.len()) as f32) * 0.45;
                let sc = h_scores[hi] + eos_lp + matched_len_bonus + 4.8 + 0.8 * (tier / 15.0);
                if best_preedit.is_empty() {
                    best_preedit = py_trace;
                }
                ranked_all.push((sc, word, raw.len(), CandidateKind::Exact as u32, CandidateScoreKind::Path as u32));
            }
            ranked_all.sort_by(|a, b| b.0.total_cmp(&a.0));
        }
    }

    // Calibrate auxiliary T9 scores (typing prefix, mixed, initials, Latin) onto the SAME negative
    // log-prob scale as `MeowNano` so full-spelled words (`spelled`, e.g. `半年`, `办公室`, `不用`)
    // NEVER get overridden by spurious shorter mixed/initial matches, while true `mixed`/`initials`/`english`
    // inputs (where full-spelled neural score is weak or absent) rise directly to Rank 1!
    let top_full_sc = ranked_all.first().map(|x| x.0).unwrap_or(-99.0);
    let top_full_per_digit = top_full_sc / (n.max(1) as f32);
    let has_prejt = ranked_all.iter().any(|x| x.3 == CandidateKind::Exact as u32);
    let strong_spelled = has_prejt || (!ranked_all.is_empty() && top_full_per_digit > -2.3);

    // 2) Mid-word T9 `typing` states (`spelled_prefix` up to `n - 1` + trailing 1st digit of next syllable!)
    if n >= 2 {
        if let Some((sc, txt, py)) = &prefix_best[n - 1] {
            if !tables.no_suggest.mentions_no_suggest(txt) {
                if best_preedit.is_empty() {
                    best_preedit = format!("{py}'{}", db[n - 1] as char);
                }
                let is_multi_char = txt.chars().count() >= 2;
                let boost = if is_multi_char && !strong_spelled && top_full_sc < sc - 1.8 {
                    sc + 3.5
                } else if is_multi_char {
                    sc - 2.0
                } else {
                    // Never let a 1-char partial prefix (`阿`/`俄`/`安`/`门`) hijack 2-char initials, mixed, or English!
                    sc - 6.0
                };
                ranked_all.push((boost, txt.clone(), raw.len().saturating_sub(1), CandidateKind::Partial as u32, CandidateScoreKind::Path as u32));
            }
        }
        for pos in (1..n.saturating_sub(1)).rev().take(4) {
            if let Some((sc, txt, _)) = &prefix_best[pos] {
                if !tables.no_suggest.mentions_no_suggest(txt) {
                    // Always rank shorter partial prefixes strictly AFTER full-length candidates!
                    ranked_all.push((sc - 25.0, txt.clone(), pos, CandidateKind::Partial as u32, CandidateScoreKind::Path as u32));
                }
            }
        }
    }

    // 3) T9 Mixed (`first_syl + 1..=3 trailing initial digits`, e.g. `9426 9 -> 现在`, `2426 774 -> 超商取货`!)
    if (2..=9).contains(&n) {
        let mut jp_buf = Vec::new();
        let mix_base = if strong_spelled { -13.5 } else { -8.0 };
        for s1_len in 1..=6.min(n - 1) {
            let rem_digits = n - s1_len;
            if rem_digits > 3 {
                continue;
            }
            let Some(syls) = idx.digits_to_syls.get(&digits_only[..s1_len]) else { continue };
            let mut tails: Vec<String> = vec![String::new()];
            for &dig in &db[s1_len..n] {
                let mut next = Vec::with_capacity(tails.len() * 4);
                for t in &tails {
                    for &ch in digit_letters(dig) {
                        let mut s = t.clone();
                        s.push(ch as char);
                        next.push(s);
                    }
                }
                tails = next;
            }
            for sy in syls {
                for tail in &tails {
                    let key = format!("{sy}{tail}");
                    tables.jianpin.lookup(&key, hans, &mut jp_buf);
                    for jw in jp_buf.iter().take(2) {
                        if !tables.no_suggest.mentions_no_suggest(&jw.text) {
                            let sc = mix_base + (f32::from(jw.weight) - 4500.0) / 800.0;
                            ranked_all.push((sc, jw.text.clone(), raw.len(), CandidateKind::Correction as u32, CandidateScoreKind::Lexicon as u32));
                        }
                    }
                }
            }
        }
    }

    // 4) T9 Pure Initials (`2..=4` digits, e.g. `99 -> 现在`)
    if (2..=4).contains(&n) {
        let mut combs: Vec<String> = vec![String::new()];
        for &dig in db {
            let mut next = Vec::with_capacity(combs.len() * 4);
            for c in &combs {
                for &ch in digit_letters(dig) {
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
                if !tables.no_suggest.mentions_no_suggest(&jw.text) {
                    let sc = init_base + (f32::from(jw.weight) - 4500.0) / 800.0;
                    ranked_all.push((sc, jw.text.clone(), raw.len(), CandidateKind::Correction as u32, CandidateScoreKind::Lexicon as u32));
                }
            }
        }
    }

    // 5) T9 Curated Latin Brands (`65 -> OK`, `474663 -> iPhone`, `277 -> App`, `9434 -> Wi-Fi`) + attached `mimo_en`
    let lat_base = if strong_spelled { -14.0 } else { -8.5 };
    for ent in &tables.latin_list {
        if ent.digits == digits_only {
            let sc = lat_base + (f32::from(ent.weight).ln() * 0.65);
            ranked_all.push((sc, ent.spelling.clone(), raw.len(), CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32));
        }
    }
    if let Some(en) = english {
        let mut en_q = crate::english::Suggestions::new();
        en.nine_key(&digits_only, "", 0, &mut en_q);
        for i in 0..en_q.len().min(4) {
            let txt = en_q.text(i);
            ranked_all.push((lat_base - 1.0 - (i as f32) * 0.5, txt.to_owned(), raw.len(), CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32));
        }
    }

    ranked_all.sort_by(|a, b| b.0.total_cmp(&a.0));
    if !best_preedit.is_empty() {
        preedit.clear();
        preedit.push_str(&best_preedit);
    }

    let mut picked: Vec<(f32, String, usize, u32, u32)> = Vec::with_capacity(CANDIDATE_LIMIT);
    for cand in ranked_all {
        if !picked.iter().any(|p| p.1 == cand.1) {
            picked.push(cand);
            if picked.len() >= CANDIDATE_LIMIT {
                break;
            }
        }
    }
    if hans {
        // Traditional forms stay offered in Simplified mode, after every candidate written without them.
        picked.sort_by_key(|p| super::decode::has_simp_trad_form(model, tables, &p.1));
    }
    for (sc, txt, consumed, kind, skind) in picked {
        candidates.push(&txt, consumed, kind, skind, f64::from(sc));
    }
}
