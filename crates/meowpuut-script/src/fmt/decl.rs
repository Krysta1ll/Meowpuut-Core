//! Declaration-layer items: legacy blocks, `cart`, `kit`, sprites. Legacy
//! text is printed as written (trimmed, comments gone); only slots and
//! generator heads, which are program code, are printed canonically. The
//! `//@mew ` lines of a `layout` block are the one exception: comments to
//! the script, but rules to Core (LAYOUT.md §14.5), so they stay as written.

use super::expr::{expr, header_expr};
use super::pad;
use crate::ast::{BlockName, DeclBlock, DeclBody, DeclLine, DeclNode, DeclSegment, EntryBlock, SpriteDecl};
use crate::parse::live_layout_lines;
use crate::span::Span;

/// The `//@mew ` lines of a `layout` block ([`live_layout_lines`]) not printed yet. Each is printed where it stood, on
/// a line of its own at the indent of the lines around it.
#[derive(Default)]
struct LiveLines {
    lines: Vec<Span>,
    next: usize,
}

impl LiveLines {
    /// Prints, at `indent`, the lines that start before `at`.
    fn before(&mut self, out: &mut String, at: usize, indent: usize, source: &str) {
        while let Some(span) = self.lines.get(self.next).filter(|span| (span.start as usize) < at) {
            pad(out, indent);
            out.push_str(span.slice(source));
            out.push('\n');
            self.next += 1;
        }
    }
}

pub(super) fn decl_block(out: &mut String, block: &DeclBlock, item: Span, source: &str) {
    out.push_str(block.name.node.canonical());
    if let Some(opacity) = &block.opacity {
        out.push_str(&format!(" @ {}%", opacity.node));
    }
    match &block.body {
        DeclBody::LegacyShader(raw) => {
            out.push_str(" {");
            out.push_str(raw.slice(source));
            out.push('}');
        }
        DeclBody::Lines(nodes) => {
            let mut live = if block.name.node == BlockName::Layout {
                LiveLines { lines: live_layout_lines(item, source), next: 0 }
            } else {
                LiveLines::default()
            };
            match nodes.as_slice() {
                [] if live.lines.is_empty() => out.push_str(" { }"),
                [DeclNode::Use(name)] if block.name.node.is_shader() => {
                    out.push_str(" { use ");
                    out.push_str(&name.name);
                    out.push_str(" }");
                }
                _ => {
                    out.push_str(" {\n");
                    node_lines(out, nodes, 1, source, &mut live, usize::MAX);
                    out.push('}');
                }
            }
        }
    }
}

/// One line per node. A legacy line that opens a sub-block of its own
/// indents the lines up to the one that closes it. The live lines that start
/// before `end` are printed among them, in source order.
fn node_lines(out: &mut String, nodes: &[DeclNode], indent: usize, source: &str, live: &mut LiveLines, end: usize) {
    let mut legacy = 0usize;
    for node in nodes {
        let start = match node {
            DeclNode::Line(line) => line.span.start,
            DeclNode::For(g) => g.span.start,
            DeclNode::If(g) => g.span.start,
            DeclNode::Use(name) => name.span.start,
        };
        live.before(out, start as usize, indent + legacy, source);
        match node {
            DeclNode::Line(line) => {
                let text = line_text(line, source);
                let (opens, closes, leading) = brace_counts(line, source);
                pad(out, indent + legacy.saturating_sub(leading));
                out.push_str(&text);
                out.push('\n');
                legacy = (legacy + opens).saturating_sub(closes);
            }
            DeclNode::For(g) => {
                pad(out, indent + legacy);
                out.push_str("for ");
                out.push_str(&g.var.name);
                out.push_str(" in ");
                header_expr(out, &g.lo);
                out.push_str("..");
                header_expr(out, &g.hi);
                gen_body(out, &g.body, indent + legacy, source, live, g.span.end as usize);
            }
            DeclNode::If(g) => {
                pad(out, indent + legacy);
                out.push_str("if ");
                header_expr(out, &g.cond);
                gen_body(out, &g.body, indent + legacy, source, live, g.span.end as usize);
            }
            DeclNode::Use(name) => {
                pad(out, indent + legacy);
                out.push_str("use ");
                out.push_str(&name.name);
                out.push('\n');
            }
        }
    }
    live.before(out, end, indent + legacy, source);
}

/// A generator body is always written over lines: the head ends with `{`
/// and the `}` stands alone, which is what the parser reads back.
fn gen_body(out: &mut String, body: &[DeclNode], indent: usize, source: &str, live: &mut LiveLines, end: usize) {
    out.push_str(" {\n");
    node_lines(out, body, indent + 1, source, live, end);
    pad(out, indent);
    out.push_str("}\n");
}

pub(super) fn line_text(line: &DeclLine, source: &str) -> String {
    let mut text = String::new();
    for segment in &line.segments {
        match segment {
            DeclSegment::Raw(span) => text.push_str(span.slice(source)),
            DeclSegment::Slot(slot) => {
                text.push_str("${");
                expr(&mut text, &slot.expr);
                text.push('}');
                if let Some(unit) = &slot.unit {
                    text.push_str(unit.node.suffix());
                }
            }
        }
    }
    text
}

/// Braces in the raw text of a line (slots are program code and do not
/// count): how many open, how many close, how many close before any text.
fn brace_counts(line: &DeclLine, source: &str) -> (usize, usize, usize) {
    let (mut opens, mut closes, mut leading) = (0usize, 0usize, 0usize);
    let mut at_start = true;
    for segment in &line.segments {
        let DeclSegment::Raw(span) = segment else {
            at_start = false;
            continue;
        };
        for c in span.slice(source).chars() {
            match c {
                '{' => opens += 1,
                '}' => closes += 1,
                _ => {}
            }
            if at_start && c == '}' {
                leading += 1;
            } else if !c.is_whitespace() {
                at_start = false;
            }
        }
    }
    (opens, closes, leading)
}

/// `cart { }` or `kit { }`. `needs`, when given, is the inferred value of
/// the `needs` entry: it replaces the first one written (later ones go), or
/// becomes the first entry; an empty value removes the entry.
pub(super) fn entry_block(out: &mut String, keyword: &str, block: &EntryBlock, needs: Option<&str>) {
    out.push_str(keyword);
    let mut lines: Vec<String> = Vec::new();
    let mut replaced = false;
    for entry in &block.entries {
        match needs {
            Some(caps) if entry.key.name == "needs" => {
                if !replaced && !caps.is_empty() {
                    lines.push(entry_line("needs", caps));
                }
                replaced = true;
            }
            _ => lines.push(entry_line(&entry.key.name, &entry.spelling)),
        }
    }
    if let Some(caps) = needs.filter(|caps| !replaced && !caps.is_empty()) {
        lines.insert(0, entry_line("needs", caps));
    }
    if lines.is_empty() {
        out.push_str(" { }");
        return;
    }
    out.push_str(" {\n");
    for line in lines {
        pad(out, 1);
        out.push_str(&line);
        out.push('\n');
    }
    out.push('}');
}

fn entry_line(key: &str, value: &str) -> String {
    if value.is_empty() {
        format!("{key}:")
    } else {
        format!("{key}: {value}")
    }
}

pub(super) fn sprite(out: &mut String, s: &SpriteDecl) {
    out.push_str("sprite ");
    out.push_str(&s.name.name);
    out.push_str(&format!(" {}x{} [", s.size.node.w, s.size.node.h));
    for (i, entry) in s.palette.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        expr(out, entry);
    }
    out.push_str("] {\n");
    for row in &s.rows {
        pad(out, 1);
        out.extend(row.cells.iter().map(|&cell| match cell {
            0 => '.',
            n => char::from(b'0' + n.min(9)),
        }));
        out.push('\n');
    }
    out.push('}');
}
