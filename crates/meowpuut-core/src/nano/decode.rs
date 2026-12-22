#![forbid(unsafe_code)]
//! Unified `MeowNano-Universal` Production Decoder (`decode_nano`, `predict_next_nano`).
//!
//! Covers ALL production IME modes inside a single `< 8 MB` neural+PREJT core:
//!   - Continuous unsegmented Pinyin + toned Pinyin + apostrophe boundaries
//!   - Da-Chien Zhuyin (full, toned, mixed, first-symbol initials)
//!   - Jianpin / mixed-initial beam composition (`wod`, `woxhn`, `zmb`, `jtqkdy`, `sc`, `ji3vc`)
//!   - Simultaneous ZH + EN + JA mixed input & curated Latin brands (`OK`, `iPhone`, `bug`)
//!   - 1-edit QWERTY typo & fuzzy Pinyin recovery (`nangul`, `texiap`, `shijiabugou`)
//!   - Partial / prefix candidates for incremental selection (`mpn_choose`)
//!   - Strict `never-volunteer` (`NoSuggest`) filtering + exact full-spelling recovery
//!   - Neural next-word prediction + Emoji triggers (replacing 6 MB `mimo_assoc.bin`)

use std::collections::HashMap;

use meowpuut_nano_kernels::{shared_pool, EngineWorkspace, NanoModel};

use super::segment::{
    generate_fuzzy_paths, generate_typo_and_fuzzy_paths, is_pinyin_prefix, segment_pinyin_paths, segment_pinyin_strict,
    segment_zhuyin_first_symbols, segment_zhuyin_paths, SegUnit,
};
use super::learned::LearnedWords;
use super::state_cache::{StateCache, CAP_NODES, ROOT};
use super::tables::{fnv1a_40, ABBREVIATED_WORDS, JianpinWord, NanoTables, PrejtEntry, SylCand};
use crate::reading::CANDIDATE_LIMIT;
use crate::workspace::DecodeOutputSoA;
use crate::{CandidateKind, CandidateScoreKind};

/// Preallocated reusable scratch workspace for `MeowNano` decoding (zero hot-loop growth after warmup).
#[derive(Clone, Default)]
pub struct NanoScratch {
    pub eng_ws: EngineWorkspace,
    parent_outs: Vec<f32>,
    parent_logits: Vec<f32>,
    parent_lse: Vec<f32>,
    batch_tids: Vec<usize>,
    batch_states: Vec<f32>,
    batch_outs: Vec<f32>,
    batch_logits: Vec<f32>,
    batch_lse: Vec<f32>,
    prejt_buf: Vec<PrejtEntry>,
    jianpin_buf: Vec<JianpinWord>,
    key_buf: String,
    pub(super) cache: StateCache,
    reqs: Vec<(u32, usize)>,
    nodes: Vec<u32>,
}

impl std::fmt::Debug for NanoScratch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NanoScratch")
            .field("cached_states", &self.cache.len())
            .finish()
    }
}

impl NanoScratch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn capacity_signature(&self) -> usize {
        self.eng_ws.capacity_signature()
            + self.parent_outs.capacity()
            + self.parent_logits.capacity()
            + self.batch_states.capacity()
            + self.batch_logits.capacity()
            + self.cache.capacity_signature()
    }

    fn ensure_parent(&mut self, n: usize, d: usize, v: usize) {
        let cap = n.max(32);
        if self.parent_lse.len() < cap {
            self.parent_outs.resize(cap * d, 0.0);
            self.parent_logits.resize(cap * v, 0.0);
            self.parent_lse.resize(cap, 0.0);
        }
    }

    fn ensure_batch(&mut self, n: usize, ld: usize, d: usize, v: usize) {
        let cap = n.max(32);
        if self.batch_lse.len() < cap {
            self.batch_states.resize(cap * ld, 0.0);
            self.batch_outs.resize(cap * d, 0.0);
            self.batch_logits.resize(cap * v, 0.0);
            self.batch_lse.resize(cap, 0.0);
        }
    }
}

#[derive(Clone)]
struct BeamItem {
    score: f32,
    text: String,
    /// The state before the last character, and that character: most items never make the beam, so only those that do
    /// step the model over it.
    before: u32,
    last: usize,
}

#[derive(Clone, Copy)]
enum SpanKind {
    /// `read_so`: the typed tones are the word's own, not only ones its characters can have.
    Prejt { len: usize, tier: f32, is_delta: bool, read_so: bool },
    Jianpin { weight: u16 },
    English { atomic: f32 },
    Japanese { atomic: f32 },
    Learned { uses: u32 },
}

struct SpanJob {
    target_pos: usize,
    parent_idx: usize,
    kind: SpanKind,
    cids: Vec<usize>,
    word: String,
    c1_lp: f32,
    span_lm: f32,
    node: u32,
}

/// Bonus for a word the person chose `uses` times (3.0 at the 2 uses the apps require, 4.0 from 6), against the
/// model's own reading of the same syllables. At 2 uses it lifts 曉雯 over 小雯 in `wogenxiaowenshuole`; from
/// 6, 期中 also leads `tamenqizhongyougeren`. At about 4.5 期中 took `qizhongyouyigeren` from 其中 (其中有一個人),
/// so it stops growing below that. A homophone the person chose too (其中) is learned as well and gets its own bonus.
#[inline]
fn learned_bonus(uses: u32) -> f32 {
    2.5 + 0.25 * uses.min(6) as f32
}

#[inline]
fn log_sum_exp(a: f32, b: f32) -> f32 {
    let m = a.max(b);
    m + ((a - m).exp() + (b - m).exp()).ln()
}

#[inline]
pub(super) fn tone_matches(cand: SylCand, tone: u8) -> bool {
    tone == 0 || (cand.tone_mask & (1u8 << (tone - 1))) != 0
}

/// Score of a curated Latin word inside Chinese when its keys also spell Chinese: `lm` from the model, or by how often
/// Chinese text uses the word (App 2390 times, `cold` 10).
pub(super) fn latin_score(lm: f32, uses: u16) -> f32 {
    log_sum_exp(lm, -12.2 + 0.65 * f32::from(uses).ln())
}

/// Whether the characters of a hot-delta word, which lists its syllables only, can have the tones typed.
fn delta_matches_tones(tables: &NanoTables, hans: bool, cids: &[usize], units: &[SegUnit]) -> bool {
    cids.iter().zip(units).all(|(&cid, u)| {
        u.tone == 0
            || tables.syl_cands(hans, &u.token).is_some_and(|cands| cands.iter().any(|c| c.cid as usize == cid && tone_matches(*c, u.tone)))
    })
}

/// Whether `u` can be the second of two equal characters said in the neutral tone (想想 ㄒㄧㄤˇㄒㄧㄤ˙, 試試看): any
/// verb or name can be doubled so, and the tables list only a few of them. The caller checks the character.
#[inline]
fn neutral_repeat(units: &[SegUnit], pos: usize) -> bool {
    pos > 0 && units[pos].tone == 5 && !units[pos - 1].is_initial && units[pos - 1].token == units[pos].token
}

/// The marked (never-volunteer) words that one of `paths` spells in full: every syllable, and every tone typed.
/// Zhuyin that is also one syllable (ㄕㄨㄟˇ is 水 as well as 市委) is that syllable until the tones before the last part it.
pub(crate) fn marked_words_spelled(tables: &NanoTables, pinyin: bool, hans: bool, paths: &[Vec<SegUnit>]) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let one_syllable = !pinyin && paths.iter().any(|p| p.len() == 1 && !p[0].is_initial);
    for p in paths.iter().filter(|p| !p.iter().any(|u| u.is_initial)) {
        if one_syllable && p.iter().rev().skip(1).any(|u| u.tone == 0) {
            continue;
        }
        for w in tables.no_suggest.spelled_by(p, hans) {
            if !words.iter().any(|x| x == w) {
                words.push(w.to_owned());
            }
        }
    }
    words
}

/// The words `units`, some of them bare initials, abbreviate. The table lists a word under the first letters of its
/// syllables, under those with zh/ch/sh kept apart, and under its first syllable with the first letters of the rest;
/// what the typed initials say beyond the letters (ㄗ is not ㄓ, `wansh` is not 晚飯) is checked on the characters.
fn abbreviated_words(model: &NanoModel, tables: &NanoTables, hans: bool, units: &[SegUnit], key: &mut String, out: &mut Vec<JianpinWord>) {
    let retroflex = |u: &SegUnit| u.is_initial && matches!(u.token.as_str(), "zh" | "ch" | "sh");
    let after_syllable = !units[0].is_initial && units[1..].iter().all(|u| u.is_initial);
    key.clear();
    for (k, u) in units.iter().enumerate() {
        let letters = if u.is_initial && (u.symbol != 0 && !retroflex(u) || k > 0 && after_syllable) { 1 } else { u.token.len() };
        key.push_str(&u.token[..letters]);
    }
    tables.jianpin.lookup_any_symbol(key, hans, out);
    if units.iter().all(|u| u.symbol == 0) && !(after_syllable && units.iter().any(retroflex)) {
        // Letters stand for several sequences of symbols: 意思 is seventh of the words `ys` abbreviates.
        out.truncate(2 * ABBREVIATED_WORDS);
        return;
    }
    out.retain(|word| {
        word.text.chars().count() == units.len()
            && word.text.chars().zip(units).all(|(ch, u)| {
                let cid = model.char_id(ch);
                let reads = |syl: &str| tables.syl_cands(hans, syl).is_some_and(|c| c.iter().any(|c| c.cid as usize == cid && tone_matches(*c, u.tone)));
                if u.is_initial {
                    tables.valid_syls_sorted.iter().any(|syl| u.begins(tables, syl) && reads(syl))
                } else {
                    reads(&u.token)
                }
            })
    });
    out.truncate(ABBREVIATED_WORDS);
}

/// The characters a bare initial or first symbol can begin, most used first, `per_syllable` of each syllable.
fn characters_begun_by(model: &NanoModel, tables: &NanoTables, hans: bool, u: &SegUnit, per_syllable: usize) -> Vec<(f32, String)> {
    let mut chars: Vec<(f32, String)> = Vec::new();
    for syl in tables.valid_syls_sorted.iter().filter(|syl| u.begins(tables, syl)) {
        for c in tables.syl_cands(hans, syl).into_iter().flatten().filter(|c| tone_matches(**c, u.tone)).take(per_syllable) {
            if let Some(ch) = char::from_u32(model.vocab[c.cid as usize]) {
                let s = ch.to_string();
                if !tables.no_suggest.mentions_no_suggest(&s) && !chars.iter().any(|(_, t)| t == &s) {
                    chars.push((c.log_emit, s));
                }
            }
        }
    }
    chars.sort_by(|a, b| b.0.total_cmp(&a.0));
    chars
}

#[inline]
fn append_en_word(dst: &mut String, tok: &str) {
    if let Some(last) = dst.chars().last() {
        if last.is_ascii_alphanumeric() {
            dst.push(' ');
        }
    }
    dst.push_str(tok);
}

#[inline]
fn is_unambiguous_en(tables: &NanoTables, hans: bool, tok: &str) -> bool {
    if !tok.is_ascii() || !tok.bytes().all(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    let low = tok.to_ascii_lowercase();
    tables.syl_cands(hans, &low).is_none()
        && (tables.en_words.contains_key(&low) || tables.latin_by_key.contains_key(&low))
}

/// What one segmented path gives.
#[derive(Default)]
pub struct Decoded {
    /// Texts for the whole path, best first.
    pub full: Vec<(f32, String)>,
    /// The best text up to each boundary: `(byte_end, score, text)`.
    pub prefixes: Vec<(usize, f32, String)>,
    /// Every word the path can start with, whether or not the beam went on with it: `(byte_end, score, word)`. When
    /// the sentence is guessed wrong, the person still picks the text word by word.
    pub leads: Vec<(usize, f32, String)>,
}

/// `nodes[i]` is the state after the whole text of `items[i]`.
fn step_last(model: &NanoModel, items: &[BeamItem], ws: &mut NanoScratch, nodes: &mut Vec<u32>) {
    ws.reqs.clear();
    ws.reqs.extend(items.iter().map(|item| (item.before, item.last)));
    ws.cache.children(model, &mut ws.eng_ws, &ws.reqs, nodes);
}

/// Decodes ONE segmented `units` path with `MeowNano` neural beam search.
#[allow(clippy::too_many_arguments)]
pub fn decode_units_beam(
    model: &NanoModel,
    tables: &NanoTables,
    units: &[SegUnit],
    context: &str,
    hans: bool,
    mixed: bool,
    allow_ja: bool,
    beam_size: usize,
    jump_bonus: f32,
    learned: Option<&LearnedWords>,
    ws: &mut NanoScratch,
) -> Decoded {
    let n_tok = units.len();
    if n_tok == 0 {
        return Decoded::default();
    }
    let mut leads: Vec<(usize, f32, String)> = Vec::new();
    let mut buckets: Vec<Vec<BeamItem>> = vec![Vec::new(); n_tok + 1];
    let mut prefix_offers_by_pos: Vec<Vec<(usize, f32, String)>> = vec![Vec::new(); n_tok];

    let root = context_root(model, context, hans, mixed, ws);
    buckets[0].push(BeamItem { score: 0.0, text: String::new(), before: root, last: 0 });
    let mut nodes: Vec<u32> = Vec::new();

    let smask_req = if hans { 2u8 } else { 1u8 };

    for pos in 0..n_tok {
        let mut cur = std::mem::take(&mut buckets[pos]);
        if cur.is_empty() {
            continue;
        }
        let mut best_map: HashMap<String, usize> = HashMap::with_capacity(cur.len());
        let mut dedup: Vec<BeamItem> = Vec::with_capacity(cur.len());
        for item in cur.drain(..) {
            if let Some(&idx) = best_map.get(&item.text) {
                if item.score > dedup[idx].score {
                    dedup[idx] = item;
                }
            } else {
                best_map.insert(item.text.clone(), dedup.len());
                dedup.push(item);
            }
        }
        dedup.sort_by(|a, b| b.score.total_cmp(&a.score));
        dedup.truncate(beam_size);
        let n_beam = dedup.len();
        if pos == 0 {
            nodes.push(root);
        } else {
            step_last(model, &dedup, ws, &mut nodes);
        }

        // Record top prefix phrase(s) at intermediate boundaries for partial commit UX.
        // At the boundary right before a trailing unfinished initial (`woxih`, `jivuc`), keep top-2
        // beams so close homophones (`我習` / `我喜`) are both selectable on Page 1.
        if pos > 0 && !dedup.is_empty() {
            let keep = if pos + 1 == n_tok && units[pos].is_initial { 2 } else { 1 };
            prefix_offers_by_pos[pos].clear();
            for item in dedup.iter().take(keep) {
                prefix_offers_by_pos[pos].push((units[pos - 1].byte_end, item.score, item.text.clone()));
            }
        }

        let u = &units[pos];
        let tok = u.token.as_str();
        let cands_opt = if u.is_initial { None } else { tables.syl_cands(hans, tok) };

        // 1) Chinese 1-syllable arc (full syllable OR bare-initial prefix expansion!)
        let mut next_cands: Vec<(f32, usize, u16)> = Vec::new();
        if let Some(cands) = cands_opt {
            next_cands.reserve(n_beam * cands.len());
            let may_repeat = neutral_repeat(units, pos);
            let tone_shares = tables.log_tone_shares(hans, tok, u.tone);
            for (pi, parent) in dedup.iter().enumerate() {
                let repeated = parent.text.chars().last().filter(|_| may_repeat).map(|ch| model.char_id(ch));
                for (&c, &log_share) in cands.iter().zip(&tone_shares) {
                    let Some(log_share) = log_share.or((repeated == Some(c.cid as usize)).then_some(0.0)) else { continue };
                    let lp = ws.cache.log_prob(model, nodes[pi], c.cid as usize);
                    next_cands.push((parent.score + lp + c.log_emit + log_share, pi, c.cid));
                }
            }
        } else if u.is_initial {
            // Bare initial: expand across all valid syllables starting with `tok` (e.g. `d` -> `de/da/dao/dui...`).
            let single_init = n_tok == 1 && context.is_empty();
            let per_syl_cap = if single_init { 8 } else { 4 };
            let mut init_cids: Vec<(u16, f32)> = Vec::new();
            let mut seen_cids: Vec<u16> = Vec::new();
            for syl in &tables.valid_syls_sorted {
                if !u.begins(tables, syl) {
                    continue;
                }
                if let Some(cands) = tables.syl_cands(hans, syl) {
                    let mut taken = 0usize;
                    for (rank, (&c, log_share)) in cands.iter().zip(tables.log_tone_shares(hans, syl, u.tone)).enumerate() {
                        let Some(log_share) = log_share else { continue };
                        // When an explicit tone is typed on a bare initial (e.g. `wod4`), keep primary
                        // readings (top-2 per syllable) so rare secondary polyphones (`的` as `di4`) don't leak.
                        if u.tone > 0 && rank >= 2 {
                            break;
                        }
                        if !seen_cids.contains(&c.cid) {
                            seen_cids.push(c.cid);
                            init_cids.push((c.cid, c.log_emit + log_share));
                        }
                        taken += 1;
                        if taken >= per_syl_cap {
                            break;
                        }
                    }
                }
            }
            for (pi, parent) in dedup.iter().enumerate() {
                for &(cid, le) in &init_cids {
                    let lp = ws.cache.log_prob(model, nodes[pi], cid as usize);
                    let step_sc = if single_init {
                        // A lone initial (`d` -> `的`, `大`, `到`) should weight unigram frequency
                        // alongside BOS prior so particles like `的` stay visible on Page 1.
                        0.30 * lp + 0.70 * le - 0.6
                    } else {
                        lp + le - 0.6
                    };
                    next_cands.push((parent.score + step_sc, pi, cid));
                }
            }
        }

        if !next_cands.is_empty() {
            next_cands.sort_by(|a, b| b.0.total_cmp(&a.0));
            next_cands.truncate(beam_size);
            for &(sc, pi, cid) in &next_cands {
                let ch = char::from_u32(model.vocab[cid as usize]).unwrap_or('?');
                let mut txt = dedup[pi].text.clone();
                txt.push(ch);
                buckets[pos + 1].push(BeamItem { score: sc, text: txt, before: nodes[pi], last: cid as usize });
            }
        }

        // 2) Collect multi-step span jobs (PREJT v2 + Hot-Delta + Jianpin + Mixed EN/JA)
        let mut jobs: Vec<SpanJob> = Vec::new();
        let n_par = n_beam.min(2);

        // 2a) Full-syllable PREJT v2 + Hot-Delta jumps (`L = 2..=max_len`)
        if cands_opt.is_some() {
            let max_l = tables.prejt.max_len.min(n_tok - pos);
            for l in 2..=max_l {
                if units[pos..pos + l].iter().any(|x| x.is_initial) {
                    break;
                }
                ws.key_buf.clear();
                for k in 0..l {
                    if k > 0 { ws.key_buf.push(' '); }
                    ws.key_buf.push_str(&units[pos + k].token);
                }
                if units[pos..pos + l].iter().any(|x| x.tone > 0) {
                    tables.prejt.lookup_any_tone(hans, &ws.key_buf, &mut ws.prejt_buf);
                } else {
                    tables.prejt.lookup(hans, &ws.key_buf, &mut ws.prejt_buf);
                }
                for ei in 0..ws.prejt_buf.len() {
                    let ent = ws.prejt_buf[ei];
                    if ent.len as usize != l { continue; }
                    let mut cids = Vec::with_capacity(l);
                    let mut word = String::with_capacity(l * 3);
                    let mut ok = true;
                    for k in 0..l {
                        if let Some(scands) = tables.syl_cands(hans, &units[pos + k].token) {
                            let rk = ent.ranks[k] as usize;
                            let Some(&c) = scands.get(rk) else { ok = false; break };
                            let cid = c.cid as usize;
                            if tone_matches(c, units[pos + k].tone)
                                || (k > 0 && neutral_repeat(units, pos + k) && cids[k - 1] == cid)
                            {
                                cids.push(cid);
                                word.push(char::from_u32(model.vocab[cid]).unwrap_or('?'));
                                continue;
                            }
                        }
                        ok = false;
                        break;
                    }
                    if !ok { continue; }
                    let read_so = ent.read_so(|k, tone| {
                        let u = &units[pos + k];
                        u.tone == 0 || u.tone == tone || (k > 0 && neutral_repeat(units, pos + k) && cids[k - 1] == cids[k])
                    });
                    for pi in 0..n_par {
                        let c1_lp = ws.cache.log_prob(model, nodes[pi], cids[0]);
                        jobs.push(SpanJob {
                            target_pos: pos + l,
                            parent_idx: pi,
                            kind: SpanKind::Prejt { len: l, tier: ent.tier, is_delta: false, read_so },
                            cids: cids.clone(),
                            word: word.clone(),
                            c1_lp,
                            span_lm: c1_lp,
                            node: nodes[pi],
                        });
                    }
                }
                if !tables.hot_deltas.is_empty() {
                    let dkh = fnv1a_40(ws.key_buf.as_bytes(), 0);
                    if let Some(dlist) = tables.hot_deltas.get(&dkh) {
                        for dw in dlist {
                            if (dw.script_mask & smask_req) == 0
                                || dw.cids.len() != l
                                || !delta_matches_tones(tables, hans, &dw.cids, &units[pos..pos + l])
                            {
                                continue;
                            }
                            for pi in 0..n_par {
                                let c1_lp = ws.cache.log_prob(model, nodes[pi], dw.cids[0]);
                                jobs.push(SpanJob {
                                    target_pos: pos + l,
                                    parent_idx: pi,
                                    kind: SpanKind::Prejt { len: l, tier: dw.tier, is_delta: true, read_so: true },
                                    cids: dw.cids.clone(),
                                    word: dw.word.clone(),
                                    c1_lp,
                                    span_lm: c1_lp,
                                    node: nodes[pi],
                                });
                            }
                        }
                    }
                }
            }
        }

        // 2a') Words the person chose before, wherever their syllables come up (期中 inside `wodeqizhongkaoshi`).
        if let Some(learned) = learned {
            for l in 2..=learned.max_len().min(n_tok - pos) {
                if units[pos..pos + l].iter().any(|x| x.is_initial) {
                    break;
                }
                ws.key_buf.clear();
                for k in 0..l {
                    if k > 0 { ws.key_buf.push(' '); }
                    ws.key_buf.push_str(&units[pos + k].token);
                }
                for lw in learned.get(fnv1a_40(ws.key_buf.as_bytes(), 0)) {
                    if (lw.script_mask & smask_req) == 0 || lw.cids.len() != l {
                        continue;
                    }
                    // A typed tone (Zhuyin `ji3`) must fit the character, as on the 1-syllable arc.
                    let tones_fit = lw.cids.iter().zip(&units[pos..pos + l]).all(|(&cid, u)| {
                        u.tone == 0
                            || tables.syl_cands(hans, &u.token).is_some_and(|cands| {
                                cands.iter().any(|c| c.cid as usize == cid && tone_matches(*c, u.tone))
                            })
                    });
                    if !tones_fit {
                        continue;
                    }
                    for pi in 0..n_par {
                        let c1_lp = ws.cache.log_prob(model, nodes[pi], lw.cids[0]);
                        jobs.push(SpanJob {
                            target_pos: pos + l,
                            parent_idx: pi,
                            kind: SpanKind::Learned { uses: lw.uses },
                            cids: lw.cids.clone(),
                            word: lw.word.clone(),
                            c1_lp,
                            span_lm: c1_lp,
                            node: nodes[pi],
                        });
                    }
                }
            }
        }

        // 2b) Jianpin / Mixed-Initial word jumps (`L = 2..=4`) whenever span has any `is_initial`!
        let max_jp_l = 4.min(n_tok - pos);
        for l in 2..=max_jp_l {
            if !units[pos..pos + l].iter().any(|x| x.is_initial) {
                continue;
            }
            // Skip Jianpin lookup when a non-first unit carries an explicit tone constraint (e.g. `wod4`)
            if units[pos..pos + l].iter().any(|x| x.tone > 0) {
                continue;
            }
            abbreviated_words(model, tables, hans, &units[pos..pos + l], &mut ws.key_buf, &mut ws.jianpin_buf);
            for ji in 0..ws.jianpin_buf.len() {
                let jw = &ws.jianpin_buf[ji];
                let cids: Vec<usize> = jw.text.chars().map(|ch| model.char_id(ch)).collect();
                if cids.is_empty() { continue; }
                for pi in 0..n_par {
                    let c1_lp = ws.cache.log_prob(model, nodes[pi], cids[0]);
                    jobs.push(SpanJob {
                        target_pos: pos + l,
                        parent_idx: pi,
                        kind: SpanKind::Jianpin { weight: jw.weight },
                        cids: cids.clone(),
                        word: jw.text.clone(),
                        c1_lp,
                        span_lm: c1_lp,
                        node: nodes[pi],
                    });
                }
            }
        }

        // 2c) Mixed Trilingual EN & JA arcs
        if mixed && !u.is_initial && tok.is_ascii() && tok.bytes().all(|b| b.is_ascii_alphabetic()) {
            let low = tok.to_ascii_lowercase();
            let n_mpar = n_beam.min(4);
            let latin_sp = tables.latin_by_key.get(&low);
            let en_hit = tables.en_words.get(&low).copied().or_else(|| latin_sp.map(|_| 11.5));
            let ja_hits_opt = if allow_ja { tables.ja_entries.get(&low) } else { None };
            let strong_ja = ja_hits_opt
                .and_then(|v| v.first())
                .map(|(_, wt)| *wt >= 5200 && low.len() >= 4 && cands_opt.is_none() && en_hit.unwrap_or(0.0) < 11.0)
                .unwrap_or(false);
            if let Some(en_tier) = en_hit {
                let adj_en = en_tier >= 11.0
                    && ((pos > 0 && is_unambiguous_en(tables, hans, &units[pos - 1].token))
                        || (pos + 1 < n_tok && is_unambiguous_en(tables, hans, &units[pos + 1].token)));
                let clear_en = (cands_opt.is_none() && !strong_ja) || adj_en;
                let atomic_en = (if clear_en { -9.2 } else { -11.0 })
                    + (if clear_en { 3.4 } else { 2.5 }) * (en_tier / 15.0);
                // Without a vowel it is letters that abbreviate Chinese as well as an acronym: how often Chinese text uses
                // the acronym decides.
                let atomic_en = match latin_sp {
                    Some(l) if !low.bytes().any(|b| b"aeiou".contains(&b)) => latin_score(f32::NEG_INFINITY, l.weight),
                    None if low.len() <= 3 && cands_opt.is_none() => atomic_en - 2.0,
                    _ => atomic_en,
                };
                let surface = latin_sp.map(|l| l.spelling.as_str()).unwrap_or(tok);
                let cids: Vec<usize> = surface.chars().map(|c| model.char_id(c)).collect();
                for pi in 0..n_mpar {
                    let c1_lp = ws.cache.log_prob(model, nodes[pi], cids[0]);
                    jobs.push(SpanJob {
                        target_pos: pos + 1,
                        parent_idx: pi,
                        kind: SpanKind::English { atomic: atomic_en },
                        cids: cids.clone(),
                        word: surface.to_owned(),
                        c1_lp,
                        span_lm: c1_lp,
                        node: nodes[pi],
                    });
                }
            }
            if let Some(ja_hits) = ja_hits_opt {
                for (surf, wt) in ja_hits {
                    if cands_opt.is_some() && surf.chars().count() == 1 {
                        continue;
                    }
                    if en_hit.is_some() && low.len() <= 2 {
                        continue;
                    }
                    let cids: Vec<usize> = surf.chars().map(|c| model.char_id(c)).collect();
                    let jp_prior = ((f32::from(*wt) - 3500.0) / 2200.0).clamp(0.2, 1.0);
                    let clear_ja = cands_opt.is_none() && (en_hit.is_none() || strong_ja);
                    let atomic_ja = (if clear_ja { -9.0 } else { -11.2 }) + 3.2 * jp_prior;
                    for pi in 0..n_mpar {
                        let c1_lp = ws.cache.log_prob(model, nodes[pi], cids[0]);
                        jobs.push(SpanJob {
                            target_pos: pos + 1,
                            parent_idx: pi,
                            kind: SpanKind::Japanese { atomic: atomic_ja },
                            cids: cids.clone(),
                            word: surf.clone(),
                            c1_lp,
                            span_lm: c1_lp,
                            node: nodes[pi],
                        });
                    }
                }
            }
        }

        // Step all span jobs together, one token per wave, up to each one's last (`BeamItem::last`)
        if !jobs.is_empty() {
            let max_steps = jobs.iter().map(|j| j.cids.len()).max().unwrap_or(0);
            let mut active_idx: Vec<usize> = (0..jobs.len()).collect();
            for step in 0..max_steps {
                if step >= 1 {
                    for &ji in &active_idx {
                        let lp = ws.cache.log_prob(model, jobs[ji].node, jobs[ji].cids[step]);
                        jobs[ji].span_lm += lp;
                    }
                }
                active_idx.retain(|&ji| step + 1 < jobs[ji].cids.len());
                ws.reqs.clear();
                for &ji in &active_idx {
                    ws.reqs.push((jobs[ji].node, jobs[ji].cids[step]));
                }
                ws.cache.children(model, &mut ws.eng_ws, &ws.reqs, &mut ws.nodes);
                for (bi, &ji) in active_idx.iter().enumerate() {
                    jobs[ji].node = ws.nodes[bi];
                }
            }

            for job in jobs {
                let mix_s = match job.kind {
                    SpanKind::Prejt { len, tier, is_delta, read_so } => {
                        let jb = if is_delta { jump_bonus + 0.6 } else { jump_bonus };
                        if len == 2 {
                            // A nudge towards listed words; the word's own tones name it far more exactly (液體 ㄧˋㄊㄧˇ).
                            let toned = read_so && units[pos..pos + 2].iter().all(|u| u.tone > 0);
                            let mult = match (n_tok, toned) {
                                (2, false) => 0.34,
                                (2, true) => 1.7,
                                (_, false) => 0.36,
                                (_, true) => 0.9,
                            };
                            job.span_lm + mult * jb * (tier / 15.0)
                        } else {
                            let atomic_s = -14.0 + jb + 4.0 * (tier / 15.0)
                                + 0.25 * job.c1_lp.max(-10.0)
                                - 0.35 * ((len - 3) as f32);
                            log_sum_exp(job.span_lm, atomic_s)
                        }
                    }
                    SpanKind::Jianpin { weight } => {
                        // Combine neural LM naturalness with lexical frequency bonus for abbreviated phrases
                        job.span_lm + jianpin_bonus(weight, job.cids.len())
                    }
                    SpanKind::English { atomic } | SpanKind::Japanese { atomic } => {
                        log_sum_exp(job.span_lm, atomic)
                    }
                    SpanKind::Learned { uses } => job.span_lm + learned_bonus(uses),
                };
                if pos == 0 && job.target_pos < n_tok {
                    leads.push((units[job.target_pos - 1].byte_end, mix_s, job.word.clone()));
                }
                let mut txt = dedup[job.parent_idx].text.clone();
                if matches!(job.kind, SpanKind::English { .. }) {
                    append_en_word(&mut txt, &job.word);
                } else {
                    txt.push_str(&job.word);
                }
                buckets[job.target_pos].push(BeamItem {
                    score: dedup[job.parent_idx].score + mix_s,
                    text: txt,
                    before: job.node,
                    last: job.cids[job.cids.len() - 1],
                });
            }
        }
    }

    let prefix_offers: Vec<(usize, f32, String)> = prefix_offers_by_pos.into_iter().flatten().collect();

    let mut final_beams = std::mem::take(&mut buckets[n_tok]);
    if final_beams.is_empty() {
        return Decoded { full: Vec::new(), prefixes: prefix_offers, leads };
    }
    // Deduplicate final texts keeping highest pre-EOS score
    let mut best_f: HashMap<String, usize> = HashMap::with_capacity(final_beams.len());
    let mut uniq_f: Vec<BeamItem> = Vec::with_capacity(final_beams.len());
    for item in final_beams.drain(..) {
        if let Some(&idx) = best_f.get(&item.text) {
            if item.score > uniq_f[idx].score {
                uniq_f[idx] = item;
            }
        } else {
            best_f.insert(item.text.clone(), uniq_f.len());
            uniq_f.push(item);
        }
    }
    uniq_f.sort_by(|a, b| b.score.total_cmp(&a.score));
    uniq_f.truncate(beam_size);

    let mut ranked: Vec<(f32, String)> = Vec::with_capacity(uniq_f.len());
    step_last(model, &uniq_f, ws, &mut nodes);
    for (item, &node) in uniq_f.iter().zip(&nodes) {
        let sc = item.score + ws.cache.log_prob(model, node, model.eos_id);
        ranked.push((sc, item.text.clone()));
    }
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    if let ([u], true) = (units, context.is_empty()) {
        order_characters_by_use(model, tables, hans, u, &mut ranked);
    }
    Decoded { full: ranked, prefixes: prefix_offers, leads }
}

/// Without text before it the model has nothing to judge one syllable's characters by but how often each is a
/// whole sentence (哥 over 个 for `ge`, 除 over 出 for `chu`, 圖 over 他 for `t`). Their places then go to the
/// characters most used for the syllable or initial; the scores stay, so other candidates keep their places.
fn order_characters_by_use(model: &NanoModel, tables: &NanoTables, hans: bool, u: &SegUnit, ranked: &mut [(f32, String)]) {
    // Zhuyin has its own list for a lone symbol.
    if u.is_initial && (u.symbol != 0 || u.tone > 0) {
        return;
    }
    let cids: Vec<u16> = if u.is_initial {
        tables.most_used_by_initial(hans, &u.token).to_vec()
    } else {
        tables.characters_by_use(hans, &u.token, u.tone).iter().map(|c| c.cid).collect()
    };
    let by_use: Vec<String> = cids.iter().filter_map(|&cid| char::from_u32(model.vocab[cid as usize])).map(String::from).collect();
    let places = ranked.iter_mut().filter(|(_, text)| u.is_initial || by_use.contains(text));
    for ((_, text), by_use) in places.zip(&by_use) {
        text.clone_from(by_use);
    }
}

/// Cache node after BOS and up to the last 8 characters of left context (`segment_context` / `picked_context`).
pub(super) fn context_root(model: &NanoModel, context: &str, hans: bool, mixed: bool, ws: &mut NanoScratch) -> u32 {
    let bos = if mixed {
        if hans { model.bos_mix_s } else { model.bos_mix_t }
    } else if hans {
        model.bos_s
    } else {
        model.bos_t
    };
    let mut root = ws.cache.child(model, &mut ws.eng_ws, ROOT, bos);
    let ctx_chars: Vec<char> = context.chars().collect();
    for &ch in &ctx_chars[ctx_chars.len().saturating_sub(8)..] {
        root = ws.cache.child(model, &mut ws.eng_ws, root, model.char_id(ch));
    }
    root
}

/// Log-probability of `text` as the whole remaining input after `root`, end of sentence included: the
/// score a finished beam path with exactly this text gets.
fn whole_text_score(model: &NanoModel, root: u32, text: &str, ws: &mut NanoScratch) -> f32 {
    let mut node = root;
    let mut lp = 0.0;
    for ch in text.chars() {
        let cid = model.char_id(ch);
        lp += ws.cache.log_prob(model, node, cid);
        node = ws.cache.child(model, &mut ws.eng_ws, node, cid);
    }
    lp + ws.cache.log_prob(model, node, model.eos_id)
}

/// The common character of the Pinyin `syllable` that fits best between `before` and `after`, which may hold Japanese.
pub fn character_between(
    model: &NanoModel,
    tables: &NanoTables,
    before: &str,
    syllable: &str,
    after: &str,
    hans: bool,
    ws: &mut NanoScratch,
) -> Option<String> {
    // As many characters as a beam keeps of a syllable, and as much text after it as `context_root` takes before it.
    const COMMON: usize = 8;
    const CONTEXT: usize = 8;
    ws.cache.begin_keystroke(model, CAP_NODES);
    let root = context_root(model, before, hans, true, ws);
    let after: String = after.chars().take(CONTEXT).collect();
    let mut best: Option<(f32, char)> = None;
    for cand in tables.characters_by_use(hans, syllable, 0).into_iter().take(COMMON) {
        let Some(ch) = char::from_u32(model.vocab[cand.cid as usize]) else { continue };
        if tables.no_suggest.mentions_no_suggest(ch.encode_utf8(&mut [0; 4])) {
            continue;
        }
        let score = cand.log_emit + whole_text_score(model, root, &format!("{ch}{after}"), ws);
        if best.is_none_or(|(most, _)| score > most) {
            best = Some((score, ch));
        }
    }
    best.map(|(_, ch)| ch.to_string())
}

/// Frequency bonus of a Jianpin word, shared by beam span jumps and whole-input lookups. It grows with the word's
/// length: a longer key names its word far more specifically (`gx` fits hundreds of words, `gxfc` almost only
/// 恭喜發財), so two 2-letter jumps (感謝 + 非常) no longer outscore one 4-letter word.
fn jianpin_bonus(weight: u16, chars: usize) -> f32 {
    0.55 * ((f32::from(weight) - 4500.0) / 1200.0).clamp(0.0, 3.0) * chars as f32 / 2.0
}

/// Top-level production `MeowNano` decode writing ranked full + typo + partial candidates into `out`.
#[allow(clippy::too_many_arguments)]
pub fn decode_nano_into(
    model: &NanoModel,
    tables: &NanoTables,
    raw_input: &str,
    pinyin: bool,
    hans: bool,
    context: &str,
    complete_only: bool,
    beam_size: usize,
    ws: &mut NanoScratch,
    out: &mut DecodeOutputSoA,
) {
    decode_nano_with_opts(
        model,
        tables,
        raw_input,
        pinyin,
        hans,
        context,
        complete_only,
        true,
        beam_size,
        None,
        ws,
        out,
    );
}

/// Top-level `MeowNano` decode with explicit `allow_ja` gating (`false` inside pure-Chinese `Session::refresh`).
#[allow(clippy::too_many_arguments)]
pub fn decode_nano_with_opts(
    model: &NanoModel,
    tables: &NanoTables,
    raw_input: &str,
    pinyin: bool,
    hans: bool,
    context: &str,
    complete_only: bool,
    allow_ja: bool,
    beam_size: usize,
    learned: Option<&LearnedWords>,
    ws: &mut NanoScratch,
    out: &mut DecodeOutputSoA,
) {
    let learned = learned.filter(|l| !l.is_empty());
    decode_nano_ranked(model, tables, raw_input, pinyin, hans, context, complete_only, allow_ja, beam_size, learned, ws, out);
    if hans {
        // Traditional forms stay offered in Simplified mode, after every candidate written without them.
        out.sink_where(|text| has_simp_trad_form(model, tables, text));
    }
}

/// Whether `text` holds a Traditional form listed in the Simplified syllable tables (`們`, `車`).
pub(crate) fn has_simp_trad_form(model: &NanoModel, tables: &NanoTables, text: &str) -> bool {
    !tables.simp_trad_forms.is_empty()
        && text.chars().any(|ch| tables.simp_trad_forms.contains(&(model.char_id(ch) as u16)))
}

#[allow(clippy::too_many_arguments)]
fn decode_nano_ranked(
    model: &NanoModel,
    tables: &NanoTables,
    raw_input: &str,
    pinyin: bool,
    hans: bool,
    context: &str,
    complete_only: bool,
    allow_ja: bool,
    beam_size: usize,
    learned: Option<&LearnedWords>,
    ws: &mut NanoScratch,
    out: &mut DecodeOutputSoA,
) {
    out.clear();
    if raw_input.is_empty() {
        return;
    }
    ws.cache.begin_keystroke(model, CAP_NODES);
    let bare_alpha: String = raw_input
        .bytes()
        .filter(|b| b.is_ascii_alphabetic())
        .map(|b| (b as char).to_ascii_lowercase())
        .collect();

    // 1) Pure English / curated Latin exact whole-input shortcut (e.g. `bug`, `ok` -> `OK`, `iphone` -> `iPhone`):
    //    When input cannot segment into strict full Pinyin syllables and is a known English/Latin word,
    //    return crisp ASCII candidates without fabricating bogus Chinese initialisms (`bug` != `不乾`).
    let strict_paths = if pinyin {
        segment_pinyin_strict(tables, raw_input, 3)
    } else {
        Vec::new()
    };
    // Latin spellings kept below the first Chinese reading instead of replacing it: a vowel-less input that is
    // also a Jianpin key (`dj` 大家 / DJ, `mt` 明天 / mt, `sd` 收到 / SD) cannot be an English word, only an acronym.
    let mut latin_second: Vec<String> = Vec::new();
    if pinyin && !complete_only && bare_alpha.len() >= 2 && raw_input.bytes().all(|b| b.is_ascii_alphabetic()) {
        let jianpin_acronym = !bare_alpha.bytes().any(|b| b"aeiouv".contains(&b)) && {
            tables.jianpin.lookup(&bare_alpha, hans, &mut ws.jianpin_buf);
            !ws.jianpin_buf.is_empty()
        };
        if let Some(lat) = tables.latin_by_key.get(&bare_alpha) {
            let allow_over_strict = strict_paths.is_empty() || {
                if bare_alpha.len() >= 4 {
                    let mut is_prejt = false;
                    if let Some(sp0) = strict_paths.first() {
                        ws.key_buf.clear();
                        for (k, u) in sp0.iter().enumerate() {
                            if k > 0 { ws.key_buf.push(' '); }
                            ws.key_buf.push_str(&u.token);
                        }
                        tables.prejt.lookup(hans, &ws.key_buf, &mut ws.prejt_buf);
                        is_prejt = !ws.prejt_buf.is_empty();
                    }
                    !is_prejt
                } else {
                    false
                }
            };
            if allow_over_strict && jianpin_acronym {
                latin_second.push(lat.spelling.clone());
                if lat.spelling != bare_alpha {
                    latin_second.push(bare_alpha.clone());
                }
            } else if allow_over_strict {
                out.push(&lat.spelling, raw_input.len(), CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32, f64::from(lat.weight));
                if lat.spelling != bare_alpha {
                    out.push(&bare_alpha, raw_input.len(), CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32, f64::from(lat.weight) - 10.0);
                }
                return;
            }
        }
        if strict_paths.is_empty() && latin_second.is_empty() && !tables.no_suggest.mentions_no_suggest(&bare_alpha) {
            if let Some(&en_sc) = tables.en_words.get(&bare_alpha) {
                if en_sc >= 7.0 && jianpin_acronym {
                    latin_second.push(bare_alpha.clone());
                } else if en_sc >= 7.0 {
                    out.push(&bare_alpha, raw_input.len(), CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32, f64::from(en_sc) * 400.0);
                    return;
                }
            }
        }
    }

    // 2) Choose candidate segmentations:
    //    - Pinyin: strict full-syllable paths first. Flex paths join them when strict is empty, when they hold
    //      initials in a short input (<= 10 bytes, Jianpin/mixed-initials: `ne`, `wod`, `woxhn`, `zmb`), or when
    //      they hold a whole EN/JA word: the model then weighs `meeting` against `me e ting` and `dude` against
    //      `du de` (`chengdude`) on one scale, rather than the segmenter's costs deciding before it is asked.
    let mut paths: Vec<Vec<SegUnit>> = Vec::new();
    if pinyin {
        for p in strict_paths.iter().take(2) {
            paths.push(p.clone());
        }
        let short = !complete_only && raw_input.len() <= 10;
        if strict_paths.is_empty() || !complete_only {
            let mut flex = segment_pinyin_paths(tables, raw_input, 2, true, allow_ja);
            // Letters that happen to spell an acronym (`sms` in `smsh`, 什麼時候; `tws` in `jtws`, 今天晚上) abbreviate
            // Chinese just as well: the model weighs that reading too.
            if flex.iter().all(|p| p.iter().any(|u| !u.is_initial && !tables.is_valid_syl(&u.token))) {
                flex.extend(segment_pinyin_paths(tables, raw_input, 1, false, false));
            }
            for p in flex {
                let has_init = p.iter().any(|u| u.is_initial);
                let has_non_syl = p.iter().any(|u| !u.is_initial && !tables.is_valid_syl(&u.token));
                let keep = strict_paths.is_empty()
                    || (has_non_syl && !complete_only)
                    || (short && !has_non_syl && has_init && p.len() >= 2);
                if keep && !paths.contains(&p) {
                    paths.push(p);
                }
            }
        }
    } else {
        paths = segment_zhuyin_paths(tables, raw_input, 3);
        // When a complete tone-valid Zhuyin parse exists (`su3cl3` -> 你好), drop bare-initial splits
        // (`s + u3 + cl3` -> 能以好) that would corrupt long sentences like `su3cl3 * 16`!
        if paths.first().is_some_and(|p| p.iter().all(|u| !u.is_initial)) {
            paths.retain(|p| p.iter().all(|u| !u.is_initial));
        }
        // A last symbol without a tone is most often the first of a syllable still being typed (吃ㄕ, 吃什麼; 最重ㄧ, 最重要),
        // also where it is a syllable alone.
        if let Some(mut p) = paths.first().filter(|p| !complete_only && p.len() > 1).cloned() {
            let last = p.last_mut().expect("more than one unit");
            if !last.is_initial && last.tone == 0 && last.byte_end - last.byte_start == 1 {
                let symbol = raw_input.as_bytes()[last.byte_start];
                if let Some(token) = tables.zhuyin.init_to_pinyin(symbol) {
                    *last = SegUnit { token: token.to_owned(), is_initial: true, symbol, ..last.clone() };
                    paths.push(p);
                }
            }
        }
        // Untoned symbols may each begin a word's syllable, also those that are a syllable alone (ㄗㄕ is 早上 as well
        // as 自是): the model weighs both readings.
        if !complete_only && (2..=10).contains(&raw_input.len()) {
            if let Some(p) = segment_zhuyin_first_symbols(tables, raw_input).filter(|p| !paths.contains(p)) {
                paths.push(p);
            }
        }
    }

    // 3) Exact blocked-word full-spelling check across both Pinyin and Zhuyin strict paths,
    //    verified against syllable tones so mismatched tones (`zheng1fu2`) never hijack slot 0.
    let exact_blocked = marked_words_spelled(tables, pinyin, hans, if pinyin { &strict_paths } else { &paths });

    // Special guard: single bare initial in Zhuyin (e.g. `s` = ㄋ) returns only single characters!
    if !pinyin && raw_input.len() == 1 && !paths.is_empty() && paths[0].len() == 1 && paths[0][0].is_initial {
        for (sc, txt) in characters_begun_by(model, tables, hans, &paths[0][0], 3).into_iter().take(CANDIDATE_LIMIT) {
            out.push(&txt, raw_input.len(), CandidateKind::Partial as u32, CandidateScoreKind::Lexicon as u32, f64::from(sc));
        }
        return;
    }

    // Guard: very long runs of pure bare Zhuyin first-symbols (`>= 16` symbols) stay bounded to
    // short prefixes rather than synthesizing a 20-char spam phrase.
    if !pinyin && raw_input.len() >= 16 && paths.first().is_some_and(|p| p.iter().all(|u| u.is_initial)) {
        let short_p: Vec<SegUnit> = paths[0].iter().take(4).cloned().collect();
        let Decoded { full: ranked, .. } = decode_units_beam(model, tables, &short_p, context, hans, false, false, 8, 2.8, learned, ws);
        for (sc, txt) in ranked.into_iter().take(8) {
            if !tables.no_suggest.mentions_no_suggest(&txt) {
                out.push(&txt, short_p.last().map_or(0, |u| u.byte_end), CandidateKind::Partial as u32, CandidateScoreKind::Path as u32, f64::from(sc));
            }
        }
        return;
    }

    let mut all_full: Vec<(f32, String, u32, u32)> = Vec::new();
    let mut all_prefixes: Vec<(usize, f32, String)> = Vec::new();
    let mut all_leads: Vec<(usize, f32, String)> = Vec::new();
    let mut primary_units: Option<Vec<SegUnit>> = None;
    // Input that is one whole syllable: the characters read exactly so come before any other reading of it. In
    // Pinyin those are a bare initial (`jiang` as `jian` + `g`, 堅果), another final (`jian`, 間) or a Latin word
    // (`ning`, 你NG); two full syllables (`xian`, 西安) are typed as they are read and keep their score. In Zhuyin
    // they are the splits too (ㄓㄨ as ㄓ + ㄨ, 植物), but for the words that Zhuyin without a
    // tone abbreviates (ㄨㄢ 晚安): a tone would say it is one syllable, so they take the place their use gives them.
    let whole_syllable = !complete_only
        && if pinyin { &strict_paths } else { &paths }.first().is_some_and(|p| p.len() == 1 && !p[0].is_initial);
    let mut after_characters: Vec<(f32, String, u32, u32)> = Vec::new();
    // Best score of the readings with a Latin or Japanese word in them, and of those without.
    let (mut best_foreign, mut best_plain) = (f32::NEG_INFINITY, f32::NEG_INFINITY);

    for (pi, path) in paths.iter().enumerate() {
        if primary_units.is_none() {
            primary_units = Some(path.clone());
        }
        let has_init = path.iter().any(|u| u.is_initial);
        let has_en_ja = path.iter().any(|u| !u.is_initial && !tables.is_valid_syl(&u.token));
        let path_beam = if pi == 0 { beam_size } else { beam_size.min(8) };
        let Decoded { full: ranked, prefixes, leads } = decode_units_beam(
            model,
            tables,
            path,
            context,
            hans,
            pinyin && has_en_ja,
            allow_ja,
            path_beam,
            2.8,
            learned,
            ws,
        );
        let kind = if raw_input.len() == 1 {
            CandidateKind::Partial as u32
        } else if has_init {
            CandidateKind::Correction as u32
        } else {
            CandidateKind::Path as u32
        };
        let skind = CandidateScoreKind::Path as u32;
        let strict_multi = strict_paths.first().is_some_and(|sp| sp.len() >= 2);
        // When an English word precedes a trailing bare initial (e.g. `wozaistarbuc` -> `我在star` + `bu` + `c`),
        // prefer the clean English-ending prefix unless the trailing guess has strong LM confidence!
        if let Some((sc, _)) = ranked.first() {
            let best = if has_en_ja { &mut best_foreign } else { &mut best_plain };
            *best = best.max(*sc);
        }
        let mut abbreviated: Vec<String> = Vec::new();
        if whole_syllable && !pinyin && has_init && paths[0][0].tone == 0 {
            abbreviated_words(model, tables, hans, path, &mut ws.key_buf, &mut ws.jianpin_buf);
            abbreviated.extend(ws.jianpin_buf.drain(..).map(|word| word.text));
        }
        let en_then_init = has_en_ja && path.last().is_some_and(|u| u.is_initial);
        for (sc, txt) in ranked {
            // Strict never-volunteer check (verified against tone-checked `exact_blocked` for both Pinyin and Zhuyin)!
            if tables.no_suggest.mentions_no_suggest(&txt) && !exact_blocked.iter().any(|bw| bw == &txt) {
                continue;
            }
            if abbreviated.contains(&txt) {
                // Against characters a word has no bonus for being an abbreviation.
                let root = context_root(model, context, hans, false, ws);
                let use_score = whole_text_score(model, root, &txt, ws);
                all_full.push((use_score, txt, kind, skind));
                continue;
            }
            let adj_sc = if has_init && strict_multi {
                sc - 2.2
            } else if has_init && !strict_paths.is_empty() {
                sc - 0.5
            } else if en_then_init {
                sc - 3.5
            } else {
                sc
            };
            let exact = if pinyin { !has_init && !has_en_ja } else { pi == 0 };
            let list = if whole_syllable && !exact { &mut after_characters } else { &mut all_full };
            list.push((adj_sc, txt, kind, skind));
        }
        if pi == 0 {
            all_prefixes = prefixes;
        }
        all_leads.extend(leads);
    }

    // Direct whole-input Jianpin table lookup for short Pinyin/Zhuyin abbreviated words (`ne -> 女兒`, `wod -> 我的`, `xianz -> 現在`)
    if !complete_only && raw_input.len() <= 10 && !raw_input.bytes().any(|b| b.is_ascii_digit() && pinyin) && !whole_syllable {
        // Only a reading with a bare first symbol abbreviates. Written as Pinyin letters, full syllables look like one
        // too: ㄏㄠˇㄚ is `haoa`, the key of `hao` + `a` (毫安), and the tone is lost.
        let symbols = paths.iter().rev().find(|p| !pinyin && (2..=4).contains(&p.len()) && p.iter().any(|u| u.is_initial));
        if pinyin {
            tables.jianpin.lookup(&bare_alpha, hans, &mut ws.jianpin_buf);
        } else if let Some(p) = symbols {
            abbreviated_words(model, tables, hans, p, &mut ws.key_buf, &mut ws.jianpin_buf);
        }
        if bare_alpha.len() >= 2 && pinyin || symbols.is_some() {
            let jp_hits = ws.jianpin_buf.clone();
            // Scored like a beam path made of this one Jianpin jump (model probability, end of sentence, the
            // same frequency bonus and the same abbreviation penalty), so table order never overrides the model.
            let abbrev_penalty = if strict_paths.first().is_some_and(|sp| sp.len() >= 2) {
                2.2
            } else if !strict_paths.is_empty() {
                0.5
            } else {
                0.0
            };
            let root = context_root(model, context, hans, false, ws);
            for jw in jp_hits {
                if tables.no_suggest.mentions_no_suggest(&jw.text) {
                    continue;
                }
                if !all_full.iter().any(|(_, t, _, _)| t == &jw.text) {
                    let sc = whole_text_score(model, root, &jw.text, ws) + jianpin_bonus(jw.weight, jw.text.chars().count()) - abbrev_penalty;
                    all_full.push((sc, jw.text, CandidateKind::Correction as u32, CandidateScoreKind::Lexicon as u32));
                }
            }
        }
    }

        // 4) Typo & Fuzzy Pinyin recovery (`nangul->難過`, `texiap->特效`, `shijiabugou->時間不夠`, `fuzzy_initial/final`)
    if pinyin && !complete_only {
        // `dangan` is 檔案 as `dang an`, whichever way it splits first.
        let strict_is_known_word = strict_paths.iter().any(|path| {
            path.len() == 1 || {
                ws.key_buf.clear();
                for (k, u) in path.iter().enumerate() {
                    if k > 0 { ws.key_buf.push(' '); }
                    ws.key_buf.push_str(&u.token);
                }
                tables.prejt.lookup(hans, &ws.key_buf, &mut ws.prejt_buf);
                !ws.prejt_buf.is_empty()
            }
        });

        // Never run digit-stripping typo edits when the user typed explicit tone digits (`wod4`, `ni3hao3`).
        let has_digits = raw_input.bytes().any(|b| b.is_ascii_digit());
        if !has_digits && (strict_paths.is_empty() || (!strict_is_known_word && raw_input.len() <= 12)) {
            let trimmed_strict_tokens: Option<Vec<String>> = if strict_paths.is_empty() && raw_input.len() >= 3 {
                let bytes = raw_input.as_bytes();
                let last = bytes[bytes.len() - 1].to_ascii_lowercase();
                let prev = bytes[bytes.len() - 2].to_ascii_lowercase();
                if b"bpftdlgkhjqxzcrsywn".contains(&last) && last != prev {
                    segment_pinyin_strict(tables, &raw_input[..raw_input.len() - 1], 1)
                        .into_iter()
                        .next()
                        .map(|p| p.into_iter().map(|u| u.token).collect())
                } else {
                    None
                }
            } else {
                None
            };
            let likely_unfinished = trimmed_strict_tokens.is_some() && raw_input.len() >= 12;
            if !likely_unfinished {
                // Letters that are Pinyin so far are taken as meant: what they spell leads, and a correction follows it.
                // Only input that no Pinyin starts with can have a correction first. A path that only adds letters at the
                // end (`mingnia` 明年) is the same word not finished yet, not a correction.
                let typed_best = if !strict_paths.is_empty() || is_pinyin_prefix(tables, raw_input) {
                    all_full.iter().map(|x| x.0).fold(f32::NEG_INFINITY, f32::max)
                } else {
                    f32::NEG_INFINITY
                };
                let mut corrections = Vec::new();
                let typo_paths = generate_typo_and_fuzzy_paths(tables, raw_input, 8);
                for (cost_x10, tpath) in typo_paths {
                    // Never treat a trailing unfinished consonant (`nihaox`, `woxihuanw`, `woxih`,
                    // `womenjintianq`) as an extra-letter typo deletion that consumes the trailing letter!
                    if let Some(ref ts) = trimmed_strict_tokens {
                        if tpath.len() == ts.len()
                            && tpath.iter().zip(ts.iter()).all(|(u, tok)| u.token == *tok)
                        {
                            continue;
                        }
                    }
                    // When strict_paths existed (nonsense or rare split like `ba+an+gong`, `shi+jia+bu+gou`,
                    // or `mu+ao` -> `miao`), require the typo correction to make a real PREJT word out of the
                    // syllables it changed (`duibuqi`, not 不起 alone for `rubuqi`) OR
                    // collapse a 2+ syllable non-word split into a single valid syllable (`muao -> miao`).
                    if !strict_paths.is_empty() {
                        let mut has_prejt = false;
                        let tl = tpath.len();
                        let typed = &strict_paths[0];
                        if tl > typed.len() {
                            continue;
                        }
                        let same = |(a, b): &(&SegUnit, &SegUnit)| a.token == b.token;
                        let kept = typed.iter().zip(&tpath).take_while(same).count();
                        let kept_end = typed.iter().rev().zip(tpath.iter().rev()).take_while(same).count().min(tl - kept.min(tl));
                        if tl < typed.len() {
                            has_prejt = true;
                        }
                        'prejt_scan: for start in 0..tl {
                            if has_prejt {
                                break 'prejt_scan;
                            }
                            for span in 2..=4.min(tl - start) {
                                if start + span <= kept || start >= tl - kept_end {
                                    continue;
                                }
                                ws.key_buf.clear();
                                for k in 0..span {
                                    if k > 0 { ws.key_buf.push(' '); }
                                    ws.key_buf.push_str(&tpath[start + k].token);
                                }
                                tables.prejt.lookup(hans, &ws.key_buf, &mut ws.prejt_buf);
                                if !ws.prejt_buf.is_empty() {
                                    has_prejt = true;
                                    break 'prejt_scan;
                                }
                            }
                        }
                        if !has_prejt {
                            continue;
                        }
                    }
                    let Decoded { full: ranked, .. } = decode_units_beam(model, tables, &tpath, context, hans, false, false, 6, 2.8, learned, ws);
                    let penalty = if strict_paths.is_empty() {
                        f32::from(cost_x10) * 0.22
                    } else {
                        f32::from(cost_x10) * 0.26 + 0.6
                    };
                    let unfinished = tpath.iter().map(|u| u.token.as_str()).collect::<String>().starts_with(raw_input);
                    let list = if typed_best.is_finite() && !unfinished { &mut corrections } else { &mut all_full };
                    let top_ranked = ranked.first().map(|(sc, _)| *sc);
                    let take_n = if tpath.len() == 1 { 6 } else { 2 };
                    for (sc, txt) in ranked.into_iter().take(take_n) {
                        if tables.no_suggest.mentions_no_suggest(&txt) {
                            continue;
                        }
                        list.push((sc - penalty, txt, CandidateKind::Correction as u32, CandidateScoreKind::Fallback as u32));
                    }
                    if tpath.len() == 1 && raw_input.len() >= 4 {
                        if let Some(cands) = tables.syl_cands(hans, &tpath[0].token) {
                            let anchor = top_ranked.unwrap_or(-10.0) - penalty - 0.05;
                            for (rk, c) in cands.iter().take(5).enumerate() {
                                if !tone_matches(*c, tpath[0].tone) { continue; }
                                if let Some(ch) = char::from_u32(model.vocab[c.cid as usize]) {
                                    let s = ch.to_string();
                                    if !tables.no_suggest.mentions_no_suggest(&s)
                                        && !list.iter().any(|(_, t, _, _)| t == &s)
                                    {
                                        list.push((
                                            anchor + c.log_emit - (rk as f32) * 0.05,
                                            s,
                                            CandidateKind::Correction as u32,
                                            CandidateScoreKind::Fallback as u32,
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
                corrections.sort_by(|a, b| b.0.total_cmp(&a.0));
                for (place, (score, text, kind, score_kind)) in corrections.into_iter().enumerate() {
                    all_full.push((score.min(typed_best - 0.05 * (place + 1) as f32), text, kind, score_kind));
                }
            }
        }
        if !strict_paths.is_empty() && (4..=16).contains(&raw_input.len()) {
            // Best exact-typed score: fuzzy alternatives (`zh<->z`, `ang<->an`) are offered right below
            // Rank 1 so they help users without ever displacing a valid typed leader (`zhiji -> 知己` vs `自己`).
            let top_strict_sc = all_full
                .iter()
                .filter(|x| x.2 == CandidateKind::Path as u32)
                .map(|x| x.0)
                .fold(f32::NEG_INFINITY, f32::max);
            let fuzzy_paths = generate_fuzzy_paths(tables, raw_input, 6);
            for (_cost_x10, fpath) in fuzzy_paths {
                let fbeam = if fpath.len() <= 2 { 16 } else { 8 };
                let Decoded { full: ranked, .. } = decode_units_beam(model, tables, &fpath, context, hans, false, false, fbeam, 2.8, learned, ws);
                for (sc, txt) in ranked.into_iter().take(2) {
                    if tables.no_suggest.mentions_no_suggest(&txt) {
                        continue;
                    }
                    let mut fsc = sc - 1.6;
                    if top_strict_sc.is_finite() && fsc >= top_strict_sc - 0.05 {
                        fsc = top_strict_sc - 0.05;
                    }
                    let list = if whole_syllable { &mut after_characters } else { &mut all_full };
                    list.push((fsc, txt, CandidateKind::Correction as u32, CandidateScoreKind::FuzzyInitial as u32));
                }
            }
            // Words whose last syllable is still being typed (`xihu` 喜歡, `zhida` 知道, `buzhida` 不知道), right below
            // what the letters already spell (西湖).
            if let Some(sp0) = strict_paths.first().filter(|p| (2..=4).contains(&p.len()) && p.iter().all(|u| u.tone == 0)) {
                let (last, head) = sp0.split_last().expect("two to four syllables");
                let head_key: String = head.iter().flat_map(|u| [u.token.as_str(), " "]).collect();
                let root = context_root(model, "", hans, false, ws);
                let mut hits: Vec<(f32, String)> = Vec::new();
                for ext in tables.valid_syls_sorted.iter().filter(|s| s.len() > last.token.len() && s.starts_with(last.token.as_str())) {
                    ws.key_buf.clear();
                    ws.key_buf.push_str(&head_key);
                    ws.key_buf.push_str(ext);
                    tables.prejt.lookup(hans, &ws.key_buf, &mut ws.prejt_buf);
                    for ent in std::mem::take(&mut ws.prejt_buf) {
                        if ent.len as usize != sp0.len() || ent.tier < 9.0 {
                            continue;
                        }
                        let syls = head.iter().map(|u| u.token.as_str()).chain([ext.as_str()]);
                        let word: Option<String> = syls
                            .zip(ent.ranks)
                            .map(|(syl, rank)| char::from_u32(model.vocab[tables.syl_cands(hans, syl)?.get(rank as usize)?.cid as usize]))
                            .collect();
                        let Some(word) = word else { continue };
                        if !tables.no_suggest.mentions_no_suggest(&word)
                            && !all_full.iter().any(|(_, t, _, _)| t == &word)
                            && !hits.iter().any(|(_, t)| t == &word)
                        {
                            // Words of one tier are told apart by the model (`知道` >> `织带`).
                            hits.push((whole_text_score(model, root, &word, ws) + ent.tier * 0.4, word));
                        }
                    }
                }
                hits.sort_by(|a, b| b.0.total_cmp(&a.0));
                let anchor = if top_strict_sc.is_finite() { top_strict_sc - 0.08 } else { -8.0 };
                for (idx, (_, word)) in hits.into_iter().take(2).enumerate() {
                    let sc = anchor - idx as f32 * 0.04;
                    all_full.push((sc, word, CandidateKind::Correction as u32, CandidateScoreKind::Lexicon as u32));
                }
            }
        }
    }

    // Surface completed prefix at slot 0 when:
    //   - Zhuyin after a completed toned syllable (`su3v` -> `你`, `su3cl3v` -> `你好`)
    //   - Long Pinyin (>= 10 bytes, >= 3 full syllables) ending with an unfinished bare initial
    //     (`woxihuannid` -> `我喜歡你`, `womenjintianq` -> `我們今天`, `womenjintianquk` -> `我們今天去`, `kandianyingz` -> `看電影`)
    //   - Embedded English word preceding a trailing bare initial (`wozaistarbuc` -> `我在star`)
    if !complete_only {
        if let Some(p0) = primary_units.as_ref() {
            let has_en = best_foreign > best_plain && p0.iter().any(|u| !u.is_initial && !tables.is_valid_syl(&u.token));
            let all_prev_full = p0.len() >= 2 && p0[..p0.len() - 1].iter().all(|u| !u.is_initial);
            let last_is_init = p0.last().is_some_and(|u| u.is_initial);
            let zhuyin_after_tone = !pinyin
                && all_prev_full
                && last_is_init
                && p0[p0.len() - 2].tone > 0;
            let pinyin_long_unfinished = pinyin
                && strict_paths.is_empty()
                && raw_input.len() >= 10
                && p0.len() >= 4
                && all_prev_full
                && last_is_init;
            if (zhuyin_after_tone || pinyin_long_unfinished || (has_en && last_is_init))
                && !all_prefixes.is_empty()
            {
                let target_cons = p0[p0.len() - 2].byte_end;
                let picked = all_prefixes
                    .iter()
                    .find(|(c, _, _)| *c == target_cons)
                    .or_else(|| all_prefixes.last());
                if let Some(&(cons, psc, ref ptxt)) = picked {
                    if !tables.no_suggest.mentions_no_suggest(ptxt)
                        && (zhuyin_after_tone
                            || pinyin_long_unfinished
                            || all_full.first().is_none_or(|f| f.0 < psc - 0.5))
                    {
                        out.push(ptxt, cons, CandidateKind::Partial as u32, CandidateScoreKind::Path as u32, f64::from(psc));
                    }
                }
            }
        }
    }

    // 5) Sort & deduplicate full-input candidates.
    all_full.sort_by(|a, b| b.0.total_cmp(&a.0));
    let tail_sc = all_full.last().map_or(-20.0, |x| x.0 - 0.5);
    for (k, lat) in latin_second.into_iter().enumerate() {
        let at = (1 + k).min(all_full.len());
        let sc = all_full.get(at.saturating_sub(1)).map_or(0.0, |x| x.0);
        all_full.insert(at, (sc, lat, CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32));
    }

    // Keep Page 1 balanced: lead with top full candidates (at most 5, or 2 for trailing unfinished
    // initials / long >=5-syllable sentences), then surface partial prefixes & leading chars on Page 1
    // so incremental partial selection (`mpn_choose`) is always 1 click away!
    let trailing_init = primary_units
        .as_ref()
        .is_some_and(|p0| p0.len() >= 2 && p0.last().is_some_and(|u| u.is_initial));
    let long_sentence = primary_units.as_ref().is_some_and(|p0| p0.len() >= 5);
    let head_full_cap = if complete_only {
        12
    } else if primary_units.is_none() || (trailing_init && (strict_paths.is_empty() || !pinyin)) || long_sentence {
        2
    } else {
        5
    };
    let mut deferred_full: Vec<(f32, String, u32, u32)> = Vec::new();
    let mut head_pushed = 0usize;
    for (sc, txt, kind, skind) in all_full {
        if out.contains_text(&txt) {
            continue;
        }
        if head_pushed < head_full_cap {
            out.push(&txt, raw_input.len(), kind, skind, f64::from(sc));
            head_pushed += 1;
        } else if deferred_full.len() < 8 {
            deferred_full.push((sc, txt, kind, skind));
        }
    }
    // Words spelled in full stay typeable: the marked ones the caps above left out follow the everyday full-length
    // candidates, in places of their own.
    let spelled_last: Vec<String> = exact_blocked
        .into_iter()
        .filter(|w| !out.contains_text(w) && !deferred_full.iter().any(|(_, t, _, _)| t == w))
        .collect();
    let push_spelled_last = |out: &mut DecodeOutputSoA| {
        for w in &spelled_last {
            out.push(w, raw_input.len(), CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32, f64::from(tail_sc));
        }
    };
    if complete_only {
        push_spelled_last(out);
    }

    // 6) Append prefix / partial phrases & leading-syllable single chars for incremental selection (`mpn_choose`)
    if !complete_only {
        // For long sentences, prefer cuts that do not split a strong 2-syllable PREJT word (e.g. avoid
        // offering `我們今天去看電` ahead of `我們今天去看` / `我們今天去`).
        let mut split_flags: Vec<(bool, usize, f32, String)> = all_prefixes
            .into_iter()
            .map(|(cons, sc, txt)| {
                let mut splits_word = false;
                if let Some(p0) = primary_units.as_ref() {
                    if p0.len() >= 5 {
                        if let Some(idx) = p0.iter().position(|u| u.byte_end == cons) {
                            if idx + 1 < p0.len() && !p0[idx].is_initial && !p0[idx + 1].is_initial {
                                ws.key_buf.clear();
                                ws.key_buf.push_str(&p0[idx].token);
                                ws.key_buf.push(' ');
                                ws.key_buf.push_str(&p0[idx + 1].token);
                                tables.prejt.lookup(hans, &ws.key_buf, &mut ws.prejt_buf);
                                if ws.prejt_buf.iter().any(|e| e.len == 2 && e.tier >= 10.0) {
                                    splits_word = true;
                                }
                            }
                        }
                    }
                }
                (splits_word, cons, sc, txt)
            })
            .collect();
        split_flags.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.total_cmp(&a.2))
        });
        let pref_cap = if long_sentence { 5 } else { 4 };
        let mut pref_pushed = 0usize;
        for (_, consumed, sc, txt) in &split_flags {
            if *consumed > 0 && *consumed < raw_input.len() && !tables.no_suggest.mentions_no_suggest(txt) && !out.contains_text(txt) {
                out.push(txt, *consumed, CandidateKind::Partial as u32, CandidateScoreKind::Path as u32, f64::from(*sc));
                pref_pushed += 1;
                if pref_pushed >= pref_cap || out.len() >= CANDIDATE_LIMIT {
                    break;
                }
            }
        }
        // Unsegmentable input (e.g. `nihaozzzv`, `wosukini`, `jinwandeyueliangkirei`): surface
        // leading single-syllable fallbacks (`我`, `你`, `今`) right on Page 1 BEFORE deferred typos!
        if primary_units.is_none() && raw_input.len() >= 2 {
            let max_first = if pinyin { 6.min(raw_input.len()) } else { 4.min(raw_input.len()) };
            for cut in (1..=max_first).rev() {
                let sub = &raw_input[..cut];
                let sub_paths = if pinyin {
                    segment_pinyin_strict(tables, sub, 1)
                } else {
                    segment_zhuyin_paths(tables, sub, 1)
                        .into_iter()
                        .filter(|p| p.len() == 1 && !p[0].is_initial)
                        .collect()
                };
                if let Some(p0) = sub_paths.first() {
                    if p0.len() == 1 {
                        let u0 = &p0[0];
                        if let Some(cands) = tables.syl_cands(hans, &u0.token) {
                            for c in cands.iter().take(16) {
                                if !tone_matches(*c, u0.tone) { continue; }
                                if let Some(ch) = char::from_u32(model.vocab[c.cid as usize]) {
                                    let s = ch.to_string();
                                    if !out.contains_text(&s) && !tables.no_suggest.mentions_no_suggest(&s) {
                                        out.push(&s, u0.byte_end, CandidateKind::Partial as u32, CandidateScoreKind::Fallback as u32, f64::from(c.log_emit));
                                        if out.len() >= CANDIDATE_LIMIT {
                                            return;
                                        }
                                    }
                                }
                            }
                            break;
                        }
                    }
                }
            }
        }
        // Remaining full-length candidates
        for (sc, txt, kind, skind) in deferred_full {
            if out.len() >= CANDIDATE_LIMIT {
                return;
            }
            if !out.contains_text(&txt) {
                out.push(&txt, raw_input.len(), kind, skind, f64::from(sc));
            }
        }
        push_spelled_last(out);
        // Remaining prefix phrases
        for (_, consumed, sc, txt) in split_flags {
            if out.len() >= CANDIDATE_LIMIT {
                return;
            }
            if consumed > 0 && consumed < raw_input.len() && !tables.no_suggest.mentions_no_suggest(&txt) && !out.contains_text(&txt) {
                out.push(&txt, consumed, CandidateKind::Partial as u32, CandidateScoreKind::Path as u32, f64::from(sc));
            }
        }
        if whole_syllable {
            // Its characters are the whole choice; other readings of the keys come after them, below.
            paths.truncate(1);
            all_leads.clear();
        }
        // The words the input can start with, the longest first
        all_leads.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.total_cmp(&a.1)));
        for (consumed, sc, txt) in all_leads {
            if out.len() >= CANDIDATE_LIMIT {
                return;
            }
            if !tables.no_suggest.mentions_no_suggest(&txt) && !out.contains_text(&txt) {
                out.push(&txt, consumed, CandidateKind::Partial as u32, CandidateScoreKind::Path as u32, f64::from(sc));
            }
        }
        // Leading characters of each way to read the input: a whole syllable, or the first symbol or letter of one
        let mut read: Vec<&SegUnit> = Vec::new();
        for u0 in paths.iter().filter_map(|p| p.first()) {
            if read.iter().any(|r| r.token == u0.token && r.is_initial == u0.is_initial) {
                continue;
            }
            read.push(u0);
            let chars: Vec<(f32, String)> = if u0.is_initial {
                characters_begun_by(model, tables, hans, u0, 8)
            } else {
                tables
                    .characters_by_use(hans, &u0.token, u0.tone)
                    .into_iter()
                    .filter_map(|c| Some((c.log_emit, char::from_u32(model.vocab[c.cid as usize])?.to_string())))
                    .collect()
            };
            let kind = if u0.byte_end == raw_input.len() { CandidateKind::Exact as u32 } else { CandidateKind::Partial as u32 };
            for (log_emit, s) in chars {
                if out.len() >= CANDIDATE_LIMIT {
                    return;
                }
                if !out.contains_text(&s) && !tables.no_suggest.mentions_no_suggest(&s) {
                    out.push(&s, u0.byte_end, kind, CandidateScoreKind::Lexicon as u32, f64::from(log_emit));
                }
            }
        }
        after_characters.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (sc, txt, kind, skind) in after_characters {
            if out.len() >= CANDIDATE_LIMIT {
                return;
            }
            if !out.contains_text(&txt) {
                out.push(&txt, raw_input.len(), kind, skind, f64::from(sc));
            }
        }
    }
}

/// Exact dictionary-only lookup over `MEOWTAB-V7` (`syl_cands` + `PREJT` + `hot_deltas`).
/// Never synthesizes arbitrary neural compositions, English words, or Japanese words.
#[allow(clippy::too_many_arguments)]
pub fn lookup_exact_nano(
    model: &NanoModel,
    tables: &NanoTables,
    raw: &str,
    pinyin: bool,
    hans: bool,
    limit: usize,
    out_texts: &mut Vec<String>,
    out_weights: &mut Vec<i32>,
) {
    out_texts.clear();
    out_weights.clear();
    if raw.is_empty() || limit == 0 {
        return;
    }
    let strict_paths: Vec<Vec<SegUnit>> = if pinyin {
        segment_pinyin_strict(tables, raw, 2)
    } else {
        segment_zhuyin_paths(tables, raw, 2)
            .into_iter()
            .filter(|p| p.iter().all(|u| !u.is_initial))
            .collect()
    };

    let smask_req = if hans { 2u8 } else { 1u8 };
    let mut prejt_buf = Vec::new();
    let mut key_buf = String::new();
    let mut rows: Vec<(String, f32, Vec<usize>)> = Vec::new();

    for sp in &strict_paths {
        if sp.is_empty() {
            continue;
        }
        if sp.len() == 1 {
            let u0 = &sp[0];
            for c in tables.characters_by_use(hans, &u0.token, u0.tone) {
                let Some(ch) = char::from_u32(model.vocab[c.cid as usize]) else { continue };
                let s = ch.to_string();
                if tables.no_suggest.mentions_no_suggest(&s) && !tables.no_suggest.spelled_by(sp, hans).any(|w| w == s) {
                    continue;
                }
                if !rows.iter().any(|(t, _, _)| t == &s) {
                    // The packer lists a syllable's characters by how often they are used; the weight
                    // follows that order. `log_emit` is P(syllable | character), 0 for any character
                    // with one reading, so it would rank rare 惺 or 騂 above 星 under `xing`.
                    let w = (9800.0 - 30.0 * rows.len() as f32).max(1000.0);
                    rows.push((s, w, Vec::new()));
                    if rows.len() >= limit {
                        break;
                    }
                }
            }
        } else if !sp.is_empty() && sp.len() <= tables.prejt.max_len {
            key_buf.clear();
            for (k, u) in sp.iter().enumerate() {
                if k > 0 { key_buf.push(' '); }
                key_buf.push_str(&u.token);
            }
            let l = sp.len();
            tables.prejt.lookup(hans, &key_buf, &mut prejt_buf);
            for ent in &prejt_buf {
                if ent.len as usize != l {
                    continue;
                }
                let mut cids = Vec::with_capacity(l);
                let mut word = String::with_capacity(l * 3);
                let mut ok = true;
                for (k, u) in sp.iter().enumerate() {
                    if let Some(scands) = tables.syl_cands(hans, &u.token) {
                        let rk = ent.ranks[k] as usize;
                        if rk < scands.len() && tone_matches(scands[rk], u.tone) {
                            let cid = scands[rk].cid as usize;
                            cids.push(cid);
                            word.push(char::from_u32(model.vocab[cid]).unwrap_or('?'));
                            continue;
                        }
                    }
                    ok = false;
                    break;
                }
                if !ok {
                    continue;
                }
                if tables.no_suggest.mentions_no_suggest(&word)
                    && !tables.no_suggest.spelled_by(sp, hans).any(|w| w == word)
                {
                    continue;
                }
                if !rows.iter().any(|(t, _, _)| t == &word) {
                    rows.push((word, ent.tier, cids));
                }
            }
            if !tables.hot_deltas.is_empty() {
                let dkh = fnv1a_40(key_buf.as_bytes(), 0);
                if let Some(dlist) = tables.hot_deltas.get(&dkh) {
                    for dw in dlist {
                        if (dw.script_mask & smask_req) == 0
                            || dw.cids.len() != l
                            || !delta_matches_tones(tables, hans, &dw.cids, &sp)
                        {
                            continue;
                        }
                        if !rows.iter().any(|(t, _, _)| t == &dw.word) {
                            rows.push((dw.word.clone(), dw.tier, dw.cids.clone()));
                        }
                    }
                }
            }
        }
    }

    // Native Zhuyin first-symbol abbreviations (`sc` -> `你好`, `rw` -> `日本`) backed by
    // `MEOWTAB-V7` Sec2 Jianpin + Sec3 ZhuyinMap — eliminates the 5.9 MiB SQLite `zhuyin_initials` table!
    if !pinyin
        && (2..=4).contains(&raw.len())
        && raw.bytes().all(|b| tables.zhuyin.init_to_pinyin(b).is_some())
    {
        key_buf.clear();
        let mut all_inits = true;
        for b in raw.bytes() {
            if let Some(pi) = tables.zhuyin.init_to_pinyin(b) {
                key_buf.push_str(pi);
            } else {
                all_inits = false;
                break;
            }
        }
        if all_inits && key_buf.len() >= 2 {
            let mut jp_buf = Vec::new();
            tables.jianpin.lookup(&key_buf, hans, &mut jp_buf);
            for jw in jp_buf.into_iter().take(32) {
                if tables.no_suggest.mentions_no_suggest(&jw.text) {
                    continue;
                }
                if !rows.iter().any(|(t, _, _)| t == &jw.text) {
                    rows.push((jw.text, f32::from(jw.weight / 8), Vec::new()));
                }
            }
        }
    }

    if rows.is_empty() {
        return;
    }

    // Single-syllable entries already carry calibrated log_emit weights (`cids.is_empty()`).
    // For multi-syllable PREJT entries (`rows.len() <= 8`), score with BOS->EOS LM likelihood
    // alongside tier so common words (`優化`) maintain realistic weight margin over rarer homophones (`油畫`).
    let has_multi = rows.iter().any(|(_, _, cids)| !cids.is_empty());
    let mut scored: Vec<(String, i32)> = Vec::with_capacity(rows.len());
    if has_multi {
        let d = model.d;
        let v = model.v;
        let ld = model.l * d;
        let bos = if hans { model.bos_s } else { model.bos_t };
        let mut eng_ws = EngineWorkspace::default();
        let mut st = vec![0.0f32; ld];
        let mut ov = vec![0.0f32; d];
        let mut logits = vec![0.0f32; v];
        let mut lse = [0.0f32; 1];

        let mut lm_scores = Vec::with_capacity(rows.len());
        let mut best_lm = f32::NEG_INFINITY;
        for (_, tier, cids) in &rows {
            if cids.is_empty() {
                lm_scores.push((0.0f32, *tier));
                continue;
            }
            st.fill(0.0);
            model.step_batch(&[bos], &mut st, &mut ov, &mut eng_ws, None);
            let mut sum_lp = 0.0f32;
            for &cid in cids {
                model.head_lse_batch(&ov, 1, &mut logits, &mut lse, &mut eng_ws, None);
                sum_lp += logits[cid] - lse[0];
                model.step_batch(&[cid], &mut st, &mut ov, &mut eng_ws, None);
            }
            model.head_lse_batch(&ov, 1, &mut logits, &mut lse, &mut eng_ws, None);
            sum_lp += logits[model.eos_id] - lse[0];
            if sum_lp > best_lm {
                best_lm = sum_lp;
            }
            lm_scores.push((sum_lp, *tier));
        }
        for ((txt, raw_w, cids), (lm, tier)) in rows.into_iter().zip(lm_scores.into_iter()) {
            let w = if cids.is_empty() {
                raw_w as i32
            } else {
                let delta = (lm - best_lm).max(-10.0);
                (2200.0 + tier * 500.0 + delta * 550.0).clamp(1500.0, 9800.0) as i32
            };
            scored.push((txt, w));
        }
    } else {
        for (txt, raw_w, _) in rows {
            scored.push((txt, raw_w as i32));
        }
    }

    scored.sort_by(|a, b| b.1.cmp(&a.1));
    for (txt, w) in scored.into_iter().take(limit) {
        out_texts.push(txt);
        out_weights.push(w);
    }
}

/// Fast exact dictionary existence check over `MEOWTAB-V7` (single syllable or PREJT word).
pub fn has_exact_nano(tables: &NanoTables, raw: &str, pinyin: bool) -> bool {
    if raw.is_empty() {
        return false;
    }
    let strict_paths: Vec<Vec<SegUnit>> = if pinyin {
        segment_pinyin_strict(tables, raw, 2)
    } else {
        segment_zhuyin_paths(tables, raw, 2)
            .into_iter()
            .filter(|p| p.iter().all(|u| !u.is_initial))
            .collect()
    };
    let mut prejt_buf = Vec::new();
    let mut key_buf = String::new();
    for sp in &strict_paths {
        if sp.len() == 1 {
            if let Some(cands) = tables.syl_cands(false, &sp[0].token) {
                if cands.iter().any(|c| tone_matches(*c, sp[0].tone)) {
                    return true;
                }
            }
        } else if !sp.is_empty() && sp.len() <= tables.prejt.max_len {
            key_buf.clear();
            for (k, u) in sp.iter().enumerate() {
                if k > 0 { key_buf.push(' '); }
                key_buf.push_str(&u.token);
            }
            tables.prejt.lookup(false, &key_buf, &mut prejt_buf);
            if prejt_buf.iter().any(|e| e.len as usize == sp.len()) {
                return true;
            }
            tables.prejt.lookup(true, &key_buf, &mut prejt_buf);
            if prejt_buf.iter().any(|e| e.len as usize == sp.len()) {
                return true;
            }
        }
    }
    false
}

/// `pair`, the likeliest two characters after the text before the cursor, unless it stops inside a word: then with the
/// next character (去超 → 去超市), or `None` when that does not end a word either. `state` is the model's after the
/// first of them.
fn whole_words(
    model: &NanoModel,
    tables: &NanoTables,
    hans: bool,
    japanese: bool,
    pair: [char; 2],
    state: &[f32],
    eng_ws: &mut EngineWorkspace,
) -> Option<String> {
    let text: String = pair.iter().collect();
    if japanese || is_listed_word(model, tables, hans, pair) {
        return Some(text);
    }
    let (mut state, mut out) = (state.to_vec(), vec![0.0f32; model.d]);
    model.step_batch(&[model.char_id(pair[1])], &mut state, &mut out, eng_ws, None);
    let (mut logits, mut lse) = (vec![0.0f32; model.v], [0.0f32; 1]);
    model.head_lse_batch(&out, 1, &mut logits, &mut lse, eng_ws, shared_pool());
    let next = (8..model.v).max_by(|&a, &b| logits[a].total_cmp(&logits[b]))?;
    let next = char::from_u32(model.vocab[next])?;
    is_listed_word(model, tables, hans, [pair[1], next]).then(|| format!("{text}{next}"))
}

/// Whether the tables list the two characters as a word, under any of their readings.
fn is_listed_word(model: &NanoModel, tables: &NanoTables, hans: bool, pair: [char; 2]) -> bool {
    let readings = |ch: char| {
        let cid = model.char_id(ch);
        tables.valid_syls_sorted.iter().filter_map(move |syl| {
            let rank = tables.syl_cands(hans, syl)?.iter().position(|c| c.cid as usize == cid)?;
            Some((syl, rank))
        })
    };
    let mut entries = Vec::new();
    readings(pair[0]).any(|(first, a)| {
        readings(pair[1]).any(|(second, b)| {
            tables.prejt.lookup_any_tone(hans, &format!("{first} {second}"), &mut entries);
            entries.iter().any(|e| e.len == 2 && e.ranks[0] as usize == a && e.ranks[1] as usize == b)
        })
    })
}

/// Neural next-word prediction + Emoji association (replaces 6 MB `mimo_assoc.bin` & 1.4 MB `mimo_jp_next.bin`!).
pub fn predict_next_nano(
    model: &NanoModel,
    tables: &NanoTables,
    context: &str,
    hans: bool,
    japanese_mode: bool,
    limit: usize,
    ws: &mut NanoScratch,
    out: &mut DecodeOutputSoA,
) {
    out.clear();
    if context.is_empty() || limit == 0 {
        return;
    }

    // 1) Check curated Emoji / Kaomoji trigger on trailing 1..=4 chars of context
    if !japanese_mode {
        let chars: Vec<char> = context.chars().collect();
        for l in (1..=4.min(chars.len())).rev() {
            let tail: String = chars[chars.len() - l..].iter().collect();
            if let Some(emojis) = tables.emoji_for(&tail) {
                for em in emojis.iter().take(2) {
                    if !out.contains_text(em) && out.len() < limit {
                        out.push(em, 0, CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32, 100.0);
                    }
                }
                break;
            }
        }
    }

    // 2) Step `MeowNano` over the last 12 chars of context and expand top next 1-char & 2-char continuations!
    let d = model.d;
    let v = model.v;
    let ld = model.l * d;
    let pool = shared_pool();

    let bos = if japanese_mode {
        model.bos_ja
    } else if hans {
        model.bos_s
    } else {
        model.bos_t
    };

    let mut st = vec![0.0f32; ld];
    let mut ov = vec![0.0f32; d];
    model.step_batch(&[bos], &mut st, &mut ov, &mut ws.eng_ws, None);

    let ctx_chars: Vec<char> = context.chars().collect();
    let start = ctx_chars.len().saturating_sub(12);
    for &ch in &ctx_chars[start..] {
        let cid = model.char_id(ch);
        model.step_batch(&[cid], &mut st, &mut ov, &mut ws.eng_ws, None);
    }

    ws.ensure_parent(1, d, v);
    ws.parent_outs[..d].copy_from_slice(&ov);
    model.head_lse_batch(&ws.parent_outs[..d], 1, &mut ws.parent_logits[..v], &mut ws.parent_lse[..1], &mut ws.eng_ws, pool);

    // Gather top-12 valid CJK / Kana next characters
    let lse = ws.parent_lse[0];
    let mut top1: Vec<(f32, usize, char)> = Vec::new();
    for cid in 8..v {
        if let Some(ch) = char::from_u32(model.vocab[cid]) {
            let valid = if japanese_mode {
                ('\u{3040}'..='\u{30FF}').contains(&ch) || ('\u{4E00}'..='\u{9FFF}').contains(&ch)
            } else {
                ('\u{4E00}'..='\u{9FFF}').contains(&ch)
            };
            if valid {
                let lp = ws.parent_logits[cid] - lse;
                if top1.len() < 12 || lp > top1[top1.len() - 1].0 {
                    top1.push((lp, cid, ch));
                    top1.sort_by(|a, b| b.0.total_cmp(&a.0));
                    top1.truncate(12);
                }
            }
        }
    }

    if top1.is_empty() {
        return;
    }

    // Batch-expand top-8 first chars by 1 step to form natural 2-char next words!
    let nb = top1.len().min(8);
    ws.ensure_batch(nb, ld, d, v);
    ws.batch_tids.clear();
    for bi in 0..nb {
        ws.batch_tids.push(top1[bi].1);
        ws.batch_states[bi * ld..(bi + 1) * ld].copy_from_slice(&st);
    }
    model.step_batch(&ws.batch_tids, &mut ws.batch_states[..nb * ld], &mut ws.batch_outs[..nb * d], &mut ws.eng_ws, pool);
    model.head_lse_batch(
        &ws.batch_outs[..nb * d],
        nb,
        &mut ws.batch_logits[..nb * v],
        &mut ws.batch_lse[..nb],
        &mut ws.eng_ws,
        pool,
    );

    let mut preds: Vec<(f32, String)> = Vec::new();
    let tail_ctx: String = ctx_chars[ctx_chars.len().saturating_sub(4)..].iter().collect();
    for bi in 0..nb {
        let (lp1, _, ch1) = top1[bi];
        let s1 = ch1.to_string();
        // Check best 2nd char continuation
        let lse2 = ws.batch_lse[bi];
        let mut best_c2 = ('\0', f32::NEG_INFINITY);
        for cid2 in 8..v {
            if let Some(ch2) = char::from_u32(model.vocab[cid2]) {
                let valid = if japanese_mode {
                    ('\u{3040}'..='\u{30FF}').contains(&ch2) || ('\u{4E00}'..='\u{9FFF}').contains(&ch2)
                } else {
                    ('\u{4E00}'..='\u{9FFF}').contains(&ch2)
                };
                if valid {
                    let lp2 = ws.batch_logits[bi * v + cid2] - lse2;
                    if lp2 > best_c2.1 {
                        best_c2 = (ch2, lp2);
                    }
                }
            }
        }
        // Offer 2-char continuation when strongly cohesive (lp2 > -2.2), plus 1-char continuation
        if best_c2.1 > -2.2 && best_c2.0 != '\0' {
            let state = &ws.batch_states[bi * ld..(bi + 1) * ld];
            if let Some(s2) = whole_words(model, tables, hans, japanese_mode, [ch1, best_c2.0], state, &mut ws.eng_ws) {
                let combined = format!("{tail_ctx}{s2}");
                if !tables.no_suggest.mentions_no_suggest(&s2) && !tables.no_suggest.mentions_no_suggest(&combined) {
                    preds.push((lp1 + 0.35 * best_c2.1 + 0.3, s2));
                }
            }
        }
        let combined1 = format!("{tail_ctx}{s1}");
        if !tables.no_suggest.mentions_no_suggest(&s1) && !tables.no_suggest.mentions_no_suggest(&combined1) {
            preds.push((lp1, s1));
        }
    }
    preds.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (sc, txt) in preds {
        if !out.contains_text(&txt) && out.len() < limit {
            out.push(&txt, 0, CandidateKind::Path as u32, CandidateScoreKind::Path as u32, f64::from(sc));
        }
    }
}
