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

use crate::cangjie::{CangjieEngine, CangjieTable, ShapeMode, SuchengRankMode};
use crate::decoder::last_word_id;
use crate::lexicon::Lexicon;
use crate::mixed::{mixed_pinyin_into, mixed_pinyin_prefix_into};
use crate::nine_key::syllables::leading_syllables_into;
use crate::nine_key::{NineKeyState, SEPARATOR as NINE_KEY_SEPARATOR};
use crate::pairs::START;
use crate::reading::{strict_han_count, zhuyin_text_into, CANDIDATE_LIMIT, MAX_INPUT, PAGE_SIZE};
use crate::shuangpin::{ShuangpinKeymap, ShuangpinPreset, ShuangpinState};
use crate::soa::{CandidatePoolSoA, JapaneseTableSoA};
use crate::workspace::{DecodeOutputSoA, DecoderScratchSoA, StepPathsSoA};
use crate::{CandidateInfo, EngineMode};

/// Active decoding engine attached to a [`Session`].
#[derive(Debug, Clone)]
pub(crate) enum ActiveEngine {
    Phonetic26,
    NineKey(Box<NineKeyState>),
    Shuangpin(Box<ShuangpinState>),
    Cangjie(Box<CangjieEngine>),
}

/// Stateful decoding session with preallocated SoA buffers.
#[derive(Debug, Clone)]
pub struct Session {
    pub(crate) lexicon: Arc<Lexicon>,
    pub(crate) engine: ActiveEngine,
    pub(crate) nano_nine_key: bool,
    pub(crate) nano_scratch: crate::nano::NanoScratch,
    pub(crate) learned: crate::nano::LearnedWords,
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
            engine: ActiveEngine::Phonetic26,
            nano_nine_key: false,
            nano_scratch: crate::nano::NanoScratch::new(),
            learned: crate::nano::LearnedWords::default(),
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
        let engine = if is_nano {
            ActiveEngine::Phonetic26
        } else {
            ActiveEngine::NineKey(Box::new(NineKeyState::new(&lexicon)))
        };
        Some(Self {
            lexicon,
            engine,
            nano_nine_key: is_nano,
            nano_scratch: crate::nano::NanoScratch::new(),
            learned: crate::nano::LearnedWords::default(),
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

    /// Creates a clean-room Shuangpin session over a Pinyin `Lexicon` with the given preset.
    /// Returns `None` if `lexicon` is a Zhuyin lexicon.
    pub fn new_shuangpin(lexicon: Arc<Lexicon>, preset: ShuangpinPreset) -> Option<Self> {
        Self::new_shuangpin_with_keymap(lexicon, ShuangpinKeymap::from_preset(preset))
    }

    /// Creates a clean-room Shuangpin session over a Pinyin `Lexicon` with a custom keymap.
    /// Returns `None` if `lexicon` is a Zhuyin lexicon.
    pub fn new_shuangpin_with_keymap(lexicon: Arc<Lexicon>, keymap: ShuangpinKeymap) -> Option<Self> {
        if !lexicon.pinyin {
            return None;
        }
        let state = ShuangpinState::new(Arc::clone(&lexicon), keymap);
        Some(Self {
            lexicon,
            engine: ActiveEngine::Shuangpin(Box::new(state)),
            nano_nine_key: false,
            nano_scratch: crate::nano::NanoScratch::new(),
            learned: crate::nano::LearnedWords::default(),
            input: String::new(),
            preedit: String::new(),
            committed: String::new(),
            mixed_pinyin_buf: String::new(),
            segment_context: String::new(),
            tmp_text: String::new(),
            tmp_remaining: String::new(),
            tmp_trad: String::new(),
            tmp_combined: String::new(),
            japanese: JapaneseTableSoA::default(),
            candidates: CandidatePoolSoA::with_capacity(0),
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
            picked_context: String::new(),
        })
    }

    /// Creates a clean-room Cangjie or Sucheng session backed by `table` and optional `lexicon`.
    pub fn new_cangjie(
        table: Arc<CangjieTable>,
        lexicon: Option<Arc<Lexicon>>,
        mode: ShapeMode,
    ) -> Self {
        let mut engine = CangjieEngine::new(table, mode);
        if let Some(ref lex) = lexicon {
            if !lex.words.is_empty() || lex.is_nano() {
                engine.set_lexicon(Some(Arc::clone(lex)));
            }
        }
        static EMPTY_PINYIN: std::sync::OnceLock<Arc<Lexicon>> = std::sync::OnceLock::new();
        let fallback_lex = lexicon.unwrap_or_else(|| {
            Arc::clone(EMPTY_PINYIN.get_or_init(|| Arc::new(Lexicon::empty_pinyin())))
        });
        Self {
            lexicon: fallback_lex,
            engine: ActiveEngine::Cangjie(Box::new(engine)),
            nano_nine_key: false,
            nano_scratch: crate::nano::NanoScratch::new(),
            learned: crate::nano::LearnedWords::default(),
            input: String::new(),
            preedit: String::new(),
            committed: String::new(),
            mixed_pinyin_buf: String::new(),
            segment_context: String::new(),
            tmp_text: String::new(),
            tmp_remaining: String::new(),
            tmp_trad: String::new(),
            tmp_combined: String::new(),
            japanese: JapaneseTableSoA::default(),
            candidates: CandidatePoolSoA::with_capacity(0),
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
            picked_context: String::new(),
        }
    }

    /// Returns the active [`EngineMode`] of this session.
    #[inline]
    pub fn mode(&self) -> EngineMode {
        if self.nano_nine_key {
            return EngineMode::NineKey;
        }
        match &self.engine {
            ActiveEngine::Phonetic26 => {
                if self.lexicon.pinyin {
                    EngineMode::Pinyin26
                } else {
                    EngineMode::Zhuyin
                }
            }
            ActiveEngine::NineKey(_) => EngineMode::NineKey,
            ActiveEngine::Shuangpin(_) => EngineMode::Shuangpin,
            ActiveEngine::Cangjie(cj) => match cj.mode() {
                ShapeMode::Cangjie => EngineMode::Cangjie,
                ShapeMode::Sucheng(SuchengRankMode::TraditionalFixed) => EngineMode::SuchengFixed,
                ShapeMode::Sucheng(SuchengRankMode::SmartContext) => EngineMode::SuchengSmart,
            },
        }
    }

    fn ensure_common_buffers(&mut self) {
        if self.input.capacity() == 0 {
            self.input.reserve(MAX_INPUT + 8);
        }
        if self.preedit.capacity() == 0 {
            self.preedit.reserve(MAX_INPUT * 3 + 8);
        }
        if self.committed.capacity() == 0 {
            self.committed.reserve(MAX_INPUT * 3 + 8);
        }
        if self.segment_context.capacity() == 0 {
            self.segment_context.reserve(64);
        }
        if self.tmp_text.capacity() == 0 {
            self.tmp_text.reserve(128);
        }
        if self.tmp_remaining.capacity() == 0 {
            self.tmp_remaining.reserve(MAX_INPUT + 8);
        }
        if self.tmp_trad.capacity() == 0 {
            self.tmp_trad.reserve(64);
        }
        if self.tmp_combined.capacity() == 0 {
            self.tmp_combined.reserve(128);
        }
        if self.picked_context.capacity() == 0 {
            self.picked_context.reserve(256);
        }
        if self.candidates.arena.capacity() == 0 {
            self.candidates = CandidatePoolSoA::with_capacity(CANDIDATE_LIMIT + 32);
        }
    }

    pub(crate) fn ensure_phonetic26_buffers(&mut self) {
        self.ensure_common_buffers();
        if self.mixed_pinyin_buf.capacity() == 0 {
            self.mixed_pinyin_buf.reserve(256);
        }
        self.scratch.lattice.ensure_allocated();
        if self.scratch.step_paths.score.capacity() == 0 {
            self.scratch.step_paths = StepPathsSoA::new();
        }
        if self.scratch.decoded.arena.capacity() == 0 {
            self.scratch.decoded = DecodeOutputSoA::with_capacity(CANDIDATE_LIMIT + 32);
        }
        if self.scratch.aux_decoded.arena.capacity() == 0 {
            self.scratch.aux_decoded = DecodeOutputSoA::with_capacity(CANDIDATE_LIMIT + 32);
        }
        if self.scratch.fallback_out.arena.capacity() == 0 {
            self.scratch.fallback_out = DecodeOutputSoA::with_capacity(32);
        }
        if self.scratch.trad_scratch.capacity() == 0 {
            self.scratch.trad_scratch.reserve(256);
        }
        if self.ranked_work.arena.capacity() == 0 {
            self.ranked_work = DecodeOutputSoA::with_capacity(CANDIDATE_LIMIT + 32);
        }
        if self.partial_work.arena.capacity() == 0 {
            self.partial_work = DecodeOutputSoA::with_capacity(32);
        }
        if self.predictive_work.arena.capacity() == 0 {
            self.predictive_work = DecodeOutputSoA::with_capacity(32);
        }
        if self.segments_work.arena.capacity() == 0 {
            self.segments_work = DecodeOutputSoA::with_capacity(32);
        }
        if self.reorder_buf.arena.capacity() == 0 {
            self.reorder_buf = DecodeOutputSoA::with_capacity(CANDIDATE_LIMIT + 32);
        }
        if self.row_work.arena.capacity() == 0 {
            self.row_work = DecodeOutputSoA::with_capacity(CANDIDATE_LIMIT);
        }
    }

    fn clear_uncommitted_for_switch(&mut self) {
        self.input.clear();
        self.preedit.clear();
        self.candidates.clear();
        self.committed.clear();
        self.segment_context.clear();
        self.page = 0;
        self.complete_memo = 0;
        self.picked_id = START;
        self.picked_context.clear();
        self.scratch.lattice.left = START;
    }

    /// Switches to 26-key Pinyin or Zhuyin mode (`false` if the lexicon has no rows).
    pub fn switch_to_phonetic(&mut self) -> bool {
        if self.lexicon.words.is_empty() && !self.lexicon.is_nano() {
            return false;
        }
        let ctx = self.segment_context().to_owned();
        let hans = self.hans;
        self.clear_uncommitted_for_switch();
        self.ensure_phonetic26_buffers();
        self.nano_nine_key = false;
        self.engine = ActiveEngine::Phonetic26;
        self.hans = hans;
        self.set_segment_context(&ctx);
        true
    }

    /// Switches to nine-key digit mode (`false` if the lexicon is Zhuyin or has no rows).
    pub fn switch_to_nine_key(&mut self) -> bool {
        if !self.lexicon.pinyin || (self.lexicon.words.is_empty() && !self.lexicon.is_nano()) {
            return false;
        }
        let ctx = self.segment_context().to_owned();
        let hans = self.hans;
        self.clear_uncommitted_for_switch();
        self.ensure_common_buffers();
        if self.lexicon.is_nano() {
            self.nano_nine_key = true;
            self.engine = ActiveEngine::Phonetic26;
        } else {
            self.nano_nine_key = false;
            let mut state = NineKeyState::new(&self.lexicon);
            for j in 0..self.japanese.len() {
                state.index.add_japanese(self.japanese.reading(j), j, self.japanese.weight[j]);
            }
            self.engine = ActiveEngine::NineKey(Box::new(state));
        }
        self.hans = hans;
        self.set_segment_context(&ctx);
        true
    }

    /// Switches to clean-room Shuangpin mode (`false` if the lexicon is Zhuyin or has no rows).
    pub fn switch_to_shuangpin(&mut self, keymap: ShuangpinKeymap) -> bool {
        if !self.lexicon.pinyin || (self.lexicon.words.is_empty() && !self.lexicon.is_nano()) {
            return false;
        }
        let ctx = self.segment_context().to_owned();
        let hans = self.hans;
        self.clear_uncommitted_for_switch();
        self.nano_nine_key = false;
        let mut state = ShuangpinState::new(Arc::clone(&self.lexicon), keymap);
        for j in 0..self.japanese.len() {
            state.add_japanese_word(self.japanese.reading(j), self.japanese.text(j), self.japanese.weight[j], self.japanese.single_han[j]);
        }
        state.set_key_plane(self.scratch.plane.clone());
        state.set_hans(hans);
        state.set_segment_context(&ctx);
        self.engine = ActiveEngine::Shuangpin(Box::new(state));
        self.hans = hans;
        true
    }

    /// Switches to clean-room Cangjie or Sucheng mode.
    pub fn switch_to_cangjie(&mut self, table: Arc<CangjieTable>, mode: ShapeMode) {
        let ctx = self.segment_context().to_owned();
        let hans = self.hans;
        self.clear_uncommitted_for_switch();
        self.nano_nine_key = false;
        let mut engine = CangjieEngine::new(table, mode);
        if !self.lexicon.words.is_empty() || self.lexicon.is_nano() {
            engine.set_lexicon(Some(Arc::clone(&self.lexicon)));
        }
        engine.set_simplified(hans);
        engine.set_segment_context(&ctx);
        self.engine = ActiveEngine::Cangjie(Box::new(engine));
        self.hans = hans;
    }

    /// Replaces the active Shuangpin keymap (`true` on Shuangpin sessions, `false` otherwise).
    pub fn set_shuangpin_keymap(&mut self, keymap: ShuangpinKeymap) -> bool {
        let ActiveEngine::Shuangpin(sp) = &mut self.engine else { return false };
        sp.set_keymap(keymap);
        self.page = 0;
        true
    }

    /// Toggles expanded Pinyin preedit in Shuangpin sessions (no-op otherwise).
    pub fn set_shuangpin_expanded_preedit(&mut self, expanded: bool) {
        if let ActiveEngine::Shuangpin(sp) = &mut self.engine {
            sp.set_expanded_preedit(expanded);
        }
    }

    /// Keycap corner hint string for ASCII letter `a..=z` in a Shuangpin session.
    pub fn shuangpin_key_hint(&self, letter: u8) -> &str {
        match &self.engine {
            ActiveEngine::Shuangpin(sp) => sp.keymap().key_hint(letter),
            _ => "",
        }
    }

    /// Switches Cangjie / Sucheng ranking mode on a Cangjie session.
    pub fn set_cangjie_mode(&mut self, mode: ShapeMode) -> bool {
        let ActiveEngine::Cangjie(cj) = &mut self.engine else { return false };
        cj.set_mode(mode);
        true
    }

    /// Returns the shared lexicon handle backing this session.
    #[inline]
    pub fn lexicon(&self) -> &Arc<Lexicon> {
        &self.lexicon
    }

    #[inline]
    pub(crate) fn is_nine_key(&self) -> bool {
        self.nano_nine_key || matches!(self.engine, ActiveEngine::NineKey(_))
    }

    /// Returns a combined capacity signature of internal SoA buffers for zero-allocation testing.
    pub fn capacity_signature(&self) -> usize {
        let engine_sig = match &self.engine {
            ActiveEngine::Phonetic26 => 0,
            ActiveEngine::NineKey(s) => s.scratch.capacity_signature(),
            ActiveEngine::Shuangpin(s) => s.capacity_signature(),
            ActiveEngine::Cangjie(cj) => cj.capacity_signature(),
        };
        self.input.capacity()
            + self.preedit.capacity()
            + self.committed.capacity()
            + self.candidates.arena.capacity()
            + self.candidates.score.capacity()
            + self.ranked_work.arena.capacity()
            + self.scratch.capacity_signature()
            + engine_sig
    }

    /// Fills `out` with up to 32 valid Pinyin syllables matching the first unlocked nine-key span.
    pub fn nine_key_syllables<'a>(&'a self, out: &mut [&'a str; 32]) -> usize {
        if self.nano_nine_key {
            if let Some(nano) = self.lexicon.nano() {
                return nano.nine_key().leading_syllables(self.input.as_bytes(), out);
            }
        }
        match &self.engine {
            ActiveEngine::NineKey(state) => leading_syllables_into(&state.index, &self.lexicon, self.input.as_bytes(), out),
            _ => 0,
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        match &mut self.engine {
            ActiveEngine::Shuangpin(sp) => {
                sp.clear();
                sp.set_segment_context("");
                self.page = 0;
            }
            ActiveEngine::Cangjie(cj) => {
                cj.reset();
            }
            ActiveEngine::Phonetic26 | ActiveEngine::NineKey(_) => {
                self.input.clear();
                self.preedit.clear();
                self.candidates.clear();
                self.segment_context.clear();
                self.page = 0;
                self.scratch.lattice.left = START;
            }
        }
    }

    #[inline]
    pub fn clear(&mut self) {
        match &mut self.engine {
            ActiveEngine::Shuangpin(sp) => {
                sp.clear();
                sp.clear_commit();
                sp.set_segment_context("");
                self.page = 0;
            }
            ActiveEngine::Cangjie(cj) => {
                cj.clear();
            }
            ActiveEngine::Phonetic26 | ActiveEngine::NineKey(_) => {
                self.reset();
                self.committed.clear();
            }
        }
    }

    #[inline]
    pub fn input(&self) -> &str {
        match &self.engine {
            ActiveEngine::Shuangpin(sp) => sp.input(),
            ActiveEngine::Cangjie(cj) => cj.input(),
            ActiveEngine::Phonetic26 | ActiveEngine::NineKey(_) => &self.input,
        }
    }
    #[inline]
    pub fn preedit(&self) -> &str {
        match &self.engine {
            ActiveEngine::Shuangpin(sp) => sp.preedit(),
            ActiveEngine::Cangjie(cj) => cj.preedit(),
            ActiveEngine::Phonetic26 | ActiveEngine::NineKey(_) => &self.preedit,
        }
    }

    /// Writes uncommitted input as user-visible text without heap allocation once warm.
    pub fn input_text_into(&self, out: &mut String) {
        out.clear();
        match &self.engine {
            ActiveEngine::Shuangpin(sp) => out.push_str(sp.input()),
            ActiveEngine::Cangjie(cj) => out.push_str(cj.input()),
            ActiveEngine::NineKey(_) => {
                out.extend(self.input.bytes().map(|b| char::from(b.to_ascii_lowercase())));
            }
            ActiveEngine::Phonetic26 => {
                if self.nano_nine_key {
                    out.extend(self.input.bytes().map(|b| char::from(b.to_ascii_lowercase())));
                } else if self.lexicon.pinyin {
                    out.push_str(&self.input);
                } else {
                    zhuyin_text_into(self.input.as_bytes(), out);
                }
            }
        }
    }

    #[inline]
    pub fn committed(&self) -> &str {
        match &self.engine {
            ActiveEngine::Shuangpin(sp) => sp.committed(),
            ActiveEngine::Cangjie(cj) => cj.committed(),
            ActiveEngine::Phonetic26 | ActiveEngine::NineKey(_) => &self.committed,
        }
    }
    #[inline]
    pub fn clear_commit(&mut self) {
        match &mut self.engine {
            ActiveEngine::Shuangpin(sp) => sp.clear_commit(),
            ActiveEngine::Cangjie(cj) => cj.clear_commit(),
            ActiveEngine::Phonetic26 | ActiveEngine::NineKey(_) => self.committed.clear(),
        }
    }
    #[inline]
    pub fn page(&self) -> usize {
        match &self.engine {
            ActiveEngine::Cangjie(cj) => cj.page(),
            _ => self.page,
        }
    }
    #[inline]
    pub fn candidate_count(&self) -> usize {
        match &self.engine {
            ActiveEngine::Shuangpin(sp) => sp.candidate_count(),
            ActiveEngine::Cangjie(cj) => cj.candidate_count(),
            ActiveEngine::Phonetic26 | ActiveEngine::NineKey(_) => self.candidates.len(),
        }
    }

    #[inline]
    pub fn candidate(&self, index: usize) -> &str {
        match &self.engine {
            ActiveEngine::Shuangpin(sp) => sp.candidate(index),
            ActiveEngine::Cangjie(cj) => cj.candidate(index),
            ActiveEngine::Phonetic26 | ActiveEngine::NineKey(_) => {
                if index < self.candidates.len() {
                    self.candidates.text(index)
                } else {
                    ""
                }
            }
        }
    }

    #[inline]
    pub fn candidate_consumed(&self, index: usize) -> usize {
        match &self.engine {
            ActiveEngine::Shuangpin(sp) => sp.candidate_info(index).map_or(0, |c| c.consumed_bytes as usize),
            ActiveEngine::Cangjie(cj) => cj.candidate_info(index).map_or(0, |c| c.consumed_bytes as usize),
            ActiveEngine::Phonetic26 | ActiveEngine::NineKey(_) => {
                if index < self.candidates.len() {
                    self.candidates.consumed[index]
                } else {
                    0
                }
            }
        }
    }

    #[inline]
    pub fn candidate_info(&self, index: usize) -> Option<CandidateInfo> {
        match &self.engine {
            ActiveEngine::Shuangpin(sp) => return sp.candidate_info(index),
            ActiveEngine::Cangjie(cj) => return cj.candidate_info(index),
            ActiveEngine::Phonetic26 | ActiveEngine::NineKey(_) => {}
        }
        if index >= self.candidates.len() {
            return None;
        }
        let consumed = self.candidates.consumed[index];
        let mut remaining = consumed;
        if !self.is_nine_key() {
            let bytes = self.input.as_bytes();
            while remaining < bytes.len() && bytes[remaining] == b'\'' {
                remaining += 1;
            }
        }
        Some(CandidateInfo {
            kind: self.candidates.kind[index],
            score_kind: self.candidates.score_kind[index],
            consumed_bytes: consumed as u64,
            remaining_offset_bytes: remaining as u64,
            score: self.candidates.score[index],
        })
    }

    #[inline]
    pub fn segment_context(&self) -> &str {
        match &self.engine {
            ActiveEngine::Shuangpin(sp) => sp.segment_context(),
            ActiveEngine::Cangjie(cj) => cj.segment_context(),
            ActiveEngine::Phonetic26 | ActiveEngine::NineKey(_) => &self.segment_context,
        }
    }

    pub fn set_segment_context(&mut self, text: &str) {
        match &mut self.engine {
            ActiveEngine::Shuangpin(sp) => {
                sp.set_segment_context(text);
                self.page = 0;
                return;
            }
            ActiveEngine::Cangjie(cj) => {
                cj.set_segment_context(text);
                return;
            }
            ActiveEngine::Phonetic26 | ActiveEngine::NineKey(_) => {}
        }
        if self.lexicon.nano().is_some() {
            self.segment_context.clear();
            let skip = text.chars().count().saturating_sub(8);
            self.segment_context.extend(text.chars().skip(skip));
        } else if text.len() <= 64 {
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

    /// Tells the typo search where the letter keys really are (turned, resized, rearranged layouts, C4c). An empty or
    /// non-letter-keyboard list restores the standard QWERTY neighbours. Takes effect from the next key.
    pub fn set_key_centres(&mut self, keys: &[crate::keyplane::KeyCentre]) {
        self.scratch.plane = crate::keyplane::KeyPlane::from_centres(keys).unwrap_or_default();
        if let ActiveEngine::Shuangpin(sp) = &mut self.engine {
            sp.set_key_plane(self.scratch.plane.clone());
        }
    }

    pub fn set_simplified(&mut self, simplified: bool) {
        match &mut self.engine {
            ActiveEngine::Shuangpin(sp) => {
                self.hans = simplified;
                sp.set_hans(simplified);
                self.page = 0;
                return;
            }
            ActiveEngine::Cangjie(cj) => {
                self.hans = simplified;
                cj.set_simplified(simplified);
                return;
            }
            ActiveEngine::Phonetic26 | ActiveEngine::NineKey(_) => {}
        }
        if self.hans == simplified {
            return;
        }
        self.hans = simplified;
        self.refresh();
    }

    /// Teaches the decoder a word the person chose `uses` times for `reading` (the keys as this session takes
    /// them), so it is offered wherever those syllables come up inside a longer input. Takes effect from the
    /// next keystroke. Only `MeowNano` Pinyin and Zhuyin sessions learn (not nine-key); see
    /// `LearnedWords::add` for what is refused.
    pub fn learn_word(&mut self, reading: &str, text: &str, uses: u32) -> bool {
        let Some(nano) = self.lexicon.nano() else { return false };
        if self.nano_nine_key {
            return false;
        }
        self.learned.add(&nano.model, &nano.tables, self.lexicon.pinyin, reading, text, uses)
    }

    /// Forgets every learned word (the person cleared their choices or turned learning off).
    pub fn clear_learned_words(&mut self) {
        self.learned.clear();
    }

    /// Registers a Japanese romaji/alias entry for mixed Pinyin/Romaji decoding.
    pub fn add_japanese_word(&mut self, reading: &str, text: &str, weight: i32) -> bool {
        if (weight < 4000 && weight != crate::mixed::PINYIN_ALIAS) || self.japanese.len() >= 512 {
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
        match &mut self.engine {
            ActiveEngine::NineKey(state) => state.index.add_japanese(reading, self.japanese.len(), weight),
            ActiveEngine::Shuangpin(sp) => sp.add_japanese_word(reading, text, weight, is_single_han),
            ActiveEngine::Phonetic26 | ActiveEngine::Cangjie(_) => {}
        }
        self.japanese.push(reading, text, weight, is_single_han);
        true
    }

    /// Decodes a mixed Chinese-Pinyin + Japanese-Romaji reading.
    pub fn mixed_pinyin(&mut self, reading: &str, simplified: bool) -> &str {
        if !self.lexicon.pinyin || (self.lexicon.words.is_empty() && !self.lexicon.is_nano()) {
            self.mixed_pinyin_buf.clear();
            return &self.mixed_pinyin_buf;
        }
        self.scratch.lattice.ensure_allocated();
        mixed_pinyin_into(
            &self.lexicon, &self.japanese, reading, simplified, &mut self.scratch, &mut self.mixed_pinyin_buf,
        );
        &self.mixed_pinyin_buf
    }

    /// Decodes a leading mixed Chinese-Pinyin + Japanese-Romaji prefix and returns `(text, consumed)`.
    pub fn mixed_pinyin_prefix(&mut self, reading: &str, simplified: bool) -> (&str, usize) {
        if !self.lexicon.pinyin || (self.lexicon.words.is_empty() && !self.lexicon.is_nano()) {
            self.mixed_pinyin_buf.clear();
            return (&self.mixed_pinyin_buf, 0);
        }
        self.scratch.lattice.ensure_allocated();
        let consumed = mixed_pinyin_prefix_into(
            &self.lexicon, &self.japanese, reading, simplified, &mut self.scratch, &mut self.mixed_pinyin_buf,
        );
        (&self.mixed_pinyin_buf, consumed)
    }

    pub fn commit(&mut self) {
        match &mut self.engine {
            ActiveEngine::Shuangpin(sp) => {
                sp.clear_commit();
                let idx = self.page * PAGE_SIZE;
                if idx < sp.candidate_count() {
                    let _ = sp.choose(idx);
                } else {
                    sp.commit();
                }
                self.page = 0;
                return;
            }
            ActiveEngine::Cangjie(cj) => {
                cj.commit();
                return;
            }
            ActiveEngine::Phonetic26 | ActiveEngine::NineKey(_) => {}
        }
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
        } else if !self.lexicon.pinyin {
            // The symbols the preedit shows, as Pinyin commits the letters it shows: the keys under them
            // (`i7` for ㄛ˙) are not text the person typed.
            crate::reading::zhuyin_text_into(self.input.as_bytes(), &mut self.committed);
        } else {
            self.committed.push_str(&self.input);
        }
    }

    pub fn choose(&mut self, index: usize) -> bool {
        match &mut self.engine {
            ActiveEngine::Shuangpin(sp) => {
                sp.clear_commit();
                let ok = sp.choose(index);
                if ok {
                    self.page = 0;
                }
                return ok;
            }
            ActiveEngine::Cangjie(cj) => {
                return cj.choose(index);
            }
            ActiveEngine::Phonetic26 | ActiveEngine::NineKey(_) => {}
        }
        if index >= self.candidates.len() {
            return false;
        }
        self.tmp_text.clear();
        self.tmp_text.push_str(self.candidates.text(index));
        let consumed = self.candidates.consumed[index];
        let reading = &self.input[..consumed];
        let picked = if let ActiveEngine::NineKey(state) = &self.engine {
            state.index.last_word_id(&self.lexicon, reading.as_bytes(), &self.tmp_text, self.hans)
        } else {
            last_word_id(&self.lexicon, reading, &self.tmp_text, self.hans)
        };
        self.tmp_remaining.clear();
        let mut remaining_off = consumed;
        if !self.is_nine_key() {
            let bytes = self.input.as_bytes();
            while remaining_off < bytes.len() && bytes[remaining_off] == b'\'' {
                remaining_off += 1;
            }
        }
        self.tmp_remaining.push_str(&self.input[remaining_off..]);
        if self.lexicon.nano().is_some() {
            self.tmp_trad.clear();
            let combined_len = self.segment_context.chars().count() + self.tmp_text.chars().count();
            let skip = combined_len.saturating_sub(8);
            self.tmp_trad.extend(
                self.segment_context
                    .chars()
                    .chain(self.tmp_text.chars())
                    .skip(skip),
            );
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
