//! The user-declared names of a parsed file and every place each is written
//! (declarations and references). Field names, record keys, `state.`/`save.`
//! fields, view and event names and host namespaces are not names here: no
//! rename may touch them. The language has no shadowing (§5), so within one
//! file a name means one thing wherever it is written.

use crate::ast::*;
use crate::span::Span;
use std::collections::BTreeSet;

#[derive(Default)]
pub(crate) struct Names {
    /// Top-level `params`, `struct`, `let`, `fn` and `sprite` names.
    pub top: BTreeSet<String>,
    /// `top` plus every local: `fn` parameters, `let`/`var`, loop and handler variables.
    pub all: BTreeSet<String>,
    pub spans: Vec<(String, Span)>,
}

impl Names {
    fn decl(&mut self, id: &Ident, top: bool) {
        if top {
            self.top.insert(id.name.clone());
        }
        self.all.insert(id.name.clone());
        self.spans.push((id.name.clone(), id.span));
    }

    fn reference(&mut self, id: &Ident) {
        self.spans.push((id.name.clone(), id.span));
    }
}

pub(crate) fn collect(file: &File) -> Names {
    let mut n = Names::default();
    for item in &file.items {
        match &item.kind {
            ItemKind::Params(decls) => {
                for p in decls {
                    n.decl(&p.name, true);
                    ty(&mut n, &p.ty);
                }
            }
            ItemKind::Struct(s) => {
                n.decl(&s.name, true);
                for f in &s.fields {
                    ty(&mut n, &f.ty);
                }
            }
            ItemKind::Let(b) => binding(&mut n, b, true),
            ItemKind::Fn(f) => {
                n.decl(&f.name, true);
                for p in &f.params {
                    n.decl(&p.name, false);
                    if let Some(t) = &p.ty {
                        ty(&mut n, t);
                    }
                }
                if let Some(t) = &f.ret {
                    ty(&mut n, t);
                }
                block(&mut n, &f.body);
            }
            ItemKind::State(fields) => {
                for f in fields {
                    ty(&mut n, &f.ty);
                    if let Some(e) = &f.init {
                        expr(&mut n, e);
                    }
                }
            }
            ItemKind::Save(fields) => {
                for f in fields {
                    ty(&mut n, &f.ty);
                    expr(&mut n, &f.default);
                }
            }
            ItemKind::Sprite(s) => {
                n.decl(&s.name, true);
                for e in &s.palette {
                    expr(&mut n, e);
                }
            }
            ItemKind::Handler(h) => {
                if let Some(p) = &h.param {
                    n.decl(p, false);
                }
                block(&mut n, &h.body);
            }
            ItemKind::View(v) => block(&mut n, &v.body),
            ItemKind::Decl(d) => {
                if let DeclBody::Lines(nodes) = &d.body {
                    decl_nodes(&mut n, nodes);
                }
            }
            ItemKind::Pet(PetItem::Panel(p)) => block(&mut n, &p.body),
            ItemKind::Cart(_) | ItemKind::Kit(_) | ItemKind::Pet(_) => {}
        }
    }
    n
}

fn decl_nodes(n: &mut Names, nodes: &[DeclNode]) {
    for node in nodes {
        match node {
            DeclNode::Line(line) => {
                for seg in &line.segments {
                    if let DeclSegment::Slot(slot) = seg {
                        expr(n, &slot.expr);
                    }
                }
            }
            DeclNode::For(g) => {
                n.decl(&g.var, false);
                expr(n, &g.lo);
                expr(n, &g.hi);
                decl_nodes(n, &g.body);
            }
            DeclNode::If(g) => {
                expr(n, &g.cond);
                decl_nodes(n, &g.body);
            }
            DeclNode::Use(id) => n.reference(id),
        }
    }
}

fn binding(n: &mut Names, b: &Binding, top: bool) {
    n.decl(&b.name, top);
    if let Some(t) = &b.ty {
        ty(n, t);
    }
    expr(n, &b.init);
}

fn ty(n: &mut Names, t: &TypeExpr) {
    match &t.kind {
        TypeKind::Named(id) => n.reference(id),
        TypeKind::Array { elem, .. } | TypeKind::List { elem, .. } => ty(n, elem),
        TypeKind::Record(fields) => {
            for f in fields {
                ty(n, &f.ty);
            }
        }
        TypeKind::Num
        | TypeKind::Bool
        | TypeKind::Str
        | TypeKind::Text
        | TypeKind::Color
        | TypeKind::Vec2
        | TypeKind::Vec3
        | TypeKind::Vec4
        | TypeKind::Enum(_)
        | TypeKind::Image => {}
    }
}

fn block(n: &mut Names, b: &Block) {
    for s in &b.stmts {
        stmt(n, s);
    }
}

fn stmt(n: &mut Names, s: &Stmt) {
    match &s.kind {
        StmtKind::Let(b) | StmtKind::Var(b) => binding(n, b, false),
        StmtKind::Assign { place, value, .. } => {
            name_ref(n, &place.root);
            for step in &place.path {
                if let PlaceStep::Index(e) = step {
                    expr(n, e);
                }
            }
            expr(n, value);
        }
        StmtKind::If(i) => {
            for arm in std::iter::once(&i.first).chain(&i.else_ifs) {
                expr(n, &arm.cond);
                block(n, &arm.body);
            }
            if let Some(b) = &i.else_body {
                block(n, b);
            }
        }
        StmtKind::For { var, iter, body, .. } => {
            n.decl(var, false);
            match iter {
                ForIter::Range { lo, hi } => {
                    expr(n, lo);
                    expr(n, hi);
                }
                ForIter::Each(e) => expr(n, e),
            }
            block(n, body);
        }
        StmtKind::While { cond, body } => {
            expr(n, cond);
            block(n, body);
        }
        StmtKind::Return(e) => {
            if let Some(e) = e {
                expr(n, e);
            }
        }
        StmtKind::Break | StmtKind::Continue => {}
        StmtKind::Call(c) => call(n, c),
        StmtKind::DrawPath { call: c, body } => {
            call(n, c);
            block(n, body);
        }
    }
}

fn name_ref(n: &mut Names, r: &NameRef) {
    if let NameRef::Ident(id) = r {
        n.reference(id);
    }
}

fn call(n: &mut Names, c: &Call) {
    expr(n, &c.callee);
    for a in &c.args {
        expr(n, a);
    }
}

fn expr(n: &mut Names, e: &Expr) {
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Color(_) | ExprKind::Str(_) | ExprKind::Bool(_) => {}
        ExprKind::Name(r) => name_ref(n, r),
        ExprKind::VecCtor { args, .. } | ExprKind::Array(args) => {
            for a in args {
                expr(n, a);
            }
        }
        ExprKind::Record(fields) => {
            for (_, v) in fields {
                expr(n, v);
            }
        }
        ExprKind::Unary { expr: inner, .. } => expr(n, inner),
        ExprKind::Binary { lhs, rhs, .. } => {
            expr(n, lhs);
            expr(n, rhs);
        }
        ExprKind::Ternary { cond, then, otherwise } => {
            expr(n, cond);
            expr(n, then);
            expr(n, otherwise);
        }
        ExprKind::Field { base, .. } => expr(n, base),
        ExprKind::Index { base, index } => {
            expr(n, base);
            expr(n, index);
        }
        ExprKind::Call(c) => call(n, c),
    }
}
