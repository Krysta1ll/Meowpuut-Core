//! The worst-case walk of §6.4 over the checked tree, charged by `cost 1`.

use super::{cost, fee};
pub(crate) use super::sum::{hot_text, Cost};
use crate::ast::{LoopId, Block, Call, DeclBody, DeclNode, DeclSegment, Expr, ExprKind, ForIter, ItemKind, Place, PlaceStep, Stmt, StmtKind};
use crate::check::sig::host::{Act, Ns};
use crate::check::sig::stdlib::Shape;
use crate::check::{Checked, Res};
use crate::limits;
use crate::span::{LineIndex, Span};
use crate::ty::Type;

/// The price of something the checker left untyped or unresolved: a checker
/// bug, priced so the bound fails its budget loudly instead of under-counting
/// (no silent fallback).
const UNRESOLVED: u64 = u64::MAX;

pub(crate) struct Walker<'c, 'a> {
    ch: &'c Checked<'a>,
    /// Per function, its body's cost; filled callees first.
    memo: Vec<Option<Cost>>,
}

impl<'c, 'a> Walker<'c, 'a> {
    pub fn new(ch: &'c Checked<'a>) -> Walker<'c, 'a> {
        let mut w = Walker { ch, memo: vec![None; ch.globals.fns.len()] };
        for &i in &ch.fn_order {
            let Some(f) = ch.globals.fns.get(i) else { continue };
            let c = w.block(&f.body);
            if let Some(slot) = w.memo.get_mut(i) {
                *slot = Some(c);
            }
        }
        w
    }

    pub fn function(&self, i: usize) -> Option<Cost> {
        self.memo.get(i).cloned().flatten()
    }

    pub fn hot_text(&self, c: &Cost, index: &LineIndex) -> Option<String> {
        hot_text(c, self.ch.source, index)
    }

    pub fn handlers(&self) -> Vec<(Span, String, Option<&'a Block>)> {
        let file: &'a crate::ast::File = self.ch.file;
        file.items
            .iter()
            .filter_map(|item| match &item.kind {
                ItemKind::Handler(h) => Some((item.span, h.event.name.clone(), Some(&h.body))),
                _ => None,
            })
            .collect()
    }

    pub fn views(&self) -> Vec<(Span, Option<String>, &'a Block)> {
        let file: &'a crate::ast::File = self.ch.file;
        file.items
            .iter()
            .filter_map(|item| match &item.kind {
                ItemKind::View(v) => Some((item.span, v.name.as_ref().map(|n| n.name.clone()), &v.body)),
                _ => None,
            })
            .collect()
    }

    /// Every `state` initialiser, evaluated once when the program starts,
    /// with the store of its value (SPEC_NOTES 118).
    pub fn state_init(&self) -> Cost {
        let file: &'a crate::ast::File = self.ch.file;
        let fields = file.items.iter().filter_map(|i| match &i.kind {
            ItemKind::State(fields) => Some(fields),
            _ => None,
        });
        fields.flatten().filter_map(|f| f.init.as_ref()).fold(Cost::default(), |acc, e| acc.then(self.expr(e)).then(Cost::flat(self.slots(e))))
    }

    pub fn state_span(&self) -> Option<Span> {
        self.ch.file.items.iter().find(|i| matches!(i.kind, ItemKind::State(_))).map(|i| i.span)
    }

    /// Every top-level `let` once, and every slot and generator; and the
    /// one of them whose evaluation nests deepest, with its depth. Each is
    /// evaluated from the top, so depths do not add up across them.
    pub fn bake(&self) -> (Cost, Option<(u64, Span)>) {
        let mut total = Cost::default();
        let mut deepest = None;
        for (b, _) in &self.ch.globals.lets {
            total = total.then(self.root(&b.init, b.name.span, &mut deepest));
        }
        for item in &self.ch.file.items {
            if let ItemKind::Decl(block) = &item.kind {
                if let DeclBody::Lines(nodes) = &block.body {
                    total = total.then(self.nodes(nodes, &mut deepest));
                }
            }
        }
        (total, deepest)
    }

    /// An expression the bake evaluates from the top.
    /// The capacity of the pool a particle call takes first.
    fn pool_bound(&self, c: &Call) -> u64 {
        let capacity = c.args.first().and_then(|a| self.ch.ty(a.id)).and_then(Type::pool_capacity);
        capacity.map_or(UNRESOLVED, u64::from)
    }

    fn root(&self, e: &Expr, span: Span, deepest: &mut Option<(u64, Span)>) -> Cost {
        let c = self.expr(e);
        if deepest.is_none_or(|(d, _)| c.depth > d) {
            *deepest = Some((c.depth, span));
        }
        c
    }

    fn nodes(&self, nodes: &[DeclNode], deepest: &mut Option<(u64, Span)>) -> Cost {
        let mut total = Cost::default();
        for node in nodes {
            let c = match node {
                DeclNode::Line(line) => line.segments.iter().fold(Cost::default(), |acc, seg| match seg {
                    DeclSegment::Slot(slot) => acc.then(self.root(&slot.expr, slot.span, deepest)),
                    DeclSegment::Raw(_) => acc,
                }),
                DeclNode::For(g) => {
                    let n = self.iterations(g.id);
                    let header = Span { start: g.span.start, end: g.hi.span.end };
                    let range = self.root(&g.lo, g.lo.span, deepest).then(self.root(&g.hi, g.hi.span, deepest));
                    range.then(self.nodes(&g.body, deepest).looped(n, cost::RANGE_STEP, header))
                }
                DeclNode::If(g) => self.root(&g.cond, g.cond.span, deepest).then(self.nodes(&g.body, deepest)),
                DeclNode::Use(_) => Cost::default(),
            };
            total = total.then(c);
        }
        total
    }

    pub fn block(&self, block: &Block) -> Cost {
        block.stmts.iter().fold(Cost::default(), |acc, s| acc.then(self.stmt(s))).nested()
    }

    fn slots(&self, e: &Expr) -> u64 {
        self.ch.ty(e.id).map_or(UNRESOLVED, |t| u64::from(t.slots().max(1)))
    }

    /// The iteration bound the checker recorded for a loop or generator.
    fn iterations(&self, id: LoopId) -> u64 {
        self.ch.loop_bound(id).unwrap_or(UNRESOLVED)
    }

    fn stmt(&self, s: &Stmt) -> Cost {
        let fuel = fee::stmt(self.ch, &s.kind).unwrap_or(UNRESOLVED);
        match &s.kind {
            StmtKind::Let(b) | StmtKind::Var(b) => self.expr(&b.init).then(Cost::flat(fuel)),
            StmtKind::Assign { place, value, .. } => {
                self.expr(value).then(self.place(place)).then(Cost::flat(fuel))
            }
            StmtKind::If(i) => {
                let mut conds = Cost::default();
                let mut arms = Cost::default();
                for arm in std::iter::once(&i.first).chain(&i.else_ifs) {
                    conds = conds.then(self.expr(&arm.cond)).then(Cost::flat(fuel));
                    arms = arms.or(self.block(&arm.body));
                }
                if let Some(b) = &i.else_body {
                    arms = arms.or(self.block(b));
                }
                conds.then(arms)
            }
            StmtKind::For { id, iter, body, .. } => {
                let header = Span { start: s.span.start, end: body.span.start };
                match iter {
                    ForIter::Range { lo, hi } => {
                        let n = self.iterations(*id);
                        self.expr(lo).then(self.expr(hi)).then(self.block(body).looped(n, fuel, header))
                    }
                    ForIter::Each(e) => {
                        // Iterating a place aliases its elements; nothing is copied.
                        let n = self.iterations(*id);
                        let start = self.place_indexes(e).unwrap_or_else(|| self.expr(e));
                        start.then(self.block(body).looped(n, fuel, header))
                    }
                }
            }
            StmtKind::While { cond, body } => {
                // No static bound: one pass of condition, body and step, as
                // `Cost::pass` explains; fuel ends the rest at run time.
                let header = Span { start: s.span.start, end: body.span.start };
                let pass = self.expr(cond).then(Cost::flat(fuel)).then(self.block(body));
                pass.pass(header, never_exits(cond, body))
            }
            StmtKind::Return(e) => e.as_ref().map_or(Cost::default(), |e| self.expr(e)).then(Cost::flat(fuel)),
            StmtKind::Break | StmtKind::Continue => Cost::flat(fuel),
            StmtKind::Call(c) => self.call(c),
            StmtKind::DrawPath { call, body } => self.call(call).then(self.block(body)),
        }
    }

    fn place(&self, place: &Place) -> Cost {
        place.path.iter().fold(Cost::default(), |acc, step| match step {
            PlaceStep::Index(i) => acc.then(self.expr(i)).then(Cost::flat(cost::INDEX)),
            PlaceStep::Field(_) => acc,
        })
    }

    fn expr(&self, e: &Expr) -> Cost {
        self.expr_inner(e).nested()
    }

    fn expr_inner(&self, e: &Expr) -> Cost {
        if let ExprKind::Call(c) = &e.kind {
            return self.call(c);
        }
        if matches!(e.kind, ExprKind::Field { .. } | ExprKind::Index { .. }) && fee::is_place(self.ch, e) {
            if let Some(c) = self.place_read(e) {
                return c;
            }
        }
        let children = match &e.kind {
            ExprKind::VecCtor { args: items, .. } | ExprKind::Array(items) => self.all(items),
            ExprKind::Record(fields) => fields.iter().fold(Cost::default(), |acc, (_, v)| acc.then(self.expr(v))),
            ExprKind::Unary { expr, .. } => self.expr(expr),
            ExprKind::Binary { lhs, rhs, .. } => self.expr(lhs).then(self.expr(rhs)),
            // The condition and its fee, then the dearer branch.
            ExprKind::Ternary { cond, then, otherwise } => {
                return self.expr(cond).then(self.fee(fee::expr(self.ch, e))).then(self.expr(then).or(self.expr(otherwise)));
            }
            ExprKind::Field { base, .. } => self.expr(base),
            ExprKind::Index { base, index } => self.expr(base).then(self.expr(index)),
            _ => Cost::default(),
        };
        children.then(self.fee(fee::expr(self.ch, e)))
    }

    /// A node's fee, or [`UNRESOLVED`] when the checker left out what it
    /// needs.
    fn fee(&self, fee: Option<u64>) -> Cost {
        Cost::flat(fee.unwrap_or(UNRESOLVED))
    }

    /// Reading one element or field of a place (`s.ax`, `state.xs[i].x`)
    /// loads only the slots read, plus each index (§17.1); `None` when the
    /// expression is not a place.
    fn place_read(&self, e: &Expr) -> Option<Cost> {
        self.place_indexes(e).map(|c| c.then(self.fee(fee::place_read(self.ch, e))))
    }

    /// The index steps of a place, without the slots it reads.
    fn place_indexes(&self, e: &Expr) -> Option<Cost> {
        let mut cost = Cost::default();
        let mut cur = e;
        loop {
            match &cur.kind {
                ExprKind::Field { base, .. } if !matches!(self.ch.res(cur.id), Some(Res::Swizzle(_))) => cur = base,
                ExprKind::Index { base, index } => {
                    cost = cost.then(self.expr(index)).then(Cost::flat(cost::INDEX));
                    cur = base;
                }
                ExprKind::Name(_) => return Some(cost),
                _ => return None,
            }
        }
    }

    fn all(&self, items: &[Expr]) -> Cost {
        items.iter().fold(Cost::default(), |acc, e| acc.then(self.expr(e)))
    }

    fn call(&self, c: &Call) -> Cost {
        // `len(xs)` reads the count, not the elements.
        let args = match (self.ch.res(c.id), c.args.as_slice()) {
            (Some(Res::Builtin(f)), [xs]) if f.shape == Shape::Len => self.place_indexes(xs).unwrap_or_else(|| self.expr(xs)),
            _ => self.all(&c.args),
        };
        match self.ch.res(c.id) {
            Some(Res::User(i)) => {
                // Callees are walked first (`fn_order`); a missing body is a bug.
                let body = self.memo.get(i).cloned().flatten().unwrap_or_else(|| Cost::flat(UNRESOLVED));
                args.then(self.fee(fee::call(self.ch, c))).then(body.nested())
            }
            Some(Res::Builtin(_)) => args.then(self.fee(fee::call(self.ch, c))),
            Some(Res::Host(h)) => {
                if h.ns == Ns::Path {
                    let pts: u64 = match h.name {
                        "move" | "line" => 1,
                        "quad" => 2,
                        "cubic" => 3,
                        _ => 0, // "close"
                    };
                    let fuel = cost::PATH_VERB.saturating_add(cost::DRAW_POINT.saturating_mul(pts));
                    return args.then(Cost { fuel, draws: 0, ..Cost::default() });
                }
                let mut fuel = if h.ns == Ns::Draw { cost::DRAW_CALL } else { cost::HOST_CALL };
                match h.name {
                    "poly" => {
                        let points = match c.args.first().and_then(|a| self.ch.ty(a.id)) {
                            Some(Type::Array(_, n)) => u64::from(*n),
                            _ => u64::from(limits::POLY_POINTS),
                        };
                        fuel = fuel.saturating_add(cost::DRAW_POINT.saturating_mul(points));
                    }
                    "text" | "a11y" | "textWidth" | "textMetrics" | "glyphRun" | "pixelText" => {
                        let glyphs = c.args.first().map_or(0, |a| self.glyphs(a));
                        fuel = fuel.saturating_add(cost::DRAW_GLYPH.saturating_mul(glyphs));
                    }
                    "textBox" => {
                        let glyphs = c.args.first().map_or(0, |a| self.glyphs(a));
                        fuel = fuel.saturating_add(cost::DRAW_TEXT_BOX_GLYPH.saturating_mul(glyphs));
                    }
                    "number" => fuel = fuel.saturating_add(cost::DRAW_GLYPH.saturating_mul(u64::from(limits::NUMBER_DIGITS))),
                    // CANVAS-LIMITS G-2: one glyph's fuel per cell; `n` folds or takes its cap.
                    "glyphRow" => {
                        let n = c.args.get(3).and_then(|a| if let ExprKind::Num(n) = &a.kind { Some(n.value) } else { None }).map_or(u64::from(limits::GLYPH_ROW_MAX), |n| {
                            n.round().clamp(0.0, f64::from(limits::GLYPH_ROW_MAX)) as u64
                        });
                        fuel = fuel.saturating_add(cost::DRAW_GLYPH.saturating_mul(n));
                    }
                    // CANVAS-LIMITS G-4/G-5: building the colour masks walks every cell.
                    "zjCat" | "zjStamp" => fuel = fuel.saturating_add(cost::DRAW_POINT.saturating_mul(crate::zj::MAX_CELLS as u64 / 16)),
                    "particles" => fuel = fuel.saturating_add(cost::DRAW_PARTICLE.saturating_mul(self.pool_bound(c))),
                    "emit" if h.ns == Ns::Particles => {
                        let most = self.pool_bound(c).min(u64::from(limits::PARTICLE_EMIT_MAX));
                        fuel = fuel.saturating_add(cost::EMIT_PARTICLE.saturating_mul(most));
                    }
                    "step" if h.ns == Ns::Particles => {
                        fuel = fuel.saturating_add(cost::STEP_PARTICLE.saturating_mul(self.pool_bound(c)));
                    }
                    _ => {}
                }
                // A 字景 picture is PUSH, XFORM, a mask per colour and POP.
                let draws = match h.name {
                    "zjCat" | "zjStamp" if h.ns == Ns::Draw => crate::zj::MAX_OPS as u64,
                    _ => u64::from(h.act == Act::Draws),
                };
                args.then(Cost { fuel, draws, ..Cost::default() })
            }
            Some(Res::Method(m)) => {
                let (elem, cap) = match &c.callee.kind {
                    ExprKind::Field { base, .. } => match self.ch.ty(base.id) {
                        Some(Type::List(elem, cap)) => (u64::from(elem.slots()), u64::from(*cap)),
                        _ => (UNRESOLVED, UNRESOLVED),
                    },
                    _ => (UNRESOLVED, UNRESOLVED),
                };
                let fuel = match m {
                    crate::check::ListMethod::Push => cost::LIST_OP.saturating_add(elem),
                    crate::check::ListMethod::Clear => cost::LIST_CLEAR,
                    _ => cost::LIST_OP.saturating_add(elem.saturating_mul(cap)),
                };
                args.then(Cost::flat(fuel))
            }
            // A call resolves to one of the four above or the checker failed.
            _ => args.then(Cost::flat(UNRESOLVED)),
        }
    }

    /// Glyphs a `text` value can have: a literal's characters, a phrase's
    /// longest translation, a template's characters and six digits per
    /// placeholder; anything else the `a11y` limit.
    fn glyphs(&self, e: &Expr) -> u64 {
        match &e.kind {
            ExprKind::Str(s) => s.chars().count() as u64,
            ExprKind::Field { .. } if self.ch.res(e.id) == Some(Res::Phrase) => crate::check::sig::enums::PHRASE_GLYPHS,
            ExprKind::Call(c) => match c.args.split_first() {
                Some((Expr { kind: ExprKind::Str(t), .. }, rest)) => (t.chars().count() as u64)
                    .saturating_add(u64::from(limits::NUMBER_DIGITS).saturating_mul(rest.len() as u64)),
                _ => u64::from(limits::A11Y_GLYPHS),
            },
            _ => u64::from(limits::A11Y_GLYPHS),
        }
    }
}

/// A `while true` whose body has no `return`, and no `break` that leaves
/// this loop (a `break` inside a nested loop leaves that loop only).
fn never_exits(cond: &Expr, body: &Block) -> bool {
    matches!(cond.kind, ExprKind::Bool(true)) && !exits(body, true)
}

fn exits(block: &Block, breaks_here: bool) -> bool {
    block.stmts.iter().any(|s| match &s.kind {
        StmtKind::Return(_) => true,
        StmtKind::Break => breaks_here,
        StmtKind::If(i) => {
            std::iter::once(&i.first).chain(&i.else_ifs).any(|arm| exits(&arm.body, breaks_here))
                || i.else_body.as_ref().is_some_and(|b| exits(b, breaks_here))
        }
        StmtKind::For { body, .. } | StmtKind::While { body, .. } => exits(body, false),
        _ => false,
    })
}
