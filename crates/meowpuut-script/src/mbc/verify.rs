//! The `MBC1` verifier (LANGUAGE.md §16.3): one pass over the code plus one
//! walk of the call graph, so time is linear in the input length.
//!
//! The verifier does not type registers: cells are untagged 8-byte values,
//! so the VM must bounds-check a handle (a `Str` constant index, an indexed
//! slot) where it consumes one. Everything that is static is checked here.

use super::ext::{FX_TAG_HAPTIC, FX_TAG_SYNTH, FX_TAG_SYNTH2};
use super::format::{
    decode, draw_arity, EntryKind, Module, Op, Shape, TimerOp, Word, ACTING_CAPS, COST_TABLE, LANG, MATH_FNS, MAX_DEPTH,
    MAX_REGS, MAX_STACK, MAX_STATE_SLOTS, EMIT_ARGS, PARTICLE_ARGS, PARTICLE_CELLS, STEP_ARGS, TIMER_SLOTS,
};
use super::format::Const;
use super::host_abi::{haptic_pattern_fn_id, synth_fn_id, synth_seed_fn_id};
use super::{Count, MbcError};
use crate::drawlist::OP_PARTICLES;
use crate::limits;
use crate::host::{Cap, CapSet, HostId};

/// What the host running the module allows. The header's `caps` are never
/// trusted; only `granted` is (rule 5), and only within the host's profile:
/// see [`Policy::effective`].
#[derive(Clone, Copy, Debug)]
pub struct Policy {
    pub host: HostId,
    pub granted: CapSet,
}

impl Policy {
    /// The grant a module actually gets: `granted ∩ host.profile().caps`.
    /// Bits outside the profile are ignored, so a host may pass "everything"
    /// and an `MBC1` cart can never reach a capability its host lacks (e.g.
    /// `session` under `keyboard.canvas`). [`verify`] and the compiler apply it
    /// on entry, so every caller (C, JNI, wasm) gets the same clamp.
    pub fn effective(&self) -> Policy {
        Policy { host: self.host, granted: self.granted.intersect(self.host.profile().caps) }
    }
}

/// A module that passed [`verify`] against one [`Policy`].
#[derive(Clone, Debug)]
pub struct Verified(Module);

impl Verified {
    pub fn module(&self) -> &Module {
        &self.0
    }

    pub fn into_module(self) -> Module {
        self.0
    }
}

const NO_BLOCK: u32 = u32::MAX;

/// Decodes and verifies an untrusted module. Never panics.
pub fn verify(bytes: &[u8], policy: &Policy) -> Result<Verified, MbcError> {
    let policy = &policy.effective();
    let m = decode(bytes)?;
    if m.lang != LANG || m.cost != COST_TABLE {
        return Err(MbcError::Version { major: m.lang.0, minor: m.lang.1, cost: m.cost });
    }
    let host = HostId::ALL.iter().position(|h| *h == policy.host).unwrap_or(usize::MAX);
    if usize::from(m.host) != host {
        return Err(MbcError::HostMismatch { found: m.host });
    }
    // G-07: cells beyond the base cap only exist for particle pools.
    if m.state_slots > MAX_STATE_SLOTS && !policy.granted.contains(Cap::Particles) {
        return Err(MbcError::Count { which: Count::StateSlots, value: u32::from(m.state_slots) });
    }
    check_funcs(&m)?;
    check_entries(&m, policy)?;
    let leader = block_map(&m)?;
    let scan = scan(&m, policy, &leader)?;
    check_graph(&m, &scan)?;
    Ok(Verified(m))
}

/// Functions tile the code section in order; frames fit their limits.
fn check_funcs(m: &Module) -> Result<(), MbcError> {
    let mut expected = 0u64;
    for (i, f) in m.funcs.iter().enumerate() {
        let ok = u64::from(f.start) == expected
            && f.len >= 1
            && f.regs <= MAX_REGS
            && u16::from(f.params) <= f.regs
            && u16::from(f.rets) <= f.regs;
        if !ok {
            return Err(MbcError::Function { func: i as u16 });
        }
        expected += u64::from(f.len);
    }
    if expected != m.code.len() as u64 {
        return Err(MbcError::Function { func: m.funcs.len() as u16 });
    }
    Ok(())
}

/// One entry per kind (per view index for views), the function's shape
/// matches the kind, and an event's capability is granted.
fn check_entries(m: &Module, policy: &Policy) -> Result<(), MbcError> {
    let mut kinds = 0u32;
    let mut views = [false; 256];
    for (i, e) in m.entries.iter().enumerate() {
        let bad = MbcError::Entry { entry: i as u16 };
        let fresh = match e.kind {
            EntryKind::View => !std::mem::replace(&mut views[usize::from(e.view)], true),
            kind => e.view == 0 && kinds & (1 << kind as u32) == 0,
        };
        kinds |= 1 << e.kind as u32;
        let func = m.funcs.get(usize::from(e.func)).ok_or(bad)?;
        let cap = match e.kind {
            EntryKind::Press | EntryKind::Release => Some(Cap::Pads),
            EntryKind::Touch => Some(Cap::Touch),
            EntryKind::Timer => Some(Cap::Time),
            _ => None,
        };
        let granted = cap.is_none_or(|c| policy.granted.contains(c));
        if !fresh || func.params != e.kind.params() || func.rets != 0 || !granted {
            return Err(bad);
        }
    }
    Ok(())
}

/// Code word → block index, or [`NO_BLOCK`]. Blocks are strictly ascending,
/// inside the code, and every function starts one.
fn block_map(m: &Module) -> Result<Vec<u32>, MbcError> {
    let mut leader = vec![NO_BLOCK; m.code.len()];
    let mut prev: Option<u32> = None;
    for (i, b) in m.blocks.iter().enumerate() {
        let slot = leader.get_mut(b.start as usize);
        match (slot, prev) {
            (Some(slot), p) if p.is_none_or(|p| b.start > p) => *slot = i as u32,
            _ => return Err(MbcError::Block { pc: b.start }),
        }
        prev = Some(b.start);
    }
    for f in &m.funcs {
        if leader[f.start as usize] == NO_BLOCK {
            return Err(MbcError::Block { pc: f.start });
        }
    }
    Ok(leader)
}

/// Per function: callees, and the first instruction that writes state or
/// acts, and the first that draws.
struct FuncFacts {
    callees: Vec<u16>,
    writes_at: Option<u32>,
    draws_at: Option<u32>,
}

struct Scan {
    facts: Vec<FuncFacts>,
}

/// The linear pass over every function's instructions (rules 2, 3, 5, 7).
/// The distinct particle pools a module's instructions name, as
/// `(list cell, capacity)`: at most [`limits::PARTICLE_POOLS`], disjoint, inside
/// `state`, and together within the host's particle cap (§17.3a).
#[derive(Default)]
struct Pools(Vec<(u32, u32)>);

impl Pools {
    fn admit(&mut self, ext: u32, m: &Module, policy: &Policy) -> bool {
        let (base, cap) = (ext & 0xFFFF, ext >> 16);
        let most = policy.host.profile().budgets.particles;
        let end = |base: u32, cap: u32| base + 1 + PARTICLE_CELLS as u32 * cap;
        if cap < 1 || cap > most || end(base, cap) > u32::from(m.state_slots) {
            return false;
        }
        if self.0.contains(&(base, cap)) {
            return true;
        }
        let disjoint = self.0.iter().all(|&(b, c)| end(base, cap) <= b || end(b, c) <= base);
        let total: u32 = self.0.iter().map(|p| p.1).sum();
        self.0.push((base, cap));
        disjoint && self.0.len() <= limits::PARTICLE_POOLS && total + cap <= most
    }
}

fn scan(m: &Module, policy: &Policy, leader: &[u32]) -> Result<Scan, MbcError> {
    let mut boundary = vec![false; m.code.len()];
    let mut jumps: Vec<(u32, u32)> = Vec::new();
    let mut facts = Vec::with_capacity(m.funcs.len());
    let haptic_pat_fn = haptic_pattern_fn_id();
    let synth_fn = synth_fn_id();
    let synth_seed_fn = synth_seed_fn_id();
    let mut pools = Pools::default();
    for (fi, f) in m.funcs.iter().enumerate() {
        let regs = u32::from(f.regs);
        let end = f.start + f.len;
        let mut ff = FuncFacts { callees: Vec::new(), writes_at: None, draws_at: None };
        let mut block = (NO_BLOCK, 0u32, false);
        let mut need_leader = false;
        let mut terminal = false;
        let mut prev_loadi: Option<(u8, u16)> = None;
        let mut pc = f.start;
        while pc < end {
            let at = pc as usize;
            if leader[at] != NO_BLOCK {
                close_block(m, block)?;
                block = (leader[at], 0, false);
                prev_loadi = None;
            } else if need_leader {
                return Err(MbcError::Block { pc });
            }
            boundary[at] = true;
            let w = Word(m.code[at]);
            let op = Op::from_byte(w.op()).ok_or(MbcError::BadOpcode { pc })?;
            let shape = op.shape();
            let ext = if shape.has_ext() {
                if pc + 1 >= end {
                    return Err(MbcError::TruncatedInsn { pc });
                }
                Word(m.code[at + 1])
            } else {
                Word(0)
            };
            block.1 += op.cost();

            let (a, b, c, bx) = (u32::from(w.a()), u32::from(w.b()), u32::from(w.c()), u32::from(w.bx()));
            let reserved = |zero: bool| if zero { Ok(()) } else { Err(MbcError::Reserved { pc }) };
            let span = |base: u32, n: u32| if base + n <= regs { Ok(()) } else { Err(MbcError::Register { pc }) };
            let slot = |ok: bool| if ok { Ok(()) } else { Err(MbcError::Slot { pc }) };
            let cap = |cap: Cap| if policy.granted.contains(cap) { Ok(()) } else { Err(MbcError::CapNotGranted { pc, cap: cap as u8 }) };
            let target = f.start + bx;
            match shape {
                Shape::Nothing => reserved(a == 0 && bx == 0)?,
                Shape::RegReg => (span(a, 1)?, span(b, 1)?, reserved(c == 0)?).2,
                Shape::RegRegReg => (span(a, 1)?, span(b, 1)?, span(c, 1)?).2,
                Shape::Math => {
                    (span(a, 1)?, span(b, 1)?);
                    if c as usize >= MATH_FNS.len() {
                        return Err(MbcError::BadOpcode { pc });
                    }
                }
                Shape::RegNum | Shape::RegStr => {
                    span(a, 1)?;
                    let ok = match (m.consts.get(bx as usize), shape) {
                        (Some(Const::Num(_)), Shape::RegNum) | (Some(Const::Str(_)), Shape::RegStr) => true,
                        _ => false,
                    };
                    if !ok {
                        return Err(MbcError::ConstIndex { pc });
                    }
                }
                Shape::RegImm => span(a, 1)?,
                Shape::Jump | Shape::CondJump | Shape::Loop | Shape::JumpBack => {
                    match shape {
                        Shape::Jump | Shape::JumpBack => reserved(a == 0)?,
                        _ => span(a, 1)?,
                    }
                    let forward = !matches!(shape, Shape::Loop | Shape::JumpBack);
                    block.2 |= !forward;
                    if target >= end || (forward && target <= pc) || (!forward && target > pc) {
                        return Err(MbcError::JumpTarget { pc });
                    }
                    jumps.push((pc, target));
                }
                Shape::Call => {
                    reserved(c == 0)?;
                    let callee = m.funcs.get(b as usize).ok_or(MbcError::FuncIndex { pc })?;
                    span(a, u32::from(callee.params.max(callee.rets)))?;
                    ff.callees.push(b as u16);
                }
                Shape::Ret => {
                    reserved(c == 0)?;
                    if b != u32::from(f.rets) {
                        return Err(MbcError::ReturnArity { pc });
                    }
                    span(a, b)?;
                }
                Shape::State => (span(a, 1)?, slot(bx < u32::from(m.state_slots))?).1,
                Shape::Save => (cap(Cap::Save)?, span(a, 1)?, slot(bx < u32::from(m.save_slots))?).2,
                Shape::SaveX => {
                    cap(Cap::Save)?;
                    span(a, 1)?;
                    span(b, 1)?;
                    reserved(c == 0)?;
                    let (base, len) = (ext.0 & 0xFFFF, ext.0 >> 16);
                    slot(len >= 1 && base + len <= u32::from(m.save_slots))?;
                }
                Shape::StateX | Shape::RegX => {
                    (span(a, 1)?, span(b, 1)?, reserved(c == 0)?);
                    let (base, len) = (ext.0 & 0xFFFF, ext.0 >> 16);
                    match shape {
                        Shape::StateX => slot(len >= 1 && base + len <= u32::from(m.state_slots))?,
                        _ if len >= 1 => span(base, len)?,
                        _ => return Err(MbcError::Register { pc }),
                    }
                }
                Shape::Host => {
                    let host_cap = *Cap::ALL.get(b as usize).ok_or(MbcError::CapNotGranted { pc, cap: b as u8 })?;
                    cap(host_cap)?;
                    let fn_id = (ext.0 & 0xFFFF) as u16;
                    let rets = ext.0 >> 16;
                    span(a, c.max(rets))?;
                    // Rule 8: `haptic.pattern` / `sfx.synth` name their `fx_table` entry by a
                    // `LOADI a, fx_index` right before them in the same block.
                    let fx_ref: Option<(u32, &[u8])> = if host_cap == Cap::Haptic && fn_id == haptic_pat_fn {
                        Some((1, &[FX_TAG_HAPTIC]))
                    } else if host_cap == Cap::Sfx && fn_id == synth_fn {
                        Some((3, &[FX_TAG_SYNTH, FX_TAG_SYNTH2]))
                    } else if host_cap == Cap::Sfx && fn_id == synth_seed_fn {
                        Some((4, &[FX_TAG_SYNTH, FX_TAG_SYNTH2]))
                    } else {
                        None
                    };
                    if let Some((argc, tags)) = fx_ref {
                        let valid_ref = c == argc
                            && rets == 0
                            && matches!(
                                prev_loadi,
                                Some((reg, idx))
                                    if u32::from(reg) == a
                                        && m.ext.fx_table.get(usize::from(idx)).is_some_and(|e| tags.contains(&e.tag()))
                            );
                        if !valid_ref {
                            return Err(MbcError::ExtTable { at: pc as usize });
                        }
                    }
                    if ACTING_CAPS.contains(&host_cap) {
                        ff.writes_at.get_or_insert(pc);
                    }
                }
                // G-07: `DRAWPX`; the pool span is static and bounded by
                // the host's particle cap.
                Shape::DrawPool => {
                    (cap(Cap::Draw)?, cap(Cap::Particles)?, reserved(c == 0)?);
                    if b != u32::from(OP_PARTICLES) {
                        return Err(MbcError::DrawOp { pc });
                    }
                    span(a, PARTICLE_ARGS)?;
                    slot(pools.admit(ext.0, m, policy))?;
                    ff.draws_at.get_or_insert(pc);
                }
                // G-13: `PEMIT` / `PSTEP` rewrite a pool, so they are
                // state writes: never reachable from a view (rule 6).
                Shape::PoolEmit | Shape::PoolStep => {
                    (cap(Cap::Particles)?, reserved(b == 0 && c == 0)?);
                    span(a, if shape == Shape::PoolEmit { EMIT_ARGS } else { STEP_ARGS })?;
                    slot(pools.admit(ext.0, m, policy))?;
                    ff.writes_at.get_or_insert(pc);
                }
                Shape::Draw => {
                    cap(Cap::Draw)?;
                    if w.b() == crate::drawlist::OP_IMAGE {
                        cap(Cap::Asset)?;
                    }
                    match draw_arity(w.b(), w.c()) {
                        None => return Err(MbcError::DrawOp { pc }),
                        Some(0) => reserved(a == 0)?,
                        Some(n) => span(a, n)?,
                    }
                    ff.draws_at.get_or_insert(pc);
                }
                Shape::Timer => {
                    cap(Cap::Time)?;
                    let top = TimerOp::from_byte(w.b()).ok_or(MbcError::BadOpcode { pc })?;
                    match top {
                        TimerOp::Clear => reserved(c == 0)?,
                        _ => slot(c < u32::from(TIMER_SLOTS))?,
                    }
                    match top.regs() {
                        0 => reserved(a == 0)?,
                        n => span(a, n)?,
                    }
                    if top.writes() {
                        ff.writes_at.get_or_insert(pc);
                    }
                }
            }
            if matches!(op, Op::SetG | Op::SetGx | Op::SetSv | Op::SetSvx) {
                ff.writes_at.get_or_insert(pc);
            }
            prev_loadi = if op == Op::LoadI { Some((w.a(), w.bx())) } else { None };
            need_leader = matches!(shape, Shape::Jump | Shape::CondJump | Shape::Loop | Shape::JumpBack | Shape::Ret);
            terminal = matches!(shape, Shape::Jump | Shape::JumpBack | Shape::Ret);
            pc += 1 + u32::from(shape.has_ext());
        }
        close_block(m, block)?;
        if !terminal {
            return Err(MbcError::FallsOffEnd { func: fi as u16 });
        }
        facts.push(ff);
    }
    for (pc, target) in jumps {
        if !boundary[target as usize] || leader[target as usize] == NO_BLOCK {
            return Err(MbcError::JumpTarget { pc });
        }
    }
    for b in &m.blocks {
        if !boundary[b.start as usize] {
            return Err(MbcError::Block { pc: b.start });
        }
    }
    Ok(Scan { facts })
}

/// A block's declared fuel equals the cost of its instructions, and a block
/// that ends in a back edge (`LOOP`, `JMP_BACK`) charges at least
/// [`MIN_BACK_EDGE_FUEL`] (rule 7: every lap of a loop strictly burns fuel,
/// which is the termination proof of `while`).
fn close_block(m: &Module, (index, computed, back_edge): (u32, u32, bool)) -> Result<(), MbcError> {
    if index == NO_BLOCK {
        return Ok(());
    }
    let b = m.blocks[index as usize];
    if back_edge && b.fuel < MIN_BACK_EDGE_FUEL {
        return Err(MbcError::BackEdgeFuel { pc: b.start, fuel: b.fuel });
    }
    if b.fuel != computed {
        return Err(MbcError::BlockFuel { pc: b.start, declared: b.fuel, computed });
    }
    Ok(())
}

/// §16.3 rule 7.
pub const MIN_BACK_EDGE_FUEL: u32 = 2;

/// Rule 4 (acyclic, depth, register stack) and rule 6 (view purity; draws
/// only under view), over the call graph from the entries.
fn check_graph(m: &Module, scan: &Scan) -> Result<(), MbcError> {
    let n = m.funcs.len();
    const NEW: u8 = 0;
    const OPEN: u8 = 1;
    const DONE: u8 = 2;
    let mut color = vec![NEW; n];
    let mut depth = vec![0u32; n];
    let mut stack = vec![0u32; n];
    let mut work: Vec<(usize, usize)> = Vec::new();
    for root in 0..n {
        if color[root] != NEW {
            continue;
        }
        color[root] = OPEN;
        work.push((root, 0));
        while let Some(top) = work.last_mut() {
            let (f, k) = *top;
            if let Some(&g) = scan.facts[f].callees.get(k) {
                top.1 += 1;
                let g = usize::from(g);
                match color[g] {
                    OPEN => return Err(MbcError::CallCycle { func: f as u16 }),
                    NEW => {
                        color[g] = OPEN;
                        work.push((g, 0));
                    }
                    _ => {}
                }
            } else {
                let callees = &scan.facts[f].callees;
                depth[f] = 1 + callees.iter().map(|&g| depth[usize::from(g)]).max().unwrap_or(0);
                stack[f] = u32::from(m.funcs[f].regs) + callees.iter().map(|&g| stack[usize::from(g)]).max().unwrap_or(0);
                color[f] = DONE;
                work.pop();
            }
        }
    }
    let roots = || m.entries.iter().map(|e| usize::from(e.func));
    let max_depth = roots().map(|f| depth[f]).max().unwrap_or(0);
    let max_stack = roots().map(|f| stack[f]).max().unwrap_or(0);
    if max_depth > u32::from(MAX_DEPTH) || max_depth != u32::from(m.max_depth) {
        return Err(MbcError::Count { which: Count::MaxDepth, value: max_depth });
    }
    if max_stack > u32::from(MAX_STACK) || max_stack != u32::from(m.max_stack) {
        return Err(MbcError::Count { which: Count::MaxStack, value: max_stack });
    }

    let reach = |view: bool| {
        let mut seen = vec![false; n];
        let mut todo: Vec<usize> = m.entries.iter().filter(|e| (e.kind == EntryKind::View) == view).map(|e| usize::from(e.func)).collect();
        while let Some(f) = todo.pop() {
            if !std::mem::replace(&mut seen[f], true) {
                todo.extend(scan.facts[f].callees.iter().map(|&g| usize::from(g)));
            }
        }
        seen
    };
    for (f, seen) in reach(true).into_iter().enumerate() {
        if let (true, Some(pc)) = (seen, scan.facts[f].writes_at) {
            return Err(MbcError::ViewWrites { pc });
        }
    }
    for (f, seen) in reach(false).into_iter().enumerate() {
        if let (true, Some(pc)) = (seen, scan.facts[f].draws_at) {
            return Err(MbcError::DrawOutsideView { pc });
        }
    }
    Ok(())
}
