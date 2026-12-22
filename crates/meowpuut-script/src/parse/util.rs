//! Helpers shared by the item scanner and the item parsers: the statement
//! continuation rule of LANGUAGE.md §3.2 and the declaration layer's comment
//! and brace rules (§3.1, which are the legacy parser's).

use crate::lex::{slot_close, Keyword, Token, TokenKind as K};
use crate::span::Span;

/// A line break right after one of these does not end the statement: a
/// binary operator, `,`, `.`, `?` or `:` (§3.2).
pub(super) fn continues_after(kind: K) -> bool {
    matches!(
        kind,
        K::OrOr
            | K::AndAnd
            | K::EqEq
            | K::NotEq
            | K::Lt
            | K::Le
            | K::Gt
            | K::Ge
            | K::Plus
            | K::Minus
            | K::Star
            | K::Slash
            | K::Percent
            | K::Comma
            | K::Dot
            | K::Question
            | K::Colon
    )
}

/// A line that starts with one of these continues the statement before it:
/// `.`, `?`, `:`, `&&`, `||`, `+`, `*`, `/`, `%` or a comparison (§3.2). A
/// leading `-` does not, because it could be a sign.
pub(super) fn continues_before(kind: K) -> bool {
    matches!(
        kind,
        K::Dot
            | K::Question
            | K::Colon
            | K::AndAnd
            | K::OrOr
            | K::Plus
            | K::Star
            | K::Slash
            | K::Percent
            | K::EqEq
            | K::NotEq
            | K::Lt
            | K::Le
            | K::Gt
            | K::Ge
    )
}

/// Drops every `Newline` that does not end a statement, so the parser can
/// treat the ones that are left as separators.
///
/// The `>` that closes `list<T, N>` is not the comparison operator: a line
/// that ends with it ends there. `list` is a reserved word that only starts a
/// type, so its angle brackets are found exactly.
pub(super) fn join_lines(tokens: Vec<Token>) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::with_capacity(tokens.len());
    let mut angles = 0u32;
    let mut closed_type = false;
    let mut iter = tokens.into_iter().peekable();
    while let Some(tok) = iter.next() {
        match tok.kind {
            K::Newline => {
                let after = !closed_type && out.last().is_none_or(|t| continues_after(t.kind));
                let before = iter.peek().is_some_and(|t| continues_before(t.kind));
                if after || before {
                    continue;
                }
            }
            K::Lt if out.last().is_some_and(|t| t.kind == K::Keyword(Keyword::List)) => {
                angles = angles.saturating_add(1);
            }
            _ => {}
        }
        closed_type = tok.kind == K::Gt && angles > 0;
        if closed_type {
            angles -= 1;
        }
        out.push(tok);
    }
    out
}

fn byte(bytes: &[u8], i: usize) -> u8 {
    bytes.get(i).copied().unwrap_or(0)
}

/// The index just past the slot that opens at `at` (`${`), or `None` when
/// `at` does not open one. An unclosed slot runs to the end of the line.
fn skip_slot(bytes: &[u8], at: usize) -> Option<usize> {
    if byte(bytes, at) != b'$' || byte(bytes, at + 1) != b'{' {
        return None;
    }
    Some(slot_close(bytes, at + 2).map_or(bytes.len(), |close| close + 1))
}

/// A comment to the script that Core's layout parser reads as a rule (LAYOUT.md §14.5) when only spaces and tabs
/// come before it on its line, or between it and the `{` that opens the `layout` body.
pub(crate) const LIVE_LAYOUT_LINE: &str = "//@mew ";

/// The [`LIVE_LAYOUT_LINE`]s between the braces of the `layout` block at `item`, each from the marker to the end of
/// its line without trailing blanks, in source order. The parser drops them as comments; whatever rewrites the block
/// keeps them, or Core loses the rules.
pub(crate) fn live_layout_lines(item: Span, source: &str) -> Vec<Span> {
    let text = item.slice(source);
    let (Some(open), Some(close)) = (text.find('{'), text.rfind('}')) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut at = item.start as usize + open + 1;
    for line in text[open + 1..close].split('\n') {
        let rest = line.trim_start_matches([' ', '\t']);
        if rest.starts_with(LIVE_LAYOUT_LINE) {
            let start = at + line.len() - rest.len();
            out.push(Span::new(start, start + rest.trim_end().len()));
        }
        at += line.len() + 1;
    }
    out
}

/// A declaration line without its comment. The rule is the legacy parser's
/// (`ugc_dsl.rs`, `strip_comment`): `//` or `#` at the line start or after a
/// blank starts a comment, unless the `#` starts a colour of 3, 6 or 8
/// hexadecimal digits. Slot interiors are program code and are skipped.
pub(crate) fn strip_decl_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(next) = skip_slot(bytes, i) {
            i = next;
            continue;
        }
        let after_blank = i == 0 || byte(bytes, i - 1).is_ascii_whitespace();
        let b = byte(bytes, i);
        if after_blank && b == b'/' && byte(bytes, i + 1) == b'/' {
            return line.get(..i).unwrap_or(line);
        }
        if after_blank && b == b'#' {
            let mut hex = 0usize;
            while byte(bytes, i + 1 + hex).is_ascii_hexdigit() {
                hex += 1;
            }
            let boundary = !byte(bytes, i + 1 + hex).is_ascii_alphanumeric();
            if !(matches!(hex, 3 | 6 | 8) && boundary) {
                return line.get(..i).unwrap_or(line);
            }
        }
        i += 1;
    }
    line
}

/// The braces of a comment-free declaration line that are not part of a
/// slot: byte offset, and whether it opens.
pub(super) fn braces(text: &str) -> Vec<(usize, bool)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(next) = skip_slot(bytes, i) {
            i = next;
            continue;
        }
        match byte(bytes, i) {
            b'{' => out.push((i, true)),
            b'}' => out.push((i, false)),
            _ => {}
        }
        i += 1;
    }
    out
}

/// Opening minus closing braces of a comment-free declaration line.
pub(super) fn brace_delta(text: &str) -> i32 {
    braces(text).iter().fold(0i32, |d, &(_, open)| d.saturating_add(if open { 1 } else { -1 }))
}

/// The span without the blanks at its ends.
pub(super) fn trim_span(source: &str, span: Span) -> Span {
    let text = span.slice(source);
    let lead = text.len() - text.trim_start().len();
    let start = span.start as usize + lead;
    Span::new(start, start + text.trim().len())
}

/// The part of a line's span that is left after the declaration-layer
/// comment is cut off.
pub(super) fn code_span(source: &str, line: Span) -> Span {
    let kept = strip_decl_comment(line.slice(source)).len();
    Span::new(line.start as usize, line.start as usize + kept)
}

/// A block read by lines (legacy blocks, `cart`, `kit`, a top-level
/// `needs { }`), cut the way the legacy parser cuts it: the head is the text
/// before the first `{`, the body ends at the `}` that balances it, and the
/// body is a list of pieces, one per line, without comments and blanks.
pub(super) struct LineBody {
    /// The head line's code before its `{`, trimmed.
    pub head: Span,
    /// Everything between the braces, as written.
    pub inner: Span,
    /// The non-empty pieces of the body, trimmed: the rest of the head line,
    /// every line in between, and the closing line up to its `}`.
    pub pieces: Vec<Span>,
    /// Code after the closing `}` on its line, trimmed; empty when there is
    /// none, as there should be.
    pub after: Span,
}

/// Cuts the block that starts on the first line of `item`. `None` when the
/// head line has no `{` outside a slot.
pub(super) fn line_body(source: &str, item: Span) -> Option<LineBody> {
    let lines = crate::lex::lines(source, item);
    let first = *lines.first()?;
    let head_code = code_span(source, first);
    let open = braces(head_code.slice(source)).into_iter().find(|&(_, opens)| opens)?.0;
    let open_at = first.start as usize + open;
    let head = trim_span(source, Span::new(first.start as usize, open_at));
    let mut pieces = Vec::new();
    let mut depth = 1u32;
    let mut inner_end = item.end as usize;
    let mut after = Span::at(item.end as usize);
    'lines: for (n, line) in lines.iter().enumerate() {
        let code = code_span(source, *line);
        let from = if n == 0 { open + 1 } else { 0 };
        let base = line.start as usize;
        for (offset, opens) in braces(code.slice(source)) {
            if offset < from {
                continue;
            }
            if opens {
                depth = depth.saturating_add(1);
                continue;
            }
            depth = depth.saturating_sub(1);
            if depth == 0 {
                push_piece(source, &mut pieces, Span::new(base + from, base + offset));
                inner_end = base + offset;
                after = trim_span(source, Span::new(base + offset + 1, code.end as usize));
                break 'lines;
            }
        }
        push_piece(source, &mut pieces, Span::new(base + from, code.end as usize));
    }
    Some(LineBody { head, inner: Span::new(open_at + 1, inner_end), pieces, after })
}

fn push_piece(source: &str, pieces: &mut Vec<Span>, span: Span) {
    let trimmed = trim_span(source, span);
    if !trimmed.is_empty() {
        pieces.push(trimmed);
    }
}
