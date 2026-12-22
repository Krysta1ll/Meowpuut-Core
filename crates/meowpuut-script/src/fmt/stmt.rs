//! Program-layer items and statements: two-space indent, one statement per
//! line, `{` on the line of its head (LANGUAGE.md §13).

use super::expr::{call, expr, fields_of, header_expr, literal, name_ref, ty};
use super::pad;
use crate::ast::{
    AssignOp, Binding, Block, FnDecl, ForIter, Handler, IfStmt, ParamDecl, Place, PlaceStep,
    SaveField, Stmt, StmtKind, StructDecl, ViewDecl,
};

pub(super) fn params(out: &mut String, decls: &[ParamDecl]) {
    out.push_str("params");
    lines_block(out, decls, |out, d| {
        out.push_str(&d.name.name);
        out.push_str(": ");
        ty(out, &d.ty);
        out.push_str(" = ");
        literal(out, &d.default);
        if let Some(range) = &d.range {
            out.push_str(" in ");
            literal(out, &range.lo);
            out.push_str("..");
            literal(out, &range.hi);
            if let Some(step) = &range.step {
                out.push_str(" step ");
                literal(out, step);
            }
        }
    });
}

pub(super) fn state(out: &mut String, fields: &[crate::ast::Field]) {
    out.push_str("state");
    lines_block(out, fields, |out, f| {
        out.push_str(&f.name.name);
        out.push_str(": ");
        ty(out, &f.ty);
        if let Some(init) = &f.init {
            out.push_str(" = ");
            expr(out, init);
        }
    });
}

pub(super) fn save(out: &mut String, fields: &[SaveField]) {
    out.push_str("save");
    lines_block(out, fields, |out, f| {
        out.push_str(&f.name.name);
        out.push_str(": ");
        ty(out, &f.ty);
        out.push_str(" = ");
        expr(out, &f.default);
    });
}

/// ` {`, one entry per line, `}`; an empty body is ` { }`.
fn lines_block<T>(out: &mut String, entries: &[T], mut one: impl FnMut(&mut String, &T)) {
    if entries.is_empty() {
        out.push_str(" { }");
        return;
    }
    out.push_str(" {\n");
    for entry in entries {
        pad(out, 1);
        one(out, entry);
        out.push('\n');
    }
    out.push('}');
}

pub(super) fn struct_decl(out: &mut String, s: &StructDecl) {
    out.push_str("struct ");
    out.push_str(&s.name.name);
    out.push_str(" { ");
    fields_of(out, &s.fields);
    out.push_str(" }");
}

pub(super) fn binding(out: &mut String, keyword: &str, b: &Binding) {
    out.push_str(keyword);
    out.push(' ');
    out.push_str(&b.name.name);
    if let Some(t) = &b.ty {
        out.push_str(": ");
        ty(out, t);
    }
    out.push_str(" = ");
    expr(out, &b.init);
}

pub(super) fn fn_decl(out: &mut String, f: &FnDecl) {
    out.push_str("fn ");
    out.push_str(&f.name.name);
    out.push('(');
    for (i, param) in f.params.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&param.name.name);
        if let Some(t) = &param.ty {
            out.push_str(": ");
            ty(out, t);
        }
    }
    out.push(')');
    if let Some(ret) = &f.ret {
        out.push_str(" -> ");
        ty(out, ret);
    }
    out.push(' ');
    block(out, &f.body, 0);
}

pub(super) fn handler(out: &mut String, h: &Handler) {
    out.push_str("on ");
    out.push_str(&h.event.name);
    if let Some(param) = &h.param {
        out.push('(');
        out.push_str(&param.name);
        out.push(')');
    }
    out.push(' ');
    block(out, &h.body, 0);
}

pub(super) fn view(out: &mut String, v: &ViewDecl) {
    out.push_str("view ");
    if let Some(name) = &v.name {
        out.push_str(&name.name);
        out.push(' ');
    }
    block(out, &v.body, 0);
}

/// A block whose `}` sits at `indent`.
pub(super) fn block(out: &mut String, b: &Block, indent: usize) {
    if b.stmts.is_empty() {
        out.push_str("{ }");
        return;
    }
    out.push_str("{\n");
    for s in &b.stmts {
        pad(out, indent + 1);
        stmt(out, s, indent + 1);
        out.push('\n');
    }
    pad(out, indent);
    out.push('}');
}

pub(super) fn stmt(out: &mut String, s: &Stmt, indent: usize) {
    match &s.kind {
        StmtKind::Let(b) => binding(out, "let", b),
        StmtKind::Var(b) => binding(out, "var", b),
        StmtKind::Assign { place: target, op, value } => {
            place(out, target);
            out.push_str(match op {
                AssignOp::Set => " = ",
                AssignOp::Add => " += ",
                AssignOp::Sub => " -= ",
                AssignOp::Mul => " *= ",
                AssignOp::Div => " /= ",
            });
            expr(out, value);
        }
        StmtKind::If(i) => if_stmt(out, i, indent),
        StmtKind::For { var, iter, body, .. } => {
            out.push_str("for ");
            out.push_str(&var.name);
            out.push_str(" in ");
            match iter {
                ForIter::Range { lo, hi } => {
                    header_expr(out, lo);
                    out.push_str("..");
                    header_expr(out, hi);
                }
                ForIter::Each(e) => header_expr(out, e),
            }
            out.push(' ');
            block(out, body, indent);
        }
        StmtKind::While { cond, body } => {
            out.push_str("while ");
            header_expr(out, cond);
            out.push(' ');
            block(out, body, indent);
        }
        StmtKind::Return(None) => out.push_str("return"),
        StmtKind::Return(Some(e)) => {
            out.push_str("return ");
            expr(out, e);
        }
        StmtKind::Break => out.push_str("break"),
        StmtKind::Continue => out.push_str("continue"),
        StmtKind::Call(c) => call(out, c),
        StmtKind::DrawPath { call: c, body } => {
            call(out, c);
            out.push(' ');
            block(out, body, indent);
        }
    }
}

fn if_stmt(out: &mut String, i: &IfStmt, indent: usize) {
    out.push_str("if ");
    header_expr(out, &i.first.cond);
    out.push(' ');
    block(out, &i.first.body, indent);
    for arm in &i.else_ifs {
        out.push_str(" else if ");
        header_expr(out, &arm.cond);
        out.push(' ');
        block(out, &arm.body, indent);
    }
    if let Some(body) = &i.else_body {
        out.push_str(" else ");
        block(out, body, indent);
    }
}

fn place(out: &mut String, p: &Place) {
    name_ref(out, &p.root);
    for step in &p.path {
        match step {
            PlaceStep::Field(name) => {
                out.push('.');
                out.push_str(&name.name);
            }
            PlaceStep::Index(index) => {
                out.push('[');
                expr(out, index);
                out.push(']');
            }
        }
    }
}
