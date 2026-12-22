//! Statements, bounded loops, assignment to locals and user function calls
//! (§5.1, §6.2, §6.3), charged as `bound::walk` charges them.

use super::eval::{Local, Machine, Slot, Stop};
use super::place::{index_key, walk, Key};
use super::math::total;
use super::value::{arithmetic, swizzle, swizzle_write, Fault};
use super::Value;
use crate::ast::{AssignOp, BinOp, Block, Call, Expr, ForIter, Ident, NameRef, Place, PlaceStep, Stmt, StmtKind};
use crate::bound::{cost, fee};
use crate::check::Res;
use crate::diag::{Code, Diagnostic};
use crate::limits;
use crate::span::Span;

/// How a statement ended.
pub(crate) enum Flow {
    Next,
    Break,
    Continue,
    Return(Option<Value>),
}

impl Machine<'_, '_> {
    pub fn call(&mut self, c: &Call) -> Result<Option<Value>, Stop> {
        match self.ch.res(c.id).ok_or(Stop::Fault(Fault::Shape, c.span))? {
            Res::User(i) => self.call_user(i, c),
            Res::Builtin(f) => self.builtin(f, c).map(Some),
            Res::Host(h) if h.ns == crate::check::sig::host::Ns::Asset && h.name == "image" => {
                let Some(crate::ast::ExprKind::Str(id)) = c.args.first().map(|a| &a.kind) else {
                    return Err(self.fault(Fault::Shape, c.span));
                };
                let slot = self
                    .ch
                    .images
                    .iter()
                    .position(|s| s == id)
                    .ok_or_else(|| self.fault(Fault::Shape, c.span))?;
                Ok(Some(Value::Image(slot as u16)))
            }
            Res::Host(h) if self.view.is_some() => crate::drawlist::view_eval::eval_host_call(self, h, c),
            Res::Host(h) if self.cut.is_some() && h.ns == crate::check::sig::host::Ns::Path => {
                crate::outfit::pattern::verb(self, h, c).map(|()| None)
            }
            _ => Err(self.not_at_bake(c.span)),
        }
    }

    fn call_user(&mut self, i: usize, c: &Call) -> Result<Option<Value>, Stop> {
        self.enter(c.span)?;
        let v = self.call_user_inner(i, c);
        self.leave();
        v
    }

    fn call_user_inner(&mut self, i: usize, c: &Call) -> Result<Option<Value>, Stop> {
        let ch = self.ch;
        let Some(f) = ch.globals.fns.get(i) else { return Err(self.fault(Fault::Shape, c.span)) };
        let args = self.all(&c.args)?;
        self.charge_fee(fee::call(ch, c), c.span)?;
        if self.depth >= limits::CALL_DEPTH {
            return Err(call_depth(c.span, &f.name.name));
        }
        let saved = self.frame;
        self.frame = self.locals.len();
        self.depth = self.depth.saturating_add(1);
        for (p, v) in f.params.iter().zip(args) {
            self.bind(&p.name.name, v, p.name.span)?;
        }
        let flow = self.block(&f.body)?;
        let mark = self.frame;
        self.release(mark);
        self.frame = saved;
        self.depth = self.depth.saturating_sub(1);
        Ok(match flow {
            Flow::Return(v) => v,
            _ => None,
        })
    }

    pub fn block(&mut self, b: &Block) -> Result<Flow, Stop> {
        self.enter(b.span)?;
        let flow = self.block_inner(b);
        self.leave();
        flow
    }

    fn block_inner(&mut self, b: &Block) -> Result<Flow, Stop> {
        let mark = self.locals.len();
        let mut flow = Flow::Next;
        for s in &b.stmts {
            flow = self.stmt(s)?;
            if !matches!(flow, Flow::Next) {
                break;
            }
        }
        self.release(mark);
        Ok(flow)
    }

    // Out of line, as are the loops and `assign`, so a block level on the
    // recursive path costs only the frames of the statement it runs (LANGUAGE.md §3.4).
    #[inline(never)]
    fn stmt(&mut self, s: &Stmt) -> Result<Flow, Stop> {
        let fuel = fee::stmt(self.ch, &s.kind).ok_or(Stop::Fault(Fault::Shape, s.span))?;
        match &s.kind {
            StmtKind::Let(b) | StmtKind::Var(b) => {
                let v = self.expr(&b.init)?;
                self.charge(fuel, s.span)?;
                self.bind(&b.name.name, v, s.span)?;
                Ok(Flow::Next)
            }
            StmtKind::Assign { place, op, value } => self.assign(place, *op, value, fuel).map(|()| Flow::Next),
            StmtKind::If(i) => {
                for arm in std::iter::once(&i.first).chain(&i.else_ifs) {
                    let c = self.expr(&arm.cond)?.boolean().map_err(|f| self.fault(f, arm.cond.span))?;
                    self.charge(fuel, arm.cond.span)?;
                    if c {
                        return self.block(&arm.body);
                    }
                }
                match &i.else_body {
                    Some(b) => self.block(b),
                    None => Ok(Flow::Next),
                }
            }
            StmtKind::For { var, iter, body, .. } => {
                let header = Span { start: s.span.start, end: body.span.start };
                match iter {
                    ForIter::Range { lo, hi } => self.range_loop(header, var, lo, hi, body, fuel),
                    ForIter::Each(xs) => self.each_loop(header, var, xs, body, fuel),
                }
            }
            StmtKind::While { cond, body } => {
                let header = Span { start: s.span.start, end: body.span.start };
                self.while_loop(header, cond, body, fuel)
            }
            StmtKind::Return(e) => {
                let v = match e {
                    Some(e) => Some(self.expr(e)?),
                    None => None,
                };
                self.charge(fuel, s.span)?;
                Ok(Flow::Return(v))
            }
            StmtKind::Break => self.charge(fuel, s.span).map(|()| Flow::Break),
            StmtKind::Continue => self.charge(fuel, s.span).map(|()| Flow::Continue),
            StmtKind::Call(c) => self.call(c).map(|_| Flow::Next),
            StmtKind::DrawPath { call, body } => {
                if self.view.is_none() {
                    return Err(self.not_at_bake(call.span));
                }
                crate::drawlist::view_eval::eval_draw_path(self, call, body)
            }
        }
    }

    /// The numbers `lo, lo + 1, …` below `hi` (§6.3), as numbers.
    pub fn range(&mut self, lo: &Expr, hi: &Expr) -> Result<(f64, f64), Stop> {
        let a = self.expr(lo)?.num().map_err(|f| self.fault(f, lo.span))?;
        let b = self.expr(hi)?.num().map_err(|f| self.fault(f, hi.span))?;
        Ok((a, b))
    }

    /// The defence behind the checker's static bound (`E-BND-002`).
    pub fn iteration(&self, n: u64, header: Span) -> Result<(), Stop> {
        if n > limits::LOOP_ITERATIONS {
            return Err(Stop::Diag(Box::new(Diagnostic::new(
                Code::EBnd002,
                header,
                format!("this loop runs more than {} times", limits::LOOP_ITERATIONS),
            ))));
        }
        Ok(())
    }

    /// `while cond { … }` (§6.3): every pass pays the condition's nodes,
    /// `fuel` for its branch and back-edge, and the body, so only the fuel
    /// ends a loop whose condition never turns false.
    #[inline(never)]
    fn while_loop(&mut self, header: Span, cond: &Expr, body: &Block, fuel: u64) -> Result<Flow, Stop> {
        self.whiles.push(header);
        let flow = self.while_passes(header, cond, body, fuel);
        self.whiles.pop();
        flow
    }

    fn while_passes(&mut self, header: Span, cond: &Expr, body: &Block, fuel: u64) -> Result<Flow, Stop> {
        loop {
            let go = self.expr(cond)?.boolean().map_err(|f| self.fault(f, cond.span))?;
            if !go {
                return Ok(Flow::Next);
            }
            self.charge(fuel, header)?;
            match self.block(body)? {
                Flow::Break => return Ok(Flow::Next),
                Flow::Return(v) => return Ok(Flow::Return(v)),
                Flow::Next | Flow::Continue => {}
            }
        }
    }

    #[inline(never)]
    fn range_loop(&mut self, header: Span, var: &Ident, lo: &Expr, hi: &Expr, body: &Block, fuel: u64) -> Result<Flow, Stop> {
        let (mut i, end) = self.range(lo, hi)?;
        let mut n = 0u64;
        while i < end {
            n = n.saturating_add(1);
            self.iteration(n, header)?;
            self.charge(fuel, header)?;
            let mark = self.locals.len();
            self.bind(&var.name, Value::Num(i), var.span)?;
            let flow = self.block(body)?;
            self.release(mark);
            match flow {
                Flow::Break => break,
                Flow::Return(v) => return Ok(Flow::Return(v)),
                Flow::Next | Flow::Continue => {}
            }
            i = total(i + 1.0);
        }
        Ok(Flow::Next)
    }

    /// `for x in xs`: over a place rooted in a local, `x` is an alias of each
    /// element (§5.1); over anything else, a copy of each element.
    #[inline(never)]
    fn each_loop(&mut self, header: Span, var: &Ident, xs: &Expr, body: &Block, fuel: u64) -> Result<Flow, Stop> {
        let (at, path) = match self.place_keys(xs)? {
            Some((root, keys)) => match (&root.kind, self.ch.res(root.id)) {
                (crate::ast::ExprKind::Name(NameRef::Ident(id)), Some(Res::Local)) => {
                    let i = self.local_index(&id.name).ok_or(Stop::Fault(Fault::Shape, root.span))?;
                    let (at, mut path) = self.resolve(i).ok_or(Stop::Fault(Fault::Shape, root.span))?;
                    path.extend(keys);
                    (at, path)
                }
                _ => {
                    let (v, mut path) = self.root(root)?;
                    path.extend(keys);
                    let items = walk(v, &path).map_err(|f| self.fault(f, xs.span))?.cloned();
                    return self.each_copy(header, var, xs, items, body, fuel);
                }
            },
            None => {
                let v = self.expr(xs)?;
                return self.each_copy(header, var, xs, Some(v), body, fuel);
            }
        };
        let len = match self.locals.get(at).map(|l| &l.slot) {
            Some(Slot::Value(v)) => match walk(v, &path).map_err(|f| self.fault(f, xs.span))? {
                Some(Value::Array(items)) => items.len(),
                Some(_) => return Err(self.fault(Fault::Shape, xs.span)),
                None => 0,
            },
            _ => return Err(self.fault(Fault::Shape, xs.span)),
        };
        for k in 0..len {
            self.iteration(k as u64 + 1, header)?;
            self.charge(fuel, header)?;
            let mark = self.locals.len();
            let mut p = path.clone();
            p.push(Key::Index(k));
            self.locals.push(Local { name: var.name.clone(), slot: Slot::Alias { root: at, path: p } });
            let flow = self.block(body)?;
            self.release(mark);
            match flow {
                Flow::Break => break,
                Flow::Return(v) => return Ok(Flow::Return(v)),
                Flow::Next | Flow::Continue => {}
            }
        }
        Ok(Flow::Next)
    }

    #[inline(never)]
    fn each_copy(&mut self, header: Span, var: &Ident, xs: &Expr, items: Option<Value>, body: &Block, fuel: u64) -> Result<Flow, Stop> {
        let items = match items {
            Some(Value::Array(items)) => items,
            Some(_) => return Err(self.fault(Fault::Shape, xs.span)),
            None => match Value::zero(self.ty(xs)?) {
                Some(Value::Array(items)) => items,
                _ => return Err(self.fault(Fault::Shape, xs.span)),
            },
        };
        for (k, item) in items.into_iter().enumerate() {
            self.iteration(k as u64 + 1, header)?;
            self.charge(fuel, header)?;
            let mark = self.locals.len();
            self.bind(&var.name, item, var.span)?;
            let flow = self.block(body)?;
            self.release(mark);
            match flow {
                Flow::Break => break,
                Flow::Return(v) => return Ok(Flow::Return(v)),
                Flow::Next | Flow::Continue => {}
            }
        }
        Ok(Flow::Next)
    }

    /// `place op= value` on a local `var` or through a `for` alias of one.
    /// A write out of range is ignored (§6.5).
    #[inline(never)]
    fn assign(&mut self, place: &Place, op: AssignOp, value: &Expr, fuel: u64) -> Result<(), Stop> {
        let v = self.expr(value)?;
        let mut keys = Vec::with_capacity(place.path.len());
        let mut swizzle_last = None;
        for (n, step) in place.path.iter().enumerate() {
            match step {
                PlaceStep::Field(f) if n + 1 == place.path.len() && is_swizzle(&f.name) => swizzle_last = Some(f.name.clone()),
                PlaceStep::Field(f) => keys.push(Key::Field(f.name.clone())),
                PlaceStep::Index(e) => {
                    let i = self.expr(e)?.num().map_err(|f| self.fault(f, e.span))?;
                    self.charge(cost::INDEX, e.span)?;
                    keys.push(Key::Index(index_key(i)));
                }
            }
        }
        self.charge(fuel, place.span)?;
        let NameRef::Ident(id) = &place.root else { return Err(self.not_at_bake(place.span)) };
        let i = self.local_index(&id.name).ok_or_else(|| self.not_at_bake(place.span))?;
        let (at, mut path) = self.resolve(i).ok_or(Stop::Fault(Fault::Shape, place.span))?;
        path.extend(keys);
        let span = place.span;
        let Some(Local { slot: Slot::Value(root), .. }) = self.locals.get_mut(at) else {
            return Err(Stop::Fault(Fault::Shape, span));
        };
        let Some(target) = walk_mut(root, &path).map_err(|f| Stop::Fault(f, span))? else { return Ok(()) };
        let bin = match op {
            AssignOp::Set => None,
            AssignOp::Add => Some(BinOp::Add),
            AssignOp::Sub => Some(BinOp::Sub),
            AssignOp::Mul => Some(BinOp::Mul),
            AssignOp::Div => Some(BinOp::Div),
        };
        let result = match (&swizzle_last, target.clone()) {
            (Some(letters), Value::Record(fields)) => {
                // A record field that happens to be spelled like a swizzle.
                let mut record = Value::Record(fields);
                let old = walk(&record, &[Key::Field(letters.clone())]).ok().flatten().cloned();
                let new = combine(bin, old.as_ref(), v).map_err(|f| Stop::Fault(f, span))?;
                if let Some(slot) = walk_mut(&mut record, &[Key::Field(letters.clone())]).map_err(|f| Stop::Fault(f, span))? {
                    *slot = new;
                }
                record
            }
            (Some(letters), mut whole) => {
                let old = swizzle(&whole, letters).map_err(|f| Stop::Fault(f, span))?;
                let new = combine(bin, Some(&old), v).map_err(|f| Stop::Fault(f, span))?;
                swizzle_write(&mut whole, letters, &new).map_err(|f| Stop::Fault(f, span))?;
                whole
            }
            (None, old) => combine(bin, Some(&old), v).map_err(|f| Stop::Fault(f, span))?,
        };
        *target = result;
        Ok(())
    }
}

#[cold]
#[inline(never)]
fn call_depth(span: Span, name: &str) -> Stop {
    Stop::Diag(Box::new(Diagnostic::new(
        Code::ELim003,
        span,
        format!("calls nest deeper than {} at `{name}`", limits::CALL_DEPTH),
    )))
}

fn is_swizzle(name: &str) -> bool {
    (1..=4).contains(&name.len()) && name.chars().all(|c| super::value::swizzle_index(c).is_some())
}

/// The new value of a place: `v`, or `old op v`.
fn combine(op: Option<BinOp>, old: Option<&Value>, v: Value) -> Result<Value, Fault> {
    match (op, old) {
        (None, _) => Ok(v),
        (Some(op), Some(old)) => arithmetic(op, old, &v),
        (Some(_), None) => Err(Fault::Shape),
    }
}

/// [`super::eval::walk`] for writing. `Ok(None)` when an index is out of
/// range, and the write is then ignored.
fn walk_mut<'v>(mut v: &'v mut Value, keys: &[Key]) -> Result<Option<&'v mut Value>, Fault> {
    for key in keys {
        v = match (v, key) {
            (Value::Array(items), Key::Index(i)) => match items.get_mut(*i) {
                Some(x) => x,
                None => return Ok(None),
            },
            (Value::Record(fields), Key::Field(name)) => match fields.iter_mut().find(|(n, _)| n == name) {
                Some((_, x)) => x,
                None => return Err(Fault::Shape),
            },
            _ => return Err(Fault::Shape),
        };
    }
    Ok(Some(v))
}
