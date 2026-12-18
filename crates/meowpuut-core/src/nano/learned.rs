//! Words the person chose before (期中 for `qizhong`), offered as whole-word jumps wherever their
//! syllables come up inside a longer input (`wodeqizhongkaoshi`), not only for the exact reading the app
//! remembers them under.

use std::collections::HashMap;

use meowpuut_nano_kernels::NanoModel;

use super::decode::tone_matches;
use super::segment::{segment_pinyin_strict, segment_zhuyin_paths};
use super::tables::{fnv1a_40, NanoTables};

/// Words kept per session; past it `add` refuses, so memory stays bounded (about 100 bytes a word).
pub const LEARNED_LIMIT: usize = 2000;
const MAX_CHARS: usize = 8;

#[derive(Debug, Clone)]
pub struct LearnedWord {
    /// Bit 0: Traditional, bit 1: Simplified, as `DeltaWord::script_mask`.
    pub script_mask: u8,
    pub uses: u32,
    pub word: String,
    pub cids: Vec<usize>,
}

/// Learned words keyed by the FNV-1a-40 hash of their space-joined syllables (`qi zhong`), as hot deltas are.
#[derive(Debug, Clone, Default)]
pub struct LearnedWords {
    by_key: HashMap<u64, Vec<LearnedWord>>,
    count: usize,
    max_len: usize,
}

impl LearnedWords {
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Longest word in syllables (0 when empty).
    pub fn max_len(&self) -> usize {
        self.max_len
    }

    pub fn clear(&mut self) {
        self.by_key.clear();
        self.count = 0;
        self.max_len = 0;
    }

    pub fn get(&self, key: u64) -> &[LearnedWord] {
        self.by_key.get(&key).map_or(&[], Vec::as_slice)
    }

    /// Adds `text`, chosen `uses` times for `reading` (the keys as the session takes them: Pinyin letters, or
    /// Zhuyin keys). The reading must parse into one full syllable per character with each character listed
    /// under its syllable, so a polyphone is learned only under the reading it was chosen for (銀行 under
    /// `yin hang`, never `yin xing`). Returns whether it was kept: not for 1 or more than 8 characters, a word
    /// the decoder never volunteers, a reading that does not fit, or past `LEARNED_LIMIT`.
    pub fn add(&mut self, model: &NanoModel, tables: &NanoTables, pinyin: bool, reading: &str, text: &str, uses: u32) -> bool {
        let cids: Vec<usize> = text.chars().map(|ch| model.char_id(ch)).collect();
        if !(2..=MAX_CHARS).contains(&cids.len()) || cids.contains(&model.unk_id) || tables.no_suggest.mentions_no_suggest(text) {
            return false;
        }
        let paths = if pinyin { segment_pinyin_strict(tables, reading, 3) } else { segment_zhuyin_paths(tables, reading, 3) };
        for path in paths {
            if path.len() != cids.len() || path.iter().any(|u| u.is_initial) {
                continue;
            }
            let listed = |hans: bool| {
                path.iter().zip(&cids).all(|(u, &cid)| {
                    tables.syl_cands(hans, &u.token).is_some_and(|cands| cands.iter().any(|c| c.cid as usize == cid && tone_matches(*c, u.tone)))
                })
            };
            let script_mask = u8::from(listed(false)) | (u8::from(listed(true)) << 1);
            if script_mask == 0 {
                continue;
            }
            let key = path.iter().map(|u| u.token.as_str()).collect::<Vec<_>>().join(" ");
            let words = self.by_key.entry(fnv1a_40(key.as_bytes(), 0)).or_default();
            if let Some(known) = words.iter_mut().find(|w| w.word == text) {
                known.uses = known.uses.max(uses);
                known.script_mask |= script_mask;
                return true;
            }
            if self.count >= LEARNED_LIMIT {
                return false;
            }
            words.push(LearnedWord { script_mask, uses, word: text.to_owned(), cids });
            self.count += 1;
            self.max_len = self.max_len.max(path.len());
            return true;
        }
        false
    }
}
