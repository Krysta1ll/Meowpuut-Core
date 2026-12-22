//! Compile-time validation and `fx_table` resolution for `haptic.pattern(segs)`
//! (G-15, CANVAS.md §9.2).

use std::collections::HashMap;

use super::{Checked, Cx, Res};
use crate::ast::{Expr, ExprId, ExprKind};
use crate::diag::{Code, Diagnostic, Sink};
use crate::fold::{init_constants, Budget, Machine, ParamOverrides, Site, Value};
use crate::limits;
use crate::mbc::ext::{HapticPattern, HapticSeg, HapticSegKind};
use crate::span::Span;

/// Checks that every `haptic.pattern(segs)` argument depends only on
/// compile-time constants (literals, top-level `let`, `params`, and pure
/// side-effect-free user functions). Must run after `effects::graph`.
pub(super) fn check_constancy(cx: &mut Cx<'_, '_>) {
    let calls = cx.haptic_pattern_calls.clone();
    for (_, arg, _) in &calls {
        if let Some((bad_span, reason)) = find_non_const(cx, arg) {
            cx.push(
                Diagnostic::new(
                    Code::EEff004,
                    bad_span,
                    format!("`haptic.pattern` must fold to a compile-time constant ({reason})"),
                )
                .fix("define the pattern as a literal, top-level `let`, or from `params`."),
            );
        }
    }
}

fn find_non_const(cx: &Cx<'_, '_>, e: &Expr) -> Option<(Span, &'static str)> {
    match cx.res.get(e.id.0 as usize).copied().flatten() {
        Some(Res::Local) => return Some((e.span, "references a local variable or event parameter")),
        Some(Res::StateField(_)) => return Some((e.span, "reads `state`")),
        Some(Res::SaveField(_)) => return Some((e.span, "reads `save`")),
        Some(Res::Kit(_)) => return Some((e.span, "reads `kit.*`")),
        Some(Res::Snapshot(_)) => return Some((e.span, "reads a runtime snapshot")),
        Some(Res::Phrase) => return Some((e.span, "reads `L.*`")),
        Some(Res::Host(_)) => return Some((e.span, "calls a host function")),
        Some(Res::Method(_)) => return Some((e.span, "calls a list method")),
        Some(Res::User(fn_idx)) => {
            if let Some(info) = cx.fns.get(fn_idx) {
                if super::effects::Fact::ALL.iter().any(|&f| info.facts.get(f).is_some()) {
                    return Some((e.span, "calls a function that reads runtime state or acts"));
                }
            }
        }
        Some(
            Res::None
            | Res::Param(_)
            | Res::Let(_)
            | Res::HostConst(..)
            | Res::ZjColor(_)
            | Res::RecordField
            | Res::Swizzle(_)
            | Res::Builtin(_),
        )
        | None => {}
    }
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Bool(_) | ExprKind::Color(_) | ExprKind::Str(_) | ExprKind::Name(_) => None,
        ExprKind::VecCtor { args, .. } => args.iter().find_map(|a| find_non_const(cx, a)),
        ExprKind::Array(items) => items.iter().find_map(|a| find_non_const(cx, a)),
        ExprKind::Record(fields) => fields.iter().find_map(|(_, v)| find_non_const(cx, v)),
        ExprKind::Unary { expr, .. } => find_non_const(cx, expr),
        ExprKind::Binary { lhs, rhs, .. } => find_non_const(cx, lhs).or_else(|| find_non_const(cx, rhs)),
        ExprKind::Ternary { cond, then, otherwise } => find_non_const(cx, cond)
            .or_else(|| find_non_const(cx, then))
            .or_else(|| find_non_const(cx, otherwise)),
        ExprKind::Field { base, .. } => find_non_const(cx, base),
        ExprKind::Index { base, index } => find_non_const(cx, base).or_else(|| find_non_const(cx, index)),
        ExprKind::Call(call) => call.args.iter().find_map(|a| find_non_const(cx, a)),
    }
}

/// Folds, validates, and deduplicates every `haptic.pattern` call in `checked`
/// under `params`. Returns `(patterns, call_id -> fx_index)` or `None` when a
/// diagnostic was pushed to `sink`.
pub(crate) fn resolve_haptic_patterns(
    checked: &Checked<'_>,
    params: &ParamOverrides,
    sink: &mut Sink,
) -> Option<(Vec<HapticPattern>, HashMap<ExprId, u8>)> {
    if checked.haptic_pattern_calls.is_empty() {
        return Some((Vec::new(), HashMap::new()));
    }
    let mut m = Machine::new(checked, Budget::COMPILE, Site::Let);
    if let Err(stop) = init_constants(&mut m, params) {
        sink.push(m.report(stop));
        return None;
    }

    let mut patterns: Vec<HapticPattern> = Vec::new();
    let mut map: HashMap<ExprId, u8> = HashMap::new();
    let mut overflow_reported = false;

    for (call_id, arg, call_span) in &checked.haptic_pattern_calls {
        let val = match m.expr(arg) {
            Ok(v) => v,
            Err(stop) => {
                sink.push(m.report(stop));
                continue;
            }
        };
        let pat = match extract_pattern(&val, arg.span) {
            Ok(p) => p,
            Err(diag) => {
                sink.push(diag);
                continue;
            }
        };
        let idx = if let Some(pos) = patterns.iter().position(|p| p == &pat) {
            pos
        } else {
            if patterns.len() >= limits::FX_TABLE_MAX {
                if !overflow_reported {
                    sink.push(
                        Diagnostic::new(
                            Code::ELim004,
                            *call_span,
                            format!("more than {} `fx_table` entries in one file", limits::FX_TABLE_MAX),
                        )
                        .fix("reuse haptic pattern constants across calls."),
                    );
                    overflow_reported = true;
                }
                continue;
            }
            patterns.push(pat);
            patterns.len() - 1
        };
        map.insert(*call_id, idx as u8);
    }

    if sink.has_errors() {
        None
    } else {
        Some((patterns, map))
    }
}

/// Converts a folded `Value::Array` into a validated [`HapticPattern`],
/// returning `E-TYP-005` for out-of-range segment values or `E-LIM-004` for
/// segment count overflow (CANVAS.md §9.2).
pub(crate) fn extract_pattern(val: &Value, span: Span) -> Result<HapticPattern, Diagnostic> {
    let Value::Array(items) = val else {
        return Err(Diagnostic::new(Code::ETyp005, span, "`haptic.pattern` expects a constant array of segments"));
    };
    if items.is_empty() || items.len() > limits::HAPTIC_PATTERN_SEGS as usize {
        return Err(Diagnostic::new(
            Code::ELim004,
            span,
            format!("`haptic.pattern` has {} segments; allowed range is 1..={}", items.len(), limits::HAPTIC_PATTERN_SEGS),
        ));
    }

    let mut segs = Vec::with_capacity(items.len());
    let mut prev_at = 0.0f64;
    for (i, item) in items.iter().enumerate() {
        let Value::Record(fields) = item else {
            return Err(Diagnostic::new(Code::ETyp005, span, format!("haptic segment {i} must be a record")));
        };
        let get_num = |name: &str| -> Result<f64, Diagnostic> {
            match fields.iter().find(|(k, _)| k == name) {
                Some((_, Value::Num(v))) if v.is_finite() => Ok(*v),
                _ => Err(Diagnostic::new(Code::ETyp005, span, format!("haptic segment {i} field `{name}` must be a finite number"))),
            }
        };
        let at = get_num("at")?;
        let strength = get_num("strength")?;
        let sharp = get_num("sharp")?;
        let dur = get_num("dur")?;
        let kind = match fields.iter().find(|(k, _)| k == "kind") {
            Some((_, Value::Str(s))) if s == "tap" => HapticSegKind::Tap,
            Some((_, Value::Str(s))) if s == "buzz" => HapticSegKind::Buzz,
            _ => {
                return Err(Diagnostic::new(
                    Code::ETyp005,
                    span,
                    format!("haptic segment {i} `kind` must be \"tap\" or \"buzz\""),
                ))
            }
        };

        if !(0.0..=limits::HAPTIC_PATTERN_MAX_SECS).contains(&at) {
            return Err(Diagnostic::new(
                Code::ETyp005,
                span,
                format!("haptic segment {i} `at` ({at}) is outside 0..=2 seconds"),
            ));
        }
        if i > 0 && at < prev_at {
            return Err(Diagnostic::new(
                Code::ETyp005,
                span,
                format!("haptic segment {i} `at` ({at}) must be non-decreasing (previous was {prev_at})"),
            ));
        }
        if !(0.0..=1.0).contains(&strength) {
            return Err(Diagnostic::new(
                Code::ETyp005,
                span,
                format!("haptic segment {i} `strength` ({strength}) is outside 0..=1"),
            ));
        }
        if !(0.0..=1.0).contains(&sharp) {
            return Err(Diagnostic::new(
                Code::ETyp005,
                span,
                format!("haptic segment {i} `sharp` ({sharp}) is outside 0..=1"),
            ));
        }
        match kind {
            HapticSegKind::Tap if dur != 0.0 => {
                return Err(Diagnostic::new(
                    Code::ETyp005,
                    span,
                    format!("haptic segment {i} (`tap`) must have `dur: 0`, found {dur}"),
                ));
            }
            HapticSegKind::Buzz if !(limits::HAPTIC_BUZZ_MIN_DUR..=limits::HAPTIC_BUZZ_MAX_DUR).contains(&dur) => {
                return Err(Diagnostic::new(
                    Code::ETyp005,
                    span,
                    format!("haptic segment {i} (`buzz`) `dur` ({dur}) is outside 0.01..=0.5 seconds"),
                ));
            }
            _ => {}
        }
        if at + dur > limits::HAPTIC_PATTERN_MAX_SECS {
            return Err(Diagnostic::new(
                Code::ETyp005,
                span,
                format!("haptic segment {i} ends at {} s, over the 2 s limit", at + dur),
            ));
        }
        prev_at = at;
        segs.push(HapticSeg {
            at: at as f32,
            kind,
            strength: strength as f32,
            sharp: sharp as f32,
            dur: dur as f32,
        });
    }

    let pat = HapticPattern { segs };
    debug_assert!(pat.validate().is_ok());
    Ok(pat)
}
