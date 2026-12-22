//! The fee of one node of `cost 1` (§17.1), its children excluded: the one
//! place where a node's rate is chosen. The static walk (`bound::walk`)
//! and the bake evaluator (`fold`) both charge exactly these fees; they
//! differ only in what they do with them (sum the worst case, or meter one
//! run), and the VM will be the third caller. `None` means a type or a
//! resolution the fee needs was not recorded: the walk prices that as
//! unbounded, the evaluator reports a fault.

use super::cost;
use crate::ast::{AssignOp, BinOp, Call, Expr, ExprKind, ForIter, StmtKind};
use crate::check::types::components;
use crate::check::{Checked, Res};

/// Flattened slots of `e`'s value, at least 1.
pub(crate) fn slots(ch: &Checked<'_>, e: &Expr) -> Option<u64> {
    ch.ty(e.id).map(|t| u64::from(t.slots().max(1)))
}

/// Components of `e`'s value: 2–4 for a vector, 4 for a colour, else 1.
pub(crate) fn comps(ch: &Checked<'_>, e: &Expr) -> Option<u64> {
    ch.ty(e.id).map(components)
}

/// Whether `e` reads part of a place: a field (not a swizzle) or an index
/// chain down to a name. Such a read is charged [`place_read`] plus
/// [`cost::INDEX`] per index, not the node fees of the chain.
pub(crate) fn is_place(ch: &Checked<'_>, e: &Expr) -> bool {
    let mut cur = e;
    loop {
        match &cur.kind {
            ExprKind::Field { base, .. } if !matches!(ch.res(cur.id), Some(Res::Swizzle(_))) => cur = base,
            ExprKind::Index { base, .. } => cur = base,
            ExprKind::Name(_) => return true,
            _ => return false,
        }
    }
}

/// Reading one element or field of a place: the slots read (§17.1).
pub(crate) fn place_read(ch: &Checked<'_>, e: &Expr) -> Option<u64> {
    slots(ch, e)
}

/// The fee of an expression node that is not a call and not a place read.
pub(crate) fn expr(ch: &Checked<'_>, e: &Expr) -> Option<u64> {
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Color(_) => Some(cost::SCALAR),
        ExprKind::Name(_) | ExprKind::Array(_) | ExprKind::Record(_) => slots(ch, e),
        ExprKind::VecCtor { .. } | ExprKind::Unary { .. } => comps(ch, e),
        ExprKind::Binary { op: BinOp::Eq | BinOp::Ne, lhs, .. } => slots(ch, lhs),
        ExprKind::Binary { lhs, rhs, .. } => Some(comps(ch, lhs)?.max(comps(ch, rhs)?)),
        ExprKind::Ternary { .. } => Some(cost::SCALAR),
        ExprKind::Field { .. } => match ch.res(e.id) {
            Some(Res::StateField(_) | Res::SaveField(_) | Res::Kit(_) | Res::Snapshot(_) | Res::HostConst(..) | Res::ZjColor(_) | Res::Phrase) => {
                slots(ch, e)
            }
            Some(Res::Swizzle(n)) => Some(u64::from(n)),
            // A field of a computed record.
            _ => Some(cost::SCALAR),
        },
        // An element of a computed array.
        ExprKind::Index { .. } => Some(cost::INDEX),
        ExprKind::Call(c) => call(ch, c),
    }
}

/// The fee of a call to a user function or a builtin, arguments excluded:
/// a user call is `USER_CALL` plus its argument slots; a builtin is its
/// row's rate (`cost::builtin_fee`). Host calls and list methods are priced
/// by the walk from static facts (glyphs, points, list sizes) and never run
/// at bake time; they are `None` here.
pub(crate) fn call(ch: &Checked<'_>, c: &Call) -> Option<u64> {
    match ch.res(c.id)? {
        Res::User(_) => c.args.iter().try_fold(cost::USER_CALL, |s, a| Some(s.saturating_add(slots(ch, a)?))),
        Res::Builtin(f) => {
            let ret = components(ch.ty(c.id)?);
            let widest = c.args.iter().try_fold(ret, |m, a| Some(m.max(comps(ch, a)?)))?;
            Some(cost::builtin_fee(f, widest, c.args.len()))
        }
        _ => None,
    }
}

/// A statement's own fee: per condition for `if`, per iteration for `for` and `while`,
/// otherwise once. The call node accounts for the full cost of a call statement.
pub(crate) fn stmt(ch: &Checked<'_>, s: &StmtKind) -> Option<u64> {
    match s {
        StmtKind::Let(b) | StmtKind::Var(b) => slots(ch, &b.init),
        StmtKind::Assign { op, value, .. } => {
            let compound = u64::from(*op != AssignOp::Set);
            Some(cost::SCALAR.saturating_add(slots(ch, value)?).saturating_add(compound))
        }
        StmtKind::If(_) | StmtKind::Break | StmtKind::Continue | StmtKind::Return(_) => Some(cost::SCALAR),
        StmtKind::For { iter: ForIter::Range { .. }, .. } => Some(cost::RANGE_STEP),
        StmtKind::For { iter: ForIter::Each(_), .. } => Some(cost::ALIAS_STEP),
        StmtKind::While { .. } => Some(cost::WHILE_STEP),
        StmtKind::Call(_) | StmtKind::DrawPath { .. } => Some(0),
    }
}
