//! Places at bake time: locals (and `for` aliases of them), params and
//! lets, followed along fields and indexes (§5, §5.1); an index out of range
//! reads the zero value (§6.5).

use super::eval::{Machine, Slot, Stop};
use super::value::Fault;
use super::Value;
use crate::ast::{Expr, ExprKind, NameRef};
use crate::bound::cost;
use crate::check::Res;

/// One step into an array or a record. An index that is negative or too
/// large is `usize::MAX`, which no array reaches.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Key {
    Index(usize),
    Field(String),
}

/// An array index from a number: floored (§5); out of range is `usize::MAX`.
pub(crate) fn index_key(n: f64) -> usize {
    let n = n.floor();
    if n < 0.0 || n >= usize::MAX as f64 {
        usize::MAX
    } else {
        n as usize
    }
}

/// Follows `keys` from `v`. `Ok(None)` when an index is out of range.
pub(crate) fn walk<'v>(mut v: &'v Value, keys: &[Key]) -> Result<Option<&'v Value>, Fault> {
    for key in keys {
        v = match (v, key) {
            (Value::Array(items), Key::Index(i)) => match items.get(*i) {
                Some(x) => x,
                None => return Ok(None),
            },
            (Value::Record(fields), Key::Field(name)) => match fields.iter().find(|(n, _)| n == name) {
                Some((_, x)) => x,
                None => return Err(Fault::Shape),
            },
            _ => return Err(Fault::Shape),
        };
    }
    Ok(Some(v))
}

impl Machine<'_, '_> {
    pub fn local_index(&self, name: &str) -> Option<usize> {
        let frame = self.locals.get(self.frame..)?;
        frame.iter().rposition(|l| l.name == name).map(|i| i.saturating_add(self.frame))
    }

    /// The value slot a local stands for, and the path into it.
    pub fn resolve(&self, i: usize) -> Option<(usize, Vec<Key>)> {
        match &self.locals.get(i)?.slot {
            Slot::Value(_) => Some((i, Vec::new())),
            Slot::Alias { root, path } => Some((*root, path.clone())),
        }
    }

    pub fn local_value(&self, i: usize) -> Option<&Value> {
        match &self.locals.get(i)?.slot {
            Slot::Value(v) => Some(v),
            Slot::Alias { .. } => None,
        }
    }

    /// `v` followed along `keys`; the zero value of `e`'s type when an index
    /// is out of range (§6.5).
    #[inline(never)]
    pub fn element(&self, e: &Expr, v: &Value, keys: &[Key]) -> Result<Value, Stop> {
        match walk(v, keys).map_err(|f| self.fault(f, e.span))? {
            Some(found) => Ok(found.clone()),
            None => Value::zero(self.ty(e)?).ok_or(Stop::Fault(Fault::Shape, e.span)),
        }
    }

    /// The root name and the keys of a place expression (`a.b[i].c`), with
    /// every index evaluated and charged as `bound::walk` charges it;
    /// `None` when `e` is not a place.
    pub fn place_keys<'e>(&mut self, e: &'e Expr) -> Result<Option<(&'e Expr, Vec<Key>)>, Stop> {
        // Decide before evaluating any index: an index chain over a computed
        // value is not a place, and its indexes are charged by the caller.
        if !crate::bound::fee::is_place(self.ch, e) {
            return Ok(None);
        }
        let mut keys = Vec::new();
        let mut cur = e;
        loop {
            match &cur.kind {
                ExprKind::Field { base, name } if !matches!(self.ch.res(cur.id), Some(Res::Swizzle(_))) => {
                    keys.push(Key::Field(name.name.clone()));
                    cur = base;
                }
                ExprKind::Index { base, index } => {
                    let i = self.expr(index)?.num().map_err(|f| self.fault(f, index.span))?;
                    self.charge(cost::INDEX, cur.span)?;
                    keys.push(Key::Index(index_key(i)));
                    cur = base;
                }
                ExprKind::Name(_) => break,
                _ => return Ok(None),
            }
        }
        keys.reverse();
        Ok(Some((cur, keys)))
    }

    /// The value a place's root name stands for, with the path into it when
    /// the root is a `for` alias.
    pub fn root(&self, root: &Expr) -> Result<(&Value, Vec<Key>), Stop> {
        let ExprKind::Name(NameRef::Ident(ident)) = &root.kind else { return Err(self.not_at_bake(root.span)) };
        let shape = Stop::Fault(Fault::Shape, root.span);
        match self.ch.res(root.id).ok_or(Stop::Fault(Fault::Shape, root.span))? {
            Res::Local => {
                let i = self.local_index(&ident.name).ok_or(shape)?;
                let (at, path) = self.resolve(i).ok_or(Stop::Fault(Fault::Shape, root.span))?;
                Ok((self.local_value(at).ok_or(Stop::Fault(Fault::Shape, root.span))?, path))
            }
            Res::Param(i) => Ok((self.params.get(i).ok_or(shape)?, Vec::new())),
            Res::Let(i) => Ok((self.lets.get(i).and_then(Option::as_ref).ok_or(shape)?, Vec::new())),
            _ => Err(self.not_at_bake(root.span)),
        }
    }

    /// Reads one element or field of a place without copying the rest
    /// (§17.1: the slots read plus 2 per index).
    pub fn place_read(&mut self, e: &Expr) -> Result<Option<Value>, Stop> {
        let Some((root, keys)) = self.place_keys(e)? else { return Ok(None) };
        self.charge_fee(crate::bound::fee::place_read(self.ch, e), e.span)?;
        let (v, mut path) = self.root(root)?;
        path.extend(keys);
        self.element(e, v, &path).map(Some)
    }
}
