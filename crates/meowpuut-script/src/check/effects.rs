//! Facts, the call graph and the effects of §6.2: what each body does, the
//! DAG rule (`E-REC-001`, depth 16), effect inference (`E-EFF-002`), and the
//! placement rules for `view`, `on`, top-level `let`, `state` initialisers
//! and slots (`E-EFF-001`, `003`, `004`, `005`, `006`, `E-MUT-003`,
//! `E-SLT-002`).

use super::scope::Place;
use super::{Cx, FnInfo};
use crate::diag::{Code, Diagnostic};
use crate::limits;
use crate::span::Span;
use crate::ty::{Effect, Type};

/// A fact about a body that decides where it may run (§6.2, §6.1, §8.4a).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Fact {
    WriteState,
    WriteSave,
    Rand,
    Sfx,
    Haptic,
    Timer,
    Draws,
    /// `path.*` verbs outside an enclosing `draw.path(...) { }` block (`draws(path)`, C§8.9).
    DrawsPath,
    Time,
    Kit,
    Device,
    /// `box`, `clock`, `date`, `battery`, `session`, `pad`, `touch`, `L`.
    Data,
    ReadState,
    ReadSave,
}

impl Fact {
    pub const ALL: [Fact; 14] = [
        Fact::WriteState,
        Fact::WriteSave,
        Fact::Rand,
        Fact::Sfx,
        Fact::Haptic,
        Fact::Timer,
        Fact::Draws,
        Fact::DrawsPath,
        Fact::Time,
        Fact::Kit,
        Fact::Device,
        Fact::Data,
        Fact::ReadState,
        Fact::ReadSave,
    ];

    /// For messages: "writes `state`".
    pub const fn what(self) -> &'static str {
        match self {
            Fact::WriteState => "writes `state`",
            Fact::WriteSave => "writes `save`",
            Fact::Rand => "calls `rand.*`",
            Fact::Sfx => "calls `sfx.*`",
            Fact::Haptic => "calls `haptic.*`",
            Fact::Timer => "schedules or cancels a timer",
            Fact::Draws => "calls `draw.*`",
            Fact::DrawsPath => "calls `path.*`",
            Fact::Time => "reads `time.*`",
            Fact::Kit => "reads `kit.*`",
            Fact::Device => "reads `device.*`",
            Fact::Data => "reads a data namespace",
            Fact::ReadState => "reads `state`",
            Fact::ReadSave => "reads `save`",
        }
    }

    /// The facts that make a body `acts` (§6.2).
    pub const fn acts(self) -> bool {
        matches!(self, Fact::WriteState | Fact::WriteSave | Fact::Rand | Fact::Sfx | Fact::Haptic | Fact::Timer)
    }
}

/// Where a fact first arises in a body: the span, and the user function a
/// call at that span reaches it through (`None` when the body itself does).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Origin {
    pub span: Span,
    pub via: Option<usize>,
}

/// A `push`, `removeAt` or `clear` on a list of `state`/`save` (§5.2), for
/// `E-MUT-004` through calls. `key` is the list's place (`state.xs`); `None`
/// when it is reached through an index, which conflicts with every list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListWrite {
    pub key: Option<String>,
    pub method: &'static str,
    pub origin: Origin,
}

/// The facts of one body, each with its first origin, the first construct
/// that keeps it off the GPU (§10.1), and the lists it changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    at: [Option<Origin>; Fact::ALL.len()],
    pub not_gpu: Option<(Span, String)>,
    pub list_writes: Vec<ListWrite>,
}

impl Facts {
    pub fn set(&mut self, fact: Fact, origin: Origin) {
        if let Some(slot) = self.at.get_mut(fact as usize) {
            slot.get_or_insert(origin);
        }
    }

    pub fn get(&self, fact: Fact) -> Option<Origin> {
        self.at.get(fact as usize).copied().flatten()
    }

    /// Everything a callee does happens at the call.
    pub fn absorb(&mut self, callee: &Facts, call: Span, index: usize) {
        for fact in Fact::ALL {
            if callee.get(fact).is_some() {
                self.set(fact, Origin { span: call, via: Some(index) });
            }
        }
        if self.not_gpu.is_none() {
            if let Some((_, why)) = &callee.not_gpu {
                self.not_gpu = Some((call, why.clone()));
            }
        }
        for w in &callee.list_writes {
            self.write_list(ListWrite { key: w.key.clone(), method: w.method, origin: Origin { span: call, via: Some(index) } });
        }
    }

    /// Everything a callee called inside `draw.path(...) { }` does, except
    /// `DrawsPath` (consumed by the enclosing `draw.path`) and `Draws` (already
    /// reported as `E-EFF-008`).
    pub fn absorb_in_path(&mut self, callee: &Facts, call: Span, index: usize) {
        for fact in Fact::ALL {
            if matches!(fact, Fact::Draws | Fact::DrawsPath) {
                continue;
            }
            if callee.get(fact).is_some() {
                self.set(fact, Origin { span: call, via: Some(index) });
            }
        }
        if self.not_gpu.is_none() {
            if let Some((_, why)) = &callee.not_gpu {
                self.not_gpu = Some((call, why.clone()));
            }
        }
        for w in &callee.list_writes {
            self.write_list(ListWrite { key: w.key.clone(), method: w.method, origin: Origin { span: call, via: Some(index) } });
        }
    }

    /// Remembers the first change of each list.
    pub fn write_list(&mut self, w: ListWrite) {
        if !self.list_writes.iter().any(|x| x.key == w.key) {
            self.list_writes.push(w);
        }
    }

    /// The effect of §6.2; `None` for a body that both draws and acts.
    pub fn effect(&self) -> Option<Effect> {
        let acts = Fact::ALL.iter().any(|f| f.acts() && self.get(*f).is_some());
        let draws = self.get(Fact::Draws).is_some();
        let draws_path = self.get(Fact::DrawsPath).is_some();
        match (draws, draws_path, acts) {
            (true, _, true) | (_, true, true) => None,
            (true, _, false) => Some(Effect::Draws),
            (false, true, false) => Some(Effect::DrawsPath),
            (false, false, true) => Some(Effect::Acts),
            (false, false, false) => Some(Effect::Pure),
        }
    }
}

/// The call graph: cycles, depth, the order callees-first, the propagated
/// facts and effect of every function.
pub(crate) fn graph(cx: &mut Cx<'_, '_>) {
    let n = cx.fn_own.len();
    let order = post_order(cx, n);
    let mut depth = vec![0u32; n];
    let mut infos: Vec<Option<FnInfo>> = vec![None; n];
    cx.fn_needs_push.resize(n, None);
    for &i in &order {
        let Some(own) = cx.fn_own.get(i).cloned() else { continue };
        let mut facts = own.facts.clone();
        let mut callees: Vec<usize> = Vec::new();
        let mut d = 0u32;
        for call in &own.calls {
            if let Some(Some(callee)) = infos.get(call.callee) {
                if call.in_path {
                    if callee.facts.get(Fact::Draws).is_some() {
                        let callee_name = cx.g.fns.get(call.callee).map_or("?", |f| f.name.name.as_str());
                        cx.push(
                            Diagnostic::new(
                                Code::EEff008,
                                call.span,
                                format!("`{callee_name}` calls `draw.*` and cannot be called inside `draw.path`"),
                            )
                            .fix("only pure and `draws(path)` helpers may be called inside `draw.path(...) { }`."),
                        );
                    }
                    facts.absorb_in_path(&callee.facts, call.span, call.callee);
                } else {
                    facts.absorb(&callee.facts, call.span, call.callee);
                }
                d = d.max(depth.get(call.callee).copied().unwrap_or(0));
                if call.outside_push && cx.fn_needs_push.get(call.callee).copied().flatten().is_some() {
                    if let Some(slot) = cx.fn_needs_push.get_mut(i) {
                        slot.get_or_insert(call.span);
                    }
                }
            }
            callees.push(call.callee);
        }
        if facts.get(Fact::Draws).is_some() && facts.get(Fact::DrawsPath).is_some() {
            if let Some((name, span)) = cx.g.fns.get(i).map(|f| (f.name.name.clone(), f.name.span)) {
                cx.push(
                    Diagnostic::new(
                        Code::EEff008,
                        span,
                        format!("`{name}` mixes `path.*` verbs with other `draw.*` calls"),
                    )
                    .fix("split `path.*` verbs into a `draws(path)` helper called inside `draw.path(...) { }`."),
                );
            }
        }
        callees.sort_unstable();
        callees.dedup();
        let level = d.saturating_add(1);
        if let Some(slot) = depth.get_mut(i) {
            *slot = level;
        }
        let name = cx.g.fns.get(i).map(|f| (f.name.name.clone(), f.name.span));
        if level > limits::CALL_DEPTH {
            if let Some((name, span)) = &name {
                cx.push(
                    Diagnostic::new(Code::ELim003, *span, format!("calls nested {level} deep from `{name}`; the limit is 16"))
                        .fix("flatten the call chain by inlining a helper."),
                );
            }
        }
        let effect = match facts.effect() {
            Some(effect) => effect,
            None => {
                if let Some((name, span)) = &name {
                    both_draws_and_acts(cx, name, *span, &facts);
                }
                Effect::Pure
            }
        };
        let (params, ret, tainted) = cx
            .fns
            .get(i)
            .map(|f| (f.params.clone(), f.ret.clone(), f.tainted))
            .unwrap_or((Vec::new(), Type::Unit, false));
        if let Some(slot) = infos.get_mut(i) {
            *slot = Some(FnInfo { params, ret, effect, facts, callees, tainted });
        }
    }
    for (i, info) in infos.into_iter().enumerate() {
        if let (Some(info), Some(slot)) = (info, cx.fns.get_mut(i)) {
            *slot = info;
        }
    }
    cx.fn_order = order;
}

fn both_draws_and_acts(cx: &mut Cx<'_, '_>, name: &str, span: Span, facts: &Facts) {
    let act = Fact::ALL.iter().copied().find(|f| f.acts() && facts.get(*f).is_some());
    let what = act.map_or("acts", Fact::what);
    cx.push(
        Diagnostic::new(Code::EEff002, span, format!("`{name}` both draws and {what}"))
            .fix("split it into a drawing function for `view` and an acting one for `on`."),
    );
}

/// Every function in post order (callees first); a back edge is a cycle,
/// reported once with its path (`E-REC-001`). Iterative, so a deep graph
/// cannot exhaust the native stack.
fn post_order(cx: &mut Cx<'_, '_>, n: usize) -> Vec<usize> {
    let mut state = vec![0u8; n]; // 0 new, 1 on the stack, 2 done
    let mut order = Vec::with_capacity(n);
    let mut reported = false;
    for root in 0..n {
        if state.get(root) != Some(&0) {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(root, 0)];
        if let Some(s) = state.get_mut(root) {
            *s = 1;
        }
        while let Some(&mut (node, ref mut next)) = stack.last_mut() {
            let calls = cx.fn_own.get(node).map(|s| s.calls.clone()).unwrap_or_default();
            if let Some(call) = calls.get(*next) {
                *next = next.saturating_add(1);
                match state.get(call.callee).copied() {
                    Some(0) => {
                        if let Some(s) = state.get_mut(call.callee) {
                            *s = 1;
                        }
                        stack.push((call.callee, 0));
                    }
                    Some(1) if !reported => {
                        reported = true;
                        let path = cycle_path(cx, &stack, call.callee);
                        cx.push(
                            Diagnostic::new(Code::ERec001, call.span, format!("recursion: {path}"))
                                .fix("rewrite the recursion as a bounded `for` loop."),
                        );
                    }
                    _ => {}
                }
            } else {
                if let Some(s) = state.get_mut(node) {
                    *s = 2;
                }
                order.push(node);
                stack.pop();
            }
        }
    }
    order
}

fn cycle_path(cx: &Cx<'_, '_>, stack: &[(usize, usize)], back_to: usize) -> String {
    let start = stack.iter().position(|(f, _)| *f == back_to).unwrap_or(0);
    let name = |i: usize| cx.g.fns.get(i).map_or("?".to_string(), |f| f.name.name.clone());
    let mut parts: Vec<String> = stack.iter().skip(start).map(|(f, _)| name(*f)).collect();
    parts.push(name(back_to));
    parts.join(" -> ")
}

/// The placement rules of §6.2 for every body that is not a function.
pub(crate) fn placement(cx: &mut Cx<'_, '_>) {
    let entries = std::mem::take(&mut cx.entries);
    for entry in &entries {
        let mut facts = entry.facts.clone();
        for call in &entry.calls {
            if let Some(info) = cx.fns.get(call.callee) {
                let callee = info.facts.clone();
                if call.in_path {
                    if callee.get(Fact::Draws).is_some() {
                        let callee_name = cx.g.fns.get(call.callee).map_or("?", |f| f.name.name.as_str());
                        cx.push(
                            Diagnostic::new(
                                Code::EEff008,
                                call.span,
                                format!("`{callee_name}` calls `draw.*` and cannot be called inside `draw.path`"),
                            )
                            .fix("only pure and `draws(path)` helpers may be called inside `draw.path(...) { }`."),
                        );
                    }
                    facts.absorb_in_path(&callee, call.span, call.callee);
                } else {
                    facts.absorb(&callee, call.span, call.callee);
                }
            }
            let needs_push = cx.fn_needs_push.get(call.callee).copied().flatten().is_some();
            if entry.place == Place::View && call.outside_push && needs_push {
                cx.push(
                    Diagnostic::new(Code::EEff006, call.span, "this call uses a transform outside `draw.push()`")
                        .fix("wrap the call in `draw.push()` and `draw.pop()`."),
                );
            }
        }
        check_place(cx, entry.place, &facts);
    }
    cx.entries = entries;
}

/// One diagnostic for the first fact a place forbids, in priority order.
fn check_place(cx: &mut Cx<'_, '_>, place: Place, facts: &Facts) {
    use Fact as F;
    let rules: &[(Fact, Code)] = match place {
        Place::View => &[
            (F::WriteState, Code::EEff001),
            (F::WriteSave, Code::EEff001),
            (F::Rand, Code::EEff005),
            (F::Sfx, Code::EEff001),
            (F::Haptic, Code::EEff001),
            (F::Timer, Code::EEff001),
            (F::DrawsPath, Code::EEff008),
        ],
        Place::Handler => &[(F::Draws, Code::EEff003), (F::DrawsPath, Code::EEff008)],
        Place::Let(_) | Place::StateInit => &[
            (F::WriteState, Code::EMut003),
            (F::WriteSave, Code::EMut003),
            (F::Rand, Code::EEff004),
            (F::Time, Code::EEff004),
            (F::Kit, Code::EEff004),
            (F::Device, Code::EEff004),
            (F::Data, Code::EEff004),
            (F::ReadState, Code::EEff004),
            (F::ReadSave, Code::EEff004),
            (F::Draws, Code::EEff004),
            (F::DrawsPath, Code::EEff004),
            (F::Sfx, Code::EEff004),
            (F::Haptic, Code::EEff004),
            (F::Timer, Code::EEff004),
        ],
        Place::Slot => &[
            (F::WriteState, Code::EMut003),
            (F::WriteSave, Code::EMut003),
            (F::Rand, Code::ESlt002),
            (F::Time, Code::ESlt002),
            (F::Kit, Code::ESlt002),
            (F::Device, Code::ESlt002),
            (F::Data, Code::ESlt002),
            (F::ReadState, Code::ESlt002),
            (F::ReadSave, Code::ESlt002),
            (F::Draws, Code::ESlt002),
            (F::DrawsPath, Code::ESlt002),
            (F::Sfx, Code::ESlt002),
            (F::Haptic, Code::ESlt002),
            (F::Timer, Code::ESlt002),
        ],
        // A panel's host grants no capability that acts or reads run-time
        // data, so `E-CAP-001` already covers every other fact.
        Place::Fn(_) | Place::Sprite | Place::Panel => &[],
    };
    let Some((fact, code, origin)) =
        rules.iter().find_map(|(fact, code)| facts.get(*fact).map(|origin| (*fact, *code, origin)))
    else {
        return;
    };
    let through = origin
        .via
        .and_then(|i| cx.g.fns.get(i))
        .map(|f| format!(" (through `{}`)", f.name.name))
        .unwrap_or_default();
    let message = format!("{} {}{through}", place.what(), fact.what());
    let fix = match code {
        Code::EEff001 => "move the change into an `on` handler; `view` only reads.",
        Code::EEff003 => "move the drawing into `view`; handlers only change state.",
        Code::EEff004 => "make it a `fn`, or compute it in `on start` and keep it in `state`.",
        Code::EEff005 => "use `hash(i)` for a value that looks random in `view`.",
        Code::EEff008 => "move `path.*` calls inside a `draw.path(...) { }` block.",
        Code::ESlt002 => "this field is baked once; put moving effects in a shader.",
        _ => "only `on` handlers and the functions they call may write `state` or `save`.",
    };
    cx.push(Diagnostic::new(code, origin.span, message).fix(fix));
}
