//! The evaluator: expressions, places, the meters and how a stop becomes a
//! diagnostic. Statements and calls are in `stmt`, builtins in `stdlib`.
//!
//! Charges mirror `bound::walk` line by line (same rows of `cost 1`, same
//! places), so a run never spends more than the static bound of what it ran.

use super::math::total;
use super::ops::{binary_value, vec_ctor};
use super::place::{index_key, Key};
use super::value::{negate, rgba, swizzle, Fault};
use super::{Budget, Value};
use crate::ast::{BinOp, Expr, ExprKind, Ident, NameRef, UnOp, VecDim};
use crate::bound::{depth_diagnostic, fee, spaced};
use crate::check::{Checked, Res};
use crate::diag::{clip, Code, Diagnostic};
use crate::limits;
use crate::span::Span;
use crate::ty::Type;

/// Why an evaluation stopped.
#[derive(Debug)]
pub(crate) enum Stop {
    /// The fuel ran out at this span (`E-BUD-001`).
    Fuel(Span),
    /// The values held at once went over the working memory (`E-LIM-005`).
    Memory(Span),
    Fault(Fault, Span),
    Diag(Box<Diagnostic>),
}

/// What is being evaluated: it decides the code for a read of a run-time
/// value, which the checker already refuses (defence in depth).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Site {
    /// A top-level `let` (`E-EFF-004`).
    Let,
    /// A slot or a generator header (`E-SLT-002`).
    Slot,
    /// A T1 `view` body emitting `MDL1` (`HOSTS.md` §3.1).
    View,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Meter {
    pub used: u64,
    pub budget: Budget,
    /// Bytes of values held by params, lets and locals.
    pub held: usize,
}

pub(crate) enum Slot {
    Value(Value),
    /// A `for x in xs` alias of an element of a local (§5.1): reads and
    /// writes go through to the root local.
    Alias { root: usize, path: Vec<Key> },
}

pub(crate) struct Local {
    pub name: String,
    pub slot: Slot,
}

pub(crate) struct Machine<'c, 'a> {
    pub ch: &'c Checked<'a>,
    /// By param index.
    pub params: Vec<Value>,
    /// By let index; `None` until folded.
    pub lets: Vec<Option<Value>>,
    pub locals: Vec<Local>,
    /// Where the current function's locals start.
    pub frame: usize,
    pub depth: u32,
    /// Expressions, blocks and calls being evaluated (`limits::EVAL_DEPTH`).
    pub nest: u32,
    pub meter: Meter,
    pub site: Site,
    pub view: Option<(crate::drawlist::view_eval::ViewEnv, crate::drawlist::Encoder)>,
    /// Headers of the `while` loops being run, innermost last: running out
    /// of fuel inside one is reported at its header (§6.3).
    pub whiles: Vec<Span>,
    pub path_buf: Option<crate::drawlist::view_eval::ActivePath>,
    /// Set while a `pet.pattern` runs for one cat: `body.*` reads that cat's
    /// measurements and the `path.*` verbs cut the current panel.
    pub cut: Option<crate::outfit::pattern::Cut>,
}

impl<'c, 'a> Machine<'c, 'a> {
    pub fn new(ch: &'c Checked<'a>, budget: Budget, site: Site) -> Machine<'c, 'a> {
        Machine {
            ch,
            params: Vec::new(),
            lets: vec![None; ch.globals.lets.len()],
            locals: Vec::new(),
            frame: 0,
            depth: 0,
            nest: 0,
            meter: Meter { used: 0, budget, held: 0 },
            site,
            view: None,
            whiles: Vec::new(),
            path_buf: None,
            cut: None,
        }
    }

    /// Charges a node's fee from `bound::fee`, the rates the static walk
    /// charges too; a fee that cannot be priced is a fault.
    pub fn charge_fee(&mut self, fee: Option<u64>, span: Span) -> Result<(), Stop> {
        self.charge(fee.ok_or(Stop::Fault(Fault::Shape, span))?, span)
    }

    pub fn charge(&mut self, fuel: u64, span: Span) -> Result<(), Stop> {
        self.meter.used = self.meter.used.saturating_add(fuel);
        if self.meter.used > self.meter.budget.fuel {
            return Err(Stop::Fuel(self.whiles.last().copied().unwrap_or(span)));
        }
        Ok(())
    }

    /// Counts a value that stays alive (a param, a let, a local).
    pub fn hold(&mut self, v: &Value, span: Span) -> Result<(), Stop> {
        let bytes = (v.slots() as usize).saturating_mul(8);
        self.meter.held = self.meter.held.saturating_add(bytes);
        if self.meter.held > self.meter.budget.work_bytes {
            return Err(Stop::Memory(span));
        }
        Ok(())
    }

    pub fn bind(&mut self, name: &str, v: Value, span: Span) -> Result<(), Stop> {
        self.hold(&v, span)?;
        self.locals.push(Local { name: name.to_string(), slot: Slot::Value(v) });
        Ok(())
    }

    /// Drops the locals declared after `mark`.
    pub fn release(&mut self, mark: usize) {
        while self.locals.len() > mark {
            if let Some(Local { slot: Slot::Value(v), .. }) = self.locals.pop() {
                let bytes = (v.slots() as usize).saturating_mul(8);
                self.meter.held = self.meter.held.saturating_sub(bytes);
            }
        }
    }

    /// The checked type of `e`. One the checker did not record is a broken
    /// invariant, reported as a fault, never read as `Unit`.
    pub fn ty(&self, e: &Expr) -> Result<&'c Type, Stop> {
        self.ch.ty(e.id).ok_or(Stop::Fault(Fault::Shape, e.span))
    }


    pub fn fault(&self, fault: Fault, span: Span) -> Stop {
        Stop::Fault(fault, span)
    }

    /// A read of something that has no value at bake time.
    #[cold]
    #[inline(never)]
    pub fn not_at_bake(&self, span: Span) -> Stop {
        let (code, place) = match self.site {
            Site::Let => (Code::EEff004, "a top-level `let`"),
            Site::Slot => (Code::ESlt002, "a slot"),
            Site::View => (Code::EEff004, "a baked `view`"),
        };
        let text = clip(span.slice(self.ch.source).trim());
        Stop::Diag(Box::new(
            Diagnostic::new(code, span, format!("`{text}` has no value at bake time, where {place} is computed"))
                .fix("compute it from params, top-level lets and literals; read run-time values in a `fn` used by `view` or a shader."),
        ))
    }

    /// The diagnostic of a stop.
    #[inline(never)]
    pub fn report(&self, stop: Stop) -> Diagnostic {
        match stop {
            Stop::Fuel(span) => Diagnostic::new(
                Code::EBud001,
                span,
                format!("the bake ran out of fuel here; the budget is {}", spaced(self.meter.budget.fuel)),
            )
            .fix("lower the generator and loop bounds used by slots and top-level lets."),
            Stop::Memory(span) => Diagnostic::new(
                Code::ELim005,
                span,
                format!("folding holds more than {} bytes of values here", spaced(self.meter.budget.work_bytes as u64)),
            )
            .fix("keep fewer copies of large arrays and records in top-level lets."),
            Stop::Fault(Fault::Pair, span) => Diagnostic::new(
                Code::ESlt003,
                span,
                "a `scheme(light, dark)` pair is used where one colour is needed",
            )
            .fix("use the pair only in a `#light / #dark` slot position, or pass one of its two colours."),
            Stop::Fault(Fault::Shape, span) => Diagnostic::new(
                Code::ETyp001,
                span,
                "this value does not have the type the checker gave it (a compiler bug; please report it)",
            ),
            Stop::Diag(d) => *d,
        }
    }

    pub fn all(&mut self, items: &[Expr]) -> Result<Vec<Value>, Stop> {
        // A plain loop: `collect` over a `Result` iterator puts a large
        // adapter frame on the recursive path.
        let mut out = Vec::with_capacity(items.len());
        for e in items {
            out.push(self.expr(e)?);
        }
        Ok(out)
    }

    /// One more level of native recursion; the checker bounds it statically
    /// (`bound::walk`, `Cost::depth`), so this is defence in depth (LANGUAGE.md §3.4).
    pub fn enter(&mut self, span: Span) -> Result<(), Stop> {
        if self.nest >= limits::EVAL_DEPTH {
            return Err(Stop::Diag(Box::new(depth_diagnostic(span, self.nest))));
        }
        self.nest = self.nest.saturating_add(1);
        Ok(())
    }

    pub fn leave(&mut self) {
        self.nest = self.nest.saturating_sub(1);
    }

    pub fn expr(&mut self, e: &Expr) -> Result<Value, Stop> {
        self.enter(e.span)?;
        let v = self.expr_inner(e);
        self.leave();
        v
    }

    // Every arm is out of line so the frame on the recursive path is the
    // dispatcher plus the one arm being evaluated (§3.4: native depth is
    // bounded by `limits::EVAL_DEPTH`, and each level must stay small).
    fn expr_inner(&mut self, e: &Expr) -> Result<Value, Stop> {
        match &e.kind {
            ExprKind::Num(_) | ExprKind::Color(_) | ExprKind::Str(_) | ExprKind::Bool(_) => self.literal(e),
            ExprKind::Name(name) => {
                self.charge_fee(fee::expr(self.ch, e), e.span)?;
                self.name(e, name)
            }
            ExprKind::VecCtor { dim, args } => self.vector(e, *dim, args),
            ExprKind::Array(items) => self.array(e, items),
            ExprKind::Record(fields) => self.record(e, fields),
            ExprKind::Unary { op, expr } => self.unary(e, *op, expr),
            ExprKind::Binary { op, lhs, rhs } => self.binary(e, *op, lhs, rhs),
            ExprKind::Ternary { cond, then, otherwise } => self.ternary(e, cond, then, otherwise),
            ExprKind::Field { base, name } => self.field(e, base, name),
            ExprKind::Index { base, index } => self.index(e, base, index),
            ExprKind::Call(c) => self.call(c)?.ok_or(Stop::Fault(Fault::Shape, e.span)),
        }
    }

    #[inline(never)]
    fn literal(&mut self, e: &Expr) -> Result<Value, Stop> {
        self.charge_fee(fee::expr(self.ch, e), e.span)?;
        Ok(match &e.kind {
            ExprKind::Num(n) => Value::Num(total(n.base_value())),
            ExprKind::Color(c) => Value::Color(rgba(*c)),
            ExprKind::Str(s) => Value::Str(s.clone()),
            ExprKind::Bool(b) => Value::Bool(*b),
            _ => return Err(Stop::Fault(Fault::Shape, e.span)),
        })
    }

    #[inline(never)]
    fn vector(&mut self, e: &Expr, dim: VecDim, args: &[Expr]) -> Result<Value, Stop> {
        let values = self.all(args)?;
        self.charge_fee(fee::expr(self.ch, e), e.span)?;
        vec_ctor(dim, &values).map_err(|f| self.fault(f, e.span))
    }

    #[inline(never)]
    fn array(&mut self, e: &Expr, items: &[Expr]) -> Result<Value, Stop> {
        let values = self.all(items)?;
        self.charge_fee(fee::expr(self.ch, e), e.span)?;
        Ok(Value::Array(values))
    }

    #[inline(never)]
    fn record(&mut self, e: &Expr, fields: &[(Ident, Expr)]) -> Result<Value, Stop> {
        let mut out = Vec::with_capacity(fields.len());
        for (key, v) in fields {
            out.push((key.name.clone(), self.expr(v)?));
        }
        self.charge_fee(fee::expr(self.ch, e), e.span)?;
        Ok(Value::Record(out))
    }

    #[inline(never)]
    fn unary(&mut self, e: &Expr, op: UnOp, expr: &Expr) -> Result<Value, Stop> {
        let v = self.expr(expr)?;
        self.charge_fee(fee::expr(self.ch, e), e.span)?;
        match op {
            UnOp::Neg => negate(&v),
            UnOp::Not => v.boolean().map(|b| Value::Bool(!b)),
        }
        .map_err(|f| self.fault(f, e.span))
    }

    #[inline(never)]
    fn ternary(&mut self, e: &Expr, cond: &Expr, then: &Expr, otherwise: &Expr) -> Result<Value, Stop> {
        let c = self.expr(cond)?.boolean().map_err(|f| self.fault(f, cond.span))?;
        self.charge_fee(fee::expr(self.ch, e), e.span)?;
        self.expr(if c { then } else { otherwise })
    }

    #[inline(never)]
    fn index(&mut self, e: &Expr, base: &Expr, index: &Expr) -> Result<Value, Stop> {
        match self.place_read(e)? {
            Some(v) => Ok(v),
            None => {
                let b = self.expr(base)?;
                let i = self.expr(index)?.num().map_err(|f| self.fault(f, index.span))?;
                self.charge_fee(fee::expr(self.ch, e), e.span)?;
                self.element(e, &b, &[Key::Index(index_key(i))])
            }
        }
    }

    #[inline(never)]
    fn name(&mut self, e: &Expr, name: &NameRef) -> Result<Value, Stop> {
        let NameRef::Ident(ident) = name else { return Err(self.not_at_bake(e.span)) };
        match self.ch.res(e.id).ok_or(Stop::Fault(Fault::Shape, e.span))? {
            Res::Local => {
                let i = self.local_index(&ident.name).ok_or(Stop::Fault(Fault::Shape, e.span))?;
                let (root, path) = self.resolve(i).ok_or(Stop::Fault(Fault::Shape, e.span))?;
                let v = self.local_value(root).ok_or(Stop::Fault(Fault::Shape, e.span))?;
                self.element(e, v, &path)
            }
            Res::Param(i) => self.params.get(i).cloned().ok_or(Stop::Fault(Fault::Shape, e.span)),
            Res::Let(i) => self.lets.get(i).cloned().flatten().ok_or_else(|| {
                Stop::Diag(Box::new(Diagnostic::new(
                    Code::ERec001,
                    e.span,
                    format!("`{}` is used before it is folded (a cycle of top-level lets)", ident.name),
                )))
            }),
            _ => Err(self.not_at_bake(e.span)),
        }
    }

    #[inline(never)]
    fn binary(&mut self, e: &Expr, op: BinOp, lhs: &Expr, rhs: &Expr) -> Result<Value, Stop> {
        let l = self.expr(lhs)?;
        if matches!(op, BinOp::And | BinOp::Or) {
            let a = l.boolean().map_err(|f| self.fault(f, lhs.span))?;
            if a == (op == BinOp::Or) {
                self.charge_fee(fee::expr(self.ch, e), e.span)?;
                return Ok(Value::Bool(a));
            }
        }
        let r = self.expr(rhs)?;
        self.charge_fee(fee::expr(self.ch, e), e.span)?;
        binary_value(op, &l, &r).map_err(|f| self.fault(f, e.span))
    }

    #[inline(never)]
    fn field(&mut self, e: &Expr, base: &Expr, name: &Ident) -> Result<Value, Stop> {
        match self.ch.res(e.id) {
            Some(Res::HostConst(_, value)) => {
                self.charge_fee(fee::expr(self.ch, e), e.span)?;
                Ok(Value::Num(f64::from(value)))
            }
            Some(Res::ZjColor(c)) => {
                self.charge_fee(fee::expr(self.ch, e), e.span)?;
                Ok(Value::Color(rgba(crate::lex::Rgba(c))))
            }
            Some(Res::Kit(t)) if self.view.is_some() => {
                self.charge_fee(fee::expr(self.ch, e), e.span)?;
                let v = self.view.as_ref().unwrap().0.resolve_kit(t.name);
                Ok(v)
            }
            Some(Res::Snapshot(ns)) if self.view.is_some() => {
                if let Some(v) = self.view.as_ref().and_then(|(env, _)| env.resolve_snapshot(ns.name(), &name.name)) {
                    self.charge_fee(fee::expr(self.ch, e), e.span)?;
                    return Ok(v);
                }
                Err(self.not_at_bake(e.span))
            }
            Some(Res::Phrase) if self.view.is_some() => {
                self.charge_fee(fee::expr(self.ch, e), e.span)?;
                let v = self.view.as_ref().unwrap().0.resolve_phrase(&name.name);
                Ok(Value::Str(v))
            }
            Some(Res::Snapshot(crate::check::sig::host::Ns::Body)) => {
                let Some(body) = self.cut.as_ref().map(|c| c.body) else { return Err(self.not_at_bake(e.span)) };
                let v = body.get(&name.name).ok_or(Stop::Fault(Fault::Shape, e.span))?;
                self.charge_fee(fee::expr(self.ch, e), e.span)?;
                Ok(Value::Num(v))
            }
            Some(Res::StateField(_) | Res::SaveField(_) | Res::Kit(_) | Res::Snapshot(_) | Res::Phrase) => {
                Err(self.not_at_bake(e.span))
            }
            Some(Res::Swizzle(_)) => {
                let v = self.expr(base)?;
                self.charge_fee(fee::expr(self.ch, e), e.span)?;
                swizzle(&v, &name.name).map_err(|f| self.fault(f, e.span))
            }
            _ => match self.place_read(e)? {
                Some(v) => Ok(v),
                None => {
                    let v = self.expr(base)?;
                    self.charge_fee(fee::expr(self.ch, e), e.span)?;
                    self.element(e, &v, &[Key::Field(name.name.clone())])
                }
            },
        }
    }

}
