//! A read-only index of the legacy-block lines of one source, with the
//! positions the studio's span patches need (S0, CORE_API C4/C5).
//!
//! Everything the studio writes is a [`Patch`] on the bytes the parser gave
//! spans for, so what it does not touch (comments, blanks, order, the AI
//! recipe's remarks) stays byte-identical. Nothing here re-prints the tree.

use super::ownership::entries;
use crate::ast::{BlockName, DeclBody, File, ItemKind};
use crate::span::Span;

/// One replacement of the original bytes. Patches of one edit never overlap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Patch {
    pub at: Span,
    pub text: String,
}

/// One whitespace-separated token of a line body (`${…}` slots are one token).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tok {
    pub span: Span,
}

impl Tok {
    pub(crate) fn text<'s>(&self, src: &'s str) -> &'s str {
        self.span.slice(src)
    }
}

/// A single-line entry of a legacy block.
#[derive(Clone, Debug)]
pub(crate) struct LineInfo {
    pub block: BlockName,
    /// The word before `:`, else the first word (`keys`, `style`, `place`).
    pub key: String,
    /// The code of the line, without a trailing comment.
    pub span: Span,
    /// The text between the head's `:` and the end of the code, as tokens.
    pub body: Vec<Tok>,
    /// The tokens of the head (before the first `:`), `place slot=1.2` → 2.
    pub head: Vec<Tok>,
}

pub(crate) struct BlockInfo {
    pub name: BlockName,
    pub item: usize,
    /// Offset of the closing `}`, `None` when the block closes on its head line.
    pub close: Option<usize>,
    pub lines: Vec<LineInfo>,
}

pub(crate) struct Index {
    pub blocks: Vec<BlockInfo>,
}

pub(crate) fn tokens(src: &str, span: Span) -> Vec<Tok> {
    let text = span.slice(src);
    let base = span.start as usize;
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i] as char).is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        let mut depth = 0u32;
        while i < bytes.len() {
            let c = bytes[i] as char;
            if c == '{' && (depth > 0 || (start < i && bytes[i - 1] == b'$')) {
                depth += 1;
            } else if c == '}' && depth > 0 {
                depth -= 1;
            } else if c.is_ascii_whitespace() && depth == 0 {
                break;
            }
            i += 1;
        }
        out.push(Tok { span: Span::new(base + start, base + i) });
    }
    out
}

/// The index of `file`; `src` is the text it was parsed from.
pub(crate) fn index(file: &File, src: &str) -> Index {
    let mut blocks = Vec::new();
    for (item_idx, item) in file.items.iter().enumerate() {
        let ItemKind::Decl(block) = &item.kind else { continue };
        let name = block.name.node;
        let text = item.span.slice(src);
        let close = text.rfind('}').map(|at| item.span.start as usize + at);
        let mut lines = Vec::new();
        if let DeclBody::Lines(nodes) = &block.body {
            for e in entries(name, nodes, src) {
                if e.nodes.start() != e.nodes.end() {
                    continue;
                }
                let span = e.span;
                let colon = span.slice(src).find(':');
                let (head_span, body_span) = match colon {
                    Some(c) => {
                        let s = span.start as usize;
                        (Span::new(s, s + c), Span::new(s + c + 1, span.end as usize))
                    }
                    None => (span, Span::at(span.end as usize)),
                };
                lines.push(LineInfo {
                    block: name,
                    key: e.key,
                    span,
                    head: tokens(src, head_span),
                    body: tokens(src, body_span),
                });
            }
        }
        blocks.push(BlockInfo { name, item: item_idx, close, lines });
    }
    Index { blocks }
}

impl Index {
    pub(crate) fn block(&self, name: BlockName) -> Option<&BlockInfo> {
        self.blocks.iter().find(|b| b.name == name)
    }

    pub(crate) fn line(&self, name: BlockName, key: &str) -> Option<&LineInfo> {
        self.block(name)?.lines.iter().find(|l| l.key == key)
    }
}

/// `patches` applied to `src`, or `None` when two overlap or one lies outside.
pub fn apply_patches(src: &str, patches: &[Patch]) -> Option<String> {
    let mut sorted: Vec<&Patch> = patches.iter().collect();
    sorted.sort_by_key(|p| (p.at.start, p.at.end));
    let mut out = String::with_capacity(src.len());
    let mut at = 0usize;
    for p in sorted {
        let (s, e) = (p.at.start as usize, p.at.end as usize);
        if s < at || e > src.len() || !src.is_char_boundary(s) || !src.is_char_boundary(e) {
            return None;
        }
        out.push_str(&src[at..s]);
        out.push_str(&p.text);
        at = e;
    }
    out.push_str(&src[at..]);
    Some(out)
}

/// The patches that undo `patches` on the text they produce, plus the spans
/// the written text covers in that new text.
pub(crate) fn invert(src: &str, patches: &[Patch]) -> (Vec<Patch>, Vec<Span>) {
    let mut sorted: Vec<&Patch> = patches.iter().collect();
    sorted.sort_by_key(|p| (p.at.start, p.at.end));
    let mut shift: i64 = 0;
    let mut inverse = Vec::new();
    let mut written = Vec::new();
    for p in sorted {
        let start = (i64::from(p.at.start) + shift).max(0) as usize;
        let new_end = start + p.text.len();
        inverse.push(Patch { at: Span::new(start, new_end), text: p.at.slice(src).to_string() });
        written.push(Span::new(start, new_end));
        shift += p.text.len() as i64 - p.at.len() as i64;
    }
    (inverse, written)
}
