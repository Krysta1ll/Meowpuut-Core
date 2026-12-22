//! The value of every `params` entry for one bake (§6.1): the caller's
//! override when it fits the declared type, else the default; a number is
//! clamped to the declared range and snapped to the step.

use super::math::total;
use super::value::rgba;
use super::{ParamOverrides, ParamValue, Value};
use crate::ast::{Literal, LiteralKind};
use crate::check::{Checked, ParamInfo};
use crate::ty::Type;

/// One value per param, in declaration order.
pub(super) fn resolve(ch: &Checked<'_>, overrides: &ParamOverrides) -> Vec<Value> {
    ch.globals
        .params
        .iter()
        .map(|p| {
            let given = overrides.values.iter().find(|(name, _)| *name == p.decl.name.name).and_then(|(_, v)| accept(p, v));
            let value = given.unwrap_or_else(|| literal(&p.decl.default));
            match value {
                Value::Num(n) => Value::Num(snap(p, n)),
                other => other,
            }
        })
        .collect()
}

/// The override as a value of the param's type, or `None` when it does not
/// fit.
fn accept(p: &ParamInfo<'_>, given: &ParamValue) -> Option<Value> {
    match (&p.ty, given) {
        (Type::Num, ParamValue::Num(n)) if n.is_finite() => Some(Value::Num(*n)),
        (Type::Bool, ParamValue::Bool(b)) => Some(Value::Bool(*b)),
        (Type::Color, ParamValue::Color(c)) if c.iter().all(|x| x.is_finite()) => {
            Some(Value::Color(c.map(|x| x.clamp(0.0, 1.0))))
        }
        (Type::Enum(members), ParamValue::Choice(s)) if members.contains(s) => Some(Value::Str(s.clone())),
        _ => None,
    }
}

/// A param default (always a literal, §4).
pub(super) fn literal(l: &Literal) -> Value {
    match &l.kind {
        LiteralKind::Num(n) => Value::Num(total(n.base_value())),
        LiteralKind::Color(c) => Value::Color(rgba(*c)),
        LiteralKind::Str(s) => Value::Str(s.clone()),
        LiteralKind::Bool(b) => Value::Bool(*b),
    }
}

/// Clamped to the range and snapped to `lo + k·step`, the way a slider
/// moves (`check::names::snap`). A param without a range is only made total.
/// An override is moved silently, like a slider; a default that moves was
/// reported by the checker as `N-NRM-024`.
fn snap(p: &ParamInfo<'_>, n: f64) -> f64 {
    match p.range {
        Some(range) => crate::check::snap_param(n, range, crate::check::param_step(p.decl)),
        None => total(n),
    }
}

/// A param's default as a caller's override would give it: the value a bake
/// at the defaults uses (the contrast sampling compares its points with it).
pub(crate) fn default_value(p: &ParamInfo<'_>) -> ParamValue {
    match &p.decl.default.kind {
        LiteralKind::Num(n) => ParamValue::Num(snap(p, n.base_value())),
        LiteralKind::Color(c) => ParamValue::Color(rgba(*c)),
        LiteralKind::Str(s) => ParamValue::Choice(s.clone()),
        LiteralKind::Bool(b) => ParamValue::Bool(*b),
    }
}
