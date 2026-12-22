#![forbid(unsafe_code)]
//! `MeowNano-Universal` Unified Neural IME Core (`MEOWNANO-BASE-1`).
//!
//! Replaces 124.4 MB of legacy static word/bigram/trigram/NLM/assoc tables with a single
//! ~7.9 MB memory-mappable binary (`MEOWNANO-V2` 5.12 MB INT4 + `MEOWTAB-V7` 2.62 MB + `MEOWDLTA-V1`).

pub mod decode;
pub mod learned;
pub mod nine_key;
pub mod segment;
mod state_cache;
pub mod tables;

use std::sync::{Arc, OnceLock};

use meowpuut_nano_kernels::NanoModel;

pub use decode::{
    character_between, decode_nano_into, decode_nano_with_opts, has_exact_nano, lookup_exact_nano, predict_next_nano,
    NanoScratch,
};
pub use learned::{LearnedWords, LEARNED_LIMIT};
pub use nine_key::{decode_nine_key_nano, NanoNineKeyIndex};
pub use tables::{NanoTables, MAGIC_BASE};

fn read_u32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Immutable unified `MeowNano` engine shared across all sessions via `Arc`.
#[derive(Debug, Clone)]
pub struct NanoEngine {
    pub model: Arc<NanoModel>,
    pub tables: NanoTables,
    pub nine_key_index: Arc<OnceLock<NanoNineKeyIndex>>,
}

impl NanoEngine {
    /// Checks whether `bytes` starts with `MEOWNANO-BASE-1\0`.
    #[inline]
    pub fn is_nano_base(bytes: &[u8]) -> bool {
        bytes.len() >= 40 && &bytes[0..16] == MAGIC_BASE
    }

    /// Loads `MEOWNANO-BASE-1\0` container (`model` + `tables` + optional embedded `hot_delta`).
    pub fn from_base_bytes(bytes: &[u8]) -> Option<Self> {
        if !Self::is_nano_base(bytes) {
            return None;
        }
        let off_model = read_u32(bytes, 16)? as usize;
        let len_model = read_u32(bytes, 20)? as usize;
        let off_tables = read_u32(bytes, 24)? as usize;
        let len_tables = read_u32(bytes, 28)? as usize;
        let off_delta = read_u32(bytes, 32)? as usize;
        let len_delta = read_u32(bytes, 36)? as usize;

        let model_slice = bytes.get(off_model..off_model.checked_add(len_model)?)?;
        let tables_slice = bytes.get(off_tables..off_tables.checked_add(len_tables)?)?;
        let model = Arc::new(NanoModel::from_bytes(model_slice)?);
        let mut tables = NanoTables::from_bytes(tables_slice)?;

        if len_delta > 0 {
            let delta_slice = bytes.get(off_delta..off_delta.checked_add(len_delta)?)?;
            let _ = tables.apply_hot_delta(delta_slice, &model.char2id);
        }

        Some(Self {
            model,
            tables,
            nine_key_index: Arc::new(OnceLock::new()),
        })
    }

    /// Stacks an external weekly `MEOWDLTA-V1` Hot-Delta or on-device User-PREJT overlay.
    pub fn attach_hot_delta(&mut self, bytes: &[u8]) -> bool {
        self.tables.apply_hot_delta(bytes, &self.model.char2id).is_some()
    }

    #[inline]
    pub fn nine_key(&self) -> &NanoNineKeyIndex {
        self.nine_key_index.get_or_init(|| NanoNineKeyIndex::build(&self.tables))
    }

    pub fn mem_bytes(&self) -> usize {
        self.model.mem_bytes() + self.tables.mem_bytes()
    }
}

#[cfg(test)]
pub(crate) mod marked_tests {
    use super::tables::NoSuggestV3;
    use super::NanoEngine;
    use crate::{Lexicon, Session};
    use std::sync::Arc;

    /// The shipped engine with `words` as its whole never-volunteer list, so tests name no listed word.
    pub(crate) fn lexicon_marking(words: &[(&str, &str, &str)], pinyin: bool) -> Arc<Lexicon> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.build/lexicon/mimo_base.bin");
        let bytes = std::fs::read(path).unwrap_or_else(|_| panic!("{path} missing; run scripts/build-lexicon.sh"));
        let mut engine = NanoEngine::from_base_bytes(&bytes).expect("MEOWNANO-BASE-1 loads");
        engine.tables.no_suggest = NoSuggestV3::marking(words);
        Arc::new(Lexicon::from_nano(engine, pinyin, None))
    }

    pub(crate) fn typed(session: &mut Session, keys: &str) -> Vec<String> {
        session.clear();
        for key in keys.bytes() {
            assert!(session.key(i32::from(key)), "{keys}");
        }
        (0..session.candidate_count()).map(|i| session.candidate(i).to_owned()).collect()
    }

    /// `shishi` has more full-length candidates than are kept; 試食 is not among the kept ones unmarked.
    #[test]
    fn a_marked_word_spelled_in_full_outlives_the_candidate_caps() {
        let word = "試食";
        let mut plain = Session::new(lexicon_marking(&[], true));
        assert!(!typed(&mut plain, "shishi").iter().any(|c| c == word), "pick a word the caps drop");

        let lex = lexicon_marking(&[("shi4shi2", word, "试食")], true);
        let mut session = Session::new(Arc::clone(&lex));
        // Its tones leave fewer homophones: it is among the kept ones by its own score.
        assert!(typed(&mut session, "shi4shi2").iter().any(|c| c == word));
        for keys in ["shishi", "shi'shi"] {
            let all = typed(&mut session, keys);
            let at = all.iter().position(|c| c == word).unwrap_or_else(|| panic!("{keys}: {word} missing from {all:?}"));
            let later_full = (at + 1..all.len()).find(|&i| session.candidate_consumed(i) == keys.len());
            assert_eq!(later_full, None, "{keys}: {word} at {at} is before a full-length candidate in {all:?}");
        }
        for keys in ["ss", "shish", "shi1shi1", "shishiyixia"] {
            assert!(!typed(&mut session, keys).iter().any(|c| c.contains(word)), "{keys} volunteers {word}");
        }
        assert!(lex.spells_no_suggest("shishi", word) && lex.spells_no_suggest("shi4shi2", word));
        assert!(!lex.spells_no_suggest("shi1shi1", word), "a wrong tone is not its spelling");
    }

    /// The readings are the word's own: 龘 is not in the model and 長 is read zhang3 in other words.
    #[test]
    fn a_marked_word_is_spelled_with_its_own_tones_only() {
        let words = [("da2shi2", "龘食", "龘食"), ("chang2mao1", "長貓", "长猫"), ("ke4ren2", "客人", "客人"), ("ke4ren5", "客人", "客人"), ("xi1an1", "西安", "西安")];
        let check = |pinyin: bool, word: &str, spelled: &[&str], refused: &[&str]| {
            let lex = lexicon_marking(&words, pinyin);
            let mut session = Session::new(Arc::clone(&lex));
            session.set_simplified(false);
            for (keys, offered) in spelled.iter().map(|k| (k, true)).chain(refused.iter().map(|k| (k, false))) {
                assert_eq!(typed(&mut session, keys).iter().any(|c| c == word), offered, "{keys}");
                assert_eq!(lex.spells_no_suggest(keys, word), offered, "{keys}");
            }
        };
        check(true, "龘食", &["dashi", "da2shi2", "da2shi", "dashi2"], &["da4shi2", "da2shi4", "da4shi", "dashi4"]);
        check(false, "龘食", &["286g6", "28g6"], &["284g6", "286g4", "28g4"]);
        check(true, "長貓", &["changmao", "chang2mao1"], &["chang3mao1", "zhang3mao1", "chang2mao2"]);
        // ㄒㄧㄢ is also the one syllable of 先.
        check(false, "西安", &["vu 0 "], &["vu0", "vu0 ", "vu40 "]);
        check(true, "西安", &["xi'an", "xi1an1"], &["xi4an1"]);
        check(true, "客人", &["keren", "ke4ren2", "ke4ren5"], &["ke4ren4", "ke3ren2"]);
    }

    /// A lexicon packed for another engine has another version and is refused, not misread.
    #[test]
    fn tables_of_another_version_are_refused() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.build/lexicon/mimo_base.bin");
        let mut bytes = std::fs::read(path).unwrap_or_else(|_| panic!("{path} missing; run scripts/build-lexicon.sh"));
        assert!(NanoEngine::from_base_bytes(&bytes).is_some());
        let magic = b"MEOWTAB-V";
        let version = bytes.windows(magic.len()).position(|w| w == magic).expect("tables") + magic.len();
        for other in [bytes[version] - 1, bytes[version] + 1] {
            bytes[version] = other;
            assert!(NanoEngine::from_base_bytes(&bytes).is_none(), "V{}", char::from(other));
        }
    }
}
