//! Statements (§5.1, §6.3): `let`/`var`, assignment with the mutability
//! rules and the copy trap, `if`, the two `for` forms with static bounds,
//! `return`, `break`, `continue`, and call statements.

use super::call::place_key;
use super::scope::{AliasRoot, LocalKind, LoopFrame, Place, Walk};
use super::types::{contains_list, display};
use crate::ast::{Binding, Block, Expr, ExprKind, ForIter, Ident, IfStmt, LoopId, NameRef, Stmt, StmtKind};
use crate::diag::{Code, Diagnostic};
use crate::limits;
use crate::span::Span;
use crate::ty::Type;

impl Walk<'_, '_, '_> {
    pub fn block(&mut self, block: &Block) {
        self.open();
        for stmt in &block.stmts {
            self.stmt(stmt);
        }
        self.close();
    }

    fn stmt(&mut self, stmt: &Stmt) {
        match &stmt.kind {
            StmtKind::Let(b) => self.binding(b, LocalKind::Let),
            StmtKind::Var(b) => self.binding(b, LocalKind::Var),
            StmtKind::Assign { place, op, value } => self.assign(place, *op, value),
            StmtKind::If(s) => self.if_stmt(s),
            StmtKind::For { id, var, iter, body } => self.for_stmt(*id, stmt.span, var, iter, body),
            StmtKind::While { cond, body } => self.while_stmt(stmt.span, cond, body),
            StmtKind::Return(value) => self.return_stmt(stmt.span, value.as_ref()),
            StmtKind::Break | StmtKind::Continue => {
                if self.loops.is_empty() {
                    self.push(Diagnostic::new(Code::ESyn001, stmt.span, "`break` and `continue` belong inside a `for` or `while` loop"));
                }
            }
            StmtKind::Call(call) => {
                self.call(call);
            }
            StmtKind::DrawPath { call, body } => {
                self.call(call);
                let prev = std::mem::replace(&mut self.in_path, true);
                self.block(body);
                self.in_path = prev;
            }
        }
    }

    /// A local `let` or `var`: its type is inferred, or written and checked.
    pub fn binding(&mut self, b: &Binding, kind: LocalKind) {
        let ty = match &b.ty {
            Some(t) => match super::names::resolve(self.cx, t, false) {
                Some(want) => {
                    self.check(&b.init, &want, &format!("`{}`", b.name.name));
                    Some(want)
                }
                None => None,
            },
            None => self.expr(&b.init),
        };
        let ty = match ty {
            Some(Type::Unit) => {
                self.push(Diagnostic::new(Code::ETyp001, b.init.span, "this call returns nothing; it has no value to keep"));
                None
            }
            Some(t) if contains_list(&t) => {
                self.push(
                    Diagnostic::new(Code::ETyp008, b.init.span, "a `list` cannot be copied into a local; `list` may only appear in `state`")
                        .fix("read its elements with `for x in state.xs` or `state.xs[i]`."),
                );
                None
            }
            other => other,
        };
        if let Some(t) = &ty {
            if matches!(t, Type::Str | Type::Text | Type::Enum(_) | Type::Record(_)) {
                self.not_gpu(b.name.span, format!("has a local of type {}", display(t)));
            }
        }
        self.declare(&b.name.name, b.name.span, ty.unwrap_or(Type::Num), kind);
    }

    fn if_stmt(&mut self, s: &IfStmt) {
        let start = self.push_depth;
        let mut ends = Vec::new();
        for arm in std::iter::once(&s.first).chain(&s.else_ifs) {
            self.condition(&arm.cond);
            self.push_depth = start;
            self.block(&arm.body);
            ends.push(self.push_depth);
        }
        self.push_depth = start;
        if let Some(b) = &s.else_body {
            self.block(b);
        }
        ends.push(self.push_depth);
        self.push_depth = self.join_depth(s.first.cond.span, &ends);
    }

    /// The `draw.push` depth after branches: all arms must agree (`E-EFF-007`
    /// when they statically do not).
    fn join_depth(&mut self, span: Span, ends: &[Option<u32>]) -> Option<u32> {
        let known: Vec<u32> = ends.iter().flatten().copied().collect();
        let first = known.first().copied();
        if known.len() == ends.len() && known.iter().any(|d| Some(*d) != first) {
            self.push(
                Diagnostic::new(Code::EEff007, span, "the branches leave different numbers of `draw.push()` open")
                    .fix("pair every `draw.push()` with a `draw.pop()` inside the same branch."),
            );
            return None;
        }
        if known.len() == ends.len() { first } else { None }
    }

    fn for_stmt(&mut self, id: LoopId, span: Span, var: &Ident, iter: &ForIter, body: &Block) {
        let start = self.push_depth;
        self.open();
        match iter {
            ForIter::Range { lo, hi } => {
                let (a, b) = (self.expr(lo), self.expr(hi));
                for (e, t) in [(lo, &a), (hi, &b)] {
                    if let Some(t) = t {
                        if *t != Type::Num {
                            self.push(Diagnostic::new(Code::ETyp001, e.span, format!("a range bound is a `num`, found {}", display(t))));
                        }
                    }
                }
                if a.is_some() && b.is_some() {
                    self.loop_bound(id, lo, hi);
                }
                let range = self.counter_range(lo, hi);
                self.declare(&var.name, var.span, Type::Num, LocalKind::Counter);
                if let Some(local) = self.locals.last_mut() {
                    local.range = range;
                }
                self.loops.push(LoopFrame { list: None, var: var.name.clone() });
            }
            ForIter::Each(e) => {
                let ty = self.expr(e);
                let (elem, n) = match ty {
                    Some(Type::Array(elem, n)) => (*elem, n),
                    Some(Type::List(elem, n)) => {
                        self.not_gpu(e.span, "iterates a list");
                        (*elem, n)
                    }
                    Some(other) => {
                        self.push(Diagnostic::new(Code::ETyp001, e.span, format!("`for … in` needs an array or a list, found {}", display(&other))));
                        (Type::Num, 0)
                    }
                    None => (Type::Num, 0),
                };
                self.cx.set_loop(id, u64::from(n));
                let root = self.alias_root(e);
                self.declare(&var.name, var.span, elem, LocalKind::Alias(root));
                self.loops.push(LoopFrame { list: place_key(e), var: var.name.clone() });
            }
        }
        self.block(body);
        self.loops.pop();
        self.close();
        if self.push_depth.is_some() && self.push_depth != start {
            self.push(
                Diagnostic::new(Code::EEff007, span, "this loop body leaves `draw.push()` open")
                    .fix("pop every `draw.push()` before the end of the loop body."),
            );
            self.push_depth = None;
        }
    }

    /// `while cond { … }` (§6.3): a `bool` condition, CPU paths only; the
    /// loop has no static bound, fuel ends it.
    fn while_stmt(&mut self, span: Span, cond: &Expr, body: &Block) {
        self.not_gpu(span, "uses `while`, which has no static bound");
        let start = self.push_depth;
        self.condition(cond);
        self.loops.push(LoopFrame { list: None, var: String::new() });
        self.block(body);
        self.loops.pop();
        if self.push_depth.is_some() && self.push_depth != start {
            self.push(
                Diagnostic::new(Code::EEff007, span, "this loop body leaves `draw.push()` open")
                    .fix("pop every `draw.push()` before the end of the loop body."),
            );
            self.push_depth = None;
        }
    }

    /// The bound of a range loop: `E-BND-001` when it is not static,
    /// `E-BND-002` over 4096 iterations.
    pub fn loop_bound(&mut self, id: LoopId, lo: &Expr, hi: &Expr) {
        match self.iterations(lo, hi) {
            None => self.push(
                Diagnostic::new(Code::EBnd001, hi.span, "this loop bound is not statically bounded")
                    .expected("a constant, a ranged param, `len(xs)`, `min(e, K)` or a host constant")
                    .fix(format!("wrap the bound: `0..min({}, 64)`.", crate::diag::clip(hi.span.slice(self.cx.source)))),
            ),
            Some(n) if n > limits::LOOP_ITERATIONS => self.push(
                Diagnostic::new(Code::EBnd002, hi.span, format!("this loop runs up to {n} times; one loop runs at most 4096"))
                    .fix("lower the bound, or split the work across ticks."),
            ),
            Some(n) => {
                self.cx.set_loop(id, n);
            }
        }
    }

    /// What a `for x in e` variable aliases: writable only for a place in
    /// `state`/`save` or a local `var` (§5.1).
    fn alias_root(&self, e: &Expr) -> AliasRoot {
        let mut cur = e;
        loop {
            match &cur.kind {
                ExprKind::Field { base, .. } | ExprKind::Index { base, .. } => cur = base,
                ExprKind::Name(NameRef::State(_)) => return AliasRoot::State,
                ExprKind::Name(NameRef::Save(_)) => return AliasRoot::Save,
                ExprKind::Name(NameRef::Ident(id)) => {
                    return match self.local(&id.name).map(|l| l.kind) {
                        Some(LocalKind::Var) => AliasRoot::Var,
                        Some(LocalKind::Alias(root)) => root,
                        _ => AliasRoot::Value,
                    }
                }
                _ => return AliasRoot::Value,
            }
        }
    }

    fn return_stmt(&mut self, span: Span, value: Option<&Expr>) {
        let what = self.place.what();
        match (self.ret.clone(), value) {
            (Some(Type::Unit) | None, Some(e)) => {
                self.expr(e);
                let fix = if matches!(self.place, Place::Fn(_)) { "declare the result type, as in `fn f() -> num`." } else { "write `return` alone." };
                self.push(Diagnostic::new(Code::ETyp005, e.span, format!("{what} without a return type returns a value")).fix(fix));
            }
            (Some(want), None) if want != Type::Unit => {
                self.push(Diagnostic::new(Code::ETyp005, span, format!("this function returns {}; give `return` a value", display(&want))));
            }
            (Some(want), Some(e)) => {
                if let Some(found) = self.expr(e) {
                    if super::types::assignable(&found, &want).is_err() {
                        self.push(Diagnostic::new(
                            Code::ETyp005,
                            e.span,
                            format!("returns {}, but the function returns {}", display(&found), display(&want)),
                        ));
                    }
                }
            }
            _ => {}
        }
    }

}

/// Whether every path through a block ends in `return` (`E-TYP-005`).
pub(crate) fn always_returns(block: &Block) -> bool {
    block.stmts.iter().any(|s| match &s.kind {
        StmtKind::Return(_) => true,
        StmtKind::If(i) => {
            i.else_body.as_ref().is_some_and(always_returns)
                && always_returns(&i.first.body)
                && i.else_ifs.iter().all(|arm| always_returns(&arm.body))
        }
        _ => false,
    })
}
