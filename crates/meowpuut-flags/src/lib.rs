//! Flags: the one rule for every place that keeps them out (user themes, on import and when an
//! installed one loads, and skin names; the never-volunteer filter; the Steam status line). The
//! keyboards never offer or show a flag: a flag names a country or region, and that is political
//! content. A crate of its own with no dependencies, so the engine, the skin verifier and the
//! closed activity crate share it without depending on each other.
//!
//! A flag is
//! - any regional indicator, U+1F1E6..=U+1F1FF (alone, or a pair that draws as a country's flag),
//! - a tag sequence: U+1F3F4, an optional U+FE0F, one or more tag characters U+E0020..=U+E007E
//!   and the cancel tag U+E007F (the flags of England, Scotland and Wales; the cats' and the
//!   website's rule count the U+FE0F form too),
//! - U+1F38C crossed flags.
//!
//! The other flags are not: U+1F3C1, U+1F6A9, U+1F3F4 alone, U+1F3F3 and the pirate flag stay
//! (the emoji picker keeps them too, scripts/build-emoji-picker.py).
//!
//! ```
//! use meowpuut_flags::{contains_flag, remove_flags};
//! assert!(contains_flag("a\u{1F1E6}\u{1F1E6}b"));
//! assert!(!contains_flag("\u{1F3F4}\u{1F3C1}"));
//! assert_eq!(remove_flags("a\u{1F38C}b"), "ab");
//! ```

use std::borrow::Cow;

const REGIONAL_INDICATORS: std::ops::RangeInclusive<char> = '\u{1F1E6}'..='\u{1F1FF}';
const CROSSED_FLAGS: char = '\u{1F38C}';
const BLACK_FLAG: char = '\u{1F3F4}';
const TAGS: std::ops::RangeInclusive<char> = '\u{E0020}'..='\u{E007E}';
const CANCEL_TAG: char = '\u{E007F}';
const VS16: char = '\u{FE0F}';

/// Byte length of the flag at the start of `s`, if one starts there.
fn flag_at(s: &str) -> Option<usize> {
    let mut chars = s.chars();
    let first = chars.next()?;
    if REGIONAL_INDICATORS.contains(&first) || first == CROSSED_FLAGS {
        return Some(first.len_utf8());
    }
    if first != BLACK_FLAG {
        return None;
    }
    let mut len = first.len_utf8();
    let mut tags = 0;
    let mut chars = chars.peekable();
    if chars.peek() == Some(&VS16) {
        len += VS16.len_utf8();
        chars.next();
    }
    for c in chars {
        len += c.len_utf8();
        if TAGS.contains(&c) {
            tags += 1;
        } else {
            return (c == CANCEL_TAG && tags > 0).then_some(len);
        }
    }
    None
}

/// Whether `text` holds a flag.
pub fn contains_flag(text: &str) -> bool {
    if !text.as_bytes().contains(&0xF0) {
        return false;
    }
    text.char_indices().any(|(i, _)| flag_at(&text[i..]).is_some())
}

/// `text` without its flags; borrowed when it holds none. The result never holds a flag, so
/// removing again changes nothing.
pub fn remove_flags(text: &str) -> Cow<'_, str> {
    if !contains_flag(text) {
        return Cow::Borrowed(text);
    }
    // Taking a flag out can join what was around it into a new one: U+1F3F4 and tags, a
    // regional indicator, more tags and the cancel tag. So the output grows like a stack: regional
    // indicators and crossed flags never go in, and a cancel tag that would complete a tag
    // sequence takes that sequence back out instead. No state of the output ever holds a flag.
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if REGIONAL_INDICATORS.contains(&c) || c == CROSSED_FLAGS {
            continue;
        }
        if c == CANCEL_TAG {
            if let Some(start) = open_tag_sequence(&out) {
                out.truncate(start);
                continue;
            }
        }
        out.push(c);
    }
    Cow::Owned(out)
}

/// Where the U+1F3F4 starts when `s` ends with U+1F3F4, an optional U+FE0F and one or more tags.
fn open_tag_sequence(s: &str) -> Option<usize> {
    let before_tags = s.trim_end_matches(|c| TAGS.contains(&c));
    if before_tags.len() == s.len() {
        return None;
    }
    let before_vs = before_tags.strip_suffix(VS16).unwrap_or(before_tags);
    before_vs.strip_suffix(BLACK_FLAG).map(str::len)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Written escaped on purpose: no country's flag appears in the source.
    const RI_PAIR: &str = "\u{1F1E6}\u{1F1E6}";
    const TAG_FLAG: &str = "\u{1F3F4}\u{E0061}\u{E0062}\u{E0063}\u{E007F}";
    const TAG_FLAG_VS: &str = "\u{1F3F4}\u{FE0F}\u{E0061}\u{E0062}\u{E0063}\u{E007F}";

    #[test]
    fn what_is_a_flag() {
        for flag in [RI_PAIR, "\u{1F1E6}", "\u{1F1FF}", "\u{1F38C}", TAG_FLAG, TAG_FLAG_VS, "\u{1F3F4}\u{E007E}\u{E007F}"] {
            assert!(contains_flag(flag), "{flag:?}");
            assert!(contains_flag(&format!("喵{flag}喵")), "{flag:?} inside text");
            assert_eq!(remove_flags(&format!("喵{flag}喵")), "喵喵", "{flag:?}");
        }
        let kept = [
            "\u{1F3C1}",
            "\u{1F6A9}",
            "\u{1F3F4}",
            "\u{1F3F3}\u{FE0F}",
            "\u{1F3F4}\u{200D}\u{2620}\u{FE0F}",
            "\u{1F1E5}\u{1F200}",
            "\u{1F3F4}\u{E007F}",
            "\u{1F3F4}\u{E0061}",
            "\u{1F3F4}\u{E0061}x\u{E007F}",
            "\u{1F3F4}\u{E007F}\u{1F3F4}",
            "\u{1F3F4}\u{FE0F}",
            "\u{1F3F4}\u{FE0F}\u{E007F}",
            "\u{1F3F4}\u{FE0F}\u{FE0F}\u{E0061}\u{E007F}",
            "喵 🧋",
            "",
        ];
        for text in kept {
            assert!(!contains_flag(text), "{text:?}");
            assert!(matches!(remove_flags(text), Cow::Borrowed(t) if t == text), "{text:?}");
        }
    }

    #[test]
    fn removal_keeps_everything_else() {
        assert_eq!(remove_flags(&format!("a {RI_PAIR}{RI_PAIR} b")), "a  b");
        assert_eq!(remove_flags(&format!("{TAG_FLAG}\u{1F3F4}{TAG_FLAG}")), "\u{1F3F4}");
        assert_eq!(remove_flags("\u{1F3F4}\u{E0061}x\u{1F1E6}"), "\u{1F3F4}\u{E0061}x");
        // Interleaved: what is left once the regional indicator or crossed flags is out would
        // be a tag-sequence flag, so it goes too (round 2 review).
        for inside in ["\u{1F1E6}", "\u{1F38C}", RI_PAIR, TAG_FLAG] {
            let text = format!("a\u{1F3F4}\u{E0061}\u{E0062}{inside}\u{E0063}\u{E007F}b");
            assert_eq!(remove_flags(&text), "ab", "{inside:?}");
        }
        // A tag sequence inside another one: the outer one closes once the inner one is out.
        assert_eq!(remove_flags(&format!("\u{1F3F4}\u{E0061}{TAG_FLAG}\u{E007F}")), "");
        assert_eq!(remove_flags("\u{1F3F4}x\u{1F1E6}\u{E0061}\u{E007F}"), "\u{1F3F4}x\u{E0061}\u{E007F}");
    }

    /// Every string of up to six of these characters: the result of `remove_flags` holds no
    /// flag, removing again changes nothing, and nothing that is not part of a flag is lost.
    #[test]
    fn removal_is_complete_and_idempotent() {
        const ALPHABET: [char; 8] = ['\u{1F3F4}', '\u{FE0F}', '\u{E0061}', '\u{E0062}', '\u{E007F}', '\u{1F1E6}', '\u{1F38C}', 'x'];
        let mut text = String::new();
        let mut checked = 0;
        for len in 0..=6u32 {
            for n in 0..ALPHABET.len().pow(len) {
                text.clear();
                let mut rest = n;
                for _ in 0..len {
                    text.push(ALPHABET[rest % ALPHABET.len()]);
                    rest /= ALPHABET.len();
                }
                let once = remove_flags(&text);
                assert!(!contains_flag(&once), "{text:?} -> {once:?}");
                assert!(matches!(remove_flags(&once), Cow::Borrowed(_)), "{text:?} -> {once:?}");
                assert_eq!(once.matches('x').count(), text.matches('x').count(), "{text:?}");
                assert_eq!(contains_flag(&text), once != text, "{text:?}");
                checked += 1;
            }
        }
        assert_eq!(checked, (0..=6).map(|len| ALPHABET.len().pow(len)).sum::<usize>());
    }
}
