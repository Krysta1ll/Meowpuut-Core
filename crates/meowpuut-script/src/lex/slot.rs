//! The slot scanner of the declaration layer (LANGUAGE.md §3.1).
//!
//! A declaration line is legacy text and stays raw; the only thing this crate
//! reads in it is `${ expr }` and the unit glued to its closing brace.

use crate::ast::SlotUnit;
use crate::diag::{Code, Diagnostic, Sink};
use crate::span::{Span, Spanned};

/// A piece of a declaration line.
#[derive(Clone, Debug, PartialEq)]
pub enum RawSegment {
    /// Text for the legacy parser, as written.
    Raw(Span),
    Slot {
        /// From `$` to the end of the unit.
        span: Span,
        /// Between the braces: program-layer text for [`super::lex_program`].
        inner: Span,
        unit: Option<Spanned<SlotUnit>>,
    },
}

/// Cuts one line into raw text and slots. The segments are in source order,
/// do not overlap and together cover the line; empty raw pieces are left out.
///
/// A `${` whose `}` is not on the line is `E-SYN-003`; the rest of the line
/// is then raw. Braces inside a slot nest (a record literal), and a brace
/// inside a string literal does not count.
pub fn scan_slots(source: &str, line: Span, sink: &mut Sink) -> Vec<RawSegment> {
    let start = line.start as usize;
    let end = (line.end as usize).min(source.len());
    let Some(text) = source.get(start..end) else {
        return Vec::new();
    };
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut raw_from = 0usize;
    let mut i = 0usize;
    while let Some(found) = text.get(i..).and_then(|rest| rest.find("${")) {
        let open = i + found;
        let Some(close) = closing_brace(bytes, open + 2) else {
            sink.push(
                Diagnostic::new(
                    Code::ESyn003,
                    Span::new(start + open, end),
                    "this `${` slot is not closed on its line",
                )
                .expected("a `}` that closes the slot before the end of the line")
                .fix("close the slot with `}` on the same line."),
            );
            break;
        };
        if open > raw_from {
            out.push(RawSegment::Raw(Span::new(start + raw_from, start + open)));
        }
        let unit = unit_after(text, close + 1);
        let slot_end = close + 1 + unit.map_or(0, |u| u.suffix().len());
        out.push(RawSegment::Slot {
            span: Span::new(start + open, start + slot_end),
            inner: Span::new(start + open + 2, start + close),
            unit: unit.map(|u| Spanned::new(u, Span::new(start + close + 1, start + slot_end))),
        });
        raw_from = slot_end;
        i = slot_end;
    }
    if raw_from < text.len() {
        out.push(RawSegment::Raw(Span::new(start + raw_from, end)));
    }
    out
}

/// The offset of the `}` that closes a slot whose interior starts at `from`.
pub(crate) fn closing_brace(bytes: &[u8], from: usize) -> Option<usize> {
    let mut depth = 0u32;
    let mut in_string = false;
    for (i, &b) in bytes.iter().enumerate().skip(from) {
        match b {
            b'"' => in_string = !in_string,
            _ if in_string => {}
            b'{' => depth = depth.saturating_add(1),
            b'}' if depth == 0 => return Some(i),
            b'}' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The unit glued to a slot's closing brace: `%`, or a run of letters that is
/// exactly one of the suffixes the legacy number readers strip.
fn unit_after(text: &str, at: usize) -> Option<SlotUnit> {
    let rest = text.get(at..)?;
    if rest.starts_with('%') {
        return Some(SlotUnit::Percent);
    }
    let run = rest.bytes().position(|b| !b.is_ascii_alphanumeric() && b != b'_').unwrap_or(rest.len());
    let word = rest.get(..run)?;
    SlotUnit::ALL.into_iter().find(|u| u.suffix() == word)
}
