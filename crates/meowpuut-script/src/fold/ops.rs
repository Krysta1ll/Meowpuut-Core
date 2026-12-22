//! The non-recursive halves of expression evaluation, kept out of line so
//! the evaluator's recursive frames stay small (LANGUAGE.md §3.4).

use super::value::{arithmetic, Fault};
use super::Value;
use crate::ast::{BinOp, VecDim};

/// The value of a binary operation on two evaluated operands.
#[inline(never)]
pub(super) fn binary_value(op: BinOp, l: &Value, r: &Value) -> Result<Value, Fault> {
    match op {
            BinOp::And | BinOp::Or => r.boolean().map(Value::Bool),
            BinOp::Eq => l.equals(r).map(Value::Bool),
            BinOp::Ne => l.equals(r).map(|b| Value::Bool(!b)),
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => l.num().and_then(|a| {
                let b = r.num()?;
                Ok(Value::Bool(match op {
                    BinOp::Lt => a < b,
                    BinOp::Le => a <= b,
                    BinOp::Gt => a > b,
                    _ => a >= b,
                }))
            }),
            _ => arithmetic(op, l, r),
        }
}

/// `vecN(x)` repeats `x`; `vecN(a, b, …)` concatenates; `vec4(c)` is the
/// colour's channels (§5).
#[inline(never)]
pub(super) fn vec_ctor(dim: VecDim, values: &[Value]) -> Result<Value, Fault> {
    let n = dim.n() as usize;
    let parts: Vec<f64> = match values {
        [Value::Num(x)] => vec![*x; n],
        [Value::Color(c)] => c.to_vec(),
        _ => {
            let mut parts = Vec::with_capacity(n);
            for v in values {
                match v {
                    Value::Scheme(..) => return Err(Fault::Pair),
                    other => parts.extend_from_slice(other.nums().ok_or(Fault::Shape)?),
                }
            }
            parts
        }
    };
    if parts.len() == n {
        Ok(Value::Vec(parts))
    } else if values.iter().any(|v| matches!(v, Value::Scheme(..))) {
        Err(Fault::Pair)
    } else {
        Err(Fault::Shape)
    }
}
