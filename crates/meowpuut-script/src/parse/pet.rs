//! The pet-host items (PET_OUTFIT §2.2, §3.2). Blocks are read by lines like
//! `cart { }`: `key: words` entries with `${…}` slots. A `panel` has such
//! lines first, then program statements up to its closing `}`. `seam` and
//! `pin` are one line each.

use super::core::{Ctx, Parser};
use super::decl::{decl_line, nothing_after};
use super::entries::split_semicolons;
use super::scan::RawItem;
use super::util::{code_span, line_body, trim_span};
use crate::ast::{Block, EdgeRef, Ident, Item, ItemKind, PanelDecl, PetBlock, PetEntry, PetItem, PinDecl, SeamDecl};
use crate::diag::{clip, Code, Diagnostic};
use crate::lex::{self, ItemStart, PetHead, TokenKind as K};
use crate::span::{Span, Spanned};

/// The declaration lines a `panel` may start with.
pub const PANEL_KEYS: [&str; 4] = ["region", "inside", "cloth", "place"];

pub(super) fn item(cx: &mut Ctx<'_>, raw: &RawItem, start: ItemStart) -> Option<Item> {
    cx.node(raw.head).ok()?;
    let kind = match start {
        ItemStart::Pet(PetHead::Panel) => PetItem::Panel(panel(cx, raw)?),
        ItemStart::Pet(head) => PetItem::Block(block(cx, raw, head)?),
        ItemStart::Seam => PetItem::Seam(seam(cx, raw)?),
        ItemStart::Pin => PetItem::Pin(pin(cx, raw)?),
        _ => return None,
    };
    Some(Item { span: raw.span, kind: ItemKind::Pet(kind) })
}

fn block(cx: &mut Ctx<'_>, raw: &RawItem, head: PetHead) -> Option<PetBlock> {
    let body = line_body(cx.src, raw.span)?;
    nothing_after(cx, body.after);
    let word = head.word();
    let head_span = Span::new(body.head.start as usize, body.head.start as usize + word.len());
    let rest = trim_span(cx.src, Span::new(head_span.end as usize, body.head.end as usize));
    let name = (!rest.is_empty()).then(|| Ident::new(rest.slice(cx.src), rest));
    let mut entries = Vec::new();
    for piece in body.pieces {
        for part in split_semicolons(cx.src, piece) {
            if let Some(e) = entry(cx, part) {
                entries.push(e);
            }
        }
    }
    Some(PetBlock { head: Spanned::new(head, head_span), name, entries })
}

/// `IDENT ":" WORDS`, the value cut into raw text and slots.
fn entry(cx: &mut Ctx<'_>, part: Span) -> Option<PetEntry> {
    cx.node(part).ok()?;
    let text = part.slice(cx.src);
    let start = part.start as usize;
    let key = text.find(':').map(|colon| (trim_span(cx.src, Span::new(start, start + colon)), colon));
    match key {
        Some((key, colon)) if lex::is_ident(key.slice(cx.src)) => {
            let value = trim_span(cx.src, Span::new(start + colon + 1, part.end as usize));
            let line = decl_line(cx, value)?;
            Some(PetEntry { key: Ident::new(key.slice(cx.src), key), value: line })
        }
        _ => {
            cx.sink.push(
                Diagnostic::new(Code::ESyn001, part, format!("expected `key: value`, found `{}`", clip(text)))
                    .expected("a key, `:` and its value, as in `response: knit`")
                    .fix("write each entry as `key: value` on its own line or after a `;`."),
            );
            None
        }
    }
}

/// Whether a body line is one of the panel's declaration lines.
fn panel_key(text: &str) -> bool {
    text.split_once(':').is_some_and(|(key, _)| PANEL_KEYS.contains(&key.trim()))
}

fn panel(cx: &mut Ctx<'_>, raw: &RawItem) -> Option<PanelDecl> {
    let body = line_body(cx.src, raw.span)?;
    nothing_after(cx, body.after);
    let (name, edges) = panel_head(cx, body.head)?;
    let mut entries = Vec::new();
    let mut first_stmt = None;
    for piece in &body.pieces {
        let text = piece.slice(cx.src);
        match first_stmt {
            None if panel_key(text) => {
                if let Some(e) = entry(cx, *piece) {
                    entries.push(e);
                }
            }
            None => first_stmt = Some(*piece),
            Some(_) if panel_key(text) => {
                cx.sink.push(
                    Diagnostic::new(Code::ESyn001, *piece, format!("`{}` comes after a statement", clip(text)))
                        .expected("`region`, `inside`, `cloth` and `place` before the panel's first statement")
                        .fix("move the line to the top of the panel."),
                );
                return None;
            }
            Some(_) => {}
        }
    }
    let open = Span::new(body.inner.start as usize - 1, body.inner.start as usize);
    let close_end = body.inner.end as usize + 1;
    let body = match first_stmt {
        None => Block { span: Span::new(open.start as usize, close_end), stmts: Vec::new() },
        Some(first) => {
            let range = Span::new(first.start as usize, close_end);
            let toks = cx.lex(range, false).ok()?;
            let mut p = Parser::new(cx, toks, range);
            p.end = "the panel's `}`";
            p.panel_body(open).ok()?
        }
    };
    Some(PanelDecl { name, edges, entries, body })
}

/// `panel NAME "(" IDENT { "," IDENT } ")"`
fn panel_head(cx: &mut Ctx<'_>, head: Span) -> Option<(Ident, Vec<Ident>)> {
    let toks = cx.lex(head, false).ok()?;
    let mut p = Parser::new(cx, toks, head);
    p.end = "`{` to open the panel";
    let parsed = (|| -> super::core::PResult<(Ident, Vec<Ident>)> {
        let word = p.name("`panel`")?;
        debug_assert_eq!(word.name, "panel");
        let name = p.name("the panel's name")?;
        let open = p.expect(K::LParen, "`(` and the panel's edge names")?;
        let mut edges = Vec::new();
        while !p.at(K::RParen) {
            edges.push(p.name("an edge name")?);
            if !p.eat(K::Comma) {
                break;
            }
        }
        p.close(K::RParen, "`)`", open.span)?;
        p.finish("`{` after the edge names")?;
        Ok((name, edges))
    })();
    parsed.ok()
}

/// The blank-separated words of a one-line item without its comment, with
/// their spans.
fn words<'s>(cx: &Ctx<'s>, line: Span) -> Vec<(Span, &'s str)> {
    let code = code_span(cx.src, line);
    let base = code.start as usize;
    let text = code.slice(cx.src);
    let mut out = Vec::new();
    let mut from = None;
    for (at, c) in text.char_indices().chain(std::iter::once((text.len(), ' '))) {
        match (c.is_whitespace(), from) {
            (false, None) => from = Some(at),
            (true, Some(f)) => {
                out.push((Span::new(base + f, base + at), text.get(f..at).unwrap_or("")));
                from = None;
            }
            _ => {}
        }
    }
    out
}

/// `panel.edge` as one word.
fn edge_ref(cx: &mut Ctx<'_>, span: Span, word: &str) -> Option<EdgeRef> {
    let parsed = word.split_once('.').filter(|(p, e)| lex::is_ident(p) && lex::is_ident(e));
    match parsed {
        Some((panel, edge)) => {
            let start = span.start as usize;
            let dot = start + panel.len();
            Some(EdgeRef {
                panel: Ident::new(panel, Span::new(start, dot)),
                edge: Ident::new(edge, Span::new(dot + 1, span.end as usize)),
            })
        }
        None => {
            cx.sink.push(
                Diagnostic::new(Code::ESyn001, span, format!("expected `panel.edge`, found `{}`", clip(word)))
                    .expected("a panel name, `.` and one of its edge names, as in `back.hem`"),
            );
            None
        }
    }
}

fn shape_error(cx: &mut Ctx<'_>, line: Span, expected: &str) {
    cx.sink.push(
        Diagnostic::new(Code::ESyn001, trim_span(cx.src, line), format!("this line is not {expected}"))
            .expected(expected.to_string()),
    );
}

/// `seam a.e ~ b.f [gather g] [flip]`
fn seam(cx: &mut Ctx<'_>, raw: &RawItem) -> Option<SeamDecl> {
    const SHAPE: &str = "`seam a.edge ~ b.edge [gather 1..2] [flip]`";
    let ws: Vec<(Span, String)> = words(cx, raw.head).into_iter().map(|(s, w)| (s, w.to_string())).collect();
    let (Some((a_span, a)), Some((_, tilde)), Some((b_span, b))) = (ws.get(1), ws.get(2), ws.get(3)) else {
        shape_error(cx, raw.head, SHAPE);
        return None;
    };
    if tilde != "~" {
        shape_error(cx, raw.head, SHAPE);
        return None;
    }
    let a = edge_ref(cx, *a_span, a)?;
    let b = edge_ref(cx, *b_span, b)?;
    let mut gather = None;
    let mut flip = false;
    let mut i = 4;
    while let Some((span, w)) = ws.get(i) {
        match w.as_str() {
            "flip" if !flip => flip = true,
            "gather" if gather.is_none() => {
                let Some((g_span, g)) = ws.get(i + 1) else {
                    shape_error(cx, raw.head, SHAPE);
                    return None;
                };
                let Some(value) = g.parse::<f64>().ok().filter(|v| v.is_finite()) else {
                    cx.sink.push(
                        Diagnostic::new(Code::ESyn001, *g_span, format!("expected a number after `gather`, found `{}`", clip(g)))
                            .expected("a number from 1 to 2, as in `gather 1.2`"),
                    );
                    return None;
                };
                gather = Some(Spanned::new(value, span.join(*g_span)));
                i += 1;
            }
            _ => {
                shape_error(cx, *span, SHAPE);
                return None;
            }
        }
        i += 1;
    }
    Some(SeamDecl { a, b, gather, flip })
}

/// `pin a.e to Bone`
fn pin(cx: &mut Ctx<'_>, raw: &RawItem) -> Option<PinDecl> {
    const SHAPE: &str = "`pin panel.edge to Bone`";
    let ws: Vec<(Span, String)> = words(cx, raw.head).into_iter().map(|(s, w)| (s, w.to_string())).collect();
    let (Some((e_span, e)), Some((_, to)), Some((bone_span, bone)), None) = (ws.get(1), ws.get(2), ws.get(3), ws.get(4)) else {
        shape_error(cx, raw.head, SHAPE);
        return None;
    };
    if to != "to" || !lex::is_ident(bone) {
        shape_error(cx, raw.head, SHAPE);
        return None;
    }
    let edge = edge_ref(cx, *e_span, e)?;
    Some(PinDecl { edge, bone: Ident::new(bone.clone(), *bone_span) })
}
