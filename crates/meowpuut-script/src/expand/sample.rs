//! The contrast sampling of LANGUAGE.md §8.4a: after a bake
//! at the defaults, one param at a time is moved over its sample points
//! with the others at their defaults: a ranged `num` to 8 points (min, max,
//! default and five evenly between, snapped to its step), an enum or `bool`
//! to every value. Each sample is folded and expanded under one shared
//! budget of [`limits::CONTRAST_FUEL`] and handed to the caller's contrast
//! rules, which live with the legacy validator (LANGUAGE.md §2.3 C7). Running out of
//! fuel, or any sample the rules reject, is `W-CON-001`.

use super::{bake_with, Expanded};
use crate::check::{snap_param, Checked, ParamInfo};
use crate::diag::{Code, Diagnostic, Sink};
use crate::fold::{Budget, ParamOverrides, ParamValue};
use crate::host::Exec;
use crate::limits;
use crate::report::Phase;
use crate::span::Span;
use crate::ty::Type;

/// One bake of the sampling: the param moved and its value, or `None` for
/// the bake at the defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub moved: Option<(String, ParamValue)>,
}

/// What a sampling did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sampling {
    /// Samples in the plan, the bake at the defaults included.
    pub planned: usize,
    /// Completed attempts, including bakes which failed.
    pub judged: usize,
    /// Samples the rules rejected, or that did not bake.
    pub failed: usize,
    pub fuel_used: u64,
}

/// Samples a checked program's params against `rules`, which return the
/// reason when an expansion breaks a contrast rule. Reports `W-CON-001` at
/// most once per param (the first failing value), at the param, and once
/// for an incomplete run.
pub(crate) fn contrast(
    checked: &Checked<'_>,
    source: &str,
    rules: &mut dyn FnMut(&Sample, &Expanded) -> Result<(), String>,
    sink: &mut Sink,
) -> (Phase, Sampling) {
    let mut phase = Phase::Checked;
    if checked.profile.exec != Exec::BakeTheme {
        return (phase, Sampling::default());
    }
    let plan = plan(checked);
    let mut out = Sampling { planned: plan.len(), ..Sampling::default() };
    let mut failures = Vec::new();
    let mut last_failure = None;
    let max_bakes = limits::params_for(checked.host) * limits::CONTRAST_POINTS;
    let fuel_limit = format!("the {} sampling fuel ran out", crate::bound::spaced(limits::CONTRAST_FUEL));
    for (sample, param) in plan {
        if out.judged == max_bakes {
            sink.push(incomplete(checked, out, &format!("the {max_bakes}-bake limit was reached")));
            break;
        }
        let left = limits::CONTRAST_FUEL.saturating_sub(out.fuel_used);
        if left == 0 {
            sink.push(incomplete(checked, out, &fuel_limit));
            break;
        }
        let budget = Budget { fuel: left, work_bytes: limits::WORK_BYTES };
        let overrides = ParamOverrides { values: sample.moved.iter().cloned().collect() };
        let (reached, baked, used) = bake_with(checked, source, &overrides, budget);
        phase = phase.max(reached);
        out.fuel_used += used;
        let verdict = match baked {
            Ok(x) => rules(&sample, &x),
            Err(d) if d.code == Code::EBud001 => {
                sink.push(incomplete(checked, out, &fuel_limit));
                break;
            }
            Err(d) => Err(format!("the sample does not bake: {} {}", d.code, d.message)),
        };
        out.judged += 1;
        if let Err(reason) = verdict {
            out.failed += 1;
            let span = param.map_or(checked.file.header.span, |p| p.decl.span);
            if last_failure != Some(span) {
                failures.push(failed(checked, &sample, param, &reason));
                last_failure = Some(span);
            }
        }
    }
    for diagnostic in failures {
        sink.push(diagnostic);
    }
    (phase, out)
}

/// The bake at the defaults, then each param's points that differ from its
/// default, in declaration order. An enum may have more than eight members.
fn plan<'c, 'a>(ch: &'c Checked<'a>) -> Vec<(Sample, Option<&'c ParamInfo<'a>>)> {
    let mut plan = vec![(Sample { moved: None }, None)];
    for p in &ch.globals.params {
        let default = crate::fold::param_default(p);
        let values: Vec<ParamValue> = match (&p.ty, p.range) {
            (Type::Num, Some(range)) => {
                let step = crate::check::param_step(p.decl);
                let (lo, hi) = range;
                let mut points = vec![lo, hi];
                if let ParamValue::Num(d) = default {
                    points.push(d);
                }
                let between = (limits::CONTRAST_POINTS - 3) as f64 + 1.0;
                points.extend((1..=limits::CONTRAST_POINTS - 3).map(|k| lo + (hi - lo) * k as f64 / between));
                let mut snapped: Vec<f64> = Vec::new();
                for x in points.into_iter().map(|x| snap_param(x, range, step)) {
                    if !snapped.iter().any(|y| y.to_bits() == x.to_bits()) {
                        snapped.push(x);
                    }
                }
                snapped.into_iter().map(ParamValue::Num).collect()
            }
            (Type::Bool, _) => vec![ParamValue::Bool(false), ParamValue::Bool(true)],
            (Type::Enum(members), _) => members.iter().cloned().map(ParamValue::Choice).collect(),
            // An unranged `num` and a `color` have no sample points: the
            // grammar gives a range to `num` only (SPEC_NOTES 117).
            _ => Vec::new(),
        };
        for v in values.into_iter().filter(|v| *v != default) {
            plan.push((Sample { moved: Some((p.decl.name.name.clone(), v)) }, Some(p)));
        }
    }
    plan
}

fn shown(v: &ParamValue) -> String {
    match v {
        ParamValue::Num(n) => format!("{n}"),
        ParamValue::Bool(b) => format!("{b}"),
        ParamValue::Choice(s) => format!("\"{s}\""),
        ParamValue::Color(c) => format!("{c:?}"),
    }
}

fn failed(ch: &Checked<'_>, sample: &Sample, param: Option<&ParamInfo<'_>>, reason: &str) -> Diagnostic {
    let span = param.map_or(ch.file.header.span, |p| p.decl.span);
    let at = match &sample.moved {
        Some((name, v)) => format!("with `{name}` = {}", shown(v)),
        None => "at the defaults".into(),
    };
    let fix = match param {
        Some(p) => format!("narrow the range of `{}`, or derive the colours with `ensureContrast`.", p.decl.name.name),
        None => "raise the contrast of the colours the rule names, e.g. with `ensureContrast`.".into(),
    };
    Diagnostic::new(Code::WCon001, span, format!("the contrast rules fail {at}: {reason}")).fix(fix)
}

fn incomplete(ch: &Checked<'_>, done: Sampling, why: &str) -> Diagnostic {
    Diagnostic::new(
        Code::WCon001,
        Span::at(ch.file.header.span.start as usize),
        format!("contrast sampling is incomplete: {} of {} samples checked before {why}", done.judged, done.planned),
    )
    .fix("reduce the number of param values or the work done by each bake.")
}
