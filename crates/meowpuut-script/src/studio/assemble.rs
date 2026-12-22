//! Builds one script from items and legacy-block entries of several parsed
//! sources, copying text only by parser spans and recording where every
//! copied byte came from.

use super::ownership::{entries, node_span, Entry};
use super::Component;
use crate::ast::{BlockName, DeclBody, File, Item, ItemKind};
use crate::parse::live_layout_lines;
use crate::span::Span;

/// `out[at .. at + len]` is `sources[origin][from .. from + len]`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seg {
    pub at: u32,
    pub len: u32,
    pub origin: usize,
    pub from: u32,
}

/// One input: its text, its tree and the component it speaks for (the
/// neutral base speaks for none).
pub(crate) struct Source<'a> {
    pub text: &'a str,
    pub file: &'a File,
    pub component: Option<Component>,
}

#[derive(Default)]
pub(crate) struct Assembler {
    pub out: String,
    pub segs: Vec<Seg>,
}

impl Assembler {
    pub fn raw(&mut self, text: &str) {
        self.out.push_str(text);
    }

    pub fn copy(&mut self, origin: usize, text: &str, span: Span) {
        let at = u32::try_from(self.out.len()).expect("an assembled script fits u32 offsets");
        self.out.push_str(span.slice(text));
        self.segs.push(Seg { at, len: span.end - span.start, origin, from: span.start });
    }

    /// The source and offset range a span of the output was copied from;
    /// `None` when it starts in text the assembler wrote itself.
    pub fn origin_of(&self, span: Span) -> Option<(usize, Span)> {
        let seg = self.segs.iter().find(|s| s.at <= span.start && span.start < s.at + s.len.max(1))?;
        let start = seg.from + (span.start - seg.at);
        let end = seg.from + (span.end.min(seg.at + seg.len) - seg.at).max(span.start - seg.at);
        Some((seg.origin, Span { start, end }))
    }
}

/// Which entries of a source's block go into the result.
pub(crate) type Keep<'k> = &'k dyn Fn(usize, &Entry) -> bool;

/// Writes `header` (copied from source `header_from`), then every non-block
/// item of every source in order, then each legacy block name once with the
/// kept entries of all sources (first-seen order of names), so no block is
/// written twice (a second `palette light` would replace the first in the
/// legacy reader).
pub(crate) fn assemble(sources: &[Source<'_>], header_from: usize, keep: Keep<'_>, skip_item: &dyn Fn(usize, &Item) -> bool) -> Assembler {
    let mut a = Assembler::default();
    let h = &sources[header_from];
    a.copy(header_from, h.text, h.file.header.span);
    a.raw("\n");
    for (i, s) in sources.iter().enumerate() {
        for item in &s.file.items {
            if matches!(item.kind, ItemKind::Decl(_)) || skip_item(i, item) {
                continue;
            }
            a.raw("\n");
            a.copy(i, s.text, item.span);
            a.raw("\n");
        }
    }
    let mut names: Vec<BlockName> = Vec::new();
    for s in sources {
        for item in &s.file.items {
            if let ItemKind::Decl(b) = &item.kind {
                if !names.contains(&b.name.node) {
                    names.push(b.name.node);
                }
            }
        }
    }
    for name in names {
        block(&mut a, sources, name, keep);
    }
    a
}

fn block(a: &mut Assembler, sources: &[Source<'_>], name: BlockName, keep: Keep<'_>) {
    let mut opacity = None;
    // (source, span, a `use` line whose span is the name only)
    let mut parts: Vec<(usize, Span, bool)> = Vec::new();
    for (i, s) in sources.iter().enumerate() {
        for item in &s.file.items {
            let ItemKind::Decl(b) = &item.kind else { continue };
            if b.name.node != name {
                continue;
            }
            match &b.body {
                // A shader body is owned whole (`line_owner(_, "")`).
                DeclBody::LegacyShader(_) => {
                    if keep(i, &Entry { owner: super::line_owner(name, ""), nodes: 0..=0, span: item.span, key: String::new() }) {
                        a.raw("\n");
                        a.copy(i, s.text, item.span);
                        a.raw("\n");
                    }
                }
                DeclBody::Lines(nodes) => {
                    let kept: Vec<Entry> = entries(name, nodes, s.text).into_iter().filter(|e| keep(i, e)).collect();
                    if !kept.is_empty() && b.opacity.is_some() {
                        opacity = b.opacity.as_ref().map(|o| o.node);
                    }
                    let mut mine: Vec<(Span, bool)> = Vec::new();
                    for e in kept {
                        for n in e.nodes.clone() {
                            mine.push((node_span(&nodes[n]), matches!(nodes[n], crate::ast::DeclNode::Use(_))));
                        }
                    }
                    // The `//@mew ` lines are no nodes, but they are layout rules all the same, owned as every
                    // layout line is; without them Core would lose the rules.
                    if name == BlockName::Layout
                        && keep(i, &Entry { owner: super::line_owner(name, ""), nodes: 0..=0, span: item.span, key: String::new() })
                    {
                        mine.extend(live_layout_lines(item.span, s.text).into_iter().map(|span| (span, false)));
                        mine.sort_by_key(|(span, _)| span.start);
                    }
                    parts.extend(mine.into_iter().map(|(span, is_use)| (i, span, is_use)));
                }
            }
        }
    }
    if parts.is_empty() {
        return;
    }
    a.raw("\n");
    a.raw(name.canonical());
    if let Some(pct) = opacity {
        a.raw(&format!(" @ {pct}%"));
    }
    a.raw(" {\n");
    for (i, span, is_use) in parts {
        a.raw(if is_use { "  use " } else { "  " });
        a.copy(i, sources[i].text, span);
        a.raw("\n");
    }
    a.raw("}\n");
}
