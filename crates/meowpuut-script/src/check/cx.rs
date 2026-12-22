//! The checker's working state, shared by the passes, and what one body
//! leaves for the call graph.

use std::collections::BTreeMap;

use super::interval::Iv;
use super::{scope, tier, CartValues, Checked, Facts, FnInfo, Globals, Res, ShaderEntry, ShaderPoint, SlotKind};
use crate::ast::{Expr, ExprId, File};
use crate::diag::{Diagnostic, Sink};
use crate::host::{Cap, CapSet, HostId, HostProfile, Tier};
use crate::span::Span;
use crate::ty::Type;

/// A call to a user function from a body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CallSite {
    pub callee: usize,
    pub span: Span,
    /// The call is not inside any `draw.push()` of the calling body.
    pub outside_push: bool,
    /// The call occurs inside a `draw.path(...) { }` block (C§8.9, G-08).
    pub in_path: bool,
    /// The lists the `for … in` loops around the call iterate (`E-MUT-004`).
    pub iterating: Vec<String>,
}

/// The facts and calls of one body, for the call graph and placement.
#[derive(Clone, Debug)]
pub(crate) struct EntrySummary {
    pub place: scope::Place,
    pub facts: Facts,
    pub calls: Vec<CallSite>,
}

/// The checker's working state, shared by the passes.
pub(crate) struct Cx<'a, 's> {
    pub file: &'a File,
    pub source: &'a str,
    pub host: HostId,
    pub profile: &'static HostProfile,
    pub sink: &'s mut Sink,
    pub g: Globals<'a>,
    pub fns: Vec<FnInfo>,
    pub fn_order: Vec<usize>,
    pub let_order: Vec<usize>,
    /// Per top-level `let`: the values its initialiser can take (§6.3),
    /// computed once in dependency order so a chain of lets is walked in
    /// linear time. `None` when unbounded or not computed (a cycle).
    pub let_ivs: Vec<Option<Iv>>,
    /// Per function: its own body's facts and calls (before propagation).
    pub fn_own: Vec<EntrySummary>,
    /// Per function: whether it uses a transform outside its own `push`.
    pub fn_needs_push: Vec<Option<Span>>,
    pub entries: Vec<EntrySummary>,
    pub types: Vec<Option<Type>>,
    pub res: Vec<Option<Res>>,
    pub loops: Vec<Option<u64>>,
    pub slots: BTreeMap<ExprId, SlotKind>,
    pub cart: CartValues,
    pub shaders: Vec<ShaderEntry>,
    /// Functions bound as shader entries (`use`, `draw.shade`).
    pub shader_fns: BTreeMap<usize, Vec<ShaderPoint>>,
    /// The first use of each capability.
    pub cap_uses: BTreeMap<Cap, Span>,
    /// String literals that became `text` (§17.2: at most 16).
    pub text_literals: Vec<Span>,
    /// Distinct (`voice`, `scale`) pairs of `sfx.note` (CANVAS.md §9.2).
    pub note_pairs: Vec<(String, String)>,
    /// G-15: `haptic.pattern(segs)` calls (`(call.id, arg_expr, call.span)`).
    pub haptic_pattern_calls: Vec<(ExprId, Expr, Span)>,
    /// True if any `sfx.synth` call appeared in this file (G-16).
    pub has_synth: bool,
    /// `draw.field` calls and their cells per frame (`limits::FIELD_*`).
    pub field_calls: usize,
    pub field_cells: u64,
    /// Distinct `TimerTag` literals and where each first appears (§6.7: at
    /// most 8).
    pub timer_tags: Vec<(u32, String)>,
    /// Every string literal of program code, for the safety gate.
    pub strings: Vec<(Span, String)>,
    /// Every identifier the program declares, for the safety gate.
    pub idents: Vec<(Span, String)>,
    /// The distinct `asset.image` ids with the source offset of their first
    /// use; sorted by it into slots at the end, so slots follow the source
    /// and not the `let` dependency order (§9.5).
    pub images: Vec<(u32, String)>,
    /// `W-KIT-002`: the first offending literal and how many there were.
    pub kit_literals: Option<(Span, u32)>,
    /// The first construct of each tier above T0 (§7), for `E-TIR-001`.
    pub tier_marks: [Option<(Span, String)>; 2],
    /// A count limit was exceeded; the walk stops early.
    pub stop: bool,
}

impl<'a, 's> Cx<'a, 's> {
    pub(super) fn new(file: &'a File, source: &'a str, host: HostId, sink: &'s mut Sink) -> Cx<'a, 's> {
        let n = file.expr_count as usize;
        Cx {
            file,
            source,
            host,
            profile: host.profile(),
            sink,
            g: Globals::default(),
            fns: Vec::new(),
            fn_order: Vec::new(),
            let_order: Vec::new(),
            let_ivs: Vec::new(),
            fn_own: Vec::new(),
            fn_needs_push: Vec::new(),
            entries: Vec::new(),
            types: vec![None; n],
            res: vec![None; n],
            loops: vec![None; file.loop_count as usize],
            slots: BTreeMap::new(),
            cart: CartValues::default(),
            shaders: Vec::new(),
            shader_fns: BTreeMap::new(),
            cap_uses: BTreeMap::new(),
            text_literals: Vec::new(),
            note_pairs: Vec::new(),
            haptic_pattern_calls: Vec::new(),
            has_synth: false,
            field_calls: 0,
            field_cells: 0,
            timer_tags: Vec::new(),
            strings: Vec::new(),
            idents: Vec::new(),
            images: Vec::new(),
            kit_literals: None,
            tier_marks: [None, None],
            stop: false,
        }
    }

    pub fn push(&mut self, diagnostic: Diagnostic) {
        self.sink.push(diagnostic);
    }

    pub fn use_cap(&mut self, cap: Cap, span: Span) {
        self.cap_uses.entry(cap).or_insert(span);
    }

    /// Remembers the first construct that puts the program in `tier`.
    pub fn mark_tier(&mut self, tier: Tier, span: Span, what: &str) {
        let slot = match tier {
            Tier::T1 => self.tier_marks.get_mut(0),
            Tier::T2 => self.tier_marks.get_mut(1),
            _ => None,
        };
        if let Some(slot) = slot {
            slot.get_or_insert_with(|| (span, what.to_string()));
        }
    }

    pub fn set_type(&mut self, id: ExprId, ty: Type) {
        if let Some(slot) = self.types.get_mut(id.0 as usize) {
            *slot = Some(ty);
        }
        if let Some(slot) = self.res.get_mut(id.0 as usize) {
            slot.get_or_insert(Res::None);
        }
    }

    pub fn set_loop(&mut self, id: crate::ast::LoopId, n: u64) {
        if let Some(slot) = self.loops.get_mut(id.0 as usize) {
            *slot = Some(n);
        }
    }

    pub fn set_res(&mut self, id: ExprId, res: Res) {
        if let Some(slot) = self.res.get_mut(id.0 as usize) {
            *slot = Some(res);
        }
    }

    pub(super) fn finish(self) -> Option<Checked<'a>> {
        if self.sink.has_errors() {
            return None;
        }
        let state_slots = self.g.state.iter().fold(0u32, |sum, (_, t)| sum.saturating_add(t.slots()));
        let pool_slots = self.g.state.iter().filter(|(_, t)| t.pool_capacity().is_some()).map(|(_, t)| t.slots()).sum();
        let save_slots = self.g.save.iter().fold(0u32, |sum, (_, t)| sum.saturating_add(t.slots()));
        let mut images = self.images;
        images.sort();
        let images = images.into_iter().map(|(_, id)| id).collect();
        let mut timer_tags = self.timer_tags;
        timer_tags.sort();
        let timer_tags = timer_tags.into_iter().map(|(_, tag)| tag).collect();
        let caps = self.cap_uses.keys().fold(CapSet::EMPTY, |set, cap| set.with(*cap));
        let tier = tier::of(&self.tier_marks);
        Some(Checked {
            file: self.file,
            source: self.source,
            host: self.host,
            profile: self.profile,
            tier,
            caps,
            globals: self.g,
            types: self.types,
            res: self.res,
            loops: self.loops,
            fns: self.fns,
            fn_order: self.fn_order,
            let_order: self.let_order,
            cart: self.cart,
            shaders: self.shaders,
            slots: self.slots,
            state_slots,
            pool_slots,
            save_slots,
            images,
            timer_tags,
            haptic_pattern_calls: self.haptic_pattern_calls,
        })
    }
}

/// `` `a`, `b` and `c` `` for a message, at most twelve names.
pub(crate) fn name_list<S: AsRef<str>>(names: &[S]) -> String {
    let mut parts: Vec<String> = names.iter().take(12).map(|n| format!("`{}`", n.as_ref())).collect();
    if names.len() > 12 {
        parts.push("…".into());
    }
    parts.join(", ")
}
