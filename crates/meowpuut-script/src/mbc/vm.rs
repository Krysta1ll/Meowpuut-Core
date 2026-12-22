//! Deterministic `MBC1` register VM, transactional handler execution, PCG32 PRNG,
//! pad/touch state table, bounded `sfx`/`haptic` queues, and `MSV1` save blobs.

use super::ext::{FxEntry, HapticPattern};
use super::flicker::{text_width, FlickerLimiter, Mdl1Builder, ViewLimits};
use super::format::{
    Const, EntryKind, Module, Op, TimerOp, Word, MAX_SAVE_SLOTS, EMIT_ARGS, PARTICLE_ARGS, PARTICLE_CELLS, TIMER_SLOTS,
};
use super::fx::{encode_sfx_note, encode_sfx_play, encode_sfx_synth, FX_MAX_SEED};
use super::gestures::{quantize_unit, GestureTracker, TouchGestures, TouchPhase, TouchUnit, FORCE_STEPS, MAX_TOUCHES};
use super::host_abi::{draw_total_arity, phrase_text, resolve_host, HostAbiEntry, HostTarget};
use super::save_msb1::{
    decode_msb1_into, encode_msb1_into as encode_msb1_raw, SaveCellKind, MSB1_MAX_CELLS,
};
pub use super::save_msb1::SaveError;
use super::verify::{verify, Policy};
use super::MbcError;
use crate::bound::cost as bound_cost;
use crate::check::sig::enums::{PHRASES, SESSION_KIND};
use crate::check::sig::host::{HostConst, Ns, SnapTy};
use crate::fold::math::{self, total};
use crate::host::kit::KIT_FONTS;
use crate::host::{Cap, HostId, ViewSpace};
use crate::limits;

pub const SAVE_MAGIC: [u8; 4] = *b"MSV1";
pub const SAVE_VERSION: u8 = 1;
pub const SAVE_HEADER_BYTES: usize = 8;
pub const MAX_SAVE_BLOB_BYTES: usize = SAVE_HEADER_BYTES + (MAX_SAVE_SLOTS as usize) * 8;
pub const MAX_SFX_PER_STEP: usize = 8;
pub const MAX_HAPTIC_PER_STEP: usize = 8;

const NO_BLOCK: u32 = u32::MAX;

/// Creation-time verification, host-ABI binding, or environment validation error.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VmError {
    Verify(MbcError),
    UnknownHostFn {
        pc: u32,
        cap: Cap,
        fn_id: u16,
    },
    HostArity {
        pc: u32,
        cap: Cap,
        fn_id: u16,
        found_args: u8,
        found_rets: u16,
        expected_args: u8,
        expected_rets: u8,
    },
    UnsupportedHost {
        host: HostId,
    },
    BadEnv {
        field: &'static str,
    },
}

impl From<MbcError> for VmError {
    fn from(err: MbcError) -> Self {
        Self::Verify(err)
    }
}

/// Runtime trap of a handler or `view` invocation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VmTrap {
    OutOfFuel,
    BadStringHandle { pc: u32 },
}

/// Fuel budgets per entry kind (`CANVAS.md` §13.1).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FuelBudgets {
    pub start: u32,
    pub tick: u32,
    pub event: u32,
    pub view: u32,
}

impl Default for FuelBudgets {
    fn default() -> Self {
        Self {
            start: 100_000,
            tick: 40_000,
            event: 8_000,
            view: 40_000,
        }
    }
}

impl FuelBudgets {
    pub fn for_host(host: HostId) -> Self {
        let b = host.profile().budgets;
        let def = Self::default();
        Self {
            start: b.fuel_start.unwrap_or(def.start),
            tick: b.fuel_tick.unwrap_or(def.tick),
            event: b.fuel_event.unwrap_or(def.event),
            view: b.fuel_view.unwrap_or(def.view),
        }
    }
}

/// Deterministic PCG32 (`pcg_oneseq_64_xsh_rr_32`) PRNG (`CANVAS.md` §11).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pcg32 {
    state: u64,
    inc: u64,
}

impl Pcg32 {
    pub const fn new(seed: u64) -> Self {
        let mut rng = Self { state: 0, inc: 0x1405_7B7E_F767_814F };
        let _ = rng.next_u32();
        rng.state = rng.state.wrapping_add(seed);
        let _ = rng.next_u32();
        rng
    }

    pub const fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(self.inc);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        xorshifted.rotate_right(rot)
    }

    pub fn next_f64(&mut self) -> f64 {
        f64::from(self.next_u32()) * (1.0 / 4_294_967_296.0)
    }
}

/// Standard `keyboard.canvas` pad layout (`CANVAS.md` §6.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum PadLayout {
    None = 0,
    #[default]
    One = 1,
    Two = 2,
    Keys = 3,
}

impl PadLayout {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::One),
            2 => Some(Self::Two),
            3 => Some(Self::Keys),
            _ => None,
        }
    }

    pub const fn count(self) -> u8 {
        match self {
            Self::None => 0,
            Self::One => 1,
            Self::Two => 2,
            Self::Keys => 26,
        }
    }

    pub const fn rows(self) -> u8 {
        match self {
            Self::None => 0,
            Self::One | Self::Two => 1,
            Self::Keys => 3,
        }
    }

    pub const fn cols(self, row: i32) -> u8 {
        match (self, row) {
            (Self::One, 0) => 1,
            (Self::Two, 0) => 2,
            (Self::Keys, 0) => 10,
            (Self::Keys, 1) => 9,
            (Self::Keys, 2) => 7,
            _ => 0,
        }
    }

    /// `(x, y, w, h)` in logical `320x160` canvas units; `(0,0,0,0)` when out of range.
    pub fn rect(self, idx: i32) -> [f64; 4] {
        match self {
            Self::None => [0.0; 4],
            Self::One if idx == 0 => [0.0, 0.0, 320.0, 160.0],
            Self::Two if idx == 0 => [0.0, 0.0, 160.0, 160.0],
            Self::Two if idx == 1 => [160.0, 0.0, 160.0, 160.0],
            Self::Keys if (0..10).contains(&idx) => [2.0 + 32.0 * f64::from(idx), 4.0, 28.0, 48.0],
            Self::Keys if (10..19).contains(&idx) => {
                [18.0 + 32.0 * f64::from(idx - 10), 56.0, 28.0, 48.0]
            }
            Self::Keys if (19..26).contains(&idx) => {
                [50.0 + 32.0 * f64::from(idx - 19), 108.0, 28.0, 48.0]
            }
            _ => [0.0; 4],
        }
    }

    pub fn row_col(self, idx: i32) -> Option<(u8, u8)> {
        match self {
            Self::One if idx == 0 => Some((0, 0)),
            Self::Two if (0..2).contains(&idx) => Some((0, idx as u8)),
            Self::Keys if (0..10).contains(&idx) => Some((0, idx as u8)),
            Self::Keys if (10..19).contains(&idx) => Some((1, (idx - 10) as u8)),
            Self::Keys if (19..26).contains(&idx) => Some((2, (idx - 19) as u8)),
            _ => None,
        }
    }

    pub const fn index(self, row: i32, col: i32) -> i32 {
        match (self, row, col) {
            (Self::One, 0, 0) => 0,
            (Self::Two, 0, 0..=1) => col,
            (Self::Keys, 0, 0..=9) => col,
            (Self::Keys, 1, 0..=8) => 10 + col,
            (Self::Keys, 2, 0..=6) => 19 + col,
            _ => -1,
        }
    }

    pub fn at(self, x: f64, y: f64) -> i32 {
        if !(0.0..=320.0).contains(&x) || !(0.0..=160.0).contains(&y) {
            return -1;
        }
        match self {
            Self::None => -1,
            Self::One => 0,
            Self::Two => i32::from(x >= 160.0),
            Self::Keys => {
                let (row, base, count, x0) = if y < 52.0 {
                    (0, 0, 10, 16.0)
                } else if y < 104.0 {
                    (1, 10, 9, 32.0)
                } else {
                    (2, 19, 7, 64.0)
                };
                let _ = row;
                let mut best = -1;
                let mut best_d = 16.000_001;
                for c in 0..count {
                    let cx = x0 + 32.0 * f64::from(c);
                    let d = (x - cx).abs();
                    if d <= 16.0 && d < best_d {
                        best_d = d;
                        best = base + c;
                    }
                }
                best
            }
        }
    }
}

/// Snapshot environment supplied by the host at tick/view boundaries.
#[derive(Clone, PartialEq, Debug)]
pub struct VmEnv {
    pub box_w: f64,
    pub box_h: f64,
    pub rate: f64,
    /// `0 = light`, `1 = dark`.
    pub scheme: u8,
    pub reduce_motion: bool,
    pub low_power: bool,
    /// `0 = zh`, `1 = en`, `2 = ja`.
    pub locale: u8,
    pub clock_hour: u8,
    pub clock_minute: u8,
    pub date_year: u16,
    pub date_month: u8,
    pub date_day: u8,
    pub date_weekday: u8,
    pub date_day_of_year: u16,
    /// Quantized `[0.0, 1.0]` in 5% steps.
    pub battery_level: f64,
    pub battery_charging: bool,
    pub session_state: u8,
    pub session_step: u16,
    pub session_steps: u16,
    pub session_kind: u8,
    pub session_started_at: f64,
    pub session_ends_at: f64,
    pub session_minutes: u16,
    /// Resolved RGBA `[0..=1]` for the 14 colour tokens (`KIT_TOKENS[0..14]`).
    pub kit_colors: [[f64; 4]; 14],
    pub kit_radius: f64,
    pub kit_stroke: f64,
    /// Ordinal in `KIT_FONTS` (`0..5`).
    pub kit_font: u8,
    pub kit_material: String,
    pub kit_motif: String,
    pub pad_layout: PadLayout,
    /// Resolved local image slots for `asset.width`/`height` and `draw.image` (`L§9.5`).
    pub images: crate::host::ImageSlotTable,
    /// Quantised multi-touch gesture snapshot (`CANVAS.md` §7.3, G-17).
    pub touch_gestures: TouchGestures,
    /// Per-finger pressure in `1/16` steps (`0..=16`); only read when `touch_has_force` (CANVAS-LIMITS G-9).
    pub touch_force_q: [u8; MAX_TOUCHES],
    /// The device reports real pressure. Without it a held finger reads `touch.force == 1`.
    pub touch_has_force: bool,
    // G-18: opt-in device motion (`CANVAS.md` §7.5, `LANGUAGE.md` §16.5).
    /// Quantized low-pass gravity in `1/16 g` units (`-16..=16` per axis).
    pub gravity_q: [i8; 3],
    /// Opt-in per-cart toggle「使用傾斜」and accelerometer availability (`false` by default).
    pub motion_on: bool,
}

impl Default for VmEnv {
    fn default() -> Self {
        Self {
            box_w: 320.0,
            box_h: 160.0,
            rate: 30.0,
            scheme: 0,
            reduce_motion: false,
            low_power: false,
            locale: 0,
            clock_hour: 12,
            clock_minute: 0,
            date_year: 2026,
            date_month: 12,
            date_day: 4,
            date_weekday: 5,
            date_day_of_year: 338,
            battery_level: 1.0,
            battery_charging: false,
            session_state: 0,
            session_step: 0,
            session_steps: 1,
            session_kind: 0,
            session_started_at: 0.0,
            session_ends_at: 0.0,
            session_minutes: 25,
            kit_colors: [
                [0.965, 0.945, 0.906, 1.0], // 0 deck
                [0.925, 0.898, 0.851, 1.0], // 1 deck2
                [0.925, 0.898, 0.851, 1.0], // 2 bar
                [0.169, 0.165, 0.157, 1.0], // 3 ink
                [0.451, 0.435, 0.412, 1.0], // 4 inkSoft
                [0.882, 0.855, 0.804, 1.0], // 5 pill
                [0.835, 0.804, 0.749, 1.0], // 6 pill2
                [0.169, 0.165, 0.157, 1.0], // 7 pillText
                [0.851, 0.557, 0.373, 1.0], // 8 accent
                [0.773, 0.259, 0.161, 1.0], // 9 accent2
                [1.000, 0.992, 0.976, 1.0], // 10 key
                [0.910, 0.882, 0.835, 1.0], // 11 keyUtil
                [0.169, 0.165, 0.157, 1.0], // 12 keyText
                [0.780, 0.749, 0.698, 1.0], // 13 border
            ],
            kit_radius: 8.0,
            kit_stroke: 1.0,
            kit_font: 0,
            kit_material: String::from("flat"),
            kit_motif: String::new(),
            pad_layout: PadLayout::One,
            images: crate::host::ImageSlotTable::empty(),
            touch_gestures: TouchGestures::default(),
            touch_force_q: [0; MAX_TOUCHES],
            touch_has_force: false,
            gravity_q: [0, 0, 0],
            motion_on: false,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct PadSlot {
    pub down: bool,
    pub held_ticks: u32,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct TouchSlot {
    pub down: bool,
    pub x: f64,
    pub y: f64,
}

/// Lifecycle or input event stepped through [`Vm::step`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum VmEvent {
    Start,
    Tick,
    Pause,
    Resume,
    Press { pad: u8, touch_id: u8, x: f64, y: f64 },
    Release { pad: u8, touch_id: u8, x: f64, y: f64 },
    /// `phase`: `0 = down`, `1 = move`, `2 = up`, `3 = cancel`.
    Touch { id: u8, phase: u8, x: f64, y: f64 },
}

/// `Vm::host_features` bit 0: the host plays `haptic.level` bytes (bit 7 = 0, bit 6 = 1).
pub const HOST_FEATURE_HAPTIC_LEVEL: u32 = 1;

/// `true` for a staged `haptic.level` byte (bit 7 = 0, bit 6 = 1; CANVAS-LIMITS G-8).
const fn is_haptic_level(b: u8) -> bool {
    b & 0xC0 == 0x40
}

/// Encodes `haptic.level(strength, {sharp})`: `strength` and `sharp` clamp to `0..=1`, then
/// quantize to 1/15 (bits 0–3) and 1/3 (bits 4–5) under the level flag, bit 6.
pub fn encode_haptic_level(strength: f64, sharp: f64) -> u8 {
    let s = (total(strength).clamp(0.0, 1.0) * 15.0).round() as u8;
    let k = (total(sharp).clamp(0.0, 1.0) * 3.0).round() as u8;
    0x40 | (k << 4) | s
}

/// Output of one [`Vm::step`] invocation.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct StepResult {
    /// Fuel of the handlers that committed in this step.
    pub fuel_used: u32,
    pub sfx: [u32; MAX_SFX_PER_STEP],
    pub sfx_len: u8,
    pub haptic: [u8; MAX_HAPTIC_PER_STEP],
    pub haptic_len: u8,
    pub save_dirty: bool,
    /// `on timer` runs of this tick that ran out of fuel and were rolled
    /// back (`R-FUEL` each); the rest of the frame still ran (§6.7).
    pub timer_traps: u8,
}

impl StepResult {
    fn merge(&mut self, r: &StepResult) {
        self.fuel_used = self.fuel_used.saturating_add(r.fuel_used);
        for &s in &r.sfx[..usize::from(r.sfx_len)] {
            if usize::from(self.sfx_len) < MAX_SFX_PER_STEP {
                self.sfx[usize::from(self.sfx_len)] = s;
                self.sfx_len += 1;
            }
        }
        for &h in &r.haptic[..usize::from(r.haptic_len)] {
            // A later `haptic.level` of the same step replaces the earlier one (G-8).
            if is_haptic_level(h) {
                if let Some(pos) = self.haptic[..usize::from(self.haptic_len)].iter().position(|&b| is_haptic_level(b)) {
                    self.haptic[pos] = h;
                    continue;
                }
            }
            if usize::from(self.haptic_len) < MAX_HAPTIC_PER_STEP {
                self.haptic[usize::from(self.haptic_len)] = h;
                self.haptic_len += 1;
            }
        }
        self.save_dirty = r.save_dirty;
    }
}

/// One of the 8 timer slots (§6.7). `due` is the absolute tick it fires on
/// (`0` = not armed); `period` is `0` for `timer.after`.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct TimerSlot {
    due: u64,
    period: u64,
    count: u32,
    /// Str handle of the tag, handed back as `e.tag`.
    tag: f64,
}

/// Output of [`Vm::render_view`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ViewOutput<'a> {
    pub mdl: &'a [u8],
    pub fuel_used: u32,
    pub flash_clamped: bool,
    pub dropped_ops: bool,
    pub dropped_area: bool,
    pub r_drw_001: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SfxBucket {
    Play,
    Note,
    Synth,
}

#[derive(Clone, Copy, Debug)]
struct CallFrame {
    ret_pc: u32,
    caller_base: usize,
    caller_fn: u16,
    dst_reg: u8,
}

/// Deterministic `MBC1` virtual machine with zero per-tick heap churn.
#[derive(Clone, Debug)]
pub struct Vm {
    module: Module,
    host: HostId,
    pub budgets: FuelBudgets,
    pub view_limits: ViewLimits,
    block_fuel_at: Vec<u32>,
    host_at: Vec<Option<HostAbiEntry>>,
    /// By [`EntryKind`] (the `View` index is unused).
    entry_fn: [Option<u16>; 9],
    /// The program must be stepped every frame: it has `on tick`, or reads
    /// time (`time.*`, `timer.remaining`) and so changes with every tick.
    every_frame: bool,
    timers: [TimerSlot; TIMER_SLOTS as usize],
    timers_backup: [TimerSlot; TIMER_SLOTS as usize],
    view_fn: [Option<u16>; 256],
    stack: Vec<f64>,
    frames: Vec<CallFrame>,
    state: Vec<f64>,
    state_backup: Vec<f64>,
    save: Vec<f64>,
    save_backup: Vec<f64>,
    save_defaults: Vec<f64>,
    save_cell_kinds: Vec<SaveCellKind>,
    save_schema_hash: [u8; 32],
    cart_hash: [u8; 32],
    save_dirty: bool,
    rng: Pcg32,
    tick_count: u64,
    /// `tick_count` at the last `render_view`: the flash limiter's clock runs on logic time,
    /// so a host that draws every other tick (or a poster bake that samples) is judged by the
    /// same 1 s window as one that draws every tick (CANVAS-LIMITS G-1).
    last_view_tick: Option<u64>,
    env: VmEnv,
    pads: [PadSlot; 26],
    touches: [TouchSlot; MAX_TOUCHES],
    gestures: GestureTracker,
    staged_sfx: [u32; MAX_SFX_PER_STEP],
    staged_sfx_len: u8,
    staged_haptic: [u8; MAX_HAPTIC_PER_STEP],
    staged_haptic_len: u8,
    staged_active_haptic: Option<Option<(u8, u64)>>,
    /// Last `haptic.level` byte of the running handler (G-8); sent at commit if due.
    staged_level: Option<u8>,
    /// The level byte the program asked for last and the tick of that call (committed per handler).
    level_want: Option<(u8, u64)>,
    /// The non-zero level byte last given to the host and the tick it was sent on; `None`
    /// while the host holds level 0.
    level_sent: Option<(u8, u64)>,
    rate_level_changes: u8,
    /// `HOST_FEATURE_*` bits the host passed at create; level bytes are never emitted without theirs.
    pub host_features: u32,
    active_haptic_pattern: Option<(u8, u64)>,
    staged_save_dirty: bool,
    rate_sec_bucket: u64,
    rate_play_used: u8,
    rate_note_used: u8,
    rate_synth_used: u8,
    rate_haptic_used: u8,
    rate_haptic_pattern_used: u8,
    // G-18: latched `<= 10 Hz` quantized gravity snapshot exposed to scripts.
    motion_visible_q: [i8; 3],
    motion_next_tick: u64,
    mdl_builder: Mdl1Builder,
    flicker: FlickerLimiter,
    fmt_scratch: String,
}

impl Vm {
    /// Verifies `MBC1` `bytes` against `policy`, validates every `HOST` call's
    /// `(cap, fn_id)` and arity, and preallocates the register stack (`verified.max_stack`)
    /// and state/draw buffers once so ticks perform zero heap allocations.
    pub fn new(bytes: &[u8], policy: &Policy, seed: u64) -> Result<Self, VmError> {
        let verified = verify(bytes, policy)?;
        let module = verified.into_module();
        let code_len = module.code.len();

        let mut block_fuel_at = vec![NO_BLOCK; code_len];
        for b in &module.blocks {
            block_fuel_at[b.start as usize] = b.fuel;
        }

        let mut host_at = vec![None; code_len];
        let mut fn_reads_time = vec![false; module.funcs.len()];
        let mut fn_callees: Vec<Vec<usize>> = vec![Vec::new(); module.funcs.len()];
        for (fi, f) in module.funcs.iter().enumerate() {
            let end = f.start + f.len;
            let mut pc = f.start;
            while pc < end {
                let w = Word(module.code[pc as usize]);
                let op = Op::from_byte(w.op()).expect("verified opcode");
                let has_ext = op.shape().has_ext();
                if op == Op::Host {
                    let cap = Cap::ALL[usize::from(w.b())];
                    let args = w.c();
                    let ext_w = module.code[pc as usize + 1];
                    let fn_id = (ext_w & 0xFFFF) as u16;
                    let rets = (ext_w >> 16) as u16;
                    let call = resolve_host(cap, fn_id).ok_or(VmError::UnknownHostFn { pc, cap, fn_id })?;
                    if !call.matches_arity(args, rets) {
                        return Err(VmError::HostArity {
                            pc,
                            cap,
                            fn_id,
                            found_args: args,
                            found_rets: rets,
                            expected_args: call.args,
                            expected_rets: call.rets,
                        });
                    }
                    host_at[pc as usize] = Some(call);
                    fn_reads_time[fi] |= cap == Cap::Time;
                } else if op == Op::Timer {
                    fn_reads_time[fi] |= w.b() == TimerOp::Remaining as u8;
                } else if op == Op::Call {
                    fn_callees[fi].push(usize::from(w.b()));
                } else if op == Op::Draw {
                    let Some(arity) = draw_total_arity(w.b(), w.c()) else {
                        return Err(VmError::Verify(MbcError::DrawOp { pc }));
                    };
                    if arity > 0 && u32::from(w.a()) + arity > u32::from(f.regs) {
                        return Err(VmError::Verify(MbcError::Register { pc }));
                    }
                }
                pc += 1 + u32::from(has_ext);
            }
        }

        let mut entry_fn = [None; 9];
        let mut view_fn = [None; 256];
        let mut view_stack: Vec<usize> = Vec::new();
        for e in &module.entries {
            if e.kind == EntryKind::View {
                view_fn[usize::from(e.view)] = Some(e.func);
                view_stack.push(usize::from(e.func));
            } else {
                entry_fn[e.kind as usize] = Some(e.func);
            }
        }
        // Only `view`-reachable time reads (`time.*`, `timer.remaining`) force
        // per-frame stepping; reads inside `on timer`/`on press` do not wake
        // idle frames when the program has no `on tick`.
        let mut seen = vec![false; module.funcs.len()];
        let mut view_reads_time = false;
        while let Some(fi) = view_stack.pop() {
            if seen[fi] {
                continue;
            }
            seen[fi] = true;
            if fn_reads_time[fi] {
                view_reads_time = true;
                break;
            }
            view_stack.extend_from_slice(&fn_callees[fi]);
        }

        let profile = policy.host.profile();
        // `LANGUAGE.md` §17.3: `None` in `HostProfile::budgets` means the host
        // has no view/draw entry point (`keyboard.theme`, `kit`) and cannot run in the VM.
        let (Some(draw_ops), Some(area_units)) = (profile.budgets.draw_ops, profile.budgets.area_units) else {
            return Err(VmError::UnsupportedHost { host: policy.host });
        };
        let (vw, vh) = match profile.space {
            ViewSpace::Fixed { w, h } => (f32::from(w), f32::from(h)),
            ViewSpace::Box => (320.0, 160.0),
            ViewSpace::None => return Err(VmError::UnsupportedHost { host: policy.host }),
        };
        let view_limits = ViewLimits {
            view_w: vw,
            view_h: vh,
            max_ops: draw_ops.min(u32::from(u16::MAX)) as u16,
            max_area_units: area_units,
            max_glyphs: profile.budgets.glyphs.max(1),
            max_path_points: profile.budgets.path_points,
            // `web.playground` native mode is the canvas's 320 × 160 space (HOSTS.md §18.2).
            is_canvas: matches!(policy.host, HostId::KeyboardCanvas | HostId::WebPlayground),
            kit_font: 0,
            text_box_max_size: if profile.caps.contains(Cap::Text) {
                crate::text::TEXT_BOX_SIZE_MAX_TEXT_HOST
            } else {
                crate::text::TEXT_BOX_SIZE_MAX_CANVAS
            },
            sprite_half: {
                let mut half = [8u8; crate::limits::SPRITES_WIDE];
                for (h, sp) in half.iter_mut().zip(&module.ext.sprites) {
                    *h = (sp.w.max(sp.h).max(16) / 2).max(8);
                }
                half
            },
            sprite_mean: sprite_means(&module.ext.sprites, &VmEnv::default().kit_colors),
            glyph_key: crate::zj::mix32((seed as u32) ^ ((seed >> 32) as u32) ^ 0x9E37_79B9),
        };
        let env = VmEnv {
            box_w: f64::from(vw),
            box_h: f64::from(vh),
            rate: profile.budgets.rate_default.map_or(30.0, f64::from),
            ..VmEnv::default()
        };

        let state_len = usize::from(module.state_slots);
        // `decode` guarantees `save_meta` whenever the module has save slots.
        let (save_defaults, save_cell_kinds, save_schema_hash, cart_hash) = match &module.save_meta {
            Some(meta) => (meta.defaults.clone(), meta.cell_kinds.clone(), meta.schema_hash, meta.cart_hash),
            None => (Vec::new(), Vec::new(), [0; 32], [0; 32]),
        };
        let save = save_defaults.clone();
        let save_backup = save.clone();
        Ok(Self {
            host: policy.host,
            budgets: FuelBudgets::for_host(policy.host),
            view_limits,
            block_fuel_at,
            host_at,
            entry_fn,
            every_frame: view_reads_time || entry_fn[EntryKind::Tick as usize].is_some(),
            timers: [TimerSlot::default(); TIMER_SLOTS as usize],
            timers_backup: [TimerSlot::default(); TIMER_SLOTS as usize],
            view_fn,
            stack: vec![0.0; usize::from(module.max_stack)],
            frames: Vec::with_capacity(usize::from(module.max_depth)),
            state: vec![0.0; state_len],
            state_backup: vec![0.0; state_len],
            save,
            save_backup,
            save_defaults,
            save_cell_kinds,
            save_schema_hash,
            cart_hash,
            save_dirty: false,
            rng: Pcg32::new(seed),
            tick_count: 0,
            last_view_tick: None,
            env,
            pads: [PadSlot::default(); 26],
            touches: [TouchSlot::default(); MAX_TOUCHES],
            gestures: GestureTracker::default(),
            staged_sfx: [0; MAX_SFX_PER_STEP],
            staged_sfx_len: 0,
            staged_haptic: [0; MAX_HAPTIC_PER_STEP],
            staged_haptic_len: 0,
            staged_active_haptic: None,
            staged_level: None,
            level_want: None,
            level_sent: None,
            rate_level_changes: 0,
            host_features: 0,
            active_haptic_pattern: None,
            staged_save_dirty: false,
            rate_sec_bucket: u64::MAX,
            rate_play_used: 0,
            rate_note_used: 0,
            rate_synth_used: 0,
            rate_haptic_used: 0,
            rate_haptic_pattern_used: 0,
            motion_visible_q: [0, 0, 0],
            motion_next_tick: 0,
            mdl_builder: Mdl1Builder::new(),
            flicker: FlickerLimiter::new(),
            fmt_scratch: String::with_capacity(128),
            module,
        })
    }

    pub fn module(&self) -> &Module {
        &self.module
    }

    /// Returns the constant [`HapticPattern`] for `fx_index` if present in `ext_table`.
    pub fn haptic_pattern(&self, fx_index: u8) -> Option<&HapticPattern> {
        match self.module.ext.fx_table.get(usize::from(fx_index)) {
            Some(FxEntry::Haptic(pat)) => Some(pat),
            _ => None,
        }
    }

    /// Returns the `fx_index` of the currently running haptic pattern, if any.
    pub fn active_haptic_pattern(&self) -> Option<u8> {
        let (idx, ends_at) = self.active_haptic_pattern?;
        (self.tick_count < ends_at).then_some(idx)
    }

    pub fn host(&self) -> HostId {
        self.host
    }

    pub fn state(&self) -> &[f64] {
        &self.state
    }

    pub fn save_slots(&self) -> &[f64] {
        &self.save
    }

    pub fn save_defaults(&self) -> &[f64] {
        &self.save_defaults
    }

    pub fn save_schema_hash(&self) -> [u8; 32] {
        self.save_schema_hash
    }

    pub fn cart_hash(&self) -> [u8; 32] {
        self.cart_hash
    }

    /// Resets `save` slots to the program's declared initial values and clears `save_dirty`.
    pub fn reset_save(&mut self) {
        self.save.copy_from_slice(&self.save_defaults);
        self.save_dirty = false;
    }

    pub fn is_save_dirty(&self) -> bool {
        self.save_dirty
    }

    pub fn clear_save_dirty(&mut self) {
        self.save_dirty = false;
    }

    pub fn tick_count(&self) -> u64 {
        self.tick_count
    }

    pub fn stack_capacity(&self) -> usize {
        self.stack.capacity()
    }

    pub fn env(&self) -> &VmEnv {
        &self.env
    }

    pub fn set_env(&mut self, mut env: VmEnv) -> Result<(), VmError> {
        if !(1.0..=240.0).contains(&env.rate) {
            return Err(VmError::BadEnv { field: "rate" });
        }
        if !(1.0..=4096.0).contains(&env.box_w) {
            return Err(VmError::BadEnv { field: "box_w" });
        }
        if !(1.0..=4096.0).contains(&env.box_h) {
            return Err(VmError::BadEnv { field: "box_h" });
        }
        if !(0.0..=1.0).contains(&env.battery_level) {
            return Err(VmError::BadEnv { field: "battery_level" });
        }
        let img_budget = u64::from(self.host.profile().budgets.image_bytes);
        if env.images.slots().len() > crate::limits::IMAGES
            || env.images.total_decoded_bytes() > img_budget
        {
            return Err(VmError::BadEnv { field: "images.image_bytes" });
        }
        let max_g = crate::limits::MOTION_GRAVITY_STEPS;
        if env.gravity_q.iter().any(|&g| !(-max_g..=max_g).contains(&g)) {
            return Err(VmError::BadEnv { field: "gravity_q" });
        }
        if !env.motion_on {
            env.gravity_q = [0, 0, 0];
        }
        if env.touch_force_q.iter().any(|&q| q > FORCE_STEPS) {
            return Err(VmError::BadEnv { field: "touch_force_q" });
        }
        // Pressure is a `keyboard.canvas` input (CANVAS-LIMITS G-9); other hosts never see it.
        if self.touch_unit() != TouchUnit::One {
            env.touch_force_q = [0; MAX_TOUCHES];
            env.touch_has_force = false;
        }
        // Ordinal domains: `HOSTS.md` §3.5, `SESSION_KIND`, the `states`/`steps`
        // cart keys (`≤ 6` idents, `1..=8` steps) and `KIT_FONTS`.
        let ordinals: [(&'static str, bool); 14] = [
            ("scheme", env.scheme <= 1),
            ("locale", env.locale <= 2),
            ("clock_hour", env.clock_hour <= 23),
            ("clock_minute", env.clock_minute <= 59),
            ("date_month", (1..=12).contains(&env.date_month)),
            ("date_day", (1..=31).contains(&env.date_day)),
            ("date_weekday", (1..=7).contains(&env.date_weekday)),
            ("date_day_of_year", (1..=366).contains(&env.date_day_of_year)),
            ("session_state", env.session_state < 6),
            ("session_kind", usize::from(env.session_kind) < SESSION_KIND.len()),
            ("session_steps", (1..=8).contains(&env.session_steps)),
            ("session_step", env.session_step <= env.session_steps),
            ("session_minutes", (1..=480).contains(&env.session_minutes)),
            ("kit_font", usize::from(env.kit_font) < KIT_FONTS.len()),
        ];
        if let Some(&(field, _)) = ordinals.iter().find(|(_, ok)| !ok) {
            return Err(VmError::BadEnv { field });
        }
        // `HOSTS.md` §3.5 / `LANGUAGE.md` §8.2: `battery.level` is quantized in 5% steps.
        env.battery_level = (env.battery_level * 20.0).round() / 20.0;
        env.touch_gestures = env.touch_gestures.quantized(self.touch_unit());
        if env.touch_gestures != self.env.touch_gestures {
            self.gestures.note_host_gestures(&env.touch_gestures, &self.touches);
        }
        // `keyboard.canvas` is 320 × 160 unless its host says otherwise (a built-in game fills the panel).
        if self.host == HostId::KeyboardCanvas || matches!(self.host.profile().space, ViewSpace::Box) {
            self.view_limits.view_w = env.box_w as f32;
            self.view_limits.view_h = env.box_h as f32;
        }
        if env.kit_colors != self.env.kit_colors {
            self.view_limits.sprite_mean = sprite_means(&self.module.ext.sprites, &env.kit_colors);
        }
        self.env = env;
        self.latch_motion(true);
        Ok(())
    }

    fn touch_unit(&self) -> TouchUnit {
        self.host.profile().touch_unit()
    }

    pub fn set_pad_states(&mut self, pads: &[PadSlot]) {
        let n = pads.len().min(self.pads.len());
        self.pads[..n].copy_from_slice(&pads[..n]);
    }

    pub fn set_touch_states(&mut self, touches: &[TouchSlot]) {
        let unit = self.touch_unit();
        for (dst, src) in self.touches.iter_mut().zip(touches.iter()) {
            *dst = TouchSlot {
                down: src.down,
                x: if src.down { quantize_unit(src.x, unit) } else { 0.0 },
                y: if src.down { quantize_unit(src.y, unit) } else { 0.0 },
            };
        }
        self.gestures.sync_touches(&self.touches);
    }

    pub fn set_touch_gestures(&mut self, gestures: TouchGestures) {
        self.env.touch_gestures = gestures.quantized(self.touch_unit());
        self.gestures.note_host_gestures(&self.env.touch_gestures, &self.touches);
    }

    /// Loads and validates an `MSV1` save blob (`magic, u8 version, u16 slot_count, u8 pad,
    /// finite f64s`).
    /// Atomic: leaves existing `save` slots untouched if validation fails.
    pub fn load_save(&mut self, blob: &[u8]) -> Result<(), SaveError> {
        if blob.len() < SAVE_HEADER_BYTES {
            return Err(SaveError::Malformed);
        }
        if blob[0..4] != SAVE_MAGIC {
            return Err(SaveError::BadMagic);
        }
        let ver = blob[4];
        if ver != SAVE_VERSION {
            return Err(SaveError::UnsupportedVersion(u16::from(ver)));
        }
        // `slot_count` is a `u16` at bytes 5..7 so the 256-cell maximum fits; every blob of
        // <= 255 cells is unchanged (byte 6 was its zero pad).
        if blob[7] != 0 {
            return Err(SaveError::Malformed);
        }
        let found = u16::from_le_bytes([blob[5], blob[6]]);
        if found > MAX_SAVE_SLOTS {
            return Err(SaveError::Malformed);
        }
        if found != self.module.save_slots {
            return Err(SaveError::SlotCountMismatch { expected: self.module.save_slots, found });
        }
        let count = usize::from(found);
        if blob.len() != SAVE_HEADER_BYTES + count * 8 {
            return Err(SaveError::Malformed);
        }
        let mut parsed = [0.0f64; MAX_SAVE_SLOTS as usize];
        for (i, slot) in parsed[..count].iter_mut().enumerate() {
            let at = SAVE_HEADER_BYTES + i * 8;
            let raw: [u8; 8] = blob[at..at + 8].try_into().map_err(|_| SaveError::Malformed)?;
            let v = f64::from_le_bytes(raw);
            if !v.is_finite() {
                return Err(SaveError::NonFinite { slot: i });
            }
            *slot = total(v);
        }
        self.save[..count].copy_from_slice(&parsed[..count]);
        self.save_dirty = false;
        Ok(())
    }

    /// Encodes `save` slots (`MSV1`) into `out` without altering `save_dirty`.
    pub fn encode_save_into(&self, out: &mut Vec<u8>) {
        let count = usize::from(self.module.save_slots);
        out.clear();
        out.reserve(SAVE_HEADER_BYTES + count * 8);
        out.extend_from_slice(&SAVE_MAGIC);
        out.push(SAVE_VERSION);
        out.extend_from_slice(&(count as u16).to_le_bytes());
        out.push(0);
        for &v in &self.save[..count] {
            out.extend_from_slice(&total(v).to_le_bytes());
        }
    }

    /// Encodes the module's `save` slots into `out` (`MSV1`, `8 + 8 * save_slots` bytes)
    /// and clears the dirty flag.
    pub fn dump_save_into(&mut self, out: &mut Vec<u8>) {
        self.encode_save_into(out);
        self.save_dirty = false;
    }

    pub fn dump_save(&mut self) -> Vec<u8> {
        let mut out = Vec::with_capacity(SAVE_HEADER_BYTES + usize::from(self.module.save_slots) * 8);
        self.dump_save_into(&mut out);
        out
    }

    /// Encodes `save` slots as an authenticated `MSB1` blob (`LANGUAGE.md` §16.5a)
    /// into `out` without altering `save_dirty`.
    pub fn encode_msb1_into(&self, key: &[u8; 32], out: &mut Vec<u8>) -> Result<(), SaveError> {
        encode_msb1_raw(key, &self.save_schema_hash, &self.cart_hash, &self.save, out)
    }

    /// Encodes `save` slots as `MSB1` and clears `save_dirty` on success.
    pub fn save_msb1(&mut self, key: &[u8; 32]) -> Result<Vec<u8>, SaveError> {
        let mut out = Vec::new();
        self.encode_msb1_into(key, &mut out)?;
        self.save_dirty = false;
        Ok(out)
    }

    /// Validates an `MSB1` blob once at the trust boundary (magic, version, cell count,
    /// HMAC-SHA256, `schema_hash`, `cart_hash`, finite/domain checks).
    ///
    /// On any failure (`E-SAV-002`), resets `save` slots to the program's declared
    /// initial values and clears `save_dirty` (LANGUAGE.md §16.5a, CANVAS.md §10).
    pub fn load_msb1(&mut self, key: &[u8; 32], blob: &[u8]) -> Result<(), SaveError> {
        let cart_hash = self.cart_hash;
        self.load_msb1_of(key, &cart_hash, blob)
    }

    /// `load_msb1` for a program the host itself ships a newer version of: the save may come from any earlier
    /// version with the same `save` block.
    pub fn load_msb1_update(&mut self, key: &[u8; 32], blob: &[u8]) -> Result<(), SaveError> {
        let cart_hash = blob.get(40..72).and_then(|h| h.try_into().ok()).unwrap_or(self.cart_hash);
        self.load_msb1_of(key, &cart_hash, blob)
    }

    fn load_msb1_of(&mut self, key: &[u8; 32], cart_hash: &[u8; 32], blob: &[u8]) -> Result<(), SaveError> {
        let n = self.save.len();
        let mut parsed = [0.0f64; MSB1_MAX_CELLS as usize];
        match decode_msb1_into(key, &self.save_schema_hash, cart_hash, &self.save_cell_kinds, blob, &mut parsed[..n]) {
            Ok(()) => {
                self.save.copy_from_slice(&parsed[..n]);
                self.save_dirty = false;
                Ok(())
            }
            Err(err) => {
                self.reset_save();
                Err(err)
            }
        }
    }
}

impl Vm {
    fn dt(&self) -> f64 {
        1.0 / self.env.rate.max(1.0)
    }

    /// Minimum ticks between visible `motion.*` updates to hold `<= 10 Hz` (`CANVAS.md` §7.5).
    fn motion_min_ticks(&self) -> u64 {
        (self.env.rate / f64::from(crate::limits::MOTION_MAX_HZ)).ceil().max(1.0) as u64
    }

    /// Enforces toggle-off zeroing and the `<= 10 Hz` rate cap for `motion.*`.
    /// When latched from `set_env` (before the next tick), adds +1 so the
    /// upcoming tick's observation and the subsequent latch stay `>= min_ticks` apart.
    fn latch_motion(&mut self, from_set_env: bool) {
        if !self.env.motion_on {
            self.motion_visible_q = [0, 0, 0];
            return;
        }
        if self.env.gravity_q == self.motion_visible_q {
            return;
        }
        if self.tick_count >= self.motion_next_tick {
            let min_ticks = self.motion_min_ticks();
            self.motion_visible_q = self.env.gravity_q;
            self.motion_next_tick = self
                .tick_count
                .saturating_add(min_ticks)
                .saturating_add(u64::from(from_set_env));
        }
    }

    fn motion_gravity_f64(&self) -> [f64; 3] {
        if !self.env.motion_on {
            return [0.0, 0.0, 0.0];
        }
        let step = f64::from(crate::limits::MOTION_GRAVITY_STEPS);
        [
            f64::from(self.motion_visible_q[0]) / step,
            f64::from(self.motion_visible_q[1]) / step,
            f64::from(self.motion_visible_q[2]) / step,
        ]
    }

    /// Runs one lifecycle or input event handler transactionally. A `Tick`
    /// first fires the due timers (see [`Vm::fire_timers`]).
    ///
    /// On [`VmTrap::OutOfFuel`], `state`, `save`, `save_dirty`, and the PCG32 PRNG
    /// are rolled back to their pre-handler snapshot and buffered `sfx`/`haptic`
    /// events from the trapped handler are discarded (`LANGUAGE.md` §6.6).
    pub fn step(&mut self, event: VmEvent) -> Result<StepResult, VmTrap> {
        let mut params_buf = [0.0f64; 7];
        let unit = self.touch_unit();
        let (kind, params_len, budget) = match event {
            VmEvent::Start => (EntryKind::Start, 0usize, self.budgets.start),
            VmEvent::Tick => {
                for p in &mut self.pads {
                    if p.down {
                        p.held_ticks = p.held_ticks.saturating_add(1);
                    }
                }
                self.tick_count = self.tick_count.saturating_add(1);
                let dt = self.dt();
                self.gestures.on_tick(dt, &mut self.touches, &mut self.env.touch_gestures);
                self.latch_motion(false);
                (EntryKind::Tick, 0, self.budgets.tick)
            }
            VmEvent::Pause => (EntryKind::Pause, 0, self.budgets.event),
            VmEvent::Resume => (EntryKind::Resume, 0, self.budgets.event),
            VmEvent::Press { pad, touch_id, x, y } => {
                let (row, col) = self
                    .env
                    .pad_layout
                    .row_col(i32::from(pad))
                    .expect("press pad index validated against pad_layout at boundary");
                self.pads[usize::from(pad)] = PadSlot { down: true, held_ticks: 0 };
                params_buf = [
                    f64::from(pad),
                    f64::from(row),
                    f64::from(col),
                    f64::from(touch_id),
                    quantize_unit(x, unit),
                    quantize_unit(y, unit),
                    0.0,
                ];
                (EntryKind::Press, 7, self.budgets.event)
            }
            VmEvent::Release { pad, touch_id, x, y } => {
                let (row, col) = self
                    .env
                    .pad_layout
                    .row_col(i32::from(pad))
                    .expect("release pad index validated against pad_layout at boundary");
                let slot = &mut self.pads[usize::from(pad)];
                let held_ticks = slot.held_ticks;
                *slot = PadSlot { down: false, held_ticks: 0 };
                let held = f64::from(held_ticks) * self.dt();
                params_buf = [
                    f64::from(pad),
                    f64::from(row),
                    f64::from(col),
                    f64::from(touch_id),
                    quantize_unit(x, unit),
                    quantize_unit(y, unit),
                    held,
                ];
                (EntryKind::Release, 7, self.budgets.event)
            }
            VmEvent::Touch { id, phase, x, y } => {
                let phase_enum = TouchPhase::from_u8(phase)
                    .expect("touch phase validated at boundary (0..=3)");
                let tid = usize::from(id);
                let (qx, qy) = (quantize_unit(x, unit), quantize_unit(y, unit));
                if matches!(phase_enum, TouchPhase::Up | TouchPhase::Cancel) {
                    self.touches[tid] = TouchSlot { down: false, x: 0.0, y: 0.0 };
                } else {
                    self.touches[tid] = TouchSlot { down: true, x: qx, y: qy };
                }
                self.gestures.on_touch(
                    tid,
                    phase_enum,
                    qx,
                    qy,
                    unit,
                    &self.touches,
                    &mut self.env.touch_gestures,
                );
                params_buf[..4].copy_from_slice(&[f64::from(id), f64::from(phase), qx, qy]);
                (EntryKind::Touch, 4, self.budgets.event)
            }
        };

        // §6.7: input → due timers (slot 0..7) → `tick`; the host renders
        // `view` after the step.
        let mut out = StepResult { save_dirty: self.save_dirty, ..StepResult::default() };
        if kind == EntryKind::Tick {
            self.fire_timers(&mut out)?;
        }
        if let Some(func_idx) = self.entry_fn[kind as usize] {
            let r = self.run_txn(func_idx, &params_buf[..params_len], budget)?;
            out.merge(&r);
        }
        self.finish_haptic_level(kind, &mut out);
        Ok(out)
    }

    /// Fires every timer due at this tick in slot order, each `on timer` as
    /// its own transaction with the `event` budget. A run out of fuel rolls
    /// back that run only (its timer changes included) and the frame goes on.
    fn fire_timers(&mut self, out: &mut StepResult) -> Result<(), VmTrap> {
        let now = self.tick_count;
        for slot in 0..usize::from(TIMER_SLOTS) {
            let t = self.timers[slot];
            if t.due == 0 || t.due > now {
                continue;
            }
            let count = t.count.saturating_add(1);
            self.timers[slot] = if t.period > 0 {
                TimerSlot { due: now + t.period, count, ..t }
            } else {
                TimerSlot::default()
            };
            let Some(func_idx) = self.entry_fn[EntryKind::Timer as usize] else { continue };
            match self.run_txn(func_idx, &[t.tag, f64::from(count)], self.budgets.event) {
                Ok(r) => out.merge(&r),
                Err(VmTrap::OutOfFuel) => out.timer_traps = out.timer_traps.saturating_add(1),
                Err(trap) => return Err(trap),
            }
        }
        Ok(())
    }

    /// The tick the host must step next (`MPLStepOut.wake_at_tick`, §6.7):
    /// the next tick when the program runs every frame, else the earliest
    /// armed timer, else `0` (nothing scheduled: wake on input only).
    pub fn wake_at_tick(&self) -> u64 {
        if self.every_frame {
            return self.tick_count + 1;
        }
        self.timers.iter().filter(|t| t.due != 0).map(|t| t.due).min().unwrap_or(0)
    }

    /// Advances the tick clock over up to `n` idle frames a host slept
    /// through, never onto [`Vm::wake_at_tick`] (that tick is stepped as a
    /// `Tick`). Idle frames run no code, so skipping them is the same as
    /// stepping them. Returns the frames skipped; `0` for a program that
    /// runs every frame.
    pub fn skip_idle_ticks(&mut self, n: u64) -> u64 {
        if self.every_frame {
            return 0;
        }
        let skip = match self.wake_at_tick() {
            0 => n,
            wake => n.min(wake - 1 - self.tick_count),
        };
        self.tick_count += skip;
        for p in &mut self.pads {
            if p.down {
                p.held_ticks = p.held_ticks.saturating_add(skip.min(u64::from(u32::MAX)) as u32);
            }
        }
        skip
    }

    /// One handler run as a transaction (`LANGUAGE.md` §6.6).
    fn run_txn(&mut self, func_idx: u16, params: &[f64], budget: u32) -> Result<StepResult, VmTrap> {
        self.state_backup.copy_from_slice(&self.state);
        self.timers_backup = self.timers;
        self.save_backup.copy_from_slice(&self.save);
        let prev_save_dirty = self.save_dirty;
        let prev_rng = self.rng;
        let prev_level_want = self.level_want;
        let prev_rate_state = (
            self.rate_sec_bucket,
            self.rate_play_used,
            self.rate_note_used,
            self.rate_synth_used,
            self.rate_haptic_used,
            self.rate_haptic_pattern_used,
        );
        self.staged_sfx_len = 0;
        self.staged_haptic_len = 0;
        self.staged_active_haptic = None;
        self.staged_level = None;
        self.staged_save_dirty = false;

        match self.run_entry(func_idx, params, budget, false) {
            Ok(fuel_used) => {
                if self.staged_save_dirty {
                    self.save_dirty = true;
                }
                if let Some(code) = self.staged_level.take() {
                    self.level_want = Some((code, self.tick_count));
                }
                if let Some(next) = self.staged_active_haptic.take() {
                    self.active_haptic_pattern = next;
                } else if let Some((_, ends_at)) = self.active_haptic_pattern {
                    if self.tick_count >= ends_at {
                        self.active_haptic_pattern = None;
                    }
                }
                Ok(StepResult {
                    fuel_used,
                    sfx: self.staged_sfx,
                    sfx_len: self.staged_sfx_len,
                    haptic: self.staged_haptic,
                    haptic_len: self.staged_haptic_len,
                    save_dirty: self.save_dirty,
                    timer_traps: 0,
                })
            }
            Err(trap) => {
                self.state.copy_from_slice(&self.state_backup);
                self.timers = self.timers_backup;
                self.save.copy_from_slice(&self.save_backup);
                self.save_dirty = prev_save_dirty;
                self.rng = prev_rng;
                self.level_want = prev_level_want;
                (
                    self.rate_sec_bucket,
                    self.rate_play_used,
                    self.rate_note_used,
                    self.rate_synth_used,
                    self.rate_haptic_used,
                    self.rate_haptic_pattern_used,
                ) = prev_rate_state;
                self.staged_sfx_len = 0;
                self.staged_haptic_len = 0;
                self.staged_active_haptic = None;
                self.staged_level = None;
                self.staged_save_dirty = false;
                Err(trap)
            }
        }
    }

    /// Evaluates `view` (`view_index`, `0` for unnamed `view { }`), encodes `DRAW`
    /// instructions into a valid `MDL1` byte stream, and applies the flash rate limiter.
    /// On `OutOfFuel` the half-built list is dropped and the flash limiter is
    /// untouched: the host keeps showing its previous frame (§6.3).
    pub fn render_view(&mut self, view_index: u8) -> Result<ViewOutput<'_>, VmTrap> {
        let dt = self.dt();
        let mut limits = self.view_limits;
        limits.kit_font = self.env.kit_font.min(4);
        self.mdl_builder.begin(limits);
        let fuel_used = if let Some(func_idx) = self.view_fn[usize::from(view_index)] {
            self.run_entry(func_idx, &[], self.budgets.view, true)?
        } else {
            0
        };
        let dropped_ops = self.mdl_builder.dropped_ops;
        let dropped_area = self.mdl_builder.dropped_area;
        let r_drw_001 = self.mdl_builder.r_drw_001;
        let ticks = self.last_view_tick.map_or(1, |t| self.tick_count.saturating_sub(t).max(1));
        self.last_view_tick = Some(self.tick_count);
        let (mdl, flash_clamped) = self.mdl_builder.finish(&mut self.flicker, dt * ticks as f64);
        Ok(ViewOutput {
            mdl,
            fuel_used,
            flash_clamped,
            dropped_ops,
            dropped_area,
            r_drw_001,
        })
    }

    fn run_entry(
        &mut self,
        func_idx: u16,
        params: &[f64],
        budget: u32,
        in_view: bool,
    ) -> Result<u32, VmTrap> {
        self.frames.clear();
        let entry = self.module.funcs[usize::from(func_idx)];
        let regs = usize::from(entry.regs);
        self.stack[..params.len()].copy_from_slice(params);
        self.stack[params.len()..regs].fill(0.0);

        let mut base = 0usize;
        let mut cur_fn = func_idx;
        let mut fn_start = entry.start;
        let mut pc = entry.start;
        let mut fuel_left = budget;

        loop {
            let b_fuel = self.block_fuel_at[pc as usize];
            if b_fuel != NO_BLOCK {
                if fuel_left < b_fuel {
                    return Err(VmTrap::OutOfFuel);
                }
                fuel_left -= b_fuel;
            }

            let w = Word(self.module.code[pc as usize]);
            let op = Op::from_byte(w.op()).expect("verified opcode");
            let a = usize::from(w.a());
            let b = usize::from(w.b());
            let c = usize::from(w.c());
            let bx = w.bx();

            match op {
                Op::Nop => pc += 1,
                Op::Mov => {
                    self.stack[base + a] = self.stack[base + b];
                    pc += 1;
                }
                Op::LoadK => {
                    let Const::Num(v) = self.module.consts[usize::from(bx)] else {
                        unreachable!()
                    };
                    self.stack[base + a] = total(v);
                    pc += 1;
                }
                Op::LoadS => {
                    self.stack[base + a] = f64::from(bx);
                    pc += 1;
                }
                Op::LoadI => {
                    self.stack[base + a] = f64::from(bx as i16);
                    pc += 1;
                }
                Op::Add => {
                    self.stack[base + a] = total(self.stack[base + b] + self.stack[base + c]);
                    pc += 1;
                }
                Op::Sub => {
                    self.stack[base + a] = total(self.stack[base + b] - self.stack[base + c]);
                    pc += 1;
                }
                Op::Mul => {
                    self.stack[base + a] = total(self.stack[base + b] * self.stack[base + c]);
                    pc += 1;
                }
                Op::Div => {
                    let rhs = self.stack[base + c];
                    self.stack[base + a] =
                        if rhs == 0.0 { 0.0 } else { total(self.stack[base + b] / rhs) };
                    pc += 1;
                }
                Op::Mod => {
                    let (lhs, rhs) = (self.stack[base + b], self.stack[base + c]);
                    self.stack[base + a] =
                        if rhs == 0.0 { 0.0 } else { total(lhs - rhs * (lhs / rhs).floor()) };
                    pc += 1;
                }
                Op::Neg => {
                    self.stack[base + a] = total(-self.stack[base + b]);
                    pc += 1;
                }
                Op::Min => {
                    let (x, y) = (total(self.stack[base + b]), total(self.stack[base + c]));
                    self.stack[base + a] = x.min(y);
                    pc += 1;
                }
                Op::Max => {
                    let (x, y) = (total(self.stack[base + b]), total(self.stack[base + c]));
                    self.stack[base + a] = x.max(y);
                    pc += 1;
                }
                Op::Pow => {
                    let (x, y) = (total(self.stack[base + b]), total(self.stack[base + c]));
                    self.stack[base + a] = total(math::pow(x, y));
                    pc += 1;
                }
                Op::Atan2 => {
                    let (y, x) = (total(self.stack[base + b]), total(self.stack[base + c]));
                    self.stack[base + a] = total(math::atan2(y, x));
                    pc += 1;
                }
                Op::Math => {
                    let x = total(self.stack[base + b]);
                    self.stack[base + a] = eval_math(c as u8, x);
                    pc += 1;
                }
                Op::Eq => {
                    self.stack[base + a] = f64::from(u8::from(self.stack[base + b] == self.stack[base + c]));
                    pc += 1;
                }
                Op::Ne => {
                    self.stack[base + a] = f64::from(u8::from(self.stack[base + b] != self.stack[base + c]));
                    pc += 1;
                }
                Op::Lt => {
                    self.stack[base + a] = f64::from(u8::from(self.stack[base + b] < self.stack[base + c]));
                    pc += 1;
                }
                Op::Le => {
                    self.stack[base + a] = f64::from(u8::from(self.stack[base + b] <= self.stack[base + c]));
                    pc += 1;
                }
                Op::Not => {
                    self.stack[base + a] = f64::from(u8::from(self.stack[base + b] == 0.0));
                    pc += 1;
                }
                Op::And => {
                    let ok = self.stack[base + b] != 0.0 && self.stack[base + c] != 0.0;
                    self.stack[base + a] = f64::from(u8::from(ok));
                    pc += 1;
                }
                Op::Or => {
                    let ok = self.stack[base + b] != 0.0 || self.stack[base + c] != 0.0;
                    self.stack[base + a] = f64::from(u8::from(ok));
                    pc += 1;
                }
                Op::Jmp | Op::JmpBack => pc = fn_start + u32::from(bx),
                Op::Jt => {
                    pc = if self.stack[base + a] != 0.0 { fn_start + u32::from(bx) } else { pc + 1 };
                }
                Op::Jf => {
                    pc = if self.stack[base + a] == 0.0 { fn_start + u32::from(bx) } else { pc + 1 };
                }
                Op::Loop => {
                    let next = total(self.stack[base + a] - 1.0);
                    self.stack[base + a] = next;
                    pc = if next >= 1.0 { fn_start + u32::from(bx) } else { pc + 1 };
                }
                Op::Call => {
                    let caller_regs = usize::from(self.module.funcs[usize::from(cur_fn)].regs);
                    let callee = self.module.funcs[b];
                    let callee_base = base + caller_regs;
                    let p_len = usize::from(callee.params);
                    let c_regs = usize::from(callee.regs);
                    self.stack.copy_within(base + a..base + a + p_len, callee_base);
                    self.stack[callee_base + p_len..callee_base + c_regs].fill(0.0);
                    self.frames.push(CallFrame {
                        ret_pc: pc + 1,
                        caller_base: base,
                        caller_fn: cur_fn,
                        dst_reg: a as u8,
                    });
                    base = callee_base;
                    cur_fn = b as u16;
                    fn_start = callee.start;
                    pc = callee.start;
                }
                Op::Ret => {
                    if let Some(frame) = self.frames.pop() {
                        if b > 0 {
                            let dst = frame.caller_base + usize::from(frame.dst_reg);
                            self.stack.copy_within(base + a..base + a + b, dst);
                        }
                        base = frame.caller_base;
                        cur_fn = frame.caller_fn;
                        fn_start = self.module.funcs[usize::from(cur_fn)].start;
                        pc = frame.ret_pc;
                    } else {
                        return Ok(budget - fuel_left);
                    }
                }
                // G-07 / G-13: the per-particle fuel is charged before
                // the pool is drawn, filled or stepped.
                Op::DrawPool | Op::PoolEmit | Op::PoolStep => {
                    let pool = Pool::new(self.module.code[pc as usize + 1], &self.state);
                    let at = base + a;
                    let (count, each) = match op {
                        Op::DrawPool => (pool.live, bound_cost::DRAW_PARTICLE),
                        Op::PoolEmit => (pool.room_for(self.stack[at]), bound_cost::EMIT_PARTICLE),
                        _ => (pool.live, bound_cost::STEP_PARTICLE),
                    };
                    let fuel = each as u32 * count as u32;
                    if fuel_left < fuel {
                        return Err(VmTrap::OutOfFuel);
                    }
                    fuel_left -= fuel;
                    match op {
                        Op::DrawPool => {
                            debug_assert!(in_view);
                            let args = &self.stack[at..at + PARTICLE_ARGS as usize];
                            self.mdl_builder.emit_particles(args, &self.state[pool.cells(0..pool.live)]);
                        }
                        Op::PoolEmit => self.pool_emit(pool, at, count),
                        _ => self.pool_step(pool, at),
                    }
                    pc += 2;
                }
                _ => self.exec_mem_host_draw(op, pc, base, a, b, c, bx, in_view)?,
            }
            if matches!(
                op,
                Op::GetG | Op::SetG | Op::GetSv | Op::SetSv | Op::Draw | Op::Timer
            ) {
                pc += 1;
            } else if matches!(
                op,
                Op::GetGx | Op::SetGx | Op::GetSvx | Op::SetSvx | Op::GetRx | Op::SetRx | Op::Host
            ) {
                pc += 2;
            }
        }
    }
}

impl Vm {
    #[allow(clippy::too_many_arguments)]
    fn exec_mem_host_draw(
        &mut self,
        op: Op,
        pc: u32,
        base: usize,
        a: usize,
        b: usize,
        c: usize,
        bx: u16,
        in_view: bool,
    ) -> Result<(), VmTrap> {
        match op {
            Op::GetG => self.stack[base + a] = self.state[usize::from(bx)],
            Op::SetG => self.state[usize::from(bx)] = total(self.stack[base + a]),
            Op::GetGx => {
                let ext = self.module.code[pc as usize + 1];
                let (s_base, s_len) = ((ext & 0xFFFF) as usize, (ext >> 16) as usize);
                let idx_v = self.stack[base + b];
                self.stack[base + a] =
                    checked_idx(idx_v, s_len).map_or(0.0, |i| self.state[s_base + i]);
            }
            Op::SetGx => {
                let ext = self.module.code[pc as usize + 1];
                let (s_base, s_len) = ((ext & 0xFFFF) as usize, (ext >> 16) as usize);
                let val = total(self.stack[base + a]);
                let idx_v = self.stack[base + b];
                if let Some(i) = checked_idx(idx_v, s_len) {
                    self.state[s_base + i] = val;
                }
            }
            Op::GetSv => self.stack[base + a] = self.save[usize::from(bx)],
            Op::SetSv => {
                self.save[usize::from(bx)] = total(self.stack[base + a]);
                self.staged_save_dirty = true;
            }
            Op::GetSvx => {
                let ext = self.module.code[pc as usize + 1];
                let (s_base, s_len) = ((ext & 0xFFFF) as usize, (ext >> 16) as usize);
                let idx_v = self.stack[base + b];
                self.stack[base + a] =
                    checked_idx(idx_v, s_len).map_or(0.0, |i| self.save[s_base + i]);
            }
            Op::SetSvx => {
                let ext = self.module.code[pc as usize + 1];
                let (s_base, s_len) = ((ext & 0xFFFF) as usize, (ext >> 16) as usize);
                let val = total(self.stack[base + a]);
                let idx_v = self.stack[base + b];
                if let Some(i) = checked_idx(idx_v, s_len) {
                    self.save[s_base + i] = val;
                    self.staged_save_dirty = true;
                }
            }
            Op::GetRx => {
                let ext = self.module.code[pc as usize + 1];
                let (r_base, r_len) = ((ext & 0xFFFF) as usize, (ext >> 16) as usize);
                let idx_v = self.stack[base + b];
                self.stack[base + a] =
                    checked_idx(idx_v, r_len).map_or(0.0, |i| self.stack[base + r_base + i]);
            }
            Op::SetRx => {
                let ext = self.module.code[pc as usize + 1];
                let (r_base, r_len) = ((ext & 0xFFFF) as usize, (ext >> 16) as usize);
                let val = total(self.stack[base + a]);
                let idx_v = self.stack[base + b];
                if let Some(i) = checked_idx(idx_v, r_len) {
                    self.stack[base + r_base + i] = val;
                }
            }
            Op::Host => {
                let ext = self.module.code[pc as usize + 1];
                let rets = (ext >> 16) as usize;
                let call = self.host_at[pc as usize].expect("verified host call");
                self.exec_host(pc, call, base + a, rets)?;
            }
            Op::Draw => {
                debug_assert!(in_view);
                let arity = draw_total_arity(b as u8, c as u8).expect("verified draw") as usize;
                let regs = &self.stack[base + a..base + a + arity];
                if b as u8 == crate::drawlist::OP_IMAGE {
                    self.mdl_builder.emit_draw_image(regs, &self.env.images);
                } else {
                    let consts = &self.module.consts;
                    let env = &self.env;
                    self.mdl_builder
                        .emit_draw(b as u8, c as u8, regs, |h| resolve_str(consts, env, h))
                        .map_err(|()| VmTrap::BadStringHandle { pc })?;
                }
            }
            Op::Timer => self.exec_timer(pc, b as u8, c, base + a)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    fn exec_host(
        &mut self,
        pc: u32,
        call: HostAbiEntry,
        reg_at: usize,
        rets: usize,
    ) -> Result<(), VmTrap> {
        match call.target {
            HostTarget::Kit { index: idx, .. } => {
                let out = if idx < 14 {
                    self.env.kit_colors[idx]
                } else {
                    let v = match idx {
                        14 => total(self.env.kit_radius),
                        15 => total(self.env.kit_stroke),
                        16 => -100.0,
                        17 => -101.0,
                        18 => f64::from(self.env.kit_font.min(4)),
                        19 => f64::from(u8::from(self.env.scheme != 0)),
                        _ => unreachable!("KIT_TOKENS index out of range: {idx}"),
                    };
                    [v, 0.0, 0.0, 0.0]
                };
                self.stack[reg_at..reg_at + rets].copy_from_slice(&out[..rets]);
            }
            HostTarget::Phrase { index: idx, .. } => {
                self.stack[reg_at..reg_at + rets].fill(0.0);
                self.stack[reg_at] = -f64::from((idx as i32) + 1);
            }
            HostTarget::Snap(s) => match (s.ns, s.name) {
                (Ns::Motion, "available") => {
                    self.stack[reg_at] = f64::from(u8::from(self.env.motion_on));
                }
                (Ns::Motion, "gravity") => {
                    let g = self.motion_gravity_f64();
                    self.stack[reg_at] = g[0];
                    self.stack[reg_at + 1] = g[1];
                    self.stack[reg_at + 2] = g[2];
                }
                (Ns::Motion, "tilt") => {
                    let g = self.motion_gravity_f64();
                    self.stack[reg_at] = g[0];
                    self.stack[reg_at + 1] = g[1];
                }
                _ => {
                    self.stack[reg_at] = self.eval_snapshot(s.ns, s.name, s.ty);
                }
            },
            HostTarget::Fn(h) => self.eval_host_fn(pc, h.ns, h.name, reg_at)?,
        }
        Ok(())
    }

    fn eval_snapshot(&self, ns: Ns, name: &str, ty: SnapTy) -> f64 {
        if let SnapTy::Const(hc) = ty {
            return match hc {
                HostConst::PadCount => f64::from(self.env.pad_layout.count()),
                HostConst::PadRows => f64::from(self.env.pad_layout.rows()),
                HostConst::SessionSteps => f64::from(self.env.session_steps),
            };
        }
        let dt = self.dt();
        match (ns, name) {
            (Ns::Time, "tick") => self.tick_count as f64,
            (Ns::Time, "dt") => dt,
            (Ns::Time, "t") => total((self.tick_count as f64) * dt),
            (Ns::Time, "rate") => self.env.rate,
            (Ns::Device, "scheme") => f64::from(self.env.scheme),
            (Ns::Device, "reduceMotion") => f64::from(u8::from(self.env.reduce_motion)),
            (Ns::Device, "lowPower") => f64::from(u8::from(self.env.low_power)),
            (Ns::Device, "locale") => f64::from(self.env.locale),
            (Ns::Box, "w") => self.env.box_w,
            (Ns::Box, "h") => self.env.box_h,
            (Ns::Clock, "hour") => f64::from(self.env.clock_hour),
            (Ns::Clock, "minute") => f64::from(self.env.clock_minute),
            (Ns::Clock, "dayFrac") => {
                let mins = f64::from(self.env.clock_hour) * 60.0
                    + f64::from(self.env.clock_minute);
                mins / 1440.0
            }
            (Ns::Date, "year") => f64::from(self.env.date_year),
            (Ns::Date, "month") => f64::from(self.env.date_month),
            (Ns::Date, "day") => f64::from(self.env.date_day),
            (Ns::Date, "weekday") => f64::from(self.env.date_weekday),
            (Ns::Date, "dayOfYear") => f64::from(self.env.date_day_of_year),
            (Ns::Battery, "level") => self.env.battery_level,
            (Ns::Battery, "charging") => f64::from(u8::from(self.env.battery_charging)),
            (Ns::Session, "state") => f64::from(self.env.session_state),
            (Ns::Session, "step") => f64::from(self.env.session_step),
            (Ns::Session, "kind") => f64::from(self.env.session_kind),
            (Ns::Session, "startedAt") => total(self.env.session_started_at),
            (Ns::Session, "endsAt") => total(self.env.session_ends_at),
            (Ns::Session, "minutes") => f64::from(self.env.session_minutes),
            (Ns::Pad, "anyDown") => {
                let count = usize::from(self.env.pad_layout.count());
                f64::from(u8::from(self.pads[..count].iter().any(|p| p.down)))
            }
            (Ns::Touch, "count") => {
                f64::from(self.touches.iter().filter(|t| t.down).count() as u8)
            }
            (Ns::Touch, "hasForce") => f64::from(u8::from(self.env.touch_has_force)),
            (Ns::Touch, "pinch") => self.env.touch_gestures.pinch,
            (Ns::Touch, "rotate") => self.env.touch_gestures.rotate,
            (Ns::Touch, "swipe") => f64::from(self.env.touch_gestures.swipe as u8),
            _ => 0.0,
        }
    }

    fn eval_host_fn(&mut self, pc: u32, ns: Ns, name: &str, r: usize) -> Result<(), VmTrap> {
        match (ns, name) {
            (Ns::Draw, "textWidth") => {
                let tpl = resolve_str(&self.module.consts, &self.env, self.stack[r])
                    .ok_or(VmTrap::BadStringHandle { pc })?;
                let args = [self.stack[r + 1], self.stack[r + 2], self.stack[r + 3], self.stack[r + 4]];
                let size = total(self.stack[r + 5]) as f32;
                let mut formatted = std::mem::take(&mut self.fmt_scratch);
                super::flicker::format_text_into(tpl, &args, &mut formatted);
                let width = total(f64::from(text_width(&formatted, size)));
                self.fmt_scratch = formatted;
                self.stack[r] = width;
            }
            (Ns::Draw, "textMetrics") => {
                let tpl = resolve_str(&self.module.consts, &self.env, self.stack[r])
                    .ok_or(VmTrap::BadStringHandle { pc })?;
                let args = [self.stack[r + 1], self.stack[r + 2], self.stack[r + 3], self.stack[r + 4]];
                let w = total(self.stack[r + 5]) as f32;
                let size = total(self.stack[r + 6]) as f32;
                let line_h = total(self.stack[r + 7]) as f32;
                let mut formatted = std::mem::take(&mut self.fmt_scratch);
                super::flicker::format_text_into(tpl, &args, &mut formatted);
                let m = crate::text::measure_text(
                    &formatted,
                    w,
                    size,
                    line_h,
                    self.view_limits.text_box_max_size,
                );
                self.fmt_scratch = formatted;
                self.stack[r] = total(f64::from(m.max_line_width));
                self.stack[r + 1] = total(f64::from(m.line_count));
                self.stack[r + 2] = total(f64::from(m.total_height));
            }
            (Ns::Rand, "next") => self.stack[r] = self.rng.next_f64(),
            (Ns::Rand, "range") => {
                let (lo, hi) = (total(self.stack[r]), total(self.stack[r + 1]));
                self.stack[r] = total(lo + (hi - lo) * self.rng.next_f64());
            }
            (Ns::Rand, "int") => {
                let a = total(self.stack[r]).round() as i64;
                let b = total(self.stack[r + 1]).round() as i64;
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                let span = (hi as i128 - lo as i128 + 1) as u128;
                let u = u128::from(self.rng.next_u32());
                let pick = if span <= u128::from(u32::MAX) {
                    ((u * span) >> 32) as i128
                } else {
                    ((span as f64) * (u as f64 / 4_294_967_296.0)).floor() as i128
                };
                self.stack[r] = total((lo as i128 + pick) as f64);
            }
            (Ns::Rand, "chance") => {
                let p = total(self.stack[r]);
                let u = self.rng.next_f64();
                self.stack[r] = f64::from(u8::from(u < p));
            }
            (Ns::Time, "every") => {
                let s = total(self.stack[r]);
                let hit = if s <= 0.0 || self.tick_count == 0 {
                    false
                } else {
                    let dt = self.dt();
                    let cur = (self.tick_count as f64) * dt;
                    let prev = ((self.tick_count - 1) as f64) * dt;
                    (cur / s).floor() > (prev / s).floor()
                };
                self.stack[r] = f64::from(u8::from(hit));
            }
            (Ns::Clock, "at") => {
                let h = total(self.stack[r]).round().clamp(0.0, 23.0);
                let m = total(self.stack[r + 1]).round().clamp(0.0, 59.0);
                self.stack[r] = h * 3600.0 + m * 60.0;
            }
            (Ns::Pad, "cols") => {
                let row = total(self.stack[r]).floor() as i32;
                self.stack[r] = f64::from(self.env.pad_layout.cols(row));
            }
            (Ns::Pad, "rect") => {
                let i = total(self.stack[r]).floor() as i32;
                let rect = self.env.pad_layout.rect(i);
                self.stack[r..r + 4].copy_from_slice(&rect);
            }
            (Ns::Pad, "center") => {
                let i = total(self.stack[r]).floor() as i32;
                let [x, y, w, h] = self.env.pad_layout.rect(i);
                self.stack[r] = if w > 0.0 { x + 0.5 * w } else { 0.0 };
                self.stack[r + 1] = if h > 0.0 { y + 0.5 * h } else { 0.0 };
            }
            (Ns::Pad, "row") => {
                let i = total(self.stack[r]).floor() as i32;
                self.stack[r] = self.env.pad_layout.row_col(i).map_or(0.0, |(rw, _)| f64::from(rw));
            }
            (Ns::Pad, "col") => {
                let i = total(self.stack[r]).floor() as i32;
                self.stack[r] = self.env.pad_layout.row_col(i).map_or(0.0, |(_, cl)| f64::from(cl));
            }
            (Ns::Pad, "index") => {
                let row = total(self.stack[r]).floor() as i32;
                let col = total(self.stack[r + 1]).floor() as i32;
                self.stack[r] = f64::from(self.env.pad_layout.index(row, col));
            }
            (Ns::Pad, "at") => {
                let (x, y) = (total(self.stack[r]), total(self.stack[r + 1]));
                self.stack[r] = f64::from(self.env.pad_layout.at(x, y));
            }
            (Ns::Pad, "down") => {
                let i = total(self.stack[r]).floor();
                let count = usize::from(self.env.pad_layout.count());
                let down = i >= 0.0 && (i as usize) < count && self.pads[i as usize].down;
                self.stack[r] = f64::from(u8::from(down));
            }
            (Ns::Pad, "held") => {
                let i = total(self.stack[r]).floor();
                let count = usize::from(self.env.pad_layout.count());
                let held = if i >= 0.0 && (i as usize) < count && self.pads[i as usize].down {
                    f64::from(self.pads[i as usize].held_ticks) * self.dt()
                } else {
                    0.0
                };
                self.stack[r] = held;
            }
            (Ns::Touch, "force") => {
                let id = total(self.stack[r]).floor();
                self.stack[r] = if (0.0..MAX_TOUCHES as f64).contains(&id) && self.touches[id as usize].down {
                    if self.env.touch_has_force {
                        f64::from(self.env.touch_force_q[id as usize]) / f64::from(FORCE_STEPS)
                    } else {
                        1.0
                    }
                } else {
                    0.0
                };
            }
            (Ns::Touch, "delta") => {
                let id = total(self.stack[r]).floor();
                if (0.0..MAX_TOUCHES as f64).contains(&id) && self.touches[id as usize].down {
                    let d = self.env.touch_gestures.delta[id as usize];
                    self.stack[r] = d[0];
                    self.stack[r + 1] = d[1];
                } else {
                    self.stack[r] = 0.0;
                    self.stack[r + 1] = 0.0;
                }
            }
            (Ns::Touch, "down") => {
                let id = total(self.stack[r]).floor();
                let down = (0.0..MAX_TOUCHES as f64).contains(&id) && self.touches[id as usize].down;
                self.stack[r] = f64::from(u8::from(down));
            }
            (Ns::Touch, "pos") => {
                let id = total(self.stack[r]).floor();
                if (0.0..MAX_TOUCHES as f64).contains(&id) && self.touches[id as usize].down {
                    let t = self.touches[id as usize];
                    self.stack[r] = t.x;
                    self.stack[r + 1] = t.y;
                } else {
                    self.stack[r] = 0.0;
                    self.stack[r + 1] = 0.0;
                }
            }
            (Ns::Sfx, "play") => {
                let sound = total(self.stack[r]).round().clamp(0.0, 4.0) as u8;
                let gain = (total(self.stack[r + 1]).clamp(0.0, 1.0) * 15.0).round() as u8;
                self.queue_sfx(encode_sfx_play(sound, gain), SfxBucket::Play);
            }
            (Ns::Sfx, "note") => {
                let degree = total(self.stack[r]).round() as i32;
                let scale = total(self.stack[r + 1]).round().clamp(0.0, 2.0) as u8;
                let voice = total(self.stack[r + 2]).round().clamp(0.0, 8.0) as u8;
                let octave = total(self.stack[r + 3]).round().clamp(-2.0, 2.0) as i32;
                let gain = (total(self.stack[r + 4]).clamp(0.0, 1.0) * 15.0).round() as u8;
                let n_steps = if scale == 2 { 7 } else { 5 };
                let note_num = (degree.saturating_add(n_steps * octave).saturating_add(10)).clamp(0, 31) as u8;
                self.queue_sfx(encode_sfx_note(voice, scale, note_num, gain), SfxBucket::Note);
            }
            (Ns::Sfx, "synth") => {
                // Verifier rule 8 pins this register to a `Synth` entry of `fx_table` (< 64).
                let fx_idx = total(self.stack[r]) as u8;
                let pitch = total(self.stack[r + 1]).round().clamp(-24.0, 24.0) as i8;
                let gain = (total(self.stack[r + 2]).clamp(0.0, 1.0) * 15.0).round() as u8;
                self.queue_sfx(encode_sfx_synth(fx_idx, pitch, gain, 0), SfxBucket::Synth);
            }
            (Ns::Sfx, "synthSeed") => {
                // Registers: fx_index, seed, pitch, gain. Verifier rule 8 pins `fx_index`.
                let fx_idx = total(self.stack[r]) as u8;
                let seed = total(self.stack[r + 1]).round().clamp(0.0, f64::from(FX_MAX_SEED)) as u8;
                let pitch = total(self.stack[r + 2]).round().clamp(-24.0, 24.0) as i8;
                let gain = (total(self.stack[r + 3]).clamp(0.0, 1.0) * 15.0).round() as u8;
                // A patch with no noise source ignores the seed; its sound and cache entry are one.
                let seed = match self.module.ext.fx_table.get(usize::from(fx_idx)) {
                    Some(FxEntry::Synth(p)) if p.has_noise_source() => seed,
                    _ => 0,
                };
                self.queue_sfx(encode_sfx_synth(fx_idx, pitch, gain, seed), SfxBucket::Synth);
            }
            (Ns::Haptic, "tap") => {
                if !self.env.low_power {
                    let raw = total(self.stack[r]).round().clamp(0.0, 2.0) as u8;
                    let strength = if self.env.reduce_motion { 0 } else { raw };
                    self.queue_haptic(strength);
                }
            }
            (Ns::Haptic, "level") => {
                self.staged_level = Some(encode_haptic_level(self.stack[r], self.stack[r + 1]));
            }
            (Ns::Haptic, "pattern") => {
                if !self.env.low_power {
                    let fx_index = total(self.stack[r]).round().clamp(0.0, 63.0) as u8;
                    self.queue_haptic_pattern(fx_index);
                }
            }
            (Ns::Asset, "width") => {
                let s = total(self.stack[r]).round();
                let slot = if (0.0..4.0).contains(&s) { s as u16 } else { u16::MAX };
                self.stack[r] = f64::from(self.env.images.width_px(slot));
            }
            (Ns::Asset, "height") => {
                let s = total(self.stack[r]).round();
                let slot = if (0.0..4.0).contains(&s) { s as u16 } else { u16::MAX };
                self.stack[r] = f64::from(self.env.images.height_px(slot));
            }
            (Ns::Asset, "image") => {
                let id = resolve_str(&self.module.consts, &self.env, self.stack[r])
                    .ok_or(VmTrap::BadStringHandle { pc })?;
                self.stack[r] = self.env.images.find_slot(id).map_or(-1.0, f64::from);
            }
            _ => {}
        }
        Ok(())
    }

    fn sync_rate_bucket(&mut self) {
        let rate = self.env.rate.max(1.0).round() as u64;
        let bucket = self.tick_count / rate.max(1);
        if bucket != self.rate_sec_bucket {
            self.rate_sec_bucket = bucket;
            self.rate_play_used = 0;
            self.rate_note_used = 0;
            self.rate_synth_used = 0;
            self.rate_haptic_used = 0;
            self.rate_haptic_pattern_used = 0;
            self.rate_level_changes = 0;
        }
    }

    fn queue_sfx(&mut self, code: u32, kind: SfxBucket) {
        self.sync_rate_bucket();
        if usize::from(self.staged_sfx_len) >= MAX_SFX_PER_STEP {
            return;
        }
        match kind {
            SfxBucket::Play => {
                if self.rate_play_used >= 8 {
                    return;
                }
                self.rate_play_used += 1;
            }
            SfxBucket::Note => {
                if self.rate_note_used >= 16 {
                    return;
                }
                self.rate_note_used += 1;
            }
            SfxBucket::Synth => {
                if self.rate_synth_used >= crate::limits::SYNTH_RATE_PER_SEC {
                    return;
                }
                self.rate_synth_used += 1;
            }
        }
        self.staged_sfx[usize::from(self.staged_sfx_len)] = code;
        self.staged_sfx_len += 1;
    }

    /// Decides what the host hears of `haptic.level` after a step (CANVAS-LIMITS G-8). The level
    /// lives while the program keeps calling it (a call counts for `ceil(rate * 0.2)` ticks); then
    /// it ends with one stop byte. While it is non-zero the byte is re-sent every
    /// `ceil(rate * 0.1)` ticks, and at most 8 value changes a second are let through; refreshes
    /// and the stop byte are not counted. Level bytes exist only for hosts that set the feature bit.
    fn finish_haptic_level(&mut self, kind: EntryKind, out: &mut StepResult) {
        const STOP: u8 = 0x40;
        if self.host_features & HOST_FEATURE_HAPTIC_LEVEL == 0 {
            self.level_want = None;
            return;
        }
        self.sync_rate_bucket();
        let ticks = |secs: f64| (secs * self.env.rate).ceil().max(1.0) as u64;
        let (expire, refresh) = (ticks(0.2), ticks(f64::from(limits::HAPTIC_LEVEL_REFRESH_MS as u32) / 1000.0));
        let want = match self.level_want {
            Some((code, at)) if self.tick_count.saturating_sub(at) < expire => code,
            _ => STOP,
        };
        let silenced = self.env.low_power || self.env.reduce_motion || kind == EntryKind::Pause;
        let target = if silenced || want & 0x0F == 0 { STOP } else { want };
        let byte = match (self.level_sent, target) {
            (None, STOP) => return,
            (Some(_), STOP) => STOP,
            (None, t) => {
                if self.rate_level_changes >= limits::HAPTIC_LEVEL_CHANGES_PER_SEC {
                    return;
                }
                t
            }
            (Some((sent, at)), t) if sent != t => {
                if self.rate_level_changes < limits::HAPTIC_LEVEL_CHANGES_PER_SEC {
                    t
                } else if self.tick_count.saturating_sub(at) >= refresh {
                    sent
                } else {
                    return;
                }
            }
            (Some((sent, at)), _) => {
                if self.tick_count.saturating_sub(at) < refresh {
                    return;
                }
                sent
            }
        };
        if usize::from(out.haptic_len) >= MAX_HAPTIC_PER_STEP {
            return;
        }
        if byte != STOP && self.level_sent.map(|(s, _)| s) != Some(byte) {
            self.rate_level_changes += 1;
        }
        out.haptic[usize::from(out.haptic_len)] = byte;
        out.haptic_len += 1;
        self.level_sent = (byte != STOP).then_some((byte, self.tick_count));
    }

    fn queue_haptic(&mut self, strength: u8) {
        self.sync_rate_bucket();
        if usize::from(self.staged_haptic_len) >= MAX_HAPTIC_PER_STEP || self.rate_haptic_used >= crate::limits::HAPTIC_TAP_RATE_PER_SEC {
            return;
        }
        self.rate_haptic_used += 1;
        self.staged_haptic[usize::from(self.staged_haptic_len)] = strength;
        self.staged_haptic_len += 1;
    }

    fn queue_haptic_pattern(&mut self, fx_index: u8) {
        self.sync_rate_bucket();
        // Verifier rule 8 proved `fx_index` names a haptic record.
        let Some(FxEntry::Haptic(pat)) = self.module.ext.fx_table.get(usize::from(fx_index)) else {
            unreachable!("verified HOST haptic.pattern with fx_index {fx_index} not naming a haptic record");
        };
        if self.rate_haptic_pattern_used >= crate::limits::HAPTIC_PATTERN_RATE_PER_SEC {
            return;
        }
        let len = usize::from(self.staged_haptic_len);
        if self.env.reduce_motion {
            if len >= MAX_HAPTIC_PER_STEP {
                return;
            }
            self.rate_haptic_pattern_used += 1;
            self.staged_active_haptic = Some(None);
            self.staged_haptic[len] = 0;
            self.staged_haptic_len += 1;
            return;
        }
        let existing_pos = self.staged_haptic[..len].iter().position(|&b| b & 0x80 != 0);
        if existing_pos.is_none() && len >= MAX_HAPTIC_PER_STEP {
            return;
        }
        self.rate_haptic_pattern_used += 1;
        let code = 0x80 | (fx_index & 0x3F);
        let dur_ticks = (f64::from(pat.duration_secs()) * self.env.rate).ceil().max(1.0) as u64;
        self.staged_active_haptic = Some(Some((fx_index, self.tick_count.saturating_add(dur_ticks))));
        if let Some(pos) = existing_pos {
            // New pattern replaces the earlier staged pattern; preserve chronological order.
            self.staged_haptic.copy_within(pos + 1..len, pos);
            self.staged_haptic[len - 1] = code;
        } else {
            self.staged_haptic[len] = code;
            self.staged_haptic_len += 1;
        }
    }
}

fn eval_math(fn_idx: u8, x: f64) -> f64 {
    match fn_idx {
        0 => total(x.abs()),
        1 => total(x.floor()),
        2 => total(x.ceil()),
        3 => total(x.round()),
        4 => if x <= 0.0 { 0.0 } else { total(x.sqrt()) },
        5 => total(math::sin(x)),
        6 => total(math::cos(x)),
        7 => total(math::tan(x)),
        8 => total(math::exp(x)),
        9 => total(math::log(x)),
        10 => if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 },
        11 => total(x - x.floor()),
        12 => total(math::asin(x)),
        13 => total(math::acos(x)),
        14 => total(math::atan(x)),
        _ => 0.0,
    }
}

fn checked_idx(val: f64, len: usize) -> Option<usize> {
    if !val.is_finite() || val < 0.0 {
        return None;
    }
    let k = val.trunc();
    if k >= len as f64 {
        None
    } else {
        Some(k as usize)
    }
}

impl Vm {
    /// `TIMER` (§6.7). `seconds` is clamped to `[dt, 3600]` and becomes
    /// `max(1, round(seconds * rate))` ticks; arming a slot again resets it.
    fn exec_timer(&mut self, pc: u32, op: u8, slot: usize, r: usize) -> Result<(), VmTrap> {
        let rate = self.env.rate.max(1.0);
        match TimerOp::from_byte(op).expect("verified timer op") {
            op @ (TimerOp::After | TimerOp::Every) => {
                let tag = self.stack[r + 1];
                resolve_str(&self.module.consts, &self.env, tag).ok_or(VmTrap::BadStringHandle { pc })?;
                let secs = total(self.stack[r]).clamp(1.0 / rate, 3600.0);
                let ticks = (secs * rate).round().max(1.0) as u64;
                self.timers[slot] = TimerSlot {
                    due: self.tick_count + ticks,
                    period: if op == TimerOp::Every { ticks } else { 0 },
                    count: 0,
                    tag,
                };
            }
            TimerOp::Cancel => self.timers[slot] = TimerSlot::default(),
            TimerOp::Clear => self.timers = [TimerSlot::default(); TIMER_SLOTS as usize],
            TimerOp::Active => self.stack[r] = f64::from(u8::from(self.timers[slot].due != 0)),
            TimerOp::Remaining => {
                let t = self.timers[slot];
                self.stack[r] = if t.due == 0 { 0.0 } else { (t.due - self.tick_count) as f64 / rate };
            }
        }
        Ok(())
    }
}

fn resolve_str<'a>(consts: &'a [Const], env: &'a VmEnv, handle: f64) -> Option<&'a str> {
    if !handle.is_finite() || handle.trunc() != handle {
        return None;
    }
    if handle >= 0.0 && handle < consts.len() as f64 {
        return match &consts[handle as usize] {
            Const::Str(s) => Some(s.as_str()),
            Const::Num(_) => None,
        };
    }
    if (-20.0..=-1.0).contains(&handle) {
        let idx = (-handle as usize) - 1;
        return PHRASES.get(idx).map(|_| phrase_text(idx, env.locale));
    }
    if handle == -100.0 {
        return Some(env.kit_material.as_str());
    }
    if handle == -101.0 {
        return Some(env.kit_motif.as_str());
    }
    None
}

/// A particle pool in `state` (G-13): the length cell, then `cap` particles.
#[derive(Clone, Copy)]
struct Pool {
    list: usize,
    cap: usize,
    live: usize,
}

impl Pool {
    /// `ext` is a verified pool operand. The length cell is ordinary state, so
    /// hostile bytecode may have written anything there.
    fn new(ext: u32, state: &[f64]) -> Self {
        let (list, cap) = ((ext & 0xFFFF) as usize, (ext >> 16) as usize);
        Pool { list, cap, live: state[list].clamp(0.0, cap as f64) as usize }
    }

    /// The state cells of particles `range`.
    fn cells(self, range: std::ops::Range<usize>) -> std::ops::Range<usize> {
        self.list + 1 + PARTICLE_CELLS * range.start..self.list + 1 + PARTICLE_CELLS * range.end
    }

    /// How many particles an `emit` of `n` adds: `n` clamped to 0–64 and
    /// truncated, but never past the capacity.
    fn room_for(self, n: f64) -> usize {
        (n.clamp(0.0, f64::from(limits::PARTICLE_EMIT_MAX)) as usize).min(self.cap - self.live)
    }
}

impl Vm {
    /// `PEMIT` (CANVAS.md §8.12): each new particle takes speed, angle, life
    /// and size from the `rand` stream, in that order, as `lo + (hi - lo) * u`.
    fn pool_emit(&mut self, pool: Pool, at: usize, count: usize) {
        let mut args = [0.0; EMIT_ARGS as usize];
        args.copy_from_slice(&self.stack[at..at + EMIT_ARGS as usize]);
        let [_, x, y, ranges @ ..] = args;
        for i in pool.live..pool.live + count {
            let [speed, angle, life, size] = std::array::from_fn(|k| {
                let (lo, hi) = (ranges[2 * k], ranges[2 * k + 1]);
                total(lo + (hi - lo) * self.rng.next_f64())
            });
            let vx = total(speed * total(math::cos(angle)));
            let vy = total(speed * total(math::sin(angle)));
            self.state[pool.cells(i..i + 1)].copy_from_slice(&[total(x), total(y), vx, vy, 0.0, life, size]);
        }
        self.state[pool.list] = (pool.live + count) as f64;
    }

    /// `PSTEP` (CANVAS.md §8.12, normative): semi-implicit Euler over
    /// `time.dt`; particles with `age >= life` are removed and the survivors
    /// stay in order. The operation order is part of the bit-exact contract.
    fn pool_step(&mut self, pool: Pool, at: usize) {
        let (gx, gy, drag) = (self.stack[at], self.stack[at + 1], self.stack[at + 2]);
        let dt = self.dt();
        let keep = total(1.0 - total(drag.clamp(0.0, 1.0) * dt));
        let mut kept = 0;
        for i in 0..pool.live {
            let mut cells = [0.0; PARTICLE_CELLS];
            cells.copy_from_slice(&self.state[pool.cells(i..i + 1)]);
            let [x, y, vx, vy, age, life, size] = cells;
            let vx = total(total(vx + total(gx * dt)) * keep);
            let vy = total(total(vy + total(gy * dt)) * keep);
            let age = total(age + dt);
            if age >= life {
                continue;
            }
            let (x, y) = (total(x + total(vx * dt)), total(y + total(vy * dt)));
            self.state[pool.cells(kept..kept + 1)].copy_from_slice(&[x, y, vx, vy, age, life, size]);
            kept += 1;
        }
        self.state[pool.list] = kept as f64;
    }
}

/// Each program sprite's mean colour under `kit_colors` (`Mdl1Builder`'s flash raster).
fn sprite_means(sprites: &[super::ext::SpriteDef], kit_colors: &[[f64; 4]; 14]) -> [u32; crate::limits::SPRITES_WIDE] {
    let mut out = [0u32; crate::limits::SPRITES_WIDE];
    for (m, sp) in out.iter_mut().zip(sprites) {
        *m = sp.mean_rgba(kit_colors);
    }
    out
}
