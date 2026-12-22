//! The declaration layer inside an 8.0 file (§3.1, §4 rule 5, §8.4a,
//! §10.6): `use` placement, C shader bodies, generators and slots.

use super::scope::{LocalKind, Place, Walk};
use super::slotpos;
use super::types::display;
use super::Cx;
use super::slotpos::SlotKind;
use crate::ast::{BinOp, BlockName, DeclBlock, DeclBody, DeclLine, DeclNode, DeclSegment, Expr, ExprKind, ItemKind, Slot, SlotUnit, UnOp};
use crate::span::Span;
use crate::diag::{Code, Diagnostic};
use crate::host::Tier;
use crate::ty::Type;

pub(crate) fn blocks(cx: &mut Cx<'_, '_>) {
    let file = cx.file;
    for item in &file.items {
        if let ItemKind::Decl(block) = &item.kind {
            block_check(cx, block);
        }
    }
}

fn block_check(cx: &mut Cx<'_, '_>, block: &DeclBlock) {
    let nodes = match &block.body {
        DeclBody::LegacyShader(span) => {
            let text = span.slice(cx.source);
            let body = text.trim_start();
            let start = (span.start as usize).saturating_add(text.len().saturating_sub(body.len()));
            let first_line = body.lines().next().unwrap_or("").trim_end().len();
            cx.push(
                Diagnostic::new(
                    Code::EShd008,
                    crate::span::Span::new(start, start.saturating_add(first_line)),
                    "a C-style shader body cannot be parsed under an `@meow 8.x` header",
                )
                .fix("rewrite it as a `fn` returning `vec4` and bind it with `use`."),
            );
            return;
        }
        DeclBody::Lines(nodes) => nodes,
    };
    if block.name.node.is_shader() {
        let mut uses = 0usize;
        for node in nodes {
            match node {
                DeclNode::Use(ident) if uses == 0 => {
                    uses = 1;
                    cx.mark_tier(Tier::T1, ident.span, "a `use` shader binding");
                }
                other => {
                    cx.push(
                        Diagnostic::new(Code::ESyn001, node_span(other), format!("`{}` holds one `use` line", block.name.node.canonical()))
                            .expected("`use name`, or a C-style body in a `@meow 6.0` file"),
                    );
                    return;
                }
            }
        }
        return;
    }
    let mut w = Walk::new(cx, Place::Slot);
    nodes_check(&mut w, block.name.node, nodes);
    let summary = w.summary();
    cx.entries.push(summary);
}

fn node_span(node: &DeclNode) -> crate::span::Span {
    match node {
        DeclNode::Line(l) => l.span,
        DeclNode::For(g) => g.span,
        DeclNode::If(g) => g.span,
        DeclNode::Use(i) => i.span,
    }
}

fn nodes_check(w: &mut Walk<'_, '_, '_>, block: BlockName, nodes: &[DeclNode]) {
    for node in nodes {
        match node {
            DeclNode::Line(line) => line_check(w, block, line),
            DeclNode::Use(ident) => w.push(
                Diagnostic::new(Code::ESyn001, ident.span, "`use` belongs in `deckShader` or `capShader`")
                    .expected("a line of this block's own grammar"),
            ),
            DeclNode::For(_) | DeclNode::If(_) if !block.allows_generators() => {
                w.push(
                    Diagnostic::new(Code::EGen001, node_span(node), format!("a generator cannot stand in `{}`", block.canonical()))
                        .fix("generators belong in `layers`, `motifs` or `rigs`; write the lines out here."),
                );
            }
            DeclNode::For(g) => {
                w.cx.mark_tier(Tier::T1, g.span, "a generator");
                let (a, b) = (w.expr(&g.lo), w.expr(&g.hi));
                let numbers = a.as_ref().zip(b.as_ref()).is_some_and(|(a, b)| *a == Type::Num && *b == Type::Num);
                if numbers {
                    w.loop_bound(g.id, &g.lo, &g.hi);
                } else if a.is_some() && b.is_some() {
                    w.push(Diagnostic::new(Code::ETyp001, g.hi.span, "a generator range is made of numbers"));
                }
                let range = w.counter_range(&g.lo, &g.hi);
                w.open();
                w.declare(&g.var.name, g.var.span, Type::Num, LocalKind::Counter);
                if let Some(local) = w.locals.last_mut() {
                    local.range = range;
                }
                nodes_check(w, block, &g.body);
                w.close();
            }
            DeclNode::If(g) => {
                w.cx.mark_tier(Tier::T1, g.span, "a generator");
                w.condition(&g.cond);
                nodes_check(w, block, &g.body);
            }
        }
    }
}

/// Every slot of a line: a bake-time constant of the type and unit its
/// position takes (`E-SLT-001`, `E-SLT-003`, `E-SLT-004`).
fn line_check(w: &mut Walk<'_, '_, '_>, block: BlockName, line: &DeclLine) {
    let mut k = 0usize;
    for seg in &line.segments {
        let DeclSegment::Slot(slot) = seg else { continue };
        w.cx.mark_tier(Tier::T1, slot.span, "a slot");
        let ty = w.expr(&slot.expr);
        let position = slotpos::kind(w.cx.source, block, line, k);
        k = k.saturating_add(1);
        let Some(kind) = position else {
            w.push(
                Diagnostic::new(Code::ESlt001, slot.span, format!("no slot is accepted at this position of `{}`", block.canonical()))
                    .fix("write a literal here; slots replace the numbers and colours of known positions."),
            );
            continue;
        };
        w.cx.slots.insert(slot.expr.id, kind);
        if let Some(ty) = ty {
            let fits = if kind.is_colour() { ty == Type::Color } else { ty == Type::Num };
            if !fits {
                let want = if kind.is_colour() { "a colour" } else { "a number" };
                let fix = if kind.is_colour() {
                    "give the slot a colour: `#RRGGBB`, `hsl(…)`, `shade(…)` or a `let` that holds one."
                } else {
                    "give the slot a number; colours go in colour positions."
                };
                w.push(Diagnostic::new(Code::ESlt003, slot.span, format!("this position takes {want}, found {}", display(&ty))).fix(fix));
            }
        }
        if !kind.is_colour() {
            if let Some(d) = unit_inside(w.cx.source, slot, kind) {
                w.push(d);
                continue;
            }
        }
        let unit = slot.unit.as_ref().map(|u| u.node);
        if !kind.accepts(unit) {
            let fix = if kind == slotpos::SlotKind::PctOrUnit {
                "write `${…}%` for a percentage or `${…}x` for a plain factor.".to_string()
            } else {
                format!("write {}.", kind.units_text())
            };
            w.push(
                Diagnostic::new(Code::ESlt004, slot.span, format!("this position takes {}", kind.units_text())).fix(fix),
            );
        }
    }
}

/// `N-NRM-021` (§13: not repaired, `E-SLT-004` with the exact rewrite): a
/// unit written inside the braces, on the slot's value itself or on an
/// operand of its outermost arithmetic (`${45deg}`, `${x * 1%}`). Inside the
/// braces `deg` is converted to radians and a glued `%` to a fraction, so the
/// legacy reader would get the wrong number. A unit deeper inside
/// (`${sin(30deg) * 100}%`) is ordinary program code.
fn unit_inside(source: &str, slot: &Slot, kind: SlotKind) -> Option<Diagnostic> {
    let mut found: Vec<(Span, &'static str)> = Vec::new();
    outer_units(source, &slot.expr, &mut found);
    let &(_, suffix) = found.first()?;
    let text = slot.expr.span.slice(source);
    let base = slot.expr.span.start as usize;
    let mut rewritten = String::with_capacity(text.len());
    let mut at = 0usize;
    for (span, unit) in &found {
        let start = (span.start as usize).saturating_sub(base);
        let end = (span.end as usize).saturating_sub(base);
        rewritten.push_str(text.get(at..end.saturating_sub(unit.len())).unwrap_or(""));
        at = end.max(start);
    }
    rewritten.push_str(text.get(at..).unwrap_or(""));
    let outside = SlotUnit::ALL.into_iter().find(|u| u.suffix() == suffix).filter(|u| kind.accepts(Some(*u)));
    let fix = match outside {
        Some(u) => format!("write the unit after the braces: `${{{}}}{}`.", rewritten.trim(), u.suffix()),
        None => format!("write `${{{}}}` with {} after the braces.", rewritten.trim(), kind.units_text()),
    };
    Some(
        Diagnostic::new(Code::ESlt004, slot.span, format!("the unit `{suffix}` is inside the slot's braces; this position takes {}", kind.units_text()))
            .fix(fix),
    )
}

/// The unit literals at the top of an expression, through unary minus and
/// `+ - * /`, in source order, with the unit as written.
fn outer_units(source: &str, e: &Expr, out: &mut Vec<(Span, &'static str)>) {
    match &e.kind {
        ExprKind::Num(n) => {
            if let Some(unit) = n.unit {
                out.push((e.span, unit.suffix()));
            } else if e.span.slice(source).ends_with('%') {
                // `40%` read as `0.4` by `N-NRM-011`.
                out.push((e.span, "%"));
            }
        }
        ExprKind::Unary { op: UnOp::Neg, expr } => outer_units(source, expr, out),
        ExprKind::Binary { op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, lhs, rhs } => {
            outer_units(source, lhs, out);
            outer_units(source, rhs, out);
        }
        _ => {}
    }
}
