//! Static loop bounds (§6.3): the values an expression can take, as an
//! interval, from constants, ranged params (at their declared range), `len`
//! (the capacity), `min(e, K)`, host constants and loop counters, through
//! arithmetic. Anything else is unbounded.

use super::scope::Walk;
use super::sig::host::{self as hostsig, SnapTy};
use super::Global;
use crate::ast::{BinOp, Expr, ExprKind, NameRef, UnOp};
use crate::limits::SATURATION;
use crate::ty::Type;

/// A closed interval of values; both ends finite.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Iv {
    pub lo: f64,
    pub hi: f64,
}

impl Iv {
    fn new(a: f64, b: f64) -> Option<Iv> {
        let (lo, hi) = (a.min(b), a.max(b));
        (lo.is_finite() && hi.is_finite()).then(|| Iv { lo: lo.clamp(-SATURATION, SATURATION), hi: hi.clamp(-SATURATION, SATURATION) })
    }

    fn point(v: f64) -> Option<Iv> {
        Iv::new(v, v)
    }

    fn hull(products: [f64; 4]) -> Option<Iv> {
        let lo = products.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = products.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        Iv::new(lo, hi)
    }
}

/// Nesting of lets and calls followed before giving up.
const DEPTH: u32 = 64;

impl Walk<'_, '_, '_> {
    /// The number of iterations of `for i in lo..hi`, when it is static.
    pub fn iterations(&self, lo: &Expr, hi: &Expr) -> Option<u64> {
        let (a, b) = (self.interval(lo, 0)?, self.interval(hi, 0)?);
        // Integer additions are exact throughout ±SATURATION. By monotonicity
        // starting at floor(lo) takes at least as many steps as starting at lo.
        let upper = (b.hi.ceil() - a.lo.floor()).max(0.0) as u64;
        if a.lo.fract() == 0.0 || upper > crate::limits::LOOP_ITERATIONS + 1 {
            return Some(upper);
        }
        // For fractions, ceil(hi - lo) can round down: -9.9..-3.9 takes
        // seven binary64 increments. Count as the evaluator does, from the
        // smallest start to the largest end (at most 4097 increments).
        let mut counter = a.lo;
        let mut count = 0;
        while counter < b.hi {
            counter += 1.0;
            count += 1;
        }
        Some(count)
    }

    /// The values a loop counter `i` of `lo..hi` takes: `lo, lo + 1, …`
    /// while below `hi`. Only when `lo` is one whole number and `hi` is at
    /// most a whole number is the last value at most `hi - 1`; otherwise
    /// (`0.5..2` takes 1.5) the sound upper end is `hi` itself.
    pub fn counter_range(&self, lo: &Expr, hi: &Expr) -> Option<(f64, f64)> {
        let (a, b) = (self.interval(lo, 0)?, self.interval(hi, 0)?);
        let whole = a.lo == a.hi && a.lo.fract() == 0.0 && b.hi.fract() == 0.0;
        let top = if whole { b.hi - 1.0 } else { b.hi };
        Some((a.lo, top.max(a.lo)))
    }

    pub fn interval(&self, e: &Expr, depth: u32) -> Option<Iv> {
        if depth > DEPTH {
            return None;
        }
        match &e.kind {
            ExprKind::Num(n) => Iv::point(n.base_value()),
            ExprKind::Name(NameRef::Ident(id)) => {
                if let Some(local) = self.local(&id.name) {
                    let (lo, hi) = local.range?;
                    return Iv::new(lo, hi);
                }
                match self.cx.g.names.get(&id.name)? {
                    Global::Param(i) => {
                        let (lo, hi) = self.cx.g.params.get(*i)?.range?;
                        Iv::new(lo, hi)
                    }
                    // Memoised by `body::lets`: re-walking the initialiser
                    // here would cost 2^n on a chain of lets that each
                    // name the previous one twice.
                    Global::Let(i) => self.cx.let_ivs.get(*i).copied().flatten(),
                    _ => None,
                }
            }
            ExprKind::Field { base, name } => {
                let ExprKind::Name(NameRef::Ident(ns)) = &base.kind else { return None };
                let snap = hostsig::snapshot(self.namespace(ns)?, &name.name)?;
                match snap.ty {
                    SnapTy::Const(c) => Iv::point(f64::from(self.host_const(c))),
                    _ => None,
                }
            }
            ExprKind::Call(call) => {
                let ExprKind::Name(NameRef::Ident(f)) = &call.callee.kind else { return None };
                if self.local(&f.name).is_some() || self.cx.g.names.contains_key(&f.name) {
                    return None;
                }
                let next = depth.saturating_add(1);
                match (f.name.as_str(), call.args.as_slice()) {
                    ("len", [xs]) => match self.cx.types.get(xs.id.0 as usize)?.as_ref()? {
                        Type::Array(_, n) | Type::List(_, n) => Iv::new(0.0, f64::from(*n)),
                        _ => None,
                    },
                    ("min", [a, b]) => {
                        let (a, b) = (self.interval(a, next), self.interval(b, next));
                        match (a, b) {
                            (Some(a), Some(b)) => Iv::new(a.lo.min(b.lo), a.hi.min(b.hi)),
                            // `min(e, K)` is at most K whatever `e` is; its
                            // lower end is unknown.
                            (None, Some(k)) | (Some(k), None) => Iv::new(-SATURATION, k.hi),
                            (None, None) => None,
                        }
                    }
                    ("max", [a, b]) => {
                        let (a, b) = (self.interval(a, next)?, self.interval(b, next)?);
                        Iv::new(a.lo.max(b.lo), a.hi.max(b.hi))
                    }
                    ("floor" | "ceil" | "round", [a]) => {
                        let a = self.interval(a, next)?;
                        Iv::new(a.lo.floor(), a.hi.ceil())
                    }
                    ("abs", [a]) => {
                        let a = self.interval(a, next)?;
                        let lo = if a.lo <= 0.0 && a.hi >= 0.0 { 0.0 } else { a.lo.abs().min(a.hi.abs()) };
                        Iv::new(lo, a.lo.abs().max(a.hi.abs()))
                    }
                    _ => None,
                }
            }
            ExprKind::Unary { op: UnOp::Neg, expr } => {
                let a = self.interval(expr, depth.saturating_add(1))?;
                Iv::new(-a.hi, -a.lo)
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let next = depth.saturating_add(1);
                let (a, b) = (self.interval(lhs, next)?, self.interval(rhs, next)?);
                match op {
                    BinOp::Add => Iv::new(a.lo + b.lo, a.hi + b.hi),
                    BinOp::Sub => Iv::new(a.lo - b.hi, a.hi - b.lo),
                    BinOp::Mul => Iv::hull([a.lo * b.lo, a.lo * b.hi, a.hi * b.lo, a.hi * b.hi]),
                    BinOp::Div if b.lo > 0.0 || b.hi < 0.0 => {
                        Iv::hull([a.lo / b.lo, a.lo / b.hi, a.hi / b.lo, a.hi / b.hi])
                    }
                    BinOp::Rem if b.lo > 0.0 => Iv::new(0.0, b.hi),
                    _ => None,
                }
            }
            ExprKind::Ternary { then, otherwise, .. } => {
                let next = depth.saturating_add(1);
                let (a, b) = (self.interval(then, next)?, self.interval(otherwise, next)?);
                Iv::new(a.lo.min(b.lo), a.hi.max(b.hi))
            }
            _ => None,
        }
    }
}
