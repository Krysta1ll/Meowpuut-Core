//! Type relations of LANGUAGE.md §5: assignability (the enum subset rule of
//! §5.3 and structural records), the join of two branch types, and how a
//! type is written in a message.

use crate::diag::{Code, Diagnostic};
use crate::span::Span;
use crate::ty::{RecordType, Type};

/// How a type is written in a message: the source spelling.
pub fn display(ty: &Type) -> String {
    match ty {
        Type::Num => "num".into(),
        Type::Bool => "bool".into(),
        Type::Str => "str".into(),
        Type::Text => "text".into(),
        Type::Color => "color".into(),
        Type::Vec(dim) => format!("vec{}", dim.n()),
        Type::Enum(members) => enum_list(members),
        Type::Array(elem, n) => format!("[{}; {n}]", display(elem)),
        Type::List(elem, n) => format!("list<{}, {n}>", display(elem)),
        Type::Record(record) => record_text(record),
        Type::Image => "image".into(),
        Type::Unit => "nothing".into(),
    }
}

/// `"a" | "b" | "c"`, at most eight members before `…`.
pub fn enum_list(members: &[String]) -> String {
    let mut parts: Vec<String> = members.iter().take(8).map(|m| format!("\"{}\"", crate::diag::clip(m))).collect();
    if members.len() > 8 {
        parts.push("…".into());
    }
    parts.join(" | ")
}

fn record_text(record: &RecordType) -> String {
    if let Some(name) = &record.name {
        return name.clone();
    }
    let fields: Vec<String> = record.fields.iter().map(|(n, t)| format!("{n}: {}", display(t))).collect();
    format!("{{{}}}", fields.join(", "))
}

/// Why a value does not fit where it is used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mismatch {
    /// An enum value with a member outside the wanted set (`E-TYP-006`).
    Enum { want: Vec<String>, extra: String },
    /// Two types with no implicit conversion between them that people often
    /// expect (`E-TYP-004`), with the explicit spelling.
    Conversion(&'static str),
    /// Anything else (`E-TYP-001`).
    Plain,
}

/// Whether a value of type `from` may be stored, passed or returned where a
/// `to` is wanted (§5, §5.3 rule 2). Records are structural: the same field
/// names, each assignable; field order does not matter.
pub fn assignable(from: &Type, to: &Type) -> Result<(), Mismatch> {
    if from == to {
        return Ok(());
    }
    match (from, to) {
        (Type::Enum(a), Type::Enum(b)) => match a.iter().find(|m| !b.contains(m)) {
            None => Ok(()),
            Some(extra) => Err(Mismatch::Enum { want: b.clone(), extra: extra.clone() }),
        },
        (Type::Enum(_), Type::Str) => Ok(()),
        (Type::Array(a, n), Type::Array(b, m)) if n == m => assignable(a, b),
        (Type::Record(a), Type::Record(b)) if a.fields.len() == b.fields.len() => {
            for (name, ty) in &a.fields {
                let Some((_, want)) = b.fields.iter().find(|(n, _)| n == name) else {
                    return Err(Mismatch::Plain);
                };
                assignable(ty, want)?;
            }
            Ok(())
        }
        (Type::Color, Type::Vec(crate::ast::VecDim::D4)) => Err(Mismatch::Conversion("write `vec4(c)`")),
        (Type::Vec(crate::ast::VecDim::D4), Type::Color) => Err(Mismatch::Conversion("write `rgba(v.x, v.y, v.z, v.w)`")),
        (Type::Num, Type::Bool) => Err(Mismatch::Conversion("compare it, as in `n != 0`")),
        (Type::Bool, Type::Num) => Err(Mismatch::Conversion("write `b ? 1 : 0`")),
        (Type::Num, Type::Vec(_)) => Err(Mismatch::Conversion("write `vec2(x)`, `vec3(x)` or `vec4(x)`")),
        (Type::Num | Type::Enum(_) | Type::Str, Type::Text) => {
            Err(Mismatch::Conversion("make text with `fmt(\"{}\", n)` or a phrase `L.*`"))
        }
        _ => Err(Mismatch::Plain),
    }
}

/// The diagnostic for a value of type `found` where `want` was needed.
pub fn mismatch(span: Span, found: &Type, want: &Type, why: Mismatch, what: &str) -> Diagnostic {
    match why {
        Mismatch::Enum { want: members, extra } => Diagnostic::new(
            Code::ETyp006,
            span,
            format!("\"{}\" is not one of the values {what} accepts", crate::diag::clip(&extra)),
        )
        .expected(enum_list(&members))
        .fix("write one of the values listed under expected."),
        Mismatch::Conversion(how) => Diagnostic::new(
            Code::ETyp004,
            span,
            format!("no implicit conversion from {} to {} for {what}", display(found), display(want)),
        )
        .fix(format!("{how}.")),
        Mismatch::Plain => {
            let d = Diagnostic::new(Code::ETyp001, span, format!("expected {} for {what}, found {}", display(want), display(found)));
            match want {
                Type::Color => d.fix("pass a colour such as `kit.ink` or `#RRGGBB`; an options record comes after it."),
                Type::Num => d.fix("pass a number."),
                Type::Bool => d.fix("pass a comparison or `true`/`false`."),
                other => d.fix(format!("give it a value of type {}.", display(other))),
            }
        }
    }
}

/// The type of `c ? a : b` and of an array literal's elements: two enums
/// join to their union (§5.3 rule 1); otherwise one must fit the other.
pub fn join(a: &Type, b: &Type) -> Option<Type> {
    match (a, b) {
        (Type::Enum(x), Type::Enum(y)) => {
            let mut members: Vec<String> = x.iter().chain(y).cloned().collect();
            members.sort();
            members.dedup();
            Some(Type::Enum(members))
        }
        (Type::Array(x, n), Type::Array(y, m)) if n == m => Some(Type::Array(Box::new(join(x, y)?), *n)),
        (Type::Record(x), Type::Record(y)) if x.fields.len() == y.fields.len() => {
            let mut fields = Vec::with_capacity(x.fields.len());
            for (name, tx) in &x.fields {
                let (_, ty) = y.fields.iter().find(|(n, _)| n == name)?;
                fields.push((name.clone(), join(tx, ty)?));
            }
            let name = if x.name == y.name { x.name.clone() } else { None };
            Some(Type::Record(RecordType { name, fields }))
        }
        _ if assignable(a, b).is_ok() => Some(b.clone()),
        _ if assignable(b, a).is_ok() => Some(a.clone()),
        _ => None,
    }
}

/// Whether a `list` occurs anywhere in the type (`E-TYP-008` outside `state`).
pub fn contains_list(ty: &Type) -> bool {
    match ty {
        Type::List(..) => true,
        Type::Array(elem, _) => contains_list(elem),
        Type::Record(record) => record.fields.iter().any(|(_, t)| contains_list(t)),
        _ => false,
    }
}

/// Whether an `image` occurs anywhere in the type (§9.5: never stored).
pub fn contains_image(ty: &Type) -> bool {
    match ty {
        Type::Image => true,
        Type::Array(elem, _) | Type::List(elem, _) => contains_image(elem),
        Type::Record(record) => record.fields.iter().any(|(_, t)| contains_image(t)),
        _ => false,
    }
}

/// The component count of a value for the per-component costs of §17.1:
/// vectors their dimension, colours 4, everything else 1.
pub fn components(ty: &Type) -> u64 {
    match ty {
        Type::Vec(dim) => u64::from(dim.n()),
        Type::Color => 4,
        _ => 1,
    }
}
