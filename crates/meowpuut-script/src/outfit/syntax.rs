//! The words of a pet declaration line (`key: words…`, PET_OUTFIT §2.2,
//! §3.2): split on white space, each `${…}` slot one word of its own. The
//! checker reads `use NAME` before anything runs; the builders read every
//! line after its slots are evaluated ([`Tok`]).

use crate::ast::{DeclLine, DeclSegment};
use crate::span::Span;

/// One word of an evaluated line: raw text, or a slot's printed value.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tok {
    pub text: String,
    pub span: Span,
}

/// The raw words of a line, and `None` in place of each slot.
pub(crate) fn raw_words<'s>(source: &'s str, line: &DeclLine) -> Vec<Option<(&'s str, Span)>> {
    let mut out = Vec::new();
    for seg in &line.segments {
        match seg {
            DeclSegment::Raw(span) => out.extend(split(source, *span).map(Some)),
            DeclSegment::Slot(_) => out.push(None),
        }
    }
    out
}

/// The white-space separated words of `span`, with their spans.
pub(crate) fn split(source: &str, span: Span) -> impl Iterator<Item = (&str, Span)> {
    let text = span.slice(source);
    let base = span.start;
    let mut at = 0usize;
    std::iter::from_fn(move || {
        let rest = text.get(at..)?;
        let skip = rest.len() - rest.trim_start().len();
        let start = at + skip;
        let word_len = text.get(start..)?.find(char::is_whitespace).unwrap_or(text.len() - start);
        if word_len == 0 {
            return None;
        }
        at = start + word_len;
        let lo = base + u32::try_from(start).ok()?;
        let hi = base + u32::try_from(at).ok()?;
        Some((&text[start..at], Span { start: lo, end: hi }))
    })
}

/// `use NAME` as the first two words of a fabric line, before anything runs
/// (the binding is what types the function's inputs, L§10.2).
pub(crate) fn use_fn<'s>(source: &'s str, line: &DeclLine) -> Option<(&'s str, Span)> {
    let words = raw_words(source, line);
    match words.as_slice() {
        [Some(("use", _)), Some((name, span)), ..] => Some((name, *span)),
        _ => None,
    }
}

/// A decimal number as a line writes it: an optional `-`, digits and at
/// most one `.`. No exponent, `inf` or `NaN`, which `f64::from_str` would
/// take.
pub(crate) fn number(text: &str) -> Option<f64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let mut dots = 0;
    let mut any = false;
    for b in digits.bytes() {
        match b {
            b'0'..=b'9' => any = true,
            b'.' => dots += 1,
            _ => return None,
        }
    }
    if !any || dots > 1 {
        return None;
    }
    text.parse().ok()
}

/// `#RRGGBB` or `#RRGGBBAA` as RGBA8.
pub(crate) fn colour(text: &str) -> Option<[u8; 4]> {
    let hex = text.strip_prefix('#')?;
    let mut out = [0, 0, 0, 0xFF];
    match hex.len() {
        6 | 8 => {
            for (i, chunk) in hex.as_bytes().chunks(2).enumerate() {
                out[i] = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
            }
            Some(out)
        }
        _ => None,
    }
}

/// 64 lowercase hex digits as 32 bytes (a SHA-256).
pub(crate) fn hash32(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, chunk) in hex.as_bytes().chunks(2).enumerate() {
        out[i] = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
    }
    Some(out)
}

/// The one raw word of a line without slots.
pub(crate) fn one<'s>(source: &'s str, line: &DeclLine) -> Option<(&'s str, Span)> {
    match raw_words(source, line).as_slice() {
        [Some(word)] => Some(*word),
        _ => None,
    }
}

/// A line that is one string literal `"…"` without slots: its text.
pub(crate) fn quoted(source: &str, line: &DeclLine) -> Option<String> {
    let [DeclSegment::Raw(span)] = line.segments.as_slice() else { return None };
    let inner = span.slice(source).trim().strip_prefix('"')?.strip_suffix('"')?;
    (!inner.contains('"')).then(|| inner.to_string())
}

/// An identifier as Mew writes one: a letter or `_`, then letters, digits, `_`.
pub(crate) fn is_ident(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
