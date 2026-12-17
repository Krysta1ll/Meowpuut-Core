#![forbid(unsafe_code)]
//! Stateful input session (`Session`) managing preallocated SoA candidate pools,
//! segment context ranking, nine-key syllable enumeration, and mixed Pinyin/Romaji queries.
//!
//! # Examples
//!
//! ```
//! use std::sync::Arc;
//! use meowpuut_core::{Lexicon, Session};
//!
//! let tsv = concat!(
//!     "MEOWPUUT-PINYIN-1\n",
//!     "hao\thao3\t好\t好\t4800\n",
//!     "ni\tni3\t你\t你\t5000\n",
//!     "nihao\tni3hao3\t你好\t你好\t5400\n",
//!     "# context\n",
//!     "你好\t600\n",
//! );
//! let lex = Arc::new(Lexicon::load(tsv).unwrap());
//! let mut session = Session::new(lex);
//! for b in b"nihao" {
//!     assert!(session.key(i32::from(*b)));
//! }
//! assert_eq!(session.preedit(), "nihao");
//! assert_eq!(session.candidate(0), "你好");
//! session.commit();
//! assert_eq!(session.committed(), "你好");
//! session.clear_commit();
//! assert_eq!(session.committed(), "");
//! ```

use std::sync::Arc;

use crate::decoder::last_word_id;
use crate::lexicon::Lexicon;
use crate::mixed::{mixed_pinyin_into, mixed_pinyin_prefix_into};
use crate::nine_key::syllables::leading_syllables_into;
use crate::nine_key::{NineKeyState, SEPARATOR as NINE_KEY_SEPARATOR};
use crate::pairs::START;
use crate::reading::{strict_han_count, zhuyin_text_into, CANDIDATE_LIMIT, MAX_INPUT, PAGE_SIZE};
use crate::soa::{CandidatePoolSoA, JapaneseTableSoA};
use crate::workspace::{DecodeOutputSoA, DecoderScratchSoA};
use crate::CandidateInfo;

/// Stateful decoding session with preallocated SoA buffers.
#[derive(Debug, Clone)]
pub struct Session {
    pub(crate) lexicon: Arc<Lexicon>,
    pub(crate) nine_key: Option<NineKeyState>,
    pub(crate) nano_nine_key: bool,
    pub(crate) nano_scratch: crate::nano::NanoScratch,
    pub(crate) input: String,
    pub(crate) preedit: String,
    pub(crate) committed: String,
    pub(crate) mixed_pinyin_buf: String,
    pub(crate) segment_context: String,
    pub(crate) tmp_text: String,
    pub(crate) tmp_remaining: String,
    pub(crate) tmp_trad: String,
    pub(crate) tmp_combined: String,
    pub(crate) japanese: JapaneseTableSoA,
    pub(crate) candidates: CandidatePoolSoA,
    pub(crate) ranked_work: DecodeOutputSoA,
    pub(crate) partial_work: DecodeOutputSoA,
    pub(crate) predictive_work: DecodeOutputSoA,
    pub(crate) segments_work: DecodeOutputSoA,
    pub(crate) reorder_buf: DecodeOutputSoA,
    /// Partial candidates for the leading syllables (row.rs).
    pub(crate) row_work: DecodeOutputSoA,
    pub(crate) scratch: DecoderScratchSoA,
    pub(crate) page: usize,
    pub(crate) hans: bool,
    /// Per-`refresh` memo of the complete-only decode: 0 unknown, 1 empty, 2 non-empty.
    pub(crate) complete_memo: u8,
    pub(crate) picked_id: u32,
    pub(crate) picked_context: String,
}

impl Session {
    /// Creates a new `Session` with preallocated SoA buffers so the hot simulation loop
    /// performs zero heap allocations.
    pub fn new(lexicon: Arc<Lexicon>) -> Self {
        Self {
            lexicon,
            nine_key: None,
            nano_nine_key: false,
            nano_scratch: crate::nano::NanoScratch::new(),
            input: String::with_capacity(MAX_INPUT + 8),
            preedit: String::with_capacity(MAX_INPUT * 3 + 8),
            committed: String::with_capacity(MAX_INPUT * 3 + 8),
            mixed_pinyin_buf: String::with_capacity(256),
            segment_context: String::with_capacity(64),
            tmp_text: String::with_capacity(128),
            tmp_remaining: String::with_capacity(MAX_INPUT + 8),
            tmp_trad: String::with_capacity(64),
            tmp_combined: String::with_capacity(128),
            japanese: JapaneseTableSoA::default(),
            candidates: CandidatePoolSoA::with_capacity(CANDIDATE_LIMIT + 32),
            ranked_work: DecodeOutputSoA::with_capacity(CANDIDATE_LIMIT + 32),
            partial_work: DecodeOutputSoA::with_capacity(32),
            predictive_work: DecodeOutputSoA::with_capacity(32),
            segments_work: DecodeOutputSoA::with_capacity(32),
            reorder_buf: DecodeOutputSoA::with_capacity(CANDIDATE_LIMIT + 32),
            row_work: DecodeOutputSoA::with_capacity(CANDIDATE_LIMIT),
            scratch: DecoderScratchSoA::new(),
            page: 0,
            hans: false,
            complete_memo: 0,
            picked_id: START,
            picked_context: String::with_capacity(256),
        }
    }

    /// Creates a session taking the telephone keypad digits 2–9 as Pinyin/Romaji.
    /// Skips allocating 26-key decoder scratch buffers (saving ~1 MiB per nine-key session).
    pub fn new_nine_key(lexicon: Arc<Lexicon>) -> Option<Self> {
        if !lexicon.pinyin {
            return None;
        }
        let is_nano = lexicon.nano().is_some();
        let nine_key = if is_nano { None } else { Some(NineKeyState::new(&lexicon)) };
        Some(Self {
            lexicon,
            nine_key,
            nano_nine_key: is_nano,
            nano_scratch: crate::nano::NanoScratch::new(),
            input: String::with_capacity(MAX_INPUT + 8),
            preedit: String::with_capacity(MAX_INPUT * 3 + 8),
            committed: String::with_capacity(MAX_INPUT * 3 + 8),
            mixed_pinyin_buf: String::new(),
            segment_context: String::with_capacity(64),
            tmp_text: String::with_capacity(128),
            tmp_remaining: String::with_capacity(MAX_INPUT + 8),
            tmp_trad: String::with_capacity(64),
            tmp_combined: String::with_capacity(128),
            japanese: JapaneseTableSoA::default(),
            candidates: CandidatePoolSoA::with_capacity(CANDIDATE_LIMIT + 32),
            ranked_work: DecodeOutputSoA::with_capacity(0),
            partial_work: DecodeOutputSoA::with_capacity(0),
            predictive_work: DecodeOutputSoA::with_capacity(0),
            segments_work: DecodeOutputSoA::with_capacity(0),
            reorder_buf: DecodeOutputSoA::with_capacity(0),
            row_work: DecodeOutputSoA::with_capacity(0),
            scratch: DecoderScratchSoA::empty(),
            page: 0,
            hans: false,
            complete_memo: 0,
            picked_id: START,
            picked_context: String::with_capacity(256),
        })
    }

    #[inline]
    pub(crate) fn is_nine_key(&self) -> bool {
        self.nine_key.is_some() || self.nano_nine_key
    }

    /// Returns a combined capacity signature of internal SoA buffers for zero-allocation testing.
    pub fn capacity_signature(&self) -> usize {
        self.input.capacity()
            + self.preedit.capacity()
            + self.committed.capacity()
            + self.candidates.arena.capacity()
            + self.candidates.score.capacity()
            + self.ranked_work.arena.capacity()
            + self.scratch.capacity_signature()
            + self.nine_key.as_ref().map_or(0, |s| s.scratch.capacity_signature())
    }

    /// Fills `out` with up to 32 valid Pinyin syllables matching the first unlocked nine-key span.
    pub fn nine_key_syllables<'a>(&'a self, out: &mut [&'a str; 32]) -> usize {
        if self.nano_nine_key {
            if let Some(nano) = self.lexicon.nano() {
                return nano.nine_key().leading_syllables(self.input.as_bytes(), out);
            }
        }
        match &self.nine_key {
            Some(state) => leading_syllables_into(&state.index, &self.lexicon, self.input.as_bytes(), out),
            None => 0,
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.input.clear();
        self.preedit.clear();
        self.candidates.clear();
        self.segment_context.clear();
        self.page = 0;
        self.scratch.lattice.left = START;
    }

    #[inline]
    pub fn clear(&mut self) {
        self.reset();
        self.committed.clear();
    }

    #[inline]
    pub fn input(&self) -> &str { &self.input }
    #[inline]
    pub fn preedit(&self) -> &str { &self.preedit }

    /// Writes uncommitted input as user-visible text without heap allocation once warm.
    pub fn input_text_into(&self, out: &mut String) {
        out.clear();
        if self.is_nine_key() {
            out.extend(self.input.bytes().map(|b| char::from(b.to_ascii_lowercase())));
        } else if self.lexicon.pinyin {
            out.push_str(&self.input);
        } else {
            zhuyin_text_into(self.input.as_bytes(), out);
        }
    }

    #[inline]
    pub fn committed(&self) -> &str { &self.committed }
    #[inline]
    pub fn clear_commit(&mut self) { self.committed.clear(); }
    #[inline]
    pub fn page(&self) -> usize { self.page }
    #[inline]
    pub fn candidate_count(&self) -> usize { self.candidates.len() }

    #[inline]
    pub fn candidate(&self, index: usize) -> &str {
        if index < self.candidates.len() { self.candidates.text(index) } else { "" }
    }

    #[inline]
    pub fn candidate_consumed(&self, index: usize) -> usize {
        if index < self.candidates.len() { self.candidates.consumed[index] } else { 0 }
    }

    #[inline]
    pub fn candidate_info(&self, index: usize) -> Option<CandidateInfo> {
        if index >= self.candidates.len() {
            return None;
        }
        let consumed = self.candidates.consumed[index] as u64;
        Some(CandidateInfo {
            kind: self.candidates.kind[index],
            score_kind: self.candidates.score_kind[index],
            consumed_bytes: consumed,
            remaining_offset_bytes: consumed,
            score: self.candidates.score[index],
        })
    }

    #[inline]
    pub fn segment_context(&self) -> &str { &self.segment_context }

    pub fn set_segment_context(&mut self, text: &str) {
        if text.len() <= 64 {
            self.lexicon.traditionalize_into(text, true, &mut self.tmp_trad);
            self.segment_context.clear();
            self.segment_context.push_str(&self.tmp_trad);
        } else {
            self.segment_context.clear();
        }
        let same = !self.segment_context.is_empty() && self.segment_context == self.picked_context;
        self.scratch.lattice.left = if same { self.picked_id } else { START };
        if !self.input.is_empty() {
            self.refresh();
        }
    }

    pub fn set_simplified(&mut self, simplified: bool) {
        if self.hans == simplified {
            return;
        }
        self.hans = simplified;
        self.refresh();
    }

    /// Registers a Japanese romaji/alias entry for mixed Pinyin/Romaji decoding.
    pub fn add_japanese_word(&mut self, reading: &str, text: &str, weight: i32) -> bool {
        if (weight < 4000 && weight != 3500) || self.japanese.len() >= 512 {
            return false;
        }
        if (reading.len() < 3 && !(reading == "au" && weight >= 4000))
            || reading.len() > 20
            || text.is_empty()
            || text.len() > 128
            || !reading.bytes().all(|c| (b'a'..=b'z').contains(&c))
        {
            return false;
        }
        if self.japanese.is_empty() && self.japanese.arena.capacity() == 0 {
            self.japanese = JapaneseTableSoA::with_capacity(128, 2048);
        }
        let is_single_han = strict_han_count(text) == 1;
        if let Some(state) = &mut self.nine_key {
            state.index.add_japanese(reading, self.japanese.len(), weight);
        }
        self.japanese.push(reading, text, weight, is_single_han);
        true
    }

    /// Decodes a mixed Chinese-Pinyin + Japanese-Romaji reading.
    pub fn mixed_pinyin(&mut self, reading: &str, simplified: bool) -> &str {
        if let Some(nano) = self.lexicon.nano() {
            self.mixed_pinyin_buf.clear();
            if self.japanese.is_empty() || reading.is_empty() || !reading.is_ascii() {
                return &self.mixed_pinyin_buf;
            }
            let low = reading.to_ascii_lowercase();
            // Find the longest/heaviest registered Japanese word embedded cleanly between valid Pinyin boundaries.
            let mut best: Option<(usize, usize, usize, i32)> = None;
            for ji in 0..self.japanese.len() {
                let r = self.japanese.reading(ji);
                if r.len() < 3 || r.len() > low.len() {
                    continue;
                }
                let mut search_from = 0usize;
                while let Some(rel) = low[search_from..].find(r) {
                    let s = search_from + rel;
                    let e = s + r.len();
                    let left_ok = s == 0 || !crate::nano::segment::segment_pinyin_strict(&nano.tables, &low[..s], 1).is_empty();
                    let right_ok = e == low.len() || !crate::nano::segment::segment_pinyin_strict(&nano.tables, &low[e..], 1).is_empty();
                    if left_ok && right_ok {
                        let w = self.japanese.weight[ji];
                        if best.is_none_or(|b| (r.len(), w) > (b.2 - b.1, b.3)) {
                            best = Some((ji, s, e, w));
                        }
                    }
                    search_from = s + 1;
                }
            }
            if let Some((ji, s, e, _)) = best {
                if s > 0 {
                    crate::nano::decode_nano_into(
                        &nano.model, &nano.tables, &low[..s], true, simplified, "", true, 8,
                        &mut self.nano_scratch, &mut self.ranked_work,
                    );
                    if !self.ranked_work.is_empty() {
                        self.mixed_pinyin_buf.push_str(self.ranked_work.text(0));
                    }
                }
                self.mixed_pinyin_buf.push_str(self.japanese.text(ji));
                if e < low.len() {
                    crate::nano::decode_nano_into(
                        &nano.model, &nano.tables, &low[e..], true, simplified, "", true, 8,
                        &mut self.nano_scratch, &mut self.ranked_work,
                    );
                    if !self.ranked_work.is_empty() {
                        self.mixed_pinyin_buf.push_str(self.ranked_work.text(0));
                    }
                }
            }
            return &self.mixed_pinyin_buf;
        }
        mixed_pinyin_into(
            &self.lexicon, &self.japanese, reading, simplified, &mut self.scratch, &mut self.mixed_pinyin_buf,
        );
        &self.mixed_pinyin_buf
    }

    /// Decodes a leading mixed Chinese-Pinyin + Japanese-Romaji prefix and returns `(text, consumed)`.
    pub fn mixed_pinyin_prefix(&mut self, reading: &str, simplified: bool) -> (&str, usize) {
        if let Some(nano) = self.lexicon.nano() {
            self.mixed_pinyin_buf.clear();
            if self.japanese.is_empty() || reading.is_empty() || !reading.is_ascii() {
                return (&self.mixed_pinyin_buf, 0);
            }
            let low = reading.to_ascii_lowercase();
            let mut best: Option<(usize, usize, usize, i32)> = None;
            for ji in 0..self.japanese.len() {
                let r = self.japanese.reading(ji);
                if r.len() < 3 || r.len() > low.len() {
                    continue;
                }
                if let Some(s) = low.find(r) {
                    let e = s + r.len();
                    let left_ok = s == 0 || !crate::nano::segment::segment_pinyin_strict(&nano.tables, &low[..s], 1).is_empty();
                    if left_ok {
                        let w = self.japanese.weight[ji];
                        if best.is_none_or(|b| (e, w) > (b.2, b.3)) {
                            best = Some((ji, s, e, w));
                        }
                    }
                }
            }
            if let Some((ji, s, e, _)) = best {
                if s > 0 {
                    crate::nano::decode_nano_into(
                        &nano.model, &nano.tables, &low[..s], true, simplified, "", true, 8,
                        &mut self.nano_scratch, &mut self.ranked_work,
                    );
                    if !self.ranked_work.is_empty() {
                        self.mixed_pinyin_buf.push_str(self.ranked_work.text(0));
                    }
                }
                self.mixed_pinyin_buf.push_str(self.japanese.text(ji));
                return (&self.mixed_pinyin_buf, e);
            }
            return (&self.mixed_pinyin_buf, 0);
        }
        let consumed = mixed_pinyin_prefix_into(
            &self.lexicon, &self.japanese, reading, simplified, &mut self.scratch, &mut self.mixed_pinyin_buf,
        );
        (&self.mixed_pinyin_buf, consumed)
    }

    pub fn commit(&mut self) {
        if !self.candidates.is_empty() {
            let _ = self.choose(self.page * PAGE_SIZE);
            return;
        }
        self.committed.clear();
        self.append_literal_input();
        self.reset();
    }

    pub(crate) fn append_literal_input(&mut self) {
        if self.is_nine_key() {
            self.committed.extend(
                self.input
                    .bytes()
                    .filter(|&key| key != NINE_KEY_SEPARATOR)
                    .map(|b| char::from(b.to_ascii_lowercase())),
            );
        } else {
            self.committed.push_str(&self.input);
        }
    }

    pub fn choose(&mut self, index: usize) -> bool {
        if index >= self.candidates.len() {
            return false;
        }
        self.tmp_text.clear();
        self.tmp_text.push_str(self.candidates.text(index));
        let consumed = self.candidates.consumed[index];
        let reading = &self.input[..consumed];
        let picked = if let Some(state) = &self.nine_key {
            state.index.last_word_id(&self.lexicon, reading.as_bytes(), &self.tmp_text, self.hans)
        } else {
            last_word_id(&self.lexicon, reading, &self.tmp_text, self.hans)
        };
        self.tmp_remaining.clear();
        self.tmp_remaining.push_str(&self.input[consumed..]);
        if self.lexicon.nano().is_some() {
            self.tmp_trad.clear();
            self.tmp_trad.push_str(&self.segment_context);
            self.tmp_trad.push_str(&self.tmp_text);
        } else {
            self.lexicon.traditionalize_into(&self.tmp_text, true, &mut self.tmp_trad);
            self.tmp_combined.clear();
            if !self.tmp_trad.is_empty() {
                self.tmp_combined.push_str(&self.segment_context);
                self.tmp_combined.push_str(&self.tmp_trad);
                self.lexicon.traditionalize_into(&self.tmp_combined, true, &mut self.tmp_trad);
            }
        }
        self.reset();
        self.input.push_str(&self.tmp_remaining);
        if !self.input.is_empty() {
            self.segment_context.push_str(&self.tmp_trad);
            self.picked_id = picked;
            self.picked_context.clear();
            self.picked_context.push_str(&self.segment_context);
            self.scratch.lattice.left = picked;
        }
        self.committed.clear();
        self.committed.push_str(&self.tmp_text);
        self.refresh();
        true
    }
}
