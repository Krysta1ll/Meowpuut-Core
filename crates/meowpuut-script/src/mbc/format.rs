//! The `MBC1` byte layout, the opcode table, the decoder and the encoder.
//!
//! Little-endian throughout. A module is a 40-byte header and five sections
//! (const pool, function table, entry table, code, block fuel); the contract
//! is `docs/mew/MBC1.md`. Instructions are 32-bit words
//! `op | a << 8 | b << 16 | c << 24` (or `op | a << 8 | bx << 16`); three
//! opcodes take one extension word.

use super::ext::{decode_ext, encode_ext, ExtTable};
use super::save_msb1::SaveMeta;
use super::{Count, MbcError, Section};
use crate::limits;

pub const MAGIC: [u8; 4] = *b"MBC1";
pub const HEADER_BYTES: usize = 40;
/// Language version this format encodes (§16.3 `lang`).
pub const LANG: (u8, u8) = crate::version::LANGUAGE;
/// Cost table version (§16.3 `cost`); [`Op::cost`] is table 1.
pub const COST_TABLE: u16 = 1;

/// Whole module (§16.3 rule 1).
pub const MAX_BYTES: usize = 64 * 1024;
/// Constant pool section (§16.3 rule 1).
pub const MAX_CONST_BYTES: usize = 8 * 1024;
/// State cells (CANVAS.md §13.1).
pub const MAX_STATE_SLOTS: u16 = 1024;
pub const MAX_SAVE_SLOTS: u16 = limits::SAVE_CELLS as u16;
pub const MAX_REGS: u16 = limits::REGISTERS_PER_FN as u16;
/// Register stack of one program: the sum of the frames on the deepest chain.
pub const MAX_STACK: u16 = limits::STACK_SLOTS as u16;
/// Frames on one call chain, the entry's included.
pub const MAX_DEPTH: u16 = limits::CALL_DEPTH as u16;
/// Top-level functions plus one handler or view per entry.
pub const MAX_FUNCS: u16 = limits::FUNCTIONS as u16 + MAX_ENTRIES;
pub const MAX_ENTRIES: u16 = 32;

const FUNC_BYTES: usize = 12;
const ENTRY_BYTES: usize = 4;
const BLOCK_BYTES: usize = 8;

macro_rules! ops {
    ($($name:ident = $byte:literal, $shape:ident, $cost:literal;)*) => {
        /// An opcode. [`Op::shape`] says how its operands are used,
        /// [`Op::cost`] is its fuel in cost table 1.
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        #[repr(u8)]
        pub enum Op { $($name = $byte,)* }

        impl Op {
            pub const ALL: &'static [Op] = &[$(Op::$name,)*];
            pub const fn from_byte(byte: u8) -> Option<Op> {
                match byte { $($byte => Some(Op::$name),)* _ => None }
            }
            pub const fn shape(self) -> Shape {
                match self { $(Op::$name => Shape::$shape,)* }
            }
            pub const fn cost(self) -> u32 {
                match self { $(Op::$name => $cost,)* }
            }
        }
    };
}

ops! {
    Nop = 0x00, Nothing, 1;
    Mov = 0x01, RegReg, 1;
    LoadK = 0x02, RegNum, 1;
    LoadS = 0x03, RegStr, 1;
    LoadI = 0x04, RegImm, 1;
    Add = 0x10, RegRegReg, 1;
    Sub = 0x11, RegRegReg, 1;
    Mul = 0x12, RegRegReg, 1;
    Div = 0x13, RegRegReg, 1;
    Mod = 0x14, RegRegReg, 1;
    Neg = 0x15, RegReg, 1;
    Min = 0x16, RegRegReg, 1;
    Max = 0x17, RegRegReg, 1;
    Pow = 0x18, RegRegReg, 2;
    Atan2 = 0x19, RegRegReg, 2;
    Math = 0x1A, Math, 2;
    Eq = 0x20, RegRegReg, 1;
    Ne = 0x21, RegRegReg, 1;
    Lt = 0x22, RegRegReg, 1;
    Le = 0x23, RegRegReg, 1;
    Not = 0x24, RegReg, 1;
    And = 0x25, RegRegReg, 1;
    Or = 0x26, RegRegReg, 1;
    Jmp = 0x30, Jump, 1;
    Jt = 0x31, CondJump, 1;
    Jf = 0x32, CondJump, 1;
    Loop = 0x33, Loop, 1;
    // §16.3 rule 7: the back edge of a fuel-bounded `while`; its cost (the
    // loop test 1 + the jump 1) makes every lap charge at least 2.
    JmpBack = 0x34, JumpBack, 2;
    Call = 0x38, Call, 4;
    Ret = 0x39, Ret, 1;
    GetG = 0x40, State, 1;
    SetG = 0x41, State, 1;
    GetGx = 0x42, StateX, 2;
    SetGx = 0x43, StateX, 2;
    GetSv = 0x44, Save, 1;
    SetSv = 0x45, Save, 1;
    GetRx = 0x46, RegX, 2;
    SetRx = 0x47, RegX, 2;
    GetSvx = 0x48, SaveX, 2;
    SetSvx = 0x49, SaveX, 2;
    Host = 0x50, Host, 4;
    Draw = 0x60, Draw, 4;
    // G-07: draw.particles; fuel adds 2 per live particle at run time.
    DrawPool = 0x61, DrawPool, 8;
    // G-13: particles.emit / particles.step; per-particle fuel at run time.
    PoolEmit = 0x62, PoolEmit, 8;
    PoolStep = 0x63, PoolStep, 8;
    Timer = 0x70, Timer, 2;
}

/// How an opcode uses its operand fields. Fields a shape does not name must
/// be zero (`E-MBC-023`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Nothing,
    /// `r[a] ← f(r[b])`
    RegReg,
    /// `r[a] ← f(r[b], r[c])`
    RegRegReg,
    /// `r[a] ← MATH_FNS[c](r[b])`
    Math,
    /// `r[a] ← num const bx`
    RegNum,
    /// `r[a] ← handle of str const bx`
    RegStr,
    /// `r[a] ← bx as i16`
    RegImm,
    /// forward `pc ← bx`
    Jump,
    /// forward `if r[a] != 0` (`JT`) / `== 0` (`JF`) `pc ← bx`
    CondJump,
    /// backward counted edge: `r[a] -= 1; if r[a] >= 1 { pc ← bx }`
    Loop,
    /// backward `pc ← bx` (`JMP_BACK`), only bounded by fuel
    JumpBack,
    /// `r[a..] ← fn b(r[a..a+params])`
    Call,
    /// return `r[a..a+b]`
    Ret,
    /// `r[a] ↔ state[bx]`
    State,
    /// `r[a] ↔ state[base + idx(r[b])]`, extension word `base | len << 16`
    StateX,
    /// `r[a] ↔ save[bx]`
    Save,
    /// `r[a] ↔ save[base + idx(r[b])]`, extension word `base | len << 16`
    SaveX,
    /// `r[a] ↔ r[base + idx(r[b])]`, extension word `base | len << 16`
    RegX,
    /// `r[a..a+rets] ← host(cap b, fn ext.lo)(r[a..a+c])`, extension word
    /// `fn | rets << 16`
    Host,
    /// emit `MDL1` op `b` from `r[a..a+arity]`; `c` is flags, or the point
    /// count for `POLY`
    Draw,
    /// G-07: emit `MDL1` op `b` (`PARTICLES`) from `r[a..a+PARTICLE_ARGS]`
    /// and the pool in state, extension word `list base | capacity << 16`
    DrawPool,
    /// G-13: `particles.emit` from `r[a..a+EMIT_ARGS]` into the pool of the
    /// extension word (as `DrawPool`)
    PoolEmit,
    /// G-13: `particles.step` from `r[a..a+STEP_ARGS]` over the pool of the
    /// extension word (as `DrawPool`)
    PoolStep,
    /// timer op `b` ([`TimerOp`]) on slot `c` (`< TIMER_SLOTS`), operands
    /// from `r[a..a+TimerOp::regs]`
    Timer,
}

impl Shape {
    pub const fn has_ext(self) -> bool {
        matches!(
            self,
            Shape::StateX | Shape::SaveX | Shape::RegX | Shape::Host | Shape::DrawPool | Shape::PoolEmit | Shape::PoolStep
        )
    }
}

/// Registers a `DRAWPX` reads: shape, ref, colour (4), end colour (4),
/// blend (-1 takes the scope's mode).
pub const PARTICLE_ARGS: u32 = 11;
/// Registers a `PEMIT` reads: n, x, y, then the `[lo, hi]` ranges of speed,
/// angle, life and size.
pub const EMIT_ARGS: u32 = 11;
/// Registers a `PSTEP` reads: gravity x, gravity y, drag.
pub const STEP_ARGS: u32 = 3;
/// State cells of one `Particle`: x, y, vx, vy, age, life, size.
pub const PARTICLE_CELLS: usize = 7;
/// Timer slots of one program (§6.7).
pub const TIMER_SLOTS: u8 = 8;

/// The `b` field of `TIMER` (§6.7). `After`/`Every` read `r[a]` seconds and
/// `r[a+1]` the tag's str handle (handed back as `e.tag`); `Active` and
/// `Remaining` write `r[a]`; `Clear` uses no slot (`c = 0`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum TimerOp {
    After = 0,
    Every = 1,
    Cancel = 2,
    Clear = 3,
    Active = 4,
    Remaining = 5,
}

impl TimerOp {
    pub const fn from_byte(byte: u8) -> Option<TimerOp> {
        Some(match byte {
            0 => TimerOp::After,
            1 => TimerOp::Every,
            2 => TimerOp::Cancel,
            3 => TimerOp::Clear,
            4 => TimerOp::Active,
            5 => TimerOp::Remaining,
            _ => return None,
        })
    }

    /// Registers from `a` the op reads or writes.
    pub const fn regs(self) -> u32 {
        match self {
            TimerOp::After | TimerOp::Every => 2,
            TimerOp::Cancel | TimerOp::Clear => 0,
            TimerOp::Active | TimerOp::Remaining => 1,
        }
    }

    /// Schedules or cancels: a state write under rule 6.
    pub const fn writes(self) -> bool {
        matches!(self, TimerOp::After | TimerOp::Every | TimerOp::Cancel | TimerOp::Clear)
    }
}

/// Unary functions of `MATH`, by `c`.
pub const MATH_FNS: [&str; 15] = [
    "abs", "floor", "ceil", "round", "sqrt", "sin", "cos", "tan", "exp", "ln", "sign", "fract", "asin", "acos", "atan",
];

/// Capabilities whose host calls act (§6.2): forbidden under `view`.
pub const ACTING_CAPS: [crate::host::Cap; 3] = [crate::host::Cap::Rand, crate::host::Cap::Sfx, crate::host::Cap::Haptic];

/// Registers a `DRAW` of `MDL1` opcode `op` reads, `None` when the VM does
/// not emit that opcode. Colours are 4 registers (r g b a, 0–1), text is 5
/// (template str handle, 4 args); `count` is `c` (POLY's point count).
// --- G-08: `DRAW 0x4B` (`PATH_EX`) sub-op `c` bytes ---
pub const PATH_DRAW_BEGIN_SOLID: u8 = 0x00;
pub const PATH_DRAW_BEGIN_GRAD: u8 = 0x02;
pub const PATH_DRAW_MOVE: u8 = 0x10;
pub const PATH_DRAW_LINE: u8 = 0x11;
pub const PATH_DRAW_QUAD: u8 = 0x12;
pub const PATH_DRAW_CUBIC: u8 = 0x13;
pub const PATH_DRAW_CLOSE: u8 = 0x14;
pub const PATH_DRAW_END: u8 = 0x1F;

pub const fn draw_arity(op: u8, count: u8) -> Option<u32> {
    Some(match op {
        0x01 => 4,                                                   // CLEAR color
        0x02 => 8,                                                   // RECT x y w h color
        0x03 => 9,                                                   // RRECT x y w h r color
        0x04 => 7,                                                   // CIRCLE cx cy r color
        0x05 => 8,                                                   // ELLIPSE cx cy rx ry color
        0x06 => 9,                                                   // LINE x0 y0 x1 y1 width color
        0x07 => 10,                                                  // TRI 3 points color
        0x08 if count >= 3 && count as u32 <= limits::POLY_POINTS => 2 * count as u32 + 4, // POLY
        0x09 => 10,                                                  // ARC cx cy r a0 a1 width color
        0x0A => 14,                                                  // TEXT x y size color align weight text
        0x0B => 6,                                                   // SPRITE id flags cx cy scale rot
        0x0C => 7,                                                   // CAT who pose flags cx cy size rot
        0x0D => 9,                                                   // ICON id flags cx cy size color
        0x0E => 5,                                                   // SHADE id x y w h
        0x10 | 0x11 => 0,                                            // PUSH POP
        0x12 => 6,                                                   // XFORM a b c d tx ty
        0x13 => 1,                                                   // ALPHA a
        0x14 => 4,                                                   // CLIP x y w h
        0x20 => 10,                                                  // LIVE_CLOCK x y size color format align weight
        0x21 => 10,                                                  // LIVE_TIMER x y size color until align weight
        0x22 => 10,                                                  // LIVE_PROGRESS x y w h color from until
        0x30 => 7,                                                   // A11Y text has_value value
        // CANVAS-LIMITS G-2: GLYPH_ROW pool x y n step size color[4] halo[4] seed jitter,
        // emitted as one MDL1 GLYPH_RUN (pixel atlas).
        0x45 if count == 0 => 16,
        // CANVAS-LIMITS G-4/G-5: 字景 pixel art, expanded by the VM into PUSH, XFORM, one
        // PIXEL_BITS per colour and POP. c = 0 `zjCat`: who pose face flipX suit cx cy scale
        // rot ink[4] red[4]; c = 1 `zjStamp`: name flipX cx cy scale rot ink[4] red[4] window[4].
        0x46 => match count {
            0 => 17,
            1 => 18,
            _ => return None,
        },
        // G-06: BLEND_MODE mode (0..=15); c must be 0.
        0x47 if count == 0 => 1,
        // SHADE_RECT id shape x y w h r data[4] tint[4]
        0x48 if count == 0 => 15,
        // --- G-08: `PATH_EX` sub-ops ---
        0x4B => match count {
            PATH_DRAW_BEGIN_SOLID => 11,
            PATH_DRAW_BEGIN_GRAD => 16,
            PATH_DRAW_MOVE | PATH_DRAW_LINE => 2,
            PATH_DRAW_QUAD => 4,
            PATH_DRAW_CUBIC => 6,
            PATH_DRAW_CLOSE | PATH_DRAW_END => 0,
            _ => return None,
        },
        0x4D => 13,                                                  // IMAGE slot fit sampling x y w h u0 v0 u1 v1 alpha radius
        // G-10: TEXT_BOX (x y w h size lineH color[4] weight align valign overflow maxLines text[5] + count*span[8])
        0x4C if (count as usize) <= limits::TEXT_BOX_SPANS => 20 + 8 * (count as u32),
        _ => return None,
    })
}

pub const fn abc(op: Op, a: u8, b: u8, c: u8) -> u32 {
    op as u32 | (a as u32) << 8 | (b as u32) << 16 | (c as u32) << 24
}

pub const fn abx(op: Op, a: u8, bx: u16) -> u32 {
    op as u32 | (a as u32) << 8 | (bx as u32) << 16
}

/// Extension word of `GETGX`/`SETGX`/`GETRX`/`SETRX` (`lo` base, `hi` len)
/// and `HOST` (`lo` fn id, `hi` results).
pub const fn ext(lo: u16, hi: u16) -> u32 {
    lo as u32 | (hi as u32) << 16
}

/// A decoded instruction word.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Word(pub u32);

impl Word {
    pub const fn op(self) -> u8 {
        self.0 as u8
    }
    pub const fn a(self) -> u8 {
        (self.0 >> 8) as u8
    }
    pub const fn b(self) -> u8 {
        (self.0 >> 16) as u8
    }
    pub const fn c(self) -> u8 {
        (self.0 >> 24) as u8
    }
    pub const fn bx(self) -> u16 {
        (self.0 >> 16) as u16
    }
}

/// What an entry runs on. Event handlers get the event's payload as their
/// parameters (`Press`/`Release`: the `Pad` record, `Touch`: the `Touch`
/// record, CANVAS.md §7.1); the other entries take none.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum EntryKind {
    Start = 0,
    Tick = 1,
    Pause = 2,
    Resume = 3,
    Press = 4,
    Release = 5,
    Touch = 6,
    /// One per view; the entry's `view` byte is the index of the view in the
    /// host's view list (0 for an unnamed view).
    View = 7,
    /// `on timer(e)`: `e.tag` str handle, `e.count`; needs cap `time`.
    Timer = 8,
}

impl EntryKind {
    pub const fn from_byte(byte: u8) -> Option<EntryKind> {
        Some(match byte {
            0 => EntryKind::Start,
            1 => EntryKind::Tick,
            2 => EntryKind::Pause,
            3 => EntryKind::Resume,
            4 => EntryKind::Press,
            5 => EntryKind::Release,
            6 => EntryKind::Touch,
            7 => EntryKind::View,
            8 => EntryKind::Timer,
            _ => return None,
        })
    }

    /// Parameter registers of the entry's function: the flattened payload
    /// (`Pad` = index row col id x y held, `Touch` = id phase x y).
    pub const fn params(self) -> u8 {
        match self {
            EntryKind::Press | EntryKind::Release => 7,
            EntryKind::Touch => 4,
            EntryKind::Timer => 2,
            _ => 0,
        }
    }
}

/// A constant pool record. A `Str` register holds the record's index.
#[derive(Clone, PartialEq, Debug)]
pub enum Const {
    /// Tag 0, `f64`; finite.
    Num(f64),
    /// Tag 1, `u16` byte length, UTF-8.
    Str(String),
}

/// A function table record (12 bytes): `u32 start, u32 len` in code words,
/// `u16 regs, u8 params, u8 rets`. Functions tile the code section in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Func {
    pub start: u32,
    pub len: u32,
    pub regs: u16,
    pub params: u8,
    pub rets: u8,
}

/// An entry table record (4 bytes): `u8 kind, u8 view, u16 func`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Entry {
    pub kind: EntryKind,
    pub view: u8,
    pub func: u16,
}

/// A block fuel record (8 bytes): `u32 start` (absolute code word), `u32
/// fuel`. The VM charges `fuel` when control enters the block.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Block {
    pub start: u32,
    pub fuel: u32,
}

/// A whole module. [`decode`] checks only the layout (rule 1); a module is
/// safe to run only after [`super::verify()`].
#[derive(Clone, PartialEq, Debug)]
pub struct Module {
    pub lang: (u8, u8),
    pub cost: u16,
    /// Index of the host in [`crate::host::HostId::ALL`].
    pub host: u16,
    /// Declared capability bits (`1 << Cap as u32`); informational only.
    pub caps: u32,
    pub state_slots: u16,
    pub save_slots: u16,
    /// Register slots on the deepest call chain; the verifier recomputes it.
    pub max_stack: u16,
    /// Frames on the deepest call chain; the verifier recomputes it.
    pub max_depth: u16,
    pub consts: Vec<Const>,
    pub funcs: Vec<Func>,
    pub entries: Vec<Entry>,
    pub code: Vec<u32>,
    pub blocks: Vec<Block>,
    /// Optional trailing `ext_table` (omitted on wire when empty).
    pub ext: ExtTable,
    /// Structured `save` metadata, carried in the same trailing `ext_table`.
    pub save_meta: Option<SaveMeta>,
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Reads the layout of an untrusted module: header, section lengths against
/// counts and record sizes, limits on counts, the constant pool. Allocation
/// is bounded by the input length; nothing panics.
pub fn decode(bytes: &[u8]) -> Result<Module, MbcError> {
    if bytes.len() > MAX_BYTES {
        return Err(MbcError::TooLarge { len: bytes.len() });
    }
    if bytes.len() < HEADER_BYTES {
        return Err(MbcError::Truncated { at: bytes.len() });
    }
    if bytes[..4] != MAGIC {
        return Err(MbcError::BadMagic);
    }
    let counts: [u16; 8] = std::array::from_fn(|i| u16_at(bytes, 14 + 2 * i));
    let lens: [usize; 5] = std::array::from_fn(|i| usize::from(u16_at(bytes, 30 + 2 * i)));
    let total = HEADER_BYTES + lens.iter().sum::<usize>();
    if bytes.len() < total {
        return Err(MbcError::Truncated { at: bytes.len() });
    }
    let [n_consts, n_types, n_funcs, n_entries, state_slots, save_slots, max_stack, max_depth] = counts;
    let limit = |which, value: u16, max: u16| {
        if value > max {
            Err(MbcError::Count { which, value: u32::from(value) })
        } else {
            Ok(())
        }
    };
    limit(Count::Types, n_types, 0)?;
    limit(Count::Functions, n_funcs, MAX_FUNCS)?;
    limit(Count::Entries, n_entries, MAX_ENTRIES)?;
    limit(Count::StateSlots, state_slots, MAX_STATE_SLOTS + limits::PARTICLE_POOL_SLOTS as u16)?;
    limit(Count::SaveSlots, save_slots, MAX_SAVE_SLOTS)?;
    let [l_consts, l_funcs, l_entries, l_code, l_blocks] = lens;
    let section = |ok: bool, section| if ok { Ok(()) } else { Err(MbcError::SectionLength { section }) };
    section(l_consts <= MAX_CONST_BYTES, Section::Consts)?;
    section(l_funcs == usize::from(n_funcs) * FUNC_BYTES, Section::Functions)?;
    section(l_entries == usize::from(n_entries) * ENTRY_BYTES, Section::Entries)?;
    section(l_code % 4 == 0, Section::Code)?;
    section(l_blocks % BLOCK_BYTES == 0, Section::BlockFuel)?;

    let mut at = HEADER_BYTES;
    let consts = decode_consts(&bytes[at..at + l_consts], at, n_consts)?;
    at += l_consts;
    let funcs = bytes[at..at + l_funcs]
        .chunks_exact(FUNC_BYTES)
        .map(|r| Func { start: u32_at(r, 0), len: u32_at(r, 4), regs: u16_at(r, 8), params: r[10], rets: r[11] })
        .collect();
    at += l_funcs;
    let mut entries = Vec::with_capacity(usize::from(n_entries));
    for (i, r) in bytes[at..at + l_entries].chunks_exact(ENTRY_BYTES).enumerate() {
        let kind = EntryKind::from_byte(r[0]).ok_or(MbcError::Entry { entry: i as u16 })?;
        entries.push(Entry { kind, view: r[1], func: u16_at(r, 2) });
    }
    at += l_entries;
    let code = bytes[at..at + l_code].chunks_exact(4).map(|w| u32_at(w, 0)).collect();
    at += l_code;
    let blocks = bytes[at..at + l_blocks].chunks_exact(BLOCK_BYTES).map(|r| Block { start: u32_at(r, 0), fuel: u32_at(r, 4) }).collect();
    // A module with `save` cells always carries the save record (rule 8).
    let (ext, save_meta) = if bytes.len() > total {
        decode_ext(&bytes[total..], total, save_slots)?
    } else {
        (ExtTable::default(), None)
    };
    if save_slots > 0 && save_meta.is_none() {
        return Err(MbcError::ExtTable { at: total });
    }
    Ok(Module {
        lang: (bytes[4], bytes[5]),
        cost: u16_at(bytes, 6),
        host: u16_at(bytes, 8),
        caps: u32_at(bytes, 10),
        state_slots,
        save_slots,
        max_stack,
        max_depth,
        consts,
        funcs,
        entries,
        code,
        blocks,
        ext,
        save_meta,
    })
}

/// Exactly `count` records filling `pool` (which starts at byte `base`).
fn decode_consts(pool: &[u8], base: usize, count: u16) -> Result<Vec<Const>, MbcError> {
    let mut out = Vec::new();
    let mut at = 0;
    for _ in 0..count {
        let bad = MbcError::Const { at: base + at };
        let tag = *pool.get(at).ok_or(bad)?;
        let body = &pool[at + 1..];
        match tag {
            0 => {
                let raw: [u8; 8] = body.get(..8).ok_or(bad)?.try_into().map_err(|_| bad)?;
                let value = f64::from_le_bytes(raw);
                if !value.is_finite() {
                    return Err(bad);
                }
                out.push(Const::Num(value));
                at += 9;
            }
            1 => {
                let len = usize::from(u16::from_le_bytes(body.get(..2).ok_or(bad)?.try_into().map_err(|_| bad)?));
                let text = body.get(2..2 + len).ok_or(bad)?;
                out.push(Const::Str(std::str::from_utf8(text).map_err(|_| bad)?.to_owned()));
                at += 3 + len;
            }
            _ => return Err(bad),
        }
    }
    if at != pool.len() {
        return Err(MbcError::Const { at: base + at });
    }
    Ok(out)
}

/// Writes a module in the layout [`decode`] reads. Counts and section
/// lengths come from the vectors; a module too large for the `u16` fields
/// is a compiler bug, so it panics with the field named.
pub fn encode(module: &Module) -> Vec<u8> {
    let mut consts = Vec::new();
    for c in &module.consts {
        match c {
            Const::Num(v) => {
                consts.push(0);
                consts.extend_from_slice(&v.to_le_bytes());
            }
            Const::Str(s) => {
                consts.push(1);
                consts.extend_from_slice(&narrow(s.len(), "string constant length").to_le_bytes());
                consts.extend_from_slice(s.as_bytes());
            }
        }
    }
    let mut funcs = Vec::new();
    for f in &module.funcs {
        funcs.extend_from_slice(&f.start.to_le_bytes());
        funcs.extend_from_slice(&f.len.to_le_bytes());
        funcs.extend_from_slice(&f.regs.to_le_bytes());
        funcs.extend_from_slice(&[f.params, f.rets]);
    }
    let mut entries = Vec::new();
    for e in &module.entries {
        entries.extend_from_slice(&[e.kind as u8, e.view]);
        entries.extend_from_slice(&e.func.to_le_bytes());
    }
    let code: Vec<u8> = module.code.iter().flat_map(|w| w.to_le_bytes()).collect();
    let blocks: Vec<u8> = module.blocks.iter().flat_map(|b| [b.start.to_le_bytes(), b.fuel.to_le_bytes()]).flatten().collect();

    let mut out = Vec::with_capacity(HEADER_BYTES + consts.len() + funcs.len() + entries.len() + code.len() + blocks.len());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&[module.lang.0, module.lang.1]);
    out.extend_from_slice(&module.cost.to_le_bytes());
    out.extend_from_slice(&module.host.to_le_bytes());
    out.extend_from_slice(&module.caps.to_le_bytes());
    let counts = [
        narrow(module.consts.len(), "consts"),
        0,
        narrow(module.funcs.len(), "funcs"),
        narrow(module.entries.len(), "entries"),
        module.state_slots,
        module.save_slots,
        module.max_stack,
        module.max_depth,
    ];
    let lens = [consts.len(), funcs.len(), entries.len(), code.len(), blocks.len()].map(|l| narrow(l, "section length"));
    for v in counts.iter().chain(&lens) {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for s in [consts, funcs, entries, code, blocks] {
        out.extend_from_slice(&s);
    }
    encode_ext(&module.ext, module.save_meta.as_ref(), &mut out);
    out
}

fn narrow(value: usize, what: &str) -> u16 {
    u16::try_from(value).unwrap_or_else(|_| panic!("MBC1 encode: {what} {value} exceeds u16"))
}
