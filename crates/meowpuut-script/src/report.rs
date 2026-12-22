//! What the public entry points return.

use crate::ast;
use crate::diag::{render, Diagnostic, Severity};
use crate::host::{CapSet, HostId, Tier};
use crate::route::Routing;

/// How far the pipeline got on one input. Each phase runs only when the one
/// before it produced no error.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Phase {
    /// Nothing ran: the input was rejected whole (over the size limit, or no
    /// `@meow` line).
    None,
    /// The header was read and the route chosen.
    Routed,
    /// The N path parsed the file.
    Parsed,
    /// Names, types, effects, tier, capabilities and static bounds were
    /// checked.
    Checked,
    /// Params, top-level lets and slots were evaluated.
    Folded,
    /// Slots and generators were expanded into legacy text.
    Expanded,
}

// The bound types live with the analysis that makes them; the report
// carries them.
pub use crate::bound::{Bound, EntryBounds};

/// One `params` entry as a slider page needs it, once checked.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamMeta {
    pub name: String,
    /// `num`, `bool`, `color` or an enum with its members.
    pub ty: crate::ty::Type,
    /// The default as a bake uses it (snapped to the range and step).
    pub default: crate::fold::ParamValue,
    /// `in lo..hi`, a `num` only.
    pub range: Option<(f64, f64)>,
    pub step: Option<f64>,
}

/// Host and budget facts from a successful check.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedSummary {
    /// The inferred tier, once checked.
    pub tier: Tier,
    /// The inferred capabilities, once checked.
    pub caps: CapSet,
    /// What `cart { needs: … }` should list, once checked: `caps` without
    /// the implicit `device` (§8.2). What [`crate::format()`] writes back.
    pub needs: CapSet,
    /// State and save slots, once checked.
    pub state_slots: u32,
    pub save_slots: u32,
    /// One entry per entry point, once checked.
    pub bounds: Vec<EntryBounds>,
    /// The `params`, in declaration order, once checked.
    pub params: Vec<ParamMeta>,
}

/// The result of checking one input.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub reached: Phase,
    /// `None` only when `reached` is [`Phase::None`].
    pub routing: Option<Routing>,
    /// The host the file was checked for: the caller's override, else the
    /// header's `for`, else `keyboard.theme`. `None` before routing or when
    /// the host is unknown.
    pub host: Option<HostId>,
    /// Present once type checking and static bounds have succeeded.
    pub checked: Option<CheckedSummary>,
    /// Errors and warnings in source order, at most
    /// [`crate::limits::DIAGNOSTICS`].
    pub diagnostics: Vec<Diagnostic>,
    /// `N-NRM` records in source order.
    pub notes: Vec<Diagnostic>,
    /// Errors, warnings and notes found beyond the caps and not kept, so a
    /// reader (and a repair prompt) knows the list is cut.
    pub dropped: u32,
}

impl Report {
    /// A report for an input on which nothing ran yet.
    pub fn empty() -> Report {
        Report {
            reached: Phase::None,
            routing: None,
            host: None,
            checked: None,
            diagnostics: Vec::new(),
            notes: Vec::new(),
            dropped: 0,
        }
    }

    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(|d| d.severity() == Severity::Error)
    }

    /// Errors, warnings and notes as the text of a repair prompt (§12.1).
    pub fn render(&self, source: &str) -> String {
        let mut out = render::render_all(&self.diagnostics, source);
        out.push_str(&render::render_all(&self.notes, source));
        if self.dropped > 0 {
            out.push_str(&format!("... and {} more diagnostics not shown\n", self.dropped));
        }
        out
    }
}

/// The result of [`crate::parse()`].
#[derive(Clone, Debug, PartialEq)]
pub struct Parsed {
    /// The tree, when the input is on the N path and parsed without an error
    /// that prevents building one.
    pub file: Option<ast::File>,
    pub report: Report,
}
