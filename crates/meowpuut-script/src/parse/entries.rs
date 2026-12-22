//! `cart { }`, `kit { }` and a misplaced top-level `needs` (LANGUAGE.md
//! §3.1, §4 `cartBlock`, §9.2, §9.3, §13 `N-NRM-019`).
//!
//! These are declaration-layer blocks: read by lines, with the legacy comment
//! rule, and `key: words` entries separated by line breaks or `;`. The parser reads each value once. The checker applies the host domain.

use super::core::Ctx;
use super::scan::RawItem;
use super::util::{code_span, line_body, strip_decl_comment, trim_span};
use crate::ast::{CartValue, Entry, EntryBlock, Ident, Item, ItemKind};
use crate::diag::{clip, Code, Diagnostic};
use crate::lex;
use crate::span::Span;

/// A `cart { }` or `kit { }` block.
pub(super) fn block(cx: &mut Ctx<'_>, raw: &RawItem, kit: bool) -> Option<Item> {
    cx.node(raw.head).ok()?;
    let body = line_body(cx.src, raw.span)?;
    super::decl::nothing_after(cx, body.after);
    let mut entries = Vec::new();
    for piece in body.pieces {
        for part in split_semicolons(cx.src, piece) {
            if let Some(found) = entry(cx, part, kit) {
                entries.push(found);
            }
        }
    }
    let block = EntryBlock { entries };
    let kind = if kit { ItemKind::Kit(block) } else { ItemKind::Cart(block) };
    Some(Item { span: raw.span, kind })
}

/// The `;`-separated parts of one piece, trimmed, without empty ones.
pub(super) fn split_semicolons(source: &str, piece: Span) -> Vec<Span> {
    let mut out = Vec::new();
    let mut from = piece.start as usize;
    let text = piece.slice(source);
    let ends = text.match_indices(';').map(|(at, _)| at).chain(std::iter::once(text.len()));
    for at in ends {
        let part = trim_span(source, Span::new(from, piece.start as usize + at));
        if !part.is_empty() {
            out.push(part);
        }
        from = piece.start as usize + at + 1;
    }
    out
}

/// `IDENT ":" WORDS`
fn entry(cx: &mut Ctx<'_>, part: Span, kit: bool) -> Option<Entry> {
    cx.node(part).ok()?;
    let text = part.slice(cx.src);
    let start = part.start as usize;
    let key = text.find(':').map(|colon| (trim_span(cx.src, Span::new(start, start + colon)), colon));
    match key {
        Some((key, colon)) if lex::is_ident(key.slice(cx.src)) => {
            let value = trim_span(cx.src, Span::new(start + colon + 1, part.end as usize));
            let name = key.slice(cx.src);
            let spelling = value_text(cx.src, value);
            let parsed = if kit { kit_value(name, &spelling) } else { CartValue::cart(&spelling) };
            Some(Entry { key: Ident::new(name, key), value, spelling, parsed })
        }
        _ => {
            cx.sink.push(
                Diagnostic::new(Code::ESyn001, part, format!("expected `key: value`, found `{}`", clip(text)))
                    .expected("a key, `:` and its value, as in `rate: 30`")
                    .fix("write each entry as `key: value` on its own line or after a `;`."),
            );
            None
        }
    }
}

/// A top-level `needs: a, b` or `needs { a b }`, as the `needs` entry it
/// becomes inside `cart { }` (`N-NRM-019`; the parser does the move).
pub(super) fn needs(cx: &mut Ctx<'_>, raw: &RawItem) -> Option<Entry> {
    cx.node(raw.head).ok()?;
    let head = code_span(cx.src, raw.head);
    let text = head.slice(cx.src);
    let lead = text.len() - text.trim_start().len();
    let key_start = head.start as usize + lead;
    let key = Span::new(key_start, key_start + "needs".len());
    let value = if text.contains('{') {
        let body = line_body(cx.src, raw.span)?;
        super::decl::nothing_after(cx, body.after);
        match (body.pieces.first(), body.pieces.last()) {
            (Some(first), Some(last)) => first.join(*last),
            _ => Span::at(body.inner.start as usize),
        }
    } else {
        let colon = text.find(':').map_or(text.len(), |at| at + 1);
        trim_span(cx.src, Span::new(head.start as usize + colon, head.end as usize))
    };
    let spelling = value_text(cx.src, value);
    // The move is lossless only for what a `needs` value can be: names
    // separated by blanks or commas. Anything else (a `;`, a brace) would
    // read back differently inside `cart { }`.
    if let Some(bad) = spelling.chars().find(|&c| !(c.is_ascii_alphanumeric() || c == '_' || c == ',' || c == ' ')) {
        cx.sink.push(
            Diagnostic::new(Code::ESyn001, value, format!("unexpected `{bad}` in a top-level `needs`"))
                .expected("capability names separated by blanks or commas, as in `needs: draw kit`")
                .fix("move the line into `cart { }` as `needs: draw kit`."),
        );
        return None;
    }
    cx.sink.push(Diagnostic::new(Code::NNrm019, key, "a top-level `needs` was moved into `cart { }`"));
    let parsed = CartValue::cart(&spelling);
    Some(Entry { key: Ident::new("needs", key), value, spelling, parsed })
}

/// The canonical text of an entry's value: comments removed line by line and
/// blanks folded to one space. A value is one line except for a top-level
/// `needs { … }` written over several lines.
fn value_text(source: &str, span: Span) -> String {
    let mut words: Vec<&str> = Vec::new();
    for line in lex::lines(source, span) {
        words.extend(strip_decl_comment(line.slice(source)).split_whitespace());
    }
    words.join(" ")
}

fn kit_value(name: &str, text: &str) -> CartValue {
    use crate::host::{kit::kit_token, KitType};
    match kit_token(name).map(|t| t.ty) {
        Some(KitType::Color) => {
            let color = |s: &str| s.trim().strip_prefix('#')
                .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit())).and_then(lex::rgba_of);
            let pair = match text.split_once('/') {
                Some((a, b)) => color(a).zip(color(b)).map(|(a, b)| (a, Some(b))),
                None => color(text).map(|a| (a, None)),
            };
            pair.map_or(CartValue::Invalid, |(light, dark)| CartValue::Colors { light, dark })
        }
        Some(KitType::Points) => text.strip_suffix("pt").unwrap_or(text).parse::<f64>()
            .ok().filter(|n| n.is_finite()).map_or(CartValue::Invalid, CartValue::Points),
        _ => CartValue::Words(text.split_whitespace().map(str::to_owned).collect()),
    }
}

/// Canonical declaration spelling stored on the parsed entry.
pub fn entry_text(_source: &str, entry: &Entry) -> String {
    entry.spelling.clone()
}
