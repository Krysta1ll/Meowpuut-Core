//! Legacy declaration blocks inside an 8.0 file (LANGUAGE.md §3.1, §4):
//! lines with slots, `for`/`if` generators, `use` lines, and the raw C body
//! of a legacy shader.
//!
//! A block is cut into one piece per line exactly as the legacy parser cuts
//! it (`util::line_body`). A piece is a generator head, a generator's
//! closing `}`, a `use` line, or a legacy line; only slots and generator
//! heads are program-layer text.

use super::core::{Ctx, Parser};
use super::scan::{braceless, RawItem};
use super::util::{braces, line_body, strip_decl_comment, trim_span};
use crate::ast::{
    BlockName, DeclBlock, DeclBody, DeclLine, DeclNode, DeclSegment, Expr, GenFor, GenIf, Ident,
    Item, ItemKind, Slot,
};
use crate::diag::{clip, Code, Diagnostic};
use crate::lex::{self, Keyword, RawSegment, TokenKind as K};
use crate::limits;
use crate::span::{Span, Spanned};

pub(super) fn block(cx: &mut Ctx<'_>, raw: &RawItem, name: BlockName) -> Option<Item> {
    cx.node(raw.head).ok()?;
    let body = line_body(cx.src, raw.span)?;
    nothing_after(cx, body.after);
    let head = body.head.slice(cx.src);
    let (name_span, opacity) = match head.find('@') {
        Some(at) => {
            let start = body.head.start as usize;
            let after = trim_span(cx.src, Span::new(start + at + 1, body.head.end as usize));
            let opacity = percent(cx, after);
            (trim_span(cx.src, Span::new(start, start + at)), opacity)
        }
        None => (body.head, None),
    };
    let decl_body = if name.is_shader() && is_c_shader(body.inner.slice(cx.src)) {
        DeclBody::LegacyShader(body.inner)
    } else {
        // The pieces are taken from the end, so a generator head can push
        // the rest of its line back.
        let mut stack: Vec<Span> = body.pieces.into_iter().rev().collect();
        cx.in_layout = name == BlockName::Layout;
        let level = nodes(cx, &mut stack, 0);
        cx.in_layout = false;
        DeclBody::Lines(level.nodes)
    };
    let block = DeclBlock { name: Spanned::new(name, name_span), opacity, body: decl_body };
    Some(Item { span: raw.span, kind: ItemKind::Decl(block) })
}

/// The `PCT` of a block head (`deckShader @ 38%`): a number from 0 to 100
/// followed by `%`, parsed here once; anything else is reported and dropped.
fn percent(cx: &mut Ctx<'_>, span: Span) -> Option<Spanned<f64>> {
    let text = span.slice(cx.src);
    if text.contains("${") {
        cx.sink.push(Diagnostic::new(Code::ESlt001, span, "a slot cannot stand in a block head").fix("write the opacity as a number literal."));
        return None;
    }
    let value = text.strip_suffix('%').and_then(|n| n.parse::<f64>().ok()).filter(|v| (0.0..=100.0).contains(v) && !text.starts_with(['+', '-']));
    if value.is_none() {
        let fix = match text.trim_end_matches('%').parse::<f64>() {
            Ok(v) if (0.0..=1.0).contains(&v) && !text.ends_with('%') => format!("write `@ {}%`.", v * 100.0),
            _ => "write a percent from `0%` to `100%`, e.g. `@ 38%`.".into(),
        };
        cx.sink.push(Diagnostic::new(Code::ESyn001, span, format!("expected the block's opacity, found `{}`", clip(text))).expected("`@ 0%` to `@ 100%`").fix(fix));
    }
    value.map(|v| Spanned::new(v, span))
}

/// A block read by lines ends its line with its `}` (comments aside). The
/// legacy parser ignores what follows on a multi-line block and misreads it
/// on a one-line block; here it is an error either way (SPEC_NOTES 44).
pub(super) fn nothing_after(cx: &mut Ctx<'_>, after: Span) {
    let text = after.slice(cx.src);
    if text.is_empty() {
        return;
    }
    if text.starts_with('}') {
        cx.sink.push(
            Diagnostic::new(Code::ESyn003, after, "this `}` closes nothing")
                .expected("every `{` to have one matching `}`")
                .fix("remove the extra `}`."),
        );
        // What follows is a cascade (§12.1).
        cx.sink.seal();
        return;
    }
    cx.sink.push(
        Diagnostic::new(Code::ESyn001, after, format!("expected a line break after the block's `}}`, found `{}`", clip(text)))
            .expected("the end of the line")
            .fix("start the next item on its own line."),
    );
}

/// `float4 meowShader(` or `float4 meowCapShader(` (§4, `LEGACY_SHADER_BODY`),
/// with any blanks between the words and before the `(`.
fn is_c_shader(text: &str) -> bool {
    text.match_indices("float4").any(|(at, word)| {
        let rest = text.get(at + word.len()..).unwrap_or("");
        let name = rest.trim_start();
        if name.len() == rest.len() {
            return false;
        }
        ["meowShader", "meowCapShader"]
            .iter()
            .any(|entry| name.strip_prefix(entry).is_some_and(|after| after.trim_start().starts_with('(')))
    })
}

/// The nodes of one level and whether the level was closed by its `}`.
struct Level {
    nodes: Vec<DeclNode>,
    /// The `}` that closed a generator body.
    close: Option<Span>,
}

/// The nodes of a block body (`depth` 0) or of a generator body. Legacy
/// lines may open and close sub-blocks of their own (`artisan space { … }`);
/// only a `}` outside those closes a generator.
fn nodes(cx: &mut Ctx<'_>, stack: &mut Vec<Span>, depth: usize) -> Level {
    let mut out = Vec::new();
    let mut legacy = 0u32;
    while let Some(piece) = stack.pop() {
        if cx.over {
            break;
        }
        let text = piece.slice(cx.src);
        if depth > 0 && legacy == 0 && text.starts_with('}') {
            let start = piece.start as usize;
            let rest = trim_span(cx.src, Span::new(start + 1, piece.end as usize));
            if !rest.is_empty() {
                stack.push(rest);
            }
            return Level { nodes: out, close: Some(Span::new(start, start + 1)) };
        }
        if legacy == 0 && !cx.in_layout {
            let word = text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next().unwrap_or("");
            match word {
                "for" | "if" => {
                    if let Some(node) = generator(cx, stack, piece, word == "for", depth) {
                        out.push(node);
                    }
                    continue;
                }
                "use" => {
                    if let Some(name) = use_line(cx, piece) {
                        out.push(DeclNode::Use(name));
                    }
                    continue;
                }
                // §4 `genLine` has no `else`. Reported here; the rest of the
                // line is then read as a legacy line, so its braces still
                // balance and nothing cascades.
                "else" => {
                    let at = piece.start as usize;
                    cx.sink.push(
                        Diagnostic::new(Code::ESyn001, Span::new(at, at + 4), "a generator `if` has no `else`")
                            .expected("`for … { }` or `if … { }` generator lines")
                            .fix("write a second `if` with the negated condition."),
                    );
                }
                _ => {}
            }
        }
        // Text right after a `{` was not at a line start, so a `//` or a
        // `#` that is no colour did not start a comment there; on a line of
        // its own it would. Such a line is no line of any block.
        if strip_decl_comment(text).len() < text.len() {
            cx.sink.push(
                Diagnostic::new(Code::ESyn001, piece, "a line of a block cannot start with `//` or with a `#` that is not a colour")
                    .expected("a line of the block's own grammar, or a comment after a blank")
                    .fix("put a blank before the comment, or write the colour as `#RRGGBB`."),
            );
            continue;
        }
        // A legacy line. Inside a generator, a `}` that closes nothing on
        // this line closes the generator: the line is cut there.
        let mut kept = piece;
        let mut level = legacy;
        for (offset, opens) in braces(text) {
            if opens {
                level = level.saturating_add(1);
            } else if level > 0 {
                level -= 1;
            } else if depth > 0 {
                let at = piece.start as usize + offset;
                stack.push(Span::new(at, piece.end as usize));
                kept = trim_span(cx.src, Span::new(piece.start as usize, at));
                break;
            }
        }
        legacy = level;
        if kept.is_empty() {
            continue;
        }
        if cx.node(kept).is_err() {
            break;
        }
        if let Some(line) = decl_line(cx, kept) {
            out.push(DeclNode::Line(line));
        }
    }
    Level { nodes: out, close: None }
}

/// `for IDENT in expr .. expr {` or `if expr {`, its body, and its `}`.
fn generator(cx: &mut Ctx<'_>, stack: &mut Vec<Span>, piece: Span, is_for: bool, depth: usize) -> Option<DeclNode> {
    let text = piece.slice(cx.src);
    let start = piece.start as usize;
    let Some(open) = braces(text).into_iter().find(|&(_, opens)| opens).map(|(at, _)| start + at) else {
        // `for i in 0..3:` and an indented body: the one `E-SYN-002`.
        if !cx.braceless {
            cx.sink.push(braceless(piece));
        }
        cx.braceless = true;
        return None;
    };
    if depth >= limits::BLOCK_DEPTH {
        cx.sink.push(super::core::too_deep(piece, "this generator", limits::BLOCK_DEPTH));
        cx.over = true;
        return None;
    }
    cx.node(piece).ok()?;
    let rest = trim_span(cx.src, Span::new(open + 1, piece.end as usize));
    if !rest.is_empty() {
        stack.push(rest);
    }
    let head = gen_head(cx, Span::new(start, open), is_for);
    let level = nodes(cx, stack, depth + 1);
    let Some(close) = level.close else {
        cx.sink.push(
            Diagnostic::new(Code::ESyn003, piece, "this generator's `{` is never closed")
                .expected("a `}` that closes the generator before the block ends")
                .fix("add the missing `}` on its own line."),
        );
        return None;
    };
    let span = piece.join(close);
    match head? {
        GenHead::For { var, lo, hi } => Some(DeclNode::For(GenFor { id: cx.loop_id(), span, var, lo, hi, body: level.nodes })),
        GenHead::If(cond) => Some(DeclNode::If(GenIf { span, cond, body: level.nodes })),
    }
}

enum GenHead {
    For { var: Ident, lo: Expr, hi: Expr },
    If(Expr),
}

/// The program-layer part of a generator head, before its `{`.
fn gen_head(cx: &mut Ctx<'_>, head: Span, is_for: bool) -> Option<GenHead> {
    let toks = cx.lex(head, false).ok()?;
    let mut p = Parser::new(cx, toks, head);
    p.end = "the generator's `{`";
    let parsed = if is_for {
        (|| {
            p.expect(K::Keyword(Keyword::For), "`for`")?;
            let var = p.name("a loop variable")?;
            p.expect(K::Keyword(Keyword::In), "`in`")?;
            let lo = p.header_expr()?;
            p.expect(K::DotDot, "`..` and the end of the range (a generator runs over a range)")?;
            let hi = p.header_expr()?;
            Ok(GenHead::For { var, lo, hi })
        })()
    } else {
        p.expect(K::Keyword(Keyword::If), "`if`").and_then(|_| p.header_expr()).map(GenHead::If)
    };
    let head = parsed.ok()?;
    p.finish("`{` to open the generator's lines").ok()?;
    Some(head)
}

/// `use IDENT`
fn use_line(cx: &mut Ctx<'_>, piece: Span) -> Option<Ident> {
    cx.node(piece).ok()?;
    let toks = cx.lex(piece, false).ok()?;
    let mut p = Parser::new(cx, toks, piece);
    p.end = "the end of the line";
    p.expect(K::Keyword(Keyword::Use), "`use`").ok()?;
    let name = p.name("the name of the shader function").ok()?;
    p.finish("the end of the line after `use name`").ok()?;
    Some(name)
}

/// One legacy line: raw text with its slots parsed. `None` when a slot had
/// an error; the other slots of the line are still parsed, so each error is
/// reported.
pub(super) fn decl_line(cx: &mut Ctx<'_>, piece: Span) -> Option<DeclLine> {
    let mut segments = Vec::new();
    let mut ok = true;
    for segment in lex::scan_slots(cx.src, piece, cx.sink) {
        match segment {
            RawSegment::Raw(span) => segments.push(DeclSegment::Raw(span)),
            RawSegment::Slot { span, inner, unit } => match slot_expr(cx, span, inner) {
                Some(expr) => segments.push(DeclSegment::Slot(Slot { span, expr, unit })),
                None => ok = false,
            },
        }
    }
    ok.then_some(DeclLine { span: piece, segments })
}

fn slot_expr(cx: &mut Ctx<'_>, slot: Span, inner: Span) -> Option<Expr> {
    let toks = cx.lex(inner, false).ok()?;
    let mut p = Parser::new(cx, toks, inner);
    p.end = "the slot's `}`";
    if p.at(K::Eof) {
        p.cx.sink.push(
            Diagnostic::new(Code::ESyn001, slot, "this slot is empty")
                .expected("an expression between `${` and `}`")
                .fix("write the value inside the slot, for example `${0.5}`."),
        );
        return None;
    }
    let expr = p.free_expr().ok()?;
    p.finish("`}` to close the slot").ok()?;
    Some(expr)
}
