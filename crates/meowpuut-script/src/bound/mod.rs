//! Static worst-case bounds over a checked program (LANGUAGE.md §6.4, §10.1,
//! §17): fuel per entry point by the cost table `cost 1`, draw ops per
//! `view`, shader iterations and fuel per pixel, the compile fuel of slots
//! and top-level lets, and state slots, each against the host's budget.
//!
//! The algorithm of §6.4: statements in sequence add, `if` branches take
//! their maximum, loops multiply by their static bound, a callee's cost is
//! memoised per function; all arithmetic saturates in `u64`.

pub mod cost;
pub(crate) mod fee;
mod sum;
mod walk;

use crate::check::shade::LIVE_INPUTS;
use crate::check::Checked;
use crate::diag::{Code, Diagnostic, Note, Sink};
use crate::host::Tier;
use crate::limits;
use crate::span::{LineIndex, Span};
use walk::{Cost, Walker};

/// A static upper bound and the budget it was compared with.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Bound {
    pub worst: u64,
    pub budget: Option<u64>,
}

/// The static bounds of one entry point (LANGUAGE.md §6.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryBounds {
    /// `view`, `view small`, `on tick`, `fn mist` (as a shader), `slot`.
    pub entry: String,
    pub fuel: Bound,
    /// Draw ops; views only.
    pub draw_ops: Option<Bound>,
}

/// The bounds of every entry point.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bounds {
    pub entries: Vec<EntryBounds>,
    /// Fuel of every top-level `let`, slot and generator of one bake.
    pub compile_fuel: u64,
}

/// Computes the bounds and reports what is over budget: `E-BUD-001`,
/// `W-BUD-002`, `E-BUD-003`, `E-BUD-004`, `E-SHD-004`, `E-SHD-007`.
pub fn analyze(checked: &Checked<'_>, sink: &mut Sink) -> Bounds {
    let walker = Walker::new(checked);
    let index = LineIndex::new(checked.source);
    let budgets = checked.profile.budgets;
    let host = checked.profile.id;
    let mut out = Bounds::default();

    let base = u64::from(checked.state_slots.div_ceil(cost::HANDLER_SLOTS_PER_FUEL));
    // The `state` initialisers run when the program starts, just before
    // `on start`: they share its budget, or have it to themselves.
    let init = walker.state_init();
    let mut handlers = walker.handlers();
    if init.fuel > 0 && !handlers.iter().any(|(_, name, _)| name == "start") {
        handlers.insert(0, (walker.state_span().unwrap_or(checked.file.header.span), "start".into(), None));
    }
    for (span, name, body) in handlers {
        let mut c = body.map(|b| walker.block(b)).unwrap_or_default();
        if name == "start" {
            c = init.clone().then(c);
        }
        let worst = c.fuel.saturating_add(base);
        let budget = match name.as_str() {
            "start" => budgets.fuel_start,
            "tick" => budgets.fuel_tick,
            _ => budgets.fuel_event,
        }
        .map(u64::from);
        let entry = if body.is_some() { format!("on {name}") } else { "state".to_string() };
        if let Some(b) = budget.filter(|b| worst > *b) {
            sink.push(over(Code::WBud002, span, &entry, worst, b, host, &c, checked.source, &index).fix(
                "lower the loop bounds (`state` initialisers count toward `start`); at run time the handler rolls back when its fuel runs out.",
            ));
        }
        if let Some((pass, header)) = c.dynamic {
            sink.push(
                Diagnostic::new(
                    Code::WBud002,
                    span,
                    format!(
                        "`{entry}` has a `while` at {}; one pass costs {} fuel and the number of passes is only known at run time",
                        line_of(checked.source, &index, header),
                        spaced(pass)
                    ),
                )
                .fix("make the `while` condition become false, or add a `break`; at run time the handler rolls back when its fuel runs out."),
            );
        }
        out.entries.push(EntryBounds { entry, fuel: Bound { worst, budget }, draw_ops: None });
    }
    for (span, name, body) in walker.views() {
        let c = walker.block(body);
        let entry = name.map_or("view".to_string(), |n| format!("view {n}"));
        let budget = budgets.fuel_view.map(u64::from);
        if let Some(b) = budget.filter(|b| c.fuel > *b) {
            sink.push(over(Code::EBud001, span, &entry, c.fuel, b, host, &c, checked.source, &index)
                .fix("lower the loop bounds, or compute this in `on tick` and store the result in state."));
        }
        if let Some(header) = c.endless {
            sink.push(
                Diagnostic::new(
                    Code::EBud001,
                    header,
                    format!(
                        "`{entry}` loops forever at {}: the condition is always `true` and nothing leaves the loop",
                        line_of(checked.source, &index, header)
                    ),
                )
                .fix("make the `while` condition depend on something the body changes, or add a `break`."),
            );
        }
        let ops_budget = budgets.draw_ops.map(u64::from);
        if let Some(b) = ops_budget.filter(|b| c.draws > *b) {
            let mut d = Diagnostic::new(
                Code::EBud004,
                span,
                format!("`{entry}` may draw up to {} ops; budget for {host} is {}", spaced(c.draws), spaced(b)),
            )
            .fix("draw fewer shapes, or lower the loop bounds around `draw.*` calls.");
            if let Some(text) = walker.hot_text(&c, &index) {
                d = d.note(Note::HotSpot { span, text });
            }
            sink.push(d);
        }
        out.entries.push(EntryBounds {
            entry,
            fuel: Bound { worst: c.fuel, budget },
            draw_ops: Some(Bound { worst: c.draws, budget: ops_budget }),
        });
    }
    shaders(checked, &walker, &index, sink, &mut out);
    compile(checked, &walker, &index, sink, &mut out);
    let cells = checked.state_slots - checked.pool_slots;
    if checked.profile.max_tier >= Tier::T2 && cells > budgets.state_slots {
        let span = walker.state_span().unwrap_or(checked.file.header.span);
        sink.push(
            Diagnostic::new(
                Code::EBud003,
                span,
                format!("`state` is {} slots; budget for {host} is {}", spaced(u64::from(cells)), spaced(u64::from(budgets.state_slots))),
            )
            .fix("shorten the lists and arrays in `state`."),
        );
    }
    out
}

/// A shader entry's worst case per pixel, as [`shaders`] measures it: fuel
/// with the call itself, and loop iterations. `pet.outfit` adds a fabric's
/// two (`E-OUT-007`).
pub(crate) fn shader_cost(checked: &Checked<'_>, function: usize) -> Option<(u64, u64)> {
    let c = Walker::new(checked).function(function)?;
    Some((c.fuel.saturating_add(cost::USER_CALL), c.iters))
}

fn shaders(checked: &Checked<'_>, walker: &Walker<'_, '_>, index: &LineIndex, sink: &mut Sink, out: &mut Bounds) {
    let mut done: Vec<usize> = Vec::new();
    for entry in &checked.shaders {
        if done.contains(&entry.function) {
            continue;
        }
        done.push(entry.function);
        let Some(c) = walker.function(entry.function) else { continue };
        let Some(decl) = checked.globals.fns.get(entry.function) else { continue };
        let name = decl.name.name.as_str();
        let fuel = c.fuel.saturating_add(cost::USER_CALL);
        let live = decl.params.iter().any(|p| LIVE_INPUTS.iter().any(|(n, _)| *n == p.name.name));
        let limit = if live { limits::LIVE_SHADER_FUEL } else { limits::SHADER_FUEL };
        if fuel > limit {
            let mut d = Diagnostic::new(
                Code::EShd007,
                decl.name.span,
                format!("`{name}` worst case is {} fuel per pixel; the limit is {}", spaced(fuel), spaced(limit)),
            )
            .fix("lower the loop bounds or call fewer helpers per pixel.");
            if let Some(text) = walker.hot_text(&c, index) {
                d = d.note(Note::HotSpot { span: decl.name.span, text });
            }
            sink.push(d);
        }
        if c.iters > limits::SHADER_ITERATIONS {
            sink.push(
                Diagnostic::new(
                    Code::EShd004,
                    decl.name.span,
                    format!("`{name}` runs up to {} loop iterations per pixel; the limit is 64", spaced(c.iters)),
                )
                .fix("lower the loop bounds so the iterations per pixel stay at 64 or fewer."),
            );
        }
        out.entries.push(EntryBounds {
            entry: format!("fn {name} (shader)"),
            fuel: Bound { worst: fuel, budget: Some(limit) },
            draw_ops: None,
        });
    }
}

/// Top-level lets, slots and generators share the compile fuel (§14.3).
fn compile(checked: &Checked<'_>, walker: &Walker<'_, '_>, index: &LineIndex, sink: &mut Sink, out: &mut Bounds) {
    let (c, deepest) = walker.bake();
    if let Some((depth, span)) = deepest.filter(|(d, _)| *d > u64::from(limits::EVAL_DEPTH)) {
        sink.push(depth_diagnostic(span, u32::try_from(depth).unwrap_or(u32::MAX)));
    }
    out.compile_fuel = c.fuel;
    if c.fuel == 0 {
        return;
    }
    if c.fuel > limits::COMPILE_FUEL {
        let span = checked.file.header.span;
        let mut d = Diagnostic::new(
            Code::EBud001,
            span,
            format!("slots and top-level lets worst case is {} fuel; the bake budget is {}", spaced(c.fuel), spaced(limits::COMPILE_FUEL)),
        )
        .fix("lower the generator and loop bounds used by slots and lets.");
        if let Some(text) = walker.hot_text(&c, index) {
            d = d.note(Note::HotSpot { span, text });
        }
        sink.push(d);
    }
    out.entries.push(EntryBounds {
        entry: "bake (slots and lets)".into(),
        fuel: Bound { worst: c.fuel, budget: Some(limits::COMPILE_FUEL) },
        draw_ops: None,
    });
}

#[allow(clippy::too_many_arguments)]
fn over(
    code: Code,
    span: Span,
    entry: &str,
    worst: u64,
    budget: u64,
    host: &str,
    c: &Cost,
    source: &str,
    index: &LineIndex,
) -> Diagnostic {
    let mut d = Diagnostic::new(
        code,
        span,
        format!("`{entry}` worst case is {} fuel; budget for {host} is {}", spaced(worst), spaced(budget)),
    );
    if let Some(text) = walk::hot_text(c, source, index) {
        d = d.note(Note::HotSpot { span, text });
    }
    d
}

/// `line 40 `while true``.
fn line_of(source: &str, index: &LineIndex, span: Span) -> String {
    let line = index.line_col(source, span.start).line;
    format!("line {line} `{}`", crate::diag::clip(span.slice(source).trim()))
}

/// `131 400`: thousands separated by a space, as §12.1 prints them.
pub fn spaced(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

/// `E-LIM-003` for bake-time evaluation that nests too deep (LANGUAGE.md §3.4).
#[cold]
#[inline(never)]
pub(crate) fn depth_diagnostic(span: Span, levels: u32) -> Diagnostic {
    Diagnostic::new(
        Code::ELim003,
        span,
        format!(
            "bake-time evaluation nests {levels} levels here (calls, blocks and expressions together); the limit is {}",
            limits::EVAL_DEPTH
        ),
    )
    .fix("call fewer functions inside each other, or move parts of deep expressions into local `let`s.")
}
