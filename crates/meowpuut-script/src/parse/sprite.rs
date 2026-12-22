//! `sprite` items (LANGUAGE.md §3.2a, §4 rule 4, §9.4): the sprite layer.
//!
//! The head `sprite NAME SIZE` is read as words, the palette `[ … ]` is
//! program-layer text, and the body is one `PIXELROW` per line, closed by a
//! line that is only `}`.

use super::core::{Ctx, Parser};
use super::scan::RawItem;
use crate::ast::{Item, ItemKind, PixelRow, SpriteDecl};
use crate::diag::{clip, Code, Diagnostic};
use crate::lex::{self, SpriteSize, TokenKind as K};
use crate::limits;
use crate::span::{Span, Spanned};

pub(super) fn sprite(cx: &mut Ctx<'_>, raw: &RawItem) -> Option<Item> {
    cx.node(raw.head).ok()?;
    let head = raw.head;
    let text = head.slice(cx.src);
    let base = head.start as usize;
    // `sprite`, the name, the size: three words, then the palette.
    let mut words = word_spans(text).into_iter().map(|(from, to)| Span::new(base + from, base + to));
    let (_, name_span, size_span) = (words.next()?, words.next()?, words.next()?);
    let name_text = name_span.slice(cx.src);
    let size_text = size_span.slice(cx.src);
    let (size_text, size_span) = match size_text.find('[') {
        // `7x5[kit.ink]`: the size ends where the palette starts.
        Some(at) => (size_text.get(..at).unwrap_or(""), Span::new(size_span.start as usize, size_span.start as usize + at)),
        None => (size_text, size_span),
    };
    let name = cx.decl_name(name_text, name_span).ok()?;
    let Some(size) = lex::sprite_size(size_text) else {
        // The item scanner only starts a sprite on a line with a size, so
        // this is a defence, not a path a test can reach.
        cx.sink.push(
            Diagnostic::new(Code::ESpr001, size_span, "expected the sprite's size, as in `7x5`")
                .fix("write the width and height right after the name, as in `sprite snack 7x5 [kit.ink] {`."),
        );
        return None;
    };
    let palette = palette(cx, Span::new(size_span.end as usize, head.end as usize))?;
    let size_ok = check_size(cx, size, size_span);
    let rows = rows(cx, raw, size, size_ok);
    if size_ok && rows.len() != usize::from(size.h) {
        cx.sink.push(
            Diagnostic::new(
                Code::ESpr001,
                size_span,
                format!("sprite `{}` is {}x{} but has {} rows", clip(&name.name), size.w, size.h, rows.len()),
            )
            .expected(format!("{} rows of {} pixels", size.h, size.w))
            .fix("make the number of rows equal the height in the sprite's size."),
        );
    }
    let decl = SpriteDecl { name, size: Spanned::new(size, size_span), palette, rows };
    Some(Item { span: raw.span, kind: ItemKind::Sprite(decl) })
}

/// Byte ranges of the blank-separated words of a line.
fn word_spans(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices().chain(std::iter::once((text.len(), ' '))) {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(i),
            (true, Some(from)) => {
                out.push((from, i));
                start = None;
            }
            _ => {}
        }
        if out.len() == 3 {
            break;
        }
    }
    out
}

/// At most the widest host's side, and not empty (§9.4); the checker holds
/// each host to its own side (`limits::sprite_caps`).
fn check_size(cx: &mut Ctx<'_>, size: SpriteSize, at: Span) -> bool {
    let side = limits::SPRITE_SIDE_WIDE;
    if (1..=side).contains(&size.w) && (1..=side).contains(&size.h) {
        return true;
    }
    cx.sink.push(
        Diagnostic::new(Code::ESpr001, at, format!("sprite size {}x{} is out of range", size.w, size.h))
            .expected(format!("a width and height from 1 to {side}"))
            .fix(format!("draw the sprite at most {side}x{side} pixels.")),
    );
    false
}

/// `"[" expr { "," expr } "]" "{"` up to the end of the head line.
fn palette(cx: &mut Ctx<'_>, range: Span) -> Option<Vec<crate::ast::Expr>> {
    let toks = cx.lex(range, false).ok()?;
    let mut p = Parser::new(cx, toks, range);
    p.end = "the end of the line";
    let open = p.expect(K::LBracket, "`[` and the sprite's palette, as in `[kit.ink, kit.accent]`").ok()?;
    let mut entries = Vec::new();
    loop {
        entries.push(p.free_expr().ok()?);
        let comma = p.peek();
        if !p.eat(K::Comma) {
            break;
        }
        if p.at(K::RBracket) {
            p.cx.sink.push(Diagnostic::new(Code::NNrm015, comma.span, "a trailing `,` was removed"));
            break;
        }
    }
    p.close(K::RBracket, "`]`", open.span).ok()?;
    p.expect(K::LBrace, "`{` at the end of the line, to open the sprite's rows").ok()?;
    p.finish("the end of the line (each pixel row goes on a line of its own)").ok()?;
    Some(entries)
}

/// The pixel rows between the head and the line that is only `}`. Only the
/// first malformed row of a sprite is reported.
fn rows(cx: &mut Ctx<'_>, raw: &RawItem, size: SpriteSize, size_ok: bool) -> Vec<PixelRow> {
    let lines = lex::lines(cx.src, raw.span);
    let body = lines.get(1..lines.len().saturating_sub(1)).unwrap_or(&[]);
    let mut out = Vec::new();
    let mut reported = false;
    for line in body {
        let span = super::util::trim_span(cx.src, *line);
        let text = span.slice(cx.src);
        if text.is_empty() || text.starts_with("//") {
            continue;
        }
        if cx.node(span).is_err() {
            break;
        }
        let problem = match lex::pixel_row(text) {
            Some(cells) if !size_ok || cells.len() == usize::from(size.w) => {
                out.push(PixelRow { span, cells });
                continue;
            }
            Some(cells) => format!("this row is {} pixels wide; the sprite is {} wide", cells.len(), size.w),
            None => "a pixel row is only `.`, the digits `1` to `9` and the letters `a` to `f`, with no blanks".to_string(),
        };
        // The row still counts toward the height.
        out.push(PixelRow { span, cells: Vec::new() });
        if !reported {
            cx.sink.push(
                Diagnostic::new(Code::ESpr001, span, problem)
                    .expected(format!("{} characters from `.123456789abcdef`", size.w))
                    .fix("write every row with exactly as many pixels as the sprite's width."),
            );
            reported = true;
        }
    }
    out
}
