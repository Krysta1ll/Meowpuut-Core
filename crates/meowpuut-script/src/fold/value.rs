//! Bake-time values: size, zero values, equality and the arithmetic of §5
//! (component-wise, scalar broadcast) under the total arithmetic of §6.5.

use super::math::total;
use super::{ColorValue, Value};
use crate::ast::BinOp;
use crate::lex::Rgba;
use crate::ty::Type;

/// Why an operation has no value.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Fault {
    /// A `scheme(light, dark)` pair where one colour is needed (§5, §3.1
    /// rule 5; SPEC_NOTES 92).
    Pair,
    /// The values do not have the shape the checker promised (an internal
    /// invariant, reported, never a panic).
    Shape,
}

impl Value {
    /// Flattened size in slots (§5): what the working-memory meter counts.
    pub fn slots(&self) -> u32 {
        match self {
            Value::Num(_) | Value::Bool(_) | Value::Str(_) | Value::Image(_) => 1,
            Value::Text { .. } => 5,
            Value::Color(_) | Value::Scheme(..) => 4,
            Value::Vec(v) => u32::try_from(v.len()).unwrap_or(u32::MAX),
            Value::Array(items) => items.iter().fold(0u32, |s, v| s.saturating_add(v.slots())),
            Value::Record(fields) => fields.iter().fold(0u32, |s, (_, v)| s.saturating_add(v.slots())),
        }
    }

    /// The zero value of a type (§5): 0, `false`, `""`, zero vectors,
    /// transparent, all-zero arrays and records. `None` for `Unit` and
    /// `list`, which never exist at bake time.
    pub fn zero(ty: &Type) -> Option<Value> {
        Some(match ty {
            Type::Num => Value::Num(0.0),
            Type::Bool => Value::Bool(false),
            Type::Str | Type::Enum(_) => Value::Str(String::new()),
            Type::Text => Value::Text { template: String::new(), args: Vec::new() },
            Type::Color => Value::Color([0.0; 4]),
            Type::Vec(dim) => Value::Vec(vec![0.0; dim.n() as usize]),
            Type::Array(elem, n) => Value::Array(vec![Value::zero(elem)?; *n as usize]),
            Type::Record(record) => Value::Record(
                record.fields.iter().map(|(n, t)| Some((n.clone(), Value::zero(t)?))).collect::<Option<_>>()?,
            ),
            Type::List(..) | Type::Image | Type::Unit => return None,
        })
    }

    /// The components of a `num` or a vector.
    pub(crate) fn nums(&self) -> Option<&[f64]> {
        match self {
            Value::Num(n) => Some(std::slice::from_ref(n)),
            Value::Vec(v) => Some(v),
            _ => None,
        }
    }

    pub(crate) fn num(&self) -> Result<f64, Fault> {
        match self {
            Value::Num(n) => Ok(*n),
            _ => Err(Fault::Shape),
        }
    }

    pub(crate) fn boolean(&self) -> Result<bool, Fault> {
        match self {
            Value::Bool(b) => Ok(*b),
            _ => Err(Fault::Shape),
        }
    }

    pub(crate) fn color(&self) -> Result<ColorValue, Fault> {
        match self {
            Value::Color(c) => Ok(*c),
            Value::Scheme(..) => Err(Fault::Pair),
            _ => Err(Fault::Shape),
        }
    }

    /// Deep equality (§5.3: per slot). Records compare by field name.
    #[inline(never)]
    pub(crate) fn equals(&self, other: &Value) -> Result<bool, Fault> {
        Ok(match (self, other) {
            (Value::Scheme(..), _) | (_, Value::Scheme(..)) => return Err(Fault::Pair),
            (Value::Num(a), Value::Num(b)) => a == b,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Color(a), Value::Color(b)) => a == b,
            (Value::Vec(a), Value::Vec(b)) => a == b,
            (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
                for (x, y) in a.iter().zip(b) {
                    if !x.equals(y)? {
                        return Ok(false);
                    }
                }
                true
            }
            (Value::Record(a), Value::Record(b)) if a.len() == b.len() => {
                for (name, x) in a {
                    let Some((_, y)) = b.iter().find(|(n, _)| n == name) else { return Ok(false) };
                    if !x.equals(y)? {
                        return Ok(false);
                    }
                }
                true
            }
            _ => return Err(Fault::Shape),
        })
    }

    /// A `num` or a vector from components: one component is a `num`.
    pub(crate) fn from_nums(parts: Vec<f64>) -> Value {
        match parts.as_slice() {
            [one] => Value::Num(*one),
            _ => Value::Vec(parts),
        }
    }
}

/// A colour literal as the language computes with it.
pub(crate) fn rgba(c: Rgba) -> ColorValue {
    let byte = |shift: u32| f64::from((c.0 >> shift) & 0xff) / 255.0;
    [byte(24), byte(16), byte(8), byte(0)]
}

/// `a mod b` of §11.1: `a - b·floor(a / b)`, the sign of `b`; 0 when `b = 0`.
pub(crate) fn modulo(a: f64, b: f64) -> f64 {
    if b == 0.0 {
        0.0
    } else {
        total(a - b * (a / b).floor())
    }
}

/// One arithmetic operator on two numbers (§6.5: `x / 0` and `x % 0` are 0).
pub(crate) fn scalar(op: BinOp, a: f64, b: f64) -> f64 {
    total(match op {
        BinOp::Add => a + b,
        BinOp::Sub => a - b,
        BinOp::Mul => a * b,
        BinOp::Div if b == 0.0 => 0.0,
        BinOp::Div => a / b,
        _ => modulo(a, b),
    })
}

/// `f` over two component lists of one length, or one of length 1 broadcast
/// over the other (§5).
pub(crate) fn zip(a: &[f64], b: &[f64], f: impl Fn(f64, f64) -> f64) -> Result<Vec<f64>, Fault> {
    match (a, b) {
        (_, [y]) => Ok(a.iter().map(|&x| total(f(x, *y))).collect()),
        ([x], _) => Ok(b.iter().map(|&y| total(f(*x, y))).collect()),
        _ if a.len() == b.len() => Ok(a.iter().zip(b).map(|(&x, &y)| total(f(x, y))).collect()),
        _ => Err(Fault::Shape),
    }
}

/// `+ - * / %` on numbers and vectors with scalar broadcast.
#[inline(never)]
pub(crate) fn arithmetic(op: BinOp, a: &Value, b: &Value) -> Result<Value, Fault> {
    let (Some(x), Some(y)) = (a.nums(), b.nums()) else {
        return Err(if matches!((a, b), (Value::Scheme(..), _) | (_, Value::Scheme(..))) { Fault::Pair } else { Fault::Shape });
    };
    Ok(Value::from_nums(zip(x, y, |p, q| scalar(op, p, q))?))
}

/// `-x` on a number or a vector.
#[inline(never)]
pub(crate) fn negate(v: &Value) -> Result<Value, Fault> {
    let parts = v.nums().ok_or(Fault::Shape)?;
    Ok(Value::from_nums(parts.iter().map(|x| total(-x)).collect()))
}

/// The component of a swizzle letter: `xyzw` or `rgba`.
pub(crate) fn swizzle_index(letter: char) -> Option<usize> {
    "xyzw".find(letter).or_else(|| "rgba".find(letter))
}

/// `v.xy`, `c.rgb`, `c.a` (§5).
#[inline(never)]
pub(crate) fn swizzle(v: &Value, letters: &str) -> Result<Value, Fault> {
    let parts: &[f64] = match v {
        Value::Vec(parts) => parts,
        Value::Color(c) => c,
        Value::Scheme(..) => return Err(Fault::Pair),
        _ => return Err(Fault::Shape),
    };
    let picked: Option<Vec<f64>> = letters.chars().map(|l| swizzle_index(l).and_then(|i| parts.get(i).copied())).collect();
    picked.map(Value::from_nums).ok_or(Fault::Shape)
}

/// Writes `value` into the swizzle `letters` of `target` (`v.x = 1`).
#[inline(never)]
pub(crate) fn swizzle_write(target: &mut Value, letters: &str, value: &Value) -> Result<(), Fault> {
    let parts: &mut [f64] = match target {
        Value::Vec(parts) => parts,
        Value::Color(c) => c,
        _ => return Err(Fault::Shape),
    };
    let new = value.nums().ok_or(Fault::Shape)?;
    if new.len() != letters.chars().count() {
        return Err(Fault::Shape);
    }
    for (letter, x) in letters.chars().zip(new) {
        let slot = swizzle_index(letter).and_then(|i| parts.get_mut(i)).ok_or(Fault::Shape)?;
        *slot = *x;
    }
    Ok(())
}
