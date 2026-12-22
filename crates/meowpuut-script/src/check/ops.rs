//! Operators (§5): logic on `bool`, order on `num`, equality on equal or
//! enum-compatible types (§5.3), arithmetic with scalar broadcast.

use super::scope::Walk;
use super::types::{display, join};
use crate::ast::BinOp;
use crate::diag::{Code, Diagnostic};
use crate::span::Span;
use crate::ty::Type;

impl Walk<'_, '_, '_> {
    /// Binary operators: logic on `bool`, order on `num`, equality on equal
    /// or enum-compatible types, arithmetic with scalar broadcast (§5).
    pub fn binary(&mut self, span: Span, op: BinOp, l: &Type, r: &Type) -> Option<Type> {
        match op {
            BinOp::Or | BinOp::And => {
                if *l == Type::Bool && *r == Type::Bool {
                    return Some(Type::Bool);
                }
                self.fail(Code::ETyp001, span, format!("`{}` needs two `bool`s, found {} and {}", op.symbol(), display(l), display(r)))
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                if *l == Type::Num && *r == Type::Num {
                    return Some(Type::Bool);
                }
                self.fail(Code::ETyp001, span, format!("only numbers are ordered; found {} and {}", display(l), display(r)))
            }
            BinOp::Eq | BinOp::Ne => self.equality(span, l, r),
            _ => self.arithmetic(span, op, l, r),
        }
    }

    fn equality(&mut self, span: Span, l: &Type, r: &Type) -> Option<Type> {
        if let (Type::Enum(a), Type::Enum(b)) = (l, r) {
            let (small, big) = if a.len() <= b.len() { (a, b) } else { (b, a) };
            if let Some(extra) = small.iter().find(|m| !big.contains(m)) {
                self.push(
                    Diagnostic::new(Code::ETyp006, span, format!("\"{}\" is not one of the values compared with", crate::diag::clip(extra)))
                        .expected(super::types::enum_list(big))
                        .fix("compare with one of the values listed under expected."),
                );
                return None;
            }
            return Some(Type::Bool);
        }
        if *l == Type::Text || *r == Type::Text || *l == Type::Image || *r == Type::Image || *l == Type::Unit || *r == Type::Unit || join(l, r).is_none() {
            return self.fail(Code::ETyp001, span, format!("cannot compare {} with {}", display(l), display(r)));
        }
        Some(Type::Bool)
    }

    fn arithmetic(&mut self, span: Span, op: BinOp, l: &Type, r: &Type) -> Option<Type> {
        let stringy = |t: &Type| matches!(t, Type::Str | Type::Enum(_) | Type::Text);
        if stringy(l) || stringy(r) {
            return self.str_error(span, if op == BinOp::Add { "concatenated" } else { "used in arithmetic" });
        }
        if *l == Type::Color || *r == Type::Color {
            if op == BinOp::Div {
                self.push(
                    Diagnostic::new(Code::ETyp009, span, "colours cannot be divided")
                        .fix("for a light/dark pair write `scheme(light, dark)`; to blend, use `mix`."),
                );
                return None;
            }
            self.push(
                Diagnostic::new(Code::ETyp001, span, format!("`{}` is not defined on colours", op.symbol()))
                    .fix("use `mix`, `shade` or `alpha`, or `vec4(c)` for component arithmetic."),
            );
            return None;
        }
        match (l, r) {
            (Type::Num, Type::Num) => Some(Type::Num),
            (Type::Vec(a), Type::Vec(b)) if a == b => Some(Type::Vec(*a)),
            (Type::Vec(a), Type::Num) | (Type::Num, Type::Vec(a)) => Some(Type::Vec(*a)),
            _ => self.fail(
                Code::ETyp001,
                span,
                format!("`{}` needs numbers or vectors of one size, found {} and {}", op.symbol(), display(l), display(r)),
            ),
        }
    }
}
