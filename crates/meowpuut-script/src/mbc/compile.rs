//! Compiler from checked `@meow 8.0` programs ([`Checked`]) to verified `MBC1`
//! bytecode modules (LANGUAGE.md §16.2–§16.3, `docs/mew/MBC1.md`).

use std::collections::{BTreeSet, HashMap};

use super::ext::{ExtTable, FxEntry, SpriteDef, SpriteInk};
use super::format::{
    abc, abx, encode, ext, Block as MbcBlock, Const, Entry, EntryKind, Func, Module, Op, TimerOp,
    COST_TABLE, LANG, MAX_BYTES, MAX_CONST_BYTES, MAX_DEPTH, MAX_ENTRIES, MAX_FUNCS, MAX_REGS,
    MAX_SAVE_SLOTS, MAX_STACK, MAX_STATE_SLOTS, EMIT_ARGS, PARTICLE_ARGS, PATH_DRAW_BEGIN_GRAD,
    PATH_DRAW_BEGIN_SOLID, PATH_DRAW_CLOSE, PATH_DRAW_CUBIC, PATH_DRAW_END, PATH_DRAW_LINE,
    PATH_DRAW_MOVE, PATH_DRAW_QUAD, STEP_ARGS,
};
use crate::drawlist::{ShapeKind, OP_PARTICLES};
use super::host_abi::{self, draw_total_arity};
use super::save_msb1::{cart_content_hash, SaveCellKind, SaveMeta};
use super::verify::{verify, Policy};
use super::MbcError;
use crate::ast::{
    AssignOp, BinOp, Block, Call, Expr, ExprId, ExprKind, ForIter, Handler, Ident, IfStmt, ItemKind,
    LoopId, NameRef, Place, PlaceStep, Stmt, StmtKind, UnOp, VecDim, ViewDecl,
};
use crate::check::sig::enums::{
    ALIGN, APPEARANCE, BASELINE, BLEND_MODE, CAT, CLOCK_FORMAT, EASE, HAPTIC, HAPTIC_SEG_KIND, ICON,
    IMAGE_FIT, IMAGE_SAMPLING, LOCALE, NOTE_SCALE, NOTE_VOICE, OVERFLOW, PAD_PAYLOAD, PARTICLE_SHAPE, PATH_CAP,
    PATH_FILL, PATH_JOIN, POSE, SESSION_KIND, SOUND, TEXT_BOX_ALIGN, TOUCH_PHASE, TOUCH_SWIPE, VALIGN, WEIGHT,
    ZJ_FACE, ZJ_POOL, ZJ_POSE, ZJ_STAMP,
};
use crate::check::sig::host::{Act, HostFn, Ns};
use crate::check::sig::stdlib::{Op as StdOp, StdFn};
use crate::check::{Checked, Global, ListMethod, Res, ShaderPoint};
use crate::diag::{Diagnostic, Sink};
use crate::fold::{self, math, ParamOverrides, Value};
use crate::host::kit::KIT_FONTS;
use crate::host::{Cap, CartDomain, EventPayload, Exec, HostId, ViewRule};
use crate::ty::Type;

/// Why a checked program could not be compiled to `MBC1`.
#[derive(Clone, Debug, PartialEq)]
pub enum CompileError {
    /// `checked.host` differs from `policy.host`.
    HostMismatch { checked: HostId, policy: HostId },
    /// The host does not execute VM bytecode (`keyboard.theme`, `kit`).
    UnsupportedExec { host: HostId },
    /// The host policy omits a capability the checked program requires.
    CapNotGranted { cap: Cap },
    /// Bake-time constant folding (`params` / top-level `let`s) failed.
    Fold(Diagnostic),
    /// A function requires more than [`MAX_REGS`] scalar registers.
    RegisterOverflow { func: String, needed: u32 },
    /// Call graph exceeds [`MAX_DEPTH`] frames or [`MAX_STACK`] register slots.
    StackOverflow { max_stack: u32, max_depth: u32 },
    /// Constant pool exceeds `u16::MAX` entries or [`MAX_CONST_BYTES`] bytes.
    ConstPoolOverflow,
    /// Encoded `MBC1` module exceeds [`MAX_BYTES`] or table count limits.
    ModuleTooLarge { bytes: usize },
    /// A `draw.*` call with no `MBC1` opcode (not in `check::sig::host::VM_DRAW`):
    /// Core's view evaluator draws it, the VM cannot.
    UnsupportedDraw { name: &'static str, span: crate::span::Span },
    /// Internal compiler invariant check (`mbc::verify`) failed.
    Verify(MbcError),
}

impl CompileError {
    /// The user-facing diagnostic. `HostMismatch` and `Verify` mean the caller
    /// or the compiler broke an invariant, so they panic instead.
    pub fn into_diagnostic(self) -> Diagnostic {
        use crate::diag::Code;
        use crate::span::Span;
        let (code, message) = match self {
            CompileError::Fold(d) => return d,
            CompileError::UnsupportedExec { host } => {
                (Code::ETir001, format!("host `{}` does not run bytecode", host.id()))
            }
            CompileError::CapNotGranted { cap } => {
                (Code::ECap001, format!("the host policy does not grant `{}`", cap.name()))
            }
            CompileError::RegisterOverflow { func, needed } => {
                (Code::EBud005, format!("function `{func}` needs {needed} registers; the limit is {MAX_REGS}"))
            }
            CompileError::StackOverflow { max_stack, max_depth } => (
                Code::EBud005,
                format!("call graph needs {max_stack} register slots and {max_depth} frames; the limits are {MAX_STACK} and {MAX_DEPTH}"),
            ),
            CompileError::ConstPoolOverflow => (Code::EBud005, String::from("the constant pool is over its limit")),
            CompileError::ModuleTooLarge { bytes } => (Code::EBud005, format!("the bytecode is {bytes} bytes; the limit is {MAX_BYTES}")),
            CompileError::UnsupportedDraw { name, span } => {
                return Diagnostic::new(
                    Code::ECap001,
                    span,
                    format!("`draw.{name}` is not in the live VM (`MBC1`) yet"),
                )
                .fix("build it from `draw.poly`, `draw.line`, `draw.arc`, shapes, `draw.sprite` or `draw.text`.");
            }
            CompileError::HostMismatch { checked, policy } => {
                panic!("mbc::compile: checked for {} but policy is {}", checked.id(), policy.id())
            }
            CompileError::Verify(e) => panic!("mbc::compile emitted MBC1 that fails verify: {}", e.code()),
        };
        Diagnostic::new(code, Span::at(0), message)
    }
}

/// Compiles a checked `@meow 8.0` program with default parameter values into a
/// verified `MBC1` binary.
pub fn compile(checked: &Checked<'_>, policy: &Policy) -> Result<Vec<u8>, CompileError> {
    compile_with_params(checked, policy, &ParamOverrides::default())
}

/// Compiles a checked `@meow 8.0` program with explicit `params` overrides into
/// a verified `MBC1` binary.
pub fn compile_with_params(
    checked: &Checked<'_>,
    policy: &Policy,
    params: &ParamOverrides,
) -> Result<Vec<u8>, CompileError> {
    // Same clamp as `verify`: code generation (e.g. `kit` vs `device` fallbacks)
    // must only target capabilities the verifier will grant.
    let policy = &policy.effective();
    if checked.host != policy.host {
        return Err(CompileError::HostMismatch { checked: checked.host, policy: policy.host });
    }
    if !matches!(checked.profile.exec, Exec::Live | Exec::BakeViews) {
        return Err(CompileError::UnsupportedExec { host: checked.host });
    }
    for cap in checked.caps.iter() {
        if !policy.granted.contains(cap) {
            return Err(CompileError::CapNotGranted { cap });
        }
    }
    if checked.state_slots - checked.pool_slots > u32::from(MAX_STATE_SLOTS) || checked.save_slots > u32::from(MAX_SAVE_SLOTS) {
        return Err(CompileError::ModuleTooLarge { bytes: checked.state_slots as usize });
    }

    let mut sink = Sink::new();
    let Some((folded, save_defaults)) = fold::constants_with_save_defaults(checked, params, &mut sink) else {
        let (diags, _) = sink.finish();
        let diag = diags.into_iter().next().expect("fold failure emits a diagnostic");
        return Err(CompileError::Fold(diag));
    };
    let Some((haptic_patterns, haptic_pattern_map)) =
        crate::check::haptic::resolve_haptic_patterns(checked, params, &mut sink)
    else {
        let (diags, _) = sink.finish();
        let diag = diags.into_iter().next().expect("haptic pattern resolution emits a diagnostic");
        return Err(CompileError::Fold(diag));
    };

    // CANVAS-LIMITS G-3: on the hosts with wide sprites, no sprite may hold a QR finder.
    if crate::limits::sprite_caps(checked.host).fixed_colors {
        let kit = crate::mbc::vm::VmEnv::default().kit_colors;
        for decl in &checked.globals.sprites {
            if crate::qr::sprite_has_finder(&sprite_def(decl), &kit) {
                return Err(CompileError::Fold(
                    Diagnostic::new(crate::Code::ESaf004, decl.size.span, format!("sprite `{}` holds a QR finder pattern", decl.name.name))
                        .fix("break up the nested squares (dark, light, a 3-wide dark core, light, dark)."),
                ));
            }
        }
    }

    // One `fx_table` for both rows: haptic patterns first, then the synth patches (≤ 64 together).
    let fx_table = haptic_patterns.into_iter().map(FxEntry::Haptic).collect();
    let (fx_table, synth_fx_indices) = fold_synth_fx_table(checked, params, fx_table)?;

    let mut mcx =
        ModuleCtx::new(checked, policy, folded, save_defaults, fx_table, haptic_pattern_map, synth_fx_indices);
    mcx.build()
}

/// The `ext_table` record of a checked `sprite` item: palette entries are `kit.<colour>`,
/// colour literals or `zj.<colour>` (`E-SPR-002`) and rows are complete (`E-SPR-001`).
fn sprite_def(s: &crate::ast::SpriteDecl) -> SpriteDef {
    let palette = s
        .palette
        .iter()
        .map(|e| match &e.kind {
            ExprKind::Field { base, name } if matches!(base.kind, ExprKind::Name(NameRef::Kit(_))) => {
                crate::host::KIT_TOKENS
                    .iter()
                    .position(|t| t.name == name.name)
                    .map(|i| SpriteInk::Kit(i as u8))
                    .expect("checker validated sprite palette kit tokens")
            }
            ExprKind::Field { name, .. } => {
                SpriteInk::Fixed(crate::zj::colour(&name.name).expect("checker validated sprite palette zj colours"))
            }
            ExprKind::Color(rgba) => SpriteInk::Fixed(rgba.0),
            _ => panic!("compiler bug: sprite palette entry is not a colour"),
        })
        .collect();
    let size = s.size.node;
    SpriteDef { w: size.w as u8, h: size.h as u8, palette, pixels: s.rows.iter().flat_map(|r| r.cells.iter().copied()).collect() }
}

/// Folds every `sfx.synth` call's patch expression under `params`, validates
/// ranges (`E-TYP-005`), and deduplicates the patches onto `fx_table` (≤ 64 entries in all).
fn fold_synth_fx_table(
    checked: &Checked<'_>,
    params: &ParamOverrides,
    mut fx_table: Vec<FxEntry>,
) -> Result<(Vec<FxEntry>, HashMap<ExprId, u16>), CompileError> {
    let calls = crate::check::synth::collect_calls(checked.file, &checked.res);
    if calls.is_empty() {
        return Ok((fx_table, HashMap::new()));
    }
    let mut machine = fold::Machine::new(checked, fold::Budget::COMPILE, fold::Site::Let);
    fold::init_constants(&mut machine, params)
        .map_err(|stop| CompileError::Fold(machine.report(stop)))?;
    let mut dedup: HashMap<crate::mbc::fx::SynthKey, u16> = HashMap::new();
    let mut call_map = HashMap::with_capacity(calls.len());
    for sc in calls {
        let val = machine
            .expr(sc.patch_expr)
            .map_err(|stop| CompileError::Fold(machine.report(stop)))?;
        let patch = crate::check::synth::value_to_synth_patch(&val, sc.patch_expr.span)
            .map_err(CompileError::Fold)?;
        let key = patch.canonical_key();
        let idx = if let Some(&existing) = dedup.get(&key) {
            existing
        } else {
            if fx_table.len() >= crate::limits::FX_TABLE_MAX {
                return Err(CompileError::Fold(Diagnostic::new(
                    crate::diag::Code::ELim004,
                    sc.patch_expr.span,
                    format!(
                        "more than {} entries in `fx_table` (`sfx.synth` / `haptic.pattern`)",
                        crate::limits::FX_TABLE_MAX
                    ),
                )));
            }
            let idx = fx_table.len() as u16;
            fx_table.push(FxEntry::Synth(patch));
            dedup.insert(key, idx);
            idx
        };
        call_map.insert(sc.call_id, idx);
    }
    Ok((fx_table, call_map))
}

/// Canonical host enum slices in signature table order (`0..len`).
const HOST_ENUM_TABLES: &[&[&str]] = &[
    CAT,
    POSE,
    ICON,
    SOUND,
    HAPTIC,
    HAPTIC_SEG_KIND,
    ALIGN,
    BASELINE,
    WEIGHT,
    CLOCK_FORMAT,
    NOTE_SCALE,
    NOTE_VOICE,
    EASE,
    APPEARANCE,
    LOCALE,
    SESSION_KIND,
    TOUCH_PHASE,
    PATH_FILL,
    PATH_CAP,
    PATH_JOIN,
    TEXT_BOX_ALIGN,
    VALIGN,
    OVERFLOW,
    TOUCH_SWIPE,
    &KIT_FONTS,
    // G-06: draw.blend(mode) ordinals 0..=15.
    BLEND_MODE,
    // G-07: draw.particles shape ordinals.
    PARTICLE_SHAPE,
];

struct ModuleCtx<'c, 'a> {
    ch: &'c Checked<'a>,
    policy: &'c Policy,
    consts: Vec<Const>,
    const_bytes: usize,
    num_map: HashMap<u64, u16>,
    str_map: HashMap<String, u16>,
    params: Vec<Value>,
    lets: Vec<Value>,
    save_defaults: Vec<Value>,
    state_offsets: Vec<u32>,
    save_offsets: Vec<u32>,
    /// AST `fn` index -> `MBC1` function index (`0..user_fn_count`).
    func_map: HashMap<usize, u16>,
    ordered_user_fns: Vec<usize>,
    /// Distinct `draw.shade` target AST `fn` indices (`0..=2`).
    shade_targets: Vec<usize>,
    /// `ext_table.fx_table` entries (G-15 haptic patterns, then G-16 synth patches).
    fx_table: Vec<FxEntry>,
    /// `haptic.pattern` call `ExprId` -> `fx_table` index (`0..64`).
    haptic_pattern_map: HashMap<ExprId, u8>,
    /// `sfx.synth` call `ExprId` -> `fx_table` index (`0..64`).
    synth_fx_indices: HashMap<ExprId, u16>,
}

impl<'c, 'a> ModuleCtx<'c, 'a> {
    fn new(
        ch: &'c Checked<'a>,
        policy: &'c Policy,
        folded: fold::Folded,
        save_defaults: Vec<Value>,
        fx_table: Vec<FxEntry>,
        haptic_pattern_map: HashMap<ExprId, u8>,
        synth_fx_indices: HashMap<ExprId, u16>,
    ) -> Self {
        let mut state_offsets = Vec::with_capacity(ch.globals.state.len());
        let mut off = 0u32;
        for (_, ty) in &ch.globals.state {
            state_offsets.push(off);
            off += ty.slots();
        }
        let mut save_offsets = Vec::with_capacity(ch.globals.save.len());
        let mut soff = 0u32;
        for (_, ty) in &ch.globals.save {
            save_offsets.push(soff);
            soff += ty.slots();
        }

        let mut shade_targets = Vec::new();
        for entry in &ch.shaders {
            if entry.point == ShaderPoint::Shade && !shade_targets.contains(&entry.function) {
                shade_targets.push(entry.function);
            }
        }

        let reachable = reachable_user_fns(ch);
        let mut func_map = HashMap::new();
        let mut ordered_user_fns = Vec::new();
        for &fn_idx in &ch.fn_order {
            if reachable.contains(&fn_idx) {
                let mbc_id = ordered_user_fns.len() as u16;
                func_map.insert(fn_idx, mbc_id);
                ordered_user_fns.push(fn_idx);
            }
        }

        ModuleCtx {
            ch,
            policy,
            consts: Vec::new(),
            const_bytes: 0,
            num_map: HashMap::new(),
            str_map: HashMap::new(),
            params: folded.params.into_iter().map(|(_, v)| v).collect(),
            lets: folded.lets.into_iter().map(|(_, v)| v).collect(),
            save_defaults,
            state_offsets,
            save_offsets,
            func_map,
            ordered_user_fns,
            shade_targets,
            fx_table,
            haptic_pattern_map,
            synth_fx_indices,
        }
    }

    fn intern_num(&mut self, raw: f64) -> Result<u16, CompileError> {
        let v = math::total(raw);
        let key = if v == 0.0 { 0.0f64.to_bits() } else { v.to_bits() };
        if let Some(&idx) = self.num_map.get(&key) {
            return Ok(idx);
        }
        let next_bytes = self.const_bytes + 9;
        if self.consts.len() >= usize::from(u16::MAX) || next_bytes > MAX_CONST_BYTES {
            return Err(CompileError::ConstPoolOverflow);
        }
        let idx = self.consts.len() as u16;
        self.consts.push(Const::Num(f64::from_bits(key)));
        self.const_bytes = next_bytes;
        self.num_map.insert(key, idx);
        Ok(idx)
    }

    fn intern_str(&mut self, s: &str) -> Result<u16, CompileError> {
        if let Some(&idx) = self.str_map.get(s) {
            return Ok(idx);
        }
        if s.len() > usize::from(u16::MAX) {
            return Err(CompileError::ConstPoolOverflow);
        }
        let next_bytes = self.const_bytes + 3 + s.len();
        if self.consts.len() >= usize::from(u16::MAX) || next_bytes > MAX_CONST_BYTES {
            return Err(CompileError::ConstPoolOverflow);
        }
        let idx = self.consts.len() as u16;
        self.consts.push(Const::Str(s.to_owned()));
        self.const_bytes = next_bytes;
        self.str_map.insert(s.to_owned(), idx);
        Ok(idx)
    }

    /// Canonical `i16` ordinal of `member` within an enum type `ty`.
    /// Uses the 0-based index in `cart.states` or the first matching host enum
    /// slice so subsets share identical ordinals with host calls/draws; pure
    /// user enums use `1 + sorted_index` (leaving `0` for uninitialized `""`).
    fn enum_ord(&self, ty: &Type, member: &str) -> i16 {
        let Type::Enum(members) = ty else {
            panic!("compiler bug: enum_ord called on non-enum {ty:?}");
        };
        if !self.ch.cart.states.is_empty()
            && members.iter().all(|m| self.ch.cart.states.iter().any(|s| s == m))
        {
            if let Some(pos) = self.ch.cart.states.iter().position(|s| s == member) {
                return pos as i16;
            }
        }
        for table in HOST_ENUM_TABLES {
            if members.iter().all(|m| table.contains(&m.as_str())) {
                if let Some(pos) = table.iter().position(|&w| w == member) {
                    return pos as i16;
                }
            }
        }
        let pos = members
            .iter()
            .position(|m| m == member)
            .expect("compiler bug: enum member missing from its own Type::Enum");
        (pos as i16) + 1
    }

    fn flatten_save_field(
        &self,
        v: &Value,
        ty: &Type,
        defaults: &mut Vec<f64>,
        kinds: &mut Vec<SaveCellKind>,
    ) {
        match (v, ty) {
            (Value::Num(n), Type::Num) => {
                defaults.push(math::total(*n));
                kinds.push(SaveCellKind::Num);
            }
            (Value::Bool(b), Type::Bool) => {
                defaults.push(if *b { 1.0 } else { 0.0 });
                kinds.push(SaveCellKind::Bool);
            }
            (Value::Color(c), Type::Color) => {
                for ch in c {
                    defaults.push(math::total(*ch).clamp(0.0, 1.0));
                    kinds.push(SaveCellKind::Color);
                }
            }
            (Value::Vec(parts), Type::Vec(_)) => {
                for p in parts {
                    defaults.push(math::total(*p));
                    kinds.push(SaveCellKind::Num);
                }
            }
            (Value::Str(s), Type::Enum(members)) => {
                defaults.push(f64::from(self.enum_ord(ty, s)));
                let ords: Vec<u8> = members.iter().map(|m| self.enum_ord(ty, m) as u8).collect();
                kinds.push(SaveCellKind::from_ordinals(ords));
            }
            (Value::Array(items), Type::Array(elem, _)) => {
                for item in items {
                    self.flatten_save_field(item, elem, defaults, kinds);
                }
            }
            (Value::Record(fields), Type::Record(rec)) => {
                for (fname, fty) in &rec.fields {
                    let (_, fv) = fields
                        .iter()
                        .find(|(n, _)| n == fname)
                        .expect("compiler bug: save record default missing field");
                    self.flatten_save_field(fv, fty, defaults, kinds);
                }
            }
            _ => panic!("compiler bug: save default {v:?} does not match type {ty:?}"),
        }
    }

    fn build_save_meta(&self) -> Option<SaveMeta> {
        if self.ch.globals.save.is_empty() {
            return None;
        }
        let mut defaults = Vec::with_capacity(self.ch.save_slots as usize);
        let mut cell_kinds = Vec::with_capacity(self.ch.save_slots as usize);
        for ((_, ty), val) in self.ch.globals.save.iter().zip(&self.save_defaults) {
            self.flatten_save_field(val, ty, &mut defaults, &mut cell_kinds);
        }
        let canonical = crate::fmt::print(
            self.ch.file,
            self.ch.source,
            &crate::fmt::FmtOptions { needs: Some(self.ch.needs()) },
        );
        Some(SaveMeta {
            save_fields: self.ch.globals.save.len() as u16,
            schema_hash: self.ch.save_schema_hash(),
            cart_hash: cart_content_hash(&canonical),
            defaults,
            cell_kinds,
        })
    }

    fn enum_same_repr(&self, from: &Type, to: &Type) -> bool {
        let (Type::Enum(a), Type::Enum(_)) = (from, to) else {
            return false;
        };
        a.iter().all(|m| self.enum_ord(from, m) == self.enum_ord(to, m))
    }
}

fn reachable_user_fns(ch: &Checked<'_>) -> BTreeSet<usize> {
    let mut seeds = Vec::new();
    let mut collect_call = |c: &Call| {
        if let Some(Res::User(i)) = ch.res(c.id) {
            seeds.push(i);
        }
    };
    for item in &ch.file.items {
        match &item.kind {
            ItemKind::State(fields) => {
                for f in fields {
                    if let Some(init) = &f.init {
                        visit_expr_calls(init, &mut collect_call);
                    }
                }
            }
            ItemKind::Handler(h) => visit_block_calls(&h.body, &mut collect_call),
            ItemKind::View(v) => visit_block_calls(&v.body, &mut collect_call),
            _ => {}
        }
    }
    let mut seen = BTreeSet::new();
    while let Some(f) = seeds.pop() {
        if seen.insert(f) {
            if let Some(info) = ch.fns.get(f) {
                seeds.extend(info.callees.iter().copied());
            }
        }
    }
    seen
}

fn visit_block_calls(b: &Block, f: &mut impl FnMut(&Call)) {
    for s in &b.stmts {
        match &s.kind {
            StmtKind::Let(bind) | StmtKind::Var(bind) => visit_expr_calls(&bind.init, f),
            StmtKind::Assign { place, value, .. } => {
                for step in &place.path {
                    if let PlaceStep::Index(ix) = step {
                        visit_expr_calls(ix, f);
                    }
                }
                visit_expr_calls(value, f);
            }
            StmtKind::If(IfStmt { first, else_ifs, else_body }) => {
                for arm in std::iter::once(first).chain(else_ifs) {
                    visit_expr_calls(&arm.cond, f);
                    visit_block_calls(&arm.body, f);
                }
                if let Some(eb) = else_body {
                    visit_block_calls(eb, f);
                }
            }
            StmtKind::For { iter, body, .. } => {
                match iter {
                    ForIter::Range { lo, hi } => {
                        visit_expr_calls(lo, f);
                        visit_expr_calls(hi, f);
                    }
                    ForIter::Each(e) => visit_expr_calls(e, f),
                }
                visit_block_calls(body, f);
            }
            StmtKind::While { cond, body } => {
                visit_expr_calls(cond, f);
                visit_block_calls(body, f);
            }
            StmtKind::Return(Some(e)) => visit_expr_calls(e, f),
            StmtKind::Call(c) => {
                f(c);
                visit_expr_calls(&c.callee, f);
                c.args.iter().for_each(|a| visit_expr_calls(a, f));
            }
            StmtKind::DrawPath { call, body } => {
                f(call);
                visit_expr_calls(&call.callee, f);
                call.args.iter().for_each(|a| visit_expr_calls(a, f));
                visit_block_calls(body, f);
            }
            StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue => {}
        }
    }
}

fn visit_expr_calls(e: &Expr, f: &mut impl FnMut(&Call)) {
    match &e.kind {
        ExprKind::Call(c) => {
            f(c);
            visit_expr_calls(&c.callee, f);
            c.args.iter().for_each(|a| visit_expr_calls(a, f));
        }
        ExprKind::VecCtor { args, .. } | ExprKind::Array(args) => args.iter().for_each(|a| visit_expr_calls(a, f)),
        ExprKind::Record(fields) => fields.iter().for_each(|(_, v)| visit_expr_calls(v, f)),
        ExprKind::Unary { expr, .. } => visit_expr_calls(expr, f),
        ExprKind::Binary { lhs, rhs, .. } => {
            visit_expr_calls(lhs, f);
            visit_expr_calls(rhs, f);
        }
        ExprKind::Ternary { cond, then, otherwise } => {
            visit_expr_calls(cond, f);
            visit_expr_calls(then, f);
            visit_expr_calls(otherwise, f);
        }
        ExprKind::Field { base, .. } => visit_expr_calls(base, f),
        ExprKind::Index { base, index } => {
            visit_expr_calls(base, f);
            visit_expr_calls(index, f);
        }
        ExprKind::Num(_) | ExprKind::Color(_) | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Name(_) => {}
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct LabelId(usize);

#[derive(Clone, Copy, Debug)]
enum IrInsn {
    Word(u32),
    WordExt(u32, u32),
    Jmp(LabelId),
    Jt(u8, LabelId),
    Jf(u8, LabelId),
    Loop(u8, LabelId),
    JmpBack(LabelId),
}

impl IrInsn {
    fn word_len(self) -> u32 {
        match self {
            IrInsn::WordExt(..) => 2,
            _ => 1,
        }
    }
}

struct RegAlloc {
    name: String,
    top: u16,
    high_water: u16,
}

impl RegAlloc {
    fn new(name: impl Into<String>, initial: u16) -> Self {
        RegAlloc { name: name.into(), top: initial, high_water: initial }
    }

    fn mark(&self) -> u16 {
        self.top
    }

    fn alloc(&mut self, slots: u32) -> Result<u8, CompileError> {
        let base = self.top;
        let next = u32::from(base).saturating_add(slots);
        if next > u32::from(MAX_REGS) {
            return Err(CompileError::RegisterOverflow { func: self.name.clone(), needed: next });
        }
        self.top = next as u16;
        if self.top > self.high_water {
            self.high_water = self.top;
        }
        Ok(base as u8)
    }

    fn free_to(&mut self, mark: u16) {
        debug_assert!(mark <= self.top);
        self.top = mark;
    }
}

/// Where a resolved place or `for` alias lives.
#[derive(Clone, Debug)]
enum StorageRoot {
    /// Registers `r[base .. base + span_len)`.
    Reg { base: u16, span_len: u16 },
    /// Global `state[base .. base + span_len)`.
    State { base: u16, span_len: u16 },
    /// Persistent `save[base .. base + span_len)`.
    Save { base: u16, span_len: u16 },
}

/// Resolved place for reading or writing (`static_off` + optional dynamic reg
/// offset + optional runtime `in_bounds` boolean guard reg).
#[derive(Clone, Debug)]
struct PlaceLoc {
    root: StorageRoot,
    static_off: u16,
    dyn_off: Option<u8>,
    in_bounds: Option<u8>,
    ty: Type,
}

#[derive(Clone, Debug)]
enum LocalSlot {
    Regs { base: u8, ty: Type },
    Alias { loc: PlaceLoc },
}

#[derive(Clone, Debug)]
struct LocalVar {
    name: String,
    slot: LocalSlot,
}

#[derive(Clone, Debug)]
struct ListLoopInfo {
    state_list_key: Option<String>,
    var_name: String,
    list_base: u16,
    elem_slots: u16,
    cap: u16,
    init_len_reg: u8,
    idx_reg: u8,
    /// `Some((marks_base, mark_words))` when `remove(var)` occurs in the body.
    marks: Option<(u8, u8)>,
}

#[derive(Clone, Debug)]
struct LoopCtx {
    break_label: LabelId,
    continue_label: LabelId,
    list_info: Option<ListLoopInfo>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FlowEnd {
    Fallthrough,
    Diverged,
}

struct FnBuilder<'m, 'c, 'a> {
    mcx: &'m mut ModuleCtx<'c, 'a>,
    regs: RegAlloc,
    params: u8,
    rets: u8,
    ret_ty: Type,
    ir: Vec<IrInsn>,
    label_pos: Vec<Option<usize>>,
    label_uses: Vec<u32>,
    locals: Vec<LocalVar>,
    loops: Vec<LoopCtx>,
    /// `Some(loop_depth)` while compiling inside a `draw.path(...) { }` block (G-08).
    path_loop_mark: Option<usize>,
}

impl<'m, 'c, 'a> FnBuilder<'m, 'c, 'a> {
    fn new(
        mcx: &'m mut ModuleCtx<'c, 'a>,
        name: impl Into<String>,
        params: u8,
        rets: u8,
        ret_ty: Type,
    ) -> Self {
        let init_regs = u16::from(params).max(u16::from(rets));
        FnBuilder {
            mcx,
            regs: RegAlloc::new(name, init_regs),
            params,
            rets,
            ret_ty,
            ir: Vec::new(),
            label_pos: Vec::new(),
            label_uses: Vec::new(),
            locals: Vec::new(),
            loops: Vec::new(),
            path_loop_mark: None,
        }
    }

    fn new_label(&mut self) -> LabelId {
        let id = self.label_pos.len();
        self.label_pos.push(None);
        self.label_uses.push(0);
        LabelId(id)
    }

    fn mark_label(&mut self, label: LabelId) {
        debug_assert!(self.label_pos[label.0].is_none(), "label bound twice");
        self.label_pos[label.0] = Some(self.ir.len());
    }

    fn emit_abc(&mut self, op: Op, a: u8, b: u8, c: u8) {
        self.ir.push(IrInsn::Word(abc(op, a, b, c)));
    }

    fn emit_abx(&mut self, op: Op, a: u8, bx: u16) {
        self.ir.push(IrInsn::Word(abx(op, a, bx)));
    }

    fn emit_ext(&mut self, w0: u32, w1: u32) {
        self.ir.push(IrInsn::WordExt(w0, w1));
    }

    fn emit_jmp(&mut self, target: LabelId) {
        self.label_uses[target.0] += 1;
        self.ir.push(IrInsn::Jmp(target));
    }

    fn emit_jt(&mut self, cond: u8, target: LabelId) {
        self.label_uses[target.0] += 1;
        self.ir.push(IrInsn::Jt(cond, target));
    }

    fn emit_jf(&mut self, cond: u8, target: LabelId) {
        self.label_uses[target.0] += 1;
        self.ir.push(IrInsn::Jf(cond, target));
    }

    fn emit_loop(&mut self, cnt: u8, target: LabelId) {
        self.label_uses[target.0] += 1;
        self.ir.push(IrInsn::Loop(cnt, target));
    }

    fn emit_jmp_back(&mut self, target: LabelId) {
        self.label_uses[target.0] += 1;
        self.ir.push(IrInsn::JmpBack(target));
    }

    fn emit_mov(&mut self, dst: u8, src: u8) {
        if dst != src {
            self.emit_abc(Op::Mov, dst, src, 0);
        }
    }

    fn emit_copy(&mut self, dst: u8, src: u8, slots: u32) {
        if dst == src || slots == 0 {
            return;
        }
        if dst < src {
            for i in 0..slots as u8 {
                self.emit_mov(dst + i, src + i);
            }
        } else {
            for i in (0..slots as u8).rev() {
                self.emit_mov(dst + i, src + i);
            }
        }
    }

    fn load_int(&mut self, dst: u8, v: i16) {
        self.emit_abx(Op::LoadI, dst, v as u16);
    }

    fn load_bool(&mut self, dst: u8, b: bool) {
        self.load_int(dst, i16::from(b));
    }

    /// A colour constant `0xRRGGBBAA` into four registers (straight alpha, `0..=1`).
    fn load_color(&mut self, dst: u8, rgba: u32) -> Result<(), CompileError> {
        for (i, shift) in [24u32, 16, 8, 0].into_iter().enumerate() {
            self.load_num(dst + i as u8, f64::from((rgba >> shift) & 0xff) / 255.0)?;
        }
        Ok(())
    }

    fn load_num(&mut self, dst: u8, raw: f64) -> Result<(), CompileError> {
        let v = math::total(raw);
        if v.fract() == 0.0 && v >= f64::from(i16::MIN) && v <= f64::from(i16::MAX) {
            let iv = v as i16;
            if f64::from(iv) == v {
                self.load_int(dst, iv);
                return Ok(());
            }
        }
        let idx = self.mcx.intern_num(v)?;
        self.emit_abx(Op::LoadK, dst, idx);
        Ok(())
    }

    fn load_str(&mut self, dst: u8, s: &str) -> Result<(), CompileError> {
        let idx = self.mcx.intern_str(s)?;
        self.emit_abx(Op::LoadS, dst, idx);
        Ok(())
    }

    fn emit_zero_ty(&mut self, dst: u8, ty: &Type) -> Result<(), CompileError> {
        match ty {
            Type::Str | Type::Text => {
                self.load_str(dst, "")?;
                for i in 1..ty.slots() as u8 {
                    self.load_int(dst + i, 0);
                }
            }
            Type::Array(elem, n) => {
                let s = elem.slots() as u8;
                for k in 0..*n as u8 {
                    self.emit_zero_ty(dst + k * s, elem)?;
                }
            }
            Type::Record(rec) => {
                let mut off = 0u8;
                for (_, fty) in &rec.fields {
                    self.emit_zero_ty(dst + off, fty)?;
                    off += fty.slots() as u8;
                }
            }
            _ => {
                for i in 0..ty.slots() as u8 {
                    self.load_int(dst + i, 0);
                }
            }
        }
        Ok(())
    }

    fn emit_folded_value(&mut self, dst: u8, v: &Value, ty: &Type) -> Result<(), CompileError> {
        match (v, ty) {
            (Value::Num(n), Type::Num) => self.load_num(dst, *n)?,
            (Value::Bool(b), Type::Bool) => self.load_bool(dst, *b),
            (Value::Str(s), Type::Enum(_)) => {
                let ord = if s.is_empty() { 0 } else { self.mcx.enum_ord(ty, s) };
                self.load_int(dst, ord);
            }
            (Value::Str(s), Type::Str) => self.load_str(dst, s)?,
            (Value::Str(s), Type::Text) => {
                self.load_str(dst, s)?;
                for i in 1..5 {
                    self.load_int(dst + i, 0);
                }
            }
            (Value::Text { template, args }, Type::Text) => {
                self.load_str(dst, template)?;
                for i in 0..4 {
                    let arg = args.get(i).copied().unwrap_or(0.0);
                    self.load_num(dst + 1 + i as u8, arg)?;
                }
            }
            (Value::Image(slot), Type::Image) => self.load_int(dst, *slot as i16),
            (Value::Color(c), Type::Color) => {
                for (i, ch) in c.iter().enumerate() {
                    self.load_num(dst + i as u8, *ch)?;
                }
            }
            (Value::Scheme(light, dark), Type::Color) => {
                self.emit_scheme_pair(dst, *light, *dark)?;
            }
            (Value::Vec(parts), Type::Vec(_)) => {
                for (i, p) in parts.iter().enumerate() {
                    self.load_num(dst + i as u8, *p)?;
                }
            }
            (Value::Array(items), Type::Array(elem, _)) => {
                let step = elem.slots() as u8;
                for (i, item) in items.iter().enumerate() {
                    self.emit_folded_value(dst + (i as u8) * step, item, elem)?;
                }
            }
            (Value::Record(fields), Type::Record(rec)) => {
                let mut off = 0u8;
                for (fname, fty) in &rec.fields {
                    let (_, fv) = fields
                        .iter()
                        .find(|(n, _)| n == fname)
                        .expect("compiler bug: record field missing in folded value");
                    self.emit_folded_value(dst + off, fv, fty)?;
                    off += fty.slots() as u8;
                }
            }
            _ => panic!("compiler bug: folded value {v:?} does not match type {ty:?}"),
        }
        Ok(())
    }

    fn emit_scheme_pair(&mut self, dst: u8, light: [f64; 4], dark: [f64; 4]) -> Result<(), CompileError> {
        let mark = self.regs.mark();
        let cond = self.regs.alloc(1)?;
        self.emit_is_dark(cond)?;
        let else_lbl = self.new_label();
        let end_lbl = self.new_label();
        self.emit_jf(cond, else_lbl);
        for (i, c) in dark.iter().enumerate() {
            self.load_num(dst + i as u8, *c)?;
        }
        self.emit_jmp(end_lbl);
        self.mark_label(else_lbl);
        for (i, c) in light.iter().enumerate() {
            self.load_num(dst + i as u8, *c)?;
        }
        self.mark_label(end_lbl);
        self.regs.free_to(mark);
        Ok(())
    }

    fn emit_is_dark(&mut self, dst: u8) -> Result<(), CompileError> {
        if self.mcx.policy.granted.contains(Cap::Kit) {
            let kit_dark = host_abi::lookup_kit("dark").expect("kit.dark exists");
            self.emit_ext(
                abc(Op::Host, dst, kit_dark.cap as u8, 0),
                ext(kit_dark.fn_id, u16::from(kit_dark.rets)),
            );
        } else if self.mcx.policy.granted.contains(Cap::Device) {
            let dev_scheme = host_abi::lookup_snap(Ns::Device, "scheme").expect("device.scheme exists");
            let mark = self.regs.mark();
            let one = self.regs.alloc(1)?;
            self.emit_ext(
                abc(Op::Host, dst, dev_scheme.cap as u8, 0),
                ext(dev_scheme.fn_id, 1),
            );
            self.load_int(one, 1);
            self.emit_abc(Op::Eq, dst, dst, one);
            self.regs.free_to(mark);
        } else {
            self.load_int(dst, 0);
        }
        Ok(())
    }
}

impl<'m, 'c, 'a> FnBuilder<'m, 'c, 'a> {
    /// Copies and coerces `src` (`from_ty`) into `dst` (`to_ty`) across all
    /// structural assignability rules (`Record` field order, `Enum` subsets,
    /// `Enum -> Str`, nested `Array`s).
    fn coerce(&mut self, dst: u8, to_ty: &Type, src: u8, from_ty: &Type) -> Result<(), CompileError> {
        let slots = to_ty.slots();
        if slots == 0 {
            return Ok(());
        }
        if from_ty == to_ty {
            self.emit_copy(dst, src, slots);
            return Ok(());
        }
        if matches!((from_ty, to_ty), (Type::Enum(_), Type::Enum(_))) && self.mcx.enum_same_repr(from_ty, to_ty) {
            self.emit_mov(dst, src);
            return Ok(());
        }

        let mark = self.regs.mark();
        let safe_src = if dst == src || (dst < src + from_ty.slots() as u8 && src < dst + slots as u8) {
            let tmp = self.regs.alloc(from_ty.slots())?;
            self.emit_copy(tmp, src, from_ty.slots());
            tmp
        } else {
            src
        };

        match (from_ty, to_ty) {
            (Type::Enum(members), Type::Enum(_)) => {
                let end_lbl = self.new_label();
                let scratch = self.regs.alloc(2)?;
                let (r_ord, r_cmp) = (scratch, scratch + 1);
                self.load_int(dst, 0);
                for m in members {
                    let next_lbl = self.new_label();
                    self.load_int(r_ord, self.mcx.enum_ord(from_ty, m));
                    self.emit_abc(Op::Eq, r_cmp, safe_src, r_ord);
                    self.emit_jf(r_cmp, next_lbl);
                    self.load_int(dst, self.mcx.enum_ord(to_ty, m));
                    self.emit_jmp(end_lbl);
                    self.mark_label(next_lbl);
                }
                self.mark_label(end_lbl);
            }
            (Type::Enum(members), Type::Str) => {
                let end_lbl = self.new_label();
                let scratch = self.regs.alloc(2)?;
                let (r_ord, r_cmp) = (scratch, scratch + 1);
                self.load_str(dst, "")?;
                for m in members {
                    let next_lbl = self.new_label();
                    self.load_int(r_ord, self.mcx.enum_ord(from_ty, m));
                    self.emit_abc(Op::Eq, r_cmp, safe_src, r_ord);
                    self.emit_jf(r_cmp, next_lbl);
                    self.load_str(dst, m)?;
                    self.emit_jmp(end_lbl);
                    self.mark_label(next_lbl);
                }
                self.mark_label(end_lbl);
            }
            (Type::Array(fe, n), Type::Array(te, _)) => {
                let fs = fe.slots() as u8;
                let ts = te.slots() as u8;
                for k in 0..*n as u8 {
                    self.coerce(dst + k * ts, te, safe_src + k * fs, fe)?;
                }
            }
            (Type::Record(fr), Type::Record(tr)) => {
                let mut dst_off = 0u8;
                for (tname, tty) in &tr.fields {
                    let mut src_off = 0u8;
                    let mut found = None;
                    for (fname, fty) in &fr.fields {
                        if fname == tname {
                            found = Some((src_off, fty));
                            break;
                        }
                        src_off += fty.slots() as u8;
                    }
                    let (src_off, fty) = found.expect("compiler bug: structural record field missing");
                    self.coerce(dst + dst_off, tty, safe_src + src_off, fty)?;
                    dst_off += tty.slots() as u8;
                }
            }
            _ => panic!("compiler bug: unsupported coercion {from_ty:?} -> {to_ty:?}"),
        }
        self.regs.free_to(mark);
        Ok(())
    }

    fn finish_and_assemble(
        mut self,
        start_pc: u32,
        epilogue: LabelId,
    ) -> Result<(Func, Vec<u32>, Vec<MbcBlock>), CompileError> {
        let last_is_ret = self
            .ir
            .last()
            .is_some_and(|i| matches!(i, IrInsn::Word(w) if (*w as u8) == Op::Ret as u8));
        if self.label_uses[epilogue.0] > 0 || !last_is_ret {
            self.mark_label(epilogue);
            self.emit_abc(Op::Ret, 0, self.rets, 0);
        }

        let mut insn_off = Vec::with_capacity(self.ir.len() + 1);
        let mut cur = 0u32;
        for insn in &self.ir {
            insn_off.push(cur);
            cur += insn.word_len();
        }
        insn_off.push(cur);
        let func_len = cur;

        let mut label_word = vec![0u16; self.label_pos.len()];
        for (i, pos) in self.label_pos.iter().enumerate() {
            if let Some(idx) = pos {
                let rel = insn_off[*idx];
                label_word[i] = u16::try_from(rel).map_err(|_| CompileError::ModuleTooLarge { bytes: rel as usize * 4 })?;
            }
        }

        let mut code = Vec::with_capacity(func_len as usize);
        for insn in &self.ir {
            match *insn {
                IrInsn::Word(w) => code.push(w),
                IrInsn::WordExt(w0, w1) => {
                    code.push(w0);
                    code.push(w1);
                }
                IrInsn::Jmp(lbl) => code.push(abx(Op::Jmp, 0, label_word[lbl.0])),
                IrInsn::Jt(r, lbl) => code.push(abx(Op::Jt, r, label_word[lbl.0])),
                IrInsn::Jf(r, lbl) => code.push(abx(Op::Jf, r, label_word[lbl.0])),
                IrInsn::Loop(r, lbl) => code.push(abx(Op::Loop, r, label_word[lbl.0])),
                IrInsn::JmpBack(lbl) => code.push(abx(Op::JmpBack, 0, label_word[lbl.0])),
            }
        }

        let mut is_leader = vec![false; code.len()];
        is_leader[0] = true;
        let mut pc = 0usize;
        while pc < code.len() {
            let w = super::format::Word(code[pc]);
            let op = Op::from_byte(w.op()).expect("compiler emitted valid Op");
            let shape = op.shape();
            let step = 1 + usize::from(shape.has_ext());
            if matches!(op, Op::Jmp | Op::Jt | Op::Jf | Op::Loop | Op::JmpBack) {
                is_leader[usize::from(w.bx())] = true;
            }
            if matches!(op, Op::Jmp | Op::Jt | Op::Jf | Op::Loop | Op::JmpBack | Op::Ret) && pc + step < code.len() {
                is_leader[pc + step] = true;
            }
            pc += step;
        }

        let mut blocks = Vec::new();
        let mut cur_start = 0u32;
        let mut cur_fuel = 0u32;
        let mut pc = 0usize;
        while pc < code.len() {
            if pc > 0 && is_leader[pc] {
                blocks.push(MbcBlock { start: start_pc + cur_start, fuel: cur_fuel });
                cur_start = pc as u32;
                cur_fuel = 0;
            }
            let op = Op::from_byte(code[pc] as u8).expect("compiler emitted valid Op");
            cur_fuel += op.cost();
            pc += 1 + usize::from(op.shape().has_ext());
        }
        blocks.push(MbcBlock { start: start_pc + cur_start, fuel: cur_fuel });

        let func = Func {
            start: start_pc,
            len: func_len,
            regs: self.regs.high_water,
            params: self.params,
            rets: self.rets,
        };
        Ok((func, code, blocks))
    }

    fn find_local(&self, name: &str) -> Option<&LocalVar> {
        self.locals.iter().rev().find(|l| l.name == name)
    }

    fn add_dyn_off(&mut self, prev: Option<u8>, delta: u8) -> Result<u8, CompileError> {
        match prev {
            None => {
                let r = self.regs.alloc(1)?;
                self.emit_mov(r, delta);
                Ok(r)
            }
            Some(existing) => {
                self.emit_abc(Op::Add, existing, existing, delta);
                Ok(existing)
            }
        }
    }

    fn and_bounds(&mut self, prev: Option<u8>, ok_reg: u8) -> Result<u8, CompileError> {
        match prev {
            None => {
                let r = self.regs.alloc(1)?;
                self.emit_mov(r, ok_reg);
                Ok(r)
            }
            Some(existing) => {
                self.emit_abc(Op::And, existing, existing, ok_reg);
                Ok(existing)
            }
        }
    }

    /// Computes `idx = floor(index_expr)` and `ok = (0 <= idx && idx < bound)`,
    /// returning `(idx_reg, ok_reg)` allocated in the current register frame.
    fn eval_bounded_index(&mut self, index_expr: &Expr, bound_reg: u8) -> Result<(u8, u8), CompileError> {
        let r_idx = self.regs.alloc(1)?;
        self.compile_expr_into(index_expr, r_idx)?;
        self.emit_abc(Op::Math, r_idx, r_idx, 1); // 1 = floor

        let r_ok = self.regs.alloc(1)?;
        let mark = self.regs.mark();
        let r_zero = self.regs.alloc(1)?;
        let r_lt = self.regs.alloc(1)?;
        self.load_int(r_zero, 0);
        self.emit_abc(Op::Le, r_ok, r_zero, r_idx); // 0 <= idx
        self.emit_abc(Op::Lt, r_lt, r_idx, bound_reg); // idx < bound
        self.emit_abc(Op::And, r_ok, r_ok, r_lt);
        self.regs.free_to(mark);
        Ok((r_idx, r_ok))
    }

    fn step_place(&mut self, mut loc: PlaceLoc, step: &PlaceStep) -> Result<PlaceLoc, CompileError> {
        match step {
            PlaceStep::Field(f) => match &loc.ty {
                Type::Record(rec) => {
                    let mut off = 0u16;
                    let mut found = None;
                    for (fname, fty) in &rec.fields {
                        if fname == &f.name {
                            found = Some((off, fty.clone()));
                            break;
                        }
                        off += fty.slots() as u16;
                    }
                    let (off, fty) = found.expect("compiler bug: missing record field");
                    loc.static_off += off;
                    loc.ty = fty;
                    Ok(loc)
                }
                Type::Vec(_) | Type::Color => {
                    let ch = f.name.chars().next().expect("non-empty component");
                    let idx = swizzle_lane(ch);
                    loc.static_off += idx as u16;
                    loc.ty = Type::Num;
                    Ok(loc)
                }
                other => panic!("compiler bug: field step on {other:?}"),
            },
            PlaceStep::Index(ix_expr) => match loc.ty.clone() {
                Type::Array(elem, len) => {
                    let r_bound = self.regs.alloc(1)?;
                    self.load_num(r_bound, f64::from(len))?;
                    let (r_idx, r_ok) = self.eval_bounded_index(ix_expr, r_bound)?;
                    let elem_slots = elem.slots();
                    if elem_slots != 1 {
                        let mark2 = self.regs.mark();
                        let r_stride = self.regs.alloc(1)?;
                        self.load_int(r_stride, elem_slots as i16);
                        self.emit_abc(Op::Mul, r_idx, r_idx, r_stride);
                        self.regs.free_to(mark2);
                    }
                    loc.dyn_off = Some(self.add_dyn_off(loc.dyn_off, r_idx)?);
                    loc.in_bounds = Some(self.and_bounds(loc.in_bounds, r_ok)?);
                    loc.ty = *elem;
                    Ok(loc)
                }
                Type::List(elem, cap) => {
                    let StorageRoot::State { base, .. } = loc.root else {
                        panic!("compiler bug: list only lives in state");
                    };
                    let list_base = base + loc.static_off;
                    let elem_slots = elem.slots() as u16;
                    let r_bound = self.regs.alloc(1)?;
                    self.emit_abx(Op::GetG, r_bound, list_base);
                    let (r_idx, r_ok) = self.eval_bounded_index(ix_expr, r_bound)?;
                    if elem_slots != 1 {
                        let mark2 = self.regs.mark();
                        let r_stride = self.regs.alloc(1)?;
                        self.load_int(r_stride, elem_slots as i16);
                        self.emit_abc(Op::Mul, r_idx, r_idx, r_stride);
                        self.regs.free_to(mark2);
                    }
                    loc.root = StorageRoot::State {
                        base: list_base + 1,
                        span_len: elem_slots * (cap as u16),
                    };
                    loc.static_off = 0;
                    loc.dyn_off = Some(self.add_dyn_off(loc.dyn_off, r_idx)?);
                    loc.in_bounds = Some(self.and_bounds(loc.in_bounds, r_ok)?);
                    loc.ty = *elem;
                    Ok(loc)
                }
                other => panic!("compiler bug: index step on {other:?}"),
            },
        }
    }
}

fn swizzle_lane(c: char) -> u8 {
    "xyzw"
        .find(c)
        .or_else(|| "rgba".find(c))
        .expect("compiler bug: invalid swizzle char") as u8
}

impl<'m, 'c, 'a> FnBuilder<'m, 'c, 'a> {
    fn root_place(&self, root: &NameRef) -> PlaceLoc {
        match root {
            NameRef::State(_) => panic!("compiler bug: bare `state` root without field"),
            NameRef::Save(_) => panic!("compiler bug: bare `save` root without field"),
            NameRef::Kit(_) => panic!("compiler bug: `kit` is not a mutable place"),
            NameRef::Ident(id) => {
                let local = self.find_local(&id.name).expect("compiler bug: unknown local root");
                match &local.slot {
                    LocalSlot::Regs { base, ty } => PlaceLoc {
                        root: StorageRoot::Reg { base: u16::from(*base), span_len: ty.slots() as u16 },
                        static_off: 0,
                        dyn_off: None,
                        in_bounds: None,
                        ty: ty.clone(),
                    },
                    LocalSlot::Alias { loc, .. } => loc.clone(),
                }
            }
        }
    }

    fn resolve_place(&mut self, place: &Place) -> Result<PlaceLoc, CompileError> {
        let (mut loc, rest_steps): (PlaceLoc, &[PlaceStep]) = match &place.root {
            NameRef::State(_) => {
                let PlaceStep::Field(f) = &place.path[0] else {
                    panic!("compiler bug: state place starts with field");
                };
                let idx = self.mcx.ch.globals.state_field(&f.name).expect("state field exists");
                let (_, ty) = &self.mcx.ch.globals.state[idx];
                let base = self.mcx.state_offsets[idx] as u16;
                (
                    PlaceLoc {
                        root: StorageRoot::State { base, span_len: ty.slots() as u16 },
                        static_off: 0,
                        dyn_off: None,
                        in_bounds: None,
                        ty: ty.clone(),
                    },
                    &place.path[1..],
                )
            }
            NameRef::Save(_) => {
                let PlaceStep::Field(f) = &place.path[0] else {
                    panic!("compiler bug: save place starts with field");
                };
                let idx = self.mcx.ch.globals.save_field(&f.name).expect("save field exists");
                let (_, ty) = &self.mcx.ch.globals.save[idx];
                let base = self.mcx.save_offsets[idx] as u16;
                (
                    PlaceLoc {
                        root: StorageRoot::Save { base, span_len: ty.slots() as u16 },
                        static_off: 0,
                        dyn_off: None,
                        in_bounds: None,
                        ty: ty.clone(),
                    },
                    &place.path[1..],
                )
            }
            NameRef::Ident(_) | NameRef::Kit(_) => (self.root_place(&place.root), &place.path[..]),
        };

        for step in rest_steps {
            loc = self.step_place(loc, step)?;
        }
        Ok(loc)
    }

    /// Resolves a read expression (`state.a[i].x`, `save.best`, `local.b[i]`)
    /// as a [`PlaceLoc`] when rooted in `state`, `save`, or a local variable,
    /// avoiding full-aggregate copies.
    fn try_resolve_expr_place(&mut self, e: &Expr) -> Result<Option<PlaceLoc>, CompileError> {
        let mut steps = Vec::new();
        let mut cur = e;
        loop {
            match &cur.kind {
                ExprKind::Field { base, name } => {
                    if matches!(self.mcx.ch.res(cur.id), Some(Res::Swizzle(n)) if n > 1) {
                        return Ok(None);
                    }
                    if matches!(base.kind, ExprKind::Name(NameRef::State(_) | NameRef::Save(_))) {
                        steps.push(PlaceStep::Field(name.clone()));
                        steps.reverse();
                        let place = Place { span: e.span, root: match &base.kind { ExprKind::Name(n) => n.clone(), _ => unreachable!() }, path: steps };
                        return self.resolve_place(&place).map(Some);
                    }
                    if matches!(
                        self.mcx.ch.res(cur.id),
                        Some(Res::Kit(_) | Res::Snapshot(_) | Res::Phrase | Res::HostConst(..) | Res::ZjColor(_))
                    ) {
                        return Ok(None);
                    }
                    steps.push(PlaceStep::Field(name.clone()));
                    cur = base;
                }
                ExprKind::Index { base, index } => {
                    steps.push(PlaceStep::Index((**index).clone()));
                    cur = base;
                }
                ExprKind::Name(NameRef::Ident(id)) if self.mcx.ch.res(cur.id) == Some(Res::Local) => {
                    steps.reverse();
                    let place = Place { span: e.span, root: NameRef::Ident(id.clone()), path: steps };
                    return self.resolve_place(&place).map(Some);
                }
                _ => return Ok(None),
            }
        }
    }

    fn read_place(&mut self, dst: u8, loc: &PlaceLoc) -> Result<(), CompileError> {
        let slots = loc.ty.slots();
        if slots == 0 {
            return Ok(());
        }
        let span_empty = match loc.root {
            StorageRoot::Reg { span_len, .. }
            | StorageRoot::State { span_len, .. }
            | StorageRoot::Save { span_len, .. } => span_len == 0,
        };
        if span_empty {
            return self.emit_zero_ty(dst, &loc.ty);
        }

        let oob_lbl = loc.in_bounds.map(|_| self.new_label());
        let done_lbl = loc.in_bounds.map(|_| self.new_label());
        if let (Some(r_ok), Some(oob)) = (loc.in_bounds, oob_lbl) {
            self.emit_jf(r_ok, oob);
        }

        match (&loc.root, loc.dyn_off) {
            (StorageRoot::Reg { base, .. }, None) => {
                self.emit_copy(dst, (*base + loc.static_off) as u8, slots);
            }
            (StorageRoot::Reg { base, span_len }, Some(r_dyn)) => {
                let mark = self.regs.mark();
                let r_off = self.regs.alloc(1)?;
                let r_k = self.regs.alloc(1)?;
                for s in 0..slots as u16 {
                    let k = loc.static_off + s;
                    if k == 0 {
                        self.emit_ext(abc(Op::GetRx, dst + s as u8, r_dyn, 0), ext(*base, *span_len));
                    } else {
                        self.load_int(r_k, k as i16);
                        self.emit_abc(Op::Add, r_off, r_dyn, r_k);
                        self.emit_ext(abc(Op::GetRx, dst + s as u8, r_off, 0), ext(*base, *span_len));
                    }
                }
                self.regs.free_to(mark);
            }
            (StorageRoot::State { base, .. }, None) => {
                for s in 0..slots as u16 {
                    self.emit_abx(Op::GetG, dst + s as u8, *base + loc.static_off + s);
                }
            }
            (StorageRoot::State { base, span_len, .. }, Some(r_dyn)) => {
                let mark = self.regs.mark();
                let r_off = self.regs.alloc(1)?;
                let r_k = self.regs.alloc(1)?;
                for s in 0..slots as u16 {
                    let k = loc.static_off + s;
                    if k == 0 {
                        self.emit_ext(abc(Op::GetGx, dst + s as u8, r_dyn, 0), ext(*base, *span_len));
                    } else {
                        self.load_int(r_k, k as i16);
                        self.emit_abc(Op::Add, r_off, r_dyn, r_k);
                        self.emit_ext(abc(Op::GetGx, dst + s as u8, r_off, 0), ext(*base, *span_len));
                    }
                }
                self.regs.free_to(mark);
            }
            (StorageRoot::Save { base, .. }, None) => {
                for s in 0..slots as u16 {
                    self.emit_abx(Op::GetSv, dst + s as u8, *base + loc.static_off + s);
                }
            }
            (StorageRoot::Save { base, span_len }, Some(r_dyn)) => {
                let mark = self.regs.mark();
                let r_off = self.regs.alloc(1)?;
                let r_k = self.regs.alloc(1)?;
                for s in 0..slots as u16 {
                    let k = loc.static_off + s;
                    if k == 0 {
                        self.emit_ext(abc(Op::GetSvx, dst + s as u8, r_dyn, 0), ext(*base, *span_len));
                    } else {
                        self.load_int(r_k, k as i16);
                        self.emit_abc(Op::Add, r_off, r_dyn, r_k);
                        self.emit_ext(abc(Op::GetSvx, dst + s as u8, r_off, 0), ext(*base, *span_len));
                    }
                }
                self.regs.free_to(mark);
            }
        }

        if let (Some(oob), Some(done)) = (oob_lbl, done_lbl) {
            self.emit_jmp(done);
            self.mark_label(oob);
            self.emit_zero_ty(dst, &loc.ty)?;
            self.mark_label(done);
        }
        Ok(())
    }

    fn write_place(&mut self, loc: &PlaceLoc, src: u8) -> Result<(), CompileError> {
        let slots = loc.ty.slots();
        if slots == 0 {
            return Ok(());
        }
        let span_empty = match loc.root {
            StorageRoot::Reg { span_len, .. }
            | StorageRoot::State { span_len, .. }
            | StorageRoot::Save { span_len, .. } => span_len == 0,
        };
        if span_empty {
            return Ok(());
        }

        let skip_lbl = loc.in_bounds.map(|_| self.new_label());
        if let (Some(r_ok), Some(skip)) = (loc.in_bounds, skip_lbl) {
            self.emit_jf(r_ok, skip);
        }

        match (&loc.root, loc.dyn_off) {
            (StorageRoot::Reg { base, .. }, None) => {
                self.emit_copy((*base + loc.static_off) as u8, src, slots);
            }
            (StorageRoot::Reg { base, span_len }, Some(r_dyn)) => {
                let mark = self.regs.mark();
                let r_off = self.regs.alloc(1)?;
                let r_k = self.regs.alloc(1)?;
                for s in 0..slots as u16 {
                    let k = loc.static_off + s;
                    if k == 0 {
                        self.emit_ext(abc(Op::SetRx, src + s as u8, r_dyn, 0), ext(*base, *span_len));
                    } else {
                        self.load_int(r_k, k as i16);
                        self.emit_abc(Op::Add, r_off, r_dyn, r_k);
                        self.emit_ext(abc(Op::SetRx, src + s as u8, r_off, 0), ext(*base, *span_len));
                    }
                }
                self.regs.free_to(mark);
            }
            (StorageRoot::State { base, .. }, None) => {
                for s in 0..slots as u16 {
                    self.emit_abx(Op::SetG, src + s as u8, *base + loc.static_off + s);
                }
            }
            (StorageRoot::State { base, span_len, .. }, Some(r_dyn)) => {
                let mark = self.regs.mark();
                let r_off = self.regs.alloc(1)?;
                let r_k = self.regs.alloc(1)?;
                for s in 0..slots as u16 {
                    let k = loc.static_off + s;
                    if k == 0 {
                        self.emit_ext(abc(Op::SetGx, src + s as u8, r_dyn, 0), ext(*base, *span_len));
                    } else {
                        self.load_int(r_k, k as i16);
                        self.emit_abc(Op::Add, r_off, r_dyn, r_k);
                        self.emit_ext(abc(Op::SetGx, src + s as u8, r_off, 0), ext(*base, *span_len));
                    }
                }
                self.regs.free_to(mark);
            }
            (StorageRoot::Save { base, .. }, None) => {
                for s in 0..slots as u16 {
                    self.emit_abx(Op::SetSv, src + s as u8, *base + loc.static_off + s);
                }
            }
            (StorageRoot::Save { base, span_len }, Some(r_dyn)) => {
                let mark = self.regs.mark();
                let r_off = self.regs.alloc(1)?;
                let r_k = self.regs.alloc(1)?;
                for s in 0..slots as u16 {
                    let k = loc.static_off + s;
                    if k == 0 {
                        self.emit_ext(abc(Op::SetSvx, src + s as u8, r_dyn, 0), ext(*base, *span_len));
                    } else {
                        self.load_int(r_k, k as i16);
                        self.emit_abc(Op::Add, r_off, r_dyn, r_k);
                        self.emit_ext(abc(Op::SetSvx, src + s as u8, r_off, 0), ext(*base, *span_len));
                    }
                }
                self.regs.free_to(mark);
            }
        }

        if let Some(skip) = skip_lbl {
            self.mark_label(skip);
        }
        Ok(())
    }
}

fn resolve_written_type(ch: &Checked<'_>, texpr: &crate::ast::TypeExpr) -> Type {
    use crate::ast::TypeKind;
    match &texpr.kind {
        TypeKind::Num => Type::Num,
        TypeKind::Bool => Type::Bool,
        TypeKind::Str => Type::Str,
        TypeKind::Text => Type::Text,
        TypeKind::Image => Type::Image,
        TypeKind::Color => Type::Color,
        TypeKind::Vec2 => Type::Vec(VecDim::D2),
        TypeKind::Vec3 => Type::Vec(VecDim::D3),
        TypeKind::Vec4 => Type::Vec(VecDim::D4),
        TypeKind::Named(id) => ch
            .globals
            .structs
            .iter()
            .find(|(s, _)| s.name.name == id.name)
            .and_then(|(_, t)| t.clone())
            .expect("compiler bug: resolved struct exists"),
        TypeKind::Enum(members) => {
            let refs: Vec<&str> = members.iter().map(|m| m.node.as_str()).collect();
            crate::check::sig::enum_type(&refs)
        }
        TypeKind::Array { elem, len } => Type::Array(Box::new(resolve_written_type(ch, elem)), len.node),
        TypeKind::List { elem, cap } => Type::List(Box::new(resolve_written_type(ch, elem)), cap.node),
        TypeKind::Record(fields) => Type::Record(crate::ty::RecordType {
            name: None,
            fields: fields
                .iter()
                .map(|f| (f.name.name.clone(), resolve_written_type(ch, &f.ty)))
                .collect(),
        }),
    }
}

fn body_removes_var(block: &Block, var_name: &str) -> bool {
    let mut found = false;
    visit_block_calls(block, &mut |call| {
        if let ExprKind::Field { name, .. } = &call.callee.kind {
            if name.name == "remove" {
                if let [Expr { kind: ExprKind::Name(NameRef::Ident(arg)), .. }] = call.args.as_slice() {
                    if arg.name == var_name {
                        found = true;
                    }
                }
            }
        }
    });
    found
}

fn list_place_key(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(NameRef::State(_)) => Some("state".into()),
        ExprKind::Name(NameRef::Save(_)) => Some("save".into()),
        ExprKind::Name(NameRef::Ident(i)) => Some(i.name.clone()),
        ExprKind::Field { base, name } => list_place_key(base).map(|k| format!("{k}.{}", name.name)),
        _ => None,
    }
}

impl<'m, 'c, 'a> FnBuilder<'m, 'c, 'a> {
    fn compile_block(&mut self, block: &Block) -> Result<FlowEnd, CompileError> {
        let local_mark = self.locals.len();
        let reg_mark = self.regs.mark();
        let mut flow = FlowEnd::Fallthrough;
        for stmt in &block.stmts {
            flow = self.compile_stmt(stmt)?;
            if flow == FlowEnd::Diverged {
                break;
            }
        }
        self.locals.truncate(local_mark);
        self.regs.free_to(reg_mark);
        Ok(flow)
    }

    fn compile_stmt(&mut self, stmt: &Stmt) -> Result<FlowEnd, CompileError> {
        match &stmt.kind {
            StmtKind::Let(b) | StmtKind::Var(b) => {
                let init_ty = self.mcx.ch.ty(b.init.id).expect("checked init type").clone();
                let ty = match &b.ty {
                    Some(written) => resolve_written_type(self.mcx.ch, written),
                    None => init_ty.clone(),
                };
                let dst = self.regs.alloc(ty.slots())?;
                self.compile_expr_coerced(&b.init, dst, &ty)?;
                self.locals.push(LocalVar {
                    name: b.name.name.clone(),
                    slot: LocalSlot::Regs { base: dst, ty },
                });
                Ok(FlowEnd::Fallthrough)
            }
            StmtKind::Assign { place, op, value } => {
                let mark = self.regs.mark();
                let val_ty = self.mcx.ch.ty(value.id).expect("checked assign value").clone();
                let r_val = self.regs.alloc(val_ty.slots())?;
                self.compile_expr_into(value, r_val)?;
                let loc = self.resolve_place(place)?;
                match op {
                    AssignOp::Set => {
                        let r_coerced = if val_ty == loc.ty {
                            r_val
                        } else {
                            let tmp = self.regs.alloc(loc.ty.slots())?;
                            self.coerce(tmp, &loc.ty, r_val, &val_ty)?;
                            tmp
                        };
                        self.write_place(&loc, r_coerced)?;
                    }
                    AssignOp::Add | AssignOp::Sub | AssignOp::Mul | AssignOp::Div => {
                        let r_cur = self.regs.alloc(loc.ty.slots())?;
                        self.read_place(r_cur, &loc)?;
                        let bin = match op {
                            AssignOp::Add => BinOp::Add,
                            AssignOp::Sub => BinOp::Sub,
                            AssignOp::Mul => BinOp::Mul,
                            AssignOp::Div => BinOp::Div,
                            AssignOp::Set => unreachable!(),
                        };
                        self.emit_arith(bin, r_cur, r_cur, &loc.ty, r_val, &val_ty)?;
                        self.write_place(&loc, r_cur)?;
                    }
                }
                self.regs.free_to(mark);
                Ok(FlowEnd::Fallthrough)
            }
            StmtKind::If(IfStmt { first, else_ifs, else_body }) => {
                let end_lbl = self.new_label();
                let mut all_diverged = else_body.is_some();
                for arm in std::iter::once(first).chain(else_ifs) {
                    let next_lbl = self.new_label();
                    let mark = self.regs.mark();
                    let r_cond = self.regs.alloc(1)?;
                    self.compile_expr_into(&arm.cond, r_cond)?;
                    self.emit_jf(r_cond, next_lbl);
                    self.regs.free_to(mark);

                    let arm_flow = self.compile_block(&arm.body)?;
                    if arm_flow == FlowEnd::Fallthrough {
                        all_diverged = false;
                        self.emit_jmp(end_lbl);
                    }
                    self.mark_label(next_lbl);
                }
                if let Some(eb) = else_body {
                    let eb_flow = self.compile_block(eb)?;
                    if eb_flow == FlowEnd::Fallthrough {
                        all_diverged = false;
                    }
                }
                if !all_diverged || self.label_uses[end_lbl.0] > 0 {
                    self.mark_label(end_lbl);
                    Ok(FlowEnd::Fallthrough)
                } else {
                    Ok(FlowEnd::Diverged)
                }
            }
            StmtKind::For { id, var, iter, body } => {
                self.compile_for(*id, var, iter, body)?;
                Ok(FlowEnd::Fallthrough)
            }
            StmtKind::While { cond, body } => {
                self.compile_while(cond, body)?;
                Ok(FlowEnd::Fallthrough)
            }
            StmtKind::Return(expr) => {
                let pending_compactions: Vec<ListLoopInfo> = self
                    .loops
                    .iter()
                    .rev()
                    .filter_map(|l| l.list_info.clone().filter(|i| i.marks.is_some()))
                    .collect();
                for info in &pending_compactions {
                    self.emit_list_compaction(info)?;
                }
                if let Some(e) = expr {
                    let mark = self.regs.mark();
                    let ret_ty = self.ret_ty.clone();
                    let tmp = self.regs.alloc(ret_ty.slots())?;
                    self.compile_expr_coerced(e, tmp, &ret_ty)?;
                    self.emit_copy(0, tmp, ret_ty.slots());
                    self.regs.free_to(mark);
                }
                if self.path_loop_mark.is_some() {
                    self.emit_abc(Op::Draw, 0, crate::drawlist::OP_PATH_EX, PATH_DRAW_END);
                }
                self.emit_abc(Op::Ret, 0, self.rets, 0);
                Ok(FlowEnd::Diverged)
            }
            StmtKind::Break => {
                if self.path_loop_mark.is_some_and(|m| self.loops.len() <= m) {
                    self.emit_abc(Op::Draw, 0, crate::drawlist::OP_PATH_EX, PATH_DRAW_END);
                }
                let lbl = self.loops.last().expect("break inside loop").break_label;
                self.emit_jmp(lbl);
                Ok(FlowEnd::Diverged)
            }
            StmtKind::Continue => {
                if self.path_loop_mark.is_some_and(|m| self.loops.len() <= m) {
                    self.emit_abc(Op::Draw, 0, crate::drawlist::OP_PATH_EX, PATH_DRAW_END);
                }
                let lbl = self.loops.last().expect("continue inside loop").continue_label;
                // A `while` continues at its head, already bound: a back edge.
                if self.label_pos[lbl.0].is_some() {
                    self.emit_jmp_back(lbl);
                } else {
                    self.emit_jmp(lbl);
                }
                Ok(FlowEnd::Diverged)
            }
            StmtKind::Call(call) => {
                self.compile_call(call, None)?;
                Ok(FlowEnd::Fallthrough)
            }
            StmtKind::DrawPath { call, body } => self.compile_draw_path(call, body),
        }
    }

    /// §6.3 / §16.3 rule 7: the test sits at the head and every way back to
    /// it (the end of the body, `continue`) is a `JMP_BACK`, whose own cost
    /// is 2, so each lap charges at least 2 fuel and an endless loop ends in
    /// `OutOfFuel`. A literal `true` test is not emitted: the lap is then
    /// exactly the `JMP_BACK`'s 2.
    fn compile_while(&mut self, cond: &Expr, body: &Block) -> Result<(), CompileError> {
        let head = self.new_label();
        let exit = self.new_label();
        self.mark_label(head);
        if !matches!(cond.kind, ExprKind::Bool(true)) {
            let mark = self.regs.mark();
            let r_cond = self.regs.alloc(1)?;
            self.compile_expr_coerced(cond, r_cond, &Type::Bool)?;
            self.emit_jf(r_cond, exit);
            self.regs.free_to(mark);
        }
        self.loops.push(LoopCtx { break_label: exit, continue_label: head, list_info: None });
        let flow = self.compile_block(body)?;
        self.loops.pop();
        if flow == FlowEnd::Fallthrough {
            self.emit_jmp_back(head);
        }
        self.mark_label(exit);
        Ok(())
    }

    fn compile_for(
        &mut self,
        id: LoopId,
        var: &Ident,
        iter: &ForIter,
        body: &Block,
    ) -> Result<(), CompileError> {
        let bound = self.mcx.ch.loop_bound(id).expect("checked loop bound");
        let reg_mark = self.regs.mark();
        let local_mark = self.locals.len();

        match iter {
            ForIter::Range { lo, hi } => {
                let r_i = self.regs.alloc(1)?;
                let r_hi = self.regs.alloc(1)?;
                self.compile_expr_into(lo, r_i)?;
                self.compile_expr_into(hi, r_hi)?;
                if bound == 0 {
                    self.regs.free_to(reg_mark);
                    return Ok(());
                }
                let r_cnt = self.regs.alloc(1)?;
                let r_cond = self.regs.alloc(1)?;
                let r_one = self.regs.alloc(1)?;
                self.load_int(r_cnt, bound as i16);
                self.load_int(r_one, 1);

                let top_lbl = self.new_label();
                let cont_lbl = self.new_label();
                let exit_lbl = self.new_label();

                self.mark_label(top_lbl);
                self.emit_abc(Op::Lt, r_cond, r_i, r_hi);
                self.emit_jf(r_cond, exit_lbl);

                self.locals.push(LocalVar {
                    name: var.name.clone(),
                    slot: LocalSlot::Regs { base: r_i, ty: Type::Num },
                });
                self.loops.push(LoopCtx { break_label: exit_lbl, continue_label: cont_lbl, list_info: None });
                self.compile_block(body)?;
                self.loops.pop();
                self.locals.truncate(local_mark);

                self.mark_label(cont_lbl);
                self.emit_abc(Op::Add, r_i, r_i, r_one);
                self.emit_loop(r_cnt, top_lbl);
                self.mark_label(exit_lbl);
            }
            ForIter::Each(xs) => {
                let xs_ty = self.mcx.ch.ty(xs.id).expect("checked iter type").clone();
                match xs_ty {
                    Type::Array(elem, len) => {
                        let base_loc = match self.try_resolve_expr_place(xs)? {
                            Some(loc) => loc,
                            None => {
                                let total = elem.slots() * len;
                                let r_arr = self.regs.alloc(total)?;
                                self.compile_expr_into(xs, r_arr)?;
                                PlaceLoc {
                                    root: StorageRoot::Reg { base: u16::from(r_arr), span_len: total as u16 },
                                    static_off: 0,
                                    dyn_off: None,
                                    in_bounds: None,
                                    ty: Type::Array(elem.clone(), len),
                                }
                            }
                        };
                        if len == 0 {
                            self.regs.free_to(reg_mark);
                            return Ok(());
                        }
                        let elem_slots = elem.slots();
                        let r_k = self.regs.alloc(1)?;
                        let r_cnt = self.regs.alloc(1)?;
                        let r_one = self.regs.alloc(1)?;
                        let r_stride = self.regs.alloc(1)?;
                        let r_elem_off = self.regs.alloc(1)?;
                        self.load_int(r_k, 0);
                        self.load_int(r_cnt, len as i16);
                        self.load_int(r_one, 1);
                        self.load_int(r_stride, elem_slots as i16);

                        let top_lbl = self.new_label();
                        let cont_lbl = self.new_label();
                        let exit_lbl = self.new_label();

                        self.mark_label(top_lbl);
                        self.emit_abc(Op::Mul, r_elem_off, r_k, r_stride);
                        let mut elem_loc = base_loc.clone();
                        elem_loc.ty = *elem;
                        elem_loc.dyn_off = match base_loc.dyn_off {
                            None => Some(r_elem_off),
                            Some(prev) => {
                                let r_sum = self.regs.alloc(1)?;
                                self.emit_abc(Op::Add, r_sum, prev, r_elem_off);
                                Some(r_sum)
                            }
                        };

                        self.locals.push(LocalVar {
                            name: var.name.clone(),
                            slot: LocalSlot::Alias { loc: elem_loc },
                        });
                        self.loops.push(LoopCtx { break_label: exit_lbl, continue_label: cont_lbl, list_info: None });
                        self.compile_block(body)?;
                        self.loops.pop();
                        self.locals.truncate(local_mark);

                        self.mark_label(cont_lbl);
                        self.emit_abc(Op::Add, r_k, r_k, r_one);
                        self.emit_loop(r_cnt, top_lbl);
                        self.mark_label(exit_lbl);
                    }
                    Type::List(elem, cap) => {
                        let loc = self.try_resolve_expr_place(xs)?.expect("list only lives in state");
                        let StorageRoot::State { base, .. } = loc.root else {
                            panic!("compiler bug: list not in state");
                        };
                        let list_base = base + loc.static_off;
                        if cap == 0 {
                            self.regs.free_to(reg_mark);
                            return Ok(());
                        }
                        let elem_slots = elem.slots() as u16;
                        let r_len = self.regs.alloc(1)?;
                        self.emit_abx(Op::GetG, r_len, list_base);

                        let has_remove = body_removes_var(body, &var.name);
                        let marks = if has_remove {
                            let words = cap.div_ceil(32) as u8;
                            let mbase = self.regs.alloc(u32::from(words))?;
                            for w in 0..words {
                                self.load_int(mbase + w, 0);
                            }
                            Some((mbase, words))
                        } else {
                            None
                        };

                        let r_k = self.regs.alloc(1)?;
                        let r_cnt = self.regs.alloc(1)?;
                        let r_cond = self.regs.alloc(1)?;
                        let r_one = self.regs.alloc(1)?;
                        let r_stride = self.regs.alloc(1)?;
                        let r_elem_off = self.regs.alloc(1)?;
                        self.load_int(r_k, 0);
                        self.load_int(r_cnt, cap as i16);
                        self.load_int(r_one, 1);
                        self.load_int(r_stride, elem_slots as i16);

                        let top_lbl = self.new_label();
                        let cont_lbl = self.new_label();
                        let compact_lbl = self.new_label();

                        let info = ListLoopInfo {
                            state_list_key: list_place_key(xs),
                            var_name: var.name.clone(),
                            list_base,
                            elem_slots,
                            cap: cap as u16,
                            init_len_reg: r_len,
                            idx_reg: r_k,
                            marks,
                        };

                        self.mark_label(top_lbl);
                        self.emit_abc(Op::Lt, r_cond, r_k, r_len);
                        self.emit_jf(r_cond, compact_lbl);
                        self.emit_abc(Op::Mul, r_elem_off, r_k, r_stride);

                        let elem_loc = PlaceLoc {
                            root: StorageRoot::State {
                                base: list_base + 1,
                                span_len: elem_slots * (cap as u16),
                            },
                            static_off: 0,
                            dyn_off: Some(r_elem_off),
                            in_bounds: None,
                            ty: *elem,
                        };
                        self.locals.push(LocalVar {
                            name: var.name.clone(),
                            slot: LocalSlot::Alias { loc: elem_loc },
                        });
                        self.loops.push(LoopCtx {
                            break_label: compact_lbl,
                            continue_label: cont_lbl,
                            list_info: Some(info.clone()),
                        });
                        self.compile_block(body)?;
                        self.loops.pop();
                        self.locals.truncate(local_mark);

                        self.mark_label(cont_lbl);
                        self.emit_abc(Op::Add, r_k, r_k, r_one);
                        self.emit_loop(r_cnt, top_lbl);

                        self.mark_label(compact_lbl);
                        if info.marks.is_some() {
                            self.emit_list_compaction(&info)?;
                        }
                    }
                    other => panic!("compiler bug: for..in on {other:?}"),
                }
            }
        }
        self.regs.free_to(reg_mark);
        Ok(())
    }
}

impl<'m, 'c, 'a> FnBuilder<'m, 'c, 'a> {
    fn emit_mark_bit_test(&mut self, dst_is_set: u8, mbase: u8, words: u8, idx_reg: u8) -> Result<(), CompileError> {
        let mark = self.regs.mark();
        let scratch = self.regs.alloc(4)?;
        let (r_two, r_32, r_bit, r_word) = (scratch, scratch + 1, scratch + 2, scratch + 3);
        self.load_int(r_two, 2);
        if words == 1 {
            self.emit_abc(Op::Pow, r_bit, r_two, idx_reg);
            self.emit_mov(r_word, mbase);
        } else {
            self.load_int(r_32, 32);
            let r_widx = dst_is_set;
            self.emit_abc(Op::Div, r_widx, idx_reg, r_32);
            self.emit_abc(Op::Math, r_widx, r_widx, 1); // floor
            self.emit_ext(abc(Op::GetRx, r_word, r_widx, 0), ext(u16::from(mbase), u16::from(words)));
            self.emit_abc(Op::Mod, r_bit, idx_reg, r_32);
            self.emit_abc(Op::Pow, r_bit, r_two, r_bit);
        }
        self.emit_abc(Op::Div, dst_is_set, r_word, r_bit);
        self.emit_abc(Op::Math, dst_is_set, dst_is_set, 1); // floor
        self.emit_abc(Op::Mod, dst_is_set, dst_is_set, r_two);
        self.regs.free_to(mark);
        Ok(())
    }

    fn emit_list_mark_removed(&mut self, info: &ListLoopInfo) -> Result<(), CompileError> {
        let Some((mbase, words)) = info.marks else {
            return Ok(());
        };
        let mark = self.regs.mark();
        let scratch = self.regs.alloc(5)?;
        let (r_set, r_two, r_32, r_bit, r_word) = (scratch, scratch + 1, scratch + 2, scratch + 3, scratch + 4);
        self.emit_mark_bit_test(r_set, mbase, words, info.idx_reg)?;
        let done_lbl = self.new_label();
        self.emit_jt(r_set, done_lbl);
        self.load_int(r_two, 2);
        if words == 1 {
            self.emit_abc(Op::Pow, r_bit, r_two, info.idx_reg);
            self.emit_abc(Op::Add, mbase, mbase, r_bit);
        } else {
            self.load_int(r_32, 32);
            self.emit_abc(Op::Mod, r_bit, info.idx_reg, r_32);
            self.emit_abc(Op::Pow, r_bit, r_two, r_bit);
            let r_widx = r_set;
            self.emit_abc(Op::Div, r_widx, info.idx_reg, r_32);
            self.emit_abc(Op::Math, r_widx, r_widx, 1);
            self.emit_ext(abc(Op::GetRx, r_word, r_widx, 0), ext(u16::from(mbase), u16::from(words)));
            self.emit_abc(Op::Add, r_word, r_word, r_bit);
            self.emit_ext(abc(Op::SetRx, r_word, r_widx, 0), ext(u16::from(mbase), u16::from(words)));
        }
        self.mark_label(done_lbl);
        self.regs.free_to(mark);
        Ok(())
    }

    fn emit_list_compaction(&mut self, info: &ListLoopInfo) -> Result<(), CompileError> {
        let Some((mbase, words)) = info.marks else {
            return Ok(());
        };
        let mark = self.regs.mark();
        let scratch = self.regs.alloc(9)?;
        let (r_write, r_read, r_cnt, r_cond, r_one, r_stride, r_src_off, r_dst_off, r_val) = (
            scratch,
            scratch + 1,
            scratch + 2,
            scratch + 3,
            scratch + 4,
            scratch + 5,
            scratch + 6,
            scratch + 7,
            scratch + 8,
        );
        self.load_int(r_write, 0);
        self.load_int(r_read, 0);
        self.load_int(r_cnt, info.cap as i16);
        self.load_int(r_one, 1);
        self.load_int(r_stride, info.elem_slots as i16);

        let top_lbl = self.new_label();
        let skip_lbl = self.new_label();
        let kept_done_lbl = self.new_label();
        let done_lbl = self.new_label();
        let span_len = info.elem_slots * info.cap;
        let data_base = info.list_base + 1;

        self.mark_label(top_lbl);
        self.emit_abc(Op::Lt, r_cond, r_read, info.init_len_reg);
        self.emit_jf(r_cond, done_lbl);

        self.emit_mark_bit_test(r_cond, mbase, words, r_read)?;
        self.emit_jt(r_cond, skip_lbl);

        self.emit_abc(Op::Lt, r_cond, r_write, r_read);
        self.emit_jf(r_cond, kept_done_lbl);
        self.emit_abc(Op::Mul, r_src_off, r_read, r_stride);
        self.emit_abc(Op::Mul, r_dst_off, r_write, r_stride);
        for s in 0..info.elem_slots {
            if s > 0 {
                self.emit_abc(Op::Add, r_src_off, r_src_off, r_one);
                self.emit_abc(Op::Add, r_dst_off, r_dst_off, r_one);
            }
            self.emit_ext(abc(Op::GetGx, r_val, r_src_off, 0), ext(data_base, span_len));
            self.emit_ext(abc(Op::SetGx, r_val, r_dst_off, 0), ext(data_base, span_len));
        }

        self.mark_label(kept_done_lbl);
        self.emit_abc(Op::Add, r_write, r_write, r_one);

        self.mark_label(skip_lbl);
        self.emit_abc(Op::Add, r_read, r_read, r_one);
        self.emit_loop(r_cnt, top_lbl);

        self.mark_label(done_lbl);
        self.emit_abx(Op::SetG, r_write, info.list_base);
        self.regs.free_to(mark);
        Ok(())
    }

    fn compile_expr_coerced(&mut self, e: &Expr, dst: u8, want: &Type) -> Result<(), CompileError> {
        let expr_ty = self.mcx.ch.ty(e.id).expect("checked expr type").clone();
        if expr_ty == *want {
            return self.compile_expr_into(e, dst);
        }
        if matches!((&expr_ty, want), (Type::Enum(_), Type::Enum(_))) && self.mcx.enum_same_repr(&expr_ty, want) {
            return self.compile_expr_into(e, dst);
        }
        let mark = self.regs.mark();
        let tmp = self.regs.alloc(expr_ty.slots())?;
        self.compile_expr_into(e, tmp)?;
        self.coerce(dst, want, tmp, &expr_ty)?;
        self.regs.free_to(mark);
        Ok(())
    }

    fn compile_expr_into(&mut self, e: &Expr, dst: u8) -> Result<(), CompileError> {
        let ty = self.mcx.ch.ty(e.id).expect("checked expr type").clone();
        if matches!(e.kind, ExprKind::Field { .. } | ExprKind::Index { .. }) {
            if let Some(loc) = self.try_resolve_expr_place(e)? {
                return self.read_place(dst, &loc);
            }
        }
        match &e.kind {
            ExprKind::Num(n) => self.load_num(dst, n.base_value()),
            ExprKind::Bool(b) => {
                self.load_bool(dst, *b);
                Ok(())
            }
            ExprKind::Color(rgba) => self.load_color(dst, rgba.0),
            ExprKind::Str(s) => match &ty {
                Type::Enum(_) => {
                    let ord = self.mcx.enum_ord(&ty, s);
                    self.load_int(dst, ord);
                    Ok(())
                }
                Type::Str => self.load_str(dst, s),
                Type::Text => {
                    self.load_str(dst, s)?;
                    for i in 1..5 {
                        self.load_int(dst + i, 0);
                    }
                    Ok(())
                }
                other => panic!("compiler bug: Str literal typed as {other:?}"),
            },
            ExprKind::Name(name) => {
                let NameRef::Ident(_id) = name else {
                    panic!("compiler bug: bare state/save/kit in expr");
                };
                match self.mcx.ch.res(e.id).expect("resolved name") {
                    Res::Local => {
                        let loc = self.root_place(name);
                        self.read_place(dst, &loc)
                    }
                    Res::Param(i) => {
                        let v = self.mcx.params[i].clone();
                        self.emit_folded_value(dst, &v, &ty)
                    }
                    Res::Let(i) => {
                        let v = self.mcx.lets[i].clone();
                        self.emit_folded_value(dst, &v, &ty)
                    }
                    other => panic!("compiler bug: unexpected Name res {other:?}"),
                }
            }
            ExprKind::VecCtor { dim, args } => {
                let n = dim.n() as u8;
                if args.len() == 1 {
                    let arg_ty = self.mcx.ch.ty(args[0].id).expect("vec arg ty").clone();
                    if arg_ty == Type::Num {
                        self.compile_expr_into(&args[0], dst)?;
                        for i in 1..n {
                            self.emit_mov(dst + i, dst);
                        }
                        return Ok(());
                    }
                    if arg_ty == Type::Color {
                        return self.compile_expr_into(&args[0], dst);
                    }
                }
                let mut off = 0u8;
                for a in args {
                    let aty = self.mcx.ch.ty(a.id).expect("vec arg ty").clone();
                    self.compile_expr_into(a, dst + off)?;
                    off += aty.slots() as u8;
                }
                Ok(())
            }
            ExprKind::Array(items) => {
                let Type::Array(elem, _) = &ty else {
                    panic!("compiler bug: array literal non-array ty");
                };
                let step = elem.slots() as u8;
                for (i, item) in items.iter().enumerate() {
                    self.compile_expr_coerced(item, dst + (i as u8) * step, elem)?;
                }
                Ok(())
            }
            ExprKind::Record(fields) => {
                let Type::Record(rec) = &ty else {
                    panic!("compiler bug: record literal non-record ty");
                };
                let mut off = 0u8;
                for (_, (_, v)) in rec.fields.iter().zip(fields) {
                    let vty = self.mcx.ch.ty(v.id).expect("record field ty").clone();
                    self.compile_expr_into(v, dst + off)?;
                    off += vty.slots() as u8;
                }
                Ok(())
            }
            ExprKind::Unary { op, expr } => {
                self.compile_expr_into(expr, dst)?;
                match op {
                    UnOp::Neg => {
                        for i in 0..ty.slots() as u8 {
                            self.emit_abc(Op::Neg, dst + i, dst + i, 0);
                        }
                    }
                    UnOp::Not => self.emit_abc(Op::Not, dst, dst, 0),
                }
                Ok(())
            }
            ExprKind::Binary { op, lhs, rhs } => self.compile_binary(*op, lhs, rhs, dst),
            ExprKind::Ternary { cond, then, otherwise } => {
                let else_lbl = self.new_label();
                let end_lbl = self.new_label();
                let mark = self.regs.mark();
                let r_cond = self.regs.alloc(1)?;
                self.compile_expr_into(cond, r_cond)?;
                self.emit_jf(r_cond, else_lbl);
                self.regs.free_to(mark);

                self.compile_expr_coerced(then, dst, &ty)?;
                self.emit_jmp(end_lbl);
                self.mark_label(else_lbl);
                self.compile_expr_coerced(otherwise, dst, &ty)?;
                self.mark_label(end_lbl);
                Ok(())
            }
            ExprKind::Field { base, name } => self.compile_field_expr(e, base, name, dst),
            ExprKind::Index { base, index } => {
                let mark = self.regs.mark();
                let base_ty = self.mcx.ch.ty(base.id).expect("index base ty").clone();
                let Type::Array(elem, len) = base_ty else {
                    panic!("compiler bug: computed index only on Array");
                };
                let total = elem.slots() * len;
                let r_arr = self.regs.alloc(total)?;
                self.compile_expr_into(base, r_arr)?;
                let base_loc = PlaceLoc {
                    root: StorageRoot::Reg { base: u16::from(r_arr), span_len: total as u16 },
                    static_off: 0,
                    dyn_off: None,
                    in_bounds: None,
                    ty: Type::Array(elem, len),
                };
                let elem_loc = self.step_place(base_loc, &PlaceStep::Index((**index).clone()))?;
                self.read_place(dst, &elem_loc)?;
                self.regs.free_to(mark);
                Ok(())
            }
            ExprKind::Call(call) => self.compile_call(call, Some(dst)),
        }
    }
}

impl<'m, 'c, 'a> FnBuilder<'m, 'c, 'a> {
    fn compile_binary(&mut self, op: BinOp, lhs: &Expr, rhs: &Expr, dst: u8) -> Result<(), CompileError> {
        match op {
            BinOp::And => {
                let end_lbl = self.new_label();
                self.compile_expr_into(lhs, dst)?;
                self.emit_jf(dst, end_lbl);
                self.compile_expr_into(rhs, dst)?;
                self.mark_label(end_lbl);
                Ok(())
            }
            BinOp::Or => {
                let end_lbl = self.new_label();
                self.compile_expr_into(lhs, dst)?;
                self.emit_jt(dst, end_lbl);
                self.compile_expr_into(rhs, dst)?;
                self.mark_label(end_lbl);
                Ok(())
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let mark = self.regs.mark();
                let r_l = self.regs.alloc(1)?;
                let r_r = self.regs.alloc(1)?;
                self.compile_expr_into(lhs, r_l)?;
                self.compile_expr_into(rhs, r_r)?;
                match op {
                    BinOp::Lt => self.emit_abc(Op::Lt, dst, r_l, r_r),
                    BinOp::Le => self.emit_abc(Op::Le, dst, r_l, r_r),
                    BinOp::Gt => self.emit_abc(Op::Lt, dst, r_r, r_l),
                    BinOp::Ge => self.emit_abc(Op::Le, dst, r_r, r_l),
                    _ => unreachable!(),
                }
                self.regs.free_to(mark);
                Ok(())
            }
            BinOp::Eq | BinOp::Ne => {
                let l_ty = self.mcx.ch.ty(lhs.id).expect("lhs ty").clone();
                let r_ty = self.mcx.ch.ty(rhs.id).expect("rhs ty").clone();
                let common = crate::check::types::join(&l_ty, &r_ty).expect("comparable types join");
                let slots = common.slots();
                let mark = self.regs.mark();
                let r_l = self.regs.alloc(slots)?;
                let r_r = self.regs.alloc(slots)?;
                self.compile_expr_coerced(lhs, r_l, &common)?;
                self.compile_expr_coerced(rhs, r_r, &common)?;
                if slots == 0 {
                    self.load_bool(dst, op == BinOp::Eq);
                } else if slots == 1 {
                    let mbc_op = if op == BinOp::Eq { Op::Eq } else { Op::Ne };
                    self.emit_abc(mbc_op, dst, r_l, r_r);
                } else {
                    let r_tmp = self.regs.alloc(1)?;
                    let (cmp_op, comb_op) = if op == BinOp::Eq { (Op::Eq, Op::And) } else { (Op::Ne, Op::Or) };
                    self.emit_abc(cmp_op, dst, r_l, r_r);
                    for s in 1..slots as u8 {
                        self.emit_abc(cmp_op, r_tmp, r_l + s, r_r + s);
                        self.emit_abc(comb_op, dst, dst, r_tmp);
                    }
                }
                self.regs.free_to(mark);
                Ok(())
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                let l_ty = self.mcx.ch.ty(lhs.id).expect("lhs ty").clone();
                let r_ty = self.mcx.ch.ty(rhs.id).expect("rhs ty").clone();
                let mark = self.regs.mark();
                let r_l = self.regs.alloc(l_ty.slots())?;
                let r_r = self.regs.alloc(r_ty.slots())?;
                self.compile_expr_into(lhs, r_l)?;
                self.compile_expr_into(rhs, r_r)?;
                self.emit_arith(op, dst, r_l, &l_ty, r_r, &r_ty)?;
                self.regs.free_to(mark);
                Ok(())
            }
        }
    }

    fn emit_arith(
        &mut self,
        op: BinOp,
        dst: u8,
        r_l: u8,
        l_ty: &Type,
        r_r: u8,
        r_ty: &Type,
    ) -> Result<(), CompileError> {
        let mbc_op = match op {
            BinOp::Add => Op::Add,
            BinOp::Sub => Op::Sub,
            BinOp::Mul => Op::Mul,
            BinOp::Div => Op::Div,
            BinOp::Rem => Op::Mod,
            _ => unreachable!(),
        };
        let l_lanes = l_ty.slots() as u8;
        let r_lanes = r_ty.slots() as u8;
        let out_lanes = l_lanes.max(r_lanes);
        let mark = self.regs.mark();
        let safe_l = if dst <= r_l + l_lanes - 1 && r_l <= dst + out_lanes - 1 && l_lanes == 1 && out_lanes > 1 {
            let t = self.regs.alloc(1)?;
            self.emit_mov(t, r_l);
            t
        } else {
            r_l
        };
        let safe_r = if dst <= r_r + r_lanes - 1 && r_r <= dst + out_lanes - 1 && r_lanes == 1 && out_lanes > 1 {
            let t = self.regs.alloc(1)?;
            self.emit_mov(t, r_r);
            t
        } else {
            r_r
        };
        for i in 0..out_lanes {
            let a = if l_lanes == 1 { safe_l } else { safe_l + i };
            let b = if r_lanes == 1 { safe_r } else { safe_r + i };
            self.emit_abc(mbc_op, dst + i, a, b);
        }
        self.regs.free_to(mark);
        Ok(())
    }

    fn compile_field_expr(&mut self, e: &Expr, base: &Expr, name: &Ident, dst: u8) -> Result<(), CompileError> {
        match self.mcx.ch.res(e.id) {
            Some(Res::HostConst(_, val)) => self.load_num(dst, f64::from(val)),
            Some(Res::ZjColor(c)) => self.load_color(dst, c),
            Some(Res::Phrase) => {
                let abi = host_abi::lookup_phrase(&name.name).expect("known phrase");
                self.emit_ext(abc(Op::Host, dst, abi.cap as u8, 0), ext(abi.fn_id, 1));
                for i in 1..5 {
                    self.load_int(dst + i, 0);
                }
                Ok(())
            }
            Some(Res::Kit(tok)) => {
                let abi = host_abi::lookup_kit(tok.name).expect("known kit token");
                self.emit_ext(
                    abc(Op::Host, dst, abi.cap as u8, 0),
                    ext(abi.fn_id, u16::from(abi.rets)),
                );
                Ok(())
            }
            Some(Res::Snapshot(ns)) => {
                let abi = host_abi::lookup_snap(ns, &name.name).expect("known snapshot");
                self.emit_ext(
                    abc(Op::Host, dst, abi.cap as u8, 0),
                    ext(abi.fn_id, u16::from(abi.rets)),
                );
                Ok(())
            }
            Some(Res::Swizzle(_)) => {
                let base_ty = self.mcx.ch.ty(base.id).expect("swizzle base ty").clone();
                let mark = self.regs.mark();
                let r_base = self.regs.alloc(base_ty.slots())?;
                self.compile_expr_into(base, r_base)?;
                for (i, ch) in name.name.chars().enumerate() {
                    let lane = swizzle_lane(ch);
                    self.emit_mov(dst + i as u8, r_base + lane);
                }
                self.regs.free_to(mark);
                Ok(())
            }
            Some(Res::RecordField) => {
                let base_ty = self.mcx.ch.ty(base.id).expect("record base ty").clone();
                let Type::Record(rec) = base_ty else {
                    panic!("compiler bug: RecordField on non-record");
                };
                let total: u32 = rec.fields.iter().map(|(_, t)| t.slots()).sum();
                let mark = self.regs.mark();
                let r_rec = self.regs.alloc(total)?;
                self.compile_expr_into(base, r_rec)?;
                let mut off = 0u8;
                for (fname, fty) in &rec.fields {
                    if fname == &name.name {
                        self.emit_copy(dst, r_rec + off, fty.slots());
                        break;
                    }
                    off += fty.slots() as u8;
                }
                self.regs.free_to(mark);
                Ok(())
            }
            other => panic!("compiler bug: unhandled field res {other:?}"),
        }
    }

    fn compile_call(&mut self, call: &Call, dst: Option<u8>) -> Result<(), CompileError> {
        match self.mcx.ch.res(call.id).expect("resolved call") {
            Res::User(fn_idx) => {
                let info = self.mcx.ch.fns[fn_idx].clone();
                let mbc_fn = self.mcx.func_map[&fn_idx];
                let param_slots: u32 = info.params.iter().map(Type::slots).sum();
                let ret_slots = info.ret.slots();
                let frame_span = param_slots.max(ret_slots).max(1);
                let mark = self.regs.mark();
                let base = self.regs.alloc(frame_span)?;
                let mut off = 0u8;
                for (arg, pty) in call.args.iter().zip(&info.params) {
                    self.compile_expr_coerced(arg, base + off, pty)?;
                    off += pty.slots() as u8;
                }
                self.emit_abc(Op::Call, base, mbc_fn as u8, 0);
                if let Some(out) = dst {
                    self.emit_copy(out, base, ret_slots);
                }
                self.regs.free_to(mark);
                Ok(())
            }
            Res::Builtin(std_fn) => {
                let mark = self.regs.mark();
                let out = match dst {
                    Some(d) => d,
                    None => {
                        let ret_ty = self.mcx.ch.ty(call.id).expect("builtin ret ty");
                        self.regs.alloc(ret_ty.slots().max(1))?
                    }
                };
                self.compile_builtin(std_fn, call, out)?;
                self.regs.free_to(mark);
                Ok(())
            }
            Res::Method(method) => self.compile_list_method(method, call, dst),
            Res::Host(h) => {
                if h.act == Act::Draws {
                    self.compile_draw_call(h, call)
                } else if h.act == Act::DrawsPath {
                    self.compile_path_verb(h, call)
                } else {
                    self.compile_host_call(h, call, dst)
                }
            }
            other => panic!("compiler bug: unexpected call res {other:?}"),
        }
    }

    fn compile_list_method(
        &mut self,
        method: ListMethod,
        call: &Call,
        dst: Option<u8>,
    ) -> Result<(), CompileError> {
        let ExprKind::Field { base, .. } = &call.callee.kind else {
            panic!("compiler bug: list method callee is Field");
        };
        let Type::List(elem, cap) = self.mcx.ch.ty(base.id).expect("list base ty").clone() else {
            panic!("compiler bug: list method on non-list");
        };
        let loc = self.try_resolve_expr_place(base)?.expect("list place in state");
        let StorageRoot::State { base: state_base, .. } = loc.root else {
            panic!("compiler bug: list in state");
        };
        let list_base = state_base + loc.static_off;
        let elem_slots = elem.slots() as u16;
        let data_base = list_base + 1;
        let span_len = elem_slots * (cap as u16);

        match method {
            ListMethod::Clear => {
                let mark = self.regs.mark();
                let r_zero = self.regs.alloc(1)?;
                self.load_int(r_zero, 0);
                self.emit_abx(Op::SetG, r_zero, list_base);
                self.regs.free_to(mark);
                Ok(())
            }
            ListMethod::Push => {
                let mark = self.regs.mark();
                let r_val = self.regs.alloc(u32::from(elem_slots))?;
                self.compile_expr_coerced(&call.args[0], r_val, &elem)?;
                let scratch = self.regs.alloc(5)?;
                let (r_len, r_cap, r_cond, r_off, r_one) =
                    (scratch, scratch + 1, scratch + 2, scratch + 3, scratch + 4);
                self.emit_abx(Op::GetG, r_len, list_base);
                self.load_int(r_cap, cap as i16);
                self.emit_abc(Op::Lt, r_cond, r_len, r_cap);

                let full_lbl = self.new_label();
                let end_lbl = self.new_label();
                self.emit_jf(r_cond, full_lbl);

                if cap > 0 && elem_slots > 0 {
                    self.load_int(r_one, elem_slots as i16);
                    self.emit_abc(Op::Mul, r_off, r_len, r_one);
                    self.load_int(r_one, 1);
                    for s in 0..elem_slots {
                        if s > 0 {
                            self.emit_abc(Op::Add, r_off, r_off, r_one);
                        }
                        self.emit_ext(abc(Op::SetGx, r_val + s as u8, r_off, 0), ext(data_base, span_len));
                    }
                }
                self.load_int(r_one, 1);
                self.emit_abc(Op::Add, r_len, r_len, r_one);
                self.emit_abx(Op::SetG, r_len, list_base);
                if let Some(out) = dst {
                    self.load_int(out, 1);
                }
                self.emit_jmp(end_lbl);

                self.mark_label(full_lbl);
                if let Some(out) = dst {
                    self.load_int(out, 0);
                }
                self.mark_label(end_lbl);
                self.regs.free_to(mark);
                Ok(())
            }
            ListMethod::RemoveAt => {
                let mark = self.regs.mark();
                let r_len = self.regs.alloc(1)?;
                self.emit_abx(Op::GetG, r_len, list_base);
                let (r_idx, r_ok) = self.eval_bounded_index(&call.args[0], r_len)?;
                let done_lbl = self.new_label();
                self.emit_jf(r_ok, done_lbl);

                let scratch = self.regs.alloc(7)?;
                let (r_one, r_last, r_cnt, r_stride, r_src, r_dst, r_val) = (
                    scratch,
                    scratch + 1,
                    scratch + 2,
                    scratch + 3,
                    scratch + 4,
                    scratch + 5,
                    scratch + 6,
                );
                self.load_int(r_one, 1);
                self.emit_abc(Op::Sub, r_last, r_len, r_one); // new_len = len - 1
                self.emit_abc(Op::Sub, r_cnt, r_last, r_idx); // shifts = (len - 1) - idx

                if cap > 1 && elem_slots > 0 {
                    let after_shift = self.new_label();
                    let shift_top = self.new_label();
                    self.emit_abc(Op::Le, r_ok, r_one, r_cnt); // 1 <= shifts
                    self.emit_jf(r_ok, after_shift);
                    self.load_int(r_stride, elem_slots as i16);

                    self.mark_label(shift_top);
                    self.emit_abc(Op::Mul, r_dst, r_idx, r_stride);
                    self.emit_abc(Op::Add, r_src, r_idx, r_one);
                    self.emit_abc(Op::Mul, r_src, r_src, r_stride);
                    for s in 0..elem_slots {
                        if s > 0 {
                            self.emit_abc(Op::Add, r_dst, r_dst, r_one);
                            self.emit_abc(Op::Add, r_src, r_src, r_one);
                        }
                        self.emit_ext(abc(Op::GetGx, r_val, r_src, 0), ext(data_base, span_len));
                        self.emit_ext(abc(Op::SetGx, r_val, r_dst, 0), ext(data_base, span_len));
                    }
                    self.emit_abc(Op::Add, r_idx, r_idx, r_one);
                    self.emit_loop(r_cnt, shift_top);
                    self.mark_label(after_shift);
                }

                self.emit_abx(Op::SetG, r_last, list_base);
                self.mark_label(done_lbl);
                self.regs.free_to(mark);
                Ok(())
            }
            ListMethod::Remove => {
                let [Expr { kind: ExprKind::Name(NameRef::Ident(var_id)), .. }] = call.args.as_slice() else {
                    panic!("compiler bug: remove takes loop variable");
                };
                let key = list_place_key(base);
                let info = self
                    .loops
                    .iter()
                    .rev()
                    .filter_map(|l| l.list_info.as_ref())
                    .find(|i| i.var_name == var_id.name && i.state_list_key == key)
                    .expect("compiler bug: enclosing list loop exists")
                    .clone();
                self.emit_list_mark_removed(&info)
            }
        }
    }
}

fn opt_entry<'e>(opt_arg: Option<&'e Expr>, name: &str) -> Option<&'e Expr> {
    let ExprKind::Record(entries) = &opt_arg?.kind else {
        return None;
    };
    entries.iter().find_map(|(k, v)| (k.name == name).then_some(v))
}

impl<'m, 'c, 'a> FnBuilder<'m, 'c, 'a> {
    /// Loads the module's index of the `draw.shade` target `f` names into `dst`.
    fn load_shade_id(&mut self, dst: u8, f: &Expr) {
        let ExprKind::Name(NameRef::Ident(name)) = &f.kind else {
            panic!("compiler bug: RefFn is Ident");
        };
        let Some(Global::Fn(fidx)) = self.mcx.ch.globals.names.get(&name.name).copied() else {
            panic!("compiler bug: unknown shade fn");
        };
        let id = self.mcx.shade_targets.iter().position(|&t| t == fidx).expect("registered shade target");
        self.load_int(dst, id as i16);
    }

    fn emit_default_ink(&mut self, dst: u8) -> Result<(), CompileError> {
        if self.mcx.policy.granted.contains(Cap::Kit) {
            let ink = host_abi::lookup_kit("ink").expect("kit.ink exists");
            self.emit_ext(abc(Op::Host, dst, ink.cap as u8, 0), ext(ink.fn_id, 4));
        } else {
            self.load_int(dst, 0);
            self.load_int(dst + 1, 0);
            self.load_int(dst + 2, 0);
            self.load_int(dst + 3, 1);
        }
        Ok(())
    }

    fn emit_draw_with_baseline(&mut self, base: u8, op_byte: u8, baseline_opt: Option<&Expr>) -> Result<(), CompileError> {
        let Some(b_expr) = baseline_opt else {
            self.emit_abc(Op::Draw, base, op_byte, 0); // 0 = alphabetic
            return Ok(());
        };
        if let ExprKind::Str(s) = &b_expr.kind {
            let flags = match s.as_str() {
                "alphabetic" => 0,
                "middle" => 1,
                "top" => 2,
                _ => 0,
            };
            self.emit_abc(Op::Draw, base, op_byte, flags);
            return Ok(());
        }
        let baseline_ty = crate::check::sig::enum_type(BASELINE);
        let mark = self.regs.mark();
        let scratch = self.regs.alloc(3)?;
        let (r_val, r_ord, r_cmp) = (scratch, scratch + 1, scratch + 2);
        self.compile_expr_coerced(b_expr, r_val, &baseline_ty)?;
        let mid_lbl = self.new_label();
        let alpha_lbl = self.new_label();
        let end_lbl = self.new_label();
        // BASELINE = ["top"(0), "middle"(1), "alphabetic"(2)] -> MDL1 flags: 0=alpha, 1=mid, 2=top
        self.load_int(r_ord, 0);
        self.emit_abc(Op::Eq, r_cmp, r_val, r_ord);
        self.emit_jf(r_cmp, mid_lbl);
        self.emit_abc(Op::Draw, base, op_byte, 2);
        self.emit_jmp(end_lbl);

        self.mark_label(mid_lbl);
        self.load_int(r_ord, 1);
        self.emit_abc(Op::Eq, r_cmp, r_val, r_ord);
        self.emit_jf(r_cmp, alpha_lbl);
        self.emit_abc(Op::Draw, base, op_byte, 1);
        self.emit_jmp(end_lbl);

        self.mark_label(alpha_lbl);
        self.emit_abc(Op::Draw, base, op_byte, 0);
        self.mark_label(end_lbl);
        self.regs.free_to(mark);
        Ok(())
    }

    fn compile_host_call(
        &mut self,
        h: &'static HostFn,
        call: &Call,
        dst: Option<u8>,
    ) -> Result<(), CompileError> {
        if h.ns == Ns::Timer {
            return self.compile_timer_call(h, call, dst);
        }
        if h.ns == Ns::Particles {
            return self.compile_pool_call(h, call);
        }
        let abi = host_abi::lookup_fn(h).expect("non-Draws HostFn in ABI");
        let span = u32::from(abi.args.max(abi.rets)).max(1);
        let mark = self.regs.mark();
        let base = self.regs.alloc(span)?;
        let mut off = 0u8;
        let mut synth_slot = None;
        for (i, decl) in h.args.iter().enumerate() {
            match decl {
                crate::check::sig::Arg::Val(_, crate::check::sig::Ty::HapticPattern) => {
                    let fx_idx = self.mcx.haptic_pattern_map[&call.id];
                    self.load_int(base + off, i16::from(fx_idx));
                    off += 1;
                }
                crate::check::sig::Arg::Val(_, ty) => {
                    let want = ty.to_type();
                    self.compile_expr_coerced(&call.args[i], base + off, &want)?;
                    off += want.slots() as u8;
                }
                crate::check::sig::Arg::Opts(fields) => {
                    let opt_arg = call.args.get(i);
                    for f in *fields {
                        let want = f.ty.to_type();
                        if let Some(val_expr) = opt_entry(opt_arg, f.name) {
                            self.compile_expr_coerced(val_expr, base + off, &want)?;
                        } else {
                            match (h.name, f.name) {
                                ("level", "sharp") => self.load_num(base + off, 0.5)?,
                                ("play" | "note" | "synth" | "synthSeed", "gain") => self.load_int(base + off, 1),
                                ("note", "scale" | "voice" | "octave") | ("synth" | "synthSeed", "pitch") => {
                                    self.load_int(base + off, 0)
                                }
                                ("textMetrics", "size") => self.load_int(base + off, 14),
                                ("textMetrics", "lineHeight") => self.load_num(base + off, 1.25)?,
                                ("textMetrics", "weight") => self.load_int(base + off, 0),
                                _ => self.emit_zero_ty(base + off, &want)?,
                            }
                        }
                        off += want.slots() as u8;
                    }
                }
                crate::check::sig::Arg::ConstSynth(_) => {
                    synth_slot = Some(base + off);
                    off += 1;
                }
                crate::check::sig::Arg::RefSprite(_) | crate::check::sig::Arg::RefFn(_) | crate::check::sig::Arg::RefEdge(_) => {
                    unreachable!("non-Draws HostFn has no Ref arg")
                }
            }
        }
        debug_assert_eq!(off, abi.args);
        // Verifier rule 8: the `fx_table` index is loaded immediately before `HOST`.
        if let Some(slot) = synth_slot {
            self.load_int(slot, self.mcx.synth_fx_indices[&call.id] as i16);
        }
        self.emit_ext(
            abc(Op::Host, base, abi.cap as u8, abi.args),
            ext(abi.fn_id, u16::from(abi.rets)),
        );
        if let Some(out) = dst {
            self.emit_copy(out, base, u32::from(abi.rets));
        }
        self.regs.free_to(mark);
        Ok(())
    }

    fn compile_draw_path(&mut self, call: &Call, body: &Block) -> Result<FlowEnd, CompileError> {
        let mark = self.regs.mark();
        let opt = call.args.get(1);
        let has_to = opt_entry(opt, "to").is_some();
        let sub = if has_to { PATH_DRAW_BEGIN_GRAD } else { PATH_DRAW_BEGIN_SOLID };
        let arity = if has_to { 16u32 } else { 11u32 };
        let base = self.regs.alloc(arity)?;

        self.compile_expr_coerced(&call.args[0], base, &Type::Color)?;
        if let Some(w) = opt_entry(opt, "width") {
            self.compile_expr_coerced(w, base + 4, &Type::Num)?;
        } else {
            self.load_int(base + 4, 0);
        }
        if let Some(fill) = opt_entry(opt, "fill") {
            self.compile_expr_coerced(fill, base + 5, &crate::check::sig::enum_type(PATH_FILL))?;
        } else {
            self.load_int(base + 5, 0);
        }
        if let Some(cap) = opt_entry(opt, "cap") {
            self.compile_expr_coerced(cap, base + 6, &crate::check::sig::enum_type(PATH_CAP))?;
        } else {
            self.load_int(base + 6, 0);
        }
        if let Some(join) = opt_entry(opt, "join") {
            self.compile_expr_coerced(join, base + 7, &crate::check::sig::enum_type(PATH_JOIN))?;
        } else {
            self.load_int(base + 7, 0);
        }
        if let Some(miter) = opt_entry(opt, "miter") {
            self.compile_expr_coerced(miter, base + 8, &Type::Num)?;
        } else {
            self.load_int(base + 8, 4);
        }
        if let Some(dash) = opt_entry(opt, "dash") {
            self.compile_expr_coerced(dash, base + 9, &Type::Vec(VecDim::D2))?;
        } else {
            self.load_int(base + 9, 0);
            self.load_int(base + 10, 0);
        }
        if let Some(to) = opt_entry(opt, "to") {
            self.compile_expr_coerced(to, base + 11, &Type::Color)?;
            if let Some(angle) = opt_entry(opt, "angle") {
                self.compile_expr_coerced(angle, base + 15, &Type::Num)?;
            } else {
                self.load_int(base + 15, 0);
            }
        }
        self.emit_abc(Op::Draw, base, crate::drawlist::OP_PATH_EX, sub);
        self.regs.free_to(mark);

        let prev = self.path_loop_mark.replace(self.loops.len());
        let flow = self.compile_block(body)?;
        self.path_loop_mark = prev;
        if flow == FlowEnd::Fallthrough {
            self.emit_abc(Op::Draw, 0, crate::drawlist::OP_PATH_EX, PATH_DRAW_END);
        }
        Ok(flow)
    }

    fn compile_path_verb(&mut self, h: &'static HostFn, call: &Call) -> Result<(), CompileError> {
        let mark = self.regs.mark();
        let (sub, argc): (u8, usize) = match h.name {
            "move" => (PATH_DRAW_MOVE, 2),
            "line" => (PATH_DRAW_LINE, 2),
            "quad" => (PATH_DRAW_QUAD, 4),
            "cubic" => (PATH_DRAW_CUBIC, 6),
            "close" => (PATH_DRAW_CLOSE, 0),
            other => panic!("compiler bug: unknown path verb `{other}`"),
        };
        if argc == 0 {
            self.emit_abc(Op::Draw, 0, crate::drawlist::OP_PATH_EX, sub);
        } else {
            let base = self.regs.alloc(argc as u32)?;
            for i in 0..argc {
                self.compile_expr_coerced(&call.args[i], base + i as u8, &Type::Num)?;
            }
            self.emit_abc(Op::Draw, base, crate::drawlist::OP_PATH_EX, sub);
        }
        self.regs.free_to(mark);
        Ok(())
    }

    fn compile_draw_call(&mut self, h: &'static HostFn, call: &Call) -> Result<(), CompileError> {
        let mark = self.regs.mark();
        match h.name {
            "push" => self.emit_abc(Op::Draw, 0, 0x10, 0),
            "pop" => self.emit_abc(Op::Draw, 0, 0x11, 0),
            "clear" => {
                let base = self.regs.alloc(4)?;
                self.compile_expr_coerced(&call.args[0], base, &Type::Color)?;
                self.emit_abc(Op::Draw, base, 0x01, 0);
            }
            "rect" | "rrect" | "circle" | "ellipse" | "tri" => {
                let (op_byte, pos_args): (u8, usize) = match h.name {
                    "rect" => (0x02, 5),
                    "rrect" => (0x03, 6),
                    "circle" => (0x04, 4),
                    "ellipse" => (0x05, 5),
                    "tri" => (0x07, 7),
                    _ => unreachable!(),
                };
                let opt = call.args.get(pos_args);
                let has_outline = opt_entry(opt, "outline").is_some();
                let has_to = opt_entry(opt, "to").is_some();
                let flags = u8::from(has_outline) | (u8::from(has_to) << 1);
                let total = draw_total_arity(op_byte, flags).expect("valid shape arity");
                let base = self.regs.alloc(total)?;
                let mut off = 0u8;
                for i in 0..pos_args - 1 {
                    self.compile_expr_coerced(&call.args[i], base + off, &Type::Num)?;
                    off += 1;
                }
                self.compile_expr_coerced(&call.args[pos_args - 1], base + off, &Type::Color)?;
                off += 4;
                if let Some(out_e) = opt_entry(opt, "outline") {
                    self.compile_expr_coerced(out_e, base + off, &Type::Num)?;
                    off += 1;
                }
                if let Some(to_e) = opt_entry(opt, "to") {
                    self.compile_expr_coerced(to_e, base + off, &Type::Color)?;
                    off += 4;
                    if let Some(ang_e) = opt_entry(opt, "angle") {
                        self.compile_expr_coerced(ang_e, base + off, &Type::Num)?;
                    } else {
                        self.load_num(base + off, std::f64::consts::FRAC_PI_2)?;
                    }
                    off += 1;
                } else if let Some(ang_e) = opt_entry(opt, "angle") {
                    let tmp = self.regs.alloc(1)?;
                    self.compile_expr_coerced(ang_e, tmp, &Type::Num)?;
                }
                debug_assert_eq!(u32::from(off), total);
                self.emit_abc(Op::Draw, base, op_byte, flags);
            }
            "poly" => {
                let pts_ty = self.mcx.ch.ty(call.args[0].id).expect("poly pts ty").clone();
                let Type::Array(_, n) = pts_ty else {
                    panic!("compiler bug: poly points is Array");
                };
                let base = self.regs.alloc(2 * n + 4)?;
                self.compile_expr_into(&call.args[0], base)?;
                self.compile_expr_coerced(&call.args[1], base + (2 * n) as u8, &Type::Color)?;
                if let Some(ExprKind::Record(entries)) = call.args.get(2).map(|a| &a.kind) {
                    for (_, v) in entries {
                        let vty = self.mcx.ch.ty(v.id).expect("opt ty").clone();
                        let tmp = self.regs.alloc(vty.slots())?;
                        self.compile_expr_into(v, tmp)?;
                    }
                }
                if n >= 3 {
                    self.emit_abc(Op::Draw, base, 0x08, n as u8);
                }
            }
            "line" | "arc" => {
                let (op_byte, geom_n): (u8, usize) = if h.name == "line" { (0x06, 4) } else { (0x09, 5) };
                let base = self.regs.alloc(geom_n as u32 + 5)?;
                for i in 0..geom_n {
                    self.compile_expr_coerced(&call.args[i], base + i as u8, &Type::Num)?;
                }
                self.compile_expr_coerced(&call.args[geom_n], base + geom_n as u8 + 1, &Type::Color)?;
                if let Some(w_e) = opt_entry(call.args.get(geom_n + 1), "width") {
                    self.compile_expr_coerced(w_e, base + geom_n as u8, &Type::Num)?;
                } else {
                    self.load_int(base + geom_n as u8, 1);
                }
                self.emit_abc(Op::Draw, base, op_byte, 0);
            }
            "text" | "number" => {
                let base = self.regs.alloc(14)?;
                if h.name == "text" {
                    self.compile_expr_coerced(&call.args[0], base + 9, &Type::Text)?;
                } else {
                    self.load_str(base + 9, "{}")?;
                    self.compile_expr_coerced(&call.args[0], base + 10, &Type::Num)?;
                    for i in 11..14 {
                        self.load_int(base + i, 0);
                    }
                }
                self.compile_expr_coerced(&call.args[1], base, &Type::Num)?;
                self.compile_expr_coerced(&call.args[2], base + 1, &Type::Num)?;
                let opt = call.args.get(3);
                if let Some(s_e) = opt_entry(opt, "size") {
                    self.compile_expr_coerced(s_e, base + 2, &Type::Num)?;
                } else {
                    self.load_int(base + 2, 12);
                }
                if let Some(c_e) = opt_entry(opt, "color") {
                    self.compile_expr_coerced(c_e, base + 3, &Type::Color)?;
                } else {
                    self.emit_default_ink(base + 3)?;
                }
                if let Some(a_e) = opt_entry(opt, "align") {
                    self.compile_expr_coerced(a_e, base + 7, &crate::check::sig::enum_type(ALIGN))?;
                } else {
                    self.load_int(base + 7, 0);
                }
                if let Some(w_e) = opt_entry(opt, "weight") {
                    self.compile_expr_coerced(w_e, base + 8, &crate::check::sig::enum_type(WEIGHT))?;
                } else {
                    self.load_int(base + 8, 0);
                }
                self.emit_draw_with_baseline(base, 0x0A, opt_entry(opt, "baseline"))?;
            }
            "textBox" => {
                let opt = call.args.get(5);
                let span_items: &[Expr] = match opt_entry(opt, "spans").map(|e| &e.kind) {
                    Some(ExprKind::Array(items)) => items.as_slice(),
                    _ => &[],
                };
                let span_n = span_items.len().min(crate::limits::TEXT_BOX_SPANS);
                let base = self.regs.alloc(20 + 8 * (span_n as u32))?;
                // x, y, w, h
                for i in 0..4 {
                    self.compile_expr_coerced(&call.args[1 + i], base + i as u8, &Type::Num)?;
                }
                if let Some(s_e) = opt_entry(opt, "size") {
                    self.compile_expr_coerced(s_e, base + 4, &Type::Num)?;
                } else {
                    self.load_int(base + 4, 14);
                }
                if let Some(lh_e) = opt_entry(opt, "lineHeight") {
                    self.compile_expr_coerced(lh_e, base + 5, &Type::Num)?;
                } else {
                    self.load_num(base + 5, 1.25)?;
                }
                if let Some(c_e) = opt_entry(opt, "color") {
                    self.compile_expr_coerced(c_e, base + 6, &Type::Color)?;
                } else {
                    self.emit_default_ink(base + 6)?;
                }
                if let Some(w_e) = opt_entry(opt, "weight") {
                    self.compile_expr_coerced(w_e, base + 10, &crate::check::sig::enum_type(WEIGHT))?;
                } else {
                    self.load_int(base + 10, 0);
                }
                if let Some(a_e) = opt_entry(opt, "align") {
                    self.compile_expr_coerced(a_e, base + 11, &crate::check::sig::enum_type(TEXT_BOX_ALIGN))?;
                } else {
                    self.load_int(base + 11, 0);
                }
                if let Some(va_e) = opt_entry(opt, "valign") {
                    self.compile_expr_coerced(va_e, base + 12, &crate::check::sig::enum_type(VALIGN))?;
                } else {
                    self.load_int(base + 12, 0);
                }
                if let Some(ov_e) = opt_entry(opt, "overflow") {
                    self.compile_expr_coerced(ov_e, base + 13, &crate::check::sig::enum_type(OVERFLOW))?;
                } else {
                    self.load_int(base + 13, 0);
                }
                if let Some(ml_e) = opt_entry(opt, "maxLines") {
                    self.compile_expr_coerced(ml_e, base + 14, &Type::Num)?;
                } else {
                    self.load_int(base + 14, crate::limits::TEXT_BOX_LINES as i16);
                }
                self.compile_expr_coerced(&call.args[0], base + 15, &Type::Text)?;
                for (si, item) in span_items.iter().take(span_n).enumerate() {
                    let sb = base + 20 + 8 * (si as u8);
                    let s_opt = Some(item);
                    if let Some(fe) = opt_entry(s_opt, "from") {
                        self.compile_expr_coerced(fe, sb, &Type::Num)?;
                    } else {
                        self.load_int(sb, 0);
                    }
                    if let Some(te) = opt_entry(s_opt, "to") {
                        self.compile_expr_coerced(te, sb + 1, &Type::Num)?;
                    } else {
                        self.load_int(sb + 1, 0);
                    }
                    if let Some(ce) = opt_entry(s_opt, "color") {
                        self.compile_expr_coerced(ce, sb + 2, &Type::Color)?;
                    } else {
                        self.emit_copy(sb + 2, base + 6, 4);
                    }
                    if let Some(we) = opt_entry(s_opt, "weight") {
                        self.compile_expr_coerced(we, sb + 6, &crate::check::sig::enum_type(WEIGHT))?;
                    } else {
                        self.emit_mov(sb + 6, base + 10);
                    }
                    self.load_int(sb + 7, 0);
                    for (fname, bit) in [("italic", 1i16), ("underline", 2i16), ("strike", 4i16)] {
                        if let Some(be) = opt_entry(s_opt, fname) {
                            let sm = self.regs.mark();
                            let r_flag = self.regs.alloc(1)?;
                            self.compile_expr_coerced(be, r_flag, &Type::Bool)?;
                            if bit != 1 {
                                let r_bit = self.regs.alloc(1)?;
                                self.load_int(r_bit, bit);
                                self.emit_abc(Op::Mul, r_flag, r_flag, r_bit);
                            }
                            self.emit_abc(Op::Add, sb + 7, sb + 7, r_flag);
                            self.regs.free_to(sm);
                        }
                    }
                }
                self.emit_abc(Op::Draw, base, 0x4C, span_n as u8);
            }
            "sprite" => {
                let base = self.regs.alloc(6)?;
                let ExprKind::Name(NameRef::Ident(sname)) = &call.args[0].kind else {
                    panic!("compiler bug: RefSprite is Ident");
                };
                let Some(Global::Sprite(sidx)) = self.mcx.ch.globals.names.get(&sname.name).copied() else {
                    panic!("compiler bug: unknown sprite");
                };
                self.load_int(base, sidx as i16);
                self.compile_expr_coerced(&call.args[1], base + 2, &Type::Num)?;
                self.compile_expr_coerced(&call.args[2], base + 3, &Type::Num)?;
                let opt = call.args.get(3);
                if let Some(f_e) = opt_entry(opt, "flipX") {
                    self.compile_expr_coerced(f_e, base + 1, &Type::Bool)?;
                } else {
                    self.load_int(base + 1, 0);
                }
                if let Some(sc_e) = opt_entry(opt, "scale") {
                    self.compile_expr_coerced(sc_e, base + 4, &Type::Num)?;
                } else {
                    self.load_int(base + 4, 1);
                }
                if let Some(r_e) = opt_entry(opt, "rot") {
                    self.compile_expr_coerced(r_e, base + 5, &Type::Num)?;
                } else {
                    self.load_int(base + 5, 0);
                }
                self.emit_abc(Op::Draw, base, 0x0B, 0);
            }
            "cat" => {
                let base = self.regs.alloc(7)?;
                self.compile_expr_coerced(&call.args[0], base, &crate::check::sig::enum_type(CAT))?;
                self.compile_expr_coerced(&call.args[1], base + 1, &crate::check::sig::enum_type(POSE))?;
                self.compile_expr_coerced(&call.args[2], base + 3, &Type::Num)?;
                self.compile_expr_coerced(&call.args[3], base + 4, &Type::Num)?;
                self.compile_expr_coerced(&call.args[4], base + 5, &Type::Num)?;
                let opt = call.args.get(5);
                if let Some(f_e) = opt_entry(opt, "flipX") {
                    self.compile_expr_coerced(f_e, base + 2, &Type::Bool)?;
                } else {
                    self.load_int(base + 2, 0);
                }
                if let Some(r_e) = opt_entry(opt, "rot") {
                    self.compile_expr_coerced(r_e, base + 6, &Type::Num)?;
                } else {
                    self.load_int(base + 6, 0);
                }
                self.emit_abc(Op::Draw, base, 0x0C, 0);
            }
            "glyphRow" => {
                let base = self.regs.alloc(16)?;
                let opt = call.args.get(4);
                self.compile_expr_coerced(&call.args[0], base, &crate::check::sig::enum_type(ZJ_POOL))?;
                for (i, arg) in call.args[1..4].iter().enumerate() {
                    self.compile_expr_coerced(arg, base + 1 + i as u8, &Type::Num)?;
                }
                // step defaults to the size: glyphs side by side.
                match opt_entry(opt, "size") {
                    Some(e) => self.compile_expr_coerced(e, base + 5, &Type::Num)?,
                    None => self.load_int(base + 5, 12),
                }
                match opt_entry(opt, "step") {
                    Some(e) => self.compile_expr_coerced(e, base + 4, &Type::Num)?,
                    None => self.emit_abc(Op::Mov, base + 4, base + 5, 0),
                }
                match opt_entry(opt, "color") {
                    Some(e) => self.compile_expr_coerced(e, base + 6, &Type::Color)?,
                    None => self.emit_default_ink(base + 6)?,
                }
                match opt_entry(opt, "halo") {
                    Some(e) => self.compile_expr_coerced(e, base + 10, &Type::Color)?,
                    None => self.load_color(base + 10, 0)?,
                }
                for (name, at) in [("seed", 14u8), ("jitter", 15)] {
                    match opt_entry(opt, name) {
                        Some(e) => self.compile_expr_coerced(e, base + at, &Type::Num)?,
                        None => self.load_int(base + at, 0),
                    }
                }
                self.emit_abc(Op::Draw, base, 0x45, 0);
            }
            "zjCat" | "zjStamp" => {
                let cat = h.name == "zjCat";
                let base = self.regs.alloc(if cat { 17 } else { 18 })?;
                let opt = call.args.get(if cat { 5 } else { 3 });
                let mut at = 0u8;
                if cat {
                    self.compile_expr_coerced(&call.args[0], base, &crate::check::sig::enum_type(CAT))?;
                    self.compile_expr_coerced(&call.args[1], base + 1, &crate::check::sig::enum_type(ZJ_POSE))?;
                    self.compile_expr_coerced(&call.args[2], base + 2, &crate::check::sig::enum_type(ZJ_FACE))?;
                    at += 3;
                } else {
                    self.compile_expr_coerced(&call.args[0], base, &crate::check::sig::enum_type(ZJ_STAMP))?;
                    at += 1;
                }
                let flags: &[&str] = if cat { &["flipX", "suit"] } else { &["flipX"] };
                for f in flags {
                    match opt_entry(opt, f) {
                        Some(e) => self.compile_expr_coerced(e, base + at, &Type::Bool)?,
                        None => self.load_int(base + at, 0),
                    }
                    at += 1;
                }
                let (cx_e, cy_e) = if cat { (&call.args[3], &call.args[4]) } else { (&call.args[1], &call.args[2]) };
                self.compile_expr_coerced(cx_e, base + at, &Type::Num)?;
                self.compile_expr_coerced(cy_e, base + at + 1, &Type::Num)?;
                match opt_entry(opt, "scale") {
                    Some(e) => self.compile_expr_coerced(e, base + at + 2, &Type::Num)?,
                    None => self.load_int(base + at + 2, 1),
                }
                match opt_entry(opt, "rot") {
                    Some(e) => self.compile_expr_coerced(e, base + at + 3, &Type::Num)?,
                    None => self.load_int(base + at + 3, 0),
                }
                at += 4;
                let ink = crate::zj::colour("ink").expect("zj.ink");
                let red = crate::zj::colour("red").expect("zj.red");
                let colours: &[(&str, u32)] =
                    if cat { &[("ink", ink), ("red", red)] } else { &[("ink", ink), ("red", red), ("window", 0)] };
                for &(f, default) in colours {
                    match opt_entry(opt, f) {
                        Some(e) => self.compile_expr_coerced(e, base + at, &Type::Color)?,
                        None => self.load_color(base + at, default)?,
                    }
                    at += 4;
                }
                self.emit_abc(Op::Draw, base, 0x46, u8::from(!cat));
            }
            "icon" => {
                let base = self.regs.alloc(9)?;
                self.compile_expr_coerced(&call.args[0], base, &crate::check::sig::enum_type(ICON))?;
                self.load_int(base + 1, 0);
                self.compile_expr_coerced(&call.args[1], base + 2, &Type::Num)?;
                self.compile_expr_coerced(&call.args[2], base + 3, &Type::Num)?;
                self.compile_expr_coerced(&call.args[3], base + 4, &Type::Num)?;
                self.compile_expr_coerced(&call.args[4], base + 5, &Type::Color)?;
                self.emit_abc(Op::Draw, base, 0x0D, 0);
            }
            "image" => {
                let base = self.regs.alloc(13)?;
                let opt = call.args.get(5);
                self.compile_expr_coerced(&call.args[0], base, &Type::Image)?;
                if let Some(fit_e) = opt_entry(opt, "fit") {
                    self.compile_expr_coerced(fit_e, base + 1, &crate::check::sig::enum_type(IMAGE_FIT))?;
                } else {
                    self.load_int(base + 1, 0);
                }
                if let Some(samp_e) = opt_entry(opt, "sampling") {
                    self.compile_expr_coerced(
                        samp_e,
                        base + 2,
                        &crate::check::sig::enum_type(IMAGE_SAMPLING),
                    )?;
                } else {
                    self.load_int(base + 2, 0);
                }
                for i in 0..4 {
                    self.compile_expr_coerced(&call.args[1 + i], base + 3 + i as u8, &Type::Num)?;
                }
                if let Some(src_e) = opt_entry(opt, "src") {
                    self.compile_expr_coerced(src_e, base + 7, &Type::Vec(VecDim::D4))?;
                } else {
                    self.load_int(base + 7, 0);
                    self.load_int(base + 8, 0);
                    self.load_int(base + 9, 1);
                    self.load_int(base + 10, 1);
                }
                if let Some(a_e) = opt_entry(opt, "alpha") {
                    self.compile_expr_coerced(a_e, base + 11, &Type::Num)?;
                } else {
                    self.load_int(base + 11, 1);
                }
                if let Some(r_e) = opt_entry(opt, "radius") {
                    self.compile_expr_coerced(r_e, base + 12, &Type::Num)?;
                } else {
                    self.load_int(base + 12, 0);
                }
                self.emit_abc(Op::Draw, base, crate::drawlist::OP_IMAGE, 0);
            }
            "shade" => {
                let base = self.regs.alloc(5)?;
                self.load_shade_id(base, &call.args[4]);
                for i in 0..4 {
                    self.compile_expr_coerced(&call.args[i], base + 1 + i as u8, &Type::Num)?;
                }
                self.emit_abc(Op::Draw, base, 0x0E, 0);
            }
            "shadeShape" => {
                let base = self.regs.alloc(15)?;
                let opt = call.args.get(5);
                self.load_shade_id(base, &call.args[4]);
                if let Some(shape) = opt_entry(opt, "shape") {
                    self.compile_expr_coerced(shape, base + 1, &crate::check::sig::enum_type(crate::check::sig::enums::OUTLINE))?;
                } else {
                    self.load_int(base + 1, ShapeKind::Squircle as i16);
                }
                for i in 0..4 {
                    self.compile_expr_coerced(&call.args[i], base + 2 + i as u8, &Type::Num)?;
                }
                if let Some(r) = opt_entry(opt, "r") {
                    self.compile_expr_coerced(r, base + 6, &Type::Num)?;
                } else {
                    self.load_int(base + 6, 0);
                }
                if let Some(data) = opt_entry(opt, "data") {
                    self.compile_expr_coerced(data, base + 7, &Type::Vec(VecDim::D4))?;
                } else {
                    (0..4).for_each(|i| self.load_int(base + 7 + i, 0));
                }
                if let Some(tint) = opt_entry(opt, "tint") {
                    self.compile_expr_coerced(tint, base + 11, &Type::Color)?;
                } else {
                    (0..4).for_each(|i| self.load_int(base + 11 + i, 1));
                }
                self.emit_abc(Op::Draw, base, crate::drawlist::OP_SHADE_RECT, 0);
            }
            "translate" => {
                let base = self.regs.alloc(6)?;
                self.load_int(base, 1);
                self.load_int(base + 1, 0);
                self.load_int(base + 2, 0);
                self.load_int(base + 3, 1);
                self.compile_expr_coerced(&call.args[0], base + 4, &Type::Num)?;
                self.compile_expr_coerced(&call.args[1], base + 5, &Type::Num)?;
                self.emit_abc(Op::Draw, base, 0x12, 0);
            }
            "scale" => {
                let base = self.regs.alloc(6)?;
                self.compile_expr_coerced(&call.args[0], base, &Type::Num)?;
                self.load_int(base + 1, 0);
                self.load_int(base + 2, 0);
                self.compile_expr_coerced(&call.args[1], base + 3, &Type::Num)?;
                self.load_int(base + 4, 0);
                self.load_int(base + 5, 0);
                self.emit_abc(Op::Draw, base, 0x12, 0);
            }
            "rotate" => {
                let base = self.regs.alloc(6)?;
                let r_ang = self.regs.alloc(1)?;
                self.compile_expr_coerced(&call.args[0], r_ang, &Type::Num)?;
                self.emit_abc(Op::Math, base, r_ang, 6); // cos
                self.emit_abc(Op::Math, base + 1, r_ang, 5); // sin
                self.emit_abc(Op::Neg, base + 2, base + 1, 0); // -sin
                self.emit_mov(base + 3, base); // cos
                self.load_int(base + 4, 0);
                self.load_int(base + 5, 0);
                self.emit_abc(Op::Draw, base, 0x12, 0);
            }
            "alpha" => {
                let base = self.regs.alloc(1)?;
                self.compile_expr_coerced(&call.args[0], base, &Type::Num)?;
                self.emit_abc(Op::Draw, base, 0x13, 0);
            }
            "clip" => {
                let base = self.regs.alloc(4)?;
                for i in 0..4 {
                    self.compile_expr_coerced(&call.args[i], base + i as u8, &Type::Num)?;
                }
                self.emit_abc(Op::Draw, base, 0x14, 0);
            }
            // G-06: draw.blend(mode) -> DRAW 0x47 (BLEND_MODE)
            "blend" => {
                let base = self.regs.alloc(1)?;
                self.compile_expr_coerced(
                    &call.args[0],
                    base,
                    &crate::check::sig::enum_type(BLEND_MODE),
                )?;
                self.emit_abc(Op::Draw, base, 0x47, 0);
            }
            // G-07: draw.particles(pool, opts) -> DRAWPX 0x4F.
            "particles" => {
                let (list, cap) = self.pool_place(&call.args[0])?;
                // A pool of capacity 0 never holds a particle.
                if cap > 0 {
                    let base = self.regs.alloc(PARTICLE_ARGS)?;
                    let opt = call.args.get(1);
                    let sprite = opt_entry(opt, "shape").and_then(|e| match &e.kind {
                        ExprKind::Name(NameRef::Ident(id)) => match self.mcx.ch.globals.names.get(&id.name) {
                            // The checker types a sprite shape `Unit` (`Res::None`); a local of that name is `Res::Local`.
                            Some(Global::Sprite(i)) if matches!(self.mcx.ch.res(e.id), None | Some(Res::None)) => Some(*i),
                            _ => None,
                        },
                        _ => None,
                    });
                    if let Some(index) = sprite {
                        self.load_int(base, 2);
                        self.load_int(base + 1, index as i16);
                    } else {
                        if let Some(e) = opt_entry(opt, "shape") {
                            self.compile_expr_coerced(e, base, &crate::check::sig::enum_type(PARTICLE_SHAPE))?;
                        } else {
                            self.load_int(base, 0);
                        }
                        self.load_int(base + 1, 0);
                    }
                    if let Some(e) = opt_entry(opt, "color") {
                        self.compile_expr_coerced(e, base + 2, &Type::Color)?;
                    } else {
                        self.emit_default_ink(base + 2)?;
                    }
                    if let Some(e) = opt_entry(opt, "to") {
                        self.compile_expr_coerced(e, base + 6, &Type::Color)?;
                    } else {
                        self.emit_copy(base + 6, base + 2, 4);
                    }
                    if let Some(e) = opt_entry(opt, "blend") {
                        self.compile_expr_coerced(e, base + 10, &crate::check::sig::enum_type(BLEND_MODE))?;
                    } else {
                        self.load_int(base + 10, -1);
                    }
                    self.emit_ext(abc(Op::DrawPool, base, OP_PARTICLES, 0), ext(list, cap));
                }
            }
            "clock" | "timer" => {
                let is_clock = h.name == "clock";
                let op_byte = if is_clock { 0x20 } else { 0x21 };
                let base = self.regs.alloc(10)?;
                self.compile_expr_coerced(&call.args[0], base, &Type::Num)?;
                self.compile_expr_coerced(&call.args[1], base + 1, &Type::Num)?;
                let opt = call.args.get(2);
                if let Some(s_e) = opt_entry(opt, "size") {
                    self.compile_expr_coerced(s_e, base + 2, &Type::Num)?;
                } else {
                    self.load_int(base + 2, 12);
                }
                if let Some(c_e) = opt_entry(opt, "color") {
                    self.compile_expr_coerced(c_e, base + 3, &Type::Color)?;
                } else {
                    self.emit_default_ink(base + 3)?;
                }
                if is_clock {
                    if let Some(f_e) = opt_entry(opt, "format") {
                        self.compile_expr_coerced(f_e, base + 7, &crate::check::sig::enum_type(CLOCK_FORMAT))?;
                    } else {
                        self.load_int(base + 7, 0);
                    }
                } else if let Some(u_e) = opt_entry(opt, "until") {
                    self.compile_expr_coerced(u_e, base + 7, &Type::Num)?;
                } else {
                    self.load_int(base + 7, 0);
                }
                if let Some(a_e) = opt_entry(opt, "align") {
                    self.compile_expr_coerced(a_e, base + 8, &crate::check::sig::enum_type(ALIGN))?;
                } else {
                    self.load_int(base + 8, 0);
                }
                if let Some(w_e) = opt_entry(opt, "weight") {
                    self.compile_expr_coerced(w_e, base + 9, &crate::check::sig::enum_type(WEIGHT))?;
                } else {
                    self.load_int(base + 9, 0);
                }
                self.emit_draw_with_baseline(base, op_byte, opt_entry(opt, "baseline"))?;
            }
            "progress" => {
                let base = self.regs.alloc(10)?;
                for i in 0..4 {
                    self.compile_expr_coerced(&call.args[i], base + i as u8, &Type::Num)?;
                }
                self.compile_expr_coerced(&call.args[4], base + 4, &Type::Color)?;
                let opt = call.args.get(5);
                if let Some(f_e) = opt_entry(opt, "from") {
                    self.compile_expr_coerced(f_e, base + 8, &Type::Num)?;
                } else {
                    self.load_int(base + 8, 0);
                }
                if let Some(u_e) = opt_entry(opt, "until") {
                    self.compile_expr_coerced(u_e, base + 9, &Type::Num)?;
                } else {
                    self.load_int(base + 9, 0);
                }
                self.emit_abc(Op::Draw, base, 0x22, 0);
            }
            "a11y" => {
                let base = self.regs.alloc(7)?;
                self.compile_expr_coerced(&call.args[0], base, &Type::Text)?;
                if let Some(v_e) = opt_entry(call.args.get(1), "value") {
                    self.load_int(base + 5, 1);
                    self.compile_expr_coerced(v_e, base + 6, &Type::Num)?;
                } else {
                    self.load_int(base + 5, 0);
                    self.load_int(base + 6, 0);
                }
                self.emit_abc(Op::Draw, base, 0x30, 0);
            }
            _ => {
                self.regs.free_to(mark);
                return Err(CompileError::UnsupportedDraw { name: h.name, span: call.callee.span });
            }
        }
        self.regs.free_to(mark);
        Ok(())
    }
}

impl<'m, 'c, 'a> FnBuilder<'m, 'c, 'a> {
    fn emit_clamp01(&mut self, dst: u8, src: u8) {
        let mark = self.regs.mark();
        let r0 = self.regs.alloc(1).expect("clamp scratch");
        let r1 = self.regs.alloc(1).expect("clamp scratch");
        self.load_int(r0, 0);
        self.load_int(r1, 1);
        self.emit_abc(Op::Max, dst, src, r0);
        self.emit_abc(Op::Min, dst, dst, r1);
        self.regs.free_to(mark);
    }

    fn emit_hash_scalar(&mut self, dst: u8, src: u8) -> Result<(), CompileError> {
        let mark = self.regs.mark();
        let rk = self.regs.alloc(1)?;
        self.emit_abc(Op::Math, dst, src, 5); // sin
        self.load_num(rk, 43_758.545_312_3)?;
        self.emit_abc(Op::Mul, dst, dst, rk);
        self.emit_abc(Op::Math, dst, dst, 11); // fract
        self.regs.free_to(mark);
        Ok(())
    }

    fn emit_luminance(&mut self, dst: u8, c_base: u8) -> Result<(), CompileError> {
        let mark = self.regs.mark();
        let s = self.regs.alloc(6)?;
        let (r_lin, r_cmp, r_th, r_k1, r_k2, r_exp) = (s, s + 1, s + 2, s + 3, s + 4, s + 5);
        self.load_num(r_th, 0.040_45)?;
        self.load_num(r_exp, 2.4)?;
        let weights = [0.2126, 0.7152, 0.0722];
        for (ch, w) in weights.into_iter().enumerate() {
            let hi_lbl = self.new_label();
            let done_lbl = self.new_label();
            self.emit_abc(Op::Le, r_cmp, c_base + ch as u8, r_th);
            self.emit_jf(r_cmp, hi_lbl);
            self.load_num(r_k1, 12.92)?;
            self.emit_abc(Op::Div, r_lin, c_base + ch as u8, r_k1);
            self.emit_jmp(done_lbl);

            self.mark_label(hi_lbl);
            self.load_num(r_k1, 0.055)?;
            self.load_num(r_k2, 1.055)?;
            self.emit_abc(Op::Add, r_lin, c_base + ch as u8, r_k1);
            self.emit_abc(Op::Div, r_lin, r_lin, r_k2);
            self.emit_abc(Op::Pow, r_lin, r_lin, r_exp);
            self.mark_label(done_lbl);

            self.load_num(r_k1, w)?;
            self.emit_abc(Op::Mul, r_lin, r_lin, r_k1);
            if ch == 0 {
                self.emit_mov(dst, r_lin);
            } else {
                self.emit_abc(Op::Add, dst, dst, r_lin);
            }
        }
        self.regs.free_to(mark);
        Ok(())
    }

    fn emit_contrast(&mut self, dst: u8, a_base: u8, b_base: u8) -> Result<(), CompileError> {
        let mark = self.regs.mark();
        let s = self.regs.alloc(4)?;
        let (la, lb, hi, lo) = (s, s + 1, s + 2, s + 3);
        self.emit_luminance(la, a_base)?;
        self.emit_luminance(lb, b_base)?;
        self.emit_abc(Op::Max, hi, la, lb);
        self.emit_abc(Op::Min, lo, la, lb);
        self.load_num(la, 0.05)?;
        self.emit_abc(Op::Add, hi, hi, la);
        self.emit_abc(Op::Add, lo, lo, la);
        self.emit_abc(Op::Div, dst, hi, lo);
        self.regs.free_to(mark);
        Ok(())
    }

    fn emit_ease_curve(&mut self, dst: u8, r_t: u8, kind: &str) -> Result<(), CompileError> {
        let mark = self.regs.mark();
        let s = self.regs.alloc(4)?;
        let (r1, r2, r3, r4) = (s, s + 1, s + 2, s + 3);
        match kind {
            "in" => {
                self.emit_abc(Op::Mul, r1, r_t, r_t);
                self.emit_abc(Op::Mul, dst, r1, r_t);
            }
            "out" => {
                self.load_int(r1, 1);
                self.emit_abc(Op::Sub, r2, r1, r_t);
                self.emit_abc(Op::Mul, r3, r2, r2);
                self.emit_abc(Op::Mul, r3, r3, r2);
                self.emit_abc(Op::Sub, dst, r1, r3);
            }
            "inOut" => {
                let hi_lbl = self.new_label();
                let end_lbl = self.new_label();
                self.load_num(r1, 0.5)?;
                self.emit_abc(Op::Lt, r2, r_t, r1);
                self.emit_jf(r2, hi_lbl);
                self.load_int(r1, 4);
                self.emit_abc(Op::Mul, r2, r_t, r_t);
                self.emit_abc(Op::Mul, r2, r2, r_t);
                self.emit_abc(Op::Mul, dst, r1, r2);
                self.emit_jmp(end_lbl);

                self.mark_label(hi_lbl);
                self.load_int(r1, 2);
                self.emit_abc(Op::Mul, r2, r1, r_t);
                self.emit_abc(Op::Sub, r2, r1, r2); // 2 - 2t
                self.emit_abc(Op::Mul, r3, r2, r2);
                self.emit_abc(Op::Mul, r3, r3, r2);
                self.emit_abc(Op::Div, r3, r3, r1);
                self.load_int(r4, 1);
                self.emit_abc(Op::Sub, dst, r4, r3);
                self.mark_label(end_lbl);
            }
            "spring" => {
                self.load_num(r1, 4.5 * std::f64::consts::PI)?;
                self.emit_abc(Op::Mul, r1, r_t, r1);
                self.emit_abc(Op::Math, r1, r1, 6); // cos
                self.load_int(r2, -6);
                self.emit_abc(Op::Mul, r2, r_t, r2);
                self.emit_abc(Op::Math, r2, r2, 8); // exp
                self.emit_abc(Op::Mul, r1, r1, r2);
                self.load_int(r2, 1);
                self.emit_abc(Op::Sub, dst, r2, r1);
            }
            "bounce" => {
                let b1 = self.new_label();
                let b2 = self.new_label();
                let b3 = self.new_label();
                let end_lbl = self.new_label();
                self.load_num(r4, 7.5625)?;

                self.load_num(r1, 1.0 / 2.75)?;
                self.emit_abc(Op::Lt, r2, r_t, r1);
                self.emit_jf(r2, b1);
                self.emit_abc(Op::Mul, dst, r_t, r_t);
                self.emit_abc(Op::Mul, dst, dst, r4);
                self.emit_jmp(end_lbl);

                self.mark_label(b1);
                self.load_num(r1, 2.0 / 2.75)?;
                self.emit_abc(Op::Lt, r2, r_t, r1);
                self.emit_jf(r2, b2);
                self.load_num(r1, 1.5 / 2.75)?;
                self.emit_abc(Op::Sub, r3, r_t, r1);
                self.emit_abc(Op::Mul, r3, r3, r3);
                self.emit_abc(Op::Mul, r3, r3, r4);
                self.load_num(r1, 0.75)?;
                self.emit_abc(Op::Add, dst, r3, r1);
                self.emit_jmp(end_lbl);

                self.mark_label(b2);
                self.load_num(r1, 2.5 / 2.75)?;
                self.emit_abc(Op::Lt, r2, r_t, r1);
                self.emit_jf(r2, b3);
                self.load_num(r1, 2.25 / 2.75)?;
                self.emit_abc(Op::Sub, r3, r_t, r1);
                self.emit_abc(Op::Mul, r3, r3, r3);
                self.emit_abc(Op::Mul, r3, r3, r4);
                self.load_num(r1, 0.9375)?;
                self.emit_abc(Op::Add, dst, r3, r1);
                self.emit_jmp(end_lbl);

                self.mark_label(b3);
                self.load_num(r1, 2.625 / 2.75)?;
                self.emit_abc(Op::Sub, r3, r_t, r1);
                self.emit_abc(Op::Mul, r3, r3, r3);
                self.emit_abc(Op::Mul, r3, r3, r4);
                self.load_num(r1, 0.984_375)?;
                self.emit_abc(Op::Add, dst, r3, r1);
                self.mark_label(end_lbl);
            }
            _ => unreachable!(),
        }
        self.regs.free_to(mark);
        Ok(())
    }
}

impl<'m, 'c, 'a> FnBuilder<'m, 'c, 'a> {
    fn compile_builtin(&mut self, std_fn: &'static StdFn, call: &Call, dst: u8) -> Result<(), CompileError> {
        let ret_ty = self.mcx.ch.ty(call.id).expect("builtin ret ty").clone();
        let mark = self.regs.mark();

        match std_fn.op {
            StdOp::Len => {
                let xs = &call.args[0];
                let xs_ty = self.mcx.ch.ty(xs.id).expect("len arg ty").clone();
                match xs_ty {
                    Type::Array(_, n) => {
                        if self.try_resolve_expr_place(xs)?.is_none() {
                            let tmp = self.regs.alloc(xs_ty.slots().max(1))?;
                            self.compile_expr_into(xs, tmp)?;
                        }
                        self.load_num(dst, f64::from(n))?;
                    }
                    Type::List(..) => {
                        let loc = self.try_resolve_expr_place(xs)?.expect("list in state");
                        let StorageRoot::State { base, .. } = loc.root else {
                            panic!("compiler bug: list in state");
                        };
                        self.emit_abx(Op::GetG, dst, base + loc.static_off);
                    }
                    _ => unreachable!(),
                }
                self.regs.free_to(mark);
                return Ok(());
            }
            StdOp::Fmt => {
                let ExprKind::Str(tmpl) = &call.args[0].kind else {
                    panic!("compiler bug: fmt template is Str literal");
                };
                self.load_str(dst, tmpl)?;
                for i in 0..4 {
                    if let Some(arg) = call.args.get(1 + i) {
                        self.compile_expr_coerced(arg, dst + 1 + i as u8, &Type::Num)?;
                    } else {
                        self.load_int(dst + 1 + i as u8, 0);
                    }
                }
                self.regs.free_to(mark);
                return Ok(());
            }
            StdOp::Scheme => {
                let r_dark = self.regs.alloc(1)?;
                self.emit_is_dark(r_dark)?;
                let else_lbl = self.new_label();
                let end_lbl = self.new_label();
                self.emit_jf(r_dark, else_lbl);
                self.compile_expr_coerced(&call.args[1], dst, &Type::Color)?;
                self.emit_jmp(end_lbl);
                self.mark_label(else_lbl);
                self.compile_expr_coerced(&call.args[0], dst, &Type::Color)?;
                self.mark_label(end_lbl);
                self.regs.free_to(mark);
                return Ok(());
            }
            _ => {}
        }

        let mut arg_regs = Vec::with_capacity(call.args.len());
        let mut arg_tys = Vec::with_capacity(call.args.len());
        for a in &call.args {
            let aty = self.mcx.ch.ty(a.id).expect("builtin arg ty").clone();
            let r = self.regs.alloc(aty.slots())?;
            self.compile_expr_into(a, r)?;
            arg_regs.push(r);
            arg_tys.push(aty);
        }
        let lane_of = |i: usize, lane: u8| -> u8 {
            if arg_tys[i].slots() == 1 {
                arg_regs[i]
            } else {
                arg_regs[i] + lane
            }
        };
        let out_lanes = ret_ty.slots() as u8;

        match std_fn.op {
            StdOp::Abs | StdOp::Floor | StdOp::Ceil | StdOp::Round | StdOp::Sqrt | StdOp::Sin
            | StdOp::Cos | StdOp::Tan | StdOp::Exp | StdOp::Log | StdOp::Sign | StdOp::Fract
            | StdOp::Asin | StdOp::Acos | StdOp::Atan => {
                let c: u8 = match std_fn.op {
                    StdOp::Abs => 0,
                    StdOp::Floor => 1,
                    StdOp::Ceil => 2,
                    StdOp::Round => 3,
                    StdOp::Sqrt => 4,
                    StdOp::Sin => 5,
                    StdOp::Cos => 6,
                    StdOp::Tan => 7,
                    StdOp::Exp => 8,
                    StdOp::Log => 9,
                    StdOp::Sign => 10,
                    StdOp::Fract => 11,
                    StdOp::Asin => 12,
                    StdOp::Acos => 13,
                    StdOp::Atan => 14,
                    _ => unreachable!(),
                };
                for i in 0..out_lanes {
                    self.emit_abc(Op::Math, dst + i, arg_regs[0] + i, c);
                }
            }
            StdOp::Atan2 => self.emit_abc(Op::Atan2, dst, arg_regs[0], arg_regs[1]),
            StdOp::Pow | StdOp::Mod | StdOp::Min | StdOp::Max => {
                let mbc_op = match std_fn.op {
                    StdOp::Pow => Op::Pow,
                    StdOp::Mod => Op::Mod,
                    StdOp::Min => Op::Min,
                    StdOp::Max => Op::Max,
                    _ => unreachable!(),
                };
                for i in 0..out_lanes {
                    self.emit_abc(mbc_op, dst + i, lane_of(0, i), lane_of(1, i));
                }
            }
            StdOp::Clamp => {
                let tmp = self.regs.alloc(1)?;
                for i in 0..out_lanes {
                    self.emit_abc(Op::Max, tmp, lane_of(0, i), lane_of(1, i));
                    self.emit_abc(Op::Min, dst + i, tmp, lane_of(2, i));
                }
            }
            StdOp::Mix => {
                let s = self.regs.alloc(3)?;
                let (r_one, r_omt, r_rhs) = (s, s + 1, s + 2);
                self.load_int(r_one, 1);
                for i in 0..out_lanes {
                    let rt = lane_of(2, i);
                    self.emit_abc(Op::Sub, r_omt, r_one, rt);
                    self.emit_abc(Op::Mul, r_omt, lane_of(0, i), r_omt);
                    self.emit_abc(Op::Mul, r_rhs, lane_of(1, i), rt);
                    self.emit_abc(Op::Add, dst + i, r_omt, r_rhs);
                    if ret_ty == Type::Color {
                        self.emit_clamp01(dst + i, dst + i);
                    }
                }
            }
            StdOp::Step => {
                for i in 0..out_lanes {
                    self.emit_abc(Op::Lt, dst + i, lane_of(1, i), lane_of(0, i));
                    self.emit_abc(Op::Not, dst + i, dst + i, 0);
                }
            }
            StdOp::Smoothstep => {
                let s = self.regs.alloc(4)?;
                let (r_num, r_den, r_two, r_three) = (s, s + 1, s + 2, s + 3);
                self.load_int(r_two, 2);
                self.load_int(r_three, 3);
                for i in 0..out_lanes {
                    self.emit_abc(Op::Sub, r_num, lane_of(2, i), lane_of(0, i));
                    self.emit_abc(Op::Sub, r_den, lane_of(1, i), lane_of(0, i));
                    self.emit_abc(Op::Div, r_num, r_num, r_den);
                    self.emit_clamp01(r_num, r_num);
                    self.emit_abc(Op::Mul, r_den, r_two, r_num);
                    self.emit_abc(Op::Sub, r_den, r_three, r_den); // 3 - 2t
                    self.emit_abc(Op::Mul, r_num, r_num, r_num); // t^2
                    self.emit_abc(Op::Mul, dst + i, r_num, r_den);
                }
            }
            StdOp::Dot => {
                let n = arg_tys[0].slots() as u8;
                let r_prod = self.regs.alloc(1)?;
                self.emit_abc(Op::Mul, dst, arg_regs[0], arg_regs[1]);
                for i in 1..n {
                    self.emit_abc(Op::Mul, r_prod, arg_regs[0] + i, arg_regs[1] + i);
                    self.emit_abc(Op::Add, dst, dst, r_prod);
                }
            }
            StdOp::Length => {
                let n = arg_tys[0].slots() as u8;
                if n == 1 {
                    self.emit_abc(Op::Math, dst, arg_regs[0], 0); // abs
                } else {
                    let r_sq = self.regs.alloc(1)?;
                    self.emit_abc(Op::Mul, dst, arg_regs[0], arg_regs[0]);
                    for i in 1..n {
                        self.emit_abc(Op::Mul, r_sq, arg_regs[0] + i, arg_regs[0] + i);
                        self.emit_abc(Op::Add, dst, dst, r_sq);
                    }
                    self.emit_abc(Op::Math, dst, dst, 4); // sqrt
                }
            }
            StdOp::Distance => {
                let n = arg_tys[0].slots() as u8;
                let r_d = self.regs.alloc(1)?;
                self.emit_abc(Op::Sub, r_d, arg_regs[0], arg_regs[1]);
                if n == 1 {
                    self.emit_abc(Op::Math, dst, r_d, 0); // abs
                } else {
                    self.emit_abc(Op::Mul, dst, r_d, r_d);
                    for i in 1..n {
                        self.emit_abc(Op::Sub, r_d, arg_regs[0] + i, arg_regs[1] + i);
                        self.emit_abc(Op::Mul, r_d, r_d, r_d);
                        self.emit_abc(Op::Add, dst, dst, r_d);
                    }
                    self.emit_abc(Op::Math, dst, dst, 4); // sqrt
                }
            }
            StdOp::Normalize => {
                let n = arg_tys[0].slots() as u8;
                let s = self.regs.alloc(2)?;
                let (r_len, r_sq) = (s, s + 1);
                self.emit_abc(Op::Mul, r_len, arg_regs[0], arg_regs[0]);
                for i in 1..n {
                    self.emit_abc(Op::Mul, r_sq, arg_regs[0] + i, arg_regs[0] + i);
                    self.emit_abc(Op::Add, r_len, r_len, r_sq);
                }
                self.emit_abc(Op::Math, r_len, r_len, 4); // sqrt
                for i in 0..n {
                    self.emit_abc(Op::Div, dst + i, arg_regs[0] + i, r_len);
                }
            }
            StdOp::Cross => {
                let (a, b) = (arg_regs[0], arg_regs[1]);
                let s = self.regs.alloc(2)?;
                let (t0, t1) = (s, s + 1);
                let pairs = [(1u8, 2u8, 2u8, 1u8), (2, 0, 0, 2), (0, 1, 1, 0)];
                for (lane, (p0, q0, p1, q1)) in pairs.into_iter().enumerate() {
                    self.emit_abc(Op::Mul, t0, a + p0, b + q0);
                    self.emit_abc(Op::Mul, t1, a + p1, b + q1);
                    self.emit_abc(Op::Sub, dst + lane as u8, t0, t1);
                }
            }
            StdOp::Remap => {
                let s = self.regs.alloc(2)?;
                let (t0, t1) = (s, s + 1);
                self.emit_abc(Op::Sub, t0, arg_regs[0], arg_regs[1]);
                self.emit_abc(Op::Sub, t1, arg_regs[2], arg_regs[1]);
                self.emit_abc(Op::Div, t0, t0, t1);
                self.emit_abc(Op::Sub, t1, arg_regs[4], arg_regs[3]);
                self.emit_abc(Op::Mul, t0, t0, t1);
                self.emit_abc(Op::Add, dst, arg_regs[3], t0);
            }
            StdOp::Wrap => {
                let s = self.regs.alloc(2)?;
                let (t0, t1) = (s, s + 1);
                self.emit_abc(Op::Sub, t0, arg_regs[0], arg_regs[1]);
                self.emit_abc(Op::Sub, t1, arg_regs[2], arg_regs[1]);
                self.emit_abc(Op::Mod, t0, t0, t1);
                self.emit_abc(Op::Add, dst, arg_regs[1], t0);
            }
            StdOp::LerpAngle => {
                let s = self.regs.alloc(2)?;
                let (r_pi, r_2pi) = (s, s + 1);
                self.load_num(r_pi, std::f64::consts::PI)?;
                self.load_num(r_2pi, 2.0 * std::f64::consts::PI)?;
                self.emit_abc(Op::Sub, dst, arg_regs[1], arg_regs[0]);
                self.emit_abc(Op::Add, dst, dst, r_pi);
                self.emit_abc(Op::Mod, dst, dst, r_2pi);
                self.emit_abc(Op::Sub, dst, dst, r_pi);
                self.emit_abc(Op::Mul, dst, dst, arg_regs[2]);
                self.emit_abc(Op::Add, dst, arg_regs[0], dst);
            }
            StdOp::Ease => {
                let r_t = self.regs.alloc(1)?;
                self.emit_clamp01(r_t, arg_regs[1]);
                if let ExprKind::Str(k) = &call.args[0].kind {
                    self.emit_ease_curve(dst, r_t, k)?;
                } else {
                    let ease_ty = crate::check::sig::enum_type(EASE);
                    let s = self.regs.alloc(3)?;
                    let (r_k, r_ord, r_cmp) = (s, s + 1, s + 2);
                    self.coerce(r_k, &ease_ty, arg_regs[0], &arg_tys[0])?;
                    let end_lbl = self.new_label();
                    for (idx, &name) in EASE.iter().enumerate() {
                        if idx + 1 == EASE.len() {
                            self.emit_ease_curve(dst, r_t, name)?;
                        } else {
                            let next_lbl = self.new_label();
                            self.load_int(r_ord, idx as i16);
                            self.emit_abc(Op::Eq, r_cmp, r_k, r_ord);
                            self.emit_jf(r_cmp, next_lbl);
                            self.emit_ease_curve(dst, r_t, name)?;
                            self.emit_jmp(end_lbl);
                            self.mark_label(next_lbl);
                        }
                    }
                    self.mark_label(end_lbl);
                }
            }
            StdOp::Hash => self.emit_hash_scalar(dst, arg_regs[0])?,
            StdOp::Noise => {
                let s = self.regs.alloc(5)?;
                let (r_i, r_f, r_u, r_h0, r_h1) = (s, s + 1, s + 2, s + 3, s + 4);
                self.emit_abc(Op::Math, r_i, arg_regs[0], 1); // floor
                self.emit_abc(Op::Sub, r_f, arg_regs[0], r_i);
                self.load_int(r_h0, 2);
                self.load_int(r_h1, 3);
                self.emit_abc(Op::Mul, r_u, r_h0, r_f);
                self.emit_abc(Op::Sub, r_u, r_h1, r_u); // 3 - 2f
                self.emit_abc(Op::Mul, r_f, r_f, r_f); // f^2
                self.emit_abc(Op::Mul, r_u, r_f, r_u); // u
                self.emit_hash_scalar(r_h0, r_i)?;
                self.load_int(r_f, 1);
                self.emit_abc(Op::Add, r_i, r_i, r_f);
                self.emit_hash_scalar(r_h1, r_i)?;
                self.emit_abc(Op::Sub, r_f, r_f, r_u); // 1 - u
                self.emit_abc(Op::Mul, r_h0, r_h0, r_f);
                self.emit_abc(Op::Mul, r_h1, r_h1, r_u);
                self.emit_abc(Op::Add, dst, r_h0, r_h1);
            }
            StdOp::Noise2 => {
                let s = self.regs.alloc(10)?;
                let (ix, iy, fx, fy, ux, uy, kx, ky, h0, h1) =
                    (s, s + 1, s + 2, s + 3, s + 4, s + 5, s + 6, s + 7, s + 8, s + 9);
                self.emit_abc(Op::Math, ix, arg_regs[0], 1);
                self.emit_abc(Op::Math, iy, arg_regs[0] + 1, 1);
                self.emit_abc(Op::Sub, fx, arg_regs[0], ix);
                self.emit_abc(Op::Sub, fy, arg_regs[0] + 1, iy);
                self.load_int(h0, 2);
                self.load_int(h1, 3);
                self.emit_abc(Op::Mul, ux, h0, fx);
                self.emit_abc(Op::Sub, ux, h1, ux);
                self.emit_abc(Op::Mul, fx, fx, fx);
                self.emit_abc(Op::Mul, ux, fx, ux);
                self.emit_abc(Op::Mul, uy, h0, fy);
                self.emit_abc(Op::Sub, uy, h1, uy);
                self.emit_abc(Op::Mul, fy, fy, fy);
                self.emit_abc(Op::Mul, uy, fy, uy);

                self.load_num(kx, 127.1)?;
                self.load_num(ky, 311.7)?;
                let corner = |b: &mut Self, out: u8, dx: i16, dy: i16| -> Result<(), CompileError> {
                    b.load_int(fx, dx);
                    b.emit_abc(Op::Add, fx, ix, fx);
                    b.emit_abc(Op::Mul, fx, fx, kx);
                    b.load_int(fy, dy);
                    b.emit_abc(Op::Add, fy, iy, fy);
                    b.emit_abc(Op::Mul, fy, fy, ky);
                    b.emit_abc(Op::Add, fx, fx, fy);
                    b.emit_hash_scalar(out, fx)
                };
                corner(self, h0, 0, 0)?;
                corner(self, h1, 1, 0)?;
                self.load_int(fx, 1);
                self.emit_abc(Op::Sub, fy, fx, ux);
                self.emit_abc(Op::Mul, h0, h0, fy);
                self.emit_abc(Op::Mul, h1, h1, ux);
                let bot = dst;
                self.emit_abc(Op::Add, bot, h0, h1);

                corner(self, h0, 0, 1)?;
                corner(self, h1, 1, 1)?;
                self.load_int(fx, 1);
                self.emit_abc(Op::Sub, fy, fx, ux);
                self.emit_abc(Op::Mul, h0, h0, fy);
                self.emit_abc(Op::Mul, h1, h1, ux);
                self.emit_abc(Op::Add, h0, h0, h1); // top

                self.emit_abc(Op::Sub, fy, fx, uy);
                self.emit_abc(Op::Mul, bot, bot, fy);
                self.emit_abc(Op::Mul, h0, h0, uy);
                self.emit_abc(Op::Add, dst, bot, h0);
            }
            StdOp::Rgb => {
                for i in 0..3 {
                    self.emit_clamp01(dst + i, arg_regs[i as usize]);
                }
                self.load_int(dst + 3, 1);
            }
            StdOp::Rgba => {
                for i in 0..4 {
                    self.emit_clamp01(dst + i, arg_regs[i as usize]);
                }
            }
            StdOp::Hsl => {
                let s = self.regs.alloc(6)?;
                let (hp, c, m, t0, t1, t2) = (s, s + 1, s + 2, s + 3, s + 4, s + 5);
                self.emit_abc(Op::Math, hp, arg_regs[0], 11); // fract(h)
                self.load_int(t0, 6);
                self.emit_abc(Op::Mul, hp, hp, t0);
                self.emit_clamp01(t1, arg_regs[1]); // s
                self.emit_clamp01(t2, arg_regs[2]); // l
                self.load_int(t0, 2);
                self.emit_abc(Op::Mul, c, t0, t2);
                self.load_int(t0, 1);
                self.emit_abc(Op::Sub, c, c, t0);
                self.emit_abc(Op::Math, c, c, 0); // |2l - 1|
                self.emit_abc(Op::Sub, c, t0, c);
                self.emit_abc(Op::Mul, c, c, t1); // c
                self.load_num(t0, 0.5)?;
                self.emit_abc(Op::Mul, m, c, t0);
                self.emit_abc(Op::Sub, m, t2, m); // m = l - c/2

                // R = clamp(|hp - 3| - 1, 0, 1) * c + m
                self.load_int(t0, 3);
                self.emit_abc(Op::Sub, t1, hp, t0);
                self.emit_abc(Op::Math, t1, t1, 0);
                self.load_int(t0, 1);
                self.emit_abc(Op::Sub, t1, t1, t0);
                self.emit_clamp01(t1, t1);
                self.emit_abc(Op::Mul, dst, c, t1);
                self.emit_abc(Op::Add, dst, dst, m);
                self.emit_clamp01(dst, dst);

                // G = clamp(2 - |hp - 2|, 0, 1) * c + m
                self.load_int(t0, 2);
                self.emit_abc(Op::Sub, t1, hp, t0);
                self.emit_abc(Op::Math, t1, t1, 0);
                self.emit_abc(Op::Sub, t1, t0, t1);
                self.emit_clamp01(t1, t1);
                self.emit_abc(Op::Mul, dst + 1, c, t1);
                self.emit_abc(Op::Add, dst + 1, dst + 1, m);
                self.emit_clamp01(dst + 1, dst + 1);

                // B = clamp(2 - |hp - 4|, 0, 1) * c + m
                self.load_int(t0, 4);
                self.emit_abc(Op::Sub, t1, hp, t0);
                self.emit_abc(Op::Math, t1, t1, 0);
                self.load_int(t0, 2);
                self.emit_abc(Op::Sub, t1, t0, t1);
                self.emit_clamp01(t1, t1);
                self.emit_abc(Op::Mul, dst + 2, c, t1);
                self.emit_abc(Op::Add, dst + 2, dst + 2, m);
                self.emit_clamp01(dst + 2, dst + 2);

                self.load_int(dst + 3, 1);
            }
            StdOp::Alpha => {
                self.emit_copy(dst, arg_regs[0], 3);
                self.emit_clamp01(dst + 3, arg_regs[1]);
            }
            StdOp::Shade => {
                let s = self.regs.alloc(4)?;
                let (rk, r0, r1, rtmp) = (s, s + 1, s + 2, s + 3);
                self.load_int(r0, -1);
                self.load_int(r1, 1);
                self.emit_abc(Op::Max, rk, arg_regs[1], r0);
                self.emit_abc(Op::Min, rk, rk, r1);
                self.load_int(r0, 0);
                self.emit_abc(Op::Le, rtmp, r0, rk); // 0 <= k
                let neg_lbl = self.new_label();
                let end_lbl = self.new_label();
                self.emit_jf(rtmp, neg_lbl);
                for ch in 0..3 {
                    self.emit_abc(Op::Sub, rtmp, r1, arg_regs[0] + ch);
                    self.emit_abc(Op::Mul, rtmp, rtmp, rk);
                    self.emit_abc(Op::Add, dst + ch, arg_regs[0] + ch, rtmp);
                    self.emit_clamp01(dst + ch, dst + ch);
                }
                self.emit_jmp(end_lbl);
                self.mark_label(neg_lbl);
                self.emit_abc(Op::Add, rtmp, r1, rk); // 1 + k
                for ch in 0..3 {
                    self.emit_abc(Op::Mul, dst + ch, arg_regs[0] + ch, rtmp);
                    self.emit_clamp01(dst + ch, dst + ch);
                }
                self.mark_label(end_lbl);
                self.emit_mov(dst + 3, arg_regs[0] + 3);
            }
            StdOp::Contrast => self.emit_contrast(dst, arg_regs[0], arg_regs[1])?,
            StdOp::EnsureContrast => {
                self.emit_ensure_contrast(dst, arg_regs[0], arg_regs[1], arg_regs[2])?;
            }
            StdOp::HitBox => {
                let s = self.regs.alloc(3)?;
                let (t0, t1, t2) = (s, s + 1, s + 2);
                // ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah
                self.emit_abc(Op::Add, t0, arg_regs[4], arg_regs[6]);
                self.emit_abc(Op::Lt, dst, arg_regs[0], t0);
                self.emit_abc(Op::Add, t0, arg_regs[0], arg_regs[2]);
                self.emit_abc(Op::Lt, t1, arg_regs[4], t0);
                self.emit_abc(Op::And, dst, dst, t1);
                self.emit_abc(Op::Add, t0, arg_regs[5], arg_regs[7]);
                self.emit_abc(Op::Lt, t1, arg_regs[1], t0);
                self.emit_abc(Op::And, dst, dst, t1);
                self.emit_abc(Op::Add, t0, arg_regs[1], arg_regs[3]);
                self.emit_abc(Op::Lt, t2, arg_regs[5], t0);
                self.emit_abc(Op::And, dst, dst, t2);
            }
            StdOp::HitCircle => {
                let s = self.regs.alloc(3)?;
                let (dx, dy, r) = (s, s + 1, s + 2);
                self.emit_abc(Op::Sub, dx, arg_regs[0], arg_regs[3]);
                self.emit_abc(Op::Mul, dx, dx, dx);
                self.emit_abc(Op::Sub, dy, arg_regs[1], arg_regs[4]);
                self.emit_abc(Op::Mul, dy, dy, dy);
                self.emit_abc(Op::Add, dx, dx, dy);
                self.emit_abc(Op::Add, r, arg_regs[2], arg_regs[5]);
                self.emit_abc(Op::Mul, r, r, r);
                self.emit_abc(Op::Lt, dst, dx, r);
            }
            StdOp::Spring
            | StdOp::Spring2
            | StdOp::Integrate
            | StdOp::CollideCircle
            | StdOp::CollideBox
            | StdOp::Bounce => self.emit_physics(std_fn.op, arg_regs[0], dst)?,
            StdOp::Len | StdOp::Fmt | StdOp::Scheme => unreachable!(),
        }

        self.regs.free_to(mark);
        Ok(())
    }
}

impl<'m, 'c, 'a> FnBuilder<'m, 'c, 'a> {
    fn emit_ensure_contrast(&mut self, dst: u8, fg: u8, bg: u8, ratio_reg: u8) -> Result<(), CompileError> {
        let mark = self.regs.mark();
        let s = self.regs.alloc(16)?;
        let (r_rat, r_cur, r_lfg, r_lbg, r_cmp, r_lo, r_hi, r_mid) =
            (s, s + 1, s + 2, s + 3, s + 4, s + 5, s + 6, s + 7);
        let r_tgt = s + 8; // 4 regs: s+8..s+12
        let r_mix = s + 12; // 4 regs: s+12..s+16

        self.load_int(r_lo, 1);
        self.load_int(r_hi, 21);
        self.emit_abc(Op::Max, r_rat, ratio_reg, r_lo);
        self.emit_abc(Op::Min, r_rat, r_rat, r_hi);

        let done_lbl = self.new_label();
        let need_mix_lbl = self.new_label();
        self.emit_contrast(r_cur, fg, bg)?;
        self.emit_abc(Op::Le, r_cmp, r_rat, r_cur); // ratio <= contrast(fg, bg)
        self.emit_jf(r_cmp, need_mix_lbl);
        self.emit_copy(dst, fg, 4);
        self.emit_jmp(done_lbl);

        self.mark_label(need_mix_lbl);
        self.emit_luminance(r_lfg, fg)?;
        self.emit_luminance(r_lbg, bg)?;
        self.emit_abc(Op::Le, r_cmp, r_lbg, r_lfg); // l_fg >= l_bg -> try white first

        let first_val = r_lo;
        let second_val = r_hi;
        let dark_side_lbl = self.new_label();
        let side_done_lbl = self.new_label();
        self.emit_jf(r_cmp, dark_side_lbl);
        self.load_int(first_val, 1);
        self.load_int(second_val, 0);
        self.emit_jmp(side_done_lbl);
        self.mark_label(dark_side_lbl);
        self.load_int(first_val, 0);
        self.load_int(second_val, 1);
        self.mark_label(side_done_lbl);

        // Build `first` in r_tgt, `second` in r_mix temporarily.
        for ch in 0..3 {
            self.emit_mov(r_tgt + ch, first_val);
            self.emit_mov(r_mix + ch, second_val);
        }
        self.emit_mov(r_tgt + 3, fg + 3);
        self.emit_mov(r_mix + 3, fg + 3);

        self.emit_contrast(r_lfg, r_tgt, bg)?; // c_first
        self.emit_contrast(r_lbg, r_mix, bg)?; // c_second
        let try_second_lbl = self.new_label();
        let bisect_lbl = self.new_label();
        self.emit_abc(Op::Le, r_cmp, r_rat, r_lfg);
        self.emit_jt(r_cmp, bisect_lbl);

        self.mark_label(try_second_lbl);
        let neither_lbl = self.new_label();
        self.emit_abc(Op::Le, r_cmp, r_rat, r_lbg);
        self.emit_jf(r_cmp, neither_lbl);
        self.emit_copy(r_tgt, r_mix, 4);
        self.emit_jmp(bisect_lbl);

        self.mark_label(neither_lbl);
        let pick_second_lbl = self.new_label();
        self.emit_abc(Op::Le, r_cmp, r_lbg, r_lfg); // c_first >= c_second
        self.emit_jf(r_cmp, pick_second_lbl);
        self.emit_copy(dst, r_tgt, 4);
        self.emit_jmp(done_lbl);
        self.mark_label(pick_second_lbl);
        self.emit_copy(dst, r_mix, 4);
        self.emit_jmp(done_lbl);

        self.mark_label(bisect_lbl);
        self.load_int(r_lo, 0);
        self.load_int(r_hi, 1);
        let r_cnt = r_lfg;
        let r_half = r_lbg;
        self.load_int(r_cnt, 8);
        self.load_num(r_half, 0.5)?;
        let loop_top = self.new_label();
        let set_lo_lbl = self.new_label();
        let after_bisect_lbl = self.new_label();

        self.mark_label(loop_top);
        self.emit_abc(Op::Add, r_mid, r_lo, r_hi);
        self.emit_abc(Op::Mul, r_mid, r_mid, r_half);
        // r_mix = mix(fg, r_tgt, r_mid)
        self.load_int(r_cur, 1);
        self.emit_abc(Op::Sub, r_cur, r_cur, r_mid);
        for ch in 0..3 {
            self.emit_abc(Op::Mul, r_mix + ch, fg + ch, r_cur);
            self.emit_abc(Op::Mul, r_cmp, r_tgt + ch, r_mid);
            self.emit_abc(Op::Add, r_mix + ch, r_mix + ch, r_cmp);
            self.emit_clamp01(r_mix + ch, r_mix + ch);
        }
        self.emit_mov(r_mix + 3, fg + 3);
        self.emit_contrast(r_cur, r_mix, bg)?;
        self.emit_abc(Op::Le, r_cmp, r_rat, r_cur);
        self.emit_jf(r_cmp, set_lo_lbl);
        self.emit_mov(r_hi, r_mid);
        self.emit_loop(r_cnt, loop_top);
        self.emit_jmp(after_bisect_lbl);
        self.mark_label(set_lo_lbl);
        self.emit_mov(r_lo, r_mid);
        self.emit_loop(r_cnt, loop_top);
        self.mark_label(after_bisect_lbl);

        // Final mix at `r_hi`
        self.load_int(r_cur, 1);
        self.emit_abc(Op::Sub, r_cur, r_cur, r_hi);
        for ch in 0..3 {
            self.emit_abc(Op::Mul, dst + ch, fg + ch, r_cur);
            self.emit_abc(Op::Mul, r_cmp, r_tgt + ch, r_hi);
            self.emit_abc(Op::Add, dst + ch, dst + ch, r_cmp);
            self.emit_clamp01(dst + ch, dst + ch);
        }
        self.emit_mov(dst + 3, fg + 3);
        self.mark_label(done_lbl);
        self.regs.free_to(mark);
        Ok(())
    }
}

impl<'c, 'a> ModuleCtx<'c, 'a> {
    fn build(&mut self) -> Result<Vec<u8>, CompileError> {
        let mut funcs = Vec::new();
        let mut code = Vec::new();
        let mut blocks = Vec::new();
        let mut entries = Vec::new();

        // 1. Reachable user functions in topological order (`0..user_fn_count`).
        let user_fns = self.ordered_user_fns.clone();
        for fn_idx in user_fns {
            let decl = self.ch.globals.fns[fn_idx];
            let info = self.ch.fns[fn_idx].clone();
            let param_slots: u32 = info.params.iter().map(Type::slots).sum();
            let ret_slots = info.ret.slots();
            if param_slots > u32::from(u8::MAX) || ret_slots > u32::from(u8::MAX) {
                return Err(CompileError::RegisterOverflow {
                    func: decl.name.name.clone(),
                    needed: param_slots.max(ret_slots),
                });
            }
            let mut fb = FnBuilder::new(self, &decl.name.name, param_slots as u8, ret_slots as u8, info.ret.clone());
            let mut poff = 0u8;
            for (p, pty) in decl.params.iter().zip(&info.params) {
                fb.locals.push(LocalVar {
                    name: p.name.name.clone(),
                    slot: LocalSlot::Regs { base: poff, ty: pty.clone() },
                });
                poff += pty.slots() as u8;
            }
            let epilogue = fb.new_label();
            fb.compile_block(&decl.body)?;
            let (f, fcode, fblocks) = fb.finish_and_assemble(code.len() as u32, epilogue)?;
            funcs.push(f);
            code.extend(fcode);
            blocks.extend(fblocks);
        }

        // 2. Handlers (`start`, `tick`, `pause`, `resume`, `press`, `release`, `touch`).
        let has_state_inits = self.ch.globals.state.iter().any(|(f, _)| f.init.is_some());
        let mut explicit_start: Option<&Handler> = None;
        let mut other_handlers: Vec<&Handler> = Vec::new();
        let mut view_decls: Vec<&ViewDecl> = Vec::new();
        for item in &self.ch.file.items {
            match &item.kind {
                ItemKind::Handler(h) if h.event.name == "start" => explicit_start = Some(h),
                ItemKind::Handler(h) => other_handlers.push(h),
                ItemKind::View(v) => view_decls.push(v),
                _ => {}
            }
        }

        if has_state_inits || explicit_start.is_some() {
            let state_fields: Vec<(usize, Type, Option<&Expr>)> = self
                .ch
                .globals
                .state
                .iter()
                .enumerate()
                .map(|(i, (f, ty))| (i, ty.clone(), f.init.as_ref()))
                .collect();
            let mut fb = FnBuilder::new(self, "on start", 0, 0, Type::Unit);
            let epilogue = fb.new_label();
            for (idx, ty, init) in state_fields {
                let Some(init_expr) = init else { continue };
                if let Type::List(elem, _) = &ty {
                    // Element by element: a particle pool is longer than the
                    // register file. A list initialiser is an array literal.
                    let ExprKind::Array(items) = &init_expr.kind else {
                        panic!("compiler bug: a list initialiser is an array literal");
                    };
                    let list = fb.mcx.state_offsets[idx] as u16;
                    let elem_slots = elem.slots() as u16;
                    for (i, item) in items.iter().enumerate() {
                        let mark = fb.regs.mark();
                        let r_tmp = fb.regs.alloc(elem.slots())?;
                        fb.compile_expr_coerced(item, r_tmp, elem)?;
                        for s in 0..elem_slots {
                            fb.emit_abx(Op::SetG, r_tmp + s as u8, list + 1 + i as u16 * elem_slots + s);
                        }
                        fb.regs.free_to(mark);
                    }
                    let mark = fb.regs.mark();
                    let r_len = fb.regs.alloc(1)?;
                    fb.load_int(r_len, items.len() as i16);
                    fb.emit_abx(Op::SetG, r_len, list);
                    fb.regs.free_to(mark);
                    continue;
                }
                let mark = fb.regs.mark();
                let slots = ty.slots();
                let r_tmp = fb.regs.alloc(slots)?;
                fb.compile_expr_coerced(init_expr, r_tmp, &ty)?;
                let base = fb.mcx.state_offsets[idx] as u16;
                for s in 0..slots as u16 {
                    fb.emit_abx(Op::SetG, r_tmp + s as u8, base + s);
                }
                fb.regs.free_to(mark);
            }
            if let Some(h) = explicit_start {
                fb.compile_block(&h.body)?;
            }
            let fn_id = funcs.len() as u16;
            let (f, fcode, fblocks) = fb.finish_and_assemble(code.len() as u32, epilogue)?;
            funcs.push(f);
            code.extend(fcode);
            blocks.extend(fblocks);
            entries.push(Entry { kind: EntryKind::Start, view: 0, func: fn_id });
        }

        for h in other_handlers {
            let kind = match h.event.name.as_str() {
                "tick" => EntryKind::Tick,
                "pause" => EntryKind::Pause,
                "resume" => EntryKind::Resume,
                "press" => EntryKind::Press,
                "release" => EntryKind::Release,
                "touch" => EntryKind::Touch,
                "timer" => EntryKind::Timer,
                other => panic!("compiler bug: unknown handler event {other}"),
            };
            let params = kind.params();
            let payload_event = self.ch.profile.event(&h.event.name).map(|e| e.payload);
            let mut fb = FnBuilder::new(self, format!("on {}", h.event.name), params, 0, Type::Unit);
            if let Some(p) = &h.param {
                let payload_ty = match payload_event {
                    Some(EventPayload::Pad) => crate::check::sig::num_record(&PAD_PAYLOAD),
                    Some(EventPayload::Touch) => Type::Record(crate::ty::RecordType {
                        name: None,
                        fields: vec![
                            ("id".into(), Type::Num),
                            ("phase".into(), crate::check::sig::enum_type(TOUCH_PHASE)),
                            ("x".into(), Type::Num),
                            ("y".into(), Type::Num),
                        ],
                    }),
                    None if kind == EntryKind::Timer => Type::Record(crate::ty::RecordType {
                        name: None,
                        fields: vec![("tag".into(), Type::Str), ("count".into(), Type::Num)],
                    }),
                    None => Type::Unit,
                };
                fb.locals.push(LocalVar {
                    name: p.name.clone(),
                    slot: LocalSlot::Regs { base: 0, ty: payload_ty },
                });
            }
            let epilogue = fb.new_label();
            fb.compile_block(&h.body)?;
            let fn_id = funcs.len() as u16;
            let (f, fcode, fblocks) = fb.finish_and_assemble(code.len() as u32, epilogue)?;
            funcs.push(f);
            code.extend(fcode);
            blocks.extend(fblocks);
            entries.push(Entry { kind, view: 0, func: fn_id });
        }

        // 3. Views (`EntryKind::View`).
        for v in view_decls {
            let view_idx = view_entry_index(self.ch, v.name.as_ref().map(|i| i.name.as_str()));
            let label = v.name.as_ref().map_or_else(|| "view".into(), |n| format!("view {}", n.name));
            let mut fb = FnBuilder::new(self, label, 0, 0, Type::Unit);
            let epilogue = fb.new_label();
            fb.compile_block(&v.body)?;
            let fn_id = funcs.len() as u16;
            let (f, fcode, fblocks) = fb.finish_and_assemble(code.len() as u32, epilogue)?;
            funcs.push(f);
            code.extend(fcode);
            blocks.extend(fblocks);
            entries.push(Entry { kind: EntryKind::View, view: view_idx, func: fn_id });
        }

        if funcs.len() > usize::from(MAX_FUNCS) || entries.len() > usize::from(MAX_ENTRIES) {
            return Err(CompileError::ModuleTooLarge { bytes: code.len() * 4 });
        }

        // 4. Compute exact `max_depth` and `max_stack` over emitted `Op::Call` edges.
        let (max_depth, max_stack) = compute_call_metrics(&funcs, &entries, &code)?;

        let host_idx = HostId::ALL
            .iter()
            .position(|&h| h == self.policy.host)
            .expect("host in HostId::ALL") as u16;
        let caps_bits = self.ch.caps.iter().fold(0u32, |acc, c| acc | (1u32 << (c as u32)));

        let save_meta = self.build_save_meta();
        let module = Module {
            lang: LANG,
            cost: COST_TABLE,
            host: host_idx,
            caps: caps_bits,
            state_slots: self.ch.state_slots as u16,
            save_slots: self.ch.save_slots as u16,
            max_stack,
            max_depth,
            consts: std::mem::take(&mut self.consts),
            funcs,
            entries,
            code,
            blocks,
            ext: ExtTable {
                // Slot order = the checker's image order, which `asset.image` resolves against.
                assets: self
                    .ch
                    .images
                    .iter()
                    .map(|id| crate::host::ImageId::parse(id).expect("checker validated image ids").asset_ref())
                    .collect(),
                fx_table: std::mem::take(&mut self.fx_table),
                sprites: self.ch.globals.sprites.iter().map(|s| sprite_def(s)).collect(),
                ..ExtTable::default()
            },
            save_meta,
        };

        if module.code.len() * 4 > usize::from(u16::MAX) || module.blocks.len() * 8 > usize::from(u16::MAX) {
            return Err(CompileError::ModuleTooLarge { bytes: HEADER_ESTIMATE + module.code.len() * 4 });
        }

        let bytes = encode(&module);
        if bytes.len() > MAX_BYTES {
            return Err(CompileError::ModuleTooLarge { bytes: bytes.len() });
        }
        verify(&bytes, self.policy).map_err(CompileError::Verify)?;
        Ok(bytes)
    }
}

const HEADER_ESTIMATE: usize = 40;

fn view_entry_index(ch: &Checked<'_>, name: Option<&str>) -> u8 {
    match (ch.profile.views, name) {
        (ViewRule::Unnamed, _) | (_, None) => 0,
        (ViewRule::AllOf(names) | ViewRule::OptionalOf(names), Some(n)) => {
            names.iter().position(|&w| w == n).expect("checked view name") as u8
        }
        (ViewRule::PerCartSize, Some(n)) => {
            let domain = ch
                .profile
                .cart_key("sizes")
                .and_then(|k| match k.domain {
                    CartDomain::SubsetOf(words) => Some(words),
                    _ => None,
                })
                .unwrap_or(&[]);
            domain
                .iter()
                .position(|&w| w == n)
                .or_else(|| ch.cart.sizes.iter().position(|w| w == n))
                .expect("checked size view") as u8
        }
        (ViewRule::None, _) => 0,
    }
}

fn compute_call_metrics(
    funcs: &[Func],
    entries: &[Entry],
    code: &[u32],
) -> Result<(u16, u16), CompileError> {
    let n = funcs.len();
    let mut callees = vec![Vec::new(); n];
    for (fi, f) in funcs.iter().enumerate() {
        let mut pc = f.start as usize;
        let end = (f.start + f.len) as usize;
        while pc < end {
            let w = super::format::Word(code[pc]);
            let op = Op::from_byte(w.op()).expect("valid op");
            if op == Op::Call {
                callees[fi].push(usize::from(w.b()));
            }
            pc += 1 + usize::from(op.shape().has_ext());
        }
    }

    let mut depth = vec![0u32; n];
    let mut stack = vec![0u32; n];
    let mut done = vec![false; n];
    fn dfs(
        f: usize,
        funcs: &[Func],
        callees: &[Vec<usize>],
        depth: &mut [u32],
        stack: &mut [u32],
        done: &mut [bool],
    ) {
        if done[f] {
            return;
        }
        for &g in &callees[f] {
            dfs(g, funcs, callees, depth, stack, done);
        }
        depth[f] = 1 + callees[f].iter().map(|&g| depth[g]).max().unwrap_or(0);
        stack[f] = u32::from(funcs[f].regs) + callees[f].iter().map(|&g| stack[g]).max().unwrap_or(0);
        done[f] = true;
    }
    for f in 0..n {
        dfs(f, funcs, &callees, &mut depth, &mut stack, &mut done);
    }

    let max_depth = entries.iter().map(|e| depth[usize::from(e.func)]).max().unwrap_or(0);
    let max_stack = entries.iter().map(|e| stack[usize::from(e.func)]).max().unwrap_or(0);
    if max_depth > u32::from(MAX_DEPTH) || max_stack > u32::from(MAX_STACK) {
        return Err(CompileError::StackOverflow { max_stack, max_depth });
    }
    Ok((max_depth as u16, max_stack as u16))
}

impl FnBuilder<'_, '_, '_> {
    /// The length cell and capacity of the pool `state.<field>`.
    fn pool_place(&mut self, e: &Expr) -> Result<(u16, u16), CompileError> {
        let loc = self.try_resolve_expr_place(e)?.expect("a particle pool lives in state");
        let (StorageRoot::State { base: root, .. }, Type::List(_, cap)) = (&loc.root, &loc.ty) else {
            panic!("compiler bug: a particle pool that is not a state list");
        };
        Ok((*root + loc.static_off, *cap as u16))
    }

    /// G-13: `particles.emit` -> `PEMIT`, `particles.step` -> `PSTEP`.
    /// Arguments are evaluated even for a capacity-0 pool (they may draw from
    /// `rand`); only the instruction is dropped.
    fn compile_pool_call(&mut self, h: &'static HostFn, call: &Call) -> Result<(), CompileError> {
        let emit = h.name == "emit";
        let (list, cap) = self.pool_place(&call.args[0])?;
        let mark = self.regs.mark();
        let (op, count, positional) = if emit { (Op::PoolEmit, EMIT_ARGS, 3) } else { (Op::PoolStep, STEP_ARGS, 0) };
        let base = self.regs.alloc(count)?;
        for i in 0..positional {
            self.compile_expr_coerced(&call.args[usize::from(i) + 1], base + i, &Type::Num)?;
        }
        let opt = call.args.get(usize::from(positional) + 1);
        let mut at = base + positional;
        let fields: &[(&str, [f64; 2], u8)] = if emit {
            &[
                ("speed", [20.0, 60.0], 2),
                ("angle", [0.0, std::f64::consts::TAU], 2),
                ("life", [0.4, 1.2], 2),
                ("size", [1.0, 3.0], 2),
            ]
        } else {
            &[("gravity", [0.0, 0.0], 2), ("drag", [0.0, 0.0], 1)]
        };
        for &(name, default, width) in fields {
            if let Some(e) = opt_entry(opt, name) {
                let ty = if width == 2 { Type::Vec(VecDim::D2) } else { Type::Num };
                self.compile_expr_coerced(e, at, &ty)?;
            } else {
                for (lane, v) in default.into_iter().take(usize::from(width)).enumerate() {
                    self.load_num(at + lane as u8, v)?;
                }
            }
            at += width;
        }
        if cap > 0 {
            self.emit_ext(abc(op, base, 0, 0), ext(list, cap));
        }
        self.regs.free_to(mark);
        Ok(())
    }

    /// `timer.*` lowers to `TIMER` with the tag's slot as an operand, so the
    /// verifier proves every slot reference in range (§16.3 rule 8). The
    /// slot is the tag's index in [`Checked::timer_tags`].
    fn compile_timer_call(&mut self, h: &'static HostFn, call: &Call, dst: Option<u8>) -> Result<(), CompileError> {
        let op = match h.name {
            "after" => TimerOp::After,
            "every" => TimerOp::Every,
            "cancel" => TimerOp::Cancel,
            "clear" => TimerOp::Clear,
            "active" => TimerOp::Active,
            "remaining" => TimerOp::Remaining,
            other => panic!("compiler bug: unknown timer.{other}"),
        };
        let tag = match op {
            TimerOp::Clear => None,
            _ => {
                let ExprKind::Str(tag) = &call.args[0].kind else {
                    panic!("compiler bug: TimerTag is a string literal");
                };
                Some(tag)
            }
        };
        let slot = tag.map_or(0, |tag| {
            self.mcx.ch.timer_tags.iter().position(|t| t == tag).expect("checked timer tag") as u8
        });
        let mark = self.regs.mark();
        let base = match op.regs() {
            0 => 0,
            n => self.regs.alloc(n)?,
        };
        if let (TimerOp::After | TimerOp::Every, Some(tag)) = (op, tag) {
            self.compile_expr_coerced(&call.args[1], base, &Type::Num)?;
            self.load_str(base + 1, tag)?;
        }
        self.emit_abc(Op::Timer, base, op as u8, slot);
        if let (TimerOp::Active | TimerOp::Remaining, Some(out)) = (op, dst) {
            self.emit_mov(out, base);
        }
        self.regs.free_to(mark);
        Ok(())
    }
}

/// Clamps of the physics helpers (`fold::physics`, LANGUAGE.md §11.2).
const PHYS_K_MAX: i16 = 2000;
const PHYS_D_MAX: i16 = 200;
const PHYS_DT_MAX: f64 = 1.0 / 12.0;

impl FnBuilder<'_, '_, '_> {
    /// The §11.2 physics helpers, the formulas of `fold::physics` op by op.
    /// `a` is the first of the arguments' scalar lanes, laid out in order.
    fn emit_physics(&mut self, op: StdOp, a: u8, dst: u8) -> Result<(), CompileError> {
        let k = self.regs.alloc(7)?;
        let (zero, one, t0, t1, t2, t3, t4) = (k, k + 1, k + 2, k + 3, k + 4, k + 5, k + 6);
        self.load_int(zero, 0);
        self.load_int(one, 1);
        match op {
            StdOp::Spring => {
                // x v target k d dt
                self.clamp_const(t0, a + 3, zero, PHYS_K_MAX)?;
                self.clamp_const(t1, a + 4, zero, PHYS_D_MAX)?;
                self.clamp_dt(t2, a + 5, zero)?;
                self.spring_step(dst, dst + 1, [a, a + 1, a + 2], [t0, t1, t2], [t3, t4])?;
            }
            StdOp::Spring2 => {
                // p.x p.y v.x v.y target.x target.y k d dt
                self.clamp_const(t0, a + 6, zero, PHYS_K_MAX)?;
                self.clamp_const(t1, a + 7, zero, PHYS_D_MAX)?;
                self.clamp_dt(t2, a + 8, zero)?;
                self.spring_step(dst, dst + 2, [a, a + 2, a + 4], [t0, t1, t2], [t3, t4])?;
                self.spring_step(dst + 1, dst + 3, [a + 1, a + 3, a + 5], [t0, t1, t2], [t3, t4])?;
            }
            StdOp::Integrate => {
                // p.x p.y v.x v.y a.x a.y dt
                self.clamp_dt(t0, a + 6, zero)?;
                for i in 0..2 {
                    self.emit_abc(Op::Mul, t1, a + 4 + i, t0);
                    self.emit_abc(Op::Add, t2 + i, a + 2 + i, t1);
                }
                for i in 0..2 {
                    self.emit_abc(Op::Mul, t1, t2 + i, t0);
                    self.emit_abc(Op::Add, dst + i, a + i, t1);
                    self.emit_mov(dst + 2 + i, t2 + i);
                }
            }
            StdOp::Bounce => {
                // v.x v.y n.x n.y e
                self.emit_mov(dst, a);
                self.emit_mov(dst + 1, a + 1);
                self.emit_abc(Op::Mul, t0, a, a + 2);
                self.emit_abc(Op::Mul, t1, a + 1, a + 3);
                self.emit_abc(Op::Add, t0, t0, t1);
                let end = self.new_label();
                self.emit_abc(Op::Lt, t1, t0, zero);
                self.emit_jf(t1, end);
                self.emit_abc(Op::Max, t1, a + 4, zero);
                self.emit_abc(Op::Min, t1, t1, one);
                self.emit_abc(Op::Add, t1, t1, one);
                self.emit_abc(Op::Mul, t1, t1, t0);
                for i in 0..2 {
                    self.emit_abc(Op::Mul, t2, t1, a + 2 + i);
                    self.emit_abc(Op::Sub, dst + i, a + i, t2);
                }
                self.mark_label(end);
            }
            StdOp::CollideCircle => {
                // p.x p.y r q.x q.y s
                self.emit_abc(Op::Sub, t0, a, a + 3);
                self.emit_abc(Op::Sub, t1, a + 1, a + 4);
                self.emit_length(t2, t0, t1, t3);
                self.emit_abc(Op::Max, t3, a + 2, zero);
                self.emit_abc(Op::Max, t4, a + 5, zero);
                self.emit_abc(Op::Add, t3, t3, t4);
                self.emit_abc(Op::Sub, t3, t3, t2);
                self.emit_contact(dst, [t0, t1, t2, t3], [zero, t4])?;
            }
            StdOp::CollideBox => {
                // p.x p.y r b.x b.y b.w b.h
                let (px, py, bx, by) = (a, a + 1, a + 3, a + 4);
                let e = self.regs.alloc(5)?;
                let (r, right, bottom, nx, ny) = (e, e + 1, e + 2, e + 3, e + 4);
                self.emit_abc(Op::Max, r, a + 2, zero);
                self.emit_abc(Op::Add, right, bx, a + 5);
                self.emit_abc(Op::Add, bottom, by, a + 6);
                self.emit_abc(Op::Max, t0, px, bx);
                self.emit_abc(Op::Min, t0, t0, right);
                self.emit_abc(Op::Max, t1, py, by);
                self.emit_abc(Op::Min, t1, t1, bottom);
                self.emit_abc(Op::Sub, t0, px, t0);
                self.emit_abc(Op::Sub, t1, py, t1);
                self.emit_length(t2, t0, t1, t3);
                let inside = self.new_label();
                let end = self.new_label();
                self.emit_abc(Op::Lt, t3, zero, t2);
                self.emit_jf(t3, inside);
                self.emit_abc(Op::Sub, t3, r, t2);
                self.emit_contact(dst, [t0, t1, t2, t3], [zero, t4])?;
                self.emit_jmp(end);
                // The centre is inside: the nearest edge, first of left,
                // right, top, bottom on a tie (strict `<`).
                self.mark_label(inside);
                self.emit_abc(Op::Sub, t2, px, bx);
                self.load_int(nx, -1);
                self.load_int(ny, 0);
                let edges = [(right, px, 1i16, 0i16), (py, by, 0, -1), (bottom, py, 0, 1)];
                for (lhs, rhs, ex, ey) in edges {
                    let skip = self.new_label();
                    self.emit_abc(Op::Sub, t3, lhs, rhs);
                    self.emit_abc(Op::Lt, t4, t3, t2);
                    self.emit_jf(t4, skip);
                    self.emit_mov(t2, t3);
                    self.load_int(nx, ex);
                    self.load_int(ny, ey);
                    self.mark_label(skip);
                }
                self.emit_mov(dst, nx);
                self.emit_mov(dst + 1, ny);
                self.emit_abc(Op::Add, dst + 2, r, t2);
                self.mark_label(end);
            }
            _ => unreachable!("not a physics helper"),
        }
        Ok(())
    }

    fn clamp_const(&mut self, dst: u8, src: u8, zero: u8, hi: i16) -> Result<(), CompileError> {
        self.load_int(dst, hi);
        self.emit_abc(Op::Min, dst, src, dst);
        self.emit_abc(Op::Max, dst, dst, zero);
        Ok(())
    }

    fn clamp_dt(&mut self, dst: u8, src: u8, zero: u8) -> Result<(), CompileError> {
        self.load_num(dst, PHYS_DT_MAX)?;
        self.emit_abc(Op::Min, dst, src, dst);
        self.emit_abc(Op::Max, dst, dst, zero);
        Ok(())
    }

    /// `a = k (target − x) − d v; v' = v + a dt; x' = x + v' dt`.
    fn spring_step(&mut self, x_out: u8, v_out: u8, [x, v, target]: [u8; 3], [k, d, dt]: [u8; 3], [s0, s1]: [u8; 2]) -> Result<(), CompileError> {
        self.emit_abc(Op::Sub, s0, target, x);
        self.emit_abc(Op::Mul, s0, k, s0);
        self.emit_abc(Op::Mul, s1, d, v);
        self.emit_abc(Op::Sub, s0, s0, s1);
        self.emit_abc(Op::Mul, s0, s0, dt);
        self.emit_abc(Op::Add, s0, v, s0);
        self.emit_abc(Op::Mul, s1, s0, dt);
        self.emit_abc(Op::Add, x_out, x, s1);
        self.emit_mov(v_out, s0);
        Ok(())
    }

    fn emit_length(&mut self, dst: u8, x: u8, y: u8, tmp: u8) {
        self.emit_abc(Op::Mul, dst, x, x);
        self.emit_abc(Op::Mul, tmp, y, y);
        self.emit_abc(Op::Add, dst, dst, tmp);
        self.emit_abc(Op::Math, dst, dst, 4); // sqrt
    }

    /// `(dx/l, dy/l, depth)` when `depth > 0`, `(0, −1, depth)` when `l = 0`,
    /// else zeros.
    fn emit_contact(&mut self, dst: u8, [dx, dy, l, depth]: [u8; 4], [zero, tmp]: [u8; 2]) -> Result<(), CompileError> {
        let end = self.new_label();
        let apart = self.new_label();
        for i in 0..3 {
            self.load_int(dst + i, 0);
        }
        self.emit_abc(Op::Lt, tmp, zero, depth);
        self.emit_jf(tmp, end);
        self.emit_mov(dst + 2, depth);
        self.emit_abc(Op::Eq, tmp, l, zero);
        self.emit_jf(tmp, apart);
        self.load_int(dst + 1, -1);
        self.emit_jmp(end);
        self.mark_label(apart);
        self.emit_abc(Op::Div, dst, dx, l);
        self.emit_abc(Op::Div, dst + 1, dy, l);
        self.mark_label(end);
        Ok(())
    }
}
