#![forbid(unsafe_code)]
//! Preallocated Structure-of-Arrays (SoA) syllable-span DAG decoder and stateful
//! composition session (`ShuangpinEngine` and `ShuangpinState`).
//!
//! Each 2-key Shuangpin pair `(k1, k2)` is expanded into ALL phonotactically
//! legal Mandarin Pinyin syllables without premature collapse, then ranked over
//! `Lexicon` exact buckets, `Pairs`, `Trigrams`, `Nlm`, and `segment_context`.

use std::cmp::Ordering;
use std::sync::Arc;

use crate::english::{IN_CHINESE, NO_SUGGEST, SOFT};
use crate::keyplane::KeyPlane;
use crate::latin;
use crate::lexicon::Lexicon;
use crate::merge::{push_best, sort_from, whole_word_score, MIXED_PENALTY};
use crate::nine_key::decoder::word_score;
use crate::pairs::{END, START, STEP};
use crate::reading::{is_tone, utf8_char_count, CANDIDATE_LIMIT, MAX_INPUT};
use crate::soa::{CandidatePoolSoA, JapaneseTableSoA};
use crate::spatial::{sub_adjustment_for, swap_adjustment};
use crate::workspace::{
    text_hash, DecodeOutputSoA, PathLatticeSoA, StepPathsSoA, LATTICE_STATES,
};
use crate::{CandidateInfo, CandidateKind, CandidateScoreKind};

use super::keymap::{ExpandedSyllables, ShuangpinKeymap, ShuangpinPreset};

/// Maximum complete Shuangpin syllable pairs in a single composition (`256 / 2`).
const MAX_SYLS: usize = MAX_INPUT / 2;
/// Maximum syllables in a single dictionary word lookup span.
const MAX_WORD_SYLS: usize = 12;
/// Distinct words retained per `(start, end)` syllable span.
const SPAN_WORDS: usize = 24;
/// Maximum beam states per syllable position.
const BEAM_STATES: usize = LATTICE_STATES;
/// Maximum paths per leading word id past position 0 (preserving neighbor diversity for `Pairs`/`Trigrams`).
const STATES_PER_WORD: usize = 4;
const WORD_STEPS: usize = STATES_PER_WORD * 2;
const OPEN_END: u32 = u32::MAX;

/// Preallocated parsed Shuangpin input units (`0..unit_count` 2-key pairs + optional trailing odd key).
#[derive(Debug, Clone)]
struct ShuangpinUnitsSoA {
    raw_len: usize,
    unit_count: usize,
    k1: [u8; MAX_SYLS],
    k2: [u8; MAX_SYLS],
    raw_start: [u16; MAX_SYLS],
    raw_end: [u16; MAX_SYLS],
    consumed_end: [u16; MAX_SYLS],
    expansions: Vec<ExpandedSyllables>,
    trailing_odd: Option<(u8, u16, u16)>,
}

impl Default for ShuangpinUnitsSoA {
    fn default() -> Self {
        Self {
            raw_len: 0,
            unit_count: 0,
            k1: [0; MAX_SYLS],
            k2: [0; MAX_SYLS],
            raw_start: [0; MAX_SYLS],
            raw_end: [0; MAX_SYLS],
            consumed_end: [0; MAX_SYLS],
            expansions: vec![ExpandedSyllables::new(); MAX_SYLS],
            trailing_odd: None,
        }
    }
}

impl ShuangpinUnitsSoA {
    fn parse(&mut self, input: &str, keymap: &ShuangpinKeymap) {
        self.raw_len = input.len().min(MAX_INPUT);
        self.unit_count = 0;
        self.trailing_odd = None;

        let mut pending: Option<(u8, usize)> = None;
        for (idx, &byte) in input.as_bytes().iter().take(MAX_INPUT).enumerate() {
            if byte == b'\'' {
                if let Some((k1, start)) = pending {
                    // An explicit separator after a single odd key keeps the pending key open
                    // if no pairs exist yet, or updates nothing until the next key completes it;
                    // trailing odd keys at the end of input are handled after the loop.
                    let _ = (k1, start);
                } else if self.unit_count > 0 {
                    self.consumed_end[self.unit_count - 1] = (idx + 1) as u16;
                }
                continue;
            }
            if !keymap.is_active_key(byte) {
                continue;
            }
            let low = byte.to_ascii_lowercase();
            match pending {
                None => pending = Some((low, idx)),
                Some((first, start)) => {
                    if self.unit_count < MAX_SYLS {
                        let u = self.unit_count;
                        self.k1[u] = first;
                        self.k2[u] = low;
                        self.raw_start[u] = start as u16;
                        self.raw_end[u] = (idx + 1) as u16;
                        self.consumed_end[u] = (idx + 1) as u16;
                        self.expansions[u] = keymap.expand_pair(first, low);
                        self.unit_count += 1;
                    }
                    pending = None;
                }
            }
        }
        if let Some((k1, start)) = pending {
            self.trailing_odd = Some((k1, start as u16, self.raw_len as u16));
        }
    }
}

/// Preallocated SoA edge storage for candidate words across all `(start, end)` syllable spans.
#[derive(Debug, Clone)]
struct SpanEdgesSoA {
    head: Vec<usize>,
    len: Vec<usize>,
    word_idx: Vec<u32>,
    word_id: Vec<u32>,
    score: Vec<f64>,
    text_hash: Vec<u64>,
    text_pow: Vec<u64>,
    text_len: Vec<u16>,
    verified: Vec<bool>,
}

impl SpanEdgesSoA {
    fn new() -> Self {
        let span_slots = MAX_SYLS * MAX_WORD_SYLS;
        Self {
            head: vec![usize::MAX; span_slots],
            len: vec![0; span_slots],
            word_idx: Vec::with_capacity(2048),
            word_id: Vec::with_capacity(2048),
            score: Vec::with_capacity(2048),
            text_hash: Vec::with_capacity(2048),
            text_pow: Vec::with_capacity(2048),
            text_len: Vec::with_capacity(2048),
            verified: Vec::with_capacity(2048),
        }
    }

    #[inline]
    fn span_slot(start: usize, span_len: usize) -> usize {
        start * MAX_WORD_SYLS + (span_len - 1)
    }

    fn reset(&mut self, unit_count: usize) {
        let used = unit_count * MAX_WORD_SYLS;
        self.head[..used].fill(usize::MAX);
        self.len[..used].fill(0);
        self.word_idx.clear();
        self.word_id.clear();
        self.score.clear();
        self.text_hash.clear();
        self.text_pow.clear();
        self.text_len.clear();
        self.verified.clear();
    }

    #[inline]
    fn range(&self, start: usize, end: usize) -> std::ops::Range<usize> {
        let slot = Self::span_slot(start, end - start);
        let h = self.head[slot];
        if h == usize::MAX {
            0..0
        } else {
            h..h + self.len[slot]
        }
    }
}

/// Scratch SoA buffer for collecting and deduplicating words on one `(start, end)` span.
#[derive(Debug, Clone)]
struct SpanCollectSoA {
    word_idx: Vec<u32>,
    score: Vec<f64>,
    text_hash: Vec<u64>,
    text_pow: Vec<u64>,
    text_len: Vec<u16>,
    order: Vec<usize>,
}

impl SpanCollectSoA {
    fn new() -> Self {
        Self {
            word_idx: Vec::with_capacity(128),
            score: Vec::with_capacity(128),
            text_hash: Vec::with_capacity(128),
            text_pow: Vec::with_capacity(128),
            text_len: Vec::with_capacity(128),
            order: Vec::with_capacity(128),
        }
    }

    #[inline]
    fn clear(&mut self) {
        self.word_idx.clear();
        self.score.clear();
        self.text_hash.clear();
        self.text_pow.clear();
        self.text_len.clear();
        self.order.clear();
    }
}

/// Parallel preallocated SoA table storing the Pinyin readings of generated candidates
/// for zero-allocation `expanded_preedit` formatting.
#[derive(Debug, Clone)]
struct CandReadingsSoA {
    arena: String,
    text_hash: Vec<u64>,
    text_len: Vec<u16>,
    read_off: Vec<u32>,
    read_len: Vec<u16>,
    last_id: Vec<u32>,
}

impl CandReadingsSoA {
    fn new() -> Self {
        Self {
            arena: String::with_capacity(4096),
            text_hash: Vec::with_capacity(CANDIDATE_LIMIT + 32),
            text_len: Vec::with_capacity(CANDIDATE_LIMIT + 32),
            read_off: Vec::with_capacity(CANDIDATE_LIMIT + 32),
            read_len: Vec::with_capacity(CANDIDATE_LIMIT + 32),
            last_id: Vec::with_capacity(CANDIDATE_LIMIT + 32),
        }
    }

    fn clear(&mut self) {
        self.arena.clear();
        self.text_hash.clear();
        self.text_len.clear();
        self.read_off.clear();
        self.read_len.clear();
        self.last_id.clear();
    }

    fn record(&mut self, text: &str, reading: &str, last_id: u32) {
        let h = text_hash(text).0;
        let l = text.len() as u16;
        if let Some(pos) = self.text_hash.iter().zip(&self.text_len).position(|(&eh, &el)| eh == h && el == l) {
            if self.last_id[pos] == START && last_id != START {
                self.last_id[pos] = last_id;
            }
            return;
        }
        let off = self.arena.len() as u32;
        self.arena.push_str(reading);
        self.text_hash.push(h);
        self.text_len.push(l);
        self.read_off.push(off);
        self.read_len.push(reading.len() as u16);
        self.last_id.push(last_id);
    }

    fn find(&self, text: &str) -> Option<&str> {
        let h = text_hash(text).0;
        let l = text.len() as u16;
        self.text_hash
            .iter()
            .zip(&self.text_len)
            .position(|(&eh, &el)| eh == h && el == l)
            .map(|i| {
                let s = self.read_off[i] as usize;
                &self.arena[s..s + self.read_len[i] as usize]
            })
    }

    fn find_last_id(&self, text: &str) -> u32 {
        let h = text_hash(text).0;
        let l = text.len() as u16;
        self.text_hash
            .iter()
            .zip(&self.text_len)
            .position(|(&eh, &el)| eh == h && el == l)
            .map_or(START, |i| self.last_id[i])
    }
}

/// Zero-allocation SoA Shuangpin decoder engine.
#[derive(Debug, Clone)]
pub struct ShuangpinEngine {
    keymap: ShuangpinKeymap,
    plane: KeyPlane,
    units: ShuangpinUnitsSoA,
    edges: SpanEdgesSoA,
    collect: [SpanCollectSoA; MAX_WORD_SYLS],
    lattice: PathLatticeSoA,
    step_paths: StepPathsSoA,
    ranked_work: DecodeOutputSoA,
    reorder_buf: DecodeOutputSoA,
    readings: CandReadingsSoA,
    tmp_ctx_trad: String,
    tmp_cand_trad: String,
    tmp_read_buf: String,
    dfs_buf: [u8; MAX_INPUT],
    dfs_syls: [&'static str; MAX_WORD_SYLS],
    /// Reviewed Japanese words the host registered for 中日混打, matched against the whole raw input.
    japanese: JapaneseTableSoA,
    /// Reusable scratch workspace when decoding Shuangpin on `MEOWNANO-BASE-1`.
    nano_scratch: crate::nano::NanoScratch,
}

impl ShuangpinEngine {
    /// Creates a preallocated `ShuangpinEngine` with the given keymap.
    pub fn new(keymap: ShuangpinKeymap) -> Self {
        Self {
            keymap,
            plane: KeyPlane::standard(),
            units: ShuangpinUnitsSoA::default(),
            edges: SpanEdgesSoA::new(),
            collect: std::array::from_fn(|_| SpanCollectSoA::new()),
            lattice: PathLatticeSoA::new(),
            step_paths: StepPathsSoA::new(),
            ranked_work: DecodeOutputSoA::with_capacity(CANDIDATE_LIMIT + 32),
            reorder_buf: DecodeOutputSoA::with_capacity(CANDIDATE_LIMIT + 32),
            readings: CandReadingsSoA::new(),
            tmp_ctx_trad: String::with_capacity(64),
            tmp_cand_trad: String::with_capacity(MAX_INPUT * 3),
            tmp_read_buf: String::with_capacity(MAX_INPUT * 2),
            dfs_buf: [0; MAX_INPUT],
            dfs_syls: [""; MAX_WORD_SYLS],
            japanese: JapaneseTableSoA::default(),
            nano_scratch: crate::nano::NanoScratch::new(),
        }
    }

    /// Registers a reviewed Japanese word (romaji `reading`) for 中日混打 candidates.
    pub fn add_japanese_word(&mut self, reading: &str, text: &str, weight: i32, is_single_han: bool) {
        self.japanese.push(reading, text, weight, is_single_han);
    }

    /// Creates a preallocated `ShuangpinEngine` from a built-in [`ShuangpinPreset`].
    pub fn from_preset(preset: ShuangpinPreset) -> Self {
        Self::new(ShuangpinKeymap::from_preset(preset))
    }

    #[inline]
    pub fn keymap(&self) -> &ShuangpinKeymap {
        &self.keymap
    }

    #[inline]
    pub fn set_keymap(&mut self, keymap: ShuangpinKeymap) {
        self.keymap = keymap;
    }

    #[inline]
    pub fn key_plane(&self) -> &KeyPlane {
        &self.plane
    }

    #[inline]
    pub fn set_key_plane(&mut self, plane: KeyPlane) {
        self.plane = plane;
    }

    /// Combined buffer capacity signature for zero-allocation hot-loop tests.
    pub fn capacity_signature(&self) -> usize {
        self.edges.word_idx.capacity()
            + self.lattice.score.capacity()
            + self.step_paths.score.capacity()
            + self.ranked_work.arena.capacity()
            + self.reorder_buf.arena.capacity()
            + self.readings.arena.capacity()
            + self.tmp_ctx_trad.capacity()
            + self.tmp_cand_trad.capacity()
            + self.tmp_read_buf.capacity()
    }

    /// Decodes raw Shuangpin `input` into `out` and formats `preedit`, performing zero heap
    /// allocations once internal capacities are warmed.
    #[allow(clippy::too_many_arguments)]
    pub fn decode_into(
        &mut self,
        lexicon: &Lexicon,
        input: &str,
        hans: bool,
        expanded_preedit: bool,
        segment_context: &str,
        left_word_id: u32,
        out: &mut CandidatePoolSoA,
        preedit: &mut String,
    ) {
        out.clear();
        preedit.clear();
        self.ranked_work.clear();
        self.readings.clear();
        if input.is_empty() || !lexicon.pinyin {
            return;
        }

        self.units.parse(input, &self.keymap);
        if let Some(nano) = lexicon.nano() {
            self.decode_nano_shuangpin(
                lexicon,
                nano,
                input,
                hans,
                expanded_preedit,
                segment_context,
                out,
                preedit,
            );
            return;
        }
        let unit_count = self.units.unit_count;
        let has_odd = self.units.trailing_odd.is_some();

        if unit_count == 0 {
            if let Some((odd_k1, _, consumed_end)) = self.units.trailing_odd {
                self.decode_single_initial(lexicon, odd_k1, usize::from(consumed_end), hans, segment_context);
                self.finish_candidates(lexicon, out);
                self.format_preedit(input, expanded_preedit, out, preedit);
            }
            return;
        }

        // 1. Populate all (start, end) syllable-span word edges via DFS + Lexicon prefix pruning.
        self.collect_all_span_edges(lexicon, hans, !has_odd);

        // 2. Run the SoA suffix beam lattice across `0..=unit_count`.
        let open_end = has_odd;
        self.run_lattice(lexicon, hans, open_end, left_word_id);

        // 3. Emit candidates according to whether input ends on a complete syllable or odd initial.
        let complete_sp_end = if !has_odd {
            self.emit_complete_candidates(lexicon, hans, segment_context)
        } else {
            self.emit_odd_tail_candidates(lexicon, hans, segment_context);
            0
        };
        let has_complete_sp = !has_odd && complete_sp_end > 0;

        // 4. Clean-room initial abbreviations (2..=6 active keys) without displacing complete Shuangpin words.
        self.emit_initial_abbreviations(lexicon, input, hans, has_complete_sp, complete_sp_end);

        // 5. Inline English / Latin pass-through & mixed Chinese-prefix + English-suffix paths.
        self.emit_latin_and_english(lexicon, input, hans, has_complete_sp);
        self.emit_mixed_latin_suffix(lexicon, input, hans, has_complete_sp, left_word_id);
        self.emit_japanese(input, has_complete_sp);

        // 6. KeyPlane-aware empty-decode typo rescue (zero heap allocation).
        if self.ranked_work.is_empty() {
            self.emit_typo_rescue(lexicon, input, hans);
        }

        self.finish_candidates(lexicon, out);
        self.format_preedit(input, expanded_preedit, out, preedit);
    }

    fn decode_single_initial(
        &mut self,
        lexicon: &Lexicon,
        k1: u8,
        consumed: usize,
        hans: bool,
        segment_context: &str,
    ) {
        let prefixes = self.keymap.initial_prefixes(k1);
        for &pref in prefixes.as_slice() {
            let Some(first_byte) = pref.as_bytes().first().copied() else {
                continue;
            };
            for idx in lexicon.initials(first_byte) {
                if !lexicon.words.is_fully_spelled(idx) {
                    continue;
                }
                let reading = lexicon.words.reading(&lexicon.storage, idx);
                if !reading_matches_onset(reading, pref) {
                    continue;
                }
                let text = lexicon.words.text(&lexicon.storage, idx, hans);
                if text.is_empty() || text.is_ascii() {
                    continue;
                }
                let sc = whole_word_score(lexicon, idx);
                push_best(
                    &mut self.ranked_work,
                    text,
                    consumed,
                    CandidateKind::Partial as u32,
                    CandidateScoreKind::Lexicon as u32,
                    sc,
                );
                let wid = if lexicon.pairs().is_some() {
                    lexicon.index.word_ids.ids.get(idx)
                } else {
                    START
                };
                self.readings.record(text, reading, wid);
                if self.ranked_work.len() >= 32 {
                    break;
                }
            }
        }
        sort_from(&mut self.ranked_work, 0);
        self.apply_segment_context(lexicon, segment_context, 0, self.ranked_work.len());
    }

    fn collect_all_span_edges(&mut self, lexicon: &Lexicon, hans: bool, allow_whole_no_suggest: bool) {
        let unit_count = self.units.unit_count;
        self.edges.reset(unit_count);

        for start in 0..unit_count {
            let max_span = (unit_count - start).min(MAX_WORD_SYLS);
            for slot in 0..max_span {
                self.collect[slot].clear();
            }
            self.dfs_span(lexicon, start, start, 0, max_span, hans, allow_whole_no_suggest);

            for span_len in 1..=max_span {
                let end = start + span_len;
                let coll = &mut self.collect[span_len - 1];
                if coll.word_idx.is_empty() {
                    continue;
                }
                coll.order.sort_unstable_by(|&a, &b| {
                    coll.score[b].total_cmp(&coll.score[a]).then_with(|| {
                        let ta = lexicon.words.text(&lexicon.storage, coll.word_idx[a] as usize, hans);
                        let tb = lexicon.words.text(&lexicon.storage, coll.word_idx[b] as usize, hans);
                        ta.cmp(tb)
                    })
                });
                let head = self.edges.word_idx.len();
                let mut kept = 0usize;
                let pairs_present = lexicon.pairs().is_some();
                for &ord in &coll.order {
                    if kept == SPAN_WORDS {
                        break;
                    }
                    let w_idx = coll.word_idx[ord] as usize;
                    let h = coll.text_hash[ord];
                    let l = coll.text_len[ord];
                    let text = lexicon.words.text(&lexicon.storage, w_idx, hans);
                    let dup = (head..head + kept).any(|e| {
                        self.edges.text_hash[e] == h
                            && self.edges.text_len[e] == l
                            && lexicon.words.text(&lexicon.storage, self.edges.word_idx[e] as usize, hans)
                                == text
                    });
                    if dup {
                        continue;
                    }
                    let wid = if pairs_present {
                        lexicon.index.word_ids.ids.get(w_idx)
                    } else {
                        START
                    };
                    self.edges.word_idx.push(w_idx as u32);
                    self.edges.word_id.push(wid);
                    self.edges.score.push(coll.score[ord]);
                    self.edges.text_hash.push(h);
                    self.edges.text_pow.push(coll.text_pow[ord]);
                    self.edges.text_len.push(l);
                    self.edges.verified.push(lexicon.words.is_verified_spelling(w_idx));
                    kept += 1;
                }
                let slot = SpanEdgesSoA::span_slot(start, span_len);
                self.edges.head[slot] = head;
                self.edges.len[slot] = kept;
                let _ = end;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn dfs_span(
        &mut self,
        lexicon: &Lexicon,
        start: usize,
        pos: usize,
        buf_len: usize,
        max_span: usize,
        hans: bool,
        allow_whole_no_suggest: bool,
    ) {
        let depth = pos - start;
        if depth >= max_span {
            return;
        }
        let exps = self.units.expansions[pos];
        let is_whole_end = allow_whole_no_suggest && start == 0 && (pos + 1) == self.units.unit_count;
        for &syl in exps.as_slice() {
            let sb = syl.as_bytes();
            let new_len = buf_len + sb.len();
            if new_len > self.dfs_buf.len() {
                continue;
            }
            self.dfs_buf[buf_len..new_len].copy_from_slice(sb);
            self.dfs_syls[depth] = syl;

            let prefix = std::str::from_utf8(&self.dfs_buf[..new_len]).unwrap_or("");
            let (exact_range, has_longer) = lookup_bucket_and_longer(lexicon, prefix);
            if let Some((lo, hi)) = exact_range {
                let syl_slice = &self.dfs_syls[..=depth];
                let coll = &mut self.collect[depth];
                let mut kept_in_bucket = 0usize;
                for idx in lo..hi {
                    if !lexicon.words.is_fully_spelled(idx) {
                        continue;
                    }
                    if lexicon.words.is_no_suggest(idx) && !(is_whole_end && depth + 1 == self.units.unit_count) {
                        continue;
                    }
                    let wr = lexicon.words.reading(&lexicon.storage, idx);
                    if !reading_matches_syllables(wr, syl_slice) {
                        continue;
                    }
                    let text = lexicon.words.text(&lexicon.storage, idx, hans);
                    if text.is_empty() || text.is_ascii() {
                        continue;
                    }
                    let (th, tp) = text_hash(text);
                    let sc = f64::from(lexicon.words.weight(idx)) / 700.0 - 19.0;
                    let ord_idx = coll.word_idx.len();
                    coll.word_idx.push(idx as u32);
                    coll.score.push(sc);
                    coll.text_hash.push(th);
                    coll.text_pow.push(tp);
                    coll.text_len.push(text.len() as u16);
                    coll.order.push(ord_idx);
                    kept_in_bucket += 1;
                    if kept_in_bucket >= SPAN_WORDS {
                        break;
                    }
                }
            }

            // Prune deeper extensions unless at least one bucket extends `prefix`.
            if depth + 1 < max_span && has_longer {
                self.dfs_span(
                    lexicon,
                    start,
                    pos + 1,
                    new_len,
                    max_span,
                    hans,
                    allow_whole_no_suggest,
                );
            }
        }
    }

    fn run_lattice(&mut self, lexicon: &Lexicon, hans: bool, open_end: bool, left_word_id: u32) {
        self.run_lattice_to(lexicon, hans, open_end, left_word_id, self.units.unit_count);
    }

    fn run_lattice_to(
        &mut self,
        lexicon: &Lexicon,
        hans: bool,
        open_end: bool,
        left_word_id: u32,
        target_units: usize,
    ) {
        let unit_count = target_units;
        self.lattice.ensure_allocated();
        self.lattice.left = left_word_id;
        let pairs = lexicon.pairs();
        if let Some(p) = pairs {
            self.lattice.pair_cache.use_table(std::ptr::from_ref(p) as usize);
        } else {
            self.lattice.ensure_heads();
        }
        self.lattice.reset(unit_count);
        self.lattice.push_end(unit_count, if open_end { OPEN_END } else { END });

        for start in (0..unit_count).rev() {
            self.step_paths.clear();
            let max_end = unit_count.min(start + MAX_WORD_SYLS);
            for end in (start + 1)..=max_end {
                let suffix_count = self.lattice.count_at(end);
                if suffix_count == 0 {
                    continue;
                }
                let edge_range = self.edges.range(start, end);
                for e in edge_range {
                    let w_idx = self.edges.word_idx[e];
                    let w_id = self.edges.word_id[e];
                    let w_score = self.edges.score[e];
                    let th = self.edges.text_hash[e];
                    let tp = self.edges.text_pow[e];
                    let tl = self.edges.text_len[e] as usize;
                    let verified = self.edges.verified[e];
                    let traditional = lexicon.words.text(&lexicon.storage, w_idx as usize, false);

                    let start_term = match pairs {
                        Some(p) if start == 0 => f64::from(p.score(self.lattice.left, w_id)) / STEP,
                        _ => 0.0,
                    };
                    let mut totals = [0.0f64; LATTICE_STATES];
                    for b_idx in 0..suffix_count {
                        let s_slot = PathLatticeSoA::slot_index(end, b_idx);
                        totals[b_idx] = match pairs {
                            Some(p) => {
                                let next = self.lattice.id[s_slot];
                                let pair = if next == OPEN_END {
                                    0
                                } else {
                                    self.lattice.pair_cache.score(p, w_id, next)
                                };
                                w_score + self.lattice.score[s_slot] + (f64::from(pair) / STEP + start_term)
                            }
                            None => {
                                w_score
                                    + self.lattice.score[s_slot]
                                    + lexicon.join_bonus(traditional, self.lattice.head(s_slot), false)
                            }
                        };
                    }
                    let floor = if pairs.is_some() && start > 0 {
                        word_floor(&totals[..suffix_count])
                    } else {
                        f64::NEG_INFINITY
                    };
                    for b_idx in 0..suffix_count {
                        let s_slot = PathLatticeSoA::slot_index(end, b_idx);
                        let total = totals[b_idx];
                        if total < floor {
                            continue;
                        }
                        self.step_paths.push(
                            &self.lattice,
                            s_slot,
                            w_idx,
                            w_id,
                            th,
                            tp,
                            tl,
                            total,
                            self.lattice.spelled[s_slot],
                            self.lattice.verified[s_slot] && verified,
                        );
                    }
                }
            }

            let mut ranked = 0usize;
            for k in 0..self.step_paths.order.len() {
                if k == ranked {
                    ranked = rank_next_steps(
                        lexicon,
                        &self.lattice,
                        hans,
                        &mut self.step_paths,
                        k,
                        BEAM_STATES * STATES_PER_WORD * 2,
                    );
                }
                let idx = self.step_paths.order[k];
                let base = PathLatticeSoA::slot_index(start, 0);
                let current = base..base + self.lattice.count_at(start);
                if current
                    .clone()
                    .any(|s| self.lattice.hash[s] == self.step_paths.hash[idx] && self.lattice.len[s] == self.step_paths.len[idx])
                {
                    continue;
                }
                if pairs.is_some()
                    && start > 0
                    && current.filter(|&s| self.lattice.id[s] == self.step_paths.id[idx]).count()
                        == STATES_PER_WORD
                {
                    continue;
                }
                let traditional =
                    lexicon.words.text(&lexicon.storage, self.step_paths.word[idx] as usize, false);
                self.lattice.push_step(start, &self.step_paths, idx, traditional);
                if self.lattice.count_at(start) == BEAM_STATES {
                    break;
                }
            }
        }
    }

    fn emit_complete_candidates(&mut self, lexicon: &Lexicon, hans: bool, segment_context: &str) -> usize {
        let unit_count = self.units.unit_count;
        let full_consumed = self.units.raw_len;
        let pairs_present = lexicon.pairs().is_some();
        let trigrams = if pairs_present { lexicon.trigrams() } else { None };

        // 1. Whole-input single words (span 0..unit_count) as CandidateKind::Exact.
        if unit_count <= MAX_WORD_SYLS {
            for e in self.edges.range(0, unit_count) {
                let w_idx = self.edges.word_idx[e] as usize;
                let text = lexicon.words.text(&lexicon.storage, w_idx, hans);
                let reading = lexicon.words.reading(&lexicon.storage, w_idx);
                let sc = whole_word_score(lexicon, w_idx);
                let kind = if self.edges.verified[e] {
                    CandidateKind::Exact as u32
                } else {
                    CandidateKind::Unknown as u32
                };
                push_best(
                    &mut self.ranked_work,
                    text,
                    full_consumed,
                    kind,
                    CandidateScoreKind::Lexicon as u32,
                    sc,
                );
                self.readings.record(text, reading, self.edges.word_id[e]);
                if self.ranked_work.len() == CANDIDATE_LIMIT {
                    break;
                }
            }
        }

        // 2. Full-sentence multi-word paths from lattice slot 0.
        let top_count = self.lattice.count_at(0);
        for b_idx in 0..top_count {
            let slot = PathLatticeSoA::slot_index(0, b_idx);
            let mut text = std::mem::take(&mut self.lattice.text);
            text.clear();
            self.tmp_read_buf.clear();
            let mut word_count = 0usize;
            let mut tri_sum = 0i64;
            let mut skip_sum = 0i64;
            let mut prev2 = u32::MAX;
            let mut prev1 = self.lattice.left;
            let mut last_wid = START;
            for s in self.lattice.words_from(slot) {
                let w_idx = self.lattice.word[s] as usize;
                text.push_str(lexicon.words.text(&lexicon.storage, w_idx, hans));
                self.tmp_read_buf.push_str(lexicon.words.reading(&lexicon.storage, w_idx));
                last_wid = self.lattice.id[s];
                word_count += 1;
                if let Some(tri) = trigrams {
                    let cur = self.lattice.id[s];
                    if prev2 != u32::MAX {
                        let (dt, ds) = tri.score_window(prev2, prev1, cur);
                        tri_sum += i64::from(dt);
                        skip_sum += i64::from(ds);
                    }
                    prev2 = prev1;
                    prev1 = cur;
                }
            }
            let path_score = match trigrams {
                Some(tri) => {
                    if prev2 != u32::MAX {
                        let (dt, ds) = tri.score_window(prev2, prev1, END);
                        tri_sum += i64::from(dt);
                        skip_sum += i64::from(ds);
                    }
                    self.lattice.score[slot] + tri.scale_sums(tri_sum, skip_sum)
                }
                None => self.lattice.score[slot],
            };
            let kind = if word_count <= 1 {
                if self.lattice.verified[slot] {
                    CandidateKind::Exact as u32
                } else {
                    CandidateKind::Unknown as u32
                }
            } else {
                CandidateKind::Path as u32
            };
            push_best(
                &mut self.ranked_work,
                &text,
                full_consumed,
                kind,
                CandidateScoreKind::Path as u32,
                path_score,
            );
            self.readings.record(&text, &self.tmp_read_buf, last_wid);
            self.lattice.text = text;
            if self.ranked_work.len() == CANDIDATE_LIMIT {
                break;
            }
        }

        sort_from(&mut self.ranked_work, 0);
        if let Some(nlm) = lexicon.nlm() {
            nlm.rerank_candidates(&mut self.ranked_work, 0, &mut self.lattice.nlm);
        }

        let complete_end = self.ranked_work.len();
        self.apply_segment_context(lexicon, segment_context, 0, complete_end);

        // 3. Leading partial candidates (multi-syllable prefixes longest-first, then first syllable).
        self.emit_leading_partials(lexicon, hans, false);
        complete_end
    }

    fn emit_odd_tail_candidates(&mut self, lexicon: &Lexicon, hans: bool, segment_context: &str) {
        let unit_count = self.units.unit_count;
        let prefix_consumed = usize::from(self.units.consumed_end[unit_count - 1]);
        let full_consumed = self.units.raw_len;

        // 1. Leading complete-prefix paths covering 0..unit_count (consumed = prefix_consumed).
        let top_count = self.lattice.count_at(0);
        for b_idx in 0..top_count {
            let slot = PathLatticeSoA::slot_index(0, b_idx);
            let mut text = std::mem::take(&mut self.lattice.text);
            text.clear();
            self.tmp_read_buf.clear();
            let mut last_wid = START;
            for s in self.lattice.words_from(slot) {
                let w_idx = self.lattice.word[s] as usize;
                text.push_str(lexicon.words.text(&lexicon.storage, w_idx, hans));
                self.tmp_read_buf.push_str(lexicon.words.reading(&lexicon.storage, w_idx));
                last_wid = self.lattice.id[s];
            }
            push_best(
                &mut self.ranked_work,
                &text,
                prefix_consumed,
                CandidateKind::Partial as u32,
                CandidateScoreKind::Path as u32,
                self.lattice.score[slot],
            );
            self.readings.record(&text, &self.tmp_read_buf, last_wid);
            self.lattice.text = text;
            if self.ranked_work.len() == CANDIDATE_LIMIT {
                break;
            }
        }
        sort_from(&mut self.ranked_work, 0);
        let prefix_end = self.ranked_work.len();
        self.apply_segment_context(lexicon, segment_context, 0, prefix_end);

        // 2. Predictive extensions covering the trailing odd initial key (consumed = full_consumed).
        if let Some((odd_k1, _, _)) = self.units.trailing_odd {
            self.emit_odd_completions(lexicon, odd_k1, hans, full_consumed);
        }

        // 3. Shorter leading partial candidates (0..end for end < unit_count).
        self.emit_leading_partials(lexicon, hans, true);
    }

    fn emit_odd_completions(
        &mut self,
        lexicon: &Lexicon,
        odd_k1: u8,
        hans: bool,
        full_consumed: usize,
    ) {
        let unit_count = self.units.unit_count;
        let prefixes = self.keymap.initial_prefixes(odd_k1);
        let start = unit_count.saturating_sub(3);
        // Only direct 0..unit_count + odd_k1 whole-word predictive completions (fast, bounded).
        if start == 0 && unit_count < MAX_WORD_SYLS {
            self.dfs_buf[..].fill(0);
            self.scan_predictive_from(lexicon, 0, 0, prefixes.as_slice(), hans, full_consumed);
        }
        // Also pair the best prefix character/phrase with top single-han initial if few results.
        if self.lattice.count_at(0) > 0 && self.ranked_work.len() < CANDIDATE_LIMIT {
            let slot0 = PathLatticeSoA::slot_index(0, 0);
            let mut prefix_text = std::mem::take(&mut self.lattice.text);
            prefix_text.clear();
            self.tmp_read_buf.clear();
            for s in self.lattice.words_from(slot0) {
                let w_idx = self.lattice.word[s] as usize;
                prefix_text.push_str(lexicon.words.text(&lexicon.storage, w_idx, hans));
                self.tmp_read_buf.push_str(lexicon.words.reading(&lexicon.storage, w_idx));
            }
            let prefix_score = self.lattice.score[slot0];
            let mut added_tail = 0usize;
            for &pref in prefixes.as_slice() {
                let Some(first_b) = pref.as_bytes().first().copied() else {
                    continue;
                };
                for idx in lexicon.initials(first_b) {
                    if !lexicon.words.is_fully_spelled(idx) || !lexicon.words.is_single_han_hant(idx) {
                        continue;
                    }
                    let wr = lexicon.words.reading(&lexicon.storage, idx);
                    if !reading_matches_onset(wr, pref) {
                        continue;
                    }
                    let tail_text = lexicon.words.text(&lexicon.storage, idx, hans);
                    if tail_text.is_empty() || tail_text.is_ascii() {
                        continue;
                    }
                    self.tmp_cand_trad.clear();
                    self.tmp_cand_trad.push_str(&prefix_text);
                    self.tmp_cand_trad.push_str(tail_text);
                    let sc = prefix_score + f64::from(lexicon.words.weight(idx)) / 700.0 - 19.0 - 1.0;
                    if !self.has_cand(&self.tmp_cand_trad, full_consumed) {
                        self.ranked_work.push(
                            &self.tmp_cand_trad,
                            full_consumed,
                            CandidateKind::Partial as u32,
                            CandidateScoreKind::Path as u32,
                            sc,
                        );
                        self.tmp_ctx_trad.clear();
                        self.tmp_ctx_trad.push_str(&self.tmp_read_buf);
                        self.tmp_ctx_trad.push_str(wr);
                        let tail_wid = if lexicon.pairs().is_some() {
                            lexicon.index.word_ids.ids.get(idx)
                        } else {
                            START
                        };
                        self.readings.record(&self.tmp_cand_trad, &self.tmp_ctx_trad, tail_wid);
                    }
                    added_tail += 1;
                    if added_tail >= 3 || self.ranked_work.len() == CANDIDATE_LIMIT {
                        break;
                    }
                }
                if added_tail >= 3 || self.ranked_work.len() == CANDIDATE_LIMIT {
                    break;
                }
            }
            self.lattice.text = prefix_text;
        }
    }

    fn scan_predictive_from(
        &mut self,
        lexicon: &Lexicon,
        pos: usize,
        buf_len: usize,
        onsets: &[&'static str],
        hans: bool,
        full_consumed: usize,
    ) {
        let unit_count = self.units.unit_count;
        if pos == unit_count {
            for &onset in onsets {
                let ob = onset.as_bytes();
                let q_len = buf_len + ob.len();
                if q_len > self.dfs_buf.len() {
                    continue;
                }
                self.dfs_buf[buf_len..q_len].copy_from_slice(ob);
                let query = std::str::from_utf8(&self.dfs_buf[..q_len]).unwrap_or("");
                let mut bucket = lexicon.lower_bound_bucket(query);
                let mut scanned = 0usize;
                while bucket < lexicon.buckets.len() && scanned < 24 {
                    let bkey = lexicon.buckets.key(&lexicon.storage, bucket);
                    if !bkey.starts_with(query) {
                        break;
                    }
                    let (lo, hi) = lexicon.buckets.range(bucket);
                    for idx in lo..hi.min(lo + 4) {
                        if !lexicon.words.is_fully_spelled(idx) || lexicon.words.is_no_suggest(idx) {
                            continue;
                        }
                        let wr = lexicon.words.reading(&lexicon.storage, idx);
                        if !reading_matches_prefix_and_onset(wr, &self.dfs_syls[..unit_count], onset) {
                            continue;
                        }
                        let text = lexicon.words.text(&lexicon.storage, idx, hans);
                        if text.is_empty() || text.is_ascii() {
                            continue;
                        }
                        if !self.has_cand(text, full_consumed) {
                            let sc = whole_word_score(lexicon, idx);
                            self.ranked_work.push(
                                text,
                                full_consumed,
                                CandidateKind::Partial as u32,
                                CandidateScoreKind::Lexicon as u32,
                                sc,
                            );
                            let wid = if lexicon.pairs().is_some() {
                                lexicon.index.word_ids.ids.get(idx)
                            } else {
                                START
                            };
                            self.readings.record(text, wr, wid);
                        }
                        if self.ranked_work.len() == CANDIDATE_LIMIT {
                            return;
                        }
                    }
                    bucket += 1;
                    scanned += 1;
                }
            }
            return;
        }

        let exps = self.units.expansions[pos];
        for &syl in exps.as_slice() {
            let sb = syl.as_bytes();
            let new_len = buf_len + sb.len();
            if new_len > self.dfs_buf.len() {
                continue;
            }
            self.dfs_buf[buf_len..new_len].copy_from_slice(sb);
            self.dfs_syls[pos] = syl;
            let prefix = std::str::from_utf8(&self.dfs_buf[..new_len]).unwrap_or("");
            let bucket = lexicon.lower_bound_bucket(prefix);
            if bucket < lexicon.buckets.len()
                && lexicon.buckets.key(&lexicon.storage, bucket).starts_with(prefix)
            {
                self.scan_predictive_from(lexicon, pos + 1, new_len, onsets, hans, full_consumed);
            }
        }
    }

    fn emit_leading_partials(&mut self, lexicon: &Lexicon, hans: bool, include_full_prefix: bool) {
        let unit_count = self.units.unit_count;
        let max_end = if include_full_prefix {
            unit_count
        } else {
            unit_count.saturating_sub(1)
        };
        if max_end == 0 {
            return;
        }

        // Longest leading prefixes first, down to single first syllable.
        for end in (1..=max_end).rev() {
            if end > MAX_WORD_SYLS {
                continue;
            }
            let consumed = usize::from(self.units.consumed_end[end - 1]);
            let limit = if end == 1 { 24 } else { 4 };
            let mut added = 0usize;
            for e in self.edges.range(0, end) {
                let w_idx = self.edges.word_idx[e] as usize;
                let text = lexicon.words.text(&lexicon.storage, w_idx, hans);
                if !self.has_cand(text, consumed) {
                    self.ranked_work.push(
                        text,
                        consumed,
                        CandidateKind::Partial as u32,
                        CandidateScoreKind::Lexicon as u32,
                        self.edges.score[e],
                    );
                    self.readings.record(
                        text,
                        lexicon.words.reading(&lexicon.storage, w_idx),
                        self.edges.word_id[e],
                    );
                    added += 1;
                    if added == limit || self.ranked_work.len() == CANDIDATE_LIMIT {
                        break;
                    }
                }
            }
            if self.ranked_work.len() == CANDIDATE_LIMIT {
                break;
            }
        }
    }

    fn apply_segment_context(
        &mut self,
        lexicon: &Lexicon,
        segment_context: &str,
        from: usize,
        end: usize,
    ) {
        if segment_context.is_empty() || end.saturating_sub(from) <= 1 {
            return;
        }
        lexicon.traditionalize_into(segment_context, true, &mut self.tmp_ctx_trad);
        let ctx_trad = if self.tmp_ctx_trad.is_empty() {
            segment_context
        } else {
            &self.tmp_ctx_trad
        };
        let exact_at_0 = !self.ranked_work.is_empty()
            && self.ranked_work.consumed[0] == self.units.raw_len
            && self.ranked_work.kind[0] == CandidateKind::Exact as u32;
        let count = (end - from).min(64);
        let mut order = [0usize; 64];
        let mut scores = [0.0f64; 64];
        for i in 0..count {
            let r_idx = from + i;
            let is_partial = self.ranked_work.kind[r_idx] == CandidateKind::Partial as u32
                || self.ranked_work.consumed[r_idx] < self.units.raw_len;
            let text = self.ranked_work.text(r_idx);
            let bonus = if exact_at_0 && is_partial {
                0.0
            } else {
                lexicon.traditionalize_into(text, false, &mut self.tmp_cand_trad);
                if self.tmp_cand_trad.is_empty() {
                    0.0
                } else {
                    let raw_bonus = lexicon.join_bonus(ctx_trad, &self.tmp_cand_trad, true);
                    if raw_bonus >= 2.5 { raw_bonus } else { 0.0 }
                }
            };
            order[i] = r_idx;
            scores[i] = -(i as f64) * 0.18 + bonus;
        }
        order[..count].sort_by(|&a, &b| {
            let sa = scores[a - from];
            let sb = scores[b - from];
            if sa > sb {
                Ordering::Less
            } else if sa < sb {
                Ordering::Greater
            } else {
                a.cmp(&b)
            }
        });

        self.reorder_buf.clear();
        for i in 0..from {
            self.reorder_buf.push(
                self.ranked_work.text(i),
                self.ranked_work.consumed[i],
                self.ranked_work.kind[i],
                self.ranked_work.score_kind[i],
                self.ranked_work.score[i],
            );
        }
        for &orig in &order[..count] {
            self.reorder_buf.push(
                self.ranked_work.text(orig),
                self.ranked_work.consumed[orig],
                self.ranked_work.kind[orig],
                self.ranked_work.score_kind[orig],
                self.ranked_work.score[orig],
            );
        }
        for i in (from + count)..self.ranked_work.len() {
            self.reorder_buf.push(
                self.ranked_work.text(i),
                self.ranked_work.consumed[i],
                self.ranked_work.kind[i],
                self.ranked_work.score_kind[i],
                self.ranked_work.score[i],
            );
        }
        std::mem::swap(&mut self.ranked_work, &mut self.reorder_buf);
    }

    fn emit_initial_abbreviations(
        &mut self,
        lexicon: &Lexicon,
        input: &str,
        hans: bool,
        has_complete_sp: bool,
        complete_sp_end: usize,
    ) {
        let mut active = [0u8; 6];
        let mut active_len = 0usize;
        for &b in input.as_bytes() {
            if b == b'\'' {
                continue;
            }
            if self.keymap.is_active_key(b) {
                if active_len == 6 {
                    return;
                }
                active[active_len] = b.to_ascii_lowercase();
                active_len += 1;
            }
        }
        if active_len < 2 {
            return;
        }

        let mut abbrs = [[0u8; 6]; 8];
        let mut abbr_count = 1usize;
        for pos in 0..active_len {
            let k = active[pos];
            let mut opts = [0u8; 4];
            let mut opt_len = 0usize;
            let push_opt = |opts: &mut [u8; 4], len: &mut usize, byte: u8| {
                if !opts[..*len].contains(&byte) && *len < opts.len() {
                    opts[*len] = byte;
                    *len += 1;
                }
            };
            let zh = (k == self.keymap.zh_key() && k != b'z').then_some(b'z');
            let ch = (k == self.keymap.ch_key() && k != b'c').then_some(b'c');
            let sh = (k == self.keymap.sh_key() && k != b's').then_some(b's');
            if matches!(k, b'i' | b'u' | b'v') {
                for b in [zh, ch, sh].into_iter().flatten() {
                    push_opt(&mut opts, &mut opt_len, b);
                }
                push_opt(&mut opts, &mut opt_len, k);
            } else {
                if k.is_ascii_lowercase() {
                    push_opt(&mut opts, &mut opt_len, k);
                }
                for b in [zh, ch, sh].into_iter().flatten() {
                    push_opt(&mut opts, &mut opt_len, b);
                }
            }
            if opt_len == 0 {
                return;
            }
            let mut next = [[0u8; 6]; 8];
            let mut next_count = 0usize;
            for &opt in &opts[..opt_len] {
                for base in abbrs.iter().take(abbr_count) {
                    let mut cand = *base;
                    cand[pos] = opt;
                    if !next[..next_count].iter().any(|x| x[..=pos] == cand[..=pos]) {
                        next[next_count] = cand;
                        next_count += 1;
                        if next_count == 8 {
                            break;
                        }
                    }
                }
                if next_count == 8 {
                    break;
                }
            }
            abbrs = next;
            abbr_count = next_count;
        }

        let mut res_idx = [0u32; 16];
        let mut res_score = [0.0f64; 16];
        let mut res_len = 0usize;
        let mut had_abbrev_row = false;

        for item in abbrs.iter().take(abbr_count) {
            let Ok(abbr) = std::str::from_utf8(&item[..active_len]) else { continue };
            let (lo, hi) = lexicon.range(abbr);
            let mut kept_here = 0usize;
            for idx in lo..hi {
                if lexicon.words.is_fully_spelled(idx) || lexicon.words.is_no_suggest(idx) {
                    continue;
                }
                had_abbrev_row = true;
                let text = lexicon.words.text(&lexicon.storage, idx, hans);
                if text.is_empty() || text.is_ascii() {
                    continue;
                }
                let sc = f64::from(lexicon.words.weight(idx)) / 700.0 - 19.0;
                record_scored_row(lexicon, hans, idx as u32, sc, &mut res_idx, &mut res_score, &mut res_len);
                kept_here += 1;
                if kept_here >= 16 {
                    break;
                }
            }
        }

        // Fallback for small test TSVs when no `!is_fully_spelled` row exists for 2 keys.
        if !had_abbrev_row && active_len == 2 {
            let onsets1 = self.keymap.initial_prefixes(active[0]);
            let onsets2 = self.keymap.initial_prefixes(active[1]);
            for &o1 in onsets1.as_slice() {
                for &o2 in onsets2.as_slice() {
                    let mut bucket = lexicon.lower_bound_bucket(o1);
                    let mut scanned_buckets = 0usize;
                    while bucket < lexicon.buckets.len() && scanned_buckets < 48 {
                        let bkey = lexicon.buckets.key(&lexicon.storage, bucket);
                        if !bkey.starts_with(o1) {
                            break;
                        }
                        let (lo, hi) = lexicon.buckets.range(bucket);
                        for idx in lo..hi.min(lo + 16) {
                            if !lexicon.words.is_fully_spelled(idx) || lexicon.words.is_no_suggest(idx) {
                                continue;
                            }
                            let wr = lexicon.words.reading(&lexicon.storage, idx);
                            if !reading_matches_two_onsets(wr, o1, o2) {
                                continue;
                            }
                            let text = lexicon.words.text(&lexicon.storage, idx, hans);
                            if text.is_empty() || text.is_ascii() {
                                continue;
                            }
                            let sc = f64::from(lexicon.words.weight(idx)) / 700.0 - 19.0 - MIXED_PENALTY;
                            record_scored_row(
                                lexicon,
                                hans,
                                idx as u32,
                                sc,
                                &mut res_idx,
                                &mut res_score,
                                &mut res_len,
                            );
                        }
                        bucket += 1;
                        scanned_buckets += 1;
                    }
                }
            }
        }

        if res_len == 0 {
            return;
        }
        sort_scored_rows(lexicon, hans, &mut res_idx, &mut res_score, res_len);
        let full_consumed = self.units.raw_len;
        let mut at = if has_complete_sp {
            complete_sp_end.min(self.ranked_work.len())
        } else {
            0
        };
        let pairs_present = lexicon.pairs().is_some();
        for k in 0..res_len {
            let idx = res_idx[k] as usize;
            let text = lexicon.words.text(&lexicon.storage, idx, hans);
            if !self.has_cand(text, full_consumed) {
                self.ranked_work.insert_at(
                    at.min(self.ranked_work.len()),
                    text,
                    full_consumed,
                    CandidateKind::Correction as u32,
                    CandidateScoreKind::Lexicon as u32,
                    res_score[k],
                );
                let wid = if pairs_present {
                    lexicon.index.word_ids.ids.get(idx)
                } else {
                    START
                };
                self.readings.record(text, lexicon.words.reading(&lexicon.storage, idx), wid);
                at += 1;
                self.ranked_work.truncate(CANDIDATE_LIMIT);
                if at >= CANDIDATE_LIMIT {
                    break;
                }
            }
        }
    }

    fn emit_latin_and_english(
        &mut self,
        lexicon: &Lexicon,
        input: &str,
        hans: bool,
        has_complete_sp: bool,
    ) {
        let len = input.len();
        if !(2..=latin::LONGEST).contains(&len) || !input.bytes().all(|b| b.is_ascii_alphabetic()) {
            return;
        }
        let mut raw_lower = [0u8; latin::LONGEST];
        for (dst, &src) in raw_lower[..len].iter_mut().zip(input.as_bytes()) {
            *dst = src.to_ascii_lowercase();
        }
        let Ok(lower_str) = std::str::from_utf8(&raw_lower[..len]) else { return };
        let has_vowel = raw_lower[..len].iter().any(|b| b"aeiouy".contains(b));
        let mut at = if !has_complete_sp && has_vowel {
            0
        } else {
            2.min(self.ranked_work.len())
        };

        if let Some((lo, hi, _term)) = latin::span(lexicon, &raw_lower[..len], 0, len) {
            for idx in lo..hi {
                if lexicon.words.is_no_suggest(idx) {
                    continue;
                }
                let text = lexicon.words.text(&lexicon.storage, idx, hans);
                if !text.is_empty() && !self.has_cand(text, len) {
                    let sc = whole_word_score(lexicon, idx);
                    self.ranked_work.insert_at(
                        at.min(self.ranked_work.len()),
                        text,
                        len,
                        CandidateKind::Exact as u32,
                        CandidateScoreKind::Lexicon as u32,
                        sc,
                    );
                    self.readings.record(text, lower_str, START);
                    at += 1;
                }
            }
        }

        if let Some(en) = lexicon.english() {
            if has_vowel {
                let (lo, hi) = en.range(&raw_lower[..len]);
                for row in lo..hi {
                    let flags = en.flags(row);
                    if flags & (NO_SUGGEST | SOFT) != 0 {
                        continue;
                    }
                    if has_complete_sp && (flags & IN_CHINESE) == 0 && !en.is_common(row) {
                        continue;
                    }
                    let text = en.spelling(row);
                    if text.is_empty() || self.has_cand(text, len) {
                        continue;
                    }
                    let sc = en.score(row);
                    self.ranked_work.insert_at(
                        at.min(self.ranked_work.len()),
                        text,
                        len,
                        CandidateKind::Exact as u32,
                        CandidateScoreKind::Lexicon as u32,
                        sc,
                    );
                    self.readings.record(text, lower_str, START);
                    at += 1;
                    if self.ranked_work.len() >= CANDIDATE_LIMIT {
                        break;
                    }
                }
            }
        }
        self.ranked_work.truncate(CANDIDATE_LIMIT);
    }

    /// Japanese words whose romaji reading is the whole raw input, placed the way the Latin
    /// pass-through is: first when the keys spell no complete Shuangpin word, else after two.
    fn emit_japanese(&mut self, input: &str, has_complete_sp: bool) {
        let len = input.len();
        let mut at = if has_complete_sp { 2.min(self.ranked_work.len()) } else { 0 };
        for row in 0..self.japanese.len() {
            if self.japanese.reading(row) != input {
                continue;
            }
            let text = self.japanese.text(row);
            if self.has_cand(text, len) {
                continue;
            }
            self.ranked_work.insert_at(
                at.min(self.ranked_work.len()),
                text,
                len,
                CandidateKind::Japanese as u32,
                CandidateScoreKind::Lexicon as u32,
                word_score(self.japanese.weight[row]),
            );
            self.readings.record(text, input, START);
            at += 1;
        }
        self.ranked_work.truncate(CANDIDATE_LIMIT);
    }

    fn emit_mixed_latin_suffix(
        &mut self,
        lexicon: &Lexicon,
        input: &str,
        hans: bool,
        has_complete_sp: bool,
        left_word_id: u32,
    ) {
        if !(6..=32).contains(&input.len()) || !input.is_ascii() {
            return;
        }
        let unit_count = self.units.unit_count;
        if unit_count < 2 {
            return;
        }
        let full_consumed = input.len();
        let mut at = if !has_complete_sp {
            0
        } else {
            2.min(self.ranked_work.len())
        };

        // Longest English suffix first (`split_unit` ascending) so e.g. `iphone` wins before `one`,
        // stopping immediately after the first matched suffix to preserve O(1) keystroke latency.
        for split_unit in 1..unit_count {
            let split = usize::from(self.units.consumed_end[split_unit - 1]);
            if split < 2 || input.len() <= split {
                continue;
            }
            let tail = &input[split..];
            let tail_len = tail.len();
            if !(3..=16).contains(&tail_len) || !tail.bytes().all(|b| b.is_ascii_alphabetic()) {
                continue;
            }
            let mut tail_lower = [0u8; 16];
            for (dst, &src) in tail_lower[..tail_len].iter_mut().zip(tail.as_bytes()) {
                *dst = src.to_ascii_lowercase();
            }
            if !tail_lower[..tail_len].iter().any(|b| b"aeiouy".contains(b)) {
                continue;
            }
            let Ok(tail_lower_str) = std::str::from_utf8(&tail_lower[..tail_len]) else { continue };
            let latin_match = latin::span(lexicon, &tail_lower[..tail_len], 0, tail_len);
            let mut en_range: Option<(usize, usize)> = None;
            if latin_match.is_none() && !has_complete_sp {
                if let Some(en) = lexicon.english() {
                    if latin::syllables(lexicon, &tail_lower[..tail_len]) != 1 {
                        let (lo, hi) = en.range(&tail_lower[..tail_len]);
                        let any_ok = (lo..hi).any(|r| {
                            let flags = en.flags(r);
                            flags & (NO_SUGGEST | SOFT) == 0
                                && (flags & IN_CHINESE != 0 || en.is_common(r))
                        });
                        if any_ok {
                            en_range = Some((lo, hi));
                        }
                    }
                }
            }
            if latin_match.is_none() && en_range.is_none() {
                continue;
            }

            self.run_lattice_to(lexicon, hans, false, left_word_id, split_unit);
            if self.lattice.count_at(0) == 0 {
                continue;
            }
            let slot0 = PathLatticeSoA::slot_index(0, 0);
            let prefix_score = self.lattice.score[slot0];
            let mut prefix_text = std::mem::take(&mut self.lattice.text);
            prefix_text.clear();
            self.tmp_read_buf.clear();
            for s in self.lattice.words_from(slot0) {
                let w_idx = self.lattice.word[s] as usize;
                prefix_text.push_str(lexicon.words.text(&lexicon.storage, w_idx, hans));
                self.tmp_read_buf.push_str(lexicon.words.reading(&lexicon.storage, w_idx));
            }
            let prefix_read_len = self.tmp_read_buf.len();
            let mut emitted = false;

            if let Some((lo, hi, term)) = latin_match {
                for idx in lo..hi {
                    if lexicon.words.is_no_suggest(idx) {
                        continue;
                    }
                    let word = lexicon.words.text(&lexicon.storage, idx, hans);
                    if word.is_empty() {
                        continue;
                    }
                    self.tmp_cand_trad.clear();
                    self.tmp_cand_trad.push_str(&prefix_text);
                    self.tmp_cand_trad.push_str(word);
                    if !self.has_cand(&self.tmp_cand_trad, full_consumed) {
                        let sc = prefix_score + f64::from(lexicon.words.weight(idx)) / 700.0 - 19.0 + term;
                        self.ranked_work.insert_at(
                            at.min(self.ranked_work.len()),
                            &self.tmp_cand_trad,
                            full_consumed,
                            CandidateKind::Path as u32,
                            CandidateScoreKind::Path as u32,
                            sc,
                        );
                        self.tmp_read_buf.truncate(prefix_read_len);
                        self.tmp_read_buf.push_str(tail_lower_str);
                        self.readings.record(&self.tmp_cand_trad, &self.tmp_read_buf, START);
                        at += 1;
                        emitted = true;
                    }
                }
            } else if let (Some(en), Some((lo, hi))) = (lexicon.english(), en_range) {
                for row in lo..hi {
                    let flags = en.flags(row);
                    if flags & (NO_SUGGEST | SOFT) != 0
                        || ((flags & IN_CHINESE) == 0 && !en.is_common(row))
                    {
                        continue;
                    }
                    let word = en.spelling(row);
                    if word.is_empty() {
                        continue;
                    }
                    self.tmp_cand_trad.clear();
                    self.tmp_cand_trad.push_str(&prefix_text);
                    self.tmp_cand_trad.push_str(word);
                    if !self.has_cand(&self.tmp_cand_trad, full_consumed) {
                        let sc = prefix_score + en.score(row) + latin::LATIN_TERM;
                        self.ranked_work.insert_at(
                            at.min(self.ranked_work.len()),
                            &self.tmp_cand_trad,
                            full_consumed,
                            CandidateKind::Path as u32,
                            CandidateScoreKind::Path as u32,
                            sc,
                        );
                        self.tmp_read_buf.truncate(prefix_read_len);
                        self.tmp_read_buf.push_str(tail_lower_str);
                        self.readings.record(&self.tmp_cand_trad, &self.tmp_read_buf, START);
                        at += 1;
                        emitted = true;
                    }
                }
            }
            self.lattice.text = prefix_text;
            if emitted {
                break;
            }
        }
        self.ranked_work.truncate(CANDIDATE_LIMIT);
    }

    fn emit_typo_rescue(&mut self, lexicon: &Lexicon, input: &str, hans: bool) {
        let n = input.len();
        if !(2..=12).contains(&n)
            || !n.is_multiple_of(2)
            || input.as_bytes().contains(&b'\'')
            || !input.bytes().all(|b| self.keymap.is_active_key(b))
        {
            return;
        }
        let mut orig = [0u8; 16];
        for (dst, &src) in orig[..n].iter_mut().zip(input.as_bytes()) {
            *dst = src.to_ascii_lowercase();
        }
        let mut probe = [0u8; 16];
        let mut res_idx = [0u32; 16];
        let mut res_score = [0.0f64; 16];
        let mut res_len = 0usize;

        // (a) Adjacent transpositions swap(i, i + 1).
        for i in 0..(n - 1) {
            if orig[i] == orig[i + 1] {
                continue;
            }
            probe[..n].copy_from_slice(&orig[..n]);
            probe.swap(i, i + 1);
            let penalty = 3.0 + swap_adjustment(orig[i], orig[i + 1]);
            probe_typo_words(
                lexicon,
                &self.keymap,
                &probe[..n],
                hans,
                penalty,
                &mut self.dfs_buf,
                &mut self.dfs_syls,
                &mut res_idx,
                &mut res_score,
                &mut res_len,
            );
        }

        // (b) Single-key KeyPlane tight_neighbors substitutions.
        for i in 0..n {
            let b = orig[i];
            for &neigh in self.plane.tight_neighbors(b) {
                probe[..n].copy_from_slice(&orig[..n]);
                probe[i] = neigh;
                let adj = self
                    .plane
                    .z2(b, neigh)
                    .map_or(0.45, sub_adjustment_for);
                let penalty = 3.0 + adj;
                probe_typo_words(
                    lexicon,
                    &self.keymap,
                    &probe[..n],
                    hans,
                    penalty,
                    &mut self.dfs_buf,
                    &mut self.dfs_syls,
                    &mut res_idx,
                    &mut res_score,
                    &mut res_len,
                );
            }
        }

        if res_len == 0 {
            return;
        }
        sort_scored_rows(lexicon, hans, &mut res_idx, &mut res_score, res_len);
        let pairs_present = lexicon.pairs().is_some();
        for k in 0..res_len.min(4) {
            let idx = res_idx[k] as usize;
            let text = lexicon.words.text(&lexicon.storage, idx, hans);
            if !self.has_cand(text, n) {
                self.ranked_work.push(
                    text,
                    n,
                    CandidateKind::Correction as u32,
                    CandidateScoreKind::Fallback as u32,
                    res_score[k],
                );
                let wid = if pairs_present {
                    lexicon.index.word_ids.ids.get(idx)
                } else {
                    START
                };
                self.readings.record(text, lexicon.words.reading(&lexicon.storage, idx), wid);
            }
        }
    }

    #[inline]
    fn has_cand(&self, text: &str, consumed: usize) -> bool {
        (0..self.ranked_work.len())
            .any(|i| self.ranked_work.consumed[i] == consumed && self.ranked_work.text(i) == text)
    }

    fn volunteers_shuangpin(
        &self,
        lexicon: &Lexicon,
        text: &str,
        consumed: usize,
        kind: u32,
        score_kind: u32,
    ) -> bool {
        if lexicon.no_suggest().is_empty() {
            return false;
        }
        if kind == CandidateKind::Correction as u32
            || score_kind == CandidateScoreKind::Fallback as u32
            || score_kind == CandidateScoreKind::FuzzyInitial as u32
        {
            return lexicon.is_no_suggest_text(text) || lexicon.mentions_no_suggest(text);
        }
        let unit_count = self.units.unit_count;
        let mut covered_units = 0usize;
        while covered_units < unit_count
            && usize::from(self.units.consumed_end[covered_units]) <= consumed
        {
            covered_units += 1;
        }
        let exact_unit_boundary = covered_units > 0
            && usize::from(self.units.consumed_end[covered_units - 1]) == consumed;
        let exps = &self.units.expansions[..covered_units];
        lexicon.volunteers_by(
            text,
            |letters| exact_unit_boundary && units_match_letters(exps, letters),
            |letters| (0..covered_units).any(|s| units_match_prefix(&exps[s..covered_units], letters)),
        )
    }

    fn finish_candidates(&self, lexicon: &Lexicon, out: &mut CandidatePoolSoA) {
        for i in 0..self.ranked_work.len() {
            if out.len() == CANDIDATE_LIMIT {
                break;
            }
            let text = self.ranked_work.text(i);
            if meowpuut_flags::contains_flag(text)
                || self.volunteers_shuangpin(
                    lexicon,
                    text,
                    self.ranked_work.consumed[i],
                    self.ranked_work.kind[i],
                    self.ranked_work.score_kind[i],
                )
            {
                continue;
            }
            out.push(
                text,
                self.ranked_work.consumed[i],
                self.ranked_work.kind[i],
                self.ranked_work.score_kind[i],
                self.ranked_work.score[i],
            );
        }
    }

    fn format_preedit(
        &self,
        input: &str,
        expanded_preedit: bool,
        out: &CandidatePoolSoA,
        preedit: &mut String,
    ) {
        if !expanded_preedit {
            preedit.push_str(input);
            return;
        }
        if !out.is_empty() {
            let top_text = out.text(0);
            let top_consumed = out.consumed[0];
            if let Some(reading) = self.readings.find(top_text) {
                push_expanded_reading(reading, preedit);
                if top_consumed < input.len() {
                    let rest = input[top_consumed..].trim_start_matches('\'');
                    if !rest.is_empty() {
                        if !preedit.is_empty() && !preedit.ends_with('\'') {
                            preedit.push('\'');
                        }
                        self.push_unconsumed_tail(rest, preedit);
                    }
                }
                return;
            }
        }
        // Fallback when no candidate matched: display segmented raw pairs.
        for u in 0..self.units.unit_count {
            if u > 0 {
                preedit.push('\'');
            }
            if let Some(&first_syl) = self.units.expansions[u].first() {
                preedit.push_str(first_syl);
            } else {
                preedit.push(char::from(self.units.k1[u]));
                preedit.push(char::from(self.units.k2[u]));
            }
        }
        if let Some((odd_k1, _, _)) = self.units.trailing_odd {
            if !preedit.is_empty() {
                preedit.push('\'');
            }
            if let Some(&pref) = self.keymap.initial_prefixes(odd_k1).as_slice().first() {
                preedit.push_str(pref);
            } else {
                preedit.push(char::from(odd_k1));
            }
        }
    }

    fn push_unconsumed_tail(&self, rest: &str, preedit: &mut String) {
        let mut first = true;
        for &b in rest.as_bytes() {
            if b == b'\'' {
                continue;
            }
            if !first && b.is_ascii_alphabetic() {
                preedit.push(char::from(b.to_ascii_lowercase()));
                continue;
            }
            first = false;
            if rest.len() == 1 {
                if let Some(&pref) = self.keymap.initial_prefixes(b).as_slice().first() {
                    preedit.push_str(pref);
                    continue;
                }
            }
            preedit.push(char::from(b.to_ascii_lowercase()));
        }
    }

    /// Readings with one Latin word of the tables among the key pairs (`okmqwfti` OK沒問題), the most used words first.
    /// Two letters are a word only at the start; a word that is also a Pinyin syllable is left to the pairs.
    fn latin_paths(&self, nano: &crate::nano::NanoEngine, input: &str) -> Vec<Vec<crate::nano::segment::SegUnit>> {
        use crate::nano::segment::SegUnit;
        let keys = input.to_ascii_lowercase();
        if !keys.bytes().all(|b| b.is_ascii_lowercase()) {
            return Vec::new();
        }
        let tables = &nano.tables;
        let unit = |token: &str, start: usize, end: usize, is_initial: bool| SegUnit {
            token: token.to_owned(),
            tone: 0,
            byte_start: start,
            byte_end: end,
            is_initial,
            symbol: 0,
            typo_cost_x10: 0,
        };
        let pairs = |from: usize, to: usize| -> Option<Vec<SegUnit>> {
            let bytes = keys.as_bytes();
            (from..to)
                .step_by(2)
                .map(|at| {
                    if at + 1 == to {
                        return Some(unit(self.keymap.initial_prefixes(bytes[at]).as_slice().first()?, at, to, true));
                    }
                    let exps = self.keymap.expand_pair(bytes[at], bytes[at + 1]);
                    let syl = exps.as_slice().iter().find(|s| tables.is_valid_syl(s))?;
                    Some(unit(syl, at, at + 2, false))
                })
                .collect()
        };
        let mut found = Vec::new();
        for start in (0..keys.len()).step_by(2) {
            let Some(before) = pairs(0, start) else { break };
            for end in start + if start == 0 { 2 } else { 3 }..=keys.len() {
                let key = &keys[start..end];
                let Some(latin) = tables.latin_by_key.get(key).filter(|_| !tables.is_valid_syl(key)) else { continue };
                let Some(after) = pairs(end, keys.len()) else { continue };
                found.push((latin.weight, [before.clone(), vec![unit(key, start, end, false)], after].concat()));
            }
        }
        found.sort_by_key(|(weight, path)| (std::cmp::Reverse(*weight), path.len()));
        found.into_iter().take(4).map(|(_, path)| path).collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn decode_nano_shuangpin(
        &mut self,
        lexicon: &Lexicon,
        nano: &crate::nano::NanoEngine,
        input: &str,
        hans: bool,
        expanded_preedit: bool,
        segment_context: &str,
        out: &mut CandidatePoolSoA,
        preedit: &mut String,
    ) {
        use crate::nano::segment::SegUnit;

        #[inline]
        fn pool_has(pool: &CandidatePoolSoA, txt: &str) -> bool {
            (0..pool.len()).any(|i| pool.text(i) == txt)
        }

        let unit_count = self.units.unit_count;
        let has_odd = self.units.trailing_odd.is_some();

        // 1) Single lone odd key (e.g. `v` -> `zh` -> `這/中/知...`)
        if unit_count == 0 {
            if let Some((odd_k1, start, end)) = self.units.trailing_odd {
                let prefixes = self.keymap.initial_prefixes(odd_k1);
                let mut chars: Vec<(f32, String)> = Vec::new();
                for &pref in prefixes.as_slice() {
                    for syl in &nano.tables.valid_syls_sorted {
                        if !syl.starts_with(pref) {
                            continue;
                        }
                        if let Some(cands) = nano.tables.syl_cands(hans, syl) {
                            for c in cands.iter().take(4) {
                                if let Some(ch) = char::from_u32(nano.model.vocab[c.cid as usize]) {
                                    let s = ch.to_string();
                                    if !nano.tables.no_suggest.mentions_no_suggest(&s)
                                        && !chars.iter().any(|(_, t)| t == &s)
                                    {
                                        chars.push((c.log_emit, s));
                                    }
                                }
                            }
                        }
                    }
                }
                chars.sort_by(|a, b| b.0.total_cmp(&a.0));
                for (sc, txt) in chars.into_iter().take(CANDIDATE_LIMIT) {
                    out.push(
                        &txt,
                        usize::from(end),
                        CandidateKind::Partial as u32,
                        CandidateScoreKind::Lexicon as u32,
                        f64::from(sc),
                    );
                }
                if expanded_preedit {
                    if let Some(&pref) = prefixes.as_slice().first() {
                        preedit.push_str(pref);
                    } else {
                        preedit.push_str(&input[usize::from(start)..usize::from(end)]);
                    }
                } else {
                    preedit.push_str(input);
                }
            }
            return;
        }

        // 2) Expand Shuangpin 2-key pairs into valid Pinyin SegUnit paths (bounded to top 8 paths).
        let mut paths: Vec<Vec<SegUnit>> = vec![Vec::with_capacity(unit_count + usize::from(has_odd))];
        let mut valid_all = true;
        for u in 0..unit_count {
            let exps = self.units.expansions[u].as_slice();
            let valid_syls: Vec<&str> = exps
                .iter()
                .copied()
                .filter(|s| nano.tables.is_valid_syl(s))
                .take(2)
                .collect();
            if valid_syls.is_empty() {
                valid_all = false;
                break;
            }
            let b_start = usize::from(self.units.raw_start[u]);
            let b_end = usize::from(self.units.consumed_end[u]);
            let mut next_paths = Vec::new();
            for p in &paths {
                for &syl in &valid_syls {
                    if next_paths.len() >= 8 {
                        break;
                    }
                    let mut np = p.clone();
                    np.push(SegUnit {
                        token: syl.to_owned(),
                        tone: 0,
                        byte_start: b_start,
                        byte_end: b_end,
                        is_initial: false,
                        symbol: 0,
                        typo_cost_x10: 0,
                    });
                    next_paths.push(np);
                }
            }
            paths = next_paths;
        }

        let mut latin_paths = self.latin_paths(nano, input);
        if valid_all || !latin_paths.is_empty() {
            if !valid_all {
                paths.clear();
            }
            if let Some((odd_k1, start, end)) = self.units.trailing_odd {
                let pref = self
                    .keymap
                    .initial_prefixes(odd_k1)
                    .as_slice()
                    .first()
                    .copied()
                    .unwrap_or("");
                if !pref.is_empty() {
                    for p in &mut paths {
                        p.push(SegUnit {
                            token: pref.to_owned(),
                            tone: 0,
                            byte_start: usize::from(start),
                            byte_end: usize::from(end),
                            is_initial: true,
                            symbol: 0,
                            typo_cost_x10: 0,
                        });
                    }
                }
            }

            let mut all_full: Vec<(f32, String, usize)> = Vec::new();
            let mut best_prefixes: Vec<(usize, f32, String)> = Vec::new();
            let mut all_leads: Vec<(usize, f32, String)> = Vec::new();
            let mut best_path: Option<Vec<SegUnit>> = None;
            let marked = crate::nano::decode::marked_words_spelled(&nano.tables, true, hans, &paths);

            paths.truncate(4);
            let plain = paths.len();
            paths.append(&mut latin_paths);
            for (pi, path) in paths.iter().enumerate() {
                let beam = if pi == 0 { 16 } else { 8 };
                let crate::nano::decode::Decoded { full: ranked, prefixes, leads } = crate::nano::decode::decode_units_beam(
                    &nano.model,
                    &nano.tables,
                    path,
                    segment_context,
                    hans,
                    pi >= plain,
                    false,
                    beam,
                    2.8,
                    None,
                    &mut self.nano_scratch,
                );
                all_leads.extend(leads);
                let consumed = path.last().map_or(input.len(), |u| u.byte_end);
                let top_sc = ranked.first().map_or(f32::NEG_INFINITY, |(s, _)| *s);
                if best_path.is_none() || (pi > 0 && top_sc > all_full.first().map_or(f32::NEG_INFINITY, |x| x.0)) {
                    best_path = Some(path.clone());
                    best_prefixes = prefixes;
                }
                for (sc, txt) in ranked {
                    if !nano.tables.no_suggest.mentions_no_suggest(&txt) || marked.contains(&txt) {
                        all_full.push((sc, txt, consumed));
                    }
                }
            }

            let traditional = |text: &str| hans && crate::nano::decode::has_simp_trad_form(&nano.model, &nano.tables, text);
            all_full.sort_by(|a, b| traditional(&a.1).cmp(&traditional(&b.1)).then_with(|| b.0.total_cmp(&a.0)));
            let head_cap = if has_odd { 2 } else { 5 };
            let mut deferred = Vec::new();
            let mut pushed = 0usize;
            for (sc, txt, cons) in all_full {
                if pool_has(out, &txt) {
                    continue;
                }
                let kind = if cons == input.len() { CandidateKind::Path as u32 } else { CandidateKind::Partial as u32 };
                if pushed < head_cap {
                    out.push(&txt, cons, kind, CandidateScoreKind::Path as u32, f64::from(sc));
                    pushed += 1;
                } else if deferred.len() < 8 {
                    deferred.push((sc, txt, cons, kind));
                }
            }
            best_prefixes.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.total_cmp(&a.1)));
            for (cons, sc, txt) in best_prefixes.iter().take(4) {
                if *cons > 0 && *cons < input.len() && !nano.tables.no_suggest.mentions_no_suggest(txt) && !pool_has(out, txt) {
                    out.push(txt, *cons, CandidateKind::Partial as u32, CandidateScoreKind::Path as u32, f64::from(*sc));
                }
            }
            for (sc, txt, cons, kind) in deferred {
                if out.len() >= CANDIDATE_LIMIT { break; }
                if !pool_has(out, &txt) {
                    out.push(&txt, cons, kind, CandidateScoreKind::Path as u32, f64::from(sc));
                }
            }
            // A marked word spelled in full stays typeable, after the everyday full-length candidates.
            for word in &marked {
                if !pool_has(out, word) {
                    out.push(word, input.len(), CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32, 0.0);
                }
            }
            // The words the input can start with, the longest first
            all_leads.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.total_cmp(&a.1)));
            for (cons, sc, txt) in all_leads {
                if out.len() >= CANDIDATE_LIMIT { break; }
                if !nano.tables.no_suggest.mentions_no_suggest(&txt) && !pool_has(out, &txt) {
                    out.push(&txt, cons, CandidateKind::Partial as u32, CandidateScoreKind::Path as u32, f64::from(sc));
                }
            }
            if let Some(ref p0) = best_path {
                if let Some(u0) = p0.first() {
                    if let Some(cands) = nano.tables.syl_cands(hans, &u0.token) {
                        for c in cands {
                            if out.len() >= CANDIDATE_LIMIT { break; }
                            if let Some(ch) = char::from_u32(nano.model.vocab[c.cid as usize]) {
                                let s = ch.to_string();
                                if !pool_has(out, &s) && !nano.tables.no_suggest.mentions_no_suggest(&s) {
                                    let kind = if u0.byte_end == input.len() { CandidateKind::Exact as u32 } else { CandidateKind::Partial as u32 };
                                    out.push(&s, u0.byte_end, kind, CandidateScoreKind::Lexicon as u32, f64::from(c.log_emit));
                                }
                            }
                        }
                    }
                }
                if expanded_preedit {
                    for (idx, u) in p0.iter().enumerate() {
                        if idx > 0 { preedit.push('\''); }
                        preedit.push_str(&u.token);
                    }
                } else {
                    preedit.push_str(input);
                }
            }
        }

        let _ = lexicon;
        let low = input.to_ascii_lowercase();
        let emit_inline_foreign = |out: &mut CandidatePoolSoA| {
            if let Some(lat) = nano.tables.latin_by_key.get(&low) {
                if !nano.tables.no_suggest.mentions_no_suggest(&lat.spelling)
                    && !pool_has(out, &lat.spelling)
                    && out.len() < CANDIDATE_LIMIT
                {
                    out.push(&lat.spelling, input.len(), CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32, f64::from(lat.weight));
                }
            } else if !nano.tables.no_suggest.mentions_no_suggest(&low)
                && nano.tables.en_words.contains_key(&low)
                && !pool_has(out, input)
                && out.len() < CANDIDATE_LIMIT
            {
                out.push(input, input.len(), CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32, 0.0);
            }
            for ji in 0..self.japanese.len() {
                if self.japanese.reading(ji) == low {
                    let txt = self.japanese.text(ji);
                    if !nano.tables.no_suggest.mentions_no_suggest(txt)
                        && !pool_has(out, txt)
                        && out.len() < CANDIDATE_LIMIT
                    {
                        out.push(txt, input.len(), CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32, f64::from(self.japanese.weight[ji]));
                    }
                }
            }
        };

        // 3) When no valid Shuangpin pair decoded, emit exact English/Latin/Japanese BEFORE initial-only
        //    abbreviation gibberish; when Shuangpin pairs decoded, keep them ahead of inline foreign words.
        let no_sp_match = out.is_empty();
        if no_sp_match {
            emit_inline_foreign(out);
        }
        if no_sp_match {
            let mut init_units = Vec::new();
            for (idx, &b) in input.as_bytes().iter().take(6).enumerate() {
                if !self.keymap.is_active_key(b) {
                    continue;
                }
                if let Some(&pref) = self.keymap.initial_prefixes(b).as_slice().first() {
                    init_units.push(SegUnit {
                        token: pref.to_owned(),
                        tone: 0,
                        byte_start: idx,
                        byte_end: idx + 1,
                        is_initial: true,
                        symbol: 0,
                        typo_cost_x10: 0,
                    });
                }
            }
            if init_units.len() >= 2 {
                let crate::nano::decode::Decoded { full: ranked, .. } = crate::nano::decode::decode_units_beam(
                    &nano.model,
                    &nano.tables,
                    &init_units,
                    segment_context,
                    hans,
                    false,
                    false,
                    8,
                    2.8,
                    None,
                    &mut self.nano_scratch,
                );
                let cons = init_units.last().map_or(input.len(), |u| u.byte_end);
                for (sc, txt) in ranked.into_iter().take(6) {
                    if !nano.tables.no_suggest.mentions_no_suggest(&txt) && !pool_has(out, &txt) {
                        out.push(&txt, cons, CandidateKind::Correction as u32, CandidateScoreKind::Path as u32, f64::from(sc));
                    }
                }
            }
        } else {
            // 4) Inline English / Latin / Japanese whole-input pass-through after Shuangpin words
            emit_inline_foreign(out);
        }
        if preedit.is_empty() {
            preedit.push_str(input);
        }
    }
}

/// Stateful Shuangpin composition session wrapping an [`Arc<Lexicon>`] and [`ShuangpinEngine`].
#[derive(Debug, Clone)]
pub struct ShuangpinState {
    lexicon: Arc<Lexicon>,
    engine: ShuangpinEngine,
    input: String,
    preedit: String,
    committed: String,
    segment_context: String,
    candidates: CandidatePoolSoA,
    hans: bool,
    expanded_preedit: bool,
    picked_id: u32,
}

impl ShuangpinState {
    /// Creates a new stateful Shuangpin session with the specified keymap.
    pub fn new(lexicon: Arc<Lexicon>, keymap: ShuangpinKeymap) -> Self {
        Self {
            lexicon,
            engine: ShuangpinEngine::new(keymap),
            input: String::with_capacity(MAX_INPUT + 8),
            preedit: String::with_capacity(MAX_INPUT * 3 + 8),
            committed: String::with_capacity(MAX_INPUT * 3 + 8),
            segment_context: String::with_capacity(64),
            candidates: CandidatePoolSoA::with_capacity(CANDIDATE_LIMIT + 32),
            hans: false,
            expanded_preedit: false,
            picked_id: START,
        }
    }

    /// Creates a new stateful Shuangpin session from a built-in [`ShuangpinPreset`].
    pub fn from_preset(lexicon: Arc<Lexicon>, preset: ShuangpinPreset) -> Self {
        Self::new(lexicon, ShuangpinKeymap::from_preset(preset))
    }

    #[inline]
    pub fn keymap(&self) -> &ShuangpinKeymap {
        self.engine.keymap()
    }

    pub fn set_keymap(&mut self, keymap: ShuangpinKeymap) {
        self.engine.set_keymap(keymap);
        self.refresh();
    }

    #[inline]
    pub fn key_plane(&self) -> &KeyPlane {
        self.engine.key_plane()
    }

    pub fn set_key_plane(&mut self, plane: KeyPlane) {
        self.engine.set_key_plane(plane);
        self.refresh();
    }

    #[inline]
    pub fn hans(&self) -> bool {
        self.hans
    }

    pub fn set_hans(&mut self, hans: bool) {
        if self.hans != hans {
            self.hans = hans;
            self.refresh();
        }
    }

    #[inline]
    pub fn expanded_preedit(&self) -> bool {
        self.expanded_preedit
    }

    pub fn set_expanded_preedit(&mut self, expanded: bool) {
        if self.expanded_preedit != expanded {
            self.expanded_preedit = expanded;
            self.refresh();
        }
    }

    #[inline]
    pub fn segment_context(&self) -> &str {
        &self.segment_context
    }

    pub fn set_segment_context(&mut self, ctx: &str) {
        self.segment_context.clear();
        let start = ctx
            .char_indices()
            .rev()
            .nth(3)
            .map_or(0, |(idx, _)| idx);
        self.segment_context.push_str(&ctx[start..]);
        self.picked_id = START;
        self.refresh();
    }

    /// Appends one raw Shuangpin key (`a..=z`, `;` when active, or `'`) and refreshes candidates.
    pub fn key(&mut self, byte: u8) -> bool {
        if self.input.len() >= MAX_INPUT {
            return false;
        }
        let low = byte.to_ascii_lowercase();
        if low != b'\'' && !self.engine.keymap().is_active_key(low) {
            return false;
        }
        self.input.push(char::from(low));
        self.refresh();
        true
    }

    /// Pushes a slice of raw Shuangpin keys and refreshes once.
    pub fn push_str(&mut self, keys: &str) -> bool {
        let mut accepted = false;
        for &b in keys.as_bytes() {
            if self.input.len() >= MAX_INPUT {
                break;
            }
            let low = b.to_ascii_lowercase();
            if low == b'\'' || self.engine.keymap().is_active_key(low) {
                self.input.push(char::from(low));
                accepted = true;
            }
        }
        if accepted {
            self.refresh();
        }
        accepted
    }

    /// Registers a reviewed Japanese word (romaji `reading`) for 中日混打 candidates.
    pub fn add_japanese_word(&mut self, reading: &str, text: &str, weight: i32, is_single_han: bool) {
        self.engine.add_japanese_word(reading, text, weight, is_single_han);
    }

    pub fn backspace(&mut self) -> bool {
        if self.input.pop().is_none() {
            return false;
        }
        self.refresh();
        true
    }

    pub fn clear(&mut self) {
        self.input.clear();
        self.preedit.clear();
        self.candidates.clear();
    }

    pub fn refresh(&mut self) {
        self.engine.decode_into(
            &self.lexicon,
            &self.input,
            self.hans,
            self.expanded_preedit,
            &self.segment_context,
            self.picked_id,
            &mut self.candidates,
            &mut self.preedit,
        );
    }

    #[inline]
    pub fn input(&self) -> &str {
        &self.input
    }

    #[inline]
    pub fn preedit(&self) -> &str {
        &self.preedit
    }

    #[inline]
    pub fn committed(&self) -> &str {
        &self.committed
    }

    #[inline]
    pub fn clear_commit(&mut self) {
        self.committed.clear();
    }

    #[inline]
    pub fn candidates(&self) -> &CandidatePoolSoA {
        &self.candidates
    }

    #[inline]
    pub fn candidate_count(&self) -> usize {
        self.candidates.len()
    }

    #[inline]
    pub fn candidate(&self, idx: usize) -> &str {
        if idx < self.candidates.len() {
            self.candidates.text(idx)
        } else {
            ""
        }
    }

    pub fn candidate_info(&self, idx: usize) -> Option<CandidateInfo> {
        if idx >= self.candidates.len() {
            return None;
        }
        let consumed = self.candidates.consumed[idx];
        let mut rem_off = consumed.min(self.input.len());
        while rem_off < self.input.len() && self.input.as_bytes()[rem_off] == b'\'' {
            rem_off += 1;
        }
        Some(CandidateInfo {
            kind: self.candidates.kind[idx],
            score_kind: self.candidates.score_kind[idx],
            consumed_bytes: consumed as u64,
            remaining_offset_bytes: rem_off as u64,
            score: self.candidates.score[idx],
        })
    }

    /// Commits candidate `idx`, trims consumed raw input (plus trailing `'`), updates
    /// `segment_context`, and refreshes remaining input if any.
    pub fn choose(&mut self, idx: usize) -> bool {
        let Some(info) = self.candidate_info(idx) else {
            return false;
        };
        let text = self.candidates.text(idx);
        self.committed.push_str(text);
        append_context_into(&mut self.segment_context, text);
        self.picked_id = if self.lexicon.pairs().is_some() {
            self.engine.readings.find_last_id(text)
        } else {
            START
        };

        let rem_off = info.remaining_offset_bytes as usize;
        if rem_off >= self.input.len() {
            self.input.clear();
            self.preedit.clear();
            self.candidates.clear();
        } else {
            self.input.drain(..rem_off);
            self.refresh();
        }
        true
    }

    /// Commits candidate 0 (or raw input if no candidate exists) and clears composition.
    pub fn commit(&mut self) {
        if !self.candidates.is_empty() {
            let text = self.candidates.text(0);
            self.committed.push_str(text);
            append_context_into(&mut self.segment_context, text);
        } else {
            self.committed.push_str(&self.input);
            self.segment_context.clear();
            self.picked_id = START;
        }
        self.clear();
    }

    /// Combined capacity signature of internal SoA buffers for zero-allocation testing.
    pub fn capacity_signature(&self) -> usize {
        self.input.capacity()
            + self.preedit.capacity()
            + self.committed.capacity()
            + self.segment_context.capacity()
            + self.candidates.arena.capacity()
            + self.candidates.score.capacity()
            + self.engine.capacity_signature()
    }

}

fn append_context_into(segment_context: &mut String, text: &str) {
    segment_context.push_str(text);
    let chars = utf8_char_count(segment_context);
    if chars > 4 {
        let drop_chars = chars - 4;
        if let Some((byte_idx, _)) = segment_context.char_indices().nth(drop_chars) {
            segment_context.drain(..byte_idx);
        }
    }
}

/// Checks whether toned Lexicon reading `wr` (`"ni3hao3"`) matches the exact sequence of
/// untoned syllable spellings (`["ni", "hao"]`) without cross-boundary splits like `"xian"` vs `"xi'an"`.
#[inline]
fn reading_matches_syllables(wr: &str, syls: &[&'static str]) -> bool {
    let mut bytes = wr.as_bytes();
    for &expected in syls {
        let Some(tone_pos) = bytes.iter().position(|&b| is_tone(b, true)) else {
            return false;
        };
        if &bytes[..tone_pos] != expected.as_bytes() {
            return false;
        }
        bytes = &bytes[tone_pos + 1..];
    }
    bytes.is_empty()
}

/// Checks whether toned `wr` starts with `syls` followed by a syllable matching `onset`.
#[inline]
fn reading_matches_prefix_and_onset(wr: &str, syls: &[&'static str], onset: &str) -> bool {
    let mut bytes = wr.as_bytes();
    for &expected in syls {
        let Some(tone_pos) = bytes.iter().position(|&b| is_tone(b, true)) else {
            return false;
        };
        if &bytes[..tone_pos] != expected.as_bytes() {
            return false;
        }
        bytes = &bytes[tone_pos + 1..];
    }
    if bytes.is_empty() {
        return false;
    }
    let rest = std::str::from_utf8(bytes).unwrap_or("");
    reading_matches_onset(rest, onset)
}

#[inline]
fn reading_matches_onset(reading: &str, onset: &str) -> bool {
    if !reading.starts_with(onset) {
        return false;
    }
    match onset {
        "z" | "c" | "s" => !reading.as_bytes().get(1).is_some_and(|&b| b == b'h'),
        _ => true,
    }
}

#[inline]
fn push_expanded_reading(toned: &str, out: &mut String) {
    let bytes = toned.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if is_tone(b, true) {
            if i + 1 < bytes.len() {
                out.push('\'');
            }
        } else if b.is_ascii_alphabetic() {
            out.push(char::from(b.to_ascii_lowercase()));
        }
    }
}

fn word_floor(totals: &[f64]) -> f64 {
    if totals.len() <= WORD_STEPS {
        return f64::NEG_INFINITY;
    }
    let mut copy = [0.0f64; LATTICE_STATES];
    let copy = &mut copy[..totals.len()];
    copy.copy_from_slice(totals);
    *copy.select_nth_unstable_by(WORD_STEPS - 1, |a, b| b.total_cmp(a)).1
}

fn rank_next_steps(
    lexicon: &Lexicon,
    lattice: &PathLatticeSoA,
    hans: bool,
    step_paths: &mut StepPathsSoA,
    from: usize,
    chunk: usize,
) -> usize {
    let StepPathsSoA { score, word, next, order, .. } = step_paths;
    let text = |idx: usize| {
        std::iter::once(word[idx] as usize)
            .chain(lattice.words_from(next[idx] as usize).map(move |s| lattice.word[s] as usize))
            .flat_map(move |w| lexicon.words.text(&lexicon.storage, w, hans).bytes())
    };
    let cmp = |&a: &usize, &b: &usize| {
        score[b]
            .total_cmp(&score[a])
            .then_with(|| text(a).cmp(text(b)))
            .then(a.cmp(&b))
    };
    let rest = &mut order[from..];
    if rest.len() > chunk {
        rest.select_nth_unstable_by(chunk - 1, cmp);
        rest[..chunk].sort_unstable_by(cmp);
        from + chunk
    } else {
        rest.sort_unstable_by(cmp);
        order.len()
    }
}

/// Single binary-search helper returning `(exact_range, has_longer)` for `prefix`.
#[inline]
fn lookup_bucket_and_longer(lexicon: &Lexicon, prefix: &str) -> (Option<(usize, usize)>, bool) {
    let bucket = lexicon.lower_bound_bucket(prefix);
    let len = lexicon.buckets.len();
    if bucket >= len {
        return (None, false);
    }
    let bkey = lexicon.buckets.key(&lexicon.storage, bucket);
    if !bkey.starts_with(prefix) {
        return (None, false);
    }
    let exact_range = if bkey == prefix {
        Some(lexicon.buckets.range(bucket))
    } else {
        None
    };
    let has_longer = bkey.len() > prefix.len()
        || (bucket + 1 < len && lexicon.buckets.key(&lexicon.storage, bucket + 1).starts_with(prefix));
    (exact_range, has_longer)
}

#[inline]
fn reading_matches_two_onsets(wr: &str, onset1: &str, onset2: &str) -> bool {
    let bytes = wr.as_bytes();
    let Some(t1) = bytes.iter().position(|&b| is_tone(b, true)) else {
        return false;
    };
    let rest = &bytes[t1 + 1..];
    let Some(t2) = rest.iter().position(|&b| is_tone(b, true)) else {
        return false;
    };
    if t1 + 1 + t2 + 1 != bytes.len() {
        return false;
    }
    let s1 = std::str::from_utf8(&bytes[..t1]).unwrap_or("");
    let s2 = std::str::from_utf8(&rest[..t2]).unwrap_or("");
    reading_matches_onset(s1, onset1) && reading_matches_onset(s2, onset2)
}

fn units_match_letters(exps: &[ExpandedSyllables], letters: &[u8]) -> bool {
    if exps.is_empty() {
        return letters.is_empty();
    }
    if letters.is_empty() {
        return false;
    }
    for &syl in exps[0].as_slice() {
        let sb = syl.as_bytes();
        if letters.starts_with(sb) && units_match_letters(&exps[1..], &letters[sb.len()..]) {
            return true;
        }
    }
    false
}

fn units_match_prefix(exps: &[ExpandedSyllables], letters: &[u8]) -> bool {
    if letters.is_empty() {
        return true;
    }
    if exps.is_empty() {
        return false;
    }
    for &syl in exps[0].as_slice() {
        let sb = syl.as_bytes();
        if letters.starts_with(sb) && units_match_prefix(&exps[1..], &letters[sb.len()..]) {
            return true;
        }
    }
    false
}

fn record_scored_row(
    lexicon: &Lexicon,
    hans: bool,
    word_idx: u32,
    score: f64,
    out_idx: &mut [u32; 16],
    out_score: &mut [f64; 16],
    out_len: &mut usize,
) {
    let text = lexicon.words.text(&lexicon.storage, word_idx as usize, hans);
    if let Some(pos) = (0..*out_len)
        .find(|&i| lexicon.words.text(&lexicon.storage, out_idx[i] as usize, hans) == text)
    {
        if out_score[pos] < score {
            out_idx[pos] = word_idx;
            out_score[pos] = score;
        }
        return;
    }
    if *out_len < out_idx.len() {
        out_idx[*out_len] = word_idx;
        out_score[*out_len] = score;
        *out_len += 1;
    } else if let Some((min_pos, _)) = (0..*out_len)
        .map(|i| (i, out_score[i]))
        .min_by(|a, b| a.1.total_cmp(&b.1))
    {
        if out_score[min_pos] < score {
            out_idx[min_pos] = word_idx;
            out_score[min_pos] = score;
        }
    }
}

fn sort_scored_rows(
    lexicon: &Lexicon,
    hans: bool,
    out_idx: &mut [u32; 16],
    out_score: &mut [f64; 16],
    len: usize,
) {
    for i in 1..len {
        let mut j = i;
        while j > 0 {
            let cmp = out_score[j]
                .total_cmp(&out_score[j - 1])
                .then_with(|| {
                    let ta = lexicon.words.text(&lexicon.storage, out_idx[j - 1] as usize, hans);
                    let tb = lexicon.words.text(&lexicon.storage, out_idx[j] as usize, hans);
                    ta.cmp(tb)
                });
            if cmp == Ordering::Greater {
                out_idx.swap(j - 1, j);
                out_score.swap(j - 1, j);
                j -= 1;
            } else {
                break;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn probe_typo_words(
    lexicon: &Lexicon,
    keymap: &ShuangpinKeymap,
    probe: &[u8],
    hans: bool,
    penalty: f64,
    dfs_buf: &mut [u8; MAX_INPUT],
    dfs_syls: &mut [&'static str; MAX_WORD_SYLS],
    out_idx: &mut [u32; 16],
    out_score: &mut [f64; 16],
    out_len: &mut usize,
) {
    let pair_count = probe.len() / 2;
    if pair_count == 0 || pair_count > 6 {
        return;
    }
    let mut pair_exps = [ExpandedSyllables::new(); 6];
    for p in 0..pair_count {
        let exps = keymap.expand_pair(probe[p * 2], probe[p * 2 + 1]);
        if exps.is_empty() {
            return;
        }
        pair_exps[p] = exps;
    }
    probe_typo_dfs(
        lexicon,
        &pair_exps[..pair_count],
        0,
        hans,
        penalty,
        dfs_buf,
        0,
        dfs_syls,
        out_idx,
        out_score,
        out_len,
    );
}

#[allow(clippy::too_many_arguments)]
fn probe_typo_dfs(
    lexicon: &Lexicon,
    pair_exps: &[ExpandedSyllables],
    depth: usize,
    hans: bool,
    penalty: f64,
    dfs_buf: &mut [u8; MAX_INPUT],
    buf_len: usize,
    dfs_syls: &mut [&'static str; MAX_WORD_SYLS],
    out_idx: &mut [u32; 16],
    out_score: &mut [f64; 16],
    out_len: &mut usize,
) {
    for &syl in pair_exps[depth].as_slice() {
        let sb = syl.as_bytes();
        let new_len = buf_len + sb.len();
        if new_len > dfs_buf.len() {
            continue;
        }
        dfs_buf[buf_len..new_len].copy_from_slice(sb);
        dfs_syls[depth] = syl;
        let prefix = std::str::from_utf8(&dfs_buf[..new_len]).unwrap_or("");
        let (exact_range, has_longer) = lookup_bucket_and_longer(lexicon, prefix);
        if depth + 1 == pair_exps.len() {
            if let Some((lo, hi)) = exact_range {
                let syl_slice = &dfs_syls[..=depth];
                let mut kept_here = 0usize;
                for idx in lo..hi {
                    if !lexicon.words.is_fully_spelled(idx) || lexicon.words.is_no_suggest(idx) {
                        continue;
                    }
                    let wr = lexicon.words.reading(&lexicon.storage, idx);
                    if !reading_matches_syllables(wr, syl_slice) {
                        continue;
                    }
                    let text = lexicon.words.text(&lexicon.storage, idx, hans);
                    if text.is_empty()
                        || text.is_ascii()
                        || meowpuut_flags::contains_flag(text)
                        || lexicon.mentions_no_suggest(text)
                    {
                        continue;
                    }
                    let sc = whole_word_score(lexicon, idx) - penalty;
                    record_scored_row(lexicon, hans, idx as u32, sc, out_idx, out_score, out_len);
                    kept_here += 1;
                    if kept_here >= 8 {
                        break;
                    }
                }
            }
        } else if has_longer {
            probe_typo_dfs(
                lexicon,
                pair_exps,
                depth + 1,
                hans,
                penalty,
                dfs_buf,
                new_len,
                dfs_syls,
                out_idx,
                out_score,
                out_len,
            );
        }
    }
}

#[cfg(test)]
mod stack_tests {
    use super::*;

    #[test]
    fn shuangpin_state_fits_small_worker_stack() {
        assert!(
            std::mem::size_of::<ShuangpinState>() < 16 * 1024,
            "ShuangpinState stack size must stay tiny (<16 KiB), got {} B",
            std::mem::size_of::<ShuangpinState>()
        );
        let tsv = concat!(
            "MEOWPUUT-PINYIN-1\n",
            "hao\thao3\t好\t好\t4800\n",
            "ni\tni3\t你\t你\t5000\n",
            "nihao\tni3hao3\t你好\t你好\t5400\n",
        );
        let lex = Arc::new(Lexicon::load(tsv).expect("valid tsv"));
        let handle = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                let mut s = ShuangpinState::from_preset(lex, ShuangpinPreset::MeowpuutPaw);
                for &b in b"nihk" {
                    assert!(s.key(b));
                }
                assert!(s.candidate_count() > 0);
                s.candidate(0).to_string()
            })
            .expect("spawn 256 KiB stack thread");
        let top = handle.join().expect("no stack overflow on 256 KiB thread");
        assert!(!top.is_empty());
    }

    #[test]
    fn nano_pairs_spell_a_marked_word_and_never_volunteer_it() {
        use crate::nano::marked_tests::{lexicon_marking, typed};
        use crate::Session;
        let mut s = Session::new_shuangpin(lexicon_marking(&[("shi4shi2", "試食", "试食")], true), ShuangpinPreset::MeowpuutPaw)
            .expect("Pinyin lexicon");
        s.set_simplified(false);
        assert!(typed(&mut s, "uiui").iter().any(|c| c == "試食"));
        for keys in ["uiu", "uu", "uiuiyi"] {
            assert!(!typed(&mut s, keys).iter().any(|c| c.contains("試食")), "{keys}");
        }
        // Every character of a lone syllable is listed.
        assert!(typed(&mut s, "ui").iter().any(|c| c == "獅"));
    }
}
