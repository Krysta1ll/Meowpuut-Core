//! Slots and generators into literal legacy text (LANGUAGE.md §2.3 C7, §3.1,
//! §14.3). Stage S4.
//!
//! Blocks come out in source order. A slot is evaluated by the folder's
//! evaluator and printed by the position table's kind (§3.1 rules 2–5,
//! [`mod@print`]); a generator is unrolled with the block limits checked as each
//! line is produced, not afterwards (§14.3: motifs 8, vector layers 16, rig
//! nodes 12, 64 generated lines in all; `E-GEN-002`). Slots and generator
//! headers spend the same compile fuel as the folded constants.
//!
//! Extension points, all out of scope for L1's Rust part:
//!
//! * The legacy parser. C7 hands [`Expanded::text`] to the unmodified
//!   `parse_meow_script_to_json`; this crate does not depend on the skin
//!   crate, so the hand-over is the caller's (SPEC_NOTES 2, 94).
//! * Shader emission. A `use f` binding is reported in
//!   [`Expanded::shaders`] and left out of the text; the `LEGACY`, `MSL` and
//!   `AGSL` emitters (milestone L2) turn it into shader text.

pub mod print;
pub mod sample;

use crate::ast::{BlockName, DeclBody, DeclLine, DeclNode, DeclSegment, ItemKind};
use crate::check::Checked;
use crate::diag::{Code, Diagnostic, Sink};
use crate::fold::{Budget, EvalStop, Folded, Machine, ParamOverrides, Site, Value};
use crate::limits;
use crate::report::Phase;
use crate::span::Span;
use print::Misfit;

/// One block of the expanded tree: tier T0, no slot and no generator left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpandedBlock {
    pub name: BlockName,
    /// The head's opacity as legacy text (`38%`).
    pub opacity: Option<String>,
    /// The body, one legacy-grammar line each, in order. Empty for a shader
    /// block bound with `use`.
    pub lines: Vec<String>,
}

/// A block's head as the legacy text prints it: `deck @ 38%`.
fn head(name: BlockName, opacity: Option<&str>) -> String {
    let mut head = name.canonical().to_string();
    if let Some(op) = opacity {
        head.push_str(" @ ");
        head.push_str(op);
    }
    head
}

impl Expanded {
    /// [`Expanded::text`] without the blocks named in `drop`, rebuilt from the tree (not cut out of the
    /// text, so an empty block or one with an opacity head goes too). For a reader of the legacy
    /// grammar that does not know a block, such as the shipping 6.0 decoder and the `THM1`-only
    /// `feel`, `hint` and `env` blocks.
    pub fn text_without(&self, drop: &[BlockName]) -> String {
        let header_end = self.text.find('\n').map_or(self.text.len(), |i| i + 1);
        let mut text = self.text[..header_end].to_string();
        let mut uses = self.shaders.iter();
        let mut next_use = uses.next();
        for b in &self.blocks {
            // A shader block bound with `use` is not in the legacy text (see [`Expanded::text`]).
            if b.lines.is_empty() && b.name.is_shader() && next_use.is_some_and(|u| u.block == b.name && u.opacity == b.opacity) {
                next_use = uses.next();
                continue;
            }
            if drop.contains(&b.name) {
                continue;
            }
            text.push('\n');
            print::block(&mut text, &head(b.name, b.opacity.as_deref()), &b.lines);
        }
        text
    }
}

/// A shader block bound to a function with `use`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderUse {
    pub block: BlockName,
    pub opacity: Option<String>,
    pub function: String,
}

/// A T1 program as a T0 declarative tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expanded {
    /// The whole script in legacy syntax, with an `@meow 6.0` header (and the
    /// source's `base`), ready for the legacy parser. `cart`, `kit` and
    /// program items are not legacy syntax and are left out, and so is a
    /// shader block bound with `use` (see [`Expanded::shaders`]).
    pub text: String,
    /// The same content as a tree, in source order.
    pub blocks: Vec<ExpandedBlock>,
    pub shaders: Vec<ShaderUse>,
    /// Compile fuel spent by folding and expanding together, out of
    /// [`crate::limits::COMPILE_FUEL`] (added by S4).
    pub fuel_used: u64,
}

/// Expands a checked program with its folded constants under the compile
/// budget, continuing the fuel `folded` already spent.
///
/// `folded` must come from [`crate::fold::constants`] on the same program;
/// otherwise the result is `None` with nothing reported (a caller bug, not
/// an input error). Errors: `E-GEN-002`, `E-SLT-003`, `E-BUD-001`,
/// `E-LIM-005`.
pub fn expand(checked: &Checked<'_>, source: &str, folded: &Folded, sink: &mut Sink) -> Option<Expanded> {
    expand_with(checked, source, folded, Budget::COMPILE, sink)
}

/// [`expand`] under another budget.
pub fn expand_with(checked: &Checked<'_>, source: &str, folded: &Folded, budget: Budget, sink: &mut Sink) -> Option<Expanded> {
    let mut m = Machine::new(checked, budget, Site::Slot);
    let names = |a: &[(String, Value)], b: &mut dyn Iterator<Item = &str>| a.iter().map(|(n, _)| n.as_str()).eq(b);
    if !names(&folded.params, &mut checked.globals.params.iter().map(|p| p.decl.name.name.as_str()))
        || !names(&folded.lets, &mut checked.globals.lets.iter().map(|(b, _)| b.name.name.as_str()))
    {
        return None;
    }
    m.params = folded.params.iter().map(|(_, v)| v.clone()).collect();
    m.lets = folded.lets.iter().map(|(_, v)| Some(v.clone())).collect();
    m.meter.used = folded.fuel_used;
    m.meter.held = folded.params.iter().chain(&folded.lets).fold(0usize, |s, (_, v)| s.saturating_add((v.slots() as usize).saturating_mul(8)));
    let mut x = Expander::new(m, source);
    match x.file() {
        Ok(out) => Some(out),
        Err(stop) => {
            sink.push(x.into_diag(stop));
            None
        }
    }
}

/// Folds and expands on the same evaluator. Every exit returns the fuel it
/// spent, including a fault in a later binding or slot.
pub(crate) fn bake_with(
    checked: &Checked<'_>, source: &str, params: &ParamOverrides, budget: Budget,
) -> (Phase, Result<Expanded, Box<Diagnostic>>, u64) {
    let mut m = Machine::new(checked, budget, Site::Let);
    if let Err(stop) = crate::fold::init_constants(&mut m, params) {
        return (Phase::Checked, Err(Box::new(m.report(stop))), m.meter.used.min(budget.fuel));
    }
    m.site = Site::Slot;
    let mut x = Expander::new(m, source);
    let result = x.file();
    let used = x.m.meter.used.min(budget.fuel);
    match result {
        Ok(expanded) => (Phase::Expanded, Ok(expanded), used),
        Err(stop) => (Phase::Folded, Err(Box::new(x.into_diag(stop))), used),
    }
}

enum Stop {
    Eval(EvalStop),
    Diag(Box<Diagnostic>),
}

struct Expander<'m, 'c, 'a> {
    m: Machine<'c, 'a>,
    source: &'m str,
    /// Lines so far in `motifs`, `layers`, `rigs` (all blocks of a kind
    /// together: the legacy parser appends them, `ugc_dsl.rs`).
    counts: [usize; 3],
    generated: usize,
}

impl<'m, 'c, 'a> Expander<'m, 'c, 'a> {
    fn new(m: Machine<'c, 'a>, source: &'m str) -> Self {
        Self { m, source, counts: [0; 3], generated: 0 }
    }

    fn into_diag(self, stop: Stop) -> Diagnostic {
        match stop {
            Stop::Eval(s) => self.m.report(s),
            Stop::Diag(d) => *d,
        }
    }

    fn file(&mut self) -> Result<Expanded, Stop> {
        let ch = self.m.ch;
        let mut text = String::from("@meow 6.0");
        if let Some(base) = &ch.file.header.base {
            text.push_str(" base ");
            text.push_str(base.node.as_str());
        }
        text.push('\n');
        let mut blocks = Vec::new();
        let mut shaders = Vec::new();
        for item in &ch.file.items {
            let ItemKind::Decl(block) = &item.kind else { continue };
            let name = block.name.node;
            let opacity = block.opacity.as_ref().map(|o| format!("{}%", o.node));
            let DeclBody::Lines(nodes) = &block.body else {
                return Err(Stop::Diag(Box::new(Diagnostic::new(
                    Code::EShd008,
                    item.span,
                    "a C-style shader body cannot be expanded under an `@meow 8.x` header",
                ))));
            };
            if let ([DeclNode::Use(f)], true) = (nodes.as_slice(), name.is_shader()) {
                shaders.push(ShaderUse { block: name, opacity: opacity.clone(), function: f.name.clone() });
                blocks.push(ExpandedBlock { name, opacity, lines: Vec::new() });
                continue;
            }
            let mut lines = Vec::new();
            self.nodes(name, nodes, false, &mut lines)?;
            text.push('\n');
            print::block(&mut text, &head(name, opacity.as_deref()), &lines);
            blocks.push(ExpandedBlock { name, opacity, lines });
        }
        Ok(Expanded { text, blocks, shaders, fuel_used: self.m.meter.used })
    }

    /// Unrolls a block body, charging as `bound::walk` charges the bake.
    fn nodes(&mut self, block: BlockName, nodes: &[DeclNode], generated: bool, out: &mut Vec<String>) -> Result<(), Stop> {
        for node in nodes {
            match node {
                DeclNode::Line(line) => {
                    let text = self.line(line)?;
                    // A puppet is one rig however many lines describe it; what it may hold is bounded where it is read.
                    let puppet = block == BlockName::Rigs && crate::theme_keys::PUPPET_LINES.contains(&crate::theme_keys::line_key(&text));
                    if !puppet {
                        self.count(block, line.span, generated)?;
                    }
                    out.push(text);
                }
                DeclNode::For(g) => {
                    let header = Span { start: g.span.start, end: g.hi.span.end };
                    let (mut i, end) = self.m.range(&g.lo, &g.hi).map_err(Stop::Eval)?;
                    let mut n = 0u64;
                    while i < end {
                        n = n.saturating_add(1);
                        self.m.iteration(n, header).map_err(Stop::Eval)?;
                        self.m.charge(crate::bound::cost::RANGE_STEP, header).map_err(Stop::Eval)?;
                        let mark = self.m.locals.len();
                        self.m.bind(&g.var.name, Value::Num(i), g.var.span).map_err(Stop::Eval)?;
                        self.nodes(block, &g.body, true, out)?;
                        self.m.release(mark);
                        i = crate::fold::math::total(i + 1.0);
                    }
                }
                DeclNode::If(g) => {
                    let c = self.m.expr(&g.cond).map_err(Stop::Eval)?;
                    let c = c.boolean().map_err(|f| Stop::Eval(self.m.fault(f, g.cond.span)))?;
                    if c {
                        self.nodes(block, &g.body, true, out)?;
                    }
                }
                DeclNode::Use(_) => {}
            }
        }
        Ok(())
    }

    /// One line with its slots evaluated and printed.
    fn line(&mut self, line: &DeclLine) -> Result<String, Stop> {
        let mut text = String::new();
        for seg in &line.segments {
            match seg {
                DeclSegment::Raw(span) => text.push_str(span.slice(self.source)),
                DeclSegment::Slot(slot) => {
                    let value = self.m.expr(&slot.expr).map_err(Stop::Eval)?;
                    let Some(kind) = self.m.ch.slots.get(&slot.expr.id).copied() else {
                        return Err(diag(Code::ESlt001, slot.span, "no slot is accepted at this position".into()));
                    };
                    let unit = slot.unit.as_ref().map(|u| u.node);
                    match print::slot(kind, unit, &value) {
                        Ok(s) => text.push_str(&s),
                        Err(Misfit::Pair) => {
                            return Err(Stop::Diag(Box::new(
                                Diagnostic::new(Code::ESlt003, slot.span, "this position takes one colour, not a `scheme(light, dark)` pair")
                                    .fix("use a single colour here; `#light / #dark` pairs fit only where the legacy line takes them."),
                            )))
                        }
                        Err(Misfit::NotWhole) => {
                            return Err(Stop::Diag(Box::new(
                                Diagnostic::new(
                                    Code::ESlt003,
                                    slot.span,
                                    format!("this position takes a whole number, found {}", print::number(value.num().unwrap_or(0.0))),
                                )
                                .fix("wrap the value in `round(…)`, `floor(…)` or `ceil(…)`."),
                            )))
                        }
                        Err(Misfit::Unit) => {
                            return Err(diag(Code::ESlt004, slot.span, format!("this position takes {}", kind.units_text())));
                        }
                        Err(Misfit::Shape) => {
                            return Err(diag(Code::ESlt003, slot.span, "the slot's value does not fit this position".into())
                                .with_fix("give the slot a number or a colour, whichever the legacy field takes here."));
                        }
                    }
                }
            }
        }
        Ok(text.trim().to_string())
    }

    /// Counts a produced line against its block's limit and, when a
    /// generator produced it, against the 64 generated lines (§14.3).
    fn count(&mut self, block: BlockName, span: Span, generated: bool) -> Result<(), Stop> {
        let limit = match block {
            BlockName::Motifs => Some((0, limits::MOTIFS, "motifs")),
            BlockName::Layers => Some((1, limits::VECTOR_LAYERS, "vector layers")),
            BlockName::Rigs => Some((2, limits::RIG_NODES, "rig nodes")),
            _ => None,
        };
        if let Some((k, max, what)) = limit {
            let n = self.counts.get_mut(k).map_or(usize::MAX, |c| {
                *c = c.saturating_add(1);
                *c
            });
            if n > max {
                return Err(diag(
                    Code::EGen002,
                    span,
                    format!("`{}` expands to more than {max} lines; a theme holds at most {max} {what}", block.canonical()),
                )
                .with_fix("lower the generator's range or write fewer lines in this block."));
            }
        }
        if generated {
            self.generated = self.generated.saturating_add(1);
            if self.generated > limits::GENERATED_LINES {
                return Err(diag(
                    Code::EGen002,
                    span,
                    format!("generators expand to more than {} lines in all", limits::GENERATED_LINES),
                )
                .with_fix("lower the generators' ranges."));
            }
        }
        Ok(())
    }
}

fn diag(code: Code, span: Span, message: String) -> Stop {
    Stop::Diag(Box::new(Diagnostic::new(code, span, message)))
}

impl Stop {
    fn with_fix(self, fix: &str) -> Stop {
        match self {
            Stop::Diag(d) => Stop::Diag(Box::new(d.fix(fix))),
            other => other,
        }
    }
}
