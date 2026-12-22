//! Expressions, literals and types, with the fewest parentheses that give
//! the same tree back (LANGUAGE.md §4 precedence, rule 1).

use crate::ast::{
    Call, Expr, ExprKind, Literal, LiteralKind, NameRef, NumLit, TypeExpr, TypeKind, UnOp, VecDim,
};
use crate::lex::Rgba;

/// How tightly a form binds when printed: 0 the ternary, 1 to 5 the binary
/// levels of [`crate::ast::BinOp::precedence`], 6 a prefix operator, 7 a
/// postfix form or a primary.
fn level(e: &Expr) -> u8 {
    match &e.kind {
        ExprKind::Ternary { .. } => 0,
        ExprKind::Binary { op, .. } => op.precedence(),
        ExprKind::Unary { .. } => 6,
        _ => 7,
    }
}

/// An expression anywhere a record literal may stand bare.
pub(super) fn expr(out: &mut String, e: &Expr) {
    print(out, e, false);
}

/// An expression in an `if` or `for` header: a record literal that is not
/// inside brackets gets parentheses (§4 rule 1).
pub(super) fn header_expr(out: &mut String, e: &Expr) {
    print(out, e, true);
}

fn wrapped(out: &mut String, e: &Expr, parens: bool, header: bool) {
    if parens {
        out.push('(');
        print(out, e, false);
        out.push(')');
    } else {
        print(out, e, header);
    }
}

fn print(out: &mut String, e: &Expr, header: bool) {
    match &e.kind {
        ExprKind::Num(n) => number(out, *n),
        ExprKind::Color(rgba) => colour(out, *rgba),
        ExprKind::Str(text) => string(out, text),
        ExprKind::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        ExprKind::Name(name) => name_ref(out, name),
        ExprKind::VecCtor { dim, args } => {
            out.push_str(match dim {
                VecDim::D2 => "vec2",
                VecDim::D3 => "vec3",
                VecDim::D4 => "vec4",
            });
            list(out, '(', args, ')');
        }
        ExprKind::Array(items) => list(out, '[', items, ']'),
        ExprKind::Record(fields) => {
            if header {
                out.push('(');
            }
            out.push('{');
            for (i, (key, value)) in fields.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&key.name);
                out.push_str(": ");
                print(out, value, false);
            }
            out.push('}');
            if header {
                out.push(')');
            }
        }
        ExprKind::Unary { op, expr } => {
            out.push(match op {
                UnOp::Neg => '-',
                UnOp::Not => '!',
            });
            wrapped(out, expr, level(expr) < 7, header);
        }
        ExprKind::Binary { op, lhs, rhs } => {
            let p = op.precedence();
            // Left-associative levels; comparisons do not chain at all.
            let left = level(lhs) < p || (op.is_comparison() && level(lhs) == p);
            wrapped(out, lhs, left, header);
            out.push(' ');
            out.push_str(op.symbol());
            out.push(' ');
            wrapped(out, rhs, level(rhs) <= p, header);
        }
        ExprKind::Ternary { cond, then, otherwise } => {
            wrapped(out, cond, level(cond) == 0, header);
            out.push_str(" ? ");
            print(out, then, header);
            out.push_str(" : ");
            print(out, otherwise, header);
        }
        ExprKind::Field { base, name } => {
            wrapped(out, base, level(base) < 7, header);
            out.push('.');
            out.push_str(&name.name);
        }
        ExprKind::Index { base, index } => {
            wrapped(out, base, level(base) < 7, header);
            out.push('[');
            print(out, index, false);
            out.push(']');
        }
        ExprKind::Call(call) => call_in(out, call, header),
    }
}

/// A call, as an expression statement or inside an expression.
pub(super) fn call(out: &mut String, c: &Call) {
    call_in(out, c, false);
}

fn call_in(out: &mut String, c: &Call, header: bool) {
    wrapped(out, &c.callee, level(&c.callee) < 7, header);
    list(out, '(', &c.args, ')');
}

fn list(out: &mut String, open: char, items: &[Expr], close: char) {
    out.push(open);
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        print(out, item, false);
    }
    out.push(close);
}

pub(super) fn name_ref(out: &mut String, name: &NameRef) {
    out.push_str(match name {
        NameRef::Ident(ident) => &ident.name,
        NameRef::State(_) => "state",
        NameRef::Save(_) => "save",
        NameRef::Kit(_) => "kit",
    });
}

/// The shortest decimal that reads back as the same value, never with an
/// exponent, then the unit as written.
pub(super) fn number(out: &mut String, n: NumLit) {
    // `-0` would read back as a negation.
    let value = if n.value == 0.0 { 0.0 } else { n.value };
    out.push_str(&value.to_string());
    if let Some(unit) = n.unit {
        out.push_str(unit.suffix());
    }
}

/// `#RRGGBB` when opaque, else `#RRGGBBAA`, upper case.
pub(super) fn colour(out: &mut String, rgba: Rgba) {
    let text = if rgba.0 & 0xFF == 0xFF {
        format!("#{:06X}", rgba.0 >> 8)
    } else {
        format!("#{:08X}", rgba.0)
    };
    out.push_str(&text);
}

fn string(out: &mut String, text: &str) {
    out.push('"');
    out.push_str(text);
    out.push('"');
}

pub(super) fn literal(out: &mut String, l: &Literal) {
    match &l.kind {
        LiteralKind::Num(n) if n.value.is_sign_negative() => {
            out.push('-');
            number(out, NumLit { value: -n.value, unit: n.unit });
        }
        LiteralKind::Num(n) => number(out, *n),
        LiteralKind::Color(rgba) => colour(out, *rgba),
        LiteralKind::Str(text) => string(out, text),
        LiteralKind::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
    }
}

pub(super) fn ty(out: &mut String, t: &TypeExpr) {
    match &t.kind {
        TypeKind::Num => out.push_str("num"),
        TypeKind::Bool => out.push_str("bool"),
        TypeKind::Str => out.push_str("str"),
        TypeKind::Text => out.push_str("text"),
        TypeKind::Color => out.push_str("color"),
        TypeKind::Vec2 => out.push_str("vec2"),
        TypeKind::Vec3 => out.push_str("vec3"),
        TypeKind::Vec4 => out.push_str("vec4"),
        TypeKind::Named(name) => out.push_str(&name.name),
        TypeKind::Enum(members) => {
            for (i, member) in members.iter().enumerate() {
                if i > 0 {
                    out.push_str(" | ");
                }
                string(out, &member.node);
            }
        }
        TypeKind::Array { elem, len } => {
            out.push('[');
            ty(out, elem);
            out.push_str(&format!("; {}]", len.node));
        }
        TypeKind::List { elem, cap } => {
            out.push_str("list<");
            ty(out, elem);
            out.push_str(&format!(", {}>", cap.node));
        }
        TypeKind::Record(fields) => {
            out.push('{');
            fields_of(out, fields);
            out.push('}');
        }
        TypeKind::Image => out.push_str("image"),
    }
}

/// `a: T, b: U`
pub(super) fn fields_of(out: &mut String, fields: &[crate::ast::FieldType]) {
    for (i, field) in fields.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&field.name.name);
        out.push_str(": ");
        ty(out, &field.ty);
    }
}
