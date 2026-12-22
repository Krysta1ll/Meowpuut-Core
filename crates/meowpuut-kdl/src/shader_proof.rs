//! A static proof that a custom shader cannot flash, from its text alone (batch 12, `flash.rs` §2.2).
//!
//! The flash meter judges pictures at instants it picks. A shader's `time` is the host's GPU clock, an arbitrary function
//! of which can strobe at any rate and any moment, so no choice of instants is exhaustive. The shader is therefore
//! either **proven slow** here, for every pixel and every time, or refused: the gate never judges it by sampling.
//!
//! # What is proven
//!
//! The parsed GLSL ([`Program`], the very text the reference raster runs) is abstractly executed once. Each component
//! of each value carries: the interval it can take over all pixels and all time; `d`, a bound of |dv/dt| per second
//! between switches; `rho`, a bound of the switches (discontinuities) per second; `jump`, the largest switch; and, when the
//! value is an *affine ramp of the clock* (`a·t + u`, `u` not depending on the clock), the bound of `|a|`.
//!
//! Inputs. The clock (`mew_time`, `mew_idleAge`, `mew_transitionAge`) is a ramp of slope 1. The tap inputs
//! (`mew_energy`, `mew_hitUV`, `mew_hitAge`, `mew_pressAge`, `mew_wpm`, `mew_combo`, `mew_tapCount`) are *not* the clock:
//! they are unknown values over their ranges, and `reads_taps` records that the shader reads them, because what they do
//! is decided by the taps, which the pixel replay measures at the tap instants. Everything else the host supplies is an
//! unknown value over its range.
//!
//! Continuous operations propagate `d` by the Lipschitz bound of the operation over the operand ranges. A *switching*
//! operation (`fract`, `floor`, `ceil`, `mod`, `step`, `sign`, a comparison, a ternary or `if` on a clock-dependent
//! condition, `bool(x)`) is allowed only on an affine ramp of the clock, where its switches are countable: `fract`, `floor`
//! and `ceil` switch `|a|` times a second, `mod(x, m)` `|a|/m`; `step`, `sign` and a comparison against a value the
//! clock does not touch cross their level at most once on a ramp, which is booked as one a second (so a shader may
//! hold one such edge). On anything else (`step(0.0, sin(time * 40.0))`, `fract(sin(time) * 43758.0)`, a loop bound
//! that depends on the clock) the proof stops with [`ShaderRefusal::Unprovable`] and a text that says how to write it.
//!
//! # The limit
//!
//! The output is the shader's premultiplied colour. Its total variation per second is
//! `tv = 0.2126·tv_r + 0.7152·tv_g + 0.0722·tv_b + tv_a`, with `tv_c = d_c + rho_c · jump_c` (alpha counts in full: it
//! fades the deck, whose luminance is at most 1).
//!
//! More than 3 flashes in a second needs more than 3 opposing pairs, i.e. at least 7 changes of at least 0.1 in
//! opposing directions inside one second (the first change of a pair is the second's start), so a pixel's luminance must
//! travel at least 0.7 in that second. A shader with `tv < 0.7` cannot do it alone, at any pixel and any time. The shader's
//! picture adds to the keyboard's own effects in the same pixel, so the limit leaves headroom:
//! [`TV_LIMIT`] = 0.5, and the flash meter lowers its step from 0.1 to 0.08 in a variant that has a proven shader
//! (what a drift of 0.5 a second can add inside one flash's own 0.1 s is 0.05; the step is lowered by 0.02, the
//! rest is the headroom of 0.2 between 0.5 and 0.7).
//!
//! A bound is conservative where an exact one would need more than interval arithmetic (a smooth step over a ramp
//! counts its steepest slope for the whole second; a product counts both factors' changes in full); a shader
//! that is safe but not provable is refused, with the text that tells the author to widen or slow it.

use std::collections::HashMap;
use crate::ref_shader::{Bi, Callee, Expr, Op, Program, Stmt, Var};

/// The most total variation of luminance per second a shader may have and still be admitted (see the module doc).
pub const TV_LIMIT: f32 = 0.5;
/// The most total linear variation per second a saturated-red output may have (WCAG saturated red flash rule).
pub const RED_TV_LIMIT: f32 = 0.35;
/// Sub-Nyquist derivative ceiling in the active `[0, 1]` tap pass.
const TAP_DERIV_LIMIT: f32 = 60.0;

/// What the meter's pass over the window costs, in units per pixel *per backdrop* in halves: a pixel is a compare and a
/// few flops against a raster pixel's blend and sdf (measured ~0.4 of a unit), so the two backdrops together cost one.
pub const STEP_WITH_SHADER: f32 = 0.08;

/// The most expression evaluations a proof may spend before it gives up (a proof is part of a compile).
const PROOF_STEPS: usize = 400_000;
/// The most loop iterations unrolled in all, the language's fuel for one pixel.
const UNROLL_MAX: usize = 2000;
/// Function call depth.
const CALL_DEPTH: usize = 24;

const INF: f32 = f32::INFINITY;

/// What a proven shader does with the clock and the taps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShaderProof {
    /// Total variation of luminance per second, at the worst pixel and time (below [`TV_LIMIT`] when proven).
    pub tv_per_s: f32,
    /// The continuous part of it: the bound of |dY/dt|.
    pub drift_per_s: f32,
    /// The most switches a second any output channel can have (a scrolling `fract` ramp: its speed).
    pub sweeps_per_s: f32,
    /// The shader reads a tap input (`energy`, `hitAge`, `pressAge`, `hitUV`, `wpm`, `combo`, `tapCount`).
    pub reads_taps: bool,
    /// The shader reads `mew_pressAge`.
    pub reads_press_age: bool,
    /// The picture depends on the clock.
    pub uses_clock: bool,
}

/// Why a shader is not admitted.
#[derive(Clone, Debug, PartialEq)]
pub enum ShaderRefusal {
    /// The proof cannot bound this construct; the text says how to write it provably.
    Unprovable(String),
    /// Proven, and too fast: `tv` is over the limit of `bound`.
    TooFast { tv: f32, bound: FlashBound },
    /// The proof ran out of steps (a shader too large to analyse inside a compile).
    TooBig,
}

/// Which of the gate's two limits a too-fast shader is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlashBound {
    /// [`TV_LIMIT`], on luminance.
    Luminance,
    /// [`RED_TV_LIMIT`], on a saturated red.
    SaturatedRed,
}

impl FlashBound {
    #[must_use]
    pub const fn limit(self) -> f32 {
        match self {
            Self::Luminance => TV_LIMIT,
            Self::SaturatedRed => RED_TV_LIMIT,
        }
    }
}

impl std::fmt::Display for ShaderRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const WAY_OUT: &str = "slow its clock (`time * 0.3` instead of `time * 3.0`), lower its contrast, or blend it with less opacity";
        match self {
            Self::Unprovable(why) => f.write_str(why),
            Self::TooFast { tv, bound: FlashBound::Luminance } => {
                write!(f, "the shader's colour can change by {tv:.2} a second, more than the {TV_LIMIT} a second the flash gate allows: {WAY_OUT}")
            }
            Self::TooFast { tv, bound: FlashBound::SaturatedRed } => write!(
                f,
                "the shader's saturated red can change by {tv:.2} a second, more than the {RED_TV_LIMIT} a second the flash gate \
                 allows for saturated red: {WAY_OUT}, or mix less red into it"
            ),
            Self::TooBig => f.write_str("the shader is too long for the flash gate to analyse: shorten its loops and helpers"),
        }
    }
}

impl std::error::Error for ShaderRefusal {}

fn teach(op: &str) -> ShaderRefusal {
    ShaderRefusal::Unprovable(format!(
        "`{op}` of a value that is not a plain ramp of the clock can switch faster than the flash gate can bound \
         (`step(0.0, sin(time * 40.0))` strobes at any rate you write). Use a smooth blend such as \
         `smoothstep(-0.2, 0.2, sin(time * 0.5))`, or apply `{op}` only to `time * k + position` with a small `k` (a scroll)"
    ))
}

fn refuse(why: &str) -> ShaderRefusal {
    ShaderRefusal::Unprovable(format!(
        "{why}: the flash gate cannot bound how fast this shader changes with the clock; rewrite it with smooth functions \
         (`sin`, `smoothstep`, `mix`) of `time * k` with a small `k`"
    ))
}

// ------------------------------------------------------------------------------------------------------------------

fn m(x: f32, y: f32) -> f32 {
    if x == 0.0 || y == 0.0 { 0.0 } else { x * y }
}

fn srgb_lin(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn gamma_lip(hi: f32) -> f32 {
    let hi = hi.clamp(0.0, 1.0);
    if hi <= 0.04045 { 1.0 / 12.92 } else { (2.4 / 1.055) * ((hi + 0.055) / 1.055).powf(1.4) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TapPass {
    Off,
    Scaled,
    Full,
}

#[derive(Default)]
struct SymTab {
    next: u32,
    consts: HashMap<u32, u32>,
    ops: HashMap<(u8, u32, u32, u32), u32>,
}

impl SymTab {
    fn fresh(&mut self) -> u32 {
        self.next = self.next.saturating_add(1).max(1);
        self.next
    }
    fn konst(&mut self, x: f32) -> u32 {
        let bits = if x == 0.0 { 0.0f32 } else { x }.to_bits();
        if let Some(&s) = self.consts.get(&bits) {
            return s;
        }
        let s = self.fresh();
        self.consts.insert(bits, s);
        s
    }
    fn op(&mut self, tag: u8, a: u32, b: u32, c: u32) -> u32 {
        if a == 0 && b == 0 && c == 0 {
            return self.fresh();
        }
        let key = (tag, a, b, c);
        if let Some(&s) = self.ops.get(&key) {
            return s;
        }
        let s = self.fresh();
        self.ops.insert(key, s);
        s
    }
}

struct Ctx {
    syms: SymTab,
    tap_pass: TapPass,
}

impl Ctx {
    fn new(tap_pass: TapPass) -> Self {
        Self { syms: SymTab::default(), tap_pass }
    }
    fn in_tap(&self) -> bool {
        self.tap_pass != TapPass::Off
    }
    fn k(&mut self, x: f32) -> C {
        let sym = self.syms.konst(x);
        C { lo: x, hi: x, raw_hi: x.max(0.0), aff: None, d: 0.0, rho: 0.0, jump: 0.0, taint: false, unbounded: false, sym }
    }
    fn range(&mut self, lo: f32, hi: f32) -> C {
        if lo == hi {
            return self.k(lo);
        }
        let sym = self.syms.fresh();
        C { lo, hi, raw_hi: hi.max(0.0), aff: None, d: 0.0, rho: 0.0, jump: 0.0, taint: false, unbounded: false, sym }
    }
    fn clock(&mut self) -> C {
        let sym = self.syms.fresh();
        C { lo: 0.0, hi: 0.0, raw_hi: INF, aff: Some(1.0), d: 1.0, rho: 0.0, jump: 0.0, taint: true, unbounded: true, sym }
    }
    fn bounded_ramp(&mut self, lo: f32, hi: f32) -> C {
        let sym = self.syms.fresh();
        C { lo, hi, raw_hi: hi.max(0.0), aff: Some(1.0), d: 1.0, rho: 0.0, jump: 0.0, taint: true, unbounded: false, sym }
    }
}

/// One component. See the module doc.
#[derive(Clone, Copy, Debug)]
struct C {
    lo: f32,
    hi: f32,
    raw_hi: f32,
    /// `Some(|a|)`: the value is `a·t + u` with `u` in `[lo, hi]`.
    aff: Option<f32>,
    d: f32,
    rho: f32,
    jump: f32,
    taint: bool,
    unbounded: bool,
    sym: u32,
}

impl C {
    const fn k(x: f32) -> C {
        let raw_hi = if x > 0.0 { x } else { 0.0 };
        C { lo: x, hi: x, raw_hi, aff: None, d: 0.0, rho: 0.0, jump: 0.0, taint: false, unbounded: false, sym: 0 }
    }
    fn r(&self) -> (f32, f32) {
        if self.unbounded { (-INF, INF) } else { (self.lo, self.hi) }
    }
    fn amax(&self) -> f32 {
        let (l, h) = self.r();
        l.abs().max(h.abs())
    }
    fn singleton(&self) -> Option<f32> {
        (!self.taint && !self.unbounded && self.aff.is_none() && self.lo == self.hi).then_some(self.lo)
    }
    /// `a` through a function with Lipschitz bound `l` whose output stays in `[lo, hi]`.
    fn lip(&self, ctx: &mut Ctx, tag: u8, l: f32, lo: f32, hi: f32) -> C {
        if !self.taint {
            return ctx.range(lo, hi);
        }
        let span = hi - lo;
        C {
            lo,
            hi,
            raw_hi: hi.max(0.0),
            aff: None,
            d: m(l, self.d),
            rho: self.rho,
            jump: if span.is_finite() { m(l, self.jump).min(span) } else { m(l, self.jump) },
            taint: true,
            unbounded: false,
            sym: ctx.syms.op(tag, self.sym, 0, 0),
        }
    }
}

const OP_NEG: u8 = 1;
const OP_ADD: u8 = 2;
const OP_MUL: u8 = 3;
const OP_JOIN: u8 = 4;
const OP_MERGE: u8 = 5;
const OP_COND: u8 = 6;
const OP_TRUTH: u8 = 7;
const OP_AND_OR: u8 = 8;
const OP_CMP: u8 = 9;
const OP_MIN: u8 = 10;
const OP_MAX: u8 = 11;
const OP_SMOOTH: u8 = 12;
const OP_LEN: u8 = 13;
const OP_SW_SIGN: u8 = 14;
const OP_SW_FLOOR: u8 = 15;
const OP_SW_CEIL: u8 = 16;
const OP_SW_FRACT: u8 = 17;
const OP_SW_MOD: u8 = 18;
const OP_SW_STEP: u8 = 19;
const OP_BI_BASE: u8 = 20;

fn join(ctx: &mut Ctx, a: C, b: C) -> C {
    let (la, ha) = a.r();
    let (lb, hb) = b.r();
    let aff = match (a.aff, b.aff) {
        (Some(x), Some(y)) => Some(x.max(y)),
        _ => None,
    };
    let unbounded = aff.is_some() && (a.unbounded || b.unbounded);
    let (lo, hi) = if unbounded { (a.lo.min(b.lo), a.hi.max(b.hi)) } else { (la.min(lb), ha.max(hb)) };
    let sym = if a.sym == b.sym && a.sym != 0 { a.sym } else { ctx.syms.op(OP_JOIN, a.sym, b.sym, 0) };
    C {
        lo,
        hi,
        raw_hi: a.raw_hi.max(b.raw_hi),
        aff,
        d: a.d.max(b.d),
        rho: a.rho.max(b.rho),
        jump: a.jump.max(b.jump),
        taint: a.taint || b.taint,
        unbounded,
        sym,
    }
}

/// What a switch between `a` and `b` on the condition `cc` makes of a component.
fn merge_c(ctx: &mut Ctx, cc: C, a: C, b: C) -> C {
    let mut j = join(ctx, a, b);
    if cc.taint {
        let (l, h) = (a.r().0.min(b.r().0), a.r().1.max(b.r().1));
        let span = if (h - l).is_nan() { INF } else { h - l };
        j.rho += cc.rho.max(1.0);
        j.jump = j.jump.max(span);
        j.aff = None;
        j.unbounded = false;
        j.lo = l;
        j.hi = h;
        j.raw_hi = a.raw_hi.max(b.raw_hi).max(h.max(0.0));
        j.taint = true;
        j.sym = ctx.syms.op(OP_MERGE, cc.sym, a.sym, b.sym);
    }
    j
}

fn add(ctx: &mut Ctx, a: C, b: C) -> C {
    let sym = ctx.syms.op(OP_ADD, a.sym, b.sym, 0);
    let raw_hi = a.raw_hi + b.raw_hi;
    match (a.aff, b.aff) {
        (Some(x), Some(y)) => C {
            lo: a.lo + b.lo,
            hi: a.hi + b.hi,
            raw_hi,
            aff: Some(x + y),
            d: x + y,
            rho: 0.0,
            jump: 0.0,
            taint: true,
            unbounded: a.unbounded || b.unbounded,
            sym,
        },
        (Some(x), None) if !b.taint => C {
            lo: a.lo + b.lo,
            hi: a.hi + b.hi,
            raw_hi,
            aff: Some(x),
            d: x,
            rho: 0.0,
            jump: 0.0,
            taint: true,
            unbounded: a.unbounded,
            sym,
        },
        (None, Some(y)) if !a.taint => C {
            lo: a.lo + b.lo,
            hi: a.hi + b.hi,
            raw_hi,
            aff: Some(y),
            d: y,
            rho: 0.0,
            jump: 0.0,
            taint: true,
            unbounded: b.unbounded,
            sym,
        },
        _ => {
            let (la, ha) = a.r();
            let (lb, hb) = b.r();
            let taint = a.taint || b.taint;
            C {
                lo: la + lb,
                hi: ha + hb,
                raw_hi: raw_hi.max((ha + hb).max(0.0)),
                aff: None,
                d: a.d + b.d,
                rho: a.rho + b.rho,
                jump: a.jump + b.jump,
                taint,
                unbounded: false,
                sym,
            }
        }
    }
}

fn neg(ctx: &mut Ctx, a: C) -> C {
    let lo_bound = if a.unbounded { INF } else { (-a.lo).max(0.0) };
    C { lo: -a.hi, hi: -a.lo, raw_hi: lo_bound, sym: ctx.syms.op(OP_NEG, a.sym, 0, 0), ..a }
}

fn mul(ctx: &mut Ctx, a: C, b: C) -> C {
    let prod = |x: (f32, f32), y: (f32, f32)| {
        let p = [m(x.0, y.0), m(x.0, y.1), m(x.1, y.0), m(x.1, y.1)];
        (p.iter().copied().fold(INF, f32::min), p.iter().copied().fold(-INF, f32::max))
    };
    let sym = ctx.syms.op(OP_MUL, a.sym, b.sym, 0);
    if !a.taint && !b.taint {
        let (lo, hi) = prod(a.r(), b.r());
        let raw_hi = hi.max(m(a.raw_hi, b.raw_hi)).max(0.0);
        return C { lo, hi, raw_hi, aff: None, d: 0.0, rho: 0.0, jump: 0.0, taint: false, unbounded: false, sym };
    }
    if let (Some(s), false) = (a.aff, b.taint) {
        let (lo, hi) = prod((a.lo, a.hi), b.r());
        let s = m(s, b.amax());
        let raw_hi = if a.unbounded { INF } else { hi.max(m(a.raw_hi, b.raw_hi)).max(0.0) };
        return C { lo, hi, raw_hi, aff: Some(s), d: s, rho: 0.0, jump: 0.0, taint: true, unbounded: a.unbounded, sym };
    }
    if let (Some(s), false) = (b.aff, a.taint) {
        let (lo, hi) = prod((b.lo, b.hi), a.r());
        let s = m(s, a.amax());
        let raw_hi = if b.unbounded { INF } else { hi.max(m(a.raw_hi, b.raw_hi)).max(0.0) };
        return C { lo, hi, raw_hi, aff: Some(s), d: s, rho: 0.0, jump: 0.0, taint: true, unbounded: b.unbounded, sym };
    }
    let (lo, hi) = prod(a.r(), b.r());
    let jump = m(a.amax(), b.jump) + m(b.amax(), a.jump);
    let jump = if (hi - lo).is_finite() { jump.min(hi - lo) } else { jump };
    let raw_hi = hi.max(m(a.raw_hi, b.raw_hi)).max(m(a.amax(), b.raw_hi)).max(m(b.amax(), a.raw_hi)).max(0.0);
    C {
        lo,
        hi,
        raw_hi,
        aff: None,
        d: m(a.amax(), b.d) + m(b.amax(), a.d),
        rho: a.rho + b.rho,
        jump,
        taint: true,
        unbounded: false,
        sym,
    }
}

fn div(ctx: &mut Ctx, a: C, b: C) -> Result<C, ShaderRefusal> {
    let (l, h) = b.r();
    if b.taint {
        if !ctx.in_tap() || b.unbounded {
            return Err(refuse("a division by a value that follows the clock"));
        }
        if l <= 1.0e-3 && h >= -1.0e-3 {
            return Err(refuse("a division by a tap value that can reach 0"));
        }
        let (inv_a, inv_b) = (1.0 / h, 1.0 / l);
        let (inv_lo, inv_hi) = (inv_a.min(inv_b), inv_a.max(inv_b));
        let min_abs = l.abs().min(h.abs());
        let inv = b.lip(ctx, OP_BI_BASE + 31, 1.0 / (min_abs * min_abs), inv_lo, inv_hi);
        let res = mul(ctx, a, inv);
        if !res.d.is_finite() || res.d > TAP_DERIV_LIMIT {
            return Err(refuse("a division by a tap value that changes too steeply"));
        }
        return Ok(res);
    }
    if l > 0.0 || h < 0.0 {
        let (lo, hi) = (1.0 / h, 1.0 / l);
        let (lo, hi) = (lo.min(hi), lo.max(hi));
        let inv = ctx.range(lo, hi);
        return Ok(mul(ctx, a, inv));
    }
    if a.taint {
        return Err(refuse("a division by a value that can reach 0"));
    }
    Ok(ctx.range(-INF, INF))
}

// ------------------------------------------------------------------------------------------------------------------

/// 1..=4 components.
#[derive(Clone, Copy, Debug)]
struct V {
    n: u8,
    c: [C; 4],
}

impl V {
    fn scalar(c: C) -> V {
        V { n: 1, c: [c, C::k(0.0), C::k(0.0), C::k(0.0)] }
    }
    fn vec(n: u8, c: C) -> V {
        V { n, c: [c; 4] }
    }
    fn comp(&self, i: usize) -> C {
        self.c[if self.n == 1 { 0 } else { i }]
    }
    fn get(&self) -> &[C] {
        &self.c[..usize::from(self.n)]
    }
}

type R<T> = Result<T, ShaderRefusal>;

fn zip(ctx: &mut Ctx, a: V, b: V, mut f: impl FnMut(&mut Ctx, C, C) -> R<C>) -> R<V> {
    let n = a.n.max(b.n);
    let mut c = [C::k(0.0); 4];
    for (i, o) in c.iter_mut().enumerate().take(usize::from(n)) {
        *o = f(ctx, a.comp(i), b.comp(i))?;
    }
    Ok(V { n, c })
}

fn map(ctx: &mut Ctx, a: V, mut f: impl FnMut(&mut Ctx, C) -> R<C>) -> R<V> {
    let mut c = a.c;
    for x in c.iter_mut().take(usize::from(a.n)) {
        *x = f(ctx, *x)?;
    }
    Ok(V { n: a.n, c })
}

/// A switch on an affine ramp of the clock: `rho` switches a second of size `jump`, the value in `[lo, hi]`.
fn switch(ctx: &mut Ctx, tag: u8, a: C, b_sym: u32, op: &str, lo: f32, hi: f32, rho: impl Fn(f32) -> f32, jump: f32, d: impl Fn(f32) -> f32) -> R<C> {
    if !a.taint {
        return Ok(ctx.range(lo, hi));
    }
    if ctx.in_tap() {
        return Err(refuse("a discontinuous step or sawtooth on a tap input cannot be proven alias-free; use smoothstep"));
    }
    match a.aff {
        Some(s) => Ok(C {
            lo,
            hi,
            raw_hi: hi.max(0.0),
            aff: None,
            d: d(s),
            rho: rho(s),
            jump,
            taint: true,
            unbounded: false,
            sym: ctx.syms.op(tag, a.sym, b_sym, 0),
        }),
        None => Err(teach(op)),
    }
}

const TAP_NAMES: [&str; 7] = ["mew_energy", "mew_hitUV", "mew_hitAge", "mew_pressAge", "mew_wpm", "mew_combo", "mew_tapCount"];

enum Flow {
    Next,
    Ret(Option<V>),
    Break,
    Continue,
}

struct Prover<'p> {
    prog: &'p Program,
    globals: Vec<V>,
    steps: usize,
    unrolled: usize,
    taps: Vec<bool>,
    press_age: Vec<bool>,
    reads_taps: bool,
    reads_press_age: bool,
    ctx: Ctx,
}

type Locals = Vec<Option<V>>;

impl Prover<'_> {
    fn tick(&mut self) -> R<()> {
        self.steps += 1;
        if self.steps > PROOF_STEPS { Err(ShaderRefusal::TooBig) } else { Ok(()) }
    }

    fn expr(&mut self, e: &Expr, l: &mut Locals, depth: usize) -> R<V> {
        self.tick()?;
        Ok(match e {
            Expr::Num(x) => V::scalar(self.ctx.k(*x)),
            Expr::Bool(b) => V::scalar(self.ctx.k(f32::from(u8::from(*b)))),
            Expr::Var(Var::Local(s)) => l[*s].unwrap_or_else(|| V::scalar(C::k(0.0))),
            Expr::Var(Var::Global(g)) => {
                self.reads_taps |= self.taps[*g];
                self.reads_press_age |= self.press_age[*g];
                self.globals[*g]
            }
            Expr::Neg(a) => {
                let v = self.expr(a, l, depth)?;
                map(&mut self.ctx, v, |ctx, c| Ok(neg(ctx, c)))?
            }
            Expr::Not(a) => {
                let v = self.expr(a, l, depth)?;
                V::scalar(truth(&mut self.ctx, v.c[0], "!")?)
            }
            Expr::Swizzle(a, ix) => {
                let v = self.expr(a, l, depth)?;
                let mut c = [C::k(0.0); 4];
                for (o, &i) in c.iter_mut().zip(ix) {
                    *o = v.comp(usize::from(i));
                }
                V { n: ix.len() as u8, c }
            }
            Expr::Tern(c, a, b) => {
                let cv = self.expr(c, l, depth)?;
                let cc = cond(&mut self.ctx, cv.c[0])?;
                if let Some(x) = cc.singleton() {
                    return self.expr(if x != 0.0 { a } else { b }, l, depth);
                }
                let (va, vb) = (self.expr(a, l, depth)?, self.expr(b, l, depth)?);
                merge_v(&mut self.ctx, cc, va, vb)
            }
            Expr::Bin(op, a, b) => {
                let (va, vb) = (self.expr(a, l, depth)?, self.expr(b, l, depth)?);
                bin(&mut self.ctx, *op, va, vb)?
            }
            Expr::Call(callee, args) => {
                let mut vals = Vec::with_capacity(args.len());
                for a in args {
                    vals.push(self.expr(a, l, depth)?);
                }
                match callee {
                    Callee::User(ix) => self.call(*ix, vals, depth)?,
                    Callee::Builtin(b) => apply(&mut self.ctx, *b, &vals)?,
                    Callee::Ctor(n, is_bool) => ctor(&mut self.ctx, *n, *is_bool, &vals)?,
                }
            }
        })
    }

    fn call(&mut self, ix: usize, args: Vec<V>, depth: usize) -> R<V> {
        if depth >= CALL_DEPTH {
            return Err(ShaderRefusal::TooBig);
        }
        let f = &self.prog.funcs[ix];
        let mut locals: Locals = vec![None; f.slots];
        for (&slot, v) in f.params.iter().zip(args) {
            locals[slot] = Some(v);
        }
        let body = f.body.clone();
        Ok(match self.exec(&body, &mut locals, depth + 1)? {
            Flow::Ret(Some(v)) => v,
            _ => V::scalar(C::k(0.0)),
        })
    }

    fn write(&mut self, var: Var, l: &mut Locals, v: V) {
        match var {
            Var::Local(s) => l[s] = Some(v),
            Var::Global(g) => self.globals[g] = v,
        }
    }

    fn read(&self, var: Var, l: &Locals) -> V {
        match var {
            Var::Local(s) => l[s].unwrap_or_else(|| V::scalar(C::k(0.0))),
            Var::Global(g) => self.globals[g],
        }
    }

    fn exec(&mut self, body: &[Stmt], l: &mut Locals, depth: usize) -> R<Flow> {
        for (i, s) in body.iter().enumerate() {
            self.tick()?;
            match s {
                Stmt::Decl(slot, init) => {
                    let v = match init {
                        Some(e) => self.expr(e, l, depth)?,
                        None => V::vec(4, C::k(0.0)),
                    };
                    l[*slot] = Some(v);
                }
                Stmt::Assign(var, swz, op, rhs) => {
                    let mut v = self.expr(rhs, l, depth)?;
                    let cur = self.read(*var, l);
                    match swz {
                        None => {
                            if let Some(op) = op {
                                v = bin(&mut self.ctx, *op, cur, v)?;
                            }
                            self.write(*var, l, v);
                        }
                        Some(ix) => {
                            let mut part = V { n: ix.len() as u8, c: [C::k(0.0); 4] };
                            for (k, &j) in ix.iter().enumerate() {
                                part.c[k] = cur.comp(usize::from(j));
                            }
                            if let Some(op) = op {
                                v = bin(&mut self.ctx, *op, part, v)?;
                            }
                            let mut out = cur;
                            if out.n < 4 {
                                out.n = out.n.max(ix.iter().copied().max().unwrap_or(0) + 1);
                            }
                            for (k, &j) in ix.iter().enumerate() {
                                out.c[usize::from(j)] = v.comp(k);
                            }
                            self.write(*var, l, out);
                        }
                    }
                }
                Stmt::If(c, t, e) => {
                    let cv = self.expr(c, l, depth)?;
                    let cc = cond(&mut self.ctx, cv.c[0])?;
                    let rest = &body[i + 1..];
                    if let Some(x) = cc.singleton() {
                        let mut path: Vec<Stmt> = if x != 0.0 { t.clone() } else { e.clone() };
                        path.extend_from_slice(rest);
                        return self.exec(&path, l, depth);
                    }
                    // Both ways, each followed by what comes after the `if`, then the two outcomes are merged.
                    let (g0, l0) = (self.globals.clone(), l.clone());
                    let mut path: Vec<Stmt> = t.clone();
                    path.extend_from_slice(rest);
                    let ft = self.exec(&path, l, depth)?;
                    let (g1, l1) = (std::mem::replace(&mut self.globals, g0), std::mem::replace(l, l0));
                    let mut path: Vec<Stmt> = e.clone();
                    path.extend_from_slice(rest);
                    let fe = self.exec(&path, l, depth)?;
                    for (a, b) in self.globals.iter_mut().zip(&g1) {
                        *a = merge_v(&mut self.ctx, cc, *b, *a);
                    }
                    for (a, b) in l.iter_mut().zip(&l1) {
                        *a = match (*b, *a) {
                            (Some(x), Some(y)) => Some(merge_v(&mut self.ctx, cc, x, y)),
                            (x, y) => x.or(y),
                        };
                    }
                    return match (ft, fe) {
                        (Flow::Ret(Some(a)), Flow::Ret(Some(b))) => Ok(Flow::Ret(Some(merge_v(&mut self.ctx, cc, a, b)))),
                        (Flow::Break, Flow::Break) => Ok(Flow::Break),
                        (Flow::Continue, Flow::Continue) => Ok(Flow::Continue),
                        (Flow::Next | Flow::Ret(None), Flow::Next | Flow::Ret(None)) => Ok(Flow::Next),
                        _ => Err(refuse("a `break`, `continue` or `return` that only one side of a choice makes")),
                    };
                }
                Stmt::For(init, c, step, lb) => {
                    self.exec(std::slice::from_ref(init), l, depth)?;
                    loop {
                        let cv = self.expr(c, l, depth)?;
                        let Some(x) = cond(&mut self.ctx, cv.c[0])?.singleton() else {
                            return Err(refuse("a loop whose length is not fixed"));
                        };
                        if x == 0.0 {
                            break;
                        }
                        self.unrolled += 1;
                        if self.unrolled > UNROLL_MAX {
                            return Err(ShaderRefusal::TooBig);
                        }
                        match self.exec(lb, l, depth)? {
                            Flow::Break => break,
                            Flow::Ret(v) => return Ok(Flow::Ret(v)),
                            Flow::Next | Flow::Continue => {}
                        }
                        self.exec(std::slice::from_ref(step), l, depth)?;
                    }
                }
                Stmt::Return(e) => {
                    return Ok(Flow::Ret(match e {
                        Some(e) => Some(self.expr(e, l, depth)?),
                        None => None,
                    }));
                }
                Stmt::Break => return Ok(Flow::Break),
                Stmt::Continue => return Ok(Flow::Continue),
                Stmt::Eval(e) => {
                    self.expr(e, l, depth)?;
                }
            }
        }
        Ok(Flow::Next)
    }
}

/// A condition: a flag that either does not follow the clock, or is a counted switch.
fn cond(ctx: &mut Ctx, c: C) -> R<C> {
    if !c.taint {
        return Ok(c);
    }
    if c.aff.is_some() {
        // `if (time)`: a truth test of a ramp, one switch at most
        return Ok(C { lo: 0.0, hi: 1.0, raw_hi: 1.0, aff: None, d: 0.0, rho: 1.0, jump: 1.0, taint: true, unbounded: false, sym: ctx.syms.op(OP_COND, c.sym, 0, 0) });
    }
    if c.rho > 0.0 || c.d == 0.0 {
        return Ok(c);
    }
    Err(teach("if"))
}

fn truth(ctx: &mut Ctx, c: C, op: &str) -> R<C> {
    if !c.taint {
        return Ok(match c.singleton() {
            Some(x) => ctx.k(f32::from(u8::from(x != 0.0))),
            None => ctx.range(0.0, 1.0),
        });
    }
    if c.taint && ctx.in_tap() {
        return Err(refuse("a discontinuous tap condition cannot be proven alias-free; use smoothstep"));
    }
    if c.rho > 0.0 && c.d == 0.0 {
        return Ok(C { lo: 0.0, hi: 1.0, raw_hi: 1.0, sym: ctx.syms.op(OP_TRUTH, c.sym, 0, 0), ..c });
    }
    if c.aff.is_some() {
        return Ok(C { lo: 0.0, hi: 1.0, raw_hi: 1.0, aff: None, d: 0.0, rho: 1.0, jump: 1.0, taint: true, unbounded: false, sym: ctx.syms.op(OP_TRUTH, c.sym, 0, 0) });
    }
    Err(teach(op))
}

fn merge_v(ctx: &mut Ctx, cc: C, a: V, b: V) -> V {
    let n = a.n.max(b.n);
    let mut c = [C::k(0.0); 4];
    for (i, o) in c.iter_mut().enumerate().take(usize::from(n)) {
        *o = merge_c(ctx, cc, a.comp(i), b.comp(i));
    }
    V { n, c }
}

fn compare(ctx: &mut Ctx, op: Op, a: C, b: C) -> R<C> {
    let name = match op {
        Op::Lt => "<",
        Op::Le => "<=",
        Op::Gt => ">",
        Op::Ge => ">=",
        Op::Eq => "==",
        _ => "!=",
    };
    if !a.taint && !b.taint {
        let (al, ah) = a.r();
        let (bl, bh) = b.r();
        let decided = match op {
            Op::Lt if ah < bl => Some(true),
            Op::Lt if al >= bh => Some(false),
            Op::Le if ah <= bl => Some(true),
            Op::Le if al > bh => Some(false),
            Op::Gt if al > bh => Some(true),
            Op::Gt if ah <= bl => Some(false),
            Op::Ge if al >= bh => Some(true),
            Op::Ge if ah < bl => Some(false),
            Op::Eq | Op::Ne => match (a.singleton(), b.singleton()) {
                (Some(x), Some(y)) => Some((x == y) == (op == Op::Eq)),
                _ => None,
            },
            _ => None,
        };
        return Ok(match decided {
            Some(t) => ctx.k(f32::from(u8::from(t))),
            None => ctx.range(0.0, 1.0),
        });
    }
    if (a.taint || b.taint) && ctx.in_tap() {
        return Err(refuse("a discontinuous tap comparison cannot be proven alias-free; use smoothstep"));
    }
    match (a.aff, b.aff) {
        (Some(_), None) if !b.taint => {}
        (None, Some(_)) if !a.taint => {}
        _ => return Err(teach(name)),
    }
    Ok(C { lo: 0.0, hi: 1.0, raw_hi: 1.0, aff: None, d: 0.0, rho: 1.0, jump: 1.0, taint: true, unbounded: false, sym: ctx.syms.op(OP_CMP, a.sym, b.sym, op as u32) })
}

fn bin(ctx: &mut Ctx, op: Op, a: V, b: V) -> R<V> {
    match op {
        Op::Add => zip(ctx, a, b, |ctx, x, y| Ok(add(ctx, x, y))),
        Op::Sub => zip(ctx, a, b, |ctx, x, y| {
            let ny = neg(ctx, y);
            Ok(add(ctx, x, ny))
        }),
        Op::Mul => zip(ctx, a, b, |ctx, x, y| Ok(mul(ctx, x, y))),
        Op::Div => zip(ctx, a, b, div),
        Op::Lt | Op::Le | Op::Gt | Op::Ge | Op::Eq | Op::Ne => Ok(V::scalar(compare(ctx, op, a.c[0], b.c[0])?)),
        Op::And | Op::Or => {
            let (x, y) = (truth(ctx, a.c[0], "&&")?, truth(ctx, b.c[0], "&&")?);
            if let (Some(p), Some(q)) = (x.singleton(), y.singleton()) {
                let r = if op == Op::And { p != 0.0 && q != 0.0 } else { p != 0.0 || q != 0.0 };
                return Ok(V::scalar(ctx.k(f32::from(u8::from(r)))));
            }
            let taint = x.taint || y.taint;
            let rho = x.rho + y.rho;
            if ctx.in_tap() && taint && rho > 14.0 {
                return Err(refuse("a boolean expression on a tap input that switches too often"));
            }
            Ok(V::scalar(C { lo: 0.0, hi: 1.0, raw_hi: 1.0, aff: None, d: 0.0, rho, jump: if taint { 1.0 } else { 0.0 }, taint, unbounded: false, sym: ctx.syms.op(OP_AND_OR, x.sym, y.sym, op as u32) }))
        }
    }
}

fn ctor(ctx: &mut Ctx, n: u8, is_bool: bool, args: &[V]) -> R<V> {
    let flat: Vec<C> = args.iter().flat_map(|v| v.get().iter().copied()).collect();
    let mut c = [C::k(0.0); 4];
    if flat.len() == 1 {
        c = [flat[0]; 4];
    } else {
        for (o, x) in c.iter_mut().zip(&flat) {
            *o = *x;
        }
    }
    let v = V { n, c };
    if is_bool { Ok(V::scalar(truth(ctx, v.c[0], "bool")?)) } else { Ok(v) }
}

fn sum_len(ctx: &mut Ctx, v: V) -> C {
    // the length of a vector: a norm is 1-Lipschitz in each component, so its changes add up
    let comps = v.get();
    let amax = comps.iter().map(C::amax).fold(0.0, |s: f32, x| s + m(x, x)).sqrt();
    let taint = comps.iter().any(|c| c.taint);
    if !taint {
        return ctx.range(0.0, amax);
    }
    let d: f32 = comps.iter().map(|c| c.d).sum();
    let rho: f32 = comps.iter().map(|c| c.rho).sum();
    let jump: f32 = comps.iter().map(|c| c.jump).sum();
    let mut sym = ctx.syms.op(OP_LEN, comps.len() as u32, 0, 0);
    for c in comps {
        sym = ctx.syms.op(OP_LEN, sym, c.sym, 0);
    }
    C {
        lo: 0.0,
        hi: amax,
        raw_hi: amax.max(0.0),
        aff: None,
        d,
        rho,
        jump: if amax.is_finite() { jump.min(amax) } else { jump },
        taint: true,
        unbounded: false,
        sym,
    }
}

fn apply(ctx: &mut Ctx, b: Bi, a: &[V]) -> R<V> {
    use std::f32::consts::{FRAC_PI_2, LN_2};
    let tag = OP_BI_BASE + b as u8;
    let un = |ctx: &mut Ctx, f: &dyn Fn(&mut Ctx, C) -> R<C>| map(ctx, a[0], f);
    match b {
        Bi::Sin | Bi::Cos => un(ctx, &|ctx, c| {
            if ctx.in_tap() && c.taint && (c.rho != 0.0 || c.d > 90.0) {
                return Err(refuse("a trig wave of a tap input that oscillates too fast to sample"));
            }
            Ok(c.lip(ctx, tag, 1.0, -1.0, 1.0))
        }),
        Bi::Atan => un(ctx, &|ctx, c| Ok(c.lip(ctx, tag, 1.0, -FRAC_PI_2, FRAC_PI_2))),
        Bi::Tan => un(ctx, &|ctx, c| if c.taint { Err(refuse("`tan` of a value that follows the clock")) } else { Ok(ctx.range(-INF, INF)) }),
        Bi::Asin | Bi::Acos => un(ctx, &|ctx, c| {
            if !c.taint {
                return Ok(ctx.range(0.0, std::f32::consts::PI));
            }
            let (l, h) = c.r();
            if l >= -0.9 && h <= 0.9 { Ok(c.lip(ctx, tag, 2.3, -FRAC_PI_2, std::f32::consts::PI)) } else { Err(refuse("`asin`/`acos` of a value that can reach 1")) }
        }),
        Bi::Atan2 => zip(ctx, a[0], a[1], |ctx, y, x| {
            if y.taint || x.taint { Err(refuse("`atan` of two values that follow the clock")) } else { Ok(ctx.range(-std::f32::consts::PI, std::f32::consts::PI)) }
        }),
        Bi::Exp => un(ctx, &|ctx, c| {
            let (l, h) = c.r();
            if ctx.in_tap() && c.taint && (c.rho != 0.0 || h > 20.0 || c.d > 40.0) {
                return Err(refuse("an exponential of a tap input that spikes too fast"));
            }
            Ok(c.lip(ctx, tag, h.exp(), l.exp(), h.exp()))
        }),
        Bi::Exp2 => un(ctx, &|ctx, c| {
            let (l, h) = c.r();
            if ctx.in_tap() && c.taint && (c.rho != 0.0 || LN_2 * h > 20.0 || LN_2 * c.d > 40.0) {
                return Err(refuse("an exponential of a tap input that spikes too fast"));
            }
            Ok(c.lip(ctx, tag, LN_2 * h.exp2(), l.exp2(), h.exp2()))
        }),
        Bi::Log | Bi::Log2 => un(ctx, &|ctx, c| {
            if !c.taint {
                return Ok(ctx.range(-INF, INF));
            }
            let (l, h) = c.r();
            if l > 1.0e-3 {
                let s = if b == Bi::Log { 1.0 } else { 1.0 / LN_2 };
                Ok(c.lip(ctx, tag, s / l, s * l.ln(), s * h.ln()))
            } else {
                Err(refuse("`log` of a value that can reach 0"))
            }
        }),
        Bi::Sqrt => un(ctx, &|ctx, c| {
            let (l, h) = c.r();
            if !c.taint {
                return Ok(ctx.range(l.max(0.0).sqrt(), h.max(0.0).sqrt()));
            }
            if l > 1.0e-3 {
                let res = c.lip(ctx, tag, 0.5 / l.sqrt(), l.sqrt(), h.sqrt());
                if ctx.in_tap() && (!res.d.is_finite() || res.d > TAP_DERIV_LIMIT) {
                    return Err(refuse("`sqrt` of a tap value that changes too steeply"));
                }
                Ok(res)
            } else {
                Err(refuse("`sqrt` of a value that can reach 0"))
            }
        }),
        Bi::Abs => un(ctx, &|ctx, c| {
            let (l, h) = c.r();
            let lo = if l <= 0.0 && h >= 0.0 { 0.0 } else { l.abs().min(h.abs()) };
            Ok(c.lip(ctx, tag, 1.0, lo, l.abs().max(h.abs())))
        }),
        Bi::Sign => un(ctx, &|ctx, c| switch(ctx, OP_SW_SIGN, c, 0, "sign", -1.0, 1.0, |_| 1.0, 2.0, |_| 0.0)),
        Bi::Floor => un(ctx, &|ctx, c| switch(ctx, OP_SW_FLOOR, c, 0, "floor", -INF, INF, |s| s, 1.0, |_| 0.0)),
        Bi::Ceil => un(ctx, &|ctx, c| switch(ctx, OP_SW_CEIL, c, 0, "ceil", -INF, INF, |s| s, 1.0, |_| 0.0)),
        Bi::Fract => un(ctx, &|ctx, c| switch(ctx, OP_SW_FRACT, c, 0, "fract", 0.0, 1.0, |s| s, 1.0, |s| s)),
        Bi::Mod => zip(ctx, a[0], a[1], |ctx, x, y| {
            if y.taint {
                return Err(teach("mod"));
            }
            let (yl, yh) = y.r();
            if !x.taint {
                return Ok(ctx.range(0.0, yh.abs()));
            }
            if yl <= 0.0 {
                return Err(teach("mod"));
            }
            switch(ctx, OP_SW_MOD, x, y.sym, "mod", 0.0, yh, |s| s / yl, yh, |s| s)
        }),
        Bi::Step => zip(ctx, a[0], a[1], |ctx, edge, x| {
            if edge.taint {
                return Err(teach("step"));
            }
            switch(ctx, OP_SW_STEP, x, edge.sym, "step", 0.0, 1.0, |_| 1.0, 1.0, |_| 0.0)
        }),
        Bi::Pow => zip(ctx, a[0], a[1], |ctx, x, y| {
            if !x.taint && !y.taint {
                return Ok(ctx.range(-INF, INF));
            }
            if y.taint {
                return Err(refuse("a `pow` whose exponent follows the clock"));
            }
            let Some(p) = y.singleton() else { return Err(refuse("a `pow` whose exponent is not fixed")) };
            if ctx.in_tap() && (p > 8.0 || x.d > 40.0) {
                return Err(refuse("a `pow` of a tap input with too large an exponent or slope"));
            }
            let (l, h) = x.r();
            let mx = l.abs().max(h.abs());
            if p >= 1.0 {
                let lip = p * mx.powf(p - 1.0);
                let out = mx.powf(p);
                let lo = if l >= 0.0 { l.powf(p) } else if p.fract() == 0.0 && (p as i64) % 2 == 0 { 0.0 } else { -out };
                let mut res = x.lip(ctx, tag, lip, lo, out);
                res.sym = ctx.syms.op(tag, x.sym, y.sym, p.to_bits());
                Ok(res)
            } else if l > 1.0e-3 {
                let (pa, pb) = (l.powf(p), h.powf(p));
                let mut res = x.lip(ctx, tag, (p * l.powf(p - 1.0)).abs(), pa.min(pb), pa.max(pb));
                res.sym = ctx.syms.op(tag, x.sym, y.sym, p.to_bits());
                if ctx.in_tap() && (!res.d.is_finite() || res.d > TAP_DERIV_LIMIT) {
                    return Err(refuse("a `pow` of a tap value that changes too steeply"));
                }
                Ok(res)
            } else {
                Err(refuse("a root of a value that can reach 0"))
            }
        }),
        Bi::Min | Bi::Max => zip(ctx, a[0], a[1], |ctx, x, y| {
            let (lx, hx) = x.r();
            let (ly, hy) = y.r();
            if b == Bi::Max {
                if hx <= ly {
                    return Ok(y);
                }
                if lx >= hy {
                    return Ok(x);
                }
            } else {
                if hx <= ly {
                    return Ok(x);
                }
                if lx >= hy {
                    return Ok(y);
                }
            }
            let (lo, hi) = if b == Bi::Min { (lx.min(ly), hx.min(hy)) } else { (lx.max(ly), hx.max(hy)) };
            if !x.taint && !y.taint {
                return Ok(ctx.range(lo, hi));
            }
            if ctx.in_tap() && b == Bi::Max {
                if x.taint && !y.taint && lx < hy && hx > ly && x.d > TAP_DERIV_LIMIT * (hx - ly) {
                    return Err(refuse("a `max` sliver of a tap input that changes too steeply"));
                }
                if y.taint && !x.taint && ly < hx && hy > lx && y.d > TAP_DERIV_LIMIT * (hy - lx) {
                    return Err(refuse("a `max` sliver of a tap input that changes too steeply"));
                }
            } else if ctx.tap_pass == TapPass::Scaled && b == Bi::Min {
                if x.taint && !y.taint && lx < hy && hx > ly && x.d > TAP_DERIV_LIMIT * (hy - lx) {
                    return Err(refuse("a `min` sliver of a tap input that changes too steeply"));
                }
                if y.taint && !x.taint && ly < hx && hy > lx && y.d > TAP_DERIV_LIMIT * (hx - ly) {
                    return Err(refuse("a `min` sliver of a tap input that changes too steeply"));
                }
            }
            let span = hi - lo;
            let jump = x.jump.max(y.jump);
            let op_tag = if b == Bi::Min { OP_MIN } else { OP_MAX };
            let raw_hi = if b == Bi::Min { x.raw_hi.max(y.raw_hi) } else { hi.max(x.raw_hi).max(y.raw_hi) };
            Ok(C {
                lo,
                hi,
                raw_hi,
                aff: None,
                d: x.d.max(y.d),
                rho: x.rho + y.rho,
                jump: if span.is_finite() { jump.min(span) } else { jump },
                taint: true,
                unbounded: false,
                sym: ctx.syms.op(op_tag, x.sym, y.sym, 0),
            })
        }),
        Bi::Clamp => {
            let mx = apply(ctx, Bi::Max, &[a[0], a[1]])?;
            apply(ctx, Bi::Min, &[mx, a[2]])
        }
        Bi::Mix => {
            let diff = bin(ctx, Op::Sub, a[1], a[0])?;
            let scaled = bin(ctx, Op::Mul, diff, a[2])?;
            bin(ctx, Op::Add, a[0], scaled)
        }
        Bi::Smoothstep => {
            let n = a[0].n.max(a[1].n).max(a[2].n);
            let mut c = [C::k(0.0); 4];
            for (i, o) in c.iter_mut().enumerate().take(usize::from(n)) {
                let (e0, e1, x) = (a[0].comp(i), a[1].comp(i), a[2].comp(i));
                if e0.taint || e1.taint {
                    return Err(refuse("a `smoothstep` whose edges follow the clock"));
                }
                // `smoothstep(a, b, x)` with `a > b` everywhere is `1 - smoothstep(b, a, x)` exactly: its `t` is
                // `clamp((x - a) / (b - a)) = 1 - clamp((x - b) / (a - b))`, and `(1 - u)²(1 + 2u) = 1 - u²(3 - 2u)`. It
                // is as steep as the edges are apart, whichever comes first; only edges that can meet are unbounded.
                let gap = (e1.lo - e0.hi).max(e0.lo - e1.hi);
                *o = if !x.taint {
                    ctx.range(0.0, 1.0)
                } else if gap > 0.0 {
                    if ctx.in_tap() && (x.rho != 0.0 || gap < x.d * 0.025) {
                        return Err(refuse("a `smoothstep` of a tap value whose transition is narrower than 25 ms"));
                    }
                    let mut out = x.lip(ctx, OP_SMOOTH, 1.5 / gap, 0.0, 1.0);
                    out.sym = ctx.syms.op(OP_SMOOTH, x.sym, e0.sym, e1.sym);
                    out
                } else {
                    return Err(refuse("a `smoothstep` whose edges can meet"));
                };
            }
            Ok(V { n, c })
        }
        Bi::Length => Ok(V::scalar(sum_len(ctx, a[0]))),
        Bi::Distance => {
            let diff = bin(ctx, Op::Sub, a[0], a[1])?;
            Ok(V::scalar(sum_len(ctx, diff)))
        }
        Bi::Dot => {
            let prod = bin(ctx, Op::Mul, a[0], a[1])?;
            let mut acc = ctx.k(0.0);
            for c in prod.get() {
                acc = add(ctx, acc, *c);
            }
            Ok(V::scalar(acc))
        }
        Bi::Normalize => map(ctx, a[0], |ctx, c| if c.taint { Err(refuse("`normalize` of a vector that follows the clock")) } else { Ok(ctx.range(-1.0, 1.0)) }),
        Bi::Cross => {
            let (x, y) = (a[0], a[1]);
            let t = |ctx: &mut Ctx, i: usize, j: usize| {
                let p1 = mul(ctx, x.comp(i), y.comp(j));
                let p2 = mul(ctx, x.comp(j), y.comp(i));
                bin(ctx, Op::Sub, V::scalar(p1), V::scalar(p2))
            };
            let (c0, c1, c2) = (t(ctx, 1, 2)?, t(ctx, 2, 0)?, t(ctx, 0, 1)?);
            Ok(V { n: 3, c: [c0.c[0], c1.c[0], c2.c[0], C::k(0.0)] })
        }
    }
}

// ------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum PassKind {
    Clock,
    HoldTail,
    Tap(TapPass),
}

fn initial(name: &str, ctx: &mut Ctx, pass: PassKind) -> Option<V> {
    let s = |c: C| Some(V::scalar(c));
    let vec_distinct = |n: u8, lo: f32, hi: f32, ctx: &mut Ctx| {
        let mut c = [C::k(0.0); 4];
        for o in c.iter_mut().take(usize::from(n)) {
            *o = ctx.range(lo, hi);
        }
        V { n, c }
    };
    Some(match name {
        "mew_time" | "mew_idleAge" | "mew_transitionAge" => {
            return s(match pass {
                PassKind::Clock | PassKind::HoldTail => ctx.clock(),
                PassKind::Tap(_) => ctx.range(0.0, 1.0e6),
            });
        }
        "mew_accent" | "mew_keyColor" => vec_distinct(3, 0.0, 1.0, ctx),
        "mew_dark" | "mew_isUtil" | "mew_energy" => return s(ctx.range(0.0, 1.0)),
        "mew_hitUV" => vec_distinct(2, -10.0, 1.0, ctx),
        "mew_hitAge" => {
            return s(match pass {
                PassKind::Tap(_) => ctx.bounded_ramp(0.0, 1.0),
                PassKind::Clock | PassKind::HoldTail => ctx.range(0.0, 1.0e6),
            });
        }
        "mew_pressAge" => {
            return s(match pass {
                PassKind::Clock => ctx.range(0.0, 1.0e6),
                PassKind::HoldTail => ctx.bounded_ramp(0.5, 1000.0),
                PassKind::Tap(_) => ctx.bounded_ramp(0.0, 1.0),
            });
        }
        "mew_combo" | "mew_tapCount" => {
            let hi = match pass {
                PassKind::Tap(TapPass::Scaled) => 2.0,
                _ => 1.0e6,
            };
            return s(ctx.range(0.0, hi));
        }
        "mew_wpm" => {
            let hi = match pass {
                PassKind::Tap(TapPass::Scaled) => 2.0,
                _ => 1000.0,
            };
            return s(ctx.range(0.0, hi));
        }
        "mew_size" | "mew_deckSize" => vec_distinct(2, 1.0, 8192.0, ctx),
        "mew_rect" => vec_distinct(4, -8192.0, 8192.0, ctx),
        "gl_FragCoord" => V { n: 4, c: [ctx.range(0.0, 8192.0), ctx.range(0.0, 8192.0), ctx.range(0.0, 1.0), ctx.k(1.0)] },
        "mew_color" => V::vec(4, C::k(0.0)),
        _ => vec_distinct(4, -1.0e6, 1.0e6, ctx),
    })
}

fn eval_pass(prog: &Program, pass: PassKind) -> Result<(V, bool, bool), ShaderRefusal> {
    let tap_mode = match pass {
        PassKind::Tap(tp) => tp,
        PassKind::Clock | PassKind::HoldTail => TapPass::Off,
    };
    let mut ctx = Ctx::new(tap_mode);
    let mut globals = vec![V::vec(4, C::k(0.0)); prog.n_globals];
    let mut taps = vec![false; prog.n_globals];
    let mut press_age = vec![false; prog.n_globals];
    for (name, &ix) in &prog.globals {
        globals[ix] = initial(name, &mut ctx, pass).unwrap_or_else(|| V::vec(4, C::k(0.0)));
        taps[ix] = TAP_NAMES.contains(&name.as_str());
        press_age[ix] = name == "mew_pressAge";
    }
    let mut p = Prover { prog, globals, steps: 0, unrolled: 0, taps, press_age, reads_taps: false, reads_press_age: false, ctx };
    let mut locals: Locals = Vec::new();
    let main = p.prog.funcs[prog.main].body.clone();
    locals.resize(p.prog.funcs[prog.main].slots, None);
    p.exec(&main, &mut locals, 0)?;
    Ok((p.globals[prog.color], p.reads_taps, p.reads_press_age))
}

fn check_tv(out: V) -> Result<(f32, f32, f32, bool), ShaderRefusal> {
    let w = [0.2126f32, 0.7152, 0.0722, 1.0];
    let (mut tv, mut drift, mut sweeps, mut uses_clock) = (0.0f32, 0.0f32, 0.0f32, false);
    let mut tv_lin = [0.0f32; 4];
    let mut tv_srgb = [0.0f32; 4];
    for (i, wi) in w.iter().enumerate() {
        let c = out.comp(i);
        if !(c.d.is_finite() && c.rho.is_finite() && c.jump.is_finite()) {
            return Err(refuse("a colour whose rate of change is not bounded"));
        }
        let (lo_r, hi_r) = c.r();
        let ch_srgb = c.d + m(c.rho, c.jump);
        let (ch_d, ch_tv) = if i < 3 {
            let hi = hi_r.clamp(0.0, 1.0);
            let lo = lo_r.clamp(0.0, 1.0);
            let lin_d = m(c.d, gamma_lip(hi));
            let lin_jump = srgb_lin(hi) - srgb_lin((hi - c.jump).max(lo));
            (lin_d, lin_d + m(c.rho, lin_jump))
        } else {
            (c.d, ch_srgb)
        };
        tv_lin[i] = ch_tv;
        tv_srgb[i] = ch_srgb;
        tv += wi * ch_tv;
        drift += wi * ch_d;
        sweeps = sweeps.max(c.rho);
        uses_clock |= c.taint;
    }
    if tv > TV_LIMIT {
        return Err(ShaderRefusal::TooFast { tv, bound: FlashBound::Luminance });
    }
    let (r_comp, g_comp, b_comp) = (out.comp(0), out.comp(1), out.comp(2));
    let r_hi = r_comp.r().1;
    let g_lo = g_comp.r().0;
    let b_lo = b_comp.r().0;
    let red_safe = r_hi <= 0.0
        || (r_comp.sym == g_comp.sym && r_comp.sym != 0 && b_lo >= 0.0)
        || r_hi.max(0.0) < 4.0 * (g_lo.max(0.0) + b_lo.max(0.0));
    if !red_safe {
        let tv_red = tv_lin[0].max(tv_srgb[0]) + tv_lin[1].max(tv_srgb[1]) + tv_lin[2].max(tv_srgb[2]) + tv_lin[3].max(tv_srgb[3]);
        if tv_red > RED_TV_LIMIT {
            return Err(ShaderRefusal::TooFast { tv: tv_red, bound: FlashBound::SaturatedRed });
        }
    }
    Ok((tv, drift, sweeps, uses_clock))
}

/// Proves that `prog` (a lowered `kind 16` shader) cannot change faster than [`TV_LIMIT`] a second at any pixel, or says
/// why not.
pub fn prove(prog: &Program) -> Result<ShaderProof, ShaderRefusal> {
    let (out, reads_taps, reads_press_age) = eval_pass(prog, PassKind::Clock)?;
    let (tv, drift, sweeps, uses_clock) = check_tv(out)?;
    if reads_press_age {
        let (hold_out, _, _) = eval_pass(prog, PassKind::HoldTail)?;
        check_tv(hold_out)?;
    }
    if reads_taps {
        let (scaled_out, _, _) = eval_pass(prog, PassKind::Tap(TapPass::Scaled))?;
        for i in 0..4 {
            let c = scaled_out.comp(i);
            if !(c.d.is_finite() && c.rho.is_finite() && c.jump.is_finite()) || c.d > TAP_DERIV_LIMIT || c.rho != 0.0 || c.jump != 0.0 {
                return Err(refuse("a tap expression whose rate of change exceeds the sampling Nyquist bound"));
            }
        }
        let (full_out, _, _) = eval_pass(prog, PassKind::Tap(TapPass::Full))?;
        for i in 0..4 {
            let c = full_out.comp(i);
            if !(c.d.is_finite() && c.rho.is_finite() && c.jump.is_finite()) || c.d > TAP_DERIV_LIMIT * c.raw_hi.max(1.0) || c.rho != 0.0 || c.jump != 0.0 {
                return Err(refuse("a tap expression whose amplified rate of change exceeds the sampling bound"));
            }
        }
    }
    Ok(ShaderProof { tv_per_s: tv, drift_per_s: drift, sweeps_per_s: sweeps, reads_taps, reads_press_age, uses_clock })
}

/// The intensities [`BUILTIN_RATE`] is kept at. A built-in shader stronger than the last is refused: past it the
/// kernels' clamps turn into edges too narrow for the sampling that made the table to be sure of.
pub const BUILTIN_K: [f32; 10] = [0.0, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];

/// Per built-in kind 1..5, `[luminance, saturated red]` at each [`BUILTIN_K`]: the most the kernel's picture changes
/// per unit of `t = clock · speed`, at any pixel, accent, key colour and underlay, on every replayer.
///
/// Measured, not derived: `tests/shader_builtin_kernels.rs` ports the kernels the apps run (iOS `Mdl1Shaders.swift`
/// `mdl1ProcShaderColor`, Android `MdlShaders.kt` `evalBuiltinProcedural` and its key-colour composite) and the Core
/// reference raster's (`raster.rs` `draw_shader_box_in`), and takes the steepest frame-to-frame change of the
/// composite's relative luminance (sRGB decoded as the meter does) and of `R - G - B` while saturated, over a lattice
/// of grey and saturated looks, translucent keys and black, grey and white underlays. A closed form per kernel does not survive the hosts: they differ from `MDL1.md` §7 and from each other
/// (iOS fades the alpha with the band when the key colour is clear; Android squares the band and moves alpha and
/// colour together), and the meter's gamma makes a change near white count up to 2.3 times. Each row is a running
/// maximum over the intensities, so the next point up bounds any intensity between two.
///
/// The Core raster is in the table although no viewer watches it move: the meter replays its picture, so a speed this
/// admits must be slow there too or the gate refuses what `theme_json_to_mew` wrote. It draws kinds 3 and 4 with the
/// liquidGlass arm and kind 2 whatever the intensity, so those rows are its liquidGlass and ripple rates; when it draws
/// what the devices draw, re-derive them (`derive_builtin_rates`).
const BUILTIN_RATE: [[[f32; 10]; 2]; 5] = [
    // 1 liquidGlass: Android leads in red (band² drives alpha and colour together), iOS in luminance once its
    // clear-key alpha follows the band.
    [
        [0.0, 0.266, 0.444, 0.622, 0.779, 0.955, 1.350, 2.540, 6.085, 7.919],
        [0.0, 0.417, 0.789, 1.050, 1.227, 1.365, 1.500, 1.775, 3.840, 5.401],
    ],
    // 2 waterRipple's idle wave (the hit rings are taps): the devices scale it by the intensity, the Core raster
    // draws it at full weight (the first five points).
    [
        [0.735, 0.735, 0.735, 0.735, 0.735, 0.880, 1.014, 1.253, 1.838, 3.220],
        [1.130, 1.130, 1.130, 1.130, 1.130, 1.336, 1.514, 1.818, 2.308, 4.101],
    ],
    // 3 inkDiffusion at full typing energy (which only raises it): iOS's noise above the Core raster's liquidGlass arm
    // in luminance from intensity 1 to 2; the arm otherwise. The noise's rate depends on which lattice cells the clock
    // carries a pixel through, so the rows come from scales that cover hundreds of cells, not the few a scale of 1 does.
    [
        [0.0, 0.252, 0.471, 0.660, 0.990, 1.561, 1.828, 2.107, 2.763, 4.230],
        [0.0, 0.338, 0.675, 0.951, 1.163, 1.343, 1.500, 1.775, 3.840, 5.401],
    ],
    // 4 filmRelief: the Core raster's liquidGlass arm. `MDL1.md` calls the sheen static, but iOS moves it by
    // `t * 0.8` and Android by `t * 0.4` (slower than the arm); both hosts' grain follows the position only.
    [
        [0.0, 0.238, 0.444, 0.622, 0.779, 0.920, 1.047, 1.270, 2.691, 4.068],
        [0.0, 0.338, 0.675, 0.951, 1.163, 1.343, 1.500, 1.775, 3.840, 5.401],
    ],
    // 5 iridescentSilk: iOS draws the interference alone over a key colour, whatever the intensity.
    [
        [0.499, 0.499, 0.499, 0.499, 0.499, 0.499, 0.499, 0.499, 0.499, 0.499],
        [0.0, 0.084, 0.208, 0.291, 0.291, 0.291, 0.291, 0.291, 0.291, 0.291],
    ],
];

/// What [`BUILTIN_RATE`] is multiplied by: the lattice of looks and pixels samples a smooth maximum, and the steepest
/// point can fall between samples.
pub const BUILTIN_MARGIN: f32 = 1.2;

/// The proof of a built-in kernel (`SHADER_DEF` kinds 1..5): its rates ([`BUILTIN_RATE`] at the next intensity up,
/// times [`BUILTIN_MARGIN`]) times `speed`, for luminance against [`TV_LIMIT`] and for saturated red against
/// [`RED_TV_LIMIT`] (an accent or a key colour may be red). Kernels 2 and 3 also read the taps (rings from recent
/// hits, the typing energy), recorded in `reads_taps` and left to the pixel replay.
///
/// `opacity` is not credited: a fainter shader sits nearer its underlay, where the meter's gamma can be steeper (the
/// builder writes 255). `scale` changes where the picture is, not how fast it changes.
///
/// `meowpuut_theme_import::migrate` slows a theme.json shader to the fastest speed this admits (the schema allows up
/// to 2.5) and mirrors the table, since it cannot depend on this crate: change both together
/// (`meowpuut-theme-import/tests/shader_speed_gate.rs` fails when they part).
pub fn builtin_proof(kind: u8, opacity: f32, speed: f32, intensity: f32, scale: f32) -> Result<ShaderProof, ShaderRefusal> {
    let _ = scale;
    let Some(rates) = usize::from(kind).checked_sub(1).and_then(|i| BUILTIN_RATE.get(i)) else {
        return Err(refuse("a shader kind the gate does not know"));
    };
    let k = intensity.max(0.0);
    let Some(at) = BUILTIN_K.iter().position(|&g| g >= k) else {
        return Err(ShaderRefusal::Unprovable(format!(
            "a built-in shader at intensity {k}x: the flash gate knows the built-in shaders up to {}x, so lower the intensity",
            BUILTIN_K[BUILTIN_K.len() - 1]
        )));
    };
    let speed = if opacity > 0.0 { speed.abs() } else { 0.0 };
    let (tv, tv_red) = (rates[0][at] * BUILTIN_MARGIN * speed, rates[1][at] * BUILTIN_MARGIN * speed);
    if !tv.is_finite() || tv > TV_LIMIT {
        return Err(ShaderRefusal::TooFast { tv, bound: FlashBound::Luminance });
    }
    if !tv_red.is_finite() || tv_red > RED_TV_LIMIT {
        return Err(ShaderRefusal::TooFast { tv: tv_red, bound: FlashBound::SaturatedRed });
    }
    Ok(ShaderProof {
        tv_per_s: tv,
        drift_per_s: tv,
        sweeps_per_s: 0.0,
        reads_taps: matches!(kind, 2 | 3),
        reads_press_age: false,
        uses_clock: tv > 0.0,
    })
}

/// The fastest `speed`, in the encoder's q8 steps and at most `speed`, that [`builtin_proof`] admits for `kind` at
/// `intensity`. `None` when no speed is (an unknown kind, an intensity past [`BUILTIN_K`]).
#[must_use]
pub fn builtin_speed_max(kind: u8, intensity: f32, speed: f32) -> Option<f32> {
    // One q8 step at a time, so each speed is judged with the proof's own f32 products (a quotient could round across).
    let mut steps = (speed.abs() * 256.0).floor();
    while steps > 0.0 && builtin_proof(kind, 1.0, steps / 256.0, intensity, 1.0).is_err() {
        steps -= 1.0;
    }
    builtin_proof(kind, 1.0, steps / 256.0, intensity, 1.0).ok().map(|_| steps / 256.0)
}

/// Why [`builtin_proof`] refused `kind` at `speed` and `intensity`, said for a `shader:` line: a built-in kernel's clock
/// is its `speed`, so a too-fast one names the fastest speed the gate proves instead of a custom shader's `time * 0.3`.
#[must_use]
pub fn builtin_refusal(kind: u8, speed: f32, intensity: f32, refusal: &ShaderRefusal) -> String {
    const NAMES: [&str; 5] = ["liquidGlass", "waterRipple", "inkDiffusion", "filmRelief", "iridescentSilk"];
    let (ShaderRefusal::TooFast { tv, bound }, Some(name)) = (refusal, usize::from(kind).checked_sub(1).and_then(|i| NAMES.get(i))) else {
        return refusal.to_string();
    };
    let what = match bound {
        FlashBound::Luminance => "colour",
        FlashBound::SaturatedRed => "saturated red",
    };
    let limit = bound.limit();
    match builtin_speed_max(kind, intensity, speed) {
        Some(max) if max > 0.0 => format!(
            "the built-in {name} shader at speed {speed}x (intensity {intensity}x) can change its {what} by {tv:.2} a second, more than the \
             {limit} a second the flash gate allows: write `speed {max}x` or slower on its `shader:` line (an omitted speed is 1x)"
        ),
        _ => refusal.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "#version 300 es\nprecision highp float;\nuniform float mew_time;\nuniform float mew_hitAge;\nuniform vec2 mew_size;\nout vec4 mew_color;\n";

    fn proof(body: &str) -> R<ShaderProof> {
        let src = format!("{HEAD}void main() {{ vec2 uv = gl_FragCoord.xy / mew_size; {body} }}\n");
        prove(&Program::parse(&src).expect("parses"))
    }

    #[test]
    fn a_static_shader_has_no_variation() {
        let p = proof("mew_color = vec4(uv.x, uv.y, 0.5, 1.0);").expect("admitted");
        assert_eq!((p.tv_per_s, p.drift_per_s, p.uses_clock, p.reads_taps), (0.0, 0.0, false, false));
    }

    #[test]
    fn the_review_counterexamples_are_refused_with_a_way_out() {
        for body in [
            "float s = step(0.0, sin(mew_time * 40.0)); mew_color = vec4(s, s, s, 1.0);",
            "float s = step(0.0, sin(mew_time * 188.49556 + 1.0)); mew_color = vec4(s, s, s, 1.0);",
            "float g = step(0.5, fract(mew_time * 0.1)); float s = step(0.0, sin(mew_time * 40.0)) * g; mew_color = vec4(s, s, s, 1.0);",
            "float h = fract(sin(mew_time) * 43758.5453); mew_color = vec4(h, h, h, 1.0);",
            "if (sin(mew_time * 40.0) > 0.0) { mew_color = vec4(1.0); } else { mew_color = vec4(0.0); }",
        ] {
            match proof(body) {
                Err(ShaderRefusal::Unprovable(why)) => assert!(why.contains("smooth") || why.contains("smoothstep"), "{why}"),
                other => panic!("{body}: {other:?}"),
            }
        }
    }

    #[test]
    fn a_fast_scroll_is_refused_and_a_slow_one_admitted() {
        let fast = proof("float f = fract(mew_time * 4.0 + uv.x); mew_color = vec4(f, f, f, 1.0);");
        assert!(matches!(fast, Err(ShaderRefusal::TooFast { .. })), "{fast:?}");
        let slow = proof("float f = fract(mew_time * 0.1 + uv.x * 3.0); float v = smoothstep(0.0, 1.0, f); mew_color = vec4(v, v, v, 1.0);").expect("admitted");
        assert!((slow.sweeps_per_s - 0.1).abs() < 1e-6, "{slow:?}");
        assert!(slow.tv_per_s <= TV_LIMIT && slow.uses_clock);
    }

    #[test]
    fn a_slow_scroll_through_a_narrow_band_is_over_the_limit() {
        // smoothstep(0.3, 0.7, ..) is 3.75 steep: 0.2 a second of ramp is 0.75 of colour in one second
        let r = proof("float f = fract(mew_time * 0.2 + uv.x * 3.0); float v = smoothstep(0.3, 0.7, f); mew_color = vec4(v, v, v, 1.0);");
        assert!(matches!(r, Err(ShaderRefusal::TooFast { .. })), "{r:?}");
    }

    #[test]
    fn the_limit_is_where_the_derivation_puts_it() {
        // 0.5 * sin(time * w) + 0.5 reaches 1.0, where gamma_lip(1.0) = 2.4 / 1.055 ≈ 2.275, so tv = 0.5 * w * (2.4 / 1.055).
        let grey = |amp: f32, w: f32| proof(&format!("float v = {amp:.3} * sin(mew_time * {w:.3}) + 0.5; mew_color = vec4(v, v, v, 1.0);"));
        let expected_tv = |amp: f32, w: f32| amp * w * gamma_lip(0.5 + amp);
        let ok = grey(0.5, 0.4).expect("under gamma-weighted TV_LIMIT is admitted");
        assert!((ok.tv_per_s - expected_tv(0.5, 0.4)).abs() < 0.01, "{ok:?}");
        assert!(ok.tv_per_s <= TV_LIMIT);
        let over = grey(0.5, 0.48);
        assert!(matches!(over, Err(ShaderRefusal::TooFast { tv, bound: FlashBound::Luminance }) if (tv - expected_tv(0.5, 0.48)).abs() < 0.01 && tv > TV_LIMIT), "{over:?}");

        // Saturated red hits RED_TV_LIMIT (0.35) well before luminance TV_LIMIT (0.5).
        let red = |w: f32| proof(&format!("float v = 0.5 * sin(mew_time * {w:.3}) + 0.5; mew_color = vec4(v, 0.0, 0.0, 1.0);"));
        let red_ok = red(0.28).expect("red below RED_TV_LIMIT is admitted");
        assert!(red_ok.tv_per_s < TV_LIMIT);
        let red_over = red(0.35);
        assert!(matches!(red_over, Err(ShaderRefusal::TooFast { tv, bound: FlashBound::SaturatedRed }) if (tv - expected_tv(0.5, 0.35)).abs() < 0.01 && tv > RED_TV_LIMIT), "{red_over:?}");
    }

    /// `smoothstep(0.24, 0.05, x)` (the 1.6.0 rain-window and gravity-ring templates) is `1 - smoothstep(0.05, 0.24, x)`
    /// to the bit on the reference raster, and the proof books both alike; edges that can meet are still refused.
    #[test]
    fn reversed_constant_edges_are_the_mirrored_smoothstep() {
        let reversed = proof("float v = smoothstep(0.24, 0.05, fract(mew_time * 0.02 + uv.x)); mew_color = vec4(v, v, v, 1.0);").expect("admitted");
        let mirrored = proof("float v = 1.0 - smoothstep(0.05, 0.24, fract(mew_time * 0.02 + uv.x)); mew_color = vec4(v, v, v, 1.0);").expect("admitted");
        assert_eq!((reversed.drift_per_s, reversed.sweeps_per_s), (mirrored.drift_per_s, mirrored.sweeps_per_s));
        assert!((reversed.tv_per_s - mirrored.tv_per_s).abs() <= 1e-6 * mirrored.tv_per_s, "{reversed:?} vs {mirrored:?}");
        // Still bounded by its steepness: the same edges swept fast are over the limit.
        let fast = proof("float v = smoothstep(0.24, 0.05, sin(mew_time * 3.0 + uv.x)); mew_color = vec4(v, v, v, 1.0);");
        assert!(matches!(fast, Err(ShaderRefusal::TooFast { bound: FlashBound::Luminance, .. })), "{fast:?}");
        for body in [
            "float v = smoothstep(0.3, 0.3, sin(mew_time * 0.1)); mew_color = vec4(v);",
            "float v = smoothstep(uv.x, 0.5, sin(mew_time * 0.1)); mew_color = vec4(v);",
        ] {
            assert!(matches!(proof(body), Err(ShaderRefusal::Unprovable(ref why)) if why.contains("edges can meet")), "{body}");
        }
        // The identity itself, on the raster's arithmetic: x across and past both edges.
        let smooth = |e0: f32, e1: f32, x: f32| {
            let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        for i in 0..=400 {
            let x = -0.2 + 0.7 * i as f32 / 400.0;
            assert!((smooth(0.24, 0.05, x) - (1.0 - smooth(0.05, 0.24, x))).abs() <= 2.0 * f32::EPSILON, "x {x}");
        }
    }

    #[test]
    fn a_refusal_names_the_limit_it_is_over() {
        let red = proof("float v = 0.5 * sin(mew_time * 0.35) + 0.5; mew_color = vec4(v, 0.0, 0.0, 1.0);").expect_err("over the red limit");
        let text = red.to_string();
        assert!(matches!(red, ShaderRefusal::TooFast { bound: FlashBound::SaturatedRed, .. }));
        assert!(text.contains(&RED_TV_LIMIT.to_string()) && !text.contains(&format!("{TV_LIMIT} a second")), "{text}");
        let grey = proof("float v = 0.5 * sin(mew_time * 0.6) + 0.5; mew_color = vec4(v, v, v, 1.0);").expect_err("over the limit");
        assert!(grey.to_string().contains(&format!("the {TV_LIMIT} a second")), "{grey}");
    }

    /// A built-in shader at the omitted speed (1x) is refused with the speed to write, the fastest step the proof admits.
    #[test]
    fn a_built_in_refusal_names_the_speed_to_write() {
        for kind in 1..=5u8 {
            let refused = builtin_proof(kind, 1.0, 1.0, 1.0, 1.0).expect_err("1x is too fast for every built-in kernel");
            let max = builtin_speed_max(kind, 1.0, 1.0).expect("a slower speed is proven");
            assert!(max > 0.0 && builtin_proof(kind, 1.0, max, 1.0, 1.0).is_ok(), "kind {kind}: {max}");
            assert!(builtin_proof(kind, 1.0, max + 1.0 / 256.0, 1.0, 1.0).is_err(), "kind {kind}: {max} is not the fastest");
            let text = builtin_refusal(kind, 1.0, 1.0, &refused);
            assert!(text.contains(&format!("`speed {max}x`")) && !text.contains("time * 0.3"), "{text}");
        }
        assert_eq!(builtin_speed_max(1, 5.0, 1.0), None, "past the table no speed is proven");
        let past = builtin_proof(1, 1.0, 0.1, 5.0, 1.0).expect_err("past the table");
        assert_eq!(builtin_refusal(1, 0.1, 5.0, &past), past.to_string());
    }

    #[test]
    fn taps_are_read_not_bounded() {
        let p = proof("float r = 1.0 - smoothstep(0.0, 0.03, abs(0.2 - mew_hitAge * 0.6)); mew_color = vec4(r, r, r, 1.0);").expect("admitted");
        assert!(p.reads_taps && !p.uses_clock && p.tv_per_s == 0.0);
    }

    #[test]
    fn a_loop_whose_length_follows_the_clock_is_refused() {
        let r = proof("float v = 0.0; for (int i = 0; float(i) < mew_time; i++) { v += 0.1; } mew_color = vec4(v);");
        assert!(matches!(r, Err(ShaderRefusal::Unprovable(_))), "{r:?}");
    }

    #[test]
    fn unrolled_loops_and_helpers_are_followed() {
        let src = format!(
            "{HEAD}float f_wave(float k) {{ return sin(gl_FragCoord.x * k + mew_time * 0.3) / k; }}\n\
             void main() {{ float v = 0.0; for (int i = 0; i < 3; i++) {{ v += f_wave(1.7 + float(i) * 1.3); }} mew_color = vec4(0.5 + 0.2 * v); }}\n"
        );
        let p = prove(&Program::parse(&src).expect("parses")).expect("admitted");
        // sum of 0.3/k over k = 1.7, 3.0, 4.3, times 0.2, on four channels weighing 1 + 1
        assert!(p.tv_per_s > 0.0 && p.tv_per_s < 0.5 && p.uses_clock, "{p:?}");
    }
}
