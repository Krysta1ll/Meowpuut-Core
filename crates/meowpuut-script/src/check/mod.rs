//! Names, types, effects, capabilities, tier, taint and counts (LANGUAGE.md
//! §5–§10, §7 steps 1–10 and 12; HOSTS.md §2–§3; CANVAS.md §6–§9). Stage S3.
//!
//! Input: a parsed [`File`] and a host. Output: the typed program
//! [`Checked`], side tables over the tree (which is never mutated), or `None`
//! when an error was reported. The passes, in order:
//!
//! 1. `names`: declare every top-level item (order-free, §4 rule 10), resolve
//!    written types, count what §17.2 limits, reject reserved names.
//! 2. `shade`: shader bindings (`use`, `draw.shade` targets); then the
//!    function signatures (a shader entry's inputs are typed by §10.2).
//! 3. `hosts`: `cart`, `kit { }`, events and views against the profile.
//! 4. `body`: one walk per body (top-level `let`s in dependency order,
//!    functions, handlers, views, `state` initialisers, sprites, legacy
//!    blocks with their slots and generators): name resolution, types,
//!    mutability, static loop bounds, the facts each body has and its calls.
//! 5. `effects`: the call graph (a DAG, depth 16), effect propagation, the
//!    placement rules of §6.2, `draw.push`/`pop` pairing.
//! 6. `shade`: GPU eligibility and the taint rule of §10.3.
//! 7. `hosts`: capabilities and `needs`; then `tier` and `safety`.
//!
//! Extension points: the C-style shader front end (a C body is `E-SHD-008`
//! until L2, SPEC_NOTES 1) and the safety word lists ([`Gate`]).

pub mod sig;
pub mod types;

mod assign;
mod body;
mod call;
mod cx;
mod decl;
mod effects;
mod expr;
mod field;
mod glyph_field;
pub(crate) mod haptic;
mod host_call;
mod hosts;
mod interval;
mod mutate;
mod params;
mod pet;
mod names;
mod ops;
mod safety;
pub mod save;
mod scope;
pub(crate) mod shade;
mod slotpos;
mod stmt;
pub(crate) mod synth;
mod tier;
mod unicode;
mod zj;

pub use effects::{Fact, Facts, ListWrite, Origin};
pub use shade::{ShaderEntry, ShaderPoint};
pub use safety::blocked_literal;
pub use slotpos::SlotKind;

pub(crate) use cx::{name_list, CallSite, Cx, EntrySummary};
pub(crate) use params::{param_step, snap as snap_param};

use std::collections::BTreeMap;

use crate::ast::{Binding, Expr, ExprId, LoopId, Field, File, FnDecl, ParamDecl, SaveField, SpriteDecl, StructDecl};
use crate::diag::Sink;
use crate::host::{CapSet, HostId, HostProfile, KitToken, Tier};
use crate::span::Span;
use crate::ty::{Effect, Type};
use sig::host::{HostConst, HostFn, Ns};
use sig::stdlib::StdFn;

/// The word lists of the safety gate (§7 step 12). They live with the legacy
/// pipeline (`ugc_safety.rs`, SPEC_NOTES 19), which is not in this workspace,
/// so the caller injects them. A word matches case-insensitively: inside a
/// string literal (`E-SAF-001`) or as a whole identifier (`E-SAF-002`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Gate<'l> {
    pub blocked: &'l [&'l str],
}

impl Gate<'static> {
    /// No word list: only the pattern part of the gate runs.
    pub const EMPTY: Gate<'static> = Gate { blocked: &[] };
}

/// A top-level name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Global {
    Param(usize),
    Let(usize),
    Fn(usize),
    Sprite(usize),
    Struct(usize),
}

/// A `params` entry with its type and, for a ranged `num`, its range.
#[derive(Clone, Debug)]
pub struct ParamInfo<'a> {
    pub decl: &'a ParamDecl,
    pub ty: Type,
    pub range: Option<(f64, f64)>,
}

/// The top-level declarations, with their resolved types.
#[derive(Clone, Debug, Default)]
pub struct Globals<'a> {
    pub params: Vec<ParamInfo<'a>>,
    /// A `let`'s type is `None` until its initialiser is checked.
    pub lets: Vec<(&'a Binding, Option<Type>)>,
    /// Every struct and its record type (`None` when it did not resolve).
    pub structs: Vec<(&'a StructDecl, Option<Type>)>,
    pub fns: Vec<&'a FnDecl>,
    pub sprites: Vec<&'a SpriteDecl>,
    pub state: Vec<(&'a Field, Type)>,
    pub save: Vec<(&'a SaveField, Type)>,
    pub names: BTreeMap<String, Global>,
}

impl Globals<'_> {
    pub fn state_field(&self, name: &str) -> Option<usize> {
        self.state.iter().position(|(f, _)| f.name.name == name)
    }

    pub fn save_field(&self, name: &str) -> Option<usize> {
        self.save.iter().position(|(f, _)| f.name.name == name)
    }
}

/// What an expression resolved to, by [`ExprId`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Res {
    /// A checked expression with no name to resolve, such as a literal or operator.
    None,
    /// A local `let`/`var`, a loop variable, a function or event parameter.
    Local,
    Param(usize),
    Let(usize),
    StateField(usize),
    SaveField(usize),
    Kit(&'static KitToken),
    /// A snapshot value: `time.dt`, `box.w`, `battery.level`.
    Snapshot(Ns),
    /// A phrase `L.*`.
    Phrase,
    /// A host constant folded from `cart`, with its value.
    HostConst(HostConst, u32),
    /// A `zj.*` 字景 colour, `0xRRGGBBAA` (CANVAS-LIMITS G-5).
    ZjColor(u32),
    /// A field of a record value (event payloads included).
    RecordField,
    /// A swizzle with this many components.
    Swizzle(u8),
    Builtin(&'static StdFn),
    Host(&'static HostFn),
    User(usize),
    Method(ListMethod),
}

/// The four list operations of §5.2 besides `len`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ListMethod {
    Push,
    Remove,
    RemoveAt,
    Clear,
}

impl ListMethod {
    /// The name of a method that changes the list's length while a `for`
    /// iterates it (`E-MUT-004`); `remove` takes the loop's own variable.
    pub fn mutating_name(self) -> Option<&'static str> {
        match self {
            ListMethod::Push => Some("push"),
            ListMethod::RemoveAt => Some("removeAt"),
            ListMethod::Clear => Some("clear"),
            ListMethod::Remove => None,
        }
    }

    pub fn from_name(name: &str) -> Option<ListMethod> {
        match name {
            "push" => Some(ListMethod::Push),
            "remove" => Some(ListMethod::Remove),
            "removeAt" => Some(ListMethod::RemoveAt),
            "clear" => Some(ListMethod::Clear),
            _ => None,
        }
    }
}

/// What the checker knows about one user function.
#[derive(Clone, Debug, PartialEq)]
pub struct FnInfo {
    pub params: Vec<Type>,
    /// [`Type::Unit`] when no return type is written.
    pub ret: Type,
    /// After propagation over the call graph.
    pub effect: Effect,
    /// Its own body's facts and those of every function it calls.
    pub facts: Facts,
    /// User functions it calls, sorted, without duplicates.
    pub callees: Vec<usize>,
    /// Declares one of the seven GPU-only inputs (§10.3).
    pub tainted: bool,
}

/// The `cart` values the checker folds (§9.2, HOSTS.md §2.3, CANVAS.md §6.2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CartValues {
    /// The capabilities written in `needs`, and where, when it was written.
    pub needs: Option<(Span, CapSet)>,
    pub rate: Option<u16>,
    pub pad_count: u32,
    pub pad_rows: u32,
    /// The `pads` style word: `Some(true)` for `outline`, `Some(false)` for `hidden`, `None` when
    /// the layout's own default applies (CANVAS.md §6.3).
    pub pads_outline: Option<bool>,
    pub steps: u32,
    /// `cart.poster`: ticks run before the poster's `view` (§8.5, `0..=POSTER_FRAMES`).
    pub poster: u32,
    /// `cart.posterLoop`: seconds of the motion poster (CANVAS-LIMITS G-11, `0..=POSTER_LOOP_SECONDS`; 0 = none).
    pub poster_loop: u32,
    /// The members of `session.state` (from `cart.states`).
    pub states: Vec<String>,
    /// The named views `cart.sizes` requires.
    pub sizes: Vec<String>,
    /// `pet.outfit`'s wardrobe set id (`P§1`, 128..191).
    pub set: Option<u16>,
}

/// The typed program: side tables over the borrowed tree.
#[derive(Clone, Debug)]
pub struct Checked<'a> {
    pub file: &'a File,
    pub source: &'a str,
    pub host: HostId,
    pub profile: &'static HostProfile,
    pub tier: Tier,
    /// Every capability the program uses (`device` included).
    pub caps: CapSet,
    pub globals: Globals<'a>,
    /// By [`ExprId`]; `None` where the checker recorded no type.
    pub types: Vec<Option<Type>>,
    /// By [`ExprId`]; `None` where the checker recorded nothing.
    pub res: Vec<Option<Res>>,
    /// Iteration bound of every loop and generator, by [`LoopId`]; `None`
    /// where the checker recorded none.
    pub loops: Vec<Option<u64>>,
    pub fns: Vec<FnInfo>,
    /// Every function, callees before callers.
    pub fn_order: Vec<usize>,
    /// Every top-level `let`, each after the lets it uses (§6.1).
    pub let_order: Vec<usize>,
    pub cart: CartValues,
    pub shaders: Vec<ShaderEntry>,
    /// The position kind of every slot, by the slot expression's id (§3.1).
    pub slots: BTreeMap<ExprId, SlotKind>,
    /// All `state` cells, particle pools included.
    pub state_slots: u32,
    /// The cells of the particle pools, which the host budgets apart (G-07).
    pub pool_slots: u32,
    /// Flattened `MSB1` cells of `save` (§16.5a).
    pub save_slots: u32,
    /// The distinct `asset.image` ids; an id's index is its slot `0..3` (§9.5).
    pub images: Vec<String>,
    /// The distinct `TimerTag` literals in source order; a tag's index is its
    /// timer slot `0..7` (§6.7).
    pub timer_tags: Vec<String>,
    /// G-15: `haptic.pattern(segs)` calls to fold into `ext_table.fx_table`.
    pub haptic_pattern_calls: Vec<(ExprId, Expr, Span)>,
}

impl Checked<'_> {
    /// The type the checker recorded for `id`; `None` when it recorded
    /// none, which is distinct from a real [`Type::Unit`].
    pub fn ty(&self, id: ExprId) -> Option<&Type> {
        self.types.get(id.0 as usize)?.as_ref()
    }

    /// The static iteration bound of a loop or generator.
    pub fn loop_bound(&self, id: LoopId) -> Option<u64> {
        self.loops.get(id.0 as usize).copied().flatten()
    }

    /// What `id` resolved to. A checked literal has `Some(Res::None)`;
    /// an unvisited or unknown id has `None`.
    pub fn res(&self, id: ExprId) -> Option<Res> {
        self.res.get(id.0 as usize).copied().flatten()
    }

    /// `MSB1` `schema_hash` of this program's `save` layout (§16.5a).
    pub fn save_schema_hash(&self) -> [u8; 32] {
        save::schema_hash(self.globals.save.iter().map(|(f, t)| (f.name.name.as_str(), t)))
    }

    /// The capabilities `needs` should list: what is used, minus `device`,
    /// which is never written (§8.2).
    pub fn needs(&self) -> CapSet {
        // A host without a `needs` key (the pet hosts, PET_OUTFIT §1.1) has
        // nowhere to write it.
        if !self.profile.cart_keys.iter().any(|k| matches!(k.domain, crate::host::CartDomain::Caps)) {
            return CapSet::EMPTY;
        }
        self.caps.iter().filter(|c| !c.is_implicit()).fold(CapSet::EMPTY, CapSet::with)
    }
}

/// Checks a parsed file for a host with no safety word list.
pub fn analyze<'a>(file: &'a File, source: &'a str, host: HostId, sink: &mut Sink) -> Option<Checked<'a>> {
    analyze_with(file, source, host, Gate::EMPTY, sink)
}

/// [`analyze`] with the safety gate's word list.
pub fn analyze_with<'a>(
    file: &'a File,
    source: &'a str,
    host: HostId,
    gate: Gate<'_>,
    sink: &mut Sink,
) -> Option<Checked<'a>> {
    analyze_with_policy(file, source, host, gate, &|_| None, sink)
}

pub(crate) fn analyze_with_policy<'a>(
    file: &'a File,
    source: &'a str,
    host: HostId,
    gate: Gate<'_>,
    literal_policy: &dyn Fn(&str) -> Option<String>,
    sink: &mut Sink,
) -> Option<Checked<'a>> {
    let mut cx = Cx::new(file, source, host, sink);
    names::declare(&mut cx);
    if cx.stop {
        return None;
    }
    shade::bind(&mut cx);
    names::signatures(&mut cx);
    hosts::cart(&mut cx);
    hosts::kit_block(&mut cx);
    hosts::entry_points(&mut cx);
    body::lets(&mut cx);
    body::functions(&mut cx);
    body::entries(&mut cx);
    decl::blocks(&mut cx);
    pet::items(&mut cx);
    effects::graph(&mut cx);
    effects::placement(&mut cx);
    haptic::check_constancy(&mut cx);
    if cx.has_synth {
        synth::check_const(&mut cx);
    }
    mutate::through_calls(&mut cx);
    shade::gpu(&mut cx);
    hosts::capabilities(&mut cx);
    hosts::kit_literals(&mut cx);
    tier::infer(&mut cx);
    safety::gate(&mut cx, gate, literal_policy);
    let has_synth = cx.has_synth;
    let checked = cx.finish()?;
    if !checked.haptic_pattern_calls.is_empty() {
        haptic::resolve_haptic_patterns(&checked, &crate::fold::ParamOverrides::default(), sink)?;
    }
    if has_synth {
        synth::fold_and_validate(&checked, sink);
        if sink.has_errors() {
            return None;
        }
    }
    Some(checked)
}
