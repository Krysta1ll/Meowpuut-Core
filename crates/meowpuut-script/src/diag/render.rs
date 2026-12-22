//! Rendering diagnostics as text (LANGUAGE.md §12.1).
//!
//! One shape serves a person and a repair prompt alike:
//!
//! ```text
//! E-NAM-001  line 31, col 6: unknown name `socre`
//!    31 |   if socre > save.best { save.best = state.score }
//!       |      ^^^^^
//!   expected: a local, a `state.` field, a top-level `let`, a param or a builtin
//!   did you mean: `state.score` (state, line 12)
//!   fix: replace `socre` with `state.score`.
//! ```
//!
//! A budget diagnostic (one that carries a hot spot) has the specification's
//! second shape: no column, no source line, and a `hot spot:` line.
//!
//! The output is bounded whatever the input: a long source line is shown as
//! a window around the span, and control characters are blanked.

use super::{Diagnostic, Note};
use crate::span::{LineCol, LineIndex, Span};

/// Characters of one source line shown at most.
const WINDOW: usize = 120;
/// Characters kept before the span when a long line is windowed.
const LEAD: usize = 40;

/// One diagnostic as text against the source it was reported on.
pub fn render(diagnostic: &Diagnostic, source: &str, index: &LineIndex) -> String {
    let at = index.line_col(source, diagnostic.span.start);
    let budget = diagnostic.notes.iter().any(|n| matches!(n, Note::HotSpot { .. }));
    let mut out = String::new();
    if budget {
        out.push_str(&format!("{}  line {}: {}\n", diagnostic.code, at.line, diagnostic.message));
    } else {
        out.push_str(&format!(
            "{}  line {}, col {}: {}\n",
            diagnostic.code, at.line, at.col, diagnostic.message
        ));
        excerpt(&mut out, source, index, diagnostic.span, at);
    }
    for note in &diagnostic.notes {
        if let Note::HotSpot { text, .. } = note {
            out.push_str(&format!("   hot spot: {text}\n"));
        }
    }
    if let Some(expected) = &diagnostic.expected {
        out.push_str(&format!("  expected: {expected}\n"));
    }
    if let Some(candidate) = &diagnostic.did_you_mean {
        out.push_str(&format!("  did you mean: {candidate}\n"));
    }
    if let Some(fix) = &diagnostic.fix {
        out.push_str(&format!("  fix: {fix}\n"));
    }
    for note in &diagnostic.notes {
        if let Note::Related { span, text } = note {
            let pos = index.line_col(source, span.start);
            out.push_str(&format!("  note: line {}, col {}: {text}\n", pos.line, pos.col));
        }
    }
    out
}

/// The source line with its gutter, and the caret line under the span.
fn excerpt(out: &mut String, source: &str, index: &LineIndex, span: Span, at: LineCol) {
    let Some(line_span) = index.line_span(source, at.line) else {
        return;
    };
    let text = line_span.slice(source);
    let total = text.chars().count();
    let col0 = (at.col as usize).saturating_sub(1).min(total);
    let in_line = Span { start: span.start, end: span.end.min(line_span.end) };
    let width = in_line.slice(source).chars().count().max(1);

    let first = if total <= WINDOW { 0 } else { col0.saturating_sub(LEAD) };
    let shown: Vec<char> = text.chars().skip(first).take(WINDOW).collect();
    let lead = if first > 0 { "..." } else { "" };
    let tail = if first.saturating_add(shown.len()) < total { "..." } else { "" };

    out.push_str(&format!("{:>5} | {lead}", at.line));
    out.extend(shown.iter().map(|&c| if c.is_control() && c != '\t' { ' ' } else { c }));
    out.push_str(tail);
    out.push('\n');

    let before = col0.saturating_sub(first);
    out.push_str("      | ");
    out.push_str(if first > 0 { "   " } else { "" });
    // A tab in the source is answered with a tab, so the caret stays under
    // its character whatever the tab width.
    out.extend(shown.iter().take(before).map(|&c| if c == '\t' { '\t' } else { ' ' }));
    let room = shown.len().saturating_sub(before).max(1);
    out.extend(std::iter::repeat_n('^', width.min(room)));
    out.push('\n');
}

/// Every diagnostic of a list, in order, as one text.
pub fn render_all(diagnostics: &[Diagnostic], source: &str) -> String {
    let index = LineIndex::new(source);
    diagnostics.iter().map(|d| render(d, source, &index)).collect()
}
