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
    generate_fuzzy_paths, generate_typo_and_fuzzy_paths, segment_pinyin_paths, segment_pinyin_strict,
    segment_zhuyin_paths, SegUnit,
};
use super::tables::{fnv1a_40, JianpinWord, NanoTables, PrejtEntry, SylCand};
use crate::reading::CANDIDATE_LIMIT;
use crate::workspace::DecodeOutputSoA;
use crate::{CandidateKind, CandidateScoreKind};

/// Bit-exact causal GRU prefix beam snapshot for O(1) incremental keystroke decoding.
/// Because every `pos` reads at most `units[pos .. pos + span_win]` and writes only into
/// `buckets[pos + 1 ..= pos + span_win]`, caching the `span_win` active buckets before each
/// `pos` makes consecutive keystrokes share 100% bit-identical prefix states!
#[derive(Clone)]
struct PrefixBeamSlot {
    hans: bool,
    mixed: bool,
    allow_ja: bool,
    beam_size: usize,
    jump_bits: u32,
    span_win: usize,
    context: String,
    units: Vec<super::segment::SegUnit>,
    /// For each `pos` in `0..units.len()`, snapshot of `buckets[pos .. (pos + span_win).min(n_tok + 1)]`.
    snapshots: Vec<Vec<Vec<BeamItem>>>,
    /// Prefix offers recorded at each `pos` (empty at `pos == 0`).
    prefix_offers: Vec<Vec<(usize, f32, String)>>,
}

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
    prefix_cache: Vec<PrefixBeamSlot>,
}

impl std::fmt::Debug for NanoScratch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NanoScratch")
            .field("prefix_cache_slots", &self.prefix_cache.len())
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
    out_vec: Vec<f32>,
    states: Vec<f32>,
}

#[derive(Clone, Copy)]
enum SpanKind {
    Prejt { len: usize, tier: f32, is_delta: bool },
    Jianpin { weight: u16 },
    English { atomic: f32 },
    Japanese { atomic: f32 },
}

struct SpanJob {
    target_pos: usize,
    parent_idx: usize,
    kind: SpanKind,
    cids: Vec<usize>,
    word: String,
    c1_lp: f32,
    span_lm: f32,
    states: Vec<f32>,
    out_vec: Vec<f32>,
}

#[inline]
fn log_sum_exp(a: f32, b: f32) -> f32 {
    let m = a.max(b);
    m + ((a - m).exp() + (b - m).exp()).ln()
}

#[inline]
fn tone_matches(cand: SylCand, tone: u8) -> bool {
    tone == 0 || (cand.tone_mask & (1u8 << (tone - 1))) != 0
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

/// Decodes ONE segmented `units` path with `MeowNano` neural beam search, returning:
///   `(ranked_full_candidates, prefix_candidates_per_pos)`.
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
    ws: &mut NanoScratch,
) -> (Vec<(f32, String)>, Vec<(usize, f32, String)>) {
    let n_tok = units.len();
    if n_tok == 0 {
        return (Vec::new(), Vec::new());
    }
    let d = model.d;
    let v = model.v;
    let ld = model.l * d;
    let pool = shared_pool();

    let span_win = tables.prejt.max_len.max(4);
    let jump_bits = jump_bonus.to_bits();
    let mut buckets: Vec<Vec<BeamItem>> = vec![Vec::new(); n_tok + 1];
    let mut prefix_offers_by_pos: Vec<Vec<(usize, f32, String)>> = vec![Vec::new(); n_tok];
    let mut snapshots: Vec<Vec<Vec<BeamItem>>> = Vec::new();
    let save_cache = n_tok >= 4 && beam_size >= 8;

    // Bit-exact causal GRU prefix cache lookup: reuse all iterations `0..start_pos` whose
    // lookahead `[p .. p + span_win]` lies strictly inside the unchanged `units[0..shared]`!
    let mut start_pos = 0usize;
    let mut best_slot: Option<(usize, usize)> = None;
    if save_cache {
        for (si, slot) in ws.prefix_cache.iter().enumerate() {
            if slot.hans == hans
                && slot.mixed == mixed
                && slot.allow_ja == allow_ja
                && slot.beam_size == beam_size
                && slot.jump_bits == jump_bits
                && slot.span_win == span_win
                && slot.context == context
            {
                let shared = slot.units.iter().zip(units.iter()).take_while(|(a, b)| a == b).count();
                if shared >= span_win {
                    let cand_start = (shared - (span_win - 1)).min(slot.snapshots.len().saturating_sub(1));
                    if cand_start > start_pos {
                        start_pos = cand_start;
                        best_slot = Some((si, cand_start));
                    }
                }
            }
        }
    }

    if let Some((si, sp)) = best_slot {
        let slot = &ws.prefix_cache[si];
        let snap = &slot.snapshots[sp];
        for (off, bvec) in snap.iter().enumerate() {
            if sp + off <= n_tok {
                buckets[sp + off] = bvec.clone();
            }
        }
        for p in 0..sp {
            prefix_offers_by_pos[p] = slot.prefix_offers[p].clone();
        }
        snapshots.reserve(n_tok);
        for p in 0..sp {
            snapshots.push(slot.snapshots[p].clone());
        }
    } else {
        let bos = if mixed {
            if hans { model.bos_mix_s } else { model.bos_mix_t }
        } else if hans {
            model.bos_s
        } else {
            model.bos_t
        };

        let mut init_states = vec![0.0f32; ld];
        let mut init_out = vec![0.0f32; d];
        model.step_batch(&[bos], &mut init_states, &mut init_out, &mut ws.eng_ws, None);

        // Condition on up to the last 8 characters of left context (`segment_context` / `picked_context`)
        if !context.is_empty() {
            let ctx_chars: Vec<char> = context.chars().collect();
            let start = ctx_chars.len().saturating_sub(8);
            for &ch in &ctx_chars[start..] {
                let cid = model.char_id(ch);
                model.step_batch(&[cid], &mut init_states, &mut init_out, &mut ws.eng_ws, None);
            }
        }
        buckets[0].push(BeamItem { score: 0.0, text: String::new(), out_vec: init_out, states: init_states });
        if save_cache {
            snapshots.reserve(n_tok);
        }
    }

    let smask_req = if hans { 2u8 } else { 1u8 };

    for pos in start_pos..n_tok {
        if save_cache {
            let end_b = (pos + span_win).min(n_tok + 1);
            snapshots.push(buckets[pos..end_b].to_vec());
        }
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

        // Batched SDOT head + NEON LSE for all parent beams
        ws.ensure_parent(n_beam, d, v);
        for (pi, parent) in dedup.iter().enumerate() {
            ws.parent_outs[pi * d..(pi + 1) * d].copy_from_slice(&parent.out_vec);
        }
        model.head_lse_batch(
            &ws.parent_outs[..n_beam * d],
            n_beam,
            &mut ws.parent_logits[..n_beam * v],
            &mut ws.parent_lse[..n_beam],
            &mut ws.eng_ws,
            pool,
        );

        let u = &units[pos];
        let tok = u.token.as_str();
        let cands_opt = if u.is_initial { None } else { tables.syl_cands(hans, tok) };

        // 1) Chinese 1-syllable arc (full syllable OR bare-initial prefix expansion!)
        let mut next_cands: Vec<(f32, usize, u16)> = Vec::new();
        if let Some(cands) = cands_opt {
            next_cands.reserve(n_beam * cands.len());
            for (pi, parent) in dedup.iter().enumerate() {
                let lbase = pi * v;
                let lse = ws.parent_lse[pi];
                for &c in cands {
                    if !tone_matches(c, u.tone) {
                        continue;
                    }
                    let lp = ws.parent_logits[lbase + c.cid as usize] - lse;
                    next_cands.push((parent.score + lp + c.log_emit, pi, c.cid));
                }
            }
        } else if u.is_initial {
            // Bare initial: expand across all valid syllables starting with `tok` (e.g. `d` -> `de/da/dao/dui...`).
            let single_init = n_tok == 1 && context.is_empty();
            let per_syl_cap = if single_init { 8 } else { 4 };
            let mut init_cids: Vec<(u16, f32)> = Vec::new();
            let mut seen_cids: Vec<u16> = Vec::new();
            for syl in &tables.valid_syls_sorted {
                if !syl.starts_with(tok) {
                    continue;
                }
                if let Some(cands) = tables.syl_cands(hans, syl) {
                    let mut taken = 0usize;
                    for (rank, &c) in cands.iter().enumerate() {
                        if !tone_matches(c, u.tone) {
                            continue;
                        }
                        // When an explicit tone is typed on a bare initial (e.g. `wod4`), keep primary
                        // readings (top-2 per syllable) so rare secondary polyphones (`的` as `di4`) don't leak.
                        if u.tone > 0 && rank >= 2 {
                            break;
                        }
                        if !seen_cids.contains(&c.cid) {
                            seen_cids.push(c.cid);
                            init_cids.push((c.cid, c.log_emit));
                        }
                        taken += 1;
                        if taken >= per_syl_cap {
                            break;
                        }
                    }
                }
            }
            for (pi, parent) in dedup.iter().enumerate() {
                let lbase = pi * v;
                let lse = ws.parent_lse[pi];
                for &(cid, le) in &init_cids {
                    let lp = ws.parent_logits[lbase + cid as usize] - lse;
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
            let nc = next_cands.len();
            ws.ensure_batch(nc, ld, d, v);
            ws.batch_tids.clear();
            for (bi, &(_, pi, cid)) in next_cands.iter().enumerate() {
                ws.batch_tids.push(cid as usize);
                ws.batch_states[bi * ld..(bi + 1) * ld].copy_from_slice(&dedup[pi].states);
            }
            model.step_batch(
                &ws.batch_tids,
                &mut ws.batch_states[..nc * ld],
                &mut ws.batch_outs[..nc * d],
                &mut ws.eng_ws,
                pool,
            );
            for (bi, &(sc, pi, cid)) in next_cands.iter().enumerate() {
                let ch = char::from_u32(model.vocab[cid as usize]).unwrap_or('?');
                let mut txt = dedup[pi].text.clone();
                txt.push(ch);
                buckets[pos + 1].push(BeamItem {
                    score: sc,
                    text: txt,
                    out_vec: ws.batch_outs[bi * d..(bi + 1) * d].to_vec(),
                    states: ws.batch_states[bi * ld..(bi + 1) * ld].to_vec(),
                });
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
                tables.prejt.lookup(hans, &ws.key_buf, &mut ws.prejt_buf);
                for ei in 0..ws.prejt_buf.len() {
                    let ent = ws.prejt_buf[ei];
                    if ent.len as usize != l { continue; }
                    let mut cids = Vec::with_capacity(l);
                    let mut word = String::with_capacity(l * 3);
                    let mut ok = true;
                    for k in 0..l {
                        if let Some(scands) = tables.syl_cands(hans, &units[pos + k].token) {
                            let rk = ent.ranks[k] as usize;
                            if rk < scands.len() && tone_matches(scands[rk], units[pos + k].tone) {
                                let cid = scands[rk].cid as usize;
                                cids.push(cid);
                                word.push(char::from_u32(model.vocab[cid]).unwrap_or('?'));
                                continue;
                            }
                        }
                        ok = false;
                        break;
                    }
                    if !ok { continue; }
                    for pi in 0..n_par {
                        let c1_lp = ws.parent_logits[pi * v + cids[0]] - ws.parent_lse[pi];
                        if l == 2 && c1_lp < -9.5 { continue; }
                        jobs.push(SpanJob {
                            target_pos: pos + l,
                            parent_idx: pi,
                            kind: SpanKind::Prejt { len: l, tier: ent.tier, is_delta: false },
                            cids: cids.clone(),
                            word: word.clone(),
                            c1_lp,
                            span_lm: c1_lp,
                            states: dedup[pi].states.clone(),
                            out_vec: vec![0.0f32; d],
                        });
                    }
                }
                if !tables.hot_deltas.is_empty() {
                    let dkh = fnv1a_40(ws.key_buf.as_bytes(), 0);
                    if let Some(dlist) = tables.hot_deltas.get(&dkh) {
                        for dw in dlist {
                            if (dw.script_mask & smask_req) == 0 || dw.cids.len() != l {
                                continue;
                            }
                            for pi in 0..n_par {
                                let c1_lp = ws.parent_logits[pi * v + dw.cids[0]] - ws.parent_lse[pi];
                                if l == 2 && c1_lp < -9.5 { continue; }
                                jobs.push(SpanJob {
                                    target_pos: pos + l,
                                    parent_idx: pi,
                                    kind: SpanKind::Prejt { len: l, tier: dw.tier, is_delta: true },
                                    cids: dw.cids.clone(),
                                    word: dw.word.clone(),
                                    c1_lp,
                                    span_lm: c1_lp,
                                    states: dedup[pi].states.clone(),
                                    out_vec: vec![0.0f32; d],
                                });
                            }
                        }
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
            ws.key_buf.clear();
            for k in 0..l {
                ws.key_buf.push_str(&units[pos + k].token);
            }
            tables.jianpin.lookup(&ws.key_buf, hans, &mut ws.jianpin_buf);
            for ji in 0..ws.jianpin_buf.len() {
                let jw = &ws.jianpin_buf[ji];
                let cids: Vec<usize> = jw.text.chars().map(|ch| model.char_id(ch)).collect();
                if cids.is_empty() { continue; }
                for pi in 0..n_par {
                    let c1_lp = ws.parent_logits[pi * v + cids[0]] - ws.parent_lse[pi];
                    jobs.push(SpanJob {
                        target_pos: pos + l,
                        parent_idx: pi,
                        kind: SpanKind::Jianpin { weight: jw.weight },
                        cids: cids.clone(),
                        word: jw.text.clone(),
                        c1_lp,
                        span_lm: c1_lp,
                        states: dedup[pi].states.clone(),
                        out_vec: vec![0.0f32; d],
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
                let surface = latin_sp.map(|l| l.spelling.as_str()).unwrap_or(tok);
                let cids: Vec<usize> = surface.chars().map(|c| model.char_id(c)).collect();
                for pi in 0..n_mpar {
                    let c1_lp = ws.parent_logits[pi * v + cids[0]] - ws.parent_lse[pi];
                    jobs.push(SpanJob {
                        target_pos: pos + 1,
                        parent_idx: pi,
                        kind: SpanKind::English { atomic: atomic_en },
                        cids: cids.clone(),
                        word: surface.to_owned(),
                        c1_lp,
                        span_lm: c1_lp,
                        states: dedup[pi].states.clone(),
                        out_vec: vec![0.0f32; d],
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
                        let c1_lp = ws.parent_logits[pi * v + cids[0]] - ws.parent_lse[pi];
                        jobs.push(SpanJob {
                            target_pos: pos + 1,
                            parent_idx: pi,
                            kind: SpanKind::Japanese { atomic: atomic_ja },
                            cids: cids.clone(),
                            word: surf.clone(),
                            c1_lp,
                            span_lm: c1_lp,
                            states: dedup[pi].states.clone(),
                            out_vec: vec![0.0f32; d],
                        });
                    }
                }
            }
        }

        // Execute ALL span jobs in synchronized batched SDOT waves
        if !jobs.is_empty() {
            let max_steps = jobs.iter().map(|j| j.cids.len()).max().unwrap_or(0);
            let mut active_idx: Vec<usize> = (0..jobs.len()).collect();
            for step in 0..max_steps {
                active_idx.retain(|&ji| step < jobs[ji].cids.len());
                let nb = active_idx.len();
                if nb == 0 {
                    break;
                }
                ws.ensure_batch(nb, ld, d, v);
                if step >= 1 {
                    for (bi, &ji) in active_idx.iter().enumerate() {
                        ws.batch_outs[bi * d..(bi + 1) * d].copy_from_slice(&jobs[ji].out_vec);
                    }
                    model.head_lse_batch(
                        &ws.batch_outs[..nb * d],
                        nb,
                        &mut ws.batch_logits[..nb * v],
                        &mut ws.batch_lse[..nb],
                        &mut ws.eng_ws,
                        pool,
                    );
                    for (bi, &ji) in active_idx.iter().enumerate() {
                        let cid = jobs[ji].cids[step];
                        jobs[ji].span_lm += ws.batch_logits[bi * v + cid] - ws.batch_lse[bi];
                    }
                }
                ws.batch_tids.clear();
                for (bi, &ji) in active_idx.iter().enumerate() {
                    ws.batch_tids.push(jobs[ji].cids[step]);
                    ws.batch_states[bi * ld..(bi + 1) * ld].copy_from_slice(&jobs[ji].states);
                }
                model.step_batch(
                    &ws.batch_tids,
                    &mut ws.batch_states[..nb * ld],
                    &mut ws.batch_outs[..nb * d],
                    &mut ws.eng_ws,
                    pool,
                );
                for (bi, &ji) in active_idx.iter().enumerate() {
                    jobs[ji].states.copy_from_slice(&ws.batch_states[bi * ld..(bi + 1) * ld]);
                    jobs[ji].out_vec.copy_from_slice(&ws.batch_outs[bi * d..(bi + 1) * d]);
                }
            }

            for job in jobs {
                let mix_s = match job.kind {
                    SpanKind::Prejt { len, tier, is_delta } => {
                        let jb = if is_delta { jump_bonus + 0.6 } else { jump_bonus };
                        if len == 2 {
                            let mult = if n_tok == 2 { 0.34 } else { 0.18 };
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
                        let w_prior = ((f32::from(weight) - 4500.0) / 1200.0).clamp(0.0, 3.0);
                        job.span_lm + 0.55 * w_prior
                    }
                    SpanKind::English { atomic } | SpanKind::Japanese { atomic } => {
                        log_sum_exp(job.span_lm, atomic)
                    }
                };
                let mut txt = dedup[job.parent_idx].text.clone();
                if matches!(job.kind, SpanKind::English { .. }) {
                    append_en_word(&mut txt, &job.word);
                } else {
                    txt.push_str(&job.word);
                }
                buckets[job.target_pos].push(BeamItem {
                    score: dedup[job.parent_idx].score + mix_s,
                    text: txt,
                    out_vec: job.out_vec,
                    states: job.states,
                });
            }
        }
    }

    // Final EOS calibration in ONE batched SDOT pass!
    if save_cache && snapshots.len() == n_tok {
        let new_slot = PrefixBeamSlot {
            hans,
            mixed,
            allow_ja,
            beam_size,
            jump_bits,
            span_win,
            context: context.to_owned(),
            units: units.to_vec(),
            snapshots,
            prefix_offers: prefix_offers_by_pos.clone(),
        };
        if let Some((si, _)) = best_slot {
            ws.prefix_cache[si] = new_slot;
        } else {
            if ws.prefix_cache.len() >= 3 {
                ws.prefix_cache.remove(0);
            }
            ws.prefix_cache.push(new_slot);
        }
    }

    let prefix_offers: Vec<(usize, f32, String)> = prefix_offers_by_pos.into_iter().flatten().collect();

    let mut final_beams = std::mem::take(&mut buckets[n_tok]);
    if final_beams.is_empty() {
        return (Vec::new(), prefix_offers);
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

    let nf = uniq_f.len();
    ws.ensure_parent(nf, d, v);
    for (bi, item) in uniq_f.iter().enumerate() {
        ws.parent_outs[bi * d..(bi + 1) * d].copy_from_slice(&item.out_vec);
    }
    model.head_lse_batch(
        &ws.parent_outs[..nf * d],
        nf,
        &mut ws.parent_logits[..nf * v],
        &mut ws.parent_lse[..nf],
        &mut ws.eng_ws,
        pool,
    );
    let mut ranked: Vec<(f32, String)> = Vec::with_capacity(nf);
    for (bi, item) in uniq_f.iter().enumerate() {
        let sc = item.score + (ws.parent_logits[bi * v + model.eos_id] - ws.parent_lse[bi]);
        ranked.push((sc, item.text.clone()));
    }
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    (ranked, prefix_offers)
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
    ws: &mut NanoScratch,
    out: &mut DecodeOutputSoA,
) {
    out.clear();
    if raw_input.is_empty() {
        return;
    }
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
    if pinyin && !complete_only && bare_alpha.len() >= 2 && raw_input.bytes().all(|b| b.is_ascii_alphabetic()) {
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
            if allow_over_strict {
                out.push(&lat.spelling, raw_input.len(), CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32, f64::from(lat.weight));
                if lat.spelling != bare_alpha {
                    out.push(&bare_alpha, raw_input.len(), CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32, f64::from(lat.weight) - 10.0);
                }
                return;
            }
        }
        if strict_paths.is_empty() {
            if let Some(&en_sc) = tables.en_words.get(&bare_alpha) {
                if en_sc >= 7.0 {
                    out.push(&bare_alpha, raw_input.len(), CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32, f64::from(en_sc) * 400.0);
                    return;
                }
            }
        }
    }

    // 2) Exact blocked-word full-spelling check (if user literally typed the full spelling of a never-volunteer word!)
    let mut exact_blocked: Vec<String> = Vec::new();
    if pinyin && !bare_alpha.is_empty() && !strict_paths.is_empty() {
        for w in tables.no_suggest.exact_words_for_bare(&bare_alpha, hans) {
            exact_blocked.push(w.to_owned());
        }
    }

    // 3) Choose candidate segmentations:
    //    - Pinyin: when strict full-syllable paths exist, keep pure Chinese decoding (mixed=false!) so
    //      spurious EN/JA subwords (`dude` in `chengdude`, `kanji` in `kanjiguang`, `shashou` in `shashoucang`)
    //      NEVER hijack clean Chinese Pinyin! Only allow flex/mixed/abbrev paths when strict is empty OR
    //      for short inputs (<= 10 bytes) that may be Jianpin/mixed-initials (`ne`, `wod`, `woxhn`, `zmb`).
    let mut paths: Vec<Vec<SegUnit>> = Vec::new();
    if pinyin {
        for p in strict_paths.iter().take(2) {
            paths.push(p.clone());
        }
        if paths.is_empty() || (!complete_only && raw_input.len() <= 10) {
            let flex = segment_pinyin_paths(tables, raw_input, 2, allow_ja);
            for p in flex {
                let has_init = p.iter().any(|u| u.is_initial);
                let has_non_syl = p.iter().any(|u| !u.is_initial && !tables.is_valid_syl(&u.token));
                // When strict_paths is non-empty, NEVER inject spurious EN/JA subwords; only allow Jianpin/initials!
                if paths.is_empty() || (!has_non_syl && has_init && p.len() >= 2) {
                    if !paths.contains(&p) {
                        paths.push(p);
                    }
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
    }

    // Special guard: single bare initial in Zhuyin (e.g. `s` = ㄋ) returns only single characters!
    if !pinyin && raw_input.len() == 1 && !paths.is_empty() && paths[0].len() == 1 && paths[0][0].is_initial {
        let init_py = &paths[0][0].token;
        let mut chars: Vec<(f32, String)> = Vec::new();
        for syl in &tables.valid_syls_sorted {
            if !syl.starts_with(init_py) { continue; }
            if let Some(cands) = tables.syl_cands(hans, syl) {
                for c in cands.iter().take(3) {
                    if let Some(ch) = char::from_u32(model.vocab[c.cid as usize]) {
                        let s = ch.to_string();
                        if !chars.iter().any(|(_, t)| t == &s) {
                            chars.push((c.log_emit, s));
                        }
                    }
                }
            }
        }
        chars.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (sc, txt) in chars.into_iter().take(CANDIDATE_LIMIT) {
            out.push(&txt, raw_input.len(), CandidateKind::Partial as u32, CandidateScoreKind::Lexicon as u32, f64::from(sc));
        }
        return;
    }

    // Guard: very long runs of pure bare Zhuyin first-symbols (`>= 16` symbols) stay bounded to
    // short prefixes rather than synthesizing a 20-char spam phrase.
    if !pinyin && raw_input.len() >= 16 && paths.first().is_some_and(|p| p.iter().all(|u| u.is_initial)) {
        let short_p: Vec<SegUnit> = paths[0].iter().take(4).cloned().collect();
        let (ranked, _) = decode_units_beam(model, tables, &short_p, context, hans, false, false, 8, 2.8, ws);
        for (sc, txt) in ranked.into_iter().take(8) {
            if !tables.no_suggest.mentions_no_suggest(&txt) {
                out.push(&txt, short_p.last().map_or(0, |u| u.byte_end), CandidateKind::Partial as u32, CandidateScoreKind::Path as u32, f64::from(sc));
            }
        }
        return;
    }

    let mut all_full: Vec<(f32, String, u32, u32)> = Vec::new();
    let mut all_prefixes: Vec<(usize, f32, String)> = Vec::new();
    let mut primary_units: Option<Vec<SegUnit>> = None;
    let is_single_valid_syl = pinyin && raw_input.len() <= 4 && tables.is_valid_syl(&bare_alpha) && strict_paths.first().is_some_and(|sp| sp.len() == 1);

    for (pi, path) in paths.iter().enumerate() {
        if primary_units.is_none() {
            primary_units = Some(path.clone());
        }
        let has_init = path.iter().any(|u| u.is_initial);
        let has_en_ja = path.iter().any(|u| !u.is_initial && !tables.is_valid_syl(&u.token));
        let path_beam = if pi == 0 { beam_size } else { beam_size.min(8) };
        let (ranked, prefixes) = decode_units_beam(
            model,
            tables,
            path,
            context,
            hans,
            pinyin && has_en_ja,
            allow_ja,
            path_beam,
            2.8,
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
        let en_then_init = has_en_ja && path.last().is_some_and(|u| u.is_initial);
        for (sc, txt) in ranked {
            // Strict never-volunteer check!
            if tables.no_suggest.mentions_no_suggest(&txt) && !tables.no_suggest.spells_exact(raw_input, &txt) {
                continue;
            }
            let adj_sc = if is_single_valid_syl && has_init {
                sc - 6.0
            } else if has_init && strict_multi {
                sc - 2.2
            } else if has_init && !strict_paths.is_empty() {
                sc - 0.5
            } else if en_then_init {
                sc - 3.5
            } else {
                sc
            };
            all_full.push((adj_sc, txt, kind, skind));
        }
        if pi == 0 {
            all_prefixes = prefixes;
        }
    }

    // Direct whole-input Jianpin table lookup for short Pinyin/Zhuyin abbreviated words (`ne -> 女兒`, `wod -> 我的`, `xianz -> 現在`)
    if !complete_only && raw_input.len() <= 10 && !raw_input.bytes().any(|b| b.is_ascii_digit() && pinyin) && !is_single_valid_syl {
        let jp_key = if pinyin {
            bare_alpha.clone()
        } else {
            // Convert Zhuyin full/init sequence to normalized Pinyin key for direct Jianpin match!
            paths.first().map(|p| p.iter().map(|u| u.token.as_str()).collect::<String>()).unwrap_or_default()
        };
        if jp_key.len() >= 2 {
            tables.jianpin.lookup(&jp_key, hans, &mut ws.jianpin_buf);
            let jp_hits = ws.jianpin_buf.clone();
            let strict_multi = strict_paths.first().is_some_and(|sp| sp.len() >= 2);
            for jw in jp_hits {
                if tables.no_suggest.mentions_no_suggest(&jw.text) {
                    continue;
                }
                if !all_full.iter().any(|(_, t, _, _)| t == &jw.text) {
                    let base = if strict_multi { -12.0 } else if !strict_paths.is_empty() { -9.5 } else { -7.5 };
                    let sc = base + (f32::from(jw.weight) - 4500.0) / 700.0;
                    all_full.push((sc, jw.text, CandidateKind::Correction as u32, CandidateScoreKind::Lexicon as u32));
                }
            }
        }
    }

        // 4) Typo & Fuzzy Pinyin recovery (`nangul->難過`, `texiap->特效`, `shijiabugou->時間不夠`, `fuzzy_initial/final`)
    if pinyin && !complete_only && raw_input.len() <= 16 {
        let strict_is_known_word = if let Some(sp0) = strict_paths.first() {
            if sp0.len() == 1 {
                true
            } else {
                ws.key_buf.clear();
                for (k, u) in sp0.iter().enumerate() {
                    if k > 0 { ws.key_buf.push(' '); }
                    ws.key_buf.push_str(&u.token);
                }
                tables.prejt.lookup(hans, &ws.key_buf, &mut ws.prejt_buf);
                !ws.prejt_buf.is_empty()
            }
        } else {
            false
        };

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
                    // or `mu+ao` -> `miao`), require the typo correction to contain a real PREJT word OR
                    // collapse a 2+ syllable non-word split into a single valid syllable (`muao -> miao`).
                    if !strict_paths.is_empty() {
                        let mut has_prejt = false;
                        let tl = tpath.len();
                        if tl == 1
                            && strict_paths[0].len() >= 2
                            && tables.syl_cands(hans, &tpath[0].token).is_some()
                        {
                            has_prejt = true;
                        }
                        'prejt_scan: for start in 0..tl {
                            if has_prejt {
                                break 'prejt_scan;
                            }
                            for span in 2..=4.min(tl - start) {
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
                    let (ranked, _) = decode_units_beam(model, tables, &tpath, context, hans, false, false, 6, 2.8, ws);
                    let penalty = if strict_paths.is_empty() {
                        f32::from(cost_x10) * 0.22
                    } else if cost_x10 == 10 {
                        // Deleting a valid syllable (`extra` edit, e.g. `nihaoa -> nihao`) when input already
                        // parses cleanly must not displace the typed reading (`你好啊`).
                        f32::from(cost_x10) * 0.26 + 3.2
                    } else {
                        f32::from(cost_x10) * 0.26 + 0.6
                    };
                    let top_ranked = ranked.first().map(|(sc, _)| *sc);
                    let take_n = if tpath.len() == 1 { 6 } else { 2 };
                    for (sc, txt) in ranked.into_iter().take(take_n) {
                        if tables.no_suggest.mentions_no_suggest(&txt) {
                            continue;
                        }
                        all_full.push((sc - penalty, txt, CandidateKind::Correction as u32, CandidateScoreKind::Fallback as u32));
                    }
                    if tpath.len() == 1 && raw_input.len() >= 4 {
                        if let Some(cands) = tables.syl_cands(hans, &tpath[0].token) {
                            let anchor = top_ranked.unwrap_or(-10.0) - penalty - 0.05;
                            for (rk, c) in cands.iter().take(5).enumerate() {
                                if !tone_matches(*c, tpath[0].tone) { continue; }
                                if let Some(ch) = char::from_u32(model.vocab[c.cid as usize]) {
                                    let s = ch.to_string();
                                    if !tables.no_suggest.mentions_no_suggest(&s)
                                        && !all_full.iter().any(|(_, t, _, _)| t == &s)
                                    {
                                        all_full.push((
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
                let (ranked, _) = decode_units_beam(model, tables, &fpath, context, hans, false, false, fbeam, 2.8, ws);
                for (sc, txt) in ranked.into_iter().take(2) {
                    if tables.no_suggest.mentions_no_suggest(&txt) {
                        continue;
                    }
                    let mut fsc = sc - 1.6;
                    if top_strict_sc.is_finite() && fsc >= top_strict_sc - 0.05 {
                        fsc = top_strict_sc - 0.05;
                    }
                    all_full.push((fsc, txt, CandidateKind::Correction as u32, CandidateScoreKind::FuzzyInitial as u32));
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
            let has_en = p0.iter().any(|u| !u.is_initial && !tables.is_valid_syl(&u.token));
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

    // 5) Sort & deduplicate full-input candidates, placing any exact-spelled blocked word appropriately
    all_full.sort_by(|a, b| b.0.total_cmp(&a.0));
    for bw in exact_blocked {
        if !all_full.iter().any(|(_, t, _, _)| t == &bw) {
            all_full.insert(0, (0.0, bw, CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32));
        }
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
        // Remaining prefix phrases
        for (_, consumed, sc, txt) in split_flags {
            if out.len() >= CANDIDATE_LIMIT {
                return;
            }
            if consumed > 0 && consumed < raw_input.len() && !tables.no_suggest.mentions_no_suggest(&txt) && !out.contains_text(&txt) {
                out.push(&txt, consumed, CandidateKind::Partial as u32, CandidateScoreKind::Path as u32, f64::from(sc));
            }
        }
        // Leading syllable single characters
        if let Some(units) = primary_units {
            if let Some(u0) = units.first() {
                if let Some(cands) = tables.syl_cands(hans, &u0.token) {
                    for c in cands.iter().take(24) {
                        if !tone_matches(*c, u0.tone) {
                            continue;
                        }
                        if let Some(ch) = char::from_u32(model.vocab[c.cid as usize]) {
                            let s = ch.to_string();
                            if !out.contains_text(&s) {
                                let kind = if u0.byte_end == raw_input.len() { CandidateKind::Exact as u32 } else { CandidateKind::Partial as u32 };
                                out.push(&s, u0.byte_end, kind, CandidateScoreKind::Lexicon as u32, f64::from(c.log_emit));
                                if out.len() >= CANDIDATE_LIMIT {
                                    return;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Exact dictionary-only lookup over `MEOWTAB-V3` (`syl_cands` + `PREJT` + `hot_deltas`).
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
        if sp.len() == 1 {
            let u0 = &sp[0];
            if let Some(cands) = tables.syl_cands(hans, &u0.token) {
                for c in cands {
                    if !tone_matches(*c, u0.tone) {
                        continue;
                    }
                    if let Some(ch) = char::from_u32(model.vocab[c.cid as usize]) {
                        let s = ch.to_string();
                        if tables.no_suggest.mentions_no_suggest(&s)
                            && !tables.no_suggest.spells_exact(raw, &s)
                        {
                            continue;
                        }
                        if !rows.iter().any(|(t, _, _)| t == &s) {
                            let w = (9800.0 + c.log_emit * 950.0).clamp(1000.0, 9800.0);
                            rows.push((s, w, Vec::new()));
                            if rows.len() >= limit {
                                break;
                            }
                        }
                    }
                }
            }
        } else if sp.len() <= tables.prejt.max_len {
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
                    && !tables.no_suggest.spells_exact(raw, &word)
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
                        if (dw.script_mask & smask_req) == 0 || dw.cids.len() != l {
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
    // `MEOWTAB-V3` Sec2 Jianpin + Sec3 ZhuyinMap — eliminates the 5.9 MiB SQLite `zhuyin_initials` table!
    if !pinyin
        && (2..=4).contains(&raw.len())
        && raw.bytes().all(|b| b"1qaz2wsxedcrfv5tgbyhn".contains(&b))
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

/// Fast exact dictionary existence check over `MEOWTAB-V3` (single syllable or PREJT word).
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
        } else if sp.len() <= tables.prejt.max_len {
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
            let mut s2 = String::with_capacity(6);
            s2.push(ch1);
            s2.push(best_c2.0);
            let combined = format!("{tail_ctx}{s2}");
            if !tables.no_suggest.mentions_no_suggest(&s2) && !tables.no_suggest.mentions_no_suggest(&combined) {
                preds.push((lp1 + 0.35 * best_c2.1 + 0.3, s2));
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
