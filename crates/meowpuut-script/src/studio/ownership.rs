//! STUDIO_V2 §4.3 rules 1 and 2a: a component's header names its host and
//! the script holds only the component's sections (`E-STU-001`).

use super::{item_owner, line_key, line_owner, Component};
use crate::ast::{BlockName, DeclBody, DeclNode, File, ItemKind};
use crate::diag::{Code, Diagnostic};
use crate::span::Span;

/// One owned unit of a legacy block body: a line together with the lines of
/// a sub-block it opens (`artisan space {` … `}`), a generator, or a `use`.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub owner: Component,
    /// The block's nodes `[first, last]` this entry covers.
    pub nodes: std::ops::RangeInclusive<usize>,
    pub span: Span,
    pub key: String,
}

pub(crate) fn node_span(node: &DeclNode) -> Span {
    match node {
        DeclNode::Line(l) => l.span,
        DeclNode::For(g) => g.span,
        DeclNode::If(g) => g.span,
        DeclNode::Use(name) => name.span,
    }
}

/// The entries of a `Lines` body, each with the piece that owns it.
pub(crate) fn entries(block: BlockName, nodes: &[DeclNode], source: &str) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let mut depth = 0usize;
    for (i, node) in nodes.iter().enumerate() {
        let (opens, closes) = match node {
            DeclNode::Line(line) => braces(line, source),
            _ => (0, 0),
        };
        if depth > 0 {
            let last = out.last_mut().expect("a continuation line follows its opener");
            last.nodes = *last.nodes.start()..=i;
            last.span = last.span.join(node_span(node));
        } else {
            let key = match node {
                DeclNode::Line(line) => line_key(line, source).to_string(),
                _ => String::new(),
            };
            out.push(Entry { owner: line_owner(block, &key), nodes: i..=i, span: node_span(node), key });
        }
        depth = (depth + opens).saturating_sub(closes);
    }
    out
}

fn braces(line: &crate::ast::DeclLine, source: &str) -> (usize, usize) {
    let mut n = (0, 0);
    for seg in &line.segments {
        if let crate::ast::DeclSegment::Raw(span) = seg {
            for c in span.slice(source).chars() {
                match c {
                    '{' => n.0 += 1,
                    '}' => n.1 += 1,
                    _ => {}
                }
            }
        }
    }
    n
}

/// The `E-STU-001` diagnostics of `file` as `component`; empty when it may
/// hold everything it holds.
pub fn check(file: &File, source: &str, component: Component) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let host = component.host();
    let declared = file.header.host.as_ref().map(|h| h.node);
    if file.header.version.is_none() || declared.map_or(host != crate::host::HostId::DEFAULT, |d| d != host) {
        let span = file.header.host.as_ref().map_or(file.header.span, |h| h.span);
        out.push(
            Diagnostic::new(Code::EStu001, span, format!("component `{}` is a `@meow 8.0 for {}` program", component.id(), host.id()))
                .fix(format!("write the header `@meow 8.0 for {}`.", host.id())),
        );
    }
    for item in &file.items {
        let foreign = |owner: Component, what: String, span: Span| {
            Diagnostic::new(Code::EStu001, span, format!("{what} belongs to component `{}`, not `{}`", owner.id(), component.id()))
                .fix(format!("remove it here; it is written in the `{}` component.", owner.id()))
        };
        match &item.kind {
            ItemKind::Decl(block) if component.is_theme_piece() => {
                let name = block.name.node;
                match &block.body {
                    DeclBody::LegacyShader(_) => {
                        let owner = line_owner(name, "");
                        if owner != component {
                            out.push(foreign(owner, format!("`{}`", name.canonical()), item.span));
                        }
                    }
                    DeclBody::Lines(nodes) => {
                        for e in entries(name, nodes, source) {
                            if e.owner != component {
                                let what = if e.key.is_empty() {
                                    format!("this `{}` line", name.canonical())
                                } else {
                                    format!("`{}.{}`", name.canonical(), e.key)
                                };
                                out.push(foreign(e.owner, what, e.span));
                            }
                        }
                    }
                }
            }
            kind => {
                let Some(owner) = item_owner(kind) else { continue };
                let applies = match owner {
                    Component::Kit => component != Component::Kit,
                    // A theme's `view backdrop`/`overlay`: whole-theme or deck.
                    _ => component.is_theme_piece() && owner != component,
                };
                if applies {
                    let what = match kind {
                        ItemKind::Kit(_) => "`kit { }`".to_string(),
                        _ => "this `view`".to_string(),
                    };
                    out.push(foreign(owner, what, item.span));
                }
            }
        }
    }
    out
}
