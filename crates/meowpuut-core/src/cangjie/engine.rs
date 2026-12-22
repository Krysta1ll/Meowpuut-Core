#![forbid(unsafe_code)]
//! Preallocated Cangjie & Sucheng query/session engine.
//!
//! Performs zero heap allocations in the hot lookup loop once initialized,
//! supports `ShapeMode::Cangjie` (including `z` middle/trailing wildcards),
//! `ShapeMode::Sucheng` (`TraditionalFixed` and `SmartContext`), and
//! Traditional/Simplified output (`hans: bool`) with zero `spatial.rs` QWERTY
//! fuzzy substitution.
//!
//! # Examples
//!
//! ```
//! use std::sync::Arc;
//! use meowpuut_core::cangjie::{
//!     CangjieEngine, CangjieTable, ShapeMode, SuchengRankMode,
//! };
//!
//! let tsv = concat!(
//!     "MEOWPUUT-CANGJIE-1\n",
//!     "a\t日\t日\t7891\n",
//!     "ab\t明\t明\t6981\n",
//!     "amg\t旺\t旺\t4500\n",
//!     "aqmb\t晴\t晴\t4775\n",
//! );
//! let table = Arc::new(CangjieTable::from_tsv(tsv).expect("valid tsv"));
//! let mut engine = CangjieEngine::new(table, ShapeMode::Cangjie);
//! assert!(engine.key(i32::from(b'a')));
//! assert_eq!(engine.preedit(), "日");
//! assert_eq!(engine.candidate(0), "日");
//! assert!(engine.key(i32::from(b'z')));
//! assert_eq!(engine.preedit(), "日重");
//! assert!(engine.candidate_count() >= 3);
//! ```

use std::cmp::Reverse;
use std::sync::Arc;

use crate::cangjie::{
    format_radical_preedit, CangjieTable, ShapeMode, SuchengRankMode, MAX_CANGJIE_KEYS,
    MAX_SUCHENG_KEYS,
};
use crate::lexicon::Lexicon;
use crate::reading::{CANDIDATE_LIMIT, PAGE_SIZE};
use crate::{CandidateInfo, CandidateKind, CandidateScoreKind};

const SMART_CONTEXT_WINDOW: usize = 64;

/// A single character candidate produced by [`CangjieEngine`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CangjieCandidate {
    utf8: [u8; 4],
    utf8_len: u8,
    pub text: char,
    pub entry_index: u32,
    pub weight: u16,
    pub score: f64,
    pub is_exact: bool,
    pub context_boosted: bool,
}

impl CangjieCandidate {
    fn new(text: char, entry_index: u32, weight: u16, score: f64, is_exact: bool) -> Self {
        let mut utf8 = [0u8; 4];
        let utf8_len = text.encode_utf8(&mut utf8).len() as u8;
        Self {
            utf8,
            utf8_len,
            text,
            entry_index,
            weight,
            score,
            is_exact,
            context_boosted: false,
        }
    }

    /// Candidate text as a UTF-8 string slice.
    #[inline]
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.utf8[..usize::from(self.utf8_len)]).unwrap_or("")
    }
}

/// Stateful Cangjie & Sucheng decoding session with preallocated scratch buffers.
#[derive(Debug, Clone)]
pub struct CangjieEngine {
    table: Arc<CangjieTable>,
    lexicon: Option<Arc<Lexicon>>,
    mode: ShapeMode,
    hans: bool,
    input: String,
    preedit: String,
    committed: String,
    segment_context: String,
    page: usize,
    candidates: Vec<CangjieCandidate>,
    scratch_indices: Vec<u32>,
    scratch_reorder: Vec<CangjieCandidate>,
    scratch_trad_ctx: String,
    scratch_trad_cand: String,
    scratch_ctx_scores: [f64; SMART_CONTEXT_WINDOW],
    scratch_assoc_scores: [u32; SMART_CONTEXT_WINDOW],
}

/// Wildcard matcher for 1..=5 key Cangjie codes.
///
/// A middle `'z'` requires at least one matching letter (`1..=`); a trailing `'z'`
/// matches zero or more remaining letters (`a*`).
fn wildcard_matches(pattern: &[u8], code: &[u8]) -> bool {
    if pattern.is_empty() {
        return code.is_empty();
    }
    if pattern[0] == b'z' {
        if pattern.len() == 1 {
            return true;
        }
        for take in 1..=code.len() {
            if wildcard_matches(&pattern[1..], &code[take..]) {
                return true;
            }
        }
        return false;
    }
    !code.is_empty() && pattern[0] == code[0] && wildcard_matches(&pattern[1..], &code[1..])
}

/// Returns the byte start offsets of up to the last 4 UTF-8 characters in `text`.
fn tail_char_starts(text: &str) -> ([usize; 4], usize) {
    let bytes = text.as_bytes();
    let mut starts = [0usize; 4];
    let mut count = 0usize;
    let mut idx = bytes.len();
    while idx > 0 && count < 4 {
        idx -= 1;
        if (bytes[idx] & 0xC0) != 0x80 {
            starts[count] = idx;
            count += 1;
        }
    }
    (starts, count)
}

impl CangjieEngine {
    /// Creates a new engine backed by `table` in `mode` with preallocated buffers.
    pub fn new(table: Arc<CangjieTable>, mode: ShapeMode) -> Self {
        Self {
            table,
            lexicon: None,
            mode,
            hans: false,
            input: String::with_capacity(16),
            preedit: String::with_capacity(32),
            committed: String::with_capacity(64),
            segment_context: String::with_capacity(64),
            page: 0,
            candidates: Vec::with_capacity(CANDIDATE_LIMIT),
            scratch_indices: Vec::with_capacity(2048),
            scratch_reorder: Vec::with_capacity(SMART_CONTEXT_WINDOW),
            scratch_trad_ctx: String::with_capacity(64),
            scratch_trad_cand: String::with_capacity(16),
            scratch_ctx_scores: [0.0; SMART_CONTEXT_WINDOW],
            scratch_assoc_scores: [0; SMART_CONTEXT_WINDOW],
        }
    }

    /// Attaches or clears a `Lexicon` used by [`SuchengRankMode::SmartContext`].
    pub fn set_lexicon(&mut self, lexicon: Option<Arc<Lexicon>>) {
        self.lexicon = lexicon;
        if !self.input.is_empty() {
            self.refresh();
        }
    }

    /// Switches between [`ShapeMode::Cangjie`] and [`ShapeMode::Sucheng`].
    pub fn set_mode(&mut self, mode: ShapeMode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.reset();
    }

    /// Returns the active shape mode.
    #[inline]
    pub fn mode(&self) -> ShapeMode {
        self.mode
    }

    /// Switches Traditional (`false`) vs Simplified (`true`) candidate output.
    pub fn set_simplified(&mut self, hans: bool) {
        if self.hans == hans {
            return;
        }
        self.hans = hans;
        if !self.input.is_empty() {
            self.refresh();
        }
    }

    /// Whether Simplified output is enabled.
    #[inline]
    pub fn is_simplified(&self) -> bool {
        self.hans
    }

    /// Sets preceding committed text used by [`SuchengRankMode::SmartContext`].
    pub fn set_segment_context(&mut self, context: &str) {
        self.segment_context.clear();
        if context.len() <= 64 {
            self.segment_context.push_str(context);
        } else {
            // Keep up to the last 4 UTF-8 characters when caller passes longer text.
            let (starts, count) = tail_char_starts(context);
            if count > 0 {
                self.segment_context.push_str(&context[starts[count - 1]..]);
            }
        }
        if !self.input.is_empty() {
            self.refresh();
        }
    }

    /// Current preceding context string.
    #[inline]
    pub fn segment_context(&self) -> &str {
        &self.segment_context
    }

    /// Combined capacity signature of preallocated buffers for zero-allocation checks.
    pub fn capacity_signature(&self) -> usize {
        self.input.capacity()
            + self.preedit.capacity()
            + self.committed.capacity()
            + self.segment_context.capacity()
            + self.candidates.capacity()
            + self.scratch_indices.capacity()
            + self.scratch_reorder.capacity()
            + self.scratch_trad_ctx.capacity()
            + self.scratch_trad_cand.capacity()
    }

    /// Current raw ASCII keystroke sequence.
    #[inline]
    pub fn input(&self) -> &str {
        &self.input
    }

    /// Current radical preedit (e.g. `"日月"`).
    #[inline]
    pub fn preedit(&self) -> &str {
        &self.preedit
    }

    /// Most recently committed text.
    #[inline]
    pub fn committed(&self) -> &str {
        &self.committed
    }

    /// Clears `committed`.
    #[inline]
    pub fn clear_commit(&mut self) {
        self.committed.clear();
    }

    /// Resets active composition state (keeps `committed` and `segment_context`).
    #[inline]
    pub fn reset(&mut self) {
        self.input.clear();
        self.preedit.clear();
        self.candidates.clear();
        self.page = 0;
    }

    /// Clears composition state, `committed`, and `segment_context`.
    #[inline]
    pub fn clear(&mut self) {
        self.reset();
        self.committed.clear();
        self.segment_context.clear();
    }

    /// Current 0-based page index.
    #[inline]
    pub fn page(&self) -> usize {
        self.page
    }

    /// Number of generated candidates.
    #[inline]
    pub fn candidate_count(&self) -> usize {
        self.candidates.len()
    }

    /// Returns the candidate at `index` or `""` if out of bounds.
    #[inline]
    pub fn candidate(&self, index: usize) -> &str {
        self.candidates.get(index).map_or("", CangjieCandidate::as_str)
    }

    /// Returns full candidate metadata at `index`, if present.
    #[inline]
    pub fn candidate_detail(&self, index: usize) -> Option<&CangjieCandidate> {
        self.candidates.get(index)
    }

    /// Returns [`CandidateInfo`] metadata matching `Session::candidate_info`.
    #[inline]
    pub fn candidate_info(&self, index: usize) -> Option<CandidateInfo> {
        let cand = self.candidates.get(index)?;
        let consumed = self.input.len() as u64;
        Some(CandidateInfo {
            kind: if cand.is_exact {
                CandidateKind::Exact as u32
            } else {
                CandidateKind::Partial as u32
            },
            score_kind: CandidateScoreKind::Lexicon as u32,
            consumed_bytes: consumed,
            remaining_offset_bytes: consumed,
            score: cand.score,
        })
    }

    /// Directly evaluates a complete query string under the current mode.
    ///
    /// Returns the number of candidates generated (`0` if `query` is empty or invalid).
    pub fn lookup(&mut self, query: &str) -> usize {
        self.reset();
        if !self.is_valid_query(query.as_bytes()) {
            return 0;
        }
        for b in query.bytes() {
            self.input.push(char::from(b.to_ascii_lowercase()));
        }
        self.refresh();
        self.candidates.len()
    }

    fn is_valid_query(&self, bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return false;
        }
        match self.mode {
            ShapeMode::Cangjie => {
                if bytes.len() > MAX_CANGJIE_KEYS {
                    return false;
                }
                let first = bytes[0].to_ascii_lowercase();
                if !(b'a'..=b'y').contains(&first) {
                    return false;
                }
                bytes[1..]
                    .iter()
                    .all(|&b| b.to_ascii_lowercase().is_ascii_lowercase())
            }
            ShapeMode::Sucheng(_) => {
                if bytes.len() > MAX_SUCHENG_KEYS {
                    return false;
                }
                bytes
                    .iter()
                    .all(|&b| (b'a'..=b'y').contains(&b.to_ascii_lowercase()))
            }
        }
    }

    /// Processes a single key event (ASCII `32..=126` or X11 keys `0xff08`, `0xff0d`, `0xff1b`, `0xff55`, `0xff56`).
    pub fn key(&mut self, key: i32) -> bool {
        if key == 0xff55 || key == 0xff56 {
            if self.input.is_empty() {
                return false;
            }
            if key == 0xff55 && self.page > 0 {
                self.page -= 1;
            }
            if key == 0xff56 && (self.page + 1) * PAGE_SIZE < self.candidates.len() {
                self.page += 1;
            }
            return true;
        }
        if key == 0xff1b && !self.input.is_empty() {
            self.clear();
            return true;
        }
        if key == 0xff08 && !self.input.is_empty() {
            self.input.pop();
            self.refresh();
            return true;
        }
        if key == 0xff0d && !self.input.is_empty() {
            self.commit();
            return true;
        }
        if !(32..=126).contains(&key) {
            return false;
        }
        let ch = (key as u8).to_ascii_lowercase();
        if ch == b' ' && !self.input.is_empty() {
            if self.candidates.is_empty() {
                return false;
            }
            self.commit();
            return true;
        }
        let accepted = match self.mode {
            ShapeMode::Cangjie => {
                if self.input.len() >= MAX_CANGJIE_KEYS {
                    false
                } else if self.input.is_empty() {
                    (b'a'..=b'y').contains(&ch)
                } else {
                    ch.is_ascii_lowercase()
                }
            }
            ShapeMode::Sucheng(_) => {
                self.input.len() < MAX_SUCHENG_KEYS && (b'a'..=b'y').contains(&ch)
            }
        };
        if !accepted {
            return false;
        }
        self.input.push(char::from(ch));
        self.refresh();
        true
    }

    /// Commits the first candidate on the current page (or literal input if empty).
    pub fn commit(&mut self) {
        let idx = self.page * PAGE_SIZE;
        if idx < self.candidates.len() {
            let _ = self.choose(idx);
            return;
        }
        self.committed.clear();
        self.committed.push_str(&self.input);
        self.reset();
    }

    /// Selects candidate `index`, sets `committed`, appends to `segment_context`, and resets input.
    pub fn choose(&mut self, index: usize) -> bool {
        let Some(cand) = self.candidates.get(index).copied() else {
            return false;
        };
        self.committed.clear();
        self.committed.push(cand.text);
        self.push_segment_context_char(cand.text);
        self.reset();
        true
    }

    fn push_segment_context_char(&mut self, ch: char) {
        if self.segment_context.len() + ch.len_utf8() > 64 {
            let (starts, count) = tail_char_starts(&self.segment_context);
            if count >= 3 {
                let keep_from = starts[2];
                self.segment_context.drain(..keep_from);
            } else {
                self.segment_context.clear();
            }
        }
        self.segment_context.push(ch);
    }

    fn push_candidate_unique(&mut self, entry_idx: usize, is_exact: bool) {
        if self.candidates.len() >= CANDIDATE_LIMIT {
            return;
        }
        let ch = self.table.entry_char(entry_idx, self.hans);
        if self.candidates.iter().any(|c| c.text == ch) {
            return;
        }
        let mut utf8 = [0u8; 4];
        let ch_str = ch.encode_utf8(&mut utf8);
        if meowpuut_flags::contains_flag(ch_str) {
            return;
        }
        if !is_exact {
            if let Some(lex) = self.lexicon.as_ref() {
                if lex.is_no_suggest_text(ch_str) {
                    return;
                }
            }
        }
        let weight = self.table.entry_weight_for(entry_idx, self.hans);
        self.candidates.push(CangjieCandidate::new(
            ch,
            entry_idx as u32,
            weight,
            f64::from(weight),
            is_exact,
        ));
    }

    fn sort_scratch_indices_by_weight(&mut self) {
        let len = self.scratch_indices.len();
        if len <= 1 {
            return;
        }
        let table = &self.table;
        let hans = self.hans;
        let keep = (CANDIDATE_LIMIT * 2).min(len);
        if keep < len {
            self.scratch_indices.select_nth_unstable_by_key(keep - 1, |&idx| {
                let i = idx as usize;
                (Reverse(table.entry_weight_for(i, hans)), table.entry_char(i, hans), i)
            });
            self.scratch_indices.truncate(keep);
        }
        self.scratch_indices.sort_unstable_by_key(|&idx| {
            let i = idx as usize;
            (Reverse(table.entry_weight_for(i, hans)), table.entry_char(i, hans), i)
        });
    }

    fn refresh(&mut self) {
        format_radical_preedit(&self.input, &mut self.preedit);
        self.candidates.clear();
        self.page = 0;
        if self.input.is_empty() {
            return;
        }

        match self.mode {
            ShapeMode::Cangjie => self.refresh_cangjie(),
            ShapeMode::Sucheng(rank_mode) => self.refresh_sucheng(rank_mode),
        }
    }

    fn refresh_cangjie(&mut self) {
        let mut input_buf = [0u8; MAX_CANGJIE_KEYS];
        let input_len = self.input.len().min(MAX_CANGJIE_KEYS);
        input_buf[..input_len].copy_from_slice(&self.input.as_bytes()[..input_len]);
        let bytes = &input_buf[..input_len];
        if bytes.contains(&b'z') {
            let (lo, hi) = self.table.first_key_range(bytes[0]);
            self.scratch_indices.clear();
            let mut code_buf = [0u8; 5];
            for idx in lo..hi {
                let len = self.table.entry_code_bytes(idx, &mut code_buf);
                if len > 0 && wildcard_matches(bytes, &code_buf[..len]) {
                    self.scratch_indices.push(idx as u32);
                }
            }
            self.sort_scratch_indices_by_weight();
            for i in 0..self.scratch_indices.len() {
                if self.candidates.len() >= CANDIDATE_LIMIT {
                    break;
                }
                let entry_idx = self.scratch_indices[i] as usize;
                let exact = self.table.entry_code_bytes(entry_idx, &mut code_buf) == bytes.len();
                self.push_candidate_unique(entry_idx, exact);
            }
            return;
        }

        // Exact matches first (sorted by script weight DESC, char ASC).
        let (ex_lo, ex_hi) = self.table.exact_range(bytes);
        if self.hans && ex_hi.saturating_sub(ex_lo) > 1 {
            self.scratch_indices.clear();
            for idx in ex_lo..ex_hi {
                self.scratch_indices.push(idx as u32);
            }
            self.sort_scratch_indices_by_weight();
            for i in 0..self.scratch_indices.len() {
                if self.candidates.len() >= CANDIDATE_LIMIT {
                    return;
                }
                let entry_idx = self.scratch_indices[i] as usize;
                self.push_candidate_unique(entry_idx, true);
            }
        } else {
            for idx in ex_lo..ex_hi {
                if self.candidates.len() >= CANDIDATE_LIMIT {
                    return;
                }
                self.push_candidate_unique(idx, true);
            }
        }

        // Followed by prefix completions (longer codes up to 5 keys, weight DESC, codepoint ASC).
        if bytes.len() < MAX_CANGJIE_KEYS {
            let (px_lo, px_hi) = self.table.prefix_range(bytes);
            self.scratch_indices.clear();
            for idx in px_lo..ex_lo {
                self.scratch_indices.push(idx as u32);
            }
            for idx in ex_hi..px_hi {
                self.scratch_indices.push(idx as u32);
            }
            self.sort_scratch_indices_by_weight();
            for i in 0..self.scratch_indices.len() {
                if self.candidates.len() >= CANDIDATE_LIMIT {
                    break;
                }
                let entry_idx = self.scratch_indices[i] as usize;
                self.push_candidate_unique(entry_idx, false);
            }
        }
    }

    fn refresh_sucheng(&mut self, rank_mode: SuchengRankMode) {
        let mut input_buf = [0u8; MAX_SUCHENG_KEYS];
        let input_len = self.input.len().min(MAX_SUCHENG_KEYS);
        input_buf[..input_len].copy_from_slice(&self.input.as_bytes()[..input_len]);
        let bytes = &input_buf[..input_len];
        if bytes.len() == 1 {
            if let Some((ex_lo, ex_hi)) = self.table.sucheng_bucket_range(bytes[0], None) {
                if self.hans && ex_hi.saturating_sub(ex_lo) > 1 {
                    self.scratch_indices.clear();
                    for pos in ex_lo..ex_hi {
                        self.scratch_indices
                            .push(self.table.sucheng_entry_at(pos) as u32);
                    }
                    self.sort_scratch_indices_by_weight();
                    for i in 0..self.scratch_indices.len() {
                        if self.candidates.len() >= CANDIDATE_LIMIT {
                            return;
                        }
                        let entry_idx = self.scratch_indices[i] as usize;
                        self.push_candidate_unique(entry_idx, true);
                    }
                } else {
                    for pos in ex_lo..ex_hi {
                        if self.candidates.len() >= CANDIDATE_LIMIT {
                            return;
                        }
                        let entry_idx = self.table.sucheng_entry_at(pos);
                        self.push_candidate_unique(entry_idx, true);
                    }
                }
            }
            let (lo, hi) = self.table.first_key_range(bytes[0]);
            self.scratch_indices.clear();
            let mut code_buf = [0u8; 5];
            for idx in lo..hi {
                if self.table.entry_code_bytes(idx, &mut code_buf) >= 2 {
                    self.scratch_indices.push(idx as u32);
                }
            }
            self.sort_scratch_indices_by_weight();
            for i in 0..self.scratch_indices.len() {
                if self.candidates.len() >= CANDIDATE_LIMIT {
                    break;
                }
                let entry_idx = self.scratch_indices[i] as usize;
                self.push_candidate_unique(entry_idx, false);
            }
            return;
        }

        if let Some((lo, hi)) = self.table.sucheng_bucket_range(bytes[0], Some(bytes[1])) {
            let mut code_buf = [0u8; 5];
            if self.hans {
                self.scratch_indices.clear();
                for pos in lo..hi {
                    self.scratch_indices
                        .push(self.table.sucheng_entry_at(pos) as u32);
                }
                self.sort_scratch_indices_by_weight();
                for i in 0..self.scratch_indices.len() {
                    if self.candidates.len() >= CANDIDATE_LIMIT {
                        break;
                    }
                    let entry_idx = self.scratch_indices[i] as usize;
                    let exact = self.table.entry_code_bytes(entry_idx, &mut code_buf) == 2;
                    self.push_candidate_unique(entry_idx, exact);
                }
            } else {
                for pos in lo..hi {
                    if self.candidates.len() >= CANDIDATE_LIMIT {
                        break;
                    }
                    let entry_idx = self.table.sucheng_entry_at(pos);
                    let exact = self.table.entry_code_bytes(entry_idx, &mut code_buf) == 2;
                    self.push_candidate_unique(entry_idx, exact);
                }
            }
        }

        if rank_mode == SuchengRankMode::SmartContext && self.candidates.len() > 1 {
            self.apply_smart_context();
        }
    }

    fn apply_smart_context(&mut self) {
        let Some(lexicon) = self.lexicon.as_ref() else {
            return;
        };
        let limit = self.candidates.len().min(SMART_CONTEXT_WINDOW);
        self.scratch_ctx_scores[..limit].fill(0.0);
        self.scratch_assoc_scores[..limit].fill(0);

        // Unified MeowNano neural context reranker for SuchengSmart (replaces legacy assoc + pairs). Without text
        // before the input it ranks the characters by how often they begin a sentence (我 before 的, 今 before 們).
        if let Some(nano) = lexicon.nano() {
            let model = &nano.model;
            let d = model.d;
            let v = model.v;
            let ld = model.l * d;
            let bos = if self.hans { model.bos_s } else { model.bos_t };
            let mut eng_ws = meowpuut_nano_kernels::EngineWorkspace::default();
            let mut st = vec![0.0f32; ld];
            let mut ov = vec![0.0f32; d];
            model.step_batch(&[bos], &mut st, &mut ov, &mut eng_ws, None);
            let ctx_chars: Vec<char> = self.segment_context.chars().collect();
            let cstart = ctx_chars.len().saturating_sub(8);
            for &ch in &ctx_chars[cstart..] {
                model.step_batch(&[model.char_id(ch)], &mut st, &mut ov, &mut eng_ws, None);
            }
            let mut logits = vec![0.0f32; v];
            let mut lse = [0.0f32; 1];
            model.head_lse_batch(&ov, 1, &mut logits, &mut lse, &mut eng_ws, None);
            let tail_ctx: String = ctx_chars[ctx_chars.len().saturating_sub(4)..].iter().collect();
            for i in 0..limit {
                let ch = self.candidates[i].text;
                let mut comb = tail_ctx.clone();
                comb.push(ch);
                if nano.tables.no_suggest.mentions_no_suggest(&comb) {
                    continue;
                }
                if let Some(&cid) = model.char2id.get(&ch) {
                    let lp = logits[cid] - lse[0];
                    if lp > -8.5 {
                        self.scratch_ctx_scores[i] = f64::from(lp + 8.5) * 40.0;
                    }
                }
            }
            let mut best1: Option<usize> = None;
            for i in 0..limit {
                if self.scratch_ctx_scores[i] > 0.0
                    && best1.is_none_or(|b| self.scratch_ctx_scores[i] > self.scratch_ctx_scores[b])
                {
                    best1 = Some(i);
                }
            }
            let mut best2: Option<usize> = None;
            for i in 0..limit {
                if Some(i) != best1
                    && self.scratch_ctx_scores[i] > 0.0
                    && best2.is_none_or(|b| self.scratch_ctx_scores[i] > self.scratch_ctx_scores[b])
                {
                    best2 = Some(i);
                }
            }
            if let Some(b1) = best1 {
                if b1 > 0 {
                    let item = self.candidates.remove(b1);
                    self.candidates.insert(0, item);
                    if let Some(ref mut b2) = best2 {
                        if *b2 < b1 {
                            *b2 += 1;
                        }
                    }
                }
                if let Some(b2) = best2 {
                    if b2 > 1 {
                        let item = self.candidates.remove(b2);
                        self.candidates.insert(1, item);
                    }
                }
            }
            return;
        }

        let (starts, count) = tail_char_starts(&self.segment_context);
        if count == 0 {
            return;
        }

        // 1. Cross-word association scores (`mimo_assoc.bin`), weighting longer suffixes.
        if let Some(assoc) = lexicon.assoc() {
            for (offset_idx, &start) in starts[..count].iter().enumerate() {
                let k = offset_idx + 1;
                let len_bonus = (k as u32 - 1) * 4000;
                let suffix = &self.segment_context[start..];
                assoc.visit(self.hans, suffix.as_bytes(), |assoc_text, score| {
                    if let Some(first_ch) = assoc_text.chars().next() {
                        let weighted = u32::from(score) + len_bonus;
                        for i in 0..limit {
                            if self.candidates[i].text == first_ch {
                                self.scratch_assoc_scores[i] =
                                    self.scratch_assoc_scores[i].max(weighted);
                            }
                        }
                    }
                });
            }
        }

        // 2. Word-pair bigram lookup (`mimo_pairs.bin`) for last context character.
        let left_word_id = if lexicon.pairs().is_some() && !lexicon.index.word_ids.ids.is_empty() {
            let last_ch = &self.segment_context[starts[0]..];
            lexicon
                .index
                .simplified
                .get(last_ch)
                .or_else(|| lexicon.index.traditional.get(last_ch))
                .map(|row| lexicon.index.word_ids.ids.get(row))
        } else {
            None
        };

        // 3. Context join bonus (`# context` table) + combined contextual signal.
        lexicon.traditionalize_into(&self.segment_context, true, &mut self.scratch_trad_ctx);
        let ctx_for_join = if self.scratch_trad_ctx.is_empty() {
            self.segment_context.as_str()
        } else {
            self.scratch_trad_ctx.as_str()
        };

        for i in 0..limit {
            let cand_str = self.candidates[i].as_str();
            if lexicon.completes_no_suggest(&self.segment_context, cand_str) {
                continue;
            }
            let mut ctx_score = 0.0f64;
            lexicon.traditionalize_into(cand_str, false, &mut self.scratch_trad_cand);
            let right_trad = if self.scratch_trad_cand.is_empty() {
                cand_str
            } else {
                self.scratch_trad_cand.as_str()
            };
            let jb = lexicon.join_bonus(ctx_for_join, right_trad, false);
            if jb > 0.0 {
                ctx_score += jb * 200.0;
            }
            if self.scratch_assoc_scores[i] > 0 {
                ctx_score += f64::from(self.scratch_assoc_scores[i]) * 0.1;
            }
            if let (Some(pairs), Some(lid)) = (lexicon.pairs(), left_word_id) {
                if let Some(r_row) = lexicon
                    .index
                    .simplified
                    .get(cand_str)
                    .or_else(|| lexicon.index.traditional.get(cand_str))
                {
                    let rid = lexicon.index.word_ids.ids.get(r_row);
                    let pair_score = pairs.score(lid, rid);
                    if pair_score > 0 {
                        ctx_score += f64::from(pair_score) * (180.0 / crate::pairs::STEP);
                    }
                }
            }
            self.scratch_ctx_scores[i] = ctx_score;
        }

        // Promote up to the top 2 contextually coherent candidates while preserving
        // deterministic TraditionalFixed fallback order for all remaining candidates.
        let mut best1: Option<usize> = None;
        for i in 0..limit {
            if self.scratch_ctx_scores[i] > 0.0
                && best1.is_none_or(|b| self.scratch_ctx_scores[i] > self.scratch_ctx_scores[b])
            {
                best1 = Some(i);
            }
        }
        let Some(first_boost) = best1 else {
            return;
        };
        let mut best2: Option<usize> = None;
        for i in 0..limit {
            if i != first_boost
                && self.scratch_ctx_scores[i] > 0.0
                && best2.is_none_or(|b| self.scratch_ctx_scores[i] > self.scratch_ctx_scores[b])
            {
                best2 = Some(i);
            }
        }

        self.scratch_reorder.clear();
        let mut c1 = self.candidates[first_boost];
        c1.context_boosted = true;
        c1.score += self.scratch_ctx_scores[first_boost];
        self.scratch_reorder.push(c1);

        if let Some(second_boost) = best2 {
            let mut c2 = self.candidates[second_boost];
            c2.context_boosted = true;
            c2.score += self.scratch_ctx_scores[second_boost];
            self.scratch_reorder.push(c2);
        }

        for i in 0..limit {
            if i != first_boost && Some(i) != best2 {
                self.scratch_reorder.push(self.candidates[i]);
            }
        }
        self.candidates[..limit].copy_from_slice(&self.scratch_reorder);
    }
}
