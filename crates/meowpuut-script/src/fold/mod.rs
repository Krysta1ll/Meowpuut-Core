//! Constant folding and bake-time evaluation (LANGUAGE.md §6.1, §6.5, §8.4a,
//! §11, §14.3, §15). Stage S4.
//!
//! An AST interpreter over the checked tree (§16.2 allows one for T1): every
//! `params` value (the caller's or the default, clamped to the declared range
//! and step), then every top-level `let` in dependency order. User functions,
//! `let`/`var`, `if`, bounded `for`, `return` and the whole pure standard
//! library of §11.1–§11.4 run here; `expand` reuses the same evaluator for
//! slots and generator headers.
//!
//! Every step is charged by the cost table `cost 1` exactly as
//! [`crate::bound`] charges it statically, so the fuel a bake uses never
//! exceeds the static bound `check` reported (tested). The fuel is the
//! compile budget of §14.3, shared with `expand`; running out is `E-BUD-001`.
//! Values held at once are metered against the 1 MiB working memory of
//! §3.4; going over is `E-LIM-005`.
//!
//! * [`math`]: the deterministic transcendental functions and total
//!   arithmetic (§15). Extension point: it moves to `meowpuut-script-vm`.
//! * `eval`, `stmt`, `stdlib`, `color`: the evaluator.

pub mod math;

mod color;
mod eval;
mod ops;
mod params;
pub(crate) use params::default_value as param_default;
mod physics;
mod place;
mod stdlib;
mod stmt;
mod value;

pub(crate) use eval::{Machine, Site, Stop as EvalStop};
pub(crate) use stmt::Flow;
pub(crate) use value::Fault;

use crate::check::Checked;
use crate::diag::Sink;
use crate::limits;

/// A colour as the language computes with it: straight-alpha sRGB, each
/// channel `0..=1`.
pub type ColorValue = [f64; 4];

/// A value at bake time. Every value is flat and fixed-size (§5); the limit
/// of 1024 slots is checked on the type before a value exists.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Num(f64),
    Bool(bool),
    /// A `str` or a member of a closed enum.
    Str(String),
    Color(ColorValue),
    /// `scheme(light, dark)` kept as a pair. This exists only at bake time,
    /// for slots in positions that take `#light / #dark` (§3.1 rule 5, §5).
    /// Colour-to-colour functions apply to both sides (`shade(tint, 0.1)` is
    /// a pair); anything that needs one colour is `E-SLT-003`
    /// (SPEC_NOTES 92).
    Scheme(ColorValue, ColorValue),
    /// `vec2`, `vec3`, `vec4`: two to four components.
    Vec(Vec<f64>),
    Array(Vec<Value>),
    /// Fields by name, in the order the record was built.
    Record(Vec<(String, Value)>),
    /// A `text` made by `fmt(template, …)` (§11.4): the template and its
    /// numbers, not yet rendered. Rendering belongs to the draw list
    /// (`MDL1`), which is out of scope (added by S4).
    Text { template: String, args: Vec<f64> },
    /// An opaque `image` handle: verified asset slot index `0..3` (§9.5).
    Image(u16),
}

/// The caller's choice for one param: a slider position, a toggle, a swatch
/// or an enum member.
#[derive(Clone, Debug, PartialEq)]
pub enum ParamValue {
    Num(f64),
    Bool(bool),
    Color(ColorValue),
    Choice(String),
}

/// Param values that replace the declared defaults for one bake. A name that
/// is not a param, or a value of the wrong type (a number for a `bool`, a
/// choice outside the enum, a non-finite number), is ignored and the default
/// is used; a number is clamped to the declared range and snapped to the
/// declared step, and a colour's channels to `0..=1`. A bake never fails on
/// its arguments. When a name appears twice, the first one counts.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ParamOverrides {
    pub values: Vec<(String, ParamValue)>,
}

/// The constants of one bake: every param and every top-level `let`, by name,
/// in declaration order.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Folded {
    pub params: Vec<(String, Value)>,
    pub lets: Vec<(String, Value)>,
    /// Fuel spent, out of [`crate::limits::COMPILE_FUEL`].
    pub fuel_used: u64,
}

/// The limits one evaluation runs under (added by S4). [`Budget::COMPILE`]
/// is the bake of §14.3; the contrast sampling of §8.4a has its own fuel
/// (4 000 000), which is why the budget is a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Fuel, charged by the cost table `cost 1`.
    pub fuel: u64,
    /// Bytes of values held at once: params, top-level lets, locals.
    pub work_bytes: usize,
}

impl Budget {
    /// 2 000 000 fuel and 1 MiB (§14.3, §3.4).
    pub const COMPILE: Budget = Budget { fuel: limits::COMPILE_FUEL, work_bytes: limits::WORK_BYTES };
}

/// Folds the params and top-level lets of a checked program under the
/// compile budget. `None` when an error was reported: `E-BUD-001` (fuel),
/// `E-LIM-005` (working memory), `E-SLT-003` (a colour pair where one colour
/// is needed).
pub fn constants(checked: &Checked<'_>, params: &ParamOverrides, sink: &mut Sink) -> Option<Folded> {
    constants_with(checked, params, Budget::COMPILE, sink)
}

/// [`constants`] under another budget.
pub fn constants_with(checked: &Checked<'_>, params: &ParamOverrides, budget: Budget, sink: &mut Sink) -> Option<Folded> {
    let mut m = Machine::new(checked, budget, Site::Let);
    match init_constants(&mut m, params) {
        Ok(()) => Some(folded(&m)),
        Err(stop) => {
            sink.push(m.report(stop));
            None
        }
    }
}

/// Folds params, top-level lets, and declared `save` default initialisers in one
/// shared compile-budget evaluation (G-14 `MSB1`).
pub(crate) fn constants_with_save_defaults(
    checked: &Checked<'_>,
    params: &ParamOverrides,
    sink: &mut Sink,
) -> Option<(Folded, Vec<Value>)> {
    let mut m = Machine::new(checked, Budget::COMPILE, Site::Let);
    if let Err(stop) = init_constants(&mut m, params) {
        sink.push(m.report(stop));
        return None;
    }
    let mut save_defaults = Vec::with_capacity(checked.globals.save.len());
    for (field, _) in &checked.globals.save {
        match m.expr(&field.default) {
            Ok(v) => save_defaults.push(v),
            Err(stop) => {
                sink.push(m.report(stop));
                return None;
            }
        }
    }
    Some((folded(&m), save_defaults))
}

/// Initializes the evaluator's params and lets, retaining its meter even if
/// a later binding fails.
pub(crate) fn init_constants(m: &mut Machine<'_, '_>, overrides: &ParamOverrides) -> Result<(), EvalStop> {
    let ch = m.ch;
    let header = ch.file.header.span;
    for value in params::resolve(ch, overrides) {
        m.hold(&value, header)?;
        m.params.push(value);
    }
    let order = ch.let_order.iter().copied().chain(0..ch.globals.lets.len());
    for i in order {
        if m.lets.get(i).is_some_and(Option::is_some) {
            continue;
        }
        let Some((binding, _)) = ch.globals.lets.get(i) else { continue };
        let value = m.expr(&binding.init)?;
        m.hold(&value, binding.name.span)?;
        if let Some(slot) = m.lets.get_mut(i) {
            *slot = Some(value);
        }
    }
    Ok(())
}

fn folded(m: &Machine<'_, '_>) -> Folded {
    let ch = m.ch;
    let params = ch.globals.params.iter().map(|p| p.decl.name.name.clone()).zip(m.params.iter().cloned()).collect();
    let lets = ch
        .globals
        .lets
        .iter()
        .zip(&m.lets)
        .filter_map(|((b, _), v)| Some((b.name.name.clone(), v.clone()?)))
        .collect();
    Folded { params, lets, fuel_used: m.meter.used }
}
