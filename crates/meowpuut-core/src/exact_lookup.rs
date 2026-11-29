#![forbid(unsafe_code)]
//! Exact-reading dictionary lookup directly over the mapped `Lexicon` (`mimo_base.bin`).
//!
//! Replaces the redundant 60 MB `lexicon` SQLite table in mobile bundles with
//! zero-allocation binary search over the already-mapped `WordTableSoA`.
//!
//! # Examples
//!
//! ```
//! use meowpuut_core::exact_lookup::{lookup_exact, ExactLookupScratch};
//! use meowpuut_core::Lexicon;
//!
//! let tsv = concat!(
//!     "MEOWPUUT-PINYIN-1\n",
//!     "ni\tni3\t你\t你\t5000\n",
//!     "ni\tni4\t逆\t逆\t2400\n",
//!     "nihao\tni3hao3\t你好\t你好\t5400\n",
//! );
//! let lex = Lexicon::load(tsv).expect("valid lexicon");
//! let mut scratch = ExactLookupScratch::default();
//! lookup_exact(&lex, "ni3", false, 16, &mut scratch);
//! assert_eq!(scratch.results().len(), 1);
//! assert_eq!(scratch.results()[0].1, 5000);
//! assert_eq!(lex.words.text(&lex.storage, scratch.results()[0].0, false), "你");
//! ```

use crate::lexicon::Lexicon;

/// Reusable scratch buffers for zero-allocation exact dictionary lookups.
#[derive(Debug, Default, Clone)]
pub struct ExactLookupScratch {
    bare: String,
    rows: Vec<(usize, i32)>,
}

impl ExactLookupScratch {
    /// Creates pre-sized scratch buffers.
    pub fn with_capacity(limit: usize) -> Self {
        Self { bare: String::with_capacity(64), rows: Vec::with_capacity(limit.min(512)) }
    }

    /// Matched `(word_index, weight)` pairs, deduplicated by display text and
    /// sorted by descending weight.
    #[inline]
    pub fn results(&self) -> &[(usize, i32)] {
        &self.rows
    }
}

/// Checks whether a toned pinyin reading (e.g. `ni3hao3`) satisfies every
/// `(letter_offset, tone_digit)` constraint extracted from user input.
fn matches_pinyin_tones(toned: &str, constraints: &[(usize, u8)]) -> bool {
    let mut offset = 0usize;
    let mut matched = 0usize;
    let mut next_idx = 0usize;
    for b in toned.bytes() {
        if matches!(b, b'1'..=b'5') {
            while next_idx < constraints.len() && constraints[next_idx].0 < offset {
                next_idx += 1;
            }
            if next_idx < constraints.len() && constraints[next_idx].0 == offset {
                if constraints[next_idx].1 != b {
                    return false;
                }
                matched += 1;
                next_idx += 1;
            }
        } else if b.is_ascii_alphabetic() {
            offset += 1;
        }
    }
    matched == constraints.len()
}

/// Looks up exact full-spelling Chinese dictionary entries for `input` directly
/// from `lexicon` (`mimo_base.bin`), writing deduplicated `(word_idx, weight)`
/// pairs into `scratch` (at most `limit`, sorted by `weight DESC`).
pub fn lookup_exact(
    lexicon: &Lexicon,
    input: &str,
    simplified: bool,
    limit: usize,
    scratch: &mut ExactLookupScratch,
) {
    scratch.rows.clear();
    if input.is_empty() || limit == 0 {
        return;
    }
    scratch.bare.clear();
    let mut tone_buf = [(0usize, 0u8); 32];
    let mut tone_len = 0usize;
    let zhuyin_toned: bool;

    if lexicon.pinyin {
        zhuyin_toned = false;
        let mut letter_pos = 0usize;
        for ch in input.chars() {
            let low = ch.to_ascii_lowercase();
            if matches!(low, '1'..='5') {
                if tone_len < tone_buf.len() {
                    if tone_len > 0 && tone_buf[tone_len - 1].0 == letter_pos {
                        tone_buf[tone_len - 1].1 = low as u8;
                    } else {
                        tone_buf[tone_len] = (letter_pos, low as u8);
                        tone_len += 1;
                    }
                }
            } else if matches!(low, ' ' | '\'' | '\u{2019}') {
                continue;
            } else {
                if low.is_alphabetic() {
                    letter_pos += 1;
                }
                scratch.bare.push(low);
            }
        }
    } else {
        let mut has_tone = false;
        for b in input.bytes() {
            if matches!(b, b' ' | b'6' | b'3' | b'4' | b'7') {
                has_tone = true;
            } else {
                scratch.bare.push(b as char);
            }
        }
        zhuyin_toned = has_tone;
    }

    if scratch.bare.is_empty() {
        return;
    }
    let (start, end) = lexicon.range(&scratch.bare);
    if start >= end {
        return;
    }
    let storage: &str = &lexicon.storage;
    let constraints = &tone_buf[..tone_len];

    for idx in start..end {
        if lexicon.pinyin && !lexicon.words.is_fully_spelled(idx) {
            continue;
        }
        let text = lexicon.words.text(storage, idx, simplified);
        if text.is_empty() || text.is_ascii() {
            continue;
        }
        if lexicon.pinyin {
            if !constraints.is_empty()
                && !matches_pinyin_tones(lexicon.words.reading(storage, idx), constraints)
            {
                continue;
            }
        } else if zhuyin_toned && lexicon.words.reading(storage, idx) != input {
            continue;
        }
        let weight = i32::from(lexicon.words.weight(idx));
        if let Some(slot) = scratch
            .rows
            .iter_mut()
            .find(|(prev_idx, _)| lexicon.words.text(storage, *prev_idx, simplified) == text)
        {
            if weight > slot.1 {
                *slot = (idx, weight);
            }
        } else {
            scratch.rows.push((idx, weight));
            if scratch.rows.len() >= limit && constraints.is_empty() && !zhuyin_toned {
                break;
            }
        }
    }

    scratch.rows.sort_unstable_by(|a, b| {
        b.1.cmp(&a.1).then_with(|| {
            lexicon
                .words
                .text(storage, a.0, simplified)
                .cmp(lexicon.words.text(storage, b.0, simplified))
        })
    });
    if scratch.rows.len() > limit {
        scratch.rows.truncate(limit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinyin_toned_and_dedup() {
        let tsv = concat!(
            "MEOWPUUT-PINYIN-1\n",
            "nh\tn3h3\t你好\t你好\t1000\n",
            "ni\tni3\t你\t你\t5000\n",
            "ni\tni3\t擬\t拟\t3200\n",
            "ni\tni4\t逆\t逆\t2400\n",
            "ok\tok1\tOK\tOK\t4000\n",
        );
        let lex = Lexicon::load(tsv).expect("lex");
        let mut scratch = ExactLookupScratch::with_capacity(16);
        lookup_exact(&lex, "ni", false, 16, &mut scratch);
        assert_eq!(scratch.results().len(), 3);
        assert_eq!(lex.words.text(&lex.storage, scratch.results()[0].0, false), "你");

        lookup_exact(&lex, "ni4", false, 16, &mut scratch);
        assert_eq!(scratch.results().len(), 1);
        assert_eq!(lex.words.text(&lex.storage, scratch.results()[0].0, false), "逆");

        lookup_exact(&lex, "ni'3", true, 16, &mut scratch);
        assert_eq!(scratch.results().len(), 2);
        assert_eq!(lex.words.text(&lex.storage, scratch.results()[1].0, true), "拟");

        lookup_exact(&lex, "nh", false, 16, &mut scratch);
        assert!(scratch.results().is_empty());
    }

    #[test]
    fn zhuyin_bare_and_toned() {
        let tsv = concat!(
            "MEOWPUUT-ZHUYIN-1\n",
            "su\tsu3\t你\t你\t5000\n",
            "su\tsu4\t逆\t逆\t2400\n",
        );
        let lex = Lexicon::load(tsv).expect("lex");
        let mut scratch = ExactLookupScratch::default();
        lookup_exact(&lex, "su", false, 16, &mut scratch);
        assert_eq!(scratch.results().len(), 2);
        lookup_exact(&lex, "su4", false, 16, &mut scratch);
        assert_eq!(scratch.results().len(), 1);
        assert_eq!(lex.words.text(&lex.storage, scratch.results()[0].0, false), "逆");
    }
}
