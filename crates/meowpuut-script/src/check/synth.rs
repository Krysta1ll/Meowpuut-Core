//! Compile-time validation and constant folding for `sfx.synth` patches
//! (`CANVAS.md` §9.2): constancy (`E-EFF-004`), field range & duration checks
//! (`E-TYP-005`), and `fx_table` capacity (`E-LIM-004`).

use std::collections::HashMap;

use super::effects::Fact;
use super::sig::enums::SYNTH_PATCH;
use super::types::{assignable, display, mismatch};
use super::{Checked, Cx, Res};
use crate::ast::{Block, Call, Expr, ExprId, ExprKind, File, ItemKind, Stmt, StmtKind};
use crate::diag::{suggest, Code, Diagnostic, Sink};
use crate::fold::{self, Budget, Machine, ParamOverrides, Site, Value};
use crate::limits;
use crate::mbc::fx::{SynthFilter, SynthKey, SynthPatch, SynthWave};
use crate::span::Span;
use crate::ty::Type;

/// One `sfx.synth(patch, ...)` call site in the AST.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SynthCall<'a> {
    pub call_id: ExprId,
    pub patch_expr: &'a Expr,
}

/// Collects every `sfx.synth(patch, ...)` call in `file` whose `Res` resolved
/// to `Ns::Sfx` `"synth"` and has at least one argument.
pub(crate) fn collect_calls<'a>(file: &'a File, res: &[Option<Res>]) -> Vec<SynthCall<'a>> {
    let mut out = Vec::new();
    for item in &file.items {
        match &item.kind {
            ItemKind::Fn(f) => walk_block(&f.body, res, &mut out),
            ItemKind::Handler(h) => walk_block(&h.body, res, &mut out),
            ItemKind::View(v) => walk_block(&v.body, res, &mut out),
            ItemKind::Let(b) => walk_expr(&b.init, res, &mut out),
            ItemKind::State(fields) => {
                for f in fields {
                    if let Some(init) = &f.init {
                        walk_expr(init, res, &mut out);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn walk_block<'a>(block: &'a Block, res: &[Option<Res>], out: &mut Vec<SynthCall<'a>>) {
    for stmt in &block.stmts {
        walk_stmt(stmt, res, out);
    }
}

fn walk_call<'a>(c: &'a Call, res: &[Option<Res>], out: &mut Vec<SynthCall<'a>>) {
    if let Some(Res::Host(h)) = res.get(c.id.0 as usize).copied().flatten() {
        if h.ns == super::sig::host::Ns::Sfx && (h.name == "synth" || h.name == "synthSeed") {
            if let Some(patch_expr) = c.args.first() {
                out.push(SynthCall { call_id: c.id, patch_expr });
            }
        }
    }
    walk_expr(&c.callee, res, out);
    for a in &c.args {
        walk_expr(a, res, out);
    }
}

fn walk_stmt<'a>(stmt: &'a Stmt, res: &[Option<Res>], out: &mut Vec<SynthCall<'a>>) {
    match &stmt.kind {
        StmtKind::Let(b) | StmtKind::Var(b) => walk_expr(&b.init, res, out),
        StmtKind::Assign { value, .. } => walk_expr(value, res, out),
        StmtKind::Call(c) => walk_call(c, res, out),
        StmtKind::If(i) => {
            walk_expr(&i.first.cond, res, out);
            walk_block(&i.first.body, res, out);
            for arm in &i.else_ifs {
                walk_expr(&arm.cond, res, out);
                walk_block(&arm.body, res, out);
            }
            if let Some(b) = &i.else_body {
                walk_block(b, res, out);
            }
        }
        StmtKind::For { body, .. } => walk_block(body, res, out),
        StmtKind::While { cond, body } => {
            walk_expr(cond, res, out);
            walk_block(body, res, out);
        }
        StmtKind::DrawPath { call, body } => {
            walk_call(call, res, out);
            walk_block(body, res, out);
        }
        StmtKind::Return(Some(e)) => walk_expr(e, res, out),
        StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue => {}
    }
}

fn walk_expr<'a>(e: &'a Expr, res: &[Option<Res>], out: &mut Vec<SynthCall<'a>>) {
    match &e.kind {
        ExprKind::Call(c) => walk_call(c, res, out),
        ExprKind::Unary { expr, .. } => walk_expr(expr, res, out),
        ExprKind::Binary { lhs, rhs, .. } => {
            walk_expr(lhs, res, out);
            walk_expr(rhs, res, out);
        }
        ExprKind::Ternary { cond, then, otherwise } => {
            walk_expr(cond, res, out);
            walk_expr(then, res, out);
            walk_expr(otherwise, res, out);
        }
        ExprKind::Field { base, .. } => walk_expr(base, res, out),
        ExprKind::Index { base, index } => {
            walk_expr(base, res, out);
            walk_expr(index, res, out);
        }
        ExprKind::VecCtor { args, .. } | ExprKind::Array(args) => {
            for a in args {
                walk_expr(a, res, out);
            }
        }
        ExprKind::Record(fields) => {
            for (_, v) in fields {
                walk_expr(v, res, out);
            }
        }
        _ => {}
    }
}

/// Checks the type of a `sfx.synth` patch argument: must be a record whose
/// fields are a subset of [`SYNTH_PATCH`] with assignable types.
pub(super) fn check_patch_type(cx: &mut Cx<'_, '_>, patch: &Expr, ty: &Type) -> bool {
    let Type::Record(rec) = ty else {
        cx.push(
            Diagnostic::new(
                Code::ETyp001,
                patch.span,
                format!("`patch` of `sfx.synth` must be a `Synth` record, found {}", display(ty)),
            )
            .expected("{wave?, freq?, to?, attack?, decay?, sustain?, hold?, release?, gain?, cutoff?, vibrato?, filter?, q?, noise?, noiseBand?, noiseDecay?}"),
        );
        return false;
    };
    let mut ok = true;
    let names: Vec<&str> = SYNTH_PATCH.iter().map(|f| f.name).collect();
    for (field_name, field_ty) in &rec.fields {
        let Some(spec) = SYNTH_PATCH.iter().find(|f| f.name == field_name) else {
            let mut d = Diagnostic::new(
                Code::ETyp011,
                patch.span,
                format!("`Synth` has no field `{}`", crate::diag::clip(field_name)),
            )
            .expected(super::name_list(&names));
            if let Some(hit) = suggest(field_name, &names) {
                d = d.did_you_mean(format!("`{hit}`"));
            }
            cx.push(d);
            ok = false;
            continue;
        };
        let want = spec.ty.to_type();
        if let Err(why) = assignable(field_ty, &want) {
            cx.push(mismatch(patch.span, field_ty, &want, why, &format!("field `{field_name}` of `Synth`")));
            ok = false;
        }
    }
    ok
}

/// Pass after `effects::placement`: every `sfx.synth` patch argument must fold
/// to a compile-time constant (literals, top-level `let`, `params`, pure fns).
pub(super) fn check_const(cx: &mut Cx<'_, '_>) {
    let calls = collect_calls(cx.file, &cx.res);
    for sc in calls {
        if let Some(bad_span) = find_non_const(cx, sc.patch_expr) {
            cx.push(
                Diagnostic::new(
                    Code::EEff004,
                    bad_span,
                    "`sfx.synth` patch must be a compile-time constant (literal, top-level `let`, or `params`)",
                )
                .fix("move the patch into a top-level `let` and pass runtime pitch/gain in the second argument."),
            );
        }
    }
}

/// Returns the span of the first non-compile-time-constant subexpression, if any.
fn find_non_const(cx: &Cx<'_, '_>, e: &Expr) -> Option<Span> {
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Bool(_) | ExprKind::Color(_) | ExprKind::Str(_) => None,
        ExprKind::Name(_) => match cx.res.get(e.id.0 as usize).copied().flatten() {
            Some(Res::Param(_) | Res::Let(_) | Res::HostConst(..) | Res::User(_) | Res::Builtin(_)) => None,
            _ => Some(e.span),
        },
        ExprKind::VecCtor { args, .. } | ExprKind::Array(args) => {
            args.iter().find_map(|a| find_non_const(cx, a))
        }
        ExprKind::Record(fields) => fields.iter().find_map(|(_, v)| find_non_const(cx, v)),
        ExprKind::Unary { expr, .. } => find_non_const(cx, expr),
        ExprKind::Binary { lhs, rhs, .. } => find_non_const(cx, lhs).or_else(|| find_non_const(cx, rhs)),
        ExprKind::Ternary { cond, then, otherwise } => find_non_const(cx, cond)
            .or_else(|| find_non_const(cx, then))
            .or_else(|| find_non_const(cx, otherwise)),
        ExprKind::Field { base, .. } => match cx.res.get(e.id.0 as usize).copied().flatten() {
            Some(Res::RecordField | Res::Swizzle(_) | Res::HostConst(..)) => find_non_const(cx, base),
            Some(Res::ZjColor(_)) => None,
            _ => Some(e.span),
        },
        ExprKind::Index { base, index } => find_non_const(cx, base).or_else(|| find_non_const(cx, index)),
        ExprKind::Call(call) => {
            match cx.res.get(e.id.0 as usize).copied().flatten() {
                Some(Res::Builtin(_)) => {}
                Some(Res::User(fi)) => {
                    let facts = &cx.fns[fi].facts;
                    if Fact::ALL.iter().any(|f| facts.get(*f).is_some()) {
                        return Some(e.span);
                    }
                }
                _ => return Some(e.span),
            }
            call.args.iter().find_map(|a| find_non_const(cx, a))
        }
    }
}

/// Converts a folded [`Value::Record`] into a validated [`SynthPatch`],
/// applying `CANVAS.md` §9.2 defaults (`to` defaults to resolved `freq`).
pub(crate) fn value_to_synth_patch(val: &Value, span: Span) -> Result<SynthPatch, Diagnostic> {
    let Value::Record(fields) = val else {
        return Err(Diagnostic::new(Code::ETyp001, span, "`sfx.synth` patch did not fold to a record"));
    };
    let mut patch = SynthPatch::default();
    let mut has_to = false;
    for (name, v) in fields {
        match (name.as_str(), v) {
            ("wave", Value::Str(s)) => {
                patch.wave = SynthWave::from_name(s).ok_or_else(|| {
                    Diagnostic::new(Code::ETyp005, span, format!("invalid `Synth.wave` `{s}`"))
                })?;
            }
            ("freq", Value::Num(n)) => patch.freq = *n,
            ("to", Value::Num(n)) => {
                patch.to = *n;
                has_to = true;
            }
            ("attack", Value::Num(n)) => patch.attack = *n,
            ("decay", Value::Num(n)) => patch.decay = *n,
            ("sustain", Value::Num(n)) => patch.sustain = *n,
            ("hold", Value::Num(n)) => patch.hold = *n,
            ("release", Value::Num(n)) => patch.release = *n,
            ("gain", Value::Num(n)) => patch.gain = *n,
            ("cutoff", Value::Num(n)) => patch.cutoff = *n,
            ("vibrato", Value::Vec(xy)) if xy.len() == 2 => {
                patch.vibrato_depth = xy[0];
                patch.vibrato_rate = xy[1];
            }
            ("filter", Value::Str(s)) => {
                patch.filter = SynthFilter::from_name(s).ok_or_else(|| {
                    Diagnostic::new(Code::ETyp005, span, format!("invalid `Synth.filter` `{s}`"))
                })?;
            }
            ("q", Value::Num(n)) => patch.q = *n,
            ("noise", Value::Num(n)) => patch.noise = *n,
            ("noiseBand", Value::Vec(xy)) if xy.len() == 2 => {
                patch.noise_center = xy[0];
                patch.noise_q = xy[1];
            }
            ("noiseDecay", Value::Num(n)) => patch.noise_decay = *n,
            _ => {
                return Err(Diagnostic::new(
                    Code::ETyp005,
                    span,
                    format!("unexpected field `{name}` in folded `Synth` patch"),
                ));
            }
        }
    }
    if !has_to {
        patch.to = patch.freq;
    }
    if let Err((field, rule)) = patch.validate() {
        return Err(Diagnostic::new(
            Code::ETyp005,
            span,
            format!("`Synth.{field}` is out of range ({rule})"),
        ));
    }
    Ok(patch)
}

/// Folds and validates all `sfx.synth` patches at check time (`E-TYP-005`, `E-LIM-004`).
pub(super) fn fold_and_validate(checked: &Checked<'_>, sink: &mut Sink) {
    let calls = collect_calls(checked.file, &checked.res);
    if calls.is_empty() {
        return;
    }
    let mut machine = Machine::new(checked, Budget::COMPILE, Site::Let);
    if let Err(stop) = fold::init_constants(&mut machine, &ParamOverrides::default()) {
        sink.push(machine.report(stop));
        return;
    }
    let mut seen: HashMap<SynthKey, usize> = HashMap::new();
    let mut reported_limit = false;
    for sc in &calls {
        let val = match machine.expr(sc.patch_expr) {
            Ok(v) => v,
            Err(stop) => {
                sink.push(machine.report(stop));
                continue;
            }
        };
        match value_to_synth_patch(&val, sc.patch_expr.span) {
            Ok(patch) => {
                let key = patch.canonical_key();
                if !seen.contains_key(&key) {
                    let idx = seen.len();
                    seen.insert(key, idx);
                    if seen.len() > limits::FX_TABLE_MAX && !reported_limit {
                        reported_limit = true;
                        sink.push(
                            Diagnostic::new(
                                Code::ELim004,
                                sc.patch_expr.span,
                                format!("more than {} entries in `fx_table` (`sfx.synth` / `haptic.pattern`)", limits::FX_TABLE_MAX),
                            )
                            .fix("reuse top-level `let` synth patches to stay within 64 `fx_table` entries."),
                        );
                    }
                }
            }
            Err(diag) => {
                sink.push(diag);
            }
        }
    }
}
