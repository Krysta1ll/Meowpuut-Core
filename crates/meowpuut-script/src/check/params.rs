//! `params` (§6.1): the type, the default, the range, and the `N-NRM-024`
//! note (§13) for a default the slider would move.

use super::names::{literal_fits, resolve};
use super::Cx;
use crate::ast::LiteralKind;
use super::sig::enums::ICON;
use crate::diag::{suggest, Code, Diagnostic};
use crate::host::HostId;
use crate::limits;
use crate::ty::Type;

/// `params`: `num`, `bool`, `color` or an enum (§6.1); the default fits; a
/// range only on `num`.
pub(super) fn params(cx: &mut Cx<'_, '_>) {
    for i in 0..cx.g.params.len() {
        let Some(decl) = cx.g.params.get(i).map(|p| p.decl) else { continue };
        let Some(ty) = resolve(cx, &decl.ty, false) else { continue };
        if !matches!(ty, Type::Num | Type::Bool | Type::Color | Type::Enum(_)) {
            cx.push(
                Diagnostic::new(Code::ETyp001, decl.ty.span, "a param is `num`, `bool`, `color` or an enum")
                    .fix("use one of those types, or make this a top-level `let`."),
            );
            continue;
        }
        literal_fits(cx, &decl.default, &ty, "this param");
        if cx.host == HostId::DecoIcon && decl.name.name == "glyph" {
            glyph_axis(cx, decl, &ty);
        }
        if let LiteralKind::Str(s) = &decl.default.kind {
            cx.strings.push((decl.default.span, s.clone()));
        }
        let mut range = None;
        if let Some(r) = &decl.range {
            match (&r.lo.kind, &r.hi.kind, &ty) {
                (LiteralKind::Num(lo), LiteralKind::Num(hi), Type::Num) => {
                    let (lo, hi) = (lo.base_value(), hi.base_value());
                    if !degenerate(cx, decl, lo, hi) {
                        range = Some((lo, hi));
                    }
                }
                _ => cx.push(Diagnostic::new(Code::ETyp001, r.lo.span, "a range needs a `num` param and number bounds")),
            }
        }
        if let (LiteralKind::Num(n), Some(range)) = (&decl.default.kind, range) {
            let written = n.base_value();
            let moved = snap(written, range, param_step(decl));
            if moved != written {
                cx.push(
                    Diagnostic::new(
                        Code::NNrm024,
                        decl.default.span,
                        format!("the default `{written}` is off the param's range or step; it is read as `{moved}`"),
                    )
                    .fix(format!("write the default as `{moved}`.")),
                );
            }
        }
        if let Some(p) = cx.g.params.get_mut(i) {
            p.ty = ty;
            p.range = range;
        }
    }
}

/// HOSTS.md §11.2: on `deco.icon` the host bakes once per value of a param
/// named `glyph`, so it is a subset of the `Icon` enum (`E-TYP-006`) with at
/// most 32 values (`E-LIM-004`).
fn glyph_axis(cx: &mut Cx<'_, '_>, decl: &crate::ast::ParamDecl, ty: &Type) {
    let legal = || ICON.iter().map(|v| format!("\"{v}\"")).collect::<Vec<_>>().join(" | ");
    let Type::Enum(members) = ty else {
        cx.push(
            Diagnostic::new(Code::ETyp006, decl.ty.span, "on deco.icon the `glyph` param is the bake axis: an enum of `Icon` values")
                .expected(legal())
                .fix("declare `glyph: \"phone\" | \"mail\" | … = \"phone\"` with values from the list."),
        );
        return;
    };
    if let Some(bad) = members.iter().find(|m| !ICON.contains(&m.as_str())) {
        let mut d = Diagnostic::new(Code::ETyp006, decl.ty.span, format!("`\"{bad}\"` is not an `Icon` value"))
            .expected(legal())
            .fix(format!("replace `\"{bad}\"` with an `Icon` value."));
        if let Some(hit) = suggest(bad, ICON) {
            d = d.did_you_mean(format!("`\"{hit}\"`"));
        }
        cx.push(d);
    }
    if members.len() > limits::GLYPH_VALUES {
        cx.push(
            Diagnostic::new(Code::ELim004, decl.ty.span, format!("`glyph` has {} values; the bake axis takes at most {}", members.len(), limits::GLYPH_VALUES))
                .fix("split the icon set into two components."),
        );
    }
}

/// A slider needs `lo < hi` and, when written, `0 < step <= hi - lo`
/// (SPEC_NOTES 116): anything else is `E-TYP-001` with the corrected range.
fn degenerate(cx: &mut Cx<'_, '_>, decl: &crate::ast::ParamDecl, lo: f64, hi: f64) -> bool {
    let Some(r) = &decl.range else { return false };
    if lo >= hi {
        let fix = if lo > hi {
            format!("write the smaller bound first: `in {hi}..{lo}`.")
        } else {
            "a range needs two different bounds; drop it for a fixed value.".into()
        };
        cx.push(
            Diagnostic::new(Code::ETyp001, r.lo.span, format!("the range `{lo}..{hi}` is empty"))
                .expected("`in lo..hi` with lo < hi")
                .fix(fix),
        );
        return true;
    }
    let Some(step) = &r.step else { return false };
    let LiteralKind::Num(s) = &step.kind else {
        cx.push(Diagnostic::new(Code::ETyp001, step.span, "a slider step must be a number")
            .expected(format!("a step greater than 0 and at most {}", hi - lo))
            .fix("drop the step or use a positive number."));
        return true;
    };
    let s = s.base_value();
    if s <= 0.0 || s > hi - lo {
        cx.push(
            Diagnostic::new(Code::ETyp001, step.span, format!("`step {s}` does not fit the range `{lo}..{hi}`"))
                .expected(format!("a step greater than 0 and at most {}", hi - lo))
                .fix(if s < 0.0 && -s <= hi - lo {
                    format!("write `step {}`.", -s)
                } else {
                    format!("drop the step, or write one greater than 0 and at most {}.", hi - lo)
                }),
        );
        return true;
    }
    false
}

/// The `step` of a ranged param, when it is a positive number.
pub(crate) fn param_step(decl: &crate::ast::ParamDecl) -> Option<f64> {
    match decl.range.as_ref()?.step.as_ref()?.kind {
        LiteralKind::Num(s) => Some(s.base_value()).filter(|s| *s > 0.0),
        _ => None,
    }
}

/// A ranged param's value as a slider holds it (§6.1, §13): snapped to
/// `lo + k·step` and clamped to the range. The checker reports a default
/// this moves (`N-NRM-024`); `fold` applies it to defaults and overrides.
pub(crate) fn snap(n: f64, (lo, hi): (f64, f64), step: Option<f64>) -> f64 {
    let n = crate::fold::math::total(n);
    let snapped = match step {
        Some(s) => crate::fold::math::total(lo + ((n - lo) / s).round() * s),
        None => n,
    };
    snapped.clamp(lo.min(hi), hi.max(lo))
}
