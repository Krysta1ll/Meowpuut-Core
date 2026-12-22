//! C and Android JNI ABI for the deterministic Mew `MBC1` register VM (`mpl_vm_*`).

use std::ffi::c_void;
#[cfg(feature = "script")]
use std::ffi::{c_char, CString};
use std::mem::size_of;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;

use meowpuut_script::host::{Cap, CapSet, HostId};
use meowpuut_script::mbc::format::{Module, MAGIC as MBC_MAGIC};
use meowpuut_script::mbc::fx::{synthesize_pcm_into_seeded, SynthFilter, SynthPatch, SynthWave, FX_MAX_SEED};
use meowpuut_script::mbc::FxEntry;
use meowpuut_script::mbc::gestures::{quantize_unit, SwipeDir, TouchGestures, TouchRouter, TouchUnit, FORCE_STEPS, MAX_EVENTS_PER_FRAME, MAX_TOUCHES};
use meowpuut_script::mbc::vm::{
    PadLayout, PadSlot, TouchSlot, Vm, VmError, VmEvent, VmTrap,
    MAX_HAPTIC_PER_STEP, MAX_SAVE_BLOB_BYTES, MAX_SFX_PER_STEP,
};
use meowpuut_script::mbc::{Policy, SaveError, MSB1_MAX_BYTES};
use meowpuut_script::shade::{Emitted, Target};

mod images;
pub use images::*;
mod mixer;
pub use mixer::*;
#[cfg(feature = "script")]
mod garment;
#[cfg(feature = "script")]
pub use garment::*;
mod outfit;
pub use outfit::*;

/// Operation succeeded.
pub const MPL_VM_OK: i32 = 0;
/// Handler or view trapped on `OutOfFuel` (state rolled back for handlers).
pub const MPL_VM_OUT_OF_FUEL: i32 = 1;
/// A required pointer argument was NULL.
pub const MPL_VM_E_NULL: i32 = -1;
/// An argument, struct size, host index, or event kind was invalid.
pub const MPL_VM_E_ARG: i32 = -2;
/// `MBC1` (or `MOF1`, for `mp_outfit_decode`) decoding or structural/capability verification failed.
pub const MPL_VM_E_VERIFY: i32 = -3;
/// Unknown `(cap, fn_id)` or `HOST` arity mismatch at creation time.
pub const MPL_VM_E_HOST_ABI: i32 = -4;
/// Invalid `MSV1` save blob (`magic`, version, length, slot count, or non-finite `f64`).
pub const MPL_VM_E_SAVE: i32 = -5;
/// Caller-provided output buffer is smaller than the required byte length.
pub const MPL_VM_E_BUFFER: i32 = -6;
/// Runtime trap other than `OutOfFuel` (e.g., invalid string handle).
pub const MPL_VM_E_TRAP: i32 = -7;
/// `@meow 8.0` source compilation is not linked in this build (`MBC1` bytes expected).
pub const MPL_VM_E_COMPILE_UNAVAILABLE: i32 = -8;
/// Caught an unexpected internal panic across the FFI boundary.
pub const MPL_VM_E_PANIC: i32 = -9;
/// `@meow 8.0` source failed to parse, type-check, bound-check or compile (see diagnostics JSON when available).
pub const MPL_VM_E_COMPILE: i32 = -10;
/// A `pet.pattern` does not bake: `E-BAKE-001..005` (`mpl_garment_bake`).
pub const MPL_VM_E_BAKE: i32 = -12;
/// The body packs do not fit the patterns: not `MGB1` of the version the
/// baker reads, or no pack for a cat (`mpl_garment_bake`).
pub const MPL_VM_E_BODIES: i32 = -13;
/// The caller cancelled the bake from its progress callback.
pub const MPL_VM_E_CANCELLED: i32 = -14;
/// An `MBC1` module is never larger; an output buffer of this size always fits.
pub const MPL_VM_MBC_MAX_BYTES: usize = meowpuut_script::mbc::format::MAX_BYTES;
/// An `MSB1` save blob is never larger (`72 + 256 * 8 + 32 = 2152 <= 2160`, `LANGUAGE.md` §16.5a).
pub const MPL_VM_MSB1_MAX_BYTES: usize = MSB1_MAX_BYTES;
/// [`MPLVmCart::needs`] bit: the cart declares `motion` (hosts show「使用傾斜」only then).
pub const MPL_CART_NEEDS_MOTION: u8 = 1;
/// [`MPLVmCart::needs`] bit: the module has a `save` block (hosts call `MSB1` only then).
pub const MPL_CART_HAS_SAVE: u8 = 2;

/// Opaque C handle wrapping [`Vm`] and a scratch save buffer.
pub struct MPLVm {
    inner: Vm,
    save_buf: Vec<u8>,
    cart: MPLVmCart,
    /// The lowered `draw.shade` targets ([`mpl_vm_shader`]); empty for a VM made from bare `MBC1`.
    shaders: Vec<Emitted>,
}

/// The `cart { }` values a host needs to drive the program (`CANVAS.md` §6.2, §6.3, §12).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MPLVmCart {
    /// Must equal `size_of::<MPLVmCart>()`.
    pub struct_size: u32,
    /// `cart.pads` layout: `0` none, `1` one, `2` two, `3` keys (`PadLayout` codes).
    pub pad_layout: u8,
    /// `cart.rate` in Hz.
    pub rate: u8,
    /// `1` when the pads draw an outline layer (`outline`, or the `keys` default), else `0`.
    pub pads_outline: u8,
    /// [`MPL_CART_NEEDS_MOTION`] | [`MPL_CART_HAS_SAVE`] (was `reserved`, always `0`).
    pub needs: u8,
}

impl MPLVmCart {
    /// A bare `MBC1` module carries no cart block; the spec defaults apply (`pads: one`, `rate: 30`).
    const MBC1_DEFAULT: Self =
        Self { struct_size: size_of::<Self>() as u32, pad_layout: 1, rate: 30, pads_outline: 0, needs: 0 };
}

/// Optional per-instance fuel and draw-list budget overrides (`0` = host default).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MPLVmLimits {
    /// Must equal `size_of::<MPLVmLimits>()`.
    pub struct_size: u32,
    /// `on start` fuel budget (`0` = default `100_000`).
    pub fuel_start: u32,
    /// `on tick` fuel budget (`0` = default `40_000`).
    pub fuel_tick: u32,
    /// Event handler fuel budget (`0` = default `8_000`).
    pub fuel_event: u32,
    /// `view` fuel budget (`0` = default `40_000`).
    pub fuel_view: u32,
    /// Maximum `MDL1` ops per view (`0` = host default).
    pub draw_ops: u32,
    /// Maximum area units per view (`0` = host default).
    pub area_units: u32,
    /// Maximum text glyphs per view (`0` = host default).
    pub glyphs: u32,
    /// Appended tail field: `MPL_VM_FEATURE_*` bits the host supports. A host that passes the
    /// older 32-byte struct has no features.
    pub features: u32,
}

/// [`MPLVmLimits::features`] bit 0: the host plays `haptic.level` bytes (bit 7 = 0, bit 6 = 1).
/// Without it the VM never puts such a byte in `MPLVmStepOut.haptic`.
pub const MPL_VM_FEATURE_HAPTIC_LEVEL: u32 = meowpuut_script::mbc::HOST_FEATURE_HAPTIC_LEVEL;

/// `MPLVmLimits` before `features` was appended.
const LIMITS_V0_SIZE: usize = 8 * size_of::<u32>();

/// Reads a host's `MPLVmLimits` of either size (`None` for NULL); `Err` for any other size.
///
/// # Safety
/// `limits` is NULL or readable for its own `struct_size` bytes.
#[allow(unsafe_code)]
unsafe fn read_limits(limits: *const MPLVmLimits) -> Result<Option<MPLVmLimits>, i32> {
    if limits.is_null() {
        return Ok(None);
    }
    // SAFETY: every size starts with the `u32` `struct_size`.
    let size = unsafe { limits.cast::<u32>().read_unaligned() } as usize;
    if size != LIMITS_V0_SIZE && size != size_of::<MPLVmLimits>() {
        return Err(MPL_VM_E_ARG);
    }
    let mut out = MPLVmLimits { struct_size: size_of::<MPLVmLimits>() as u32, fuel_start: 0, fuel_tick: 0, fuel_event: 0, fuel_view: 0, draw_ops: 0, area_units: 0, glyphs: 0, features: 0 };
    // SAFETY: the host's struct is readable for `size` bytes and `out` is at least that large.
    unsafe { ptr::copy_nonoverlapping(limits.cast::<u8>(), ptr::addr_of_mut!(out).cast::<u8>(), size) };
    out.struct_size = size_of::<MPLVmLimits>() as u32;
    Ok(Some(out))
}

/// Snapshot of one pad slot in [`MPLVmEnv`].
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct MPLVmPadState {
    /// Non-zero when the pad is currently held down.
    pub down: u8,
    /// Reserved padding; must be zero.
    pub reserved: [u8; 3],
    /// Number of ticks the pad has been held.
    pub held_ticks: u32,
}

/// Snapshot of one active touch pointer in [`MPLVmEnv`].
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct MPLVmTouchState {
    /// Non-zero when this touch slot (`0..5`) is active.
    pub down: u8,
    /// Reserved padding; must be zero.
    pub reserved: [u8; 7],
    /// Logical canvas X coordinate (quantized to 1 unit by the VM).
    pub x: f64,
    /// Logical canvas Y coordinate (quantized to 1 unit by the VM).
    pub y: f64,
}

/// Snapshot of quantised multi-touch gestures in [`MPLVmEnv`] (`CANVAS.md` §7.3, G-17).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MPLVmTouchGestures {
    /// Frame delta X of fingers `0..4` (quantized to 1 logical unit by the VM). Finger 4 is
    /// `MPLVmEnv::delta4`: this struct is 88 B and stays so.
    pub delta_x: [f64; 4],
    /// Frame delta Y of fingers `0..4` (quantized to 1 logical unit by the VM).
    pub delta_y: [f64; 4],
    /// Two-finger pinch scale (`0.25..=4.0`, quantized to `1/64`; `1.0` when `< 2` fingers).
    pub pinch: f64,
    /// Two-finger clockwise rotation in radians (`-π..=π`, quantized to `π/64`; `0.0` when `< 2` fingers).
    pub rotate: f64,
    /// Swipe direction (`0 = none, 1 = left, 2 = right, 3 = up, 4 = down`).
    pub swipe: u8,
    /// Reserved padding; must be zero.
    pub reserved: [u8; 7],
}

impl Default for MPLVmTouchGestures {
    fn default() -> Self {
        Self {
            delta_x: [0.0; 4],
            delta_y: [0.0; 4],
            pinch: 1.0,
            rotate: 0.0,
            swipe: 0,
            reserved: [0; 7],
        }
    }
}

/// Full host environment snapshot passed to [`mpl_vm_set_env`].
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MPLVmEnv {
    /// Must equal `size_of::<MPLVmEnv>()`.
    pub struct_size: u32,
    /// `0` = light, `1` = dark.
    pub scheme: u8,
    /// Non-zero when Reduce Motion is enabled.
    pub reduce_motion: u8,
    /// Non-zero when Low Power Mode is active.
    pub low_power: u8,
    /// `0` = zh-Hant, `1` = en, `2` = ja.
    pub locale: u8,
    /// Logical view width (`320` on `keyboard.canvas`).
    pub box_w: f64,
    /// Logical view height (`160` on `keyboard.canvas`).
    pub box_h: f64,
    /// Actual tick rate in Hz (`12..=60`).
    pub rate: f64,
    /// Wall-clock hour (`0..=23`).
    pub clock_hour: u8,
    /// Wall-clock minute (`0..=59`).
    pub clock_minute: u8,
    /// Calendar month (`1..=12`).
    pub date_month: u8,
    /// Calendar day (`1..=31`).
    pub date_day: u8,
    /// Calendar year.
    pub date_year: u16,
    /// Day of year (`1..=366`).
    pub date_day_of_year: u16,
    /// ISO weekday (`1..=7`, Monday = `1`).
    pub date_weekday: u8,
    /// Non-zero when battery is charging.
    pub battery_charging: u8,
    /// Pad layout (`0 = none`, `1 = one`, `2 = two`, `3 = keys`).
    pub pad_layout: u8,
    /// Kit font ordinal (`0..=4`).
    pub kit_font: u8,
    /// Battery level in `[0.0, 1.0]`.
    pub battery_level: f64,
    /// Active session state ordinal.
    pub session_state: u8,
    /// Session kind ordinal (`0..=3`).
    pub session_kind: u8,
    /// Current session step.
    pub session_step: u16,
    /// Total session steps.
    pub session_steps: u16,
    /// Planned session duration in minutes.
    pub session_minutes: u16,
    /// Opaque session start timestamp.
    pub session_started_at: f64,
    /// Opaque session end timestamp.
    pub session_ends_at: f64,
    /// Resolved `0xRRGGBBAA` straight-alpha sRGB8 colours for `KIT_TOKENS[0..14]`.
    pub kit_rgba: [u32; 14],
    /// `kit.radius` in logical points.
    pub kit_radius: f64,
    /// `kit.stroke` in logical points.
    pub kit_stroke: f64,
    /// Non-zero to overwrite the VM's pad state table with `pads`.
    pub sync_pads: u8,
    /// Non-zero to overwrite the VM's touch state table with `touches`.
    pub sync_touches: u8,
    /// Non-zero to overwrite the VM's multi-touch gesture snapshot with `gestures` (G-17).
    pub sync_gestures: u8,
    /// Reserved padding; must be zero.
    pub reserved: [u8; 5],
    /// State of up to 26 pads.
    pub pads: [MPLVmPadState; 26],
    /// State of touches `0..4` (touch 4 is `touch4`, in the G-9 tail).
    pub touches: [MPLVmTouchState; 4],
    /// Quantised multi-touch gesture snapshot (`CANVAS.md` §7.3, G-17).
    pub gestures: MPLVmTouchGestures,
    // G-18: opt-in device motion (`CANVAS.md` §7.5, `LANGUAGE.md` §16.5).
    /// Quantized low-pass gravity in `1/16 g` (`-16..=16` per axis).
    pub gravity_q: [i8; 3],
    /// Non-zero when「使用傾斜」is enabled for this cart and a sensor is available.
    pub motion_on: u8,
    /// Reserved padding; must be zero.
    pub motion_reserved: [u8; 4],
    // CANVAS-LIMITS G-9: 5th finger and pressure. Everything from `touch4` on is the tail a host
    // built before G-9 does not have: it passes `struct_size == MPL_VM_ENV_SIZE_V1` and gets four
    // fingers and no pressure.
    /// Touch slot 4 (`sync_touches` overwrites it with the rest).
    pub touch4: MPLVmTouchState,
    /// Frame delta `x, y` of finger 4 (`sync_gestures`).
    pub delta4: [f64; 2],
    /// Pressure of fingers `0..5` in `1/16` steps (`0..=16`); read only when `has_force != 0`.
    pub force_q: [u8; 5],
    /// Non-zero when the device reports real pressure (`touch.hasForce`); otherwise a held finger
    /// reads `touch.force == 1`.
    pub has_force: u8,
    /// Reserved padding; must be zero.
    pub tail_reserved: [u8; 2],
}

/// `struct_size` of [`MPLVmEnv`] before the G-9 tail (4 fingers, no pressure), still accepted.
pub const MPL_VM_ENV_SIZE_V1: usize = std::mem::offset_of!(MPLVmEnv, touch4);

/// Copies the `struct_size` bytes a host actually owns into a zero-filled [`MPLVmEnv`], so a
/// pre-G-9 host's shorter struct is never read past its end.
///
/// # Safety
/// `env` is NULL or readable for the `struct_size` bytes its first field announces.
#[allow(unsafe_code)]
pub(crate) unsafe fn read_env(env: *const MPLVmEnv) -> Result<MPLVmEnv, i32> {
    if env.is_null() {
        return Err(MPL_VM_E_NULL);
    }
    // SAFETY: `struct_size` is the first field of any readable `MPLVmEnv`.
    let size = unsafe { env.cast::<u32>().read_unaligned() } as usize;
    if size != size_of::<MPLVmEnv>() && size != MPL_VM_ENV_SIZE_V1 {
        return Err(MPL_VM_E_ARG);
    }
    // SAFETY: an all-zero `MPLVmEnv` is valid (integers, floats and arrays of them only).
    let mut out: MPLVmEnv = unsafe { std::mem::zeroed() };
    // SAFETY: the host owns `size` bytes at `env`; `out` is at least that large.
    unsafe { ptr::copy_nonoverlapping(env.cast::<u8>(), (&raw mut out).cast::<u8>(), size) };
    Ok(out)
}

/// One lifecycle or input event passed to [`mpl_vm_step`].
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct MPLVmEvent {
    /// Must equal `size_of::<MPLVmEvent>()`.
    pub struct_size: u32,
    /// `0 = start, 1 = tick, 2 = pause, 3 = resume, 4 = press, 5 = release, 6 = touch`.
    pub kind: u8,
    /// Touch phase (`0 = down, 1 = move, 2 = up, 3 = cancel`).
    pub phase: u8,
    /// Touch pointer id (`0..=4`).
    pub touch_id: u8,
    /// Standard-grid pad index (`0..=25`).
    pub pad_index: u8,
    /// Logical canvas X coordinate.
    pub x: f64,
    /// Logical canvas Y coordinate.
    pub y: f64,
}

/// Aggregated output of [`mpl_vm_step`].
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct MPLVmStepOut {
    /// Must equal `size_of::<MPLVmStepOut>()`.
    pub struct_size: u32,
    /// `MPL_VM_OK` (`0`) or `MPL_VM_OUT_OF_FUEL` (`1`).
    pub status: u8,
    /// `1` when persistent `save` slots are dirty and should be persisted.
    pub save_dirty: u8,
    /// Number of valid entries in `sfx` (`0..=8`).
    pub sfx_count: u8,
    /// Number of valid entries in `haptic` (`0..=8`).
    pub haptic_count: u8,
    /// Total fuel consumed across committed handlers in this step.
    pub fuel_used: u32,
    /// Packed `CANVAS.md` §9.2 `u32` `sfx` commands (bits 30–31 = kind).
    pub sfx: [u32; MAX_SFX_PER_STEP],
    /// Packed `CANVAS.md` §9.2 `haptic` commands: bit 7 == 0 → `haptic.tap`
    /// (`0 = light, 1 = medium, 2 = heavy`); bit 7 == 1 → `haptic.pattern`
    /// (`bits 0..=5 = fx_index` in `MBC1` `ext_table.fx_table`); bit 7 == 0 and bit 6 == 1 →
    /// `haptic.level` (CANVAS-LIMITS G-8; only when `MPL_VM_FEATURE_HAPTIC_LEVEL` was set at
    /// create): bits 0–3 strength (0–15, `/15`), bits 4–5 sharpness (0–3, `/3`); strength 0 =
    /// stop. The VM re-sends a non-zero level every `ceil(rate * 0.1)` ticks while the program
    /// keeps calling it and sends one stop byte when it ends.
    pub haptic: [u8; MAX_HAPTIC_PER_STEP],
    /// The tick to step next (§6.7): the next tick for a program that runs
    /// every frame, else the earliest armed timer, else `0` (input only).
    /// A host may sleep until then and catch up with `mpl_vm_skip_ticks`.
    pub wake_at_tick: u64,
}

#[allow(unsafe_code)]
fn write_err(err_out: *mut i32, code: i32) {
    if !err_out.is_null() {
        // SAFETY: non-null out-pointer valid for one `i32` write per C ABI contract.
        unsafe {
            *err_out = code;
        }
    }
}

#[allow(unsafe_code)]
pub(crate) fn write_len(out_len: *mut usize, len: usize) {
    if !out_len.is_null() {
        // SAFETY: non-null out-pointer valid for one `usize` write per C ABI contract.
        unsafe {
            *out_len = len;
        }
    }
}

#[allow(unsafe_code)]
pub(crate) unsafe fn slice_in<'a, T>(ptr: *const T, len: usize) -> Option<&'a [T]> {
    if len == 0 {
        Some(&[])
    } else if ptr.is_null() || len.saturating_mul(size_of::<T>()) > isize::MAX as usize {
        None
    } else {
        // SAFETY: caller guarantees `ptr` points to `len` initialized `T` elements.
        Some(unsafe { std::slice::from_raw_parts(ptr, len) })
    }
}

#[allow(unsafe_code)]
pub(crate) unsafe fn slice_out<'a>(ptr: *mut u8, len: usize) -> Option<&'a mut [u8]> {
    if len == 0 {
        Some(&mut [])
    } else if ptr.is_null() || len > isize::MAX as usize {
        None
    } else {
        // SAFETY: caller guarantees `ptr` points to `len` writable bytes.
        Some(unsafe { std::slice::from_raw_parts_mut(ptr, len) })
    }
}

fn caps_from_mask(mask: u32) -> CapSet {
    let mut set = CapSet::EMPTY;
    for (i, cap) in Cap::ALL.into_iter().enumerate() {
        if (mask & (1u32 << i)) != 0 {
            set = set.with(cap);
        }
    }
    set
}

pub(crate) fn unpack_rgba_u32(c: u32) -> [f64; 4] {
    [
        f64::from((c >> 24) & 0xFF) / 255.0,
        f64::from((c >> 16) & 0xFF) / 255.0,
        f64::from((c >> 8) & 0xFF) / 255.0,
        f64::from(c & 0xFF) / 255.0,
    ]
}

fn cart_to_c(cart: &meowpuut_script::check::CartValues, host_id: HostId) -> MPLVmCart {
    let pad_layout = match (cart.pad_count, cart.pad_rows) {
        (0, _) => PadLayout::None as u8,
        (1, _) => PadLayout::One as u8,
        (2, _) => PadLayout::Two as u8,
        (26, 3) => PadLayout::Keys as u8,
        (count, rows) => unreachable!("checker folded an unknown pad layout ({count} pads, {rows} rows)"),
    };
    let rate_u16 = cart.rate.or(host_id.profile().budgets.rate_default).unwrap_or(30);
    let rate = u8::try_from(rate_u16).unwrap_or_else(|_| unreachable!("checker accepted cart.rate {rate_u16}"));
    MPLVmCart {
        struct_size: size_of::<MPLVmCart>() as u32,
        pad_layout,
        rate,
        pads_outline: u8::from(cart.pads_outline.unwrap_or(pad_layout == PadLayout::Keys as u8)),
        needs: 0,
    }
}

/// [`MPLVmCart::needs`] of a verified `module` under `policy` (both create paths and the
/// source JSON read it from here). The header `caps` only say what the cart declares;
/// motion counts only when the effective grant has it.
fn cart_needs(module: &Module, policy: &Policy) -> u8 {
    let motion = module.caps & (1 << Cap::Motion as u32) != 0 && policy.effective().granted.contains(Cap::Motion);
    (if motion { MPL_CART_NEEDS_MOTION } else { 0 }) | (if module.save_slots > 0 { MPL_CART_HAS_SAVE } else { 0 })
}

fn create_vm_inner(
    bytes: &[u8],
    host_id: HostId,
    caps_mask: u32,
    seed: u64,
    limits: Option<MPLVmLimits>,
    from_source: Option<(MPLVmCart, Vec<Emitted>)>,
) -> Result<MPLVm, i32> {
    let policy = Policy {
        host: host_id,
        granted: caps_from_mask(caps_mask),
    };
    let compiled;
    let (mut cart, mut shaders) = from_source.unwrap_or((MPLVmCart::MBC1_DEFAULT, Vec::new()));
    let mbc: &[u8] = if bytes.len() >= 4 && bytes[..4] == MBC_MAGIC {
        bytes
    } else {
        let Ok(source) = std::str::from_utf8(bytes) else {
            return Err(MPL_VM_E_VERIFY);
        };
        if !source.trim_start().starts_with("@meow") {
            return Err(MPL_VM_E_VERIFY);
        }
        let out = meowpuut_script::compile_mbc_cart(
            source,
            &policy,
            &meowpuut_script::ParamOverrides::default(),
        )
        .map_err(|_| MPL_VM_E_COMPILE)?;
        let (module, cart_vals, lowered) = out.value;
        shaders = lowered;
        cart = cart_to_c(&cart_vals, host_id);
        compiled = module;
        &compiled
    };
    let mut vm = Vm::new(mbc, &policy, seed).map_err(|e| match e {
        VmError::Verify(_) => MPL_VM_E_VERIFY,
        VmError::UnknownHostFn { .. } | VmError::HostArity { .. } => MPL_VM_E_HOST_ABI,
        VmError::UnsupportedHost { .. } | VmError::BadEnv { .. } => MPL_VM_E_ARG,
    })?;
    cart.needs = cart_needs(vm.module(), &policy);
    if let Some(lim) = limits {
        vm.host_features = lim.features;
        if lim.fuel_start > 0 {
            vm.budgets.start = lim.fuel_start;
        }
        if lim.fuel_tick > 0 {
            vm.budgets.tick = lim.fuel_tick;
        }
        if lim.fuel_event > 0 {
            vm.budgets.event = lim.fuel_event;
        }
        if lim.fuel_view > 0 {
            vm.budgets.view = lim.fuel_view;
        }
        if lim.draw_ops > 0 {
            vm.view_limits.max_ops = lim.draw_ops.min(u32::from(u16::MAX)) as u16;
        }
        if lim.area_units > 0 {
            vm.view_limits.max_area_units = lim.area_units;
        }
        if lim.glyphs > 0 {
            vm.view_limits.max_glyphs = lim.glyphs;
        }
    }
    let Some(pad_layout) = PadLayout::from_u8(cart.pad_layout) else {
        panic!("cart pad layout {} outside PadLayout", cart.pad_layout);
    };
    let mut env = vm.env().clone();
    env.pad_layout = pad_layout;
    env.rate = f64::from(cart.rate);
    vm.set_env(env).map_err(|_| MPL_VM_E_ARG)?;
    Ok(MPLVm { inner: vm, save_buf: Vec::with_capacity(136), cart, shaders })
}

/// Creates a verified [`MPLVm`] from `MBC1` bytes or `@meow 8.0` source
/// (compiled on device; rejected source returns `MPL_VM_E_COMPILE`; callers
/// wanting diagnostics JSON can use `mpl_vm_compile_source` or
/// `mpl_vm_create_from_source` when `script` is enabled). Free with [`mpl_vm_destroy`].
///
/// `caps_mask` bits outside the host profile are ignored (the grant is
/// `caps_mask ∩ profile`, applied by the verifier); hosts pass `u32::MAX`.
///
/// # Safety
/// `input` must point to `len` readable bytes (or NULL when `len == 0`);
/// `limits` and `err_out` may each be NULL or point to valid storage.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_create(
    input: *const u8,
    len: usize,
    host: u32,
    caps_mask: u32,
    seed: u64,
    limits: *const MPLVmLimits,
    err_out: *mut i32,
) -> *mut MPLVm {
    catch_unwind(AssertUnwindSafe(|| {
        if input.is_null() && len > 0 {
            write_err(err_out, MPL_VM_E_NULL);
            return ptr::null_mut();
        }
        // SAFETY: caller guarantees `input` is readable for `len` bytes.
        let Some(bytes) = (unsafe { slice_in(input, len) }) else {
            write_err(err_out, MPL_VM_E_ARG);
            return ptr::null_mut();
        };
        let Some(&host_id) = HostId::ALL.get(host as usize) else {
            write_err(err_out, MPL_VM_E_ARG);
            return ptr::null_mut();
        };
        // SAFETY: `limits` is either NULL or points to a readable `MPLVmLimits` of either size.
        let lim_ref = match unsafe { read_limits(limits) } {
            Ok(l) => l,
            Err(code) => {
                write_err(err_out, code);
                return ptr::null_mut();
            }
        };
        match create_vm_inner(bytes, host_id, caps_mask, seed, lim_ref, None) {
            Ok(vm) => {
                write_err(err_out, MPL_VM_OK);
                Box::into_raw(Box::new(vm))
            }
            Err(code) => {
                write_err(err_out, code);
                ptr::null_mut()
            }
        }
    }))
    .unwrap_or_else(|_| {
        write_err(err_out, MPL_VM_E_PANIC);
        ptr::null_mut()
    })
}

/// `{"ok", "diagnostics": [...]}` in the `mpl_import_theme` diagnostic shape
/// (one-based lines and UTF-16 columns, exclusive end, zh-Hant titles).
#[cfg(feature = "script")]
pub(crate) fn diagnostics_json(
    source: &str,
    ok: bool,
    report: &meowpuut_script::Report,
    cart: Option<serde_json::Value>,
) -> CString {
    use meowpuut_script::span::LineIndex;
    use meowpuut_script::Severity;
    let index = LineIndex::new(source);
    let diagnostics: Vec<serde_json::Value> = report
        .diagnostics
        .iter()
        .map(|d| {
            let start = index.line_col(source, d.span.start);
            let end = index.line_col(source, d.span.end);
            let severity = match d.severity() {
                Severity::Error => "error",
                Severity::Warning => "warning",
                Severity::Note => "note",
                Severity::Runtime => "runtime",
            };
            serde_json::json!({
                "code": d.code.as_str(),
                "severity": severity,
                "line": start.line,
                "col_utf16": start.col16,
                "end_line": end.line,
                "end_col_utf16": end.col16,
                "title_zh": d.code.title_zh(),
                "message": d.message,
                "help": d.fix.as_ref().or(d.did_you_mean.as_ref()).or(d.expected.as_ref()),
            })
        })
        .collect();
    let mut doc = serde_json::json!({ "ok": ok, "diagnostics": diagnostics });
    if let Some(cart) = cart {
        doc["cart"] = cart;
    }
    let text = doc.to_string();
    CString::new(text).expect("serde_json escapes NUL")
}

/// Runs `check` → `mbc::compile` for `host`; the JSON always comes back
/// (warnings on success), except for a non-UTF-8 input (`MPL_VM_E_ARG`).
#[cfg(feature = "script")]
fn compile_source_inner(
    src: &[u8],
    host_id: HostId,
    caps_mask: u32,
) -> (Result<(Vec<u8>, MPLVmCart, Vec<Emitted>), i32>, Option<CString>) {
    let Ok(source) = std::str::from_utf8(src) else {
        return (Err(MPL_VM_E_ARG), None);
    };
    let policy = Policy { host: host_id, granted: caps_from_mask(caps_mask) };
    match meowpuut_script::compile_mbc_cart(source, &policy, &meowpuut_script::ParamOverrides::default()) {
        Ok(out) => {
            let (module, cart, shaders) = out.value;
            // What the host needs to run the module (CANVAS.md §6.2, §6.3, §12.2); the JSON and the
            // struct come from the same `cart_to_c` / `cart_needs` values.
            let mut c_cart = cart_to_c(&cart, host_id);
            let decoded = meowpuut_script::mbc::decode(&module)
                .unwrap_or_else(|e| panic!("compiled module for {} does not decode: {e:?}", host_id.id()));
            c_cart.needs = cart_needs(&decoded, &policy);
            let meta = serde_json::json!({
                "pads": c_cart.pad_layout,
                "padStyle": if c_cart.pads_outline == 1 { "outline" } else { "hidden" },
                "rate": c_cart.rate,
                "needsMotion": c_cart.needs & MPL_CART_NEEDS_MOTION != 0,
                "hasSave": c_cart.needs & MPL_CART_HAS_SAVE != 0,
            });
            (Ok((module, c_cart, shaders)), Some(diagnostics_json(source, true, &out.report, Some(meta))))
        }
        Err(report) => (Err(MPL_VM_E_COMPILE), Some(diagnostics_json(source, false, &report, None))),
    }
}

#[cfg(feature = "script")]
#[allow(unsafe_code)]
fn write_diag(out: *mut *mut c_char, json: Option<CString>) {
    if !out.is_null() {
        // SAFETY: non-null out-pointer valid for one pointer write per C ABI contract.
        unsafe {
            *out = json.map_or(ptr::null_mut(), CString::into_raw);
        }
    }
}

/// Compiles `@meow 8.0` source for `host` (index in `HostId::ALL`) under
/// `caps_mask` into a verified `MBC1` module written to `out`. `*out_len` is
/// the module length (also on `MPL_VM_E_BUFFER`); a `cap` of
/// `MPL_VM_MBC_MAX_BYTES` always fits. A non-null `diag_json_out` receives the
/// diagnostics JSON (free with `mpl_free_json`); `MPL_VM_E_COMPILE` means it
/// holds at least one error.
///
/// # Safety
/// `src` must point to `len` readable bytes (or NULL when `len == 0`); `out`
/// to `cap` writable bytes or NULL; `out_len` and `diag_json_out` NULL or valid.
#[cfg(feature = "script")]
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_compile_source(
    src: *const u8,
    len: usize,
    host: u32,
    caps_mask: u32,
    out: *mut u8,
    cap: usize,
    out_len: *mut usize,
    diag_json_out: *mut *mut c_char,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        write_diag(diag_json_out, None);
        // SAFETY: caller guarantees `src` is readable for `len` bytes.
        let Some(bytes) = (unsafe { slice_in(src, len) }) else {
            return MPL_VM_E_NULL;
        };
        let Some(&host_id) = HostId::ALL.get(host as usize) else {
            return MPL_VM_E_ARG;
        };
        let (result, json) = compile_source_inner(bytes, host_id, caps_mask);
        write_diag(diag_json_out, json);
        let (module, ..) = match result {
            Ok(compiled) => compiled,
            Err(code) => return code,
        };
        write_len(out_len, module.len());
        // SAFETY: caller guarantees `out` is writable for `cap` bytes.
        match unsafe { slice_out(out, cap) } {
            Some(dst) if dst.len() >= module.len() => {
                dst[..module.len()].copy_from_slice(&module);
                MPL_VM_OK
            }
            _ => MPL_VM_E_BUFFER,
        }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// [`mpl_vm_compile_source`] for `keyboard.canvas` followed by
/// [`mpl_vm_create`] on the module. `*err_out` is `MPL_VM_E_COMPILE` when the
/// source does not check or compile; `diag_json_out` as in
/// [`mpl_vm_compile_source`]. Free the VM with [`mpl_vm_destroy`].
///
/// # Safety
/// `src` must point to `len` readable bytes (or NULL when `len == 0`);
/// `limits`, `err_out` and `diag_json_out` may each be NULL or valid.
#[cfg(feature = "script")]
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_create_from_source(
    src: *const u8,
    len: usize,
    caps_mask: u32,
    seed: u64,
    limits: *const MPLVmLimits,
    err_out: *mut i32,
    diag_json_out: *mut *mut c_char,
) -> *mut MPLVm {
    catch_unwind(AssertUnwindSafe(|| {
        write_diag(diag_json_out, None);
        // SAFETY: caller guarantees `src` is readable for `len` bytes.
        let Some(bytes) = (unsafe { slice_in(src, len) }) else {
            write_err(err_out, MPL_VM_E_NULL);
            return ptr::null_mut();
        };
        let (result, json) = compile_source_inner(bytes, HostId::KeyboardCanvas, caps_mask);
        write_diag(diag_json_out, json);
        // SAFETY: `limits` is either NULL or points to a readable `MPLVmLimits` of either size.
        let lim_ref = match unsafe { read_limits(limits) } {
            Ok(l) => l,
            Err(code) => {
                write_err(err_out, code);
                return ptr::null_mut();
            }
        };
        match result.and_then(|(module, cart, shaders)| {
            create_vm_inner(&module, HostId::KeyboardCanvas, caps_mask, seed, lim_ref, Some((cart, shaders)))
        }) {
            Ok(vm) => {
                write_err(err_out, MPL_VM_OK);
                Box::into_raw(Box::new(vm))
            }
            Err(code) => {
                write_err(err_out, code);
                ptr::null_mut()
            }
        }
    }))
    .unwrap_or_else(|_| {
        write_err(err_out, MPL_VM_E_PANIC);
        ptr::null_mut()
    })
}

/// Writes the program's `cart { }` values (pads layout and style, rate) to `out`;
/// a VM made from bare `MBC1` reports the spec defaults (`pads: one`, `rate: 30`).
///
/// # Safety
/// `vm` must be NULL or a live handle; `out` must be NULL or writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_cart(vm: *const MPLVm, out: *mut MPLVmCart) -> i32 {
    // SAFETY: `vm` is NULL or a live handle per contract.
    let Some(vm) = (unsafe { vm.as_ref() }) else {
        return MPL_VM_E_NULL;
    };
    // SAFETY: `out` is NULL or writable per contract.
    let Some(dst) = (unsafe { out.as_mut() }) else {
        return MPL_VM_E_NULL;
    };
    if dst.struct_size as usize != size_of::<MPLVmCart>() {
        return MPL_VM_E_ARG;
    }
    *dst = vm.cart;
    MPL_VM_OK
}

/// Destroys a VM handle created by [`mpl_vm_create`]. NULL is a no-op.
///
/// # Safety
/// `vm` must be NULL or a live handle returned by [`mpl_vm_create`], destroyed once.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_destroy(vm: *mut MPLVm) {
    if !vm.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: non-null unique `Box` allocation created by `mpl_vm_create`.
            drop(unsafe { Box::from_raw(vm) });
        }));
    }
}

/// Validates and loads an `MSV1` persistent save blob into `vm`.
///
/// # Safety
/// `vm` must be NULL or a live handle; `blob` must be readable for `len` bytes.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_load_save(vm: *mut MPLVm, blob: *const u8, len: usize) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `vm` is NULL or a live exclusive handle per contract.
        let Some(vm) = (unsafe { vm.as_mut() }) else {
            return MPL_VM_E_NULL;
        };
        if blob.is_null() {
            return MPL_VM_E_NULL;
        }
        // SAFETY: caller guarantees `blob` is readable for `len` bytes.
        let Some(bytes) = (unsafe { slice_in(blob, len) }) else {
            return MPL_VM_E_ARG;
        };
        match vm.inner.load_save(bytes) {
            Ok(()) => MPL_VM_OK,
            Err(_) => MPL_VM_E_SAVE,
        }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// Serializes `vm`'s persistent `save` slots (`MSV1`) into `out`.
/// Always writes the required byte count to `*out_len` when `out_len` is non-NULL;
/// returns `MPL_VM_E_BUFFER` (without clearing `save_dirty`) if `out` is NULL or `cap` is too small.
///
/// # Safety
/// `vm` must be NULL or a live handle; `out` (when non-NULL) must be writable for `cap` bytes;
/// `out_len` may be NULL or writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_read_save(
    vm: *mut MPLVm,
    out: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `vm` is NULL or a live exclusive handle per contract.
        let Some(vm) = (unsafe { vm.as_mut() }) else {
            write_len(out_len, 0);
            return MPL_VM_E_NULL;
        };
        vm.inner.encode_save_into(&mut vm.save_buf);
        let needed = vm.save_buf.len();
        write_len(out_len, needed);
        if out.is_null() || cap < needed {
            return MPL_VM_E_BUFFER;
        }
        // SAFETY: `out` is non-null and writable for `cap >= needed` bytes.
        let Some(dst) = (unsafe { slice_out(out, needed) }) else {
            return MPL_VM_E_ARG;
        };
        dst.copy_from_slice(&vm.save_buf);
        vm.inner.clear_save_dirty();
        MPL_VM_OK
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// Serializes `vm`'s structured `save` slots as an HMAC-SHA256 authenticated `MSB1` blob
/// (`LANGUAGE.md` §16.5, §16.5a; ≤ 2 152 bytes).
///
/// Always writes the required byte length to `*out_len` when `out_len` is non-NULL;
/// returns `MPL_VM_E_BUFFER` (without clearing `save_dirty`) if `out` is NULL or `cap` is too small.
/// Returns `MPL_VM_E_SAVE` if the module declares no `save` fields.
///
/// # Safety
/// `vm` must be NULL or a live handle; `key` must point to 32 readable bytes;
/// `out` (when non-NULL) must be writable for `cap` bytes; `out_len` may be NULL or writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_save(
    vm: *mut MPLVm,
    key: *const u8,
    out: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `vm` is NULL or a live exclusive handle per contract.
        let Some(vm) = (unsafe { vm.as_mut() }) else {
            write_len(out_len, 0);
            return MPL_VM_E_NULL;
        };
        if key.is_null() {
            write_len(out_len, 0);
            return MPL_VM_E_NULL;
        }
        // SAFETY: caller guarantees `key` points to 32 readable bytes.
        let key_bytes: &[u8; 32] = unsafe { &*(key as *const [u8; 32]) };
        if let Err(SaveError::NoSaveSchema) = vm.inner.encode_msb1_into(key_bytes, &mut vm.save_buf) {
            write_len(out_len, 0);
            return MPL_VM_E_SAVE;
        }
        let needed = vm.save_buf.len();
        write_len(out_len, needed);
        if out.is_null() || cap < needed {
            return MPL_VM_E_BUFFER;
        }
        // SAFETY: `out` is non-null and writable for `cap >= needed` bytes.
        let Some(dst) = (unsafe { slice_out(out, needed) }) else {
            return MPL_VM_E_ARG;
        };
        dst.copy_from_slice(&vm.save_buf);
        vm.inner.clear_save_dirty();
        MPL_VM_OK
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// Validates and loads an authenticated `MSB1` persistent save blob into `vm` (`LANGUAGE.md` §16.5, §16.5a).
///
/// On any validation failure (bad magic/version/length, bad HMAC, schema or cart hash mismatch,
/// non-finite cell, or out-of-range bool/color/enum), resets `vm`'s `save` slots to their declared
/// initial values and returns `MPL_VM_E_SAVE` (`E-SAV-002`, host bar「存檔已重置」).
///
/// # Safety
/// `vm` must be NULL or a live handle; `key` must point to 32 readable bytes;
/// `input` must be readable for `len` bytes.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_load(
    vm: *mut MPLVm,
    key: *const u8,
    input: *const u8,
    len: usize,
) -> i32 {
    // SAFETY: the caller's contract is this function's.
    unsafe { load_msb1(vm, key, input, len, Vm::load_msb1) }
}

/// `mpl_vm_load` for a program the host ships itself (a built-in): a save of any earlier version with the same
/// `save` block is taken too. Never for a program the user brought.
///
/// # Safety
/// As `mpl_vm_load`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_load_update(
    vm: *mut MPLVm,
    key: *const u8,
    input: *const u8,
    len: usize,
) -> i32 {
    // SAFETY: the caller's contract is this function's.
    unsafe { load_msb1(vm, key, input, len, Vm::load_msb1_update) }
}

/// # Safety
/// As `mpl_vm_load`.
#[allow(unsafe_code)]
unsafe fn load_msb1(
    vm: *mut MPLVm,
    key: *const u8,
    input: *const u8,
    len: usize,
    load: fn(&mut Vm, &[u8; 32], &[u8]) -> Result<(), SaveError>,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `vm` is NULL or a live exclusive handle per contract.
        let Some(vm) = (unsafe { vm.as_mut() }) else {
            return MPL_VM_E_NULL;
        };
        if key.is_null() || input.is_null() {
            return MPL_VM_E_NULL;
        }
        // SAFETY: caller guarantees `key` points to 32 readable bytes.
        let key_bytes: &[u8; 32] = unsafe { &*(key as *const [u8; 32]) };
        // SAFETY: caller guarantees `input` is readable for `len` bytes.
        let Some(bytes) = (unsafe { slice_in(input, len) }) else {
            return MPL_VM_E_ARG;
        };
        match load(&mut vm.inner, key_bytes, bytes) {
            Ok(()) => MPL_VM_OK,
            Err(_) => MPL_VM_E_SAVE,
        }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// Updates `vm`'s host environment snapshot (box, clock/date, device, kit,
/// pad layout, and optional pad/touch state tables).
///
/// # Safety
/// `vm` and `env` must be non-NULL and point to valid instances.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_set_env(vm: *mut MPLVm, env: *const MPLVmEnv) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `vm` is NULL or a live exclusive handle per contract.
        let Some(vm) = (unsafe { vm.as_mut() }) else {
            return MPL_VM_E_NULL;
        };
        // SAFETY: `env` is NULL or readable for the `struct_size` bytes it announces.
        let e = match unsafe { read_env(env) } {
            Ok(e) => e,
            Err(code) => return code,
        };
        let mut next = vm.inner.env().clone();
        next.scheme = e.scheme;
        next.reduce_motion = e.reduce_motion != 0;
        next.low_power = e.low_power != 0;
        next.locale = e.locale;
        next.box_w = e.box_w;
        next.box_h = e.box_h;
        next.rate = e.rate;
        next.clock_hour = e.clock_hour;
        next.clock_minute = e.clock_minute;
        next.date_year = e.date_year;
        next.date_month = e.date_month;
        next.date_day = e.date_day;
        next.date_weekday = e.date_weekday;
        next.date_day_of_year = e.date_day_of_year;
        next.battery_level = e.battery_level;
        next.battery_charging = e.battery_charging != 0;
        next.session_state = e.session_state;
        next.session_kind = e.session_kind;
        next.session_step = e.session_step;
        next.session_steps = e.session_steps;
        next.session_minutes = e.session_minutes;
        next.session_started_at = e.session_started_at;
        next.session_ends_at = e.session_ends_at;
        for (dst, &rgba) in next.kit_colors.iter_mut().zip(e.kit_rgba.iter()) {
            *dst = unpack_rgba_u32(rgba);
        }
        next.kit_radius = e.kit_radius;
        next.kit_stroke = e.kit_stroke;
        next.kit_font = e.kit_font;
        let Some(pad_layout) = PadLayout::from_u8(e.pad_layout) else {
            return MPL_VM_E_ARG;
        };
        let synced_gestures = if e.sync_gestures != 0 {
            let Some(swipe) = SwipeDir::from_u8(e.gestures.swipe) else {
                return MPL_VM_E_ARG;
            };
            let mut delta = [[0.0; 2]; MAX_TOUCHES];
            for i in 0..4 {
                delta[i] = [e.gestures.delta_x[i], e.gestures.delta_y[i]];
            }
            delta[4] = e.delta4;
            Some(TouchGestures {
                delta,
                pinch: e.gestures.pinch,
                rotate: e.gestures.rotate,
                swipe,
            })
        } else {
            None
        };
        if e.force_q.iter().any(|&q| q > FORCE_STEPS) || e.has_force > 1 {
            return MPL_VM_E_ARG;
        }
        next.touch_force_q = e.force_q;
        next.touch_has_force = e.has_force != 0;
        next.pad_layout = pad_layout;
        next.gravity_q = e.gravity_q;
        next.motion_on = e.motion_on != 0;
        if vm.inner.set_env(next).is_err() {
            return MPL_VM_E_ARG;
        }

        if e.sync_pads != 0 {
            let mut pads = [PadSlot::default(); 26];
            for (dst, src) in pads.iter_mut().zip(e.pads.iter()) {
                *dst = PadSlot { down: src.down != 0, held_ticks: src.held_ticks };
            }
            vm.inner.set_pad_states(&pads);
        }
        if e.sync_touches != 0 {
            let mut touches = [TouchSlot::default(); MAX_TOUCHES];
            for (dst, src) in touches.iter_mut().zip(e.touches.iter().chain(std::iter::once(&e.touch4))) {
                *dst = TouchSlot { down: src.down != 0, x: src.x, y: src.y };
            }
            vm.inner.set_touch_states(&touches);
        }
        if let Some(g) = synced_gestures {
            vm.inner.set_touch_gestures(g);
        }
        MPL_VM_OK
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

fn decode_ffi_event(ev: &MPLVmEvent, pad_layout: PadLayout) -> Option<VmEvent> {
    if ev.struct_size as usize != size_of::<MPLVmEvent>() {
        return None;
    }
    Some(match ev.kind {
        0 => VmEvent::Start,
        1 => VmEvent::Tick,
        2 => VmEvent::Pause,
        3 => VmEvent::Resume,
        4 => {
            if ev.pad_index >= pad_layout.count() || usize::from(ev.touch_id) >= MAX_TOUCHES {
                return None;
            }
            VmEvent::Press {
                pad: ev.pad_index,
                touch_id: ev.touch_id,
                x: ev.x,
                y: ev.y,
            }
        }
        5 => {
            if ev.pad_index >= pad_layout.count() || usize::from(ev.touch_id) >= MAX_TOUCHES {
                return None;
            }
            VmEvent::Release {
                pad: ev.pad_index,
                touch_id: ev.touch_id,
                x: ev.x,
                y: ev.y,
            }
        }
        6 => {
            if usize::from(ev.touch_id) >= MAX_TOUCHES || ev.phase > 3 {
                return None;
            }
            VmEvent::Touch {
                id: ev.touch_id,
                phase: ev.phase,
                x: ev.x,
                y: ev.y,
            }
        }
        _ => return None,
    })
}

/// Steps a batch of lifecycle/input events (`start`/`tick`/`pause`/`resume`/`press`/`release`/`touch`)
/// and writes aggregated `sfx`/`haptic` queues and `save_dirty` into `out`.
///
/// If any handler traps with `OutOfFuel`, that handler's state/save/PRNG mutations
/// are rolled back, `out->status` is set to `MPL_VM_OUT_OF_FUEL`, and `MPL_VM_OUT_OF_FUEL` is returned.
///
/// # Safety
/// `vm` must be a live handle; `events` must hold `count` readable items (or NULL when `count == 0`);
/// `out` must be NULL or point to an initialized `MPLVmStepOut` (`struct_size == sizeof(MPLVmStepOut)`).
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_step(
    vm: *mut MPLVm,
    events: *const MPLVmEvent,
    count: usize,
    out: *mut MPLVmStepOut,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `vm` is NULL or a live exclusive handle per contract.
        let Some(vm) = (unsafe { vm.as_mut() }) else {
            return MPL_VM_E_NULL;
        };
        if events.is_null() && count > 0 {
            return MPL_VM_E_NULL;
        }
        // SAFETY: caller guarantees `events` holds `count` readable `MPLVmEvent`s.
        let Some(ev_slice) = (unsafe { slice_in(events, count) }) else {
            return MPL_VM_E_ARG;
        };
        // SAFETY: `out` is NULL or points to a writable `MPLVmStepOut`.
        let out_opt = unsafe { out.as_mut() };
        if let Some(ref o) = out_opt {
            if o.struct_size as usize != size_of::<MPLVmStepOut>() {
                return MPL_VM_E_ARG;
            }
        }

        let mut total_fuel = 0u32;
        let mut sfx = [0u32; MAX_SFX_PER_STEP];
        let mut sfx_n = 0usize;
        let mut haptic = [0u8; MAX_HAPTIC_PER_STEP];
        let mut haptic_n = 0usize;
        let mut status = MPL_VM_OK;

        let pad_layout = vm.inner.env().pad_layout;
        for raw in ev_slice {
            let Some(ev) = decode_ffi_event(raw, pad_layout) else {
                return MPL_VM_E_ARG;
            };
            match vm.inner.step(ev) {
                Ok(res) => {
                    // An `on timer` run rolled back; the frame went on.
                    if res.timer_traps > 0 {
                        status = MPL_VM_OUT_OF_FUEL;
                    }
                    total_fuel = total_fuel.saturating_add(res.fuel_used);
                    for &s in &res.sfx[..usize::from(res.sfx_len)] {
                        if sfx_n < MAX_SFX_PER_STEP {
                            sfx[sfx_n] = s;
                            sfx_n += 1;
                        }
                    }
                    for &h in &res.haptic[..usize::from(res.haptic_len)] {
                        if haptic_n < MAX_HAPTIC_PER_STEP {
                            haptic[haptic_n] = h;
                            haptic_n += 1;
                        }
                    }
                }
                Err(VmTrap::OutOfFuel) => {
                    status = MPL_VM_OUT_OF_FUEL;
                    break;
                }
                Err(VmTrap::BadStringHandle { .. }) => return MPL_VM_E_TRAP,
            }
        }

        if let Some(o) = out_opt {
            o.status = status as u8;
            o.save_dirty = u8::from(vm.inner.is_save_dirty());
            o.sfx_count = sfx_n as u8;
            o.haptic_count = haptic_n as u8;
            o.fuel_used = total_fuel;
            o.sfx = sfx;
            o.haptic = haptic;
            o.wake_at_tick = vm.inner.wake_at_tick();
        }
        status
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// Advances the tick clock over up to `n` idle frames the host slept through
/// (never onto `wake_at_tick`, which is stepped as a tick) and returns how
/// many were skipped: `0` for a program that runs every frame, or for NULL.
///
/// # Safety
/// `vm` must be NULL or a live handle.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_skip_ticks(vm: *mut MPLVm, n: u64) -> u64 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `vm` is NULL or a live exclusive handle per contract.
        unsafe { vm.as_mut() }.map_or(0, |vm| vm.inner.skip_idle_ticks(n))
    }))
    .unwrap_or(0)
}

/// Evaluates `view` (`view_id`, `0` for unnamed `view { }`) into a validated `MDL1`
/// draw-list byte stream (with flash delta clamping) and copies it into `mdl_out`.
///
/// Always writes the produced byte length to `*out_len` when non-NULL; returns
/// `MPL_VM_E_BUFFER` if `mdl_out` is NULL or `cap` is smaller than the draw list.
///
/// # Safety
/// `vm` must be a live handle; `mdl_out` (when non-NULL) must be writable for `cap` bytes;
/// `out_len` may be NULL or writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_render_view(
    vm: *mut MPLVm,
    view_id: u32,
    mdl_out: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `vm` is NULL or a live exclusive handle per contract.
        let Some(vm) = (unsafe { vm.as_mut() }) else {
            write_len(out_len, 0);
            return MPL_VM_E_NULL;
        };
        if view_id > u32::from(u8::MAX) {
            write_len(out_len, 0);
            return MPL_VM_E_ARG;
        }
        match vm.inner.render_view(view_id as u8) {
            Ok(res) => {
                let needed = res.mdl.len();
                write_len(out_len, needed);
                if mdl_out.is_null() || cap < needed {
                    return MPL_VM_E_BUFFER;
                }
                // SAFETY: `mdl_out` is non-null and writable for `cap >= needed` bytes.
                let Some(dst) = (unsafe { slice_out(mdl_out, needed) }) else {
                    return MPL_VM_E_ARG;
                };
                dst.copy_from_slice(res.mdl);
                MPL_VM_OK
            }
            Err(VmTrap::OutOfFuel) => {
                write_len(out_len, 0);
                MPL_VM_OUT_OF_FUEL
            }
            Err(VmTrap::BadStringHandle { .. }) => {
                write_len(out_len, 0);
                MPL_VM_E_TRAP
            }
        }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// Synthesizes deterministic 48 kHz mono 16-bit PCM for `fx_table[fx_index]`
/// in an `MBC1` module (`LANGUAGE.md` §16.5, `CANVAS.md` §9.2, G-16).
/// Containing app only (`script`): the keyboard never holds `MBC1` bytes and
/// uses [`mpl_vm_fx_synth`] + [`mpl_vm_synth_pcm`] instead.
///
/// Always writes the required sample count to `*out_samples` when non-NULL;
/// returns `MPL_VM_E_BUFFER` if `out` is NULL (for non-empty output) or
/// `cap_samples` is smaller than the synthesized sample count.
///
/// # Safety
/// `mbc` must be readable for `len` bytes; `out` (when non-NULL) must be
/// writable for `cap_samples` `i16` elements; `out_samples` must be writable.
#[cfg(feature = "script")]
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_fx_pcm(
    mbc: *const u8,
    len: usize,
    fx_index: u32,
    semitone: i32,
    out: *mut i16,
    cap_samples: usize,
    out_samples: *mut usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if mbc.is_null() || out_samples.is_null() {
            write_len(out_samples, 0);
            return MPL_VM_E_NULL;
        }
        // SAFETY: `mbc` is non-null and readable for `len` bytes per contract.
        let Some(bytes) = (unsafe { slice_in(mbc, len) }) else {
            write_len(out_samples, 0);
            return MPL_VM_E_ARG;
        };
        let Ok(module) = meowpuut_script::mbc::decode(bytes) else {
            write_len(out_samples, 0);
            return MPL_VM_E_VERIFY;
        };
        let Some(FxEntry::Synth(patch)) = module.ext.fx_table.get(fx_index as usize) else {
            write_len(out_samples, 0);
            return MPL_VM_E_ARG;
        };
        if patch.uses_v2() {
            write_len(out_samples, 0);
            return MPL_VM_E_ARG;
        }
        // SAFETY: forwarded caller contract for `out`, `cap_samples` and `out_samples`.
        unsafe { write_pcm(patch, semitone, 0, out, cap_samples, out_samples) }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// [`mpl_fx_pcm`] for any synth record, tag 0 or 2, with the per-call LFSR `seed` (`0..=15`,
/// CANVAS-LIMITS G-7; `MPL_VM_E_ARG` above). A patch with no noise source ignores the seed.
///
/// # Safety
/// As [`mpl_fx_pcm`].
#[cfg(feature = "script")]
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_fx_pcm2(
    mbc: *const u8,
    len: usize,
    fx_index: u32,
    semitone: i32,
    seed: u32,
    out: *mut i16,
    cap_samples: usize,
    out_samples: *mut usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if mbc.is_null() || out_samples.is_null() {
            write_len(out_samples, 0);
            return MPL_VM_E_NULL;
        }
        // SAFETY: `mbc` is non-null and readable for `len` bytes per contract.
        let Some(bytes) = (unsafe { slice_in(mbc, len) }) else {
            write_len(out_samples, 0);
            return MPL_VM_E_ARG;
        };
        let Ok(module) = meowpuut_script::mbc::decode(bytes) else {
            write_len(out_samples, 0);
            return MPL_VM_E_VERIFY;
        };
        let Some(FxEntry::Synth(patch)) = module.ext.fx_table.get(fx_index as usize) else {
            write_len(out_samples, 0);
            return MPL_VM_E_ARG;
        };
        if seed > u32::from(FX_MAX_SEED) {
            write_len(out_samples, 0);
            return MPL_VM_E_ARG;
        }
        // SAFETY: forwarded caller contract for `out`, `cap_samples` and `out_samples`.
        unsafe { write_pcm(patch, semitone, seed as u8, out, cap_samples, out_samples) }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// The PCM half of [`mpl_fx_pcm`] / [`mpl_vm_synth_pcm`]: one contract, one byte stream.
///
/// # Safety
/// `out` (when non-NULL) is writable for `cap_samples` `i16`s; `out_samples` is non-NULL and writable.
#[allow(unsafe_code)]
unsafe fn write_pcm(patch: &SynthPatch, semitone: i32, seed: u8, out: *mut i16, cap_samples: usize, out_samples: *mut usize) -> i32 {
    let needed = patch.sample_count();
    write_len(out_samples, needed);
    if needed == 0 {
        return MPL_VM_OK;
    }
    if out.is_null() || cap_samples < needed {
        return MPL_VM_E_BUFFER;
    }
    if needed > isize::MAX as usize / size_of::<i16>() {
        return MPL_VM_E_ARG;
    }
    // SAFETY: `out` is non-null, aligned (caller guarantees valid `i16*`), writable for `cap_samples >= needed`.
    let dst = unsafe { std::slice::from_raw_parts_mut(out, needed) };
    let written = synthesize_pcm_into_seeded(patch, semitone, seed, dst);
    write_len(out_samples, written);
    MPL_VM_OK
}

// ---------------------------------------------------------------------------
// Mobile host ABI (mew-mobile-core-abi): fx by VM handle, touch routing, pad hit test.
// Threading: every function taking `MPLVm*` runs on the thread that steps that VM;
// `mpl_vm_synth_pcm` and `mpl_vm_pad_at` take no VM and are thread-free; a router
// handle belongs to one thread at a time.
// ---------------------------------------------------------------------------

/// Most events one [`mpl_vm_router_drain`] returns (`CANVAS.md` §7.1).
pub const MPL_VM_ROUTER_MAX_EVENTS: usize = MAX_EVENTS_PER_FRAME;
/// Most segments of one `haptic.pattern` record (`CANVAS.md` §9.2).
pub const MPL_VM_HAPTIC_MAX_SEGS: usize = meowpuut_script::limits::HAPTIC_PATTERN_SEGS as usize;

/// POD mirror of a `fx_table` `SynthPatch` record (`CANVAS.md` §9.2, G-16), copied off the
/// VM thread by [`mpl_vm_fx_synth`] and synthesised anywhere by [`mpl_vm_synth_pcm`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MPLVmSynthPatch {
    /// `0` sine, `1` triangle, `2` square, `3` saw, `4` noise.
    pub wave: u8,
    /// Reserved padding; zero.
    pub reserved: [u8; 7],
    /// Start frequency in Hz.
    pub freq: f64,
    /// End frequency in Hz (glide target).
    pub to: f64,
    /// Attack in seconds.
    pub attack: f64,
    /// Decay in seconds.
    pub decay: f64,
    /// Sustain level `0..=1`.
    pub sustain: f64,
    /// Hold in seconds.
    pub hold: f64,
    /// Release in seconds.
    pub release: f64,
    /// Gain `0..=1`.
    pub gain: f64,
    /// Low-pass cutoff in Hz.
    pub cutoff: f64,
    /// Vibrato depth in semitones.
    pub vibrato_depth: f64,
    /// Vibrato rate in Hz.
    pub vibrato_rate: f64,
}

impl From<&SynthPatch> for MPLVmSynthPatch {
    fn from(p: &SynthPatch) -> Self {
        Self {
            wave: p.wave as u8,
            reserved: [0; 7],
            freq: p.freq,
            to: p.to,
            attack: p.attack,
            decay: p.decay,
            sustain: p.sustain,
            hold: p.hold,
            release: p.release,
            gain: p.gain,
            cutoff: p.cutoff,
            vibrato_depth: p.vibrato_depth,
            vibrato_rate: p.vibrato_rate,
        }
    }
}

impl MPLVmSynthPatch {
    /// Parses a host-supplied patch with the same rules as an `ext_table` record; `None` when invalid.
    fn parse(&self) -> Option<SynthPatch> {
        let patch = SynthPatch {
            wave: SynthWave::from_byte(self.wave)?,
            freq: self.freq,
            to: self.to,
            attack: self.attack,
            decay: self.decay,
            sustain: self.sustain,
            hold: self.hold,
            release: self.release,
            gain: self.gain,
            cutoff: self.cutoff,
            vibrato_depth: self.vibrato_depth,
            vibrato_rate: self.vibrato_rate,
            ..SynthPatch::default()
        };
        patch.validate().is_ok().then_some(patch)
    }
}

/// One segment of a `haptic.pattern` record (`CANVAS.md` §9.2, G-15).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MPLVmHapticSeg {
    /// Start time in seconds from the pattern start (`0..=2`, non-decreasing).
    pub at_s: f32,
    /// Duration in seconds (`0` for a tap, `0.01..=0.5` for a buzz).
    pub dur_s: f32,
    /// Strength `0..=1`.
    pub strength: f32,
    /// Sharpness `0..=1`.
    pub sharp: f32,
    /// `0` tap, `1` buzz.
    pub kind: u8,
    /// Reserved padding; zero.
    pub reserved: [u8; 3],
}

/// Copies `fx_table[fx_index]` of `vm`'s module into `*out` when it is a synth record
/// (`MPL_VM_E_ARG` otherwise). VM thread only.
///
/// # Safety
/// `vm` must be NULL or a live handle; `out` NULL or writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_fx_synth(vm: *const MPLVm, fx_index: u32, out: *mut MPLVmSynthPatch) -> i32 {
    // SAFETY: `vm` is NULL or a live handle per contract.
    let Some(vm) = (unsafe { vm.as_ref() }) else {
        return MPL_VM_E_NULL;
    };
    // SAFETY: `out` is NULL or writable per contract.
    let Some(dst) = (unsafe { out.as_mut() }) else {
        return MPL_VM_E_NULL;
    };
    match vm.inner.module().ext.fx_table.get(fx_index as usize) {
        Some(FxEntry::Synth(patch)) if !patch.uses_v2() => {
            *dst = MPLVmSynthPatch::from(patch);
            MPL_VM_OK
        }
        _ => MPL_VM_E_ARG,
    }
}

/// `MPLVmSynthPatch2` (CANVAS-LIMITS G-7): a tag 0 or tag 2 `fx_table` synth record. Starts with
/// `struct_size`, which the host sets to `sizeof(MPLVmSynthPatch2)` before every call.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MPLVmSynthPatch2 {
    /// Must equal `size_of::<MPLVmSynthPatch2>()`.
    pub struct_size: u32,
    /// `0` sine, `1` triangle, `2` square, `3` saw, `4` noise.
    pub wave: u8,
    /// Main-layer filter: `0` low, `1` band, `2` high (`1`/`2` need `q >= 0.5`).
    pub filter: u8,
    /// Reserved padding; zero.
    pub reserved: [u8; 2],
    pub freq: f64,
    pub to: f64,
    pub attack: f64,
    pub decay: f64,
    pub sustain: f64,
    pub hold: f64,
    pub release: f64,
    pub gain: f64,
    pub cutoff: f64,
    pub vibrato_depth: f64,
    pub vibrato_rate: f64,
    /// `0` = legacy one-pole low-pass; `0.5..=12` = state-variable filter at `cutoff`.
    pub q: f64,
    /// Noise-layer volume `0..=1`.
    pub noise: f64,
    /// Noise-layer band-pass centre in Hz (`100..=12000`).
    pub noise_center: f64,
    /// Noise-layer band-pass Q (`0.5..=12`).
    pub noise_q: f64,
    /// Noise-layer decay time constant in seconds (`0.002..=1`).
    pub noise_decay: f64,
}

impl From<&SynthPatch> for MPLVmSynthPatch2 {
    fn from(p: &SynthPatch) -> Self {
        Self {
            struct_size: size_of::<Self>() as u32,
            wave: p.wave as u8,
            filter: p.filter as u8,
            reserved: [0; 2],
            freq: p.freq,
            to: p.to,
            attack: p.attack,
            decay: p.decay,
            sustain: p.sustain,
            hold: p.hold,
            release: p.release,
            gain: p.gain,
            cutoff: p.cutoff,
            vibrato_depth: p.vibrato_depth,
            vibrato_rate: p.vibrato_rate,
            q: p.q,
            noise: p.noise,
            noise_center: p.noise_center,
            noise_q: p.noise_q,
            noise_decay: p.noise_decay,
        }
    }
}

impl MPLVmSynthPatch2 {
    /// Parses a host-supplied patch with the rules of an `ext_table` record; `None` when invalid.
    fn parse(&self) -> Option<SynthPatch> {
        if self.struct_size as usize != size_of::<Self>() {
            return None;
        }
        let patch = SynthPatch {
            wave: SynthWave::from_byte(self.wave)?,
            filter: SynthFilter::from_byte(self.filter)?,
            freq: self.freq,
            to: self.to,
            attack: self.attack,
            decay: self.decay,
            sustain: self.sustain,
            hold: self.hold,
            release: self.release,
            gain: self.gain,
            cutoff: self.cutoff,
            vibrato_depth: self.vibrato_depth,
            vibrato_rate: self.vibrato_rate,
            q: self.q,
            noise: self.noise,
            noise_center: self.noise_center,
            noise_q: self.noise_q,
            noise_decay: self.noise_decay,
        };
        patch.validate().is_ok().then_some(patch)
    }
}

/// [`mpl_vm_fx_synth`] for any synth record (tag 0 or 2). `out->struct_size` must be
/// `sizeof(MPLVmSynthPatch2)` on entry. VM thread only.
///
/// # Safety
/// `vm` NULL or live; `out` NULL or writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_fx_synth2(vm: *const MPLVm, fx_index: u32, out: *mut MPLVmSynthPatch2) -> i32 {
    // SAFETY: `vm` is NULL or a live handle per contract.
    let Some(vm) = (unsafe { vm.as_ref() }) else {
        return MPL_VM_E_NULL;
    };
    // SAFETY: `out` is NULL or writable per contract.
    let Some(dst) = (unsafe { out.as_mut() }) else {
        return MPL_VM_E_NULL;
    };
    if dst.struct_size as usize != size_of::<MPLVmSynthPatch2>() {
        return MPL_VM_E_ARG;
    }
    match vm.inner.module().ext.fx_table.get(fx_index as usize) {
        Some(FxEntry::Synth(patch)) => {
            *dst = MPLVmSynthPatch2::from(patch);
            MPL_VM_OK
        }
        _ => MPL_VM_E_ARG,
    }
}

/// [`mpl_vm_synth_pcm`] for an `MPLVmSynthPatch2` with the per-call LFSR `seed` (`0..=15`;
/// `MPL_VM_E_ARG` above). A patch with no noise source ignores the seed, so a host keys its PCM
/// cache on the seed only when `wave == noise || noise > 0`. Any thread.
///
/// # Safety
/// As [`mpl_vm_synth_pcm`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_synth_pcm2(
    patch: *const MPLVmSynthPatch2,
    semitone: i32,
    seed: u32,
    out: *mut i16,
    cap_samples: usize,
    out_samples: *mut usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `patch` is NULL or readable per contract.
        let Some(c_patch) = (unsafe { patch.as_ref() }) else {
            write_len(out_samples, 0);
            return MPL_VM_E_NULL;
        };
        if out_samples.is_null() {
            return MPL_VM_E_NULL;
        }
        let Some(patch) = c_patch.parse() else {
            write_len(out_samples, 0);
            return MPL_VM_E_ARG;
        };
        if seed > u32::from(FX_MAX_SEED) {
            write_len(out_samples, 0);
            return MPL_VM_E_ARG;
        }
        // SAFETY: forwarded caller contract for `out`, `cap_samples` and `out_samples`.
        unsafe { write_pcm(&patch, semitone, seed as u8, out, cap_samples, out_samples) }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// Synthesizes `*patch` exactly as [`mpl_fx_pcm`] does its record: deterministic 48 kHz
/// mono s16 PCM, `*out_samples` = samples needed (also on `MPL_VM_E_BUFFER`). A patch
/// outside the `ext_table` ranges is `MPL_VM_E_ARG`. Any thread.
///
/// # Safety
/// `patch` NULL or readable; `out` (when non-NULL) writable for `cap_samples` `i16`s;
/// `out_samples` NULL or writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_synth_pcm(
    patch: *const MPLVmSynthPatch,
    semitone: i32,
    out: *mut i16,
    cap_samples: usize,
    out_samples: *mut usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `patch` is NULL or readable per contract.
        let Some(c_patch) = (unsafe { patch.as_ref() }) else {
            write_len(out_samples, 0);
            return MPL_VM_E_NULL;
        };
        if out_samples.is_null() {
            return MPL_VM_E_NULL;
        }
        let Some(patch) = c_patch.parse() else {
            write_len(out_samples, 0);
            return MPL_VM_E_ARG;
        };
        // SAFETY: forwarded caller contract for `out`, `cap_samples` and `out_samples`.
        unsafe { write_pcm(&patch, semitone, 0, out, cap_samples, out_samples) }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// Copies the segments of `fx_table[fx_index]` (a haptic record; `MPL_VM_E_ARG` otherwise)
/// into `out[0..*n]`; `*n` is the segment count (also on `MPL_VM_E_BUFFER`; a `cap` of
/// `MPL_VM_HAPTIC_MAX_SEGS` always fits). VM thread only.
///
/// # Safety
/// `vm` NULL or live; `out` (when non-NULL) writable for `cap` segments; `n` NULL or writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_fx_haptic(
    vm: *const MPLVm,
    fx_index: u32,
    out: *mut MPLVmHapticSeg,
    cap: usize,
    n: *mut usize,
) -> i32 {
    // SAFETY: `vm` is NULL or a live handle per contract.
    let Some(vm) = (unsafe { vm.as_ref() }) else {
        write_len(n, 0);
        return MPL_VM_E_NULL;
    };
    if n.is_null() {
        return MPL_VM_E_NULL;
    }
    let Some(FxEntry::Haptic(pattern)) = vm.inner.module().ext.fx_table.get(fx_index as usize) else {
        write_len(n, 0);
        return MPL_VM_E_ARG;
    };
    let segs = &pattern.segs;
    write_len(n, segs.len());
    if out.is_null() || cap < segs.len() {
        return MPL_VM_E_BUFFER;
    }
    for (i, seg) in segs.iter().enumerate() {
        let c_seg = MPLVmHapticSeg {
            at_s: seg.at,
            dur_s: seg.dur,
            strength: seg.strength,
            sharp: seg.sharp,
            kind: seg.kind as u8,
            reserved: [0; 3],
        };
        // SAFETY: `i < segs.len() <= cap`, inside the caller's writable array.
        unsafe { out.wrapping_add(i).write(c_seg) };
    }
    MPL_VM_OK
}

/// Writes program sprite `idx` (`ext_table` sprite table, `L§9.4`) as straight-alpha sRGB
/// `RGBA8`, row-major, resolved with the VM's current kit colours (`MPLVmEnv.kit_rgba`);
/// transparent cells are `0,0,0,0`. `*w`/`*h` are the sprite size (also on
/// `MPL_VM_E_BUFFER`, when `cap < w * h * 4` or `rgba_out` is NULL; 0 on `MPL_VM_E_ARG` for an
/// index past the table, which a module without sprites has none of). Hosts upload each sprite
/// once per kit (nearest sampling) and again after `mpl_vm_set_env` changes the kit. VM thread only.
///
/// # Safety
/// `vm` NULL or live; `rgba_out` (when non-NULL) writable for `cap` bytes; `w`/`h` writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_sprite(
    vm: *const MPLVm,
    idx: u32,
    rgba_out: *mut u8,
    cap: usize,
    w: *mut u16,
    h: *mut u16,
) -> i32 {
    // SAFETY: `vm` is NULL or a live handle per contract.
    let Some(vm) = (unsafe { vm.as_ref() }) else {
        return MPL_VM_E_NULL;
    };
    if w.is_null() || h.is_null() {
        return MPL_VM_E_NULL;
    }
    let sprite = vm.inner.module().ext.sprites.get(idx as usize);
    let (sw, sh) = sprite.map_or((0, 0), |s| (u16::from(s.w), u16::from(s.h)));
    // SAFETY: `w` and `h` are non-null and writable per contract.
    unsafe {
        *w = sw;
        *h = sh;
    }
    let Some(sprite) = sprite else {
        return MPL_VM_E_ARG;
    };
    let need = sprite.rgba_len();
    if rgba_out.is_null() || cap < need {
        return MPL_VM_E_BUFFER;
    }
    // SAFETY: `rgba_out` is writable for `cap >= need` bytes per contract.
    let out = unsafe { std::slice::from_raw_parts_mut(rgba_out, need) };
    sprite.write_rgba(&vm.inner.env().kit_colors, out);
    MPL_VM_OK
}

/// The source of the cart's shader `idx` (the `shader_id` of its `SHADE` and `SHADE_RECT` ops) for
/// `target` (`0` MSL, `1` AGSL, `2` GLSL ES 3.00; the `SHADER_DEF` dialects), read once when the program
/// starts. `*len` is the UTF-8 length; the text is not NUL-terminated and lives as long as `vm`.
/// NULL when there is no such shader or target. Hosts load these for the built-in carts only:
/// the flicker limiter cannot see what a shader paints, so an imported cart's shader must not reach the screen.
///
/// # Safety
/// `vm` must be NULL or a live handle; `len` must be NULL or writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_shader(vm: *const MPLVm, idx: u32, target: u32, len: *mut usize) -> *const u8 {
    // SAFETY: `vm` is NULL or a live handle and `len` NULL or writable per contract.
    let (Some(vm), Some(len)) = (unsafe { vm.as_ref() }, unsafe { len.as_mut() }) else {
        return ptr::null();
    };
    let source = vm.shaders.get(idx as usize).zip(Target::ALL.get(target as usize)).map(|(s, t)| s.source(*t));
    *len = source.map_or(0, str::len);
    source.map_or(ptr::null(), str::as_ptr)
}

/// Core's touch router (`CANVAS.md` §7.1, §7.3) for hosts: ≤ 5 pointers, `press` before
/// `touch(down)`, `touch(up|cancel)` before `release`, one coalesced `move` per finger.
pub struct MPLVmRouter {
    inner: TouchRouter,
}

/// Converts one routed event into the [`mpl_vm_step`] input struct.
fn event_to_c(ev: VmEvent) -> MPLVmEvent {
    let base = MPLVmEvent { struct_size: size_of::<MPLVmEvent>() as u32, ..MPLVmEvent::default() };
    match ev {
        VmEvent::Press { pad, touch_id, x, y } => MPLVmEvent { kind: 4, pad_index: pad, touch_id, x, y, ..base },
        VmEvent::Release { pad, touch_id, x, y } => MPLVmEvent { kind: 5, pad_index: pad, touch_id, x, y, ..base },
        VmEvent::Touch { id, phase, x, y } => MPLVmEvent { kind: 6, touch_id: id, phase, x, y, ..base },
        other => unreachable!("the touch router emitted a lifecycle event {other:?}"),
    }
}

/// Creates a router for `pad_layout` (`0` none, `1` one, `2` two, `3` keys); NULL for any
/// other value. Free with [`mpl_vm_router_destroy`].
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn mpl_vm_router_create(pad_layout: u8) -> *mut MPLVmRouter {
    match PadLayout::from_u8(pad_layout) {
        Some(layout) => Box::into_raw(Box::new(MPLVmRouter { inner: TouchRouter::new(layout) })),
        None => ptr::null_mut(),
    }
}

/// Destroys a router. NULL is a no-op.
///
/// # Safety
/// `r` must be NULL or a live router from [`mpl_vm_router_create`], destroyed once.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_router_destroy(r: *mut MPLVmRouter) {
    if !r.is_null() {
        // SAFETY: `r` came from `Box::into_raw` in `mpl_vm_router_create` and is freed once.
        drop(unsafe { Box::from_raw(r) });
    }
}

/// A pointer went down at canvas `(x, y)` (logical units; quantised to the router's unit, 4 by default). Returns its
/// touch slot `0..=4`, or `-1` when five pointers are already down (or `r` is NULL). A second
/// `down` for a live `id` returns its slot again.
///
/// # Safety
/// `r` must be NULL or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_router_down(r: *mut MPLVmRouter, id: u64, x: f32, y: f32) -> i32 {
    // SAFETY: `r` is NULL or a live router per contract.
    let Some(r) = (unsafe { r.as_mut() }) else {
        return -1;
    };
    r.inner.pointer_down(id, f64::from(x), f64::from(y)).map_or(-1, i32::from)
}

/// Pointer `id` moved (coalesced to the last position per drain). Unknown ids are ignored.
///
/// # Safety
/// `r` must be NULL or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_router_move(r: *mut MPLVmRouter, id: u64, x: f32, y: f32) {
    // SAFETY: `r` is NULL or a live router per contract.
    if let Some(r) = unsafe { r.as_mut() } {
        r.inner.pointer_move(id, f64::from(x), f64::from(y));
    }
}

/// Pointer `id` lifted at `(x, y)`: `touch(up)` then `release`. Unknown ids are ignored.
///
/// # Safety
/// `r` must be NULL or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_router_up(r: *mut MPLVmRouter, id: u64, x: f32, y: f32) {
    // SAFETY: `r` is NULL or a live router per contract.
    if let Some(r) = unsafe { r.as_mut() } {
        r.inner.pointer_up(id, f64::from(x), f64::from(y));
    }
}

/// Sets the router's coordinate grid: `1` (`keyboard.canvas`, `C§5.3` has no typing) or `4` (every other
/// host and the default). Call it before the first `down`. Returns `MPL_VM_OK`, or `MPL_VM_E_ARG` for any
/// other `unit` and `MPL_VM_E_NULL` for a NULL `r`.
///
/// # Safety
/// `r` must be NULL or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_router_set_unit(r: *mut MPLVmRouter, unit: u8) -> i32 {
    // SAFETY: `r` is NULL or a live router per contract.
    let Some(r) = (unsafe { r.as_mut() }) else {
        return MPL_VM_E_NULL;
    };
    match unit {
        1 => r.inner.set_unit(TouchUnit::One),
        4 => r.inner.set_unit(TouchUnit::Four),
        _ => return MPL_VM_E_ARG,
    }
    MPL_VM_OK
}

/// JNI: `NativeEngine.mplVmRouterSetUnit(router: Long, unit: Int): Int` — [`mpl_vm_router_set_unit`].
///
/// # Safety
/// `router` is 0 or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmRouterSetUnit(
    _env: JniEnv,
    _cls: JObject,
    router: i64,
    unit: i32,
) -> i32 {
    // SAFETY: forwarded caller contract.
    u8::try_from(unit).map_or(MPL_VM_E_ARG, |u| unsafe { mpl_vm_router_set_unit(router as usize as *mut MPLVmRouter, u) })
}

/// Pointer `id` reports pressure `force` (`0..=1`, quantised to `1/16`; non-finite is `0`). Unknown ids
/// are ignored. The first call marks the device as pressure-capable (`touch.hasForce`) for this router.
/// Pressure is latched state, not an event: hand it to the VM with [`mpl_vm_router_forces`] and
/// `MPLVmEnv::force_q` / `has_force`.
///
/// # Safety
/// `r` must be NULL or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_router_force(r: *mut MPLVmRouter, id: u64, force: f32) {
    // SAFETY: `r` is NULL or a live router per contract.
    if let Some(r) = unsafe { r.as_mut() } {
        r.inner.pointer_force(id, f64::from(force));
    }
}

/// Writes the router's latched pressure of touch slots `0..5` (`1/16` steps, `0` for lifted
/// pointers) into `out_q` and returns `1` once any pointer reported pressure, else `0` (also for a
/// NULL `r`, which leaves `out_q` untouched). Copy both into `MPLVmEnv::force_q` / `has_force`.
///
/// # Safety
/// `r` NULL or live; `out_q` NULL or writable for 5 bytes.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_router_forces(r: *const MPLVmRouter, out_q: *mut u8) -> u8 {
    // SAFETY: `r` is NULL or a live router per contract.
    let Some(r) = (unsafe { r.as_ref() }) else {
        return 0;
    };
    let (q, has) = r.inner.forces();
    if !out_q.is_null() {
        // SAFETY: `out_q` is writable for `MAX_TOUCHES` (5) bytes per contract.
        unsafe { ptr::copy_nonoverlapping(q.as_ptr(), out_q, q.len()) };
    }
    u8::from(has)
}

/// The OS cancelled pointer `id`: `touch(cancel)` then `release` at its last position.
///
/// # Safety
/// `r` must be NULL or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_router_cancel(r: *mut MPLVmRouter, id: u64) {
    // SAFETY: `r` is NULL or a live router per contract.
    if let Some(r) = unsafe { r.as_mut() } {
        r.inner.pointer_cancel(id);
    }
}

/// Cancels every live pointer in slot order (canvas left, keyboard hidden, focus lost).
///
/// # Safety
/// `r` must be NULL or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_router_cancel_all(r: *mut MPLVmRouter) {
    // SAFETY: `r` is NULL or a live router per contract.
    if let Some(r) = unsafe { r.as_mut() } {
        r.inner.cancel_all();
    }
}

/// Moves this frame's events (≤ `MPL_VM_ROUTER_MAX_EVENTS`) into `out` in the order
/// [`mpl_vm_step`] must receive them and returns their count. Deferred `down`/`up`/`cancel`/
/// `press`/`release` carry over to the next drain; only surplus `move`s are dropped.
/// `cap < MPL_VM_ROUTER_MAX_EVENTS` (or a NULL `r`/`out`) drains nothing and returns 0.
///
/// # Safety
/// `r` NULL or live; `out` (when non-NULL) writable for `cap` events.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_router_drain(r: *mut MPLVmRouter, out: *mut MPLVmEvent, cap: usize) -> usize {
    // SAFETY: `r` is NULL or a live router per contract.
    let Some(r) = (unsafe { r.as_mut() }) else {
        return 0;
    };
    if out.is_null() || cap < MPL_VM_ROUTER_MAX_EVENTS {
        return 0;
    }
    let events = r.inner.drain_frame();
    for (i, ev) in events.iter().enumerate() {
        // SAFETY: `i < events.len() <= MPL_VM_ROUTER_MAX_EVENTS <= cap`, inside the caller's array.
        unsafe { out.wrapping_add(i).write(event_to_c(*ev)) };
    }
    events.len()
}

/// The pad under canvas `(x, y)` for `pad_layout` (Core's `PadLayout::at` after the router's
/// 4-unit quantisation (a router left at its default unit), so it agrees with the pad a `down` presses), or `-1` for no pad or an
/// unknown layout. Any thread.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn mpl_vm_pad_at(pad_layout: u8, x: f32, y: f32) -> i32 {
    PadLayout::from_u8(pad_layout).map_or(-1, |layout| layout.at(quantize_unit(f64::from(x), TouchUnit::Four), quantize_unit(f64::from(y), TouchUnit::Four)))
}

// ---------------------------------------------------------------------------
// Android `NativeEngine` JNI entrypoints (`com.krysta1ll.meowpuut.android.NativeEngine`)
// ---------------------------------------------------------------------------

pub(crate) type JniEnv = *const *const *const c_void;
pub(crate) type JObject = *mut c_void;

const JNI_GET_ARRAY_LENGTH: usize = 171;
#[cfg(feature = "script")]
const JNI_SET_OBJECT_ARRAY_ELEMENT: usize = 174;
const JNI_NEW_BYTE_ARRAY: usize = 176;
const JNI_NEW_SHORT_ARRAY: usize = 178;
const JNI_NEW_FLOAT_ARRAY: usize = 181;
const JNI_NEW_DOUBLE_ARRAY: usize = 182;
const JNI_GET_BYTE_ARRAY_REGION: usize = 200;
pub(crate) const JNI_GET_INT_ARRAY_REGION: usize = 203;
const JNI_GET_DOUBLE_ARRAY_REGION: usize = 206;
const JNI_SET_BYTE_ARRAY_REGION: usize = 208;
const JNI_SET_SHORT_ARRAY_REGION: usize = 210;
const JNI_SET_INT_ARRAY_REGION: usize = 211;
const JNI_SET_FLOAT_ARRAY_REGION: usize = 213;
const JNI_SET_DOUBLE_ARRAY_REGION: usize = 214;

#[allow(unsafe_code)]
pub(crate) unsafe fn jni_slot(env: JniEnv, index: usize) -> Option<*const c_void> {
    if env.is_null() {
        return None;
    }
    // SAFETY: `env` is a valid non-null `JNIEnv*` pointing to the `JNINativeInterface*` pointer.
    let table = unsafe { *env };
    if table.is_null() {
        return None;
    }
    // SAFETY: `JNINativeInterface` has >= 230 function pointers per the JNI 1.6 specification.
    let slot = unsafe { table.add(index) };
    // SAFETY: `slot` points to an initialized function pointer inside `JNINativeInterface`.
    let raw = unsafe { *slot };
    (!raw.is_null()).then_some(raw)
}

#[allow(unsafe_code)]
pub(crate) unsafe fn jni_array_len(env: JniEnv, array: JObject) -> Option<usize> {
    if array.is_null() {
        return None;
    }
    // SAFETY: valid `env` and vtable slot index `JNI_GET_ARRAY_LENGTH`.
    let raw = unsafe { jni_slot(env, JNI_GET_ARRAY_LENGTH) }?;
    // SAFETY: slot 171 in `JNINativeInterface` has signature `fn(JNIEnv*, jarray) -> jsize`.
    let f: unsafe extern "system" fn(JniEnv, JObject) -> i32 = unsafe { std::mem::transmute(raw) };
    // SAFETY: `env` and non-null `array` come from the active JNI frame.
    let len = unsafe { f(env, array) };
    usize::try_from(len).ok()
}

#[allow(unsafe_code)]
pub(crate) unsafe fn jni_read_bytes(env: JniEnv, array: JObject, max_len: usize) -> Option<Vec<u8>> {
    // SAFETY: `env` and `array` belong to the caller's JNI frame.
    let len = unsafe { jni_array_len(env, array) }?;
    if len > max_len {
        return None;
    }
    let mut buf = vec![0u8; len];
    if len > 0 {
        // SAFETY: valid `env` and vtable slot index `JNI_GET_BYTE_ARRAY_REGION`.
        let raw = unsafe { jni_slot(env, JNI_GET_BYTE_ARRAY_REGION) }?;
        // SAFETY: slot 200 has signature `fn(JNIEnv*, jbyteArray, jsize, jsize, jbyte*)`.
        let f: unsafe extern "system" fn(JniEnv, JObject, i32, i32, *mut i8) =
            unsafe { std::mem::transmute(raw) };
        // SAFETY: `buf` has exact length `len` (`<= i32::MAX`).
        unsafe { f(env, array, 0, len as i32, buf.as_mut_ptr().cast()) };
    }
    Some(buf)
}

#[allow(unsafe_code)]
unsafe fn jni_write_bytes(env: JniEnv, array: JObject, src: &[u8]) -> bool {
    if src.is_empty() {
        return true;
    }
    let Ok(n) = i32::try_from(src.len()) else {
        return false;
    };
    // SAFETY: valid `env` and vtable slot index `JNI_SET_BYTE_ARRAY_REGION`.
    let Some(raw) = (unsafe { jni_slot(env, JNI_SET_BYTE_ARRAY_REGION) }) else {
        return false;
    };
    // SAFETY: slot 208 has signature `fn(JNIEnv*, jbyteArray, jsize, jsize, const jbyte*)`.
    let f: unsafe extern "system" fn(JniEnv, JObject, i32, i32, *const i8) =
        unsafe { std::mem::transmute(raw) };
    // SAFETY: `array` has verified length >= `n`, and `src` holds `n` readable bytes.
    unsafe { f(env, array, 0, n, src.as_ptr().cast()) };
    true
}

#[allow(unsafe_code)]
pub(crate) unsafe fn jni_write_ints(env: JniEnv, array: JObject, src: &[i32]) {
    if array.is_null() || src.is_empty() {
        return;
    }
    // SAFETY: `env` and non-null `array` belong to the caller's JNI frame.
    let Some(cap) = (unsafe { jni_array_len(env, array) }) else {
        return;
    };
    let n = cap.min(src.len());
    if n == 0 {
        return;
    }
    // SAFETY: valid `env` and vtable slot index `JNI_SET_INT_ARRAY_REGION`.
    let Some(raw) = (unsafe { jni_slot(env, JNI_SET_INT_ARRAY_REGION) }) else {
        return;
    };
    // SAFETY: slot 211 has signature `fn(JNIEnv*, jintArray, jsize, jsize, const jint*)`.
    let f: unsafe extern "system" fn(JniEnv, JObject, i32, i32, *const i32) =
        unsafe { std::mem::transmute(raw) };
    // SAFETY: `n <= cap` and `src` holds at least `n` elements.
    unsafe { f(env, array, 0, n as i32, src.as_ptr()) };
}

/// JNI: `NativeEngine.mplVmCreate(input: ByteArray, host: Int, capsMask: Int, seed: Long, errOut: IntArray?): Long`
///
/// # Safety
/// Valid JNI call frame arguments from Android ART/JVM.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmCreate(
    env: JniEnv,
    _cls: JObject,
    input: JObject,
    host: i32,
    caps_mask: i32,
    seed: i64,
    err_out: JObject,
) -> i64 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: reads `input` from the caller's JNI frame (bounded to 64 KiB).
        let Some(bytes) = (unsafe { jni_read_bytes(env, input, 64 * 1024) }) else {
            // SAFETY: writes `[MPL_VM_E_ARG]` if `err_out` is non-null.
            unsafe { jni_write_ints(env, err_out, &[MPL_VM_E_ARG]) };
            return 0;
        };
        let mut err = MPL_VM_OK;
        // SAFETY: `bytes` is a live Rust slice; `err` is stack-local.
        let handle = unsafe {
            mpl_vm_create(
                bytes.as_ptr(),
                bytes.len(),
                host as u32,
                caps_mask as u32,
                seed as u64,
                ptr::null(),
                &mut err,
            )
        };
        // SAFETY: writes creation status code if `err_out` is non-null.
        unsafe { jni_write_ints(env, err_out, &[err]) };
        handle as usize as i64
    }))
    .unwrap_or(0)
}

/// Stores a new `byte[]` copy of `bytes` at index 0 of the `Array<ByteArray?>`
/// `out` when it is non-null and non-empty (diagnostics out-parameter).
#[cfg(feature = "script")]
#[allow(unsafe_code)]
pub(crate) unsafe fn jni_put_first_bytes(env: JniEnv, out: JObject, bytes: &[u8]) {
    // SAFETY: `out` is NULL or belongs to the caller's JNI frame.
    if out.is_null() || !unsafe { jni_array_len(env, out) }.is_some_and(|n| n > 0) {
        return;
    }
    // SAFETY: `env` is valid; `bytes` are copied into a new Java array.
    let arr = unsafe { jni_new_byte_array(env, bytes) };
    // SAFETY: valid `env` and vtable slot index `JNI_SET_OBJECT_ARRAY_ELEMENT`.
    if let Some(raw) = unsafe { jni_slot(env, JNI_SET_OBJECT_ARRAY_ELEMENT) } {
        // SAFETY: slot 174 has signature `fn(JNIEnv*, jobjectArray, jsize, jobject)`.
        let set: unsafe extern "system" fn(JniEnv, JObject, i32, JObject) = unsafe { std::mem::transmute(raw) };
        // SAFETY: `out` has at least one element of type `byte[]`.
        unsafe { set(env, out, 0, arr) };
    }
}

#[allow(unsafe_code)]
pub(crate) unsafe fn jni_new_byte_array(env: JniEnv, src: &[u8]) -> JObject {
    let Ok(n) = i32::try_from(src.len()) else {
        return ptr::null_mut();
    };
    // SAFETY: valid `env` and vtable slot index `JNI_NEW_BYTE_ARRAY`.
    let Some(raw_new) = (unsafe { jni_slot(env, JNI_NEW_BYTE_ARRAY) }) else {
        return ptr::null_mut();
    };
    // SAFETY: slot 176 has signature `fn(JNIEnv*, jsize) -> jbyteArray`.
    let new_arr: unsafe extern "system" fn(JniEnv, i32) -> JObject = unsafe { std::mem::transmute(raw_new) };
    // SAFETY: allocates a new `jbyteArray` of `n` bytes.
    let out = unsafe { new_arr(env, n) };
    if !out.is_null() {
        // SAFETY: copies `n` bytes into freshly allocated `out`.
        let _ = unsafe { jni_write_bytes(env, out, src) };
    }
    out
}

/// JNI: `NativeEngine.mplVmCreateFromSource(source: ByteArray, capsMask: Int, seed: Long, errOut: IntArray?, diagOut: Array<ByteArray?>?): Long`
///
/// `keyboard.canvas` source → `mpl_vm_create_from_source`. When `diagOut` is
/// non-null and non-empty, element 0 receives the diagnostics JSON as UTF-8
/// bytes (null for a non-UTF-8 input).
///
/// # Safety
/// Valid JNI call frame arguments from Android ART/JVM.
#[cfg(feature = "script")]
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmCreateFromSource(
    env: JniEnv,
    _cls: JObject,
    source: JObject,
    caps_mask: i32,
    seed: i64,
    err_out: JObject,
    diag_out: JObject,
) -> i64 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: reads `source` from the caller's JNI frame; the front end enforces the size limit.
        let Some(bytes) = (unsafe { jni_read_bytes(env, source, i32::MAX as usize) }) else {
            // SAFETY: writes `[MPL_VM_E_ARG]` if `err_out` is non-null.
            unsafe { jni_write_ints(env, err_out, &[MPL_VM_E_ARG]) };
            return 0;
        };
        let mut err = MPL_VM_OK;
        let mut diag: *mut c_char = ptr::null_mut();
        // SAFETY: `bytes` is a live Rust slice; `err` and `diag` are stack-local.
        let handle = unsafe {
            mpl_vm_create_from_source(bytes.as_ptr(), bytes.len(), caps_mask as u32, seed as u64, ptr::null(), &mut err, &mut diag)
        };
        // SAFETY: writes the creation status code if `err_out` is non-null.
        unsafe { jni_write_ints(env, err_out, &[err]) };
        // SAFETY: `diag` is NULL or from `write_diag`; `diag_out` belongs to the caller's JNI frame.
        unsafe { jni_put_diag(env, diag_out, diag) };
        handle as usize as i64
    }))
    .unwrap_or(0)
}

/// Frees `diag` (NULL or a `write_diag` JSON) and, when `diag_out` is a
/// non-empty `Array<ByteArray?>`, stores its UTF-8 bytes in element 0.
///
/// # Safety
/// `env` and `diag_out` belong to the active JNI frame; `diag` is NULL or
/// came from `CString::into_raw` and is not used afterwards.
#[cfg(feature = "script")]
#[allow(unsafe_code)]
unsafe fn jni_put_diag(env: JniEnv, diag_out: JObject, diag: *mut c_char) {
    if diag.is_null() {
        return;
    }
    // SAFETY: `diag` came from `CString::into_raw` in `write_diag` and is freed once here.
    let json = unsafe { CString::from_raw(diag) };
    // SAFETY: `diag_out` belongs to the caller's JNI frame.
    if unsafe { jni_array_len(env, diag_out) }.is_some_and(|n| n > 0) {
        // SAFETY: `env` is valid; `json` bytes are copied into a new Java array.
        let arr = unsafe { jni_new_byte_array(env, json.as_bytes()) };
        // SAFETY: valid `env` and vtable slot index `JNI_SET_OBJECT_ARRAY_ELEMENT`.
        if let Some(raw) = unsafe { jni_slot(env, JNI_SET_OBJECT_ARRAY_ELEMENT) } {
            // SAFETY: slot 174 has signature `fn(JNIEnv*, jobjectArray, jsize, jobject)`.
            let set: unsafe extern "system" fn(JniEnv, JObject, i32, JObject) =
                unsafe { std::mem::transmute(raw) };
            // SAFETY: `diag_out` has at least one element of type `byte[]`.
            unsafe { set(env, diag_out, 0, arr) };
        }
    }
}

/// JNI: `NativeEngine.mplVmDestroy(handle: Long)`
///
/// # Safety
/// `handle` must be `0` or a live pointer returned by `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmDestroy(
    _env: JniEnv,
    _cls: JObject,
    handle: i64,
) {
    // SAFETY: `0` maps to NULL (no-op); non-zero handle came from `mplVmCreate`.
    unsafe { mpl_vm_destroy(handle as usize as *mut MPLVm) };
}

/// JNI: `NativeEngine.mplVmLoadSave(handle: Long, blob: ByteArray): Int`
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmLoadSave(
    env: JniEnv,
    _cls: JObject,
    handle: i64,
    blob: JObject,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if handle == 0 || blob.is_null() {
            return MPL_VM_E_NULL;
        }
        // SAFETY: reads `blob` bounded to the largest `MSV1` blob (`8 + 256 * 8 = 2056` bytes).
        let Some(bytes) = (unsafe { jni_read_bytes(env, blob, MAX_SAVE_BLOB_BYTES) }) else {
            return MPL_VM_E_SAVE;
        };
        // SAFETY: `handle` is live per JNI caller contract and `bytes` is a valid slice.
        unsafe { mpl_vm_load_save(handle as usize as *mut MPLVm, bytes.as_ptr(), bytes.len()) }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// JNI: `NativeEngine.mplVmReadSave(handle: Long): ByteArray?`
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmReadSave(
    env: JniEnv,
    _cls: JObject,
    handle: i64,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        if handle == 0 {
            return ptr::null_mut();
        }
        let mut buf = [0u8; meowpuut_script::mbc::vm::MAX_SAVE_BLOB_BYTES];
        let mut len = 0usize;
        // SAFETY: `buf` is `MAX_SAVE_BLOB_BYTES` writable bytes on stack.
        let rc = unsafe {
            mpl_vm_read_save(handle as usize as *mut MPLVm, buf.as_mut_ptr(), buf.len(), &mut len)
        };
        if rc != MPL_VM_OK {
            return ptr::null_mut();
        }
        // SAFETY: `env` is valid; copies `len` (`<= MAX_SAVE_BLOB_BYTES`) bytes into a new Java array.
        unsafe { jni_new_byte_array(env, &buf[..len]) }
    }))
    .unwrap_or(ptr::null_mut())
}

/// JNI: `NativeEngine.mplVmSave(handle: Long, key: ByteArray): ByteArray?`
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmSave(
    env: JniEnv,
    _cls: JObject,
    handle: i64,
    key: JObject,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        if handle == 0 || key.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: reads 32-byte key from JNI byte array.
        let Some(key_vec) = (unsafe { jni_read_bytes(env, key, 32) }) else {
            return ptr::null_mut();
        };
        if key_vec.len() != 32 {
            return ptr::null_mut();
        }
        let mut buf = [0u8; MSB1_MAX_BYTES];
        let mut len = 0usize;
        // SAFETY: `buf` is `MSB1_MAX_BYTES` writable bytes on stack; `key_vec` has 32 bytes.
        let rc = unsafe {
            mpl_vm_save(
                handle as usize as *mut MPLVm,
                key_vec.as_ptr(),
                buf.as_mut_ptr(),
                buf.len(),
                &mut len,
            )
        };
        if rc != MPL_VM_OK {
            return ptr::null_mut();
        }
        // SAFETY: `env` is valid; copies `len` (`<= MSB1_MAX_BYTES`) bytes into a new Java array.
        unsafe { jni_new_byte_array(env, &buf[..len]) }
    }))
    .unwrap_or(ptr::null_mut())
}

/// JNI: `NativeEngine.mplVmLoad(handle: Long, key: ByteArray, blob: ByteArray): Int`
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmLoad(
    env: JniEnv,
    _cls: JObject,
    handle: i64,
    key: JObject,
    blob: JObject,
) -> i32 {
    // SAFETY: the caller's contract is this function's.
    unsafe { jni_load_msb1(env, handle, key, blob, mpl_vm_load) }
}

/// JNI: `NativeEngine.mplVmLoadUpdate(handle: Long, key: ByteArray, blob: ByteArray): Int` — [`mpl_vm_load_update`],
/// for the carts the app ships only.
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmLoadUpdate(
    env: JniEnv,
    _cls: JObject,
    handle: i64,
    key: JObject,
    blob: JObject,
) -> i32 {
    // SAFETY: the caller's contract is this function's.
    unsafe { jni_load_msb1(env, handle, key, blob, mpl_vm_load_update) }
}

/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`; `load` is one of the two C entry points above.
#[allow(unsafe_code)]
unsafe fn jni_load_msb1(
    env: JniEnv,
    handle: i64,
    key: JObject,
    blob: JObject,
    load: unsafe extern "C" fn(*mut MPLVm, *const u8, *const u8, usize) -> i32,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if handle == 0 || key.is_null() || blob.is_null() {
            return MPL_VM_E_NULL;
        }
        // SAFETY: reads 32-byte key from JNI byte array.
        let Some(key_vec) = (unsafe { jni_read_bytes(env, key, 32) }) else {
            return MPL_VM_E_ARG;
        };
        if key_vec.len() != 32 {
            return MPL_VM_E_ARG;
        }
        // An over-sized blob still resets the VM's save to its declared defaults, as an empty one does.
        // SAFETY: reads `blob` bounded to `MSB1_MAX_BYTES`.
        let bytes = unsafe { jni_read_bytes(env, blob, MSB1_MAX_BYTES) }.unwrap_or_default();
        // SAFETY: `handle` is live; `key_vec` has 32 bytes; `bytes` is a valid slice.
        unsafe { load(handle as usize as *mut MPLVm, key_vec.as_ptr(), bytes.as_ptr(), bytes.len()) }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// JNI: `NativeEngine.mplVmShader(handle: Long, idx: Int, target: Int): ByteArray?` — [`mpl_vm_shader`]'s text as
/// UTF-8; null past the last shader. For the carts the app ships only.
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmShader(
    env: JniEnv,
    _cls: JObject,
    handle: i64,
    idx: i32,
    target: i32,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        let mut len = 0usize;
        // SAFETY: `handle` is 0 or a live handle; `len` is stack-local.
        let text = unsafe { mpl_vm_shader(handle as usize as *const MPLVm, idx as u32, target as u32, &mut len) };
        if text.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: `text` is `len` bytes owned by the live VM; they are copied into a new Java array.
        unsafe { jni_new_byte_array(env, std::slice::from_raw_parts(text, len)) }
    }))
    .unwrap_or(ptr::null_mut())
}

/// Day of the year (`1..=366`) and ISO weekday (`1..=7`, Monday = `1`) of a Gregorian date, as `MPLVmEnv` takes
/// them. `(0, 0)` for a month that does not exist, which `mpl_vm_set_env` refuses with the month itself.
fn day_of_year_and_iso_weekday(year: u16, month: u8, day: u8) -> (u16, u8) {
    const DAYS_BEFORE_MONTH: [u16; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let Some(&before) = usize::from(month).checked_sub(1).and_then(|m| DAYS_BEFORE_MONTH.get(m)) else { return (0, 0) };
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let day_of_year = before + u16::from(day) + u16::from(leap && month > 2);
    // 1 January of year 1 was a Monday.
    let past = i32::from(year) - 1;
    let days = past * 365 + past.div_euclid(4) - past.div_euclid(100) + past.div_euclid(400) + i32::from(day_of_year) - 1;
    (day_of_year, days.rem_euclid(7) as u8 + 1)
}

/// JNI: `NativeEngine.mplVmSetEnv(handle: Long, boxW: Double, boxH: Double, rate: Double, packedFlags: Int, clockHm: Int, dateYmd: Int, kitRgba: IntArray?, kitRadius: Double, kitStroke: Double, padsMask: Int, touchesXY: DoubleArray?): Int`
///
/// `touchesXY` is `[down, x, y]` per finger: 12 doubles (fingers 0..3, pre-G-9 hosts) or 15 (finger 4 too).
/// Pressure is not in this call: `mplVmSetForce` sets it and `mplVmSetEnv` keeps the last value.
/// `packedFlags` bits 14..20 are the battery percent + 1 (`1..=101`) and bit 13 says it is charging; a host that
/// sends `0` in bits 14..20 leaves both as they were. A larger number is `MPL_VM_E_ARG`.
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmSetEnv(
    env: JniEnv,
    _cls: JObject,
    handle: i64,
    box_w: f64,
    box_h: f64,
    rate: f64,
    packed_flags: i32,
    clock_hm: i32,
    date_ymd: i32,
    kit_rgba: JObject,
    kit_radius: f64,
    kit_stroke: f64,
    pads_mask: i32,
    touches_xy: JObject,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let vm_ptr = handle as usize as *mut MPLVm;
        // SAFETY: `vm_ptr` is NULL or a live handle from `mplVmCreate`.
        let Some(vm_ref) = (unsafe { vm_ptr.as_ref() }) else {
            return MPL_VM_E_NULL;
        };
        let cur = vm_ref.inner.env();
        let mut kit_u32 = [0u32; 14];
        for (dst, c) in kit_u32.iter_mut().zip(cur.kit_colors.iter()) {
            *dst = meowpuut_script::mbc::flicker::pack_rgba(c[0], c[1], c[2], c[3]);
        }
        if !kit_rgba.is_null() {
            // SAFETY: checks `kit_rgba` length via JNI vtable.
            if let Some(n) = unsafe { jni_array_len(env, kit_rgba) } {
                if n >= 14 {
                    let mut raw_ints = [0i32; 14];
                    // SAFETY: resolves `GetIntArrayRegion` (slot 203).
                    if let Some(raw_fn) = unsafe { jni_slot(env, JNI_GET_INT_ARRAY_REGION) } {
                        // SAFETY: slot 203 has signature `fn(JNIEnv*, jintArray, jsize, jsize, jint*)`.
                        let f: unsafe extern "system" fn(JniEnv, JObject, i32, i32, *mut i32) =
                            unsafe { std::mem::transmute(raw_fn) };
                        // SAFETY: `kit_rgba` has >= 14 elements and `raw_ints` holds 14 `i32`s.
                        unsafe { f(env, kit_rgba, 0, 14, raw_ints.as_mut_ptr()) };
                        for (dst, &v) in kit_u32.iter_mut().zip(raw_ints.iter()) {
                            *dst = v as u32;
                        }
                    }
                }
            }
        }

        let flags = packed_flags as u32;
        let sync_pads = u8::from((flags & (1 << 11)) != 0);
        let sync_touches = u8::from((flags & (1 << 12)) != 0);
        let mut pads = [MPLVmPadState::default(); 26];
        if sync_pads != 0 {
            let mask = pads_mask as u32;
            for (i, p) in pads.iter_mut().enumerate() {
                p.down = u8::from((mask & (1u32 << i)) != 0);
            }
        }
        let mut touches = [MPLVmTouchState::default(); 4];
        let mut touch4 = MPLVmTouchState::default();
        if sync_touches != 0 && !touches_xy.is_null() {
            // SAFETY: checks `touches_xy` length via JNI vtable.
            if let Some(n) = unsafe { jni_array_len(env, touches_xy) } {
                // G-9 tail: a 15-double array (`down, x, y` per finger) carries finger 4 too; a
                // pre-G-9 host's 12 doubles leave it up.
                if n >= 12 {
                    let count = if n >= 15 { 15 } else { 12 };
                    let mut vals = [0.0f64; 15];
                    // SAFETY: resolves `GetDoubleArrayRegion` (slot 206).
                    if let Some(raw_fn) = unsafe { jni_slot(env, JNI_GET_DOUBLE_ARRAY_REGION) } {
                        // SAFETY: slot 206 has signature `fn(JNIEnv*, jdoubleArray, jsize, jsize, jdouble*)`.
                        let f: unsafe extern "system" fn(JniEnv, JObject, i32, i32, *mut f64) =
                            unsafe { std::mem::transmute(raw_fn) };
                        // SAFETY: `touches_xy` has >= `count` elements and `vals` holds 15 `f64`s.
                        unsafe { f(env, touches_xy, 0, count as i32, vals.as_mut_ptr()) };
                        for (i, t) in touches.iter_mut().enumerate() {
                            t.down = u8::from(vals[3 * i] != 0.0);
                            t.x = vals[3 * i + 1];
                            t.y = vals[3 * i + 2];
                        }
                        if count == 15 {
                            touch4 = MPLVmTouchState { down: u8::from(vals[12] != 0.0), x: vals[13], y: vals[14], ..Default::default() };
                        }
                    }
                }
            }
        }

        let battery = (flags >> 14) & 0x7F;
        let (battery_level, battery_charging) = match battery {
            0 => (cur.battery_level, cur.battery_charging),
            percent_plus_one => (f64::from(percent_plus_one - 1) / 100.0, flags & (1 << 13) != 0),
        };

        let date_year = ((date_ymd as u32 >> 16) & 0xFFFF) as u16;
        let date_month = ((date_ymd as u32 >> 8) & 0xFF) as u8;
        let date_day = (date_ymd as u32 & 0xFF) as u8;
        let (date_day_of_year, date_weekday) = day_of_year_and_iso_weekday(date_year, date_month, date_day);
        let c_env = MPLVmEnv {
            struct_size: size_of::<MPLVmEnv>() as u32,
            scheme: (flags & 1) as u8,
            reduce_motion: ((flags >> 1) & 1) as u8,
            low_power: ((flags >> 2) & 1) as u8,
            locale: ((flags >> 3) & 3) as u8,
            box_w,
            box_h,
            rate,
            clock_hour: ((clock_hm as u32 >> 8) & 0xFF) as u8,
            clock_minute: (clock_hm as u32 & 0xFF) as u8,
            date_month,
            date_day,
            date_year,
            date_day_of_year,
            date_weekday,
            battery_charging: u8::from(battery_charging),
            pad_layout: ((flags >> 5) & 7) as u8,
            kit_font: ((flags >> 8) & 7) as u8,
            battery_level,
            session_state: cur.session_state,
            session_kind: cur.session_kind,
            session_step: cur.session_step,
            session_steps: cur.session_steps,
            session_minutes: cur.session_minutes,
            session_started_at: cur.session_started_at,
            session_ends_at: cur.session_ends_at,
            kit_rgba: kit_u32,
            kit_radius,
            kit_stroke,
            sync_pads,
            sync_touches,
            sync_gestures: 0,
            reserved: [0; 5],
            pads,
            touches,
            gestures: MPLVmTouchGestures::default(),
            gravity_q: cur.gravity_q,
            motion_on: u8::from(cur.motion_on),
            motion_reserved: [0; 4],
            touch4,
            delta4: [0.0; 2],
            force_q: cur.touch_force_q,
            has_force: u8::from(cur.touch_has_force),
            tail_reserved: [0; 2],
        };
        // SAFETY: `vm_ptr` is a live handle and `c_env` is stack-local.
        unsafe { mpl_vm_set_env(vm_ptr, &c_env) }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// JNI: `NativeEngine.mplVmStep(handle: Long, kind: Int, padIndex: Int, touchId: Int, phase: Int, x: Double, y: Double, outEvents: IntArray?): Int`
///
/// Writes `[status, save_dirty, fuel_used, sfx_count, haptic_count, sfx0..sfx7, hap0..hap7,
/// wake_at_tick_lo, wake_at_tick_hi]` (up to 23 `Int`s, as many as `outEvents` holds) into
/// `outEvents` when non-null.
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmStep(
    env: JniEnv,
    _cls: JObject,
    handle: i64,
    kind: i32,
    pad_index: i32,
    touch_id: i32,
    phase: i32,
    x: f64,
    y: f64,
    out_events: JObject,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if !(0..=6).contains(&kind) {
            return MPL_VM_E_ARG;
        }
        let pad_index = if kind == 4 || kind == 5 {
            let Ok(p) = u8::try_from(pad_index) else {
                return MPL_VM_E_ARG;
            };
            p
        } else {
            0
        };
        let touch_id = if matches!(kind, 4..=6) {
            let Ok(t) = u8::try_from(touch_id) else {
                return MPL_VM_E_ARG;
            };
            t
        } else {
            0
        };
        let phase = if kind == 6 {
            let Ok(p) = u8::try_from(phase) else {
                return MPL_VM_E_ARG;
            };
            p
        } else {
            0
        };
        let ev = MPLVmEvent {
            struct_size: size_of::<MPLVmEvent>() as u32,
            kind: kind as u8,
            phase,
            touch_id,
            pad_index,
            x,
            y,
        };
        let mut step_out = MPLVmStepOut {
            struct_size: size_of::<MPLVmStepOut>() as u32,
            ..MPLVmStepOut::default()
        };
        // SAFETY: `handle` is NULL or a live handle; `ev` and `step_out` are stack-local.
        let rc = unsafe { mpl_vm_step(handle as usize as *mut MPLVm, &ev, 1, &mut step_out) };
        if !out_events.is_null() && (rc == MPL_VM_OK || rc == MPL_VM_OUT_OF_FUEL) {
            let mut packed = [0i32; 23];
            packed[0] = i32::from(step_out.status);
            packed[1] = i32::from(step_out.save_dirty);
            packed[2] = step_out.fuel_used as i32;
            packed[3] = i32::from(step_out.sfx_count);
            packed[4] = i32::from(step_out.haptic_count);
            for i in 0..8 {
                packed[5 + i] = step_out.sfx[i] as i32;
                packed[13 + i] = i32::from(step_out.haptic[i]);
            }
            packed[21] = step_out.wake_at_tick as u32 as i32;
            packed[22] = (step_out.wake_at_tick >> 32) as u32 as i32;
            // `[21..23]` (`wake_at_tick` lo, hi) only reach callers that
            // allocate 23 slots; older 21-slot arrays keep their layout.
            // SAFETY: reads the length of `out_events` via the JNI vtable.
            let n = unsafe { jni_array_len(env, out_events) }.map_or(21, |len| len.min(23));
            // SAFETY: writes `n <= len(out_events)` `jint`s into `out_events`.
            unsafe { jni_write_ints(env, out_events, &packed[..n]) };
        }
        rc
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// JNI: `NativeEngine.mplVmSkipTicks(handle: Long, n: Long): Long` — see [`mpl_vm_skip_ticks`]
/// (`n < 0` skips nothing).
///
/// # Safety
/// `handle` is 0 or from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmSkipTicks(
    _env: JniEnv,
    _cls: JObject,
    handle: i64,
    n: i64,
) -> i64 {
    let n = u64::try_from(n).unwrap_or(0);
    // SAFETY: `handle` is 0 or a live handle from `mplVmCreate`.
    unsafe { mpl_vm_skip_ticks(handle as usize as *mut MPLVm, n) as i64 }
}

/// JNI: `NativeEngine.mplVmRenderView(handle: Long, viewId: Int, mdlOut: ByteArray, lenOut: IntArray?): Int`
///
/// Writes the `MDL1` byte stream into `mdlOut` and returns the byte count (`>= 16`) on
/// success, `-100` on `OutOfFuel`, or a negative `MPL_VM_E_*` code on failure. `lenOut[0]`
/// (when non-null) receives the list length on success and on `MPL_VM_E_BUFFER`, so the host
/// can grow `mdlOut` and render again.
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmRenderView(
    env: JniEnv,
    _cls: JObject,
    handle: i64,
    view_id: i32,
    mdl_out: JObject,
    len_out: JObject,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let vm_ptr = handle as usize as *mut MPLVm;
        // SAFETY: `vm_ptr` is NULL or a live handle from `mplVmCreate`.
        let Some(vm) = (unsafe { vm_ptr.as_mut() }) else {
            return MPL_VM_E_NULL;
        };
        if mdl_out.is_null() {
            return MPL_VM_E_NULL;
        }
        if !(0..=255).contains(&view_id) {
            return MPL_VM_E_ARG;
        }
        // SAFETY: reads capacity of `mdl_out` via JNI vtable.
        let Some(cap) = (unsafe { jni_array_len(env, mdl_out) }) else {
            return MPL_VM_E_ARG;
        };
        match vm.inner.render_view(view_id as u8) {
            Ok(res) => {
                let len = res.mdl.len();
                // SAFETY: `len_out` is null (skipped) or an `int[]` of the caller's frame.
                unsafe { jni_write_ints(env, len_out, &[i32::try_from(len).unwrap_or(i32::MAX)]) };
                if cap < len || len > i32::MAX as usize {
                    return MPL_VM_E_BUFFER;
                }
                // SAFETY: `mdl_out` has verified length `cap >= len`.
                if unsafe { jni_write_bytes(env, mdl_out, res.mdl) } {
                    len as i32
                } else {
                    MPL_VM_E_ARG
                }
            }
            Err(VmTrap::OutOfFuel) => -100,
            Err(VmTrap::BadStringHandle { .. }) => MPL_VM_E_TRAP,
        }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

// --- Mobile host ABI JNI twins (mew-mobile-core-abi) ---

/// A new Java primitive array (`NewXArray` slot `new_slot`, `SetXArrayRegion` slot `set_slot`)
/// holding `src`; null when the JVM cannot allocate it.
///
/// # Safety
/// Valid `env`; `T` is the element type the two slots take (`jshort`, `jfloat`, `jdouble`).
#[allow(unsafe_code)]
unsafe fn jni_new_array<T: Copy>(env: JniEnv, new_slot: usize, set_slot: usize, src: &[T]) -> JObject {
    let Ok(n) = i32::try_from(src.len()) else {
        return ptr::null_mut();
    };
    // SAFETY: valid `env`; `new_slot` is a `NewXArray` index.
    let Some(raw_new) = (unsafe { jni_slot(env, new_slot) }) else {
        return ptr::null_mut();
    };
    // SAFETY: `NewXArray` has signature `fn(JNIEnv*, jsize) -> jarray`.
    let new_arr: unsafe extern "system" fn(JniEnv, i32) -> JObject = unsafe { std::mem::transmute(raw_new) };
    // SAFETY: allocates a new primitive array of `n` elements.
    let arr = unsafe { new_arr(env, n) };
    if arr.is_null() || n == 0 {
        return arr;
    }
    // SAFETY: valid `env`; `set_slot` is the matching `SetXArrayRegion` index.
    let Some(raw_set) = (unsafe { jni_slot(env, set_slot) }) else {
        return ptr::null_mut();
    };
    // SAFETY: `SetXArrayRegion` has signature `fn(JNIEnv*, jarray, jsize, jsize, const T*)`.
    let set: unsafe extern "system" fn(JniEnv, JObject, i32, i32, *const T) = unsafe { std::mem::transmute(raw_set) };
    // SAFETY: `arr` holds exactly `n` elements and `src` provides `n` readable `T`s.
    unsafe { set(env, arr, 0, n, src.as_ptr()) };
    arr
}

/// Reads a `double[]` of exactly `N` elements; `None` for null or another length.
///
/// # Safety
/// Valid `env`; `array` null or a `double[]` of the caller's frame.
#[allow(unsafe_code)]
unsafe fn jni_read_doubles<const N: usize>(env: JniEnv, array: JObject) -> Option<[f64; N]> {
    // SAFETY: `env` and `array` belong to the caller's JNI frame.
    if unsafe { jni_array_len(env, array) }? != N {
        return None;
    }
    // SAFETY: valid `env` and vtable slot index `JNI_GET_DOUBLE_ARRAY_REGION`.
    let raw = unsafe { jni_slot(env, JNI_GET_DOUBLE_ARRAY_REGION) }?;
    // SAFETY: slot 206 has signature `fn(JNIEnv*, jdoubleArray, jsize, jsize, jdouble*)`.
    let f: unsafe extern "system" fn(JniEnv, JObject, i32, i32, *mut f64) = unsafe { std::mem::transmute(raw) };
    let mut out = [0.0f64; N];
    // SAFETY: `array` has exactly `N` elements and `out` holds `N` writable doubles.
    unsafe { f(env, array, 0, N as i32, out.as_mut_ptr()) };
    Some(out)
}

/// JNI: `NativeEngine.mplVmFxSynth(handle: Long, fxIndex: Int): DoubleArray?` — [`mpl_vm_fx_synth`]
/// as 12 doubles `[wave, freq, to, attack, decay, sustain, hold, release, gain, cutoff,
/// vibratoDepth, vibratoRate]` (doubles, not floats: the PCM must match iOS byte for byte);
/// null for a non-synth record. VM thread only.
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmFxSynth(
    env: JniEnv,
    _cls: JObject,
    handle: i64,
    fx_index: i32,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(fx_index) = u32::try_from(fx_index) else {
            return ptr::null_mut();
        };
        let mut p = MPLVmSynthPatch::default();
        // SAFETY: `handle` is 0 or a live handle; `p` is stack-local.
        if unsafe { mpl_vm_fx_synth(handle as usize as *const MPLVm, fx_index, &mut p) } != MPL_VM_OK {
            return ptr::null_mut();
        }
        let values = [
            f64::from(p.wave),
            p.freq,
            p.to,
            p.attack,
            p.decay,
            p.sustain,
            p.hold,
            p.release,
            p.gain,
            p.cutoff,
            p.vibrato_depth,
            p.vibrato_rate,
        ];
        // SAFETY: valid `env`; slots 182/214 take `jdouble`.
        unsafe { jni_new_array(env, JNI_NEW_DOUBLE_ARRAY, JNI_SET_DOUBLE_ARRAY_REGION, &values) }
    }))
    .unwrap_or(ptr::null_mut())
}

/// JNI: `NativeEngine.mplVmSynthPcm(patch: DoubleArray, semitone: Int): ShortArray?` —
/// [`mpl_vm_synth_pcm`] on the 12-double layout of `mplVmFxSynth`; null for a malformed or
/// out-of-range patch. Any thread.
///
/// # Safety
/// Valid JNI call frame arguments from Android ART/JVM.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmSynthPcm(
    env: JniEnv,
    _cls: JObject,
    patch: JObject,
    semitone: i32,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `patch` is null or a `double[]` of the caller's frame.
        let Some(v) = (unsafe { jni_read_doubles::<12>(env, patch) }) else {
            return ptr::null_mut();
        };
        if !(0.0..=f64::from(u8::MAX)).contains(&v[0]) || v[0].fract() != 0.0 {
            return ptr::null_mut();
        }
        let c_patch = MPLVmSynthPatch {
            wave: v[0] as u8,
            reserved: [0; 7],
            freq: v[1],
            to: v[2],
            attack: v[3],
            decay: v[4],
            sustain: v[5],
            hold: v[6],
            release: v[7],
            gain: v[8],
            cutoff: v[9],
            vibrato_depth: v[10],
            vibrato_rate: v[11],
        };
        let Some(parsed) = c_patch.parse() else {
            return ptr::null_mut();
        };
        let mut pcm = vec![0i16; parsed.sample_count()];
        let mut n = 0usize;
        // SAFETY: `pcm` holds `pcm.len()` writable samples; `n` is stack-local.
        if unsafe { mpl_vm_synth_pcm(&c_patch, semitone, pcm.as_mut_ptr(), pcm.len(), &mut n) } != MPL_VM_OK {
            return ptr::null_mut();
        }
        pcm.truncate(n);
        // SAFETY: valid `env`; slots 178/210 take `jshort`.
        unsafe { jni_new_array(env, JNI_NEW_SHORT_ARRAY, JNI_SET_SHORT_ARRAY_REGION, &pcm) }
    }))
    .unwrap_or(ptr::null_mut())
}

/// JNI: `NativeEngine.mplVmFxSynth2(handle: Long, fxIndex: Int): DoubleArray?` —
/// [`mpl_vm_fx_synth2`] as 18 doubles `[wave, filter, freq, to, attack, decay, sustain, hold,
/// release, gain, cutoff, vibratoDepth, vibratoRate, q, noise, noiseCenter, noiseQ, noiseDecay]`;
/// null for a non-synth record. VM thread only.
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmFxSynth2(
    env: JniEnv,
    _cls: JObject,
    handle: i64,
    fx_index: i32,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(fx_index) = u32::try_from(fx_index) else {
            return ptr::null_mut();
        };
        let mut p = MPLVmSynthPatch2 { struct_size: size_of::<MPLVmSynthPatch2>() as u32, ..MPLVmSynthPatch2::default() };
        // SAFETY: `handle` is 0 or a live handle; `p` is stack-local.
        if unsafe { mpl_vm_fx_synth2(handle as usize as *const MPLVm, fx_index, &mut p) } != MPL_VM_OK {
            return ptr::null_mut();
        }
        let values = [
            f64::from(p.wave),
            f64::from(p.filter),
            p.freq,
            p.to,
            p.attack,
            p.decay,
            p.sustain,
            p.hold,
            p.release,
            p.gain,
            p.cutoff,
            p.vibrato_depth,
            p.vibrato_rate,
            p.q,
            p.noise,
            p.noise_center,
            p.noise_q,
            p.noise_decay,
        ];
        // SAFETY: valid `env`; slots 182/214 take `jdouble`.
        unsafe { jni_new_array(env, JNI_NEW_DOUBLE_ARRAY, JNI_SET_DOUBLE_ARRAY_REGION, &values) }
    }))
    .unwrap_or(ptr::null_mut())
}

/// JNI: `NativeEngine.mplVmSynthPcm2(patch: DoubleArray, semitone: Int, seed: Int): ShortArray?` —
/// [`mpl_vm_synth_pcm2`] on the 18-double layout of `mplVmFxSynth2`; null for a malformed or
/// out-of-range patch or seed. Any thread.
///
/// # Safety
/// Valid JNI call frame arguments from Android ART/JVM.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmSynthPcm2(
    env: JniEnv,
    _cls: JObject,
    patch: JObject,
    semitone: i32,
    seed: i32,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `patch` is null or a `double[]` of the caller's frame.
        let Some(v) = (unsafe { jni_read_doubles::<18>(env, patch) }) else {
            return ptr::null_mut();
        };
        let whole = |x: f64| (0.0..=f64::from(u8::MAX)).contains(&x) && x.fract() == 0.0;
        let Ok(seed) = u32::try_from(seed) else {
            return ptr::null_mut();
        };
        if !whole(v[0]) || !whole(v[1]) {
            return ptr::null_mut();
        }
        let c_patch = MPLVmSynthPatch2 {
            struct_size: size_of::<MPLVmSynthPatch2>() as u32,
            wave: v[0] as u8,
            filter: v[1] as u8,
            reserved: [0; 2],
            freq: v[2],
            to: v[3],
            attack: v[4],
            decay: v[5],
            sustain: v[6],
            hold: v[7],
            release: v[8],
            gain: v[9],
            cutoff: v[10],
            vibrato_depth: v[11],
            vibrato_rate: v[12],
            q: v[13],
            noise: v[14],
            noise_center: v[15],
            noise_q: v[16],
            noise_decay: v[17],
        };
        let Some(parsed) = c_patch.parse() else {
            return ptr::null_mut();
        };
        let mut pcm = vec![0i16; parsed.sample_count()];
        let mut n = 0usize;
        // SAFETY: `pcm` holds `pcm.len()` writable samples; `n` is stack-local.
        if unsafe { mpl_vm_synth_pcm2(&c_patch, semitone, seed, pcm.as_mut_ptr(), pcm.len(), &mut n) } != MPL_VM_OK {
            return ptr::null_mut();
        }
        pcm.truncate(n);
        // SAFETY: valid `env`; slots 178/210 take `jshort`.
        unsafe { jni_new_array(env, JNI_NEW_SHORT_ARRAY, JNI_SET_SHORT_ARRAY_REGION, &pcm) }
    }))
    .unwrap_or(ptr::null_mut())
}

/// JNI: `NativeEngine.mplVmFxHaptic(handle: Long, fxIndex: Int): FloatArray?` — [`mpl_vm_fx_haptic`]
/// as 5 floats per segment `[atS, durS, strength, sharp, kind]` (`kind` 0 tap, 1 buzz); null for
/// a non-haptic record. VM thread only.
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmFxHaptic(
    env: JniEnv,
    _cls: JObject,
    handle: i64,
    fx_index: i32,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(fx_index) = u32::try_from(fx_index) else {
            return ptr::null_mut();
        };
        let mut segs = [MPLVmHapticSeg::default(); MPL_VM_HAPTIC_MAX_SEGS];
        let mut n = 0usize;
        // SAFETY: `handle` is 0 or a live handle; `segs` holds `MPL_VM_HAPTIC_MAX_SEGS` writable segments.
        let rc = unsafe {
            mpl_vm_fx_haptic(handle as usize as *const MPLVm, fx_index, segs.as_mut_ptr(), segs.len(), &mut n)
        };
        if rc != MPL_VM_OK {
            return ptr::null_mut();
        }
        let packed: Vec<f32> =
            segs[..n].iter().flat_map(|s| [s.at_s, s.dur_s, s.strength, s.sharp, f32::from(s.kind)]).collect();
        // SAFETY: valid `env`; slots 181/213 take `jfloat`.
        unsafe { jni_new_array(env, JNI_NEW_FLOAT_ARRAY, JNI_SET_FLOAT_ARRAY_REGION, &packed) }
    }))
    .unwrap_or(ptr::null_mut())
}

/// JNI: `NativeEngine.mplVmSprite(handle: Long, idx: Int, whOut: IntArray): ByteArray?` —
/// [`mpl_vm_sprite`]: the sprite's straight-alpha `RGBA8` bytes, `whOut[0..2]` = width, height;
/// null for an index past the table. VM thread only.
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmSprite(
    env: JniEnv,
    _cls: JObject,
    handle: i64,
    idx: i32,
    wh_out: JObject,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(idx) = u32::try_from(idx) else {
            return ptr::null_mut();
        };
        let mut rgba = [0u8; 32 * 32 * 4];
        let (mut w, mut h) = (0u16, 0u16);
        // SAFETY: `handle` is 0 or a live handle; `rgba` holds the largest (32x32) sprite.
        let rc = unsafe { mpl_vm_sprite(handle as usize as *const MPLVm, idx, rgba.as_mut_ptr(), rgba.len(), &mut w, &mut h) };
        // SAFETY: `wh_out` is an `int[]` of the caller's frame.
        unsafe { jni_write_ints(env, wh_out, &[i32::from(w), i32::from(h)]) };
        if rc != MPL_VM_OK {
            return ptr::null_mut();
        }
        let n = usize::from(w) * usize::from(h) * 4;
        // SAFETY: valid `env`; copies `n` bytes into a new `byte[]`.
        unsafe { jni_new_byte_array(env, &rgba[..n]) }
    }))
    .unwrap_or(ptr::null_mut())
}

/// JNI: `NativeEngine.mplVmSetMotion(handle: Long, gx: Int, gy: Int, gz: Int, on: Boolean): Int` —
/// sets `gravity_q` (1/16 g) and `motion_on` with the C path's range check (`-16..=16`, else
/// `MPL_VM_E_ARG`); every other env field keeps its value.
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmSetMotion(
    _env: JniEnv,
    _cls: JObject,
    handle: i64,
    gx: i32,
    gy: i32,
    gz: i32,
    on: u8,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` is 0 or a live handle from `mplVmCreate`.
        let Some(vm) = (unsafe { (handle as usize as *mut MPLVm).as_mut() }) else {
            return MPL_VM_E_NULL;
        };
        let (Ok(x), Ok(y), Ok(z)) = (i8::try_from(gx), i8::try_from(gy), i8::try_from(gz)) else {
            return MPL_VM_E_ARG;
        };
        let mut next = vm.inner.env().clone();
        next.gravity_q = [x, y, z];
        next.motion_on = on != 0;
        if vm.inner.set_env(next).is_err() {
            return MPL_VM_E_ARG;
        }
        MPL_VM_OK
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// JNI: `NativeEngine.mplVmRouterCreate(padLayout: Int): Long` — [`mpl_vm_router_create`]; `0` for an unknown layout.
///
/// # Safety
/// Valid JNI call frame.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmRouterCreate(
    _env: JniEnv,
    _cls: JObject,
    pad_layout: i32,
) -> i64 {
    u8::try_from(pad_layout).map_or(0, |l| mpl_vm_router_create(l) as usize as i64)
}

/// JNI: `NativeEngine.mplVmRouterDestroy(router: Long)`.
///
/// # Safety
/// `router` is 0 or from `mplVmRouterCreate`, destroyed once.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmRouterDestroy(
    _env: JniEnv,
    _cls: JObject,
    router: i64,
) {
    // SAFETY: forwarded caller contract.
    unsafe { mpl_vm_router_destroy(router as usize as *mut MPLVmRouter) };
}

/// JNI: `NativeEngine.mplVmRouterDown(router: Long, id: Long, x: Float, y: Float): Int` — slot `0..=4` or `-1`.
///
/// # Safety
/// `router` is 0 or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmRouterDown(
    _env: JniEnv,
    _cls: JObject,
    router: i64,
    id: i64,
    x: f32,
    y: f32,
) -> i32 {
    // SAFETY: forwarded caller contract.
    unsafe { mpl_vm_router_down(router as usize as *mut MPLVmRouter, id as u64, x, y) }
}

/// JNI: `NativeEngine.mplVmRouterMove(router: Long, id: Long, x: Float, y: Float)`.
///
/// # Safety
/// `router` is 0 or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmRouterMove(
    _env: JniEnv,
    _cls: JObject,
    router: i64,
    id: i64,
    x: f32,
    y: f32,
) {
    // SAFETY: forwarded caller contract.
    unsafe { mpl_vm_router_move(router as usize as *mut MPLVmRouter, id as u64, x, y) };
}

/// JNI: `NativeEngine.mplVmRouterUp(router: Long, id: Long, x: Float, y: Float)`.
///
/// # Safety
/// `router` is 0 or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmRouterUp(
    _env: JniEnv,
    _cls: JObject,
    router: i64,
    id: i64,
    x: f32,
    y: f32,
) {
    // SAFETY: forwarded caller contract.
    unsafe { mpl_vm_router_up(router as usize as *mut MPLVmRouter, id as u64, x, y) };
}

/// JNI: `NativeEngine.mplVmRouterCancel(router: Long, id: Long)`.
///
/// # Safety
/// `router` is 0 or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmRouterCancel(
    _env: JniEnv,
    _cls: JObject,
    router: i64,
    id: i64,
) {
    // SAFETY: forwarded caller contract.
    unsafe { mpl_vm_router_cancel(router as usize as *mut MPLVmRouter, id as u64) };
}

/// JNI: `NativeEngine.mplVmRouterCancelAll(router: Long)`.
///
/// # Safety
/// `router` is 0 or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmRouterCancelAll(
    _env: JniEnv,
    _cls: JObject,
    router: i64,
) {
    // SAFETY: forwarded caller contract.
    unsafe { mpl_vm_router_cancel_all(router as usize as *mut MPLVmRouter) };
}

/// JNI: `NativeEngine.mplVmRouterForce(router: Long, id: Long, force: Float)` — [`mpl_vm_router_force`].
///
/// # Safety
/// `router` is 0 or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmRouterForce(
    _env: JniEnv,
    _cls: JObject,
    router: i64,
    id: i64,
    force: f32,
) {
    // SAFETY: forwarded caller contract.
    unsafe { mpl_vm_router_force(router as usize as *mut MPLVmRouter, id as u64, force) };
}

/// Packs router pressure for JNI: `q[i]` (`0..=16`) at bits `5 * i`, `has_force` at bit 25.
fn pack_force(q: [u8; MAX_TOUCHES], has: bool) -> i32 {
    q.iter().enumerate().fold(i32::from(has) << 25, |acc, (i, &v)| acc | (i32::from(v) << (5 * i)))
}

/// JNI: `NativeEngine.mplVmRouterForces(router: Long): Int` — [`mpl_vm_router_forces`] packed as
/// [`pack_force`] (`0` for a NULL router); feed it to `mplVmSetForce`.
///
/// # Safety
/// `router` is 0 or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmRouterForces(
    _env: JniEnv,
    _cls: JObject,
    router: i64,
) -> i32 {
    let mut q = [0u8; MAX_TOUCHES];
    // SAFETY: `router` is 0 or live; `q` holds 5 writable bytes.
    let has = unsafe { mpl_vm_router_forces(router as usize as *const MPLVmRouter, q.as_mut_ptr()) };
    pack_force(q, has != 0)
}

/// JNI: `NativeEngine.mplVmSetForce(handle: Long, packed: Int): Int` — sets `touch_force_q` and
/// `touch_has_force` from a `mplVmRouterForces` value; every other env field keeps its value.
/// Out-of-range steps (`> 16`) or stray bits are `MPL_VM_E_ARG`.
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmSetForce(
    _env: JniEnv,
    _cls: JObject,
    handle: i64,
    packed: i32,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` is 0 or a live handle from `mplVmCreate`.
        let Some(vm) = (unsafe { (handle as usize as *mut MPLVm).as_mut() }) else {
            return MPL_VM_E_NULL;
        };
        if packed < 0 || packed >> 26 != 0 {
            return MPL_VM_E_ARG;
        }
        let mut next = vm.inner.env().clone();
        for (i, q) in next.touch_force_q.iter_mut().enumerate() {
            *q = ((packed >> (5 * i)) & 0x1F) as u8;
        }
        next.touch_has_force = (packed >> 25) & 1 != 0;
        if vm.inner.set_env(next).is_err() {
            return MPL_VM_E_ARG;
        }
        MPL_VM_OK
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// JNI: `NativeEngine.mplVmRouterDrain(router: Long, out: IntArray): Int` — [`mpl_vm_router_drain`]
/// packing 6 ints per event, the `mplVmStep` argument order `[kind, padIndex, touchId, phase, x, y]`
/// (`x`, `y` are exact: the router quantises them to whole units). `out` needs room for
/// `MPL_VM_ROUTER_MAX_EVENTS` events (48 ints), else nothing is drained and `0` is returned.
///
/// # Safety
/// Valid JNI call frame; `router` is 0 or a live router.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmRouterDrain(
    env: JniEnv,
    _cls: JObject,
    router: i64,
    out: JObject,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `out` is null or an `int[]` of the caller's frame.
        if unsafe { jni_array_len(env, out) }.is_none_or(|n| n < 6 * MPL_VM_ROUTER_MAX_EVENTS) {
            return 0;
        }
        let mut events = [MPLVmEvent::default(); MPL_VM_ROUTER_MAX_EVENTS];
        // SAFETY: `router` is 0 or live; `events` holds `MPL_VM_ROUTER_MAX_EVENTS` writable events.
        let n = unsafe { mpl_vm_router_drain(router as usize as *mut MPLVmRouter, events.as_mut_ptr(), events.len()) };
        let packed: Vec<i32> = events[..n]
            .iter()
            .flat_map(|e| {
                [i32::from(e.kind), i32::from(e.pad_index), i32::from(e.touch_id), i32::from(e.phase), e.x as i32, e.y as i32]
            })
            .collect();
        // SAFETY: `out` holds at least `6 * MPL_VM_ROUTER_MAX_EVENTS >= packed.len()` ints.
        unsafe { jni_write_ints(env, out, &packed) };
        n as i32
    }))
    .unwrap_or(0)
}

/// JNI: `NativeEngine.mplVmPadAt(padLayout: Int, x: Float, y: Float): Int` — [`mpl_vm_pad_at`].
///
/// # Safety
/// Valid JNI call frame.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmPadAt(
    _env: JniEnv,
    _cls: JObject,
    pad_layout: i32,
    x: f32,
    y: f32,
) -> i32 {
    u8::try_from(pad_layout).map_or(-1, |l| mpl_vm_pad_at(l, x, y))
}

#[cfg(test)]
mod tests {
    use meowpuut_script::mbc::{SaveCellKind, SaveMeta};
    use super::*;
    use meowpuut_script::mbc::ext::ExtTable;
    use meowpuut_script::mbc::format::{
        abc, abx, encode, Block, Entry, EntryKind, Func, Module, Op, COST_TABLE, LANG,
    };

    fn tiny_mbc() -> Vec<u8> {
        let m = Module {
            lang: LANG,
            cost: COST_TABLE,
            host: 1, // KeyboardCanvas
            caps: 0,
            state_slots: 1,
            save_slots: 1,
            max_stack: 4,
            max_depth: 1,
            consts: vec![],
            funcs: vec![
                Func { start: 0, len: 3, regs: 1, params: 0, rets: 0 },
                Func { start: 3, len: 6, regs: 4, params: 0, rets: 0 },
            ],
            entries: vec![
                Entry { kind: EntryKind::Tick, view: 0, func: 0 },
                Entry { kind: EntryKind::View, view: 0, func: 1 },
            ],
            code: vec![
                abx(Op::LoadI, 0, 9),
                abx(Op::SetSv, 0, 0),
                abc(Op::Ret, 0, 0, 0),
                abx(Op::LoadI, 0, 1),
                abc(Op::Mov, 1, 0, 0),
                abc(Op::Mov, 2, 0, 0),
                abc(Op::Mov, 3, 0, 0),
                abc(Op::Draw, 0, 0x01, 0),
                abc(Op::Ret, 0, 0, 0),
            ],
            blocks: vec![
                Block { start: 0, fuel: 3 },
                Block { start: 3, fuel: 9 },
            ],
            ext: ExtTable::default(),
            save_meta: Some(SaveMeta {
                save_fields: 1,
                schema_hash: [1; 32],
                cart_hash: [2; 32],
                defaults: vec![0.0],
                cell_kinds: vec![SaveCellKind::Num],
            }),
        };
        encode(&m)
    }

    #[test]
    #[allow(unsafe_code)]
    fn c_abi_lifecycle_save_and_render_view() {
        let mbc = tiny_mbc();
        let caps = (1u32 << (Cap::Draw as u32)) | (1u32 << (Cap::Save as u32));
        let mut err = -99;
        // SAFETY: valid slice pointer/len and stack out-pointer.
        let vm = unsafe {
            mpl_vm_create(mbc.as_ptr(), mbc.len(), 1, caps, 42, ptr::null(), &mut err)
        };
        assert_eq!(err, MPL_VM_OK);
        assert!(!vm.is_null());

        let ev = MPLVmEvent {
            struct_size: size_of::<MPLVmEvent>() as u32,
            kind: 1,
            ..MPLVmEvent::default()
        };
        let mut out = MPLVmStepOut {
            struct_size: size_of::<MPLVmStepOut>() as u32,
            ..MPLVmStepOut::default()
        };
        // SAFETY: live `vm` handle and initialized structs.
        assert_eq!(unsafe { mpl_vm_step(vm, &ev, 1, &mut out) }, MPL_VM_OK);
        assert_eq!(out.save_dirty, 1);

        let mut save_bytes = [0u8; 32];
        let mut save_len = 0usize;
        // SAFETY: live `vm` handle and 32-byte stack buffer (16 bytes needed).
        assert_eq!(
            unsafe { mpl_vm_read_save(vm, save_bytes.as_mut_ptr(), save_bytes.len(), &mut save_len) },
            MPL_VM_OK
        );
        assert_eq!(save_len, 16);
        // SAFETY: valid `MSV1` bytes written by `mpl_vm_read_save`.
        assert_eq!(unsafe { mpl_vm_load_save(vm, save_bytes.as_ptr(), save_len) }, MPL_VM_OK);

        // Authenticated MSB1 save/load C ABI round-trip + tamper reset.
        let key = [0x33u8; 32];
        let mut msb_len = 0usize;
        // SAFETY: NULL out queries required length.
        assert_eq!(
            unsafe { mpl_vm_save(vm, key.as_ptr(), ptr::null_mut(), 0, &mut msb_len) },
            MPL_VM_E_BUFFER
        );
        assert_eq!(msb_len, 72 + 8 + 32);
        let mut msb_buf = [0u8; 128];
        // SAFETY: `msb_buf` has capacity >= `msb_len`.
        assert_eq!(
            unsafe { mpl_vm_save(vm, key.as_ptr(), msb_buf.as_mut_ptr(), msb_buf.len(), &mut msb_len) },
            MPL_VM_OK
        );
        assert_eq!(&msb_buf[..4], b"MSB1");
        // SAFETY: valid `MSB1` bytes with matching key.
        assert_eq!(unsafe { mpl_vm_load(vm, key.as_ptr(), msb_buf.as_ptr(), msb_len) }, MPL_VM_OK);
        // Tamper 1 byte -> MPL_VM_E_SAVE (E-SAV-002) and reset.
        msb_buf[msb_len - 1] ^= 0x01;
        // SAFETY: tampered `MSB1` bytes.
        assert_eq!(unsafe { mpl_vm_load(vm, key.as_ptr(), msb_buf.as_ptr(), msb_len) }, MPL_VM_E_SAVE);

        let mut mdl = [0u8; 64];
        let mut mdl_len = 0usize;
        // SAFETY: live `vm` handle and 64-byte stack buffer (24 bytes needed).
        assert_eq!(
            unsafe { mpl_vm_render_view(vm, 0, mdl.as_mut_ptr(), mdl.len(), &mut mdl_len) },
            MPL_VM_OK
        );
        assert_eq!(mdl_len, 24);
        assert_eq!(&mdl[0..4], b"MDL1");

        // SAFETY: destroys live handle once.
        unsafe { mpl_vm_destroy(vm) };
    }

    #[test]
    #[allow(unsafe_code)]
    fn c_abi_wake_at_tick_skip_ticks_and_view_oof_preserves_mdl_out() {
        let src = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit time }
state { fired: num = 0  trap_view: bool = false }
on start { timer.after("ping", 0.5) }
on timer(e) {
  if e.tag == "ping" {
    state.fired = 1
    state.trap_view = true
  }
}
view {
  if state.trap_view {
    while true {}
  }
  draw.clear(kit.deck)
}
"#;
        let policy = Policy {
            host: HostId::KeyboardCanvas,
            granted: CapSet::of(&[Cap::Draw, Cap::Kit, Cap::Time]),
        };
        let mbc = meowpuut_script::compile_mbc(
            src,
            &policy,
            &meowpuut_script::ParamOverrides::default(),
        )
        .unwrap_or_else(|r| panic!("{}", r.render(src)))
        .value;
        let caps = (1u32 << (Cap::Draw as u32))
            | (1u32 << (Cap::Kit as u32))
            | (1u32 << (Cap::Time as u32));
        let mut err = -99;
        // SAFETY: valid compiled bytecode buffer and stack err out-pointer.
        let vm = unsafe {
            mpl_vm_create(mbc.as_ptr(), mbc.len(), 1, caps, 1, ptr::null(), &mut err)
        };
        assert_eq!(err, MPL_VM_OK);

        let start = MPLVmEvent { struct_size: size_of::<MPLVmEvent>() as u32, kind: 0, ..MPLVmEvent::default() };
        let tick = MPLVmEvent { struct_size: size_of::<MPLVmEvent>() as u32, kind: 1, ..MPLVmEvent::default() };
        let mut out = MPLVmStepOut { struct_size: size_of::<MPLVmStepOut>() as u32, ..MPLVmStepOut::default() };

        // SAFETY: live handle and initialized FFI structs.
        assert_eq!(unsafe { mpl_vm_step(vm, &start, 1, &mut out) }, MPL_VM_OK);
        assert_eq!(out.wake_at_tick, 15); // 0.5 s at default 30 Hz

        // Render frame 0 cleanly into `mdl`.
        let mut mdl = [0u8; 64];
        let mut mdl_len = 0usize;
        // SAFETY: live handle and stack output buffer.
        assert_eq!(
            unsafe { mpl_vm_render_view(vm, 0, mdl.as_mut_ptr(), mdl.len(), &mut mdl_len) },
            MPL_VM_OK
        );
        let prev_frame = mdl[..mdl_len].to_vec();
        assert_eq!(&prev_frame[0..4], b"MDL1");

        // Skip idle ticks up to 14 (never onto tick 15), then step tick 15 to fire timer.
        // SAFETY: live handle.
        assert_eq!(unsafe { mpl_vm_skip_ticks(vm, 100) }, 14);
        // SAFETY: live handle and initialized FFI structs.
        assert_eq!(unsafe { mpl_vm_step(vm, &tick, 1, &mut out) }, MPL_VM_OK);
        assert_eq!(out.wake_at_tick, 0);

        // Now `view` hits `while true {}` -> OutOfFuel; caller's `mdl` buffer stays untouched.
        let mut new_len = 999usize;
        // SAFETY: live handle and stack output buffer.
        assert_eq!(
            unsafe { mpl_vm_render_view(vm, 0, mdl.as_mut_ptr(), mdl.len(), &mut new_len) },
            MPL_VM_OUT_OF_FUEL
        );
        assert_eq!(&mdl[..mdl_len], prev_frame.as_slice());

        // SAFETY: destroys live handle once.
        unsafe { mpl_vm_destroy(vm) };
    }

    #[test]
    #[allow(unsafe_code)]
    fn g17_ffi_event_layout_cancel_phase_and_gestures_sync() {
        // G-20 hard-invariant layout snapshot: MPLVmEvent carries no key identity, label, or text.
        assert_eq!(size_of::<MPLVmEvent>(), 24);
        assert_eq!(size_of::<MPLVmTouchGestures>(), 88);

        let mbc = tiny_mbc();
        let caps = (1u32 << (Cap::Draw as u32))
            | (1u32 << (Cap::Save as u32))
            | (1u32 << (Cap::Touch as u32));
        let mut err = -99;
        // SAFETY: valid slice pointer/len and stack out-pointer.
        let vm = unsafe {
            mpl_vm_create(mbc.as_ptr(), mbc.len(), 1, caps, 7, ptr::null(), &mut err)
        };
        assert_eq!(err, MPL_VM_OK);

        let mut out = MPLVmStepOut {
            struct_size: size_of::<MPLVmStepOut>() as u32,
            ..MPLVmStepOut::default()
        };
        // `phase = 3` (`"cancel"`) is accepted.
        let cancel_ev = MPLVmEvent {
            struct_size: size_of::<MPLVmEvent>() as u32,
            kind: 6,
            phase: 3,
            touch_id: 0,
            pad_index: 0,
            x: 13.7,
            y: 25.1,
        };
        // SAFETY: live handle and stack structs.
        assert_eq!(unsafe { mpl_vm_step(vm, &cancel_ev, 1, &mut out) }, MPL_VM_OK);

        // `phase = 4` is rejected at the FFI boundary.
        let bad_ev = MPLVmEvent { phase: 4, ..cancel_ev };
        // SAFETY: live handle and stack structs.
        assert_eq!(unsafe { mpl_vm_step(vm, &bad_ev, 1, &mut out) }, MPL_VM_E_ARG);

        // `sync_gestures` rejects out-of-range swipe ordinals atomically and quantises valid values.
        let mut env = MPLVmEnv {
            struct_size: size_of::<MPLVmEnv>() as u32,
            scheme: 0,
            reduce_motion: 0,
            low_power: 0,
            locale: 0,
            box_w: 320.0,
            box_h: 160.0,
            rate: 30.0,
            clock_hour: 12,
            clock_minute: 0,
            date_month: 12,
            date_day: 4,
            date_year: 2026,
            date_day_of_year: 338,
            date_weekday: 5,
            battery_charging: 0,
            pad_layout: 3,
            kit_font: 0,
            battery_level: 1.0,
            session_state: 0,
            session_kind: 0,
            session_step: 0,
            session_steps: 1,
            session_minutes: 25,
            session_started_at: 0.0,
            session_ends_at: 0.0,
            kit_rgba: [0xFFFFFFFF; 14],
            kit_radius: 8.0,
            kit_stroke: 1.0,
            sync_pads: 0,
            sync_touches: 0,
            sync_gestures: 1,
            reserved: [0; 5],
            pads: [MPLVmPadState::default(); 26],
            touches: [MPLVmTouchState::default(); 4],
            gestures: MPLVmTouchGestures {
                delta_x: [13.9, 0.0, 0.0, 0.0],
                delta_y: [-6.1, 0.0, 0.0, 0.0],
                pinch: 9.0,
                rotate: 10.0,
                swipe: 5, // invalid
                reserved: [0; 7],
            },
            gravity_q: [0; 3],
            motion_on: 0,
            motion_reserved: [0; 4],
            touch4: MPLVmTouchState::default(),
            delta4: [0.0; 2],
            force_q: [0; 5],
            has_force: 0,
            tail_reserved: [0; 2],
        };
        // SAFETY: live handle and stack struct.
        assert_eq!(unsafe { mpl_vm_set_env(vm, &env) }, MPL_VM_E_ARG);

        env.gestures.swipe = 2; // "right"
        // SAFETY: live handle and stack struct.
        assert_eq!(unsafe { mpl_vm_set_env(vm, &env) }, MPL_VM_OK);
        // SAFETY: inspecting live handle in test.
        let synced = unsafe { (*vm).inner.env().touch_gestures };
        assert_eq!(synced.delta[0], [14.0, -6.0], "keyboard.canvas: 1-unit grid");
        assert_eq!(synced.pinch, 4.0);
        assert!((synced.rotate - std::f64::consts::PI).abs() < 1e-12);
        assert_eq!(synced.swipe, SwipeDir::Right);

        // SAFETY: destroys live handle once.
        unsafe { mpl_vm_destroy(vm) };
    }

    #[test]
    #[allow(unsafe_code)]
    fn c_abi_compiles_flappy_cat_source_and_renders_a_hop() {
        let src = include_bytes!("../../meowpuut-script/presets/canvas/flappy_cat.meow");
        let mut err = -99;
        // SAFETY: valid slice pointer/len and stack out-pointer.
        let vm = unsafe { mpl_vm_create(src.as_ptr(), src.len(), 1, u32::MAX, 7, ptr::null(), &mut err) };
        assert_eq!(err, MPL_VM_OK);
        let mut cart = MPLVmCart { struct_size: size_of::<MPLVmCart>() as u32, ..MPLVmCart::default() };
        // SAFETY: live handle and stack out-struct.
        assert_eq!(unsafe { mpl_vm_cart(vm, &mut cart) }, MPL_VM_OK);
        assert_eq!((cart.pad_layout, cart.rate), (1, 60), "flappy_cat: pads one, rate 60");
        let ev = |kind: u8| MPLVmEvent { struct_size: size_of::<MPLVmEvent>() as u32, kind, ..MPLVmEvent::default() };
        let mut out = MPLVmStepOut { struct_size: size_of::<MPLVmStepOut>() as u32, ..MPLVmStepOut::default() };
        let mut mdl = vec![0u8; 64 * 1024];
        let mut render = |vm: *mut MPLVm| {
            let mut len = 0usize;
            // SAFETY: live handle and owned buffer.
            assert_eq!(unsafe { mpl_vm_render_view(vm, 0, mdl.as_mut_ptr(), mdl.len(), &mut len) }, MPL_VM_OK);
            assert_eq!(&mdl[0..4], b"MDL1");
            mdl[..len].to_vec()
        };
        // SAFETY: live handle; one-element event arrays.
        unsafe {
            assert_eq!(mpl_vm_step(vm, &ev(0), 1, &mut out), MPL_VM_OK);
            let idle = render(vm);
            let press = MPLVmEvent { kind: 4, pad_index: 0, x: 160.0, y: 80.0, ..ev(4) };
            assert_eq!(mpl_vm_step(vm, &press, 1, &mut out), MPL_VM_OK);
            // Since f4fe52f the hop layers two synth patches, a puff and a chirp.
            assert_eq!(out.sfx_count, 2, "hop plays its puff and chirp");
            assert_eq!(out.haptic_count, 1, "hop taps light");
            for _ in 0..6 {
                assert_eq!(mpl_vm_step(vm, &ev(1), 1, &mut out), MPL_VM_OK);
            }
            assert_ne!(render(vm), idle, "mid-hop frame differs from the ready frame");
            mpl_vm_destroy(vm);
        }

        let bad = b"@meow 8.0 for keyboard.canvas\nview { draw.nope() }\n";
        // SAFETY: valid slice pointer/len and stack out-pointer.
        let vm = unsafe { mpl_vm_create(bad.as_ptr(), bad.len(), 1, u32::MAX, 7, ptr::null(), &mut err) };
        assert!(vm.is_null());
        assert_eq!(err, MPL_VM_E_COMPILE);
    }

    /// The host runs a cart from its `cart` values alone (pads hit-testing, outline layer, tick rate),
    /// so `mpl_vm_create_from_source` must report them; 紙箱跳跳 declares `pads: one`, `rate: 60`.
    #[cfg(feature = "script")]
    #[test]
    #[allow(unsafe_code)]
    fn create_from_source_reports_cart_meta() {
        let src = include_str!("../../meowpuut-script/presets/canvas/flappy_cat.meow");
        let granted = HostId::KeyboardCanvas.profile().caps;
        let caps = Cap::ALL.iter().filter(|c| granted.contains(**c)).fold(0u32, |m, c| m | 1 << (*c as u32));
        let mut err = 0;
        let mut diag: *mut c_char = ptr::null_mut();
        // SAFETY: valid slice and out-pointers for the duration of the call.
        let vm = unsafe { mpl_vm_create_from_source(src.as_ptr(), src.len(), caps, 7, ptr::null(), &mut err, &mut diag) };
        assert!(!vm.is_null(), "flappy_cat failed to compile: {err}");
        // SAFETY: `diag` is a NUL-terminated JSON string from `write_diag`.
        let json: serde_json::Value =
            serde_json::from_str(unsafe { std::ffi::CStr::from_ptr(diag) }.to_str().unwrap()).unwrap();
        assert_eq!(
            json["cart"],
            serde_json::json!({ "pads": 1, "padStyle": "hidden", "rate": 60, "needsMotion": false, "hasSave": true })
        );
        let mut cart = MPLVmCart { struct_size: size_of::<MPLVmCart>() as u32, ..MPLVmCart::default() };
        // SAFETY: live handle and stack out-struct.
        assert_eq!(unsafe { mpl_vm_cart(vm, &mut cart) }, MPL_VM_OK);
        assert_eq!(
            (cart.pad_layout, cart.rate, cart.pads_outline, cart.needs),
            (1, 60, 0, MPL_CART_HAS_SAVE),
            "JSON and struct agree"
        );
        // SAFETY: both were returned by this module and are freed once.
        unsafe {
            crate::script::mpl_free_json(diag);
            mpl_vm_destroy(vm);
        }
    }

    #[allow(unsafe_code)]
    #[test]
    fn c_abi_mpl_fx_pcm_contract() {
        use meowpuut_script::mbc::format::{
            abc, abx, encode, Block, Entry, EntryKind, Func, Module, Op, COST_TABLE, LANG,
        };
        use meowpuut_script::mbc::{synthesize_pcm, ExtTable, FxEntry, SynthPatch, SynthWave};

        let patch = SynthPatch {
            wave: SynthWave::Square,
            freq: 660.0,
            to: 990.0,
            attack: 0.005,
            decay: 0.02,
            sustain: 0.4,
            hold: 0.01,
            release: 0.015,
            gain: 0.8,
            cutoff: 6000.0,
            vibrato_depth: 0.25,
            vibrato_rate: 6.0,
            ..SynthPatch::default()
        };
        let m = Module {
            lang: LANG,
            cost: COST_TABLE,
            host: 1,
            caps: 0,
            state_slots: 0,
            save_slots: 0,
            max_stack: 1,
            max_depth: 1,
            consts: vec![],
            funcs: vec![Func { start: 0, len: 2, regs: 1, params: 0, rets: 0 }],
            entries: vec![Entry { kind: EntryKind::Tick, view: 0, func: 0 }],
            code: vec![abx(Op::LoadI, 0, 0), abc(Op::Ret, 0, 0, 0)],
            blocks: vec![Block { start: 0, fuel: 2 }],
            ext: ExtTable { fx_table: vec![FxEntry::Synth(patch)], ..ExtTable::default() },
            save_meta: None,
        };
        let mbc = encode(&m);
        let expected = synthesize_pcm(&patch, 5);

        // Size query (out = NULL, cap = 0) -> MPL_VM_E_BUFFER with required count.
        let mut n = 0usize;
        // SAFETY: valid slice pointer and stack out_samples pointer.
        assert_eq!(
            unsafe { mpl_fx_pcm(mbc.as_ptr(), mbc.len(), 0, 5, ptr::null_mut(), 0, &mut n) },
            MPL_VM_E_BUFFER
        );
        assert_eq!(n, expected.len());

        // Full synthesis matches Rust synthesize_pcm sample-for-sample.
        let mut pcm = vec![0i16; n];
        let mut written = 0usize;
        // SAFETY: valid pointers and buffer of length `n`.
        assert_eq!(
            unsafe { mpl_fx_pcm(mbc.as_ptr(), mbc.len(), 0, 5, pcm.as_mut_ptr(), pcm.len(), &mut written) },
            MPL_VM_OK
        );
        assert_eq!(written, expected.len());
        assert_eq!(pcm, expected);

        // Invalid fx_index -> MPL_VM_E_ARG; NULL mbc -> MPL_VM_E_NULL; corrupt mbc -> MPL_VM_E_VERIFY.
        assert_eq!(
            unsafe { mpl_fx_pcm(mbc.as_ptr(), mbc.len(), 1, 0, pcm.as_mut_ptr(), pcm.len(), &mut written) },
            MPL_VM_E_ARG
        );
        assert_eq!(
            unsafe { mpl_fx_pcm(ptr::null(), 0, 0, 0, pcm.as_mut_ptr(), pcm.len(), &mut written) },
            MPL_VM_E_NULL
        );
        assert_eq!(
            unsafe { mpl_fx_pcm(b"BAD!".as_ptr(), 4, 0, 0, pcm.as_mut_ptr(), pcm.len(), &mut written) },
            MPL_VM_E_VERIFY
        );
    }

    /// The JNI call passes only year, month and day; a program also reads the weekday and the day of the year.
    #[test]
    #[allow(unsafe_code)]
    fn jni_set_env_derives_weekday_and_day_of_year() {
        let mbc = tiny_mbc();
        let mut err = -99;
        // SAFETY: valid slice pointer/len and stack out-pointer.
        let vm = unsafe { mpl_vm_create(mbc.as_ptr(), mbc.len(), 1, 1 << (Cap::Draw as u32) | 1 << (Cap::Save as u32), 42, ptr::null(), &mut err) };
        assert_eq!(err, MPL_VM_OK);
        for ((y, m, d), weekday, day_of_year) in [
            ((2026, 12, 4), 5, 338),
            ((2026, 12, 19), 6, 353),
            ((2026, 12, 31), 4, 365),
            ((2027, 1, 1), 5, 1),
            ((2023, 12, 31), 7, 365),
            ((2024, 1, 1), 1, 1),
            ((2024, 2, 29), 4, 60),
            ((2024, 3, 1), 5, 61),
            ((2024, 12, 31), 2, 366),
            ((2025, 3, 1), 6, 60),
            ((2000, 2, 29), 2, 60),
            ((2100, 3, 1), 1, 60),
        ] {
            // SAFETY: `vm` is live; the arrays are NULL, so the JNI environment is never read.
            let status = unsafe {
                Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmSetEnv(
                    ptr::null(), ptr::null_mut(), vm as usize as i64, 320.0, 160.0, 30.0, 3 << 5, 12 << 8,
                    (y << 16) | (m << 8) | d, ptr::null_mut(), 8.0, 1.0, 0, ptr::null_mut(),
                )
            };
            assert_eq!(status, MPL_VM_OK, "{y}-{m}-{d}");
            // SAFETY: `vm` is live and nothing else borrows it.
            let env = unsafe { (*vm).inner.env() };
            assert_eq!((env.date_weekday, env.date_day_of_year), (weekday, day_of_year), "{y}-{m}-{d}");
        }
        // SAFETY: `vm` came from `mpl_vm_create` and is destroyed once.
        unsafe { mpl_vm_destroy(vm) };
    }

    #[test]
    #[allow(unsafe_code)]
    fn c_abi_motion_env_boundary_and_event_layout_snapshot() {
        // G-20 hard invariant: `MPLVmEvent` has fixed compact layout and no key-identity/text field.
        assert_eq!(size_of::<MPLVmEvent>(), 24);

        let mbc = tiny_mbc();
        let caps = (1u32 << (Cap::Draw as u32))
            | (1u32 << (Cap::Save as u32))
            | (1u32 << (Cap::Motion as u32));
        let mut err = -99;
        // SAFETY: valid slice pointer/len and stack out-pointer.
        let vm = unsafe {
            mpl_vm_create(mbc.as_ptr(), mbc.len(), 1, caps, 42, ptr::null(), &mut err)
        };
        assert_eq!(err, MPL_VM_OK);
        assert!(!vm.is_null());

        let mut env = MPLVmEnv {
            struct_size: size_of::<MPLVmEnv>() as u32,
            scheme: 0,
            reduce_motion: 0,
            low_power: 0,
            locale: 0,
            box_w: 320.0,
            box_h: 160.0,
            rate: 30.0,
            clock_hour: 12,
            clock_minute: 0,
            date_month: 12,
            date_day: 4,
            date_year: 2026,
            date_day_of_year: 338,
            date_weekday: 5,
            battery_charging: 0,
            pad_layout: 1,
            kit_font: 0,
            battery_level: 1.0,
            session_state: 0,
            session_kind: 0,
            session_step: 0,
            session_steps: 1,
            session_minutes: 25,
            session_started_at: 0.0,
            session_ends_at: 0.0,
            kit_rgba: [0xFFFFFFFF; 14],
            kit_radius: 8.0,
            kit_stroke: 1.0,
            sync_pads: 0,
            sync_touches: 0,
            sync_gestures: 0,
            reserved: [0; 5],
            pads: [MPLVmPadState::default(); 26],
            touches: [MPLVmTouchState::default(); 4],
            gestures: MPLVmTouchGestures::default(),
            gravity_q: [4, -8, 16],
            motion_on: 1,
            motion_reserved: [0; 4],
            touch4: MPLVmTouchState::default(),
            delta4: [0.0; 2],
            force_q: [0; 5],
            has_force: 0,
            tail_reserved: [0; 2],
        };
        // SAFETY: live handle and valid stack struct.
        assert_eq!(unsafe { mpl_vm_set_env(vm, &env) }, MPL_VM_OK);
        env.gravity_q = [17, 0, 0];
        // SAFETY: live handle and valid stack struct with out-of-range gravity_q.
        assert_eq!(unsafe { mpl_vm_set_env(vm, &env) }, MPL_VM_E_ARG);
        // SAFETY: destroys live handle once.
        unsafe { mpl_vm_destroy(vm) };
    }

    /// CANVAS-LIMITS G-9: both `MPLVmEnv` sizes work. The old size is read only up to its own
    /// `struct_size` and means 4 fingers and no pressure; the new size carries finger 4 and pressure.
    #[test]
    #[allow(unsafe_code)]
    fn c_abi_env_accepts_the_pre_g9_size_and_the_g9_tail() {
        let mbc = tiny_mbc();
        let caps = (1u32 << (Cap::Draw as u32)) | (1u32 << (Cap::Save as u32));
        let mut err = -99;
        // SAFETY: valid slice pointer/len and stack out-pointer.
        let vm = unsafe { mpl_vm_create(mbc.as_ptr(), mbc.len(), 1, caps, 42, ptr::null(), &mut err) };
        assert!(!vm.is_null());

        // SAFETY: an all-zero `MPLVmEnv` is valid; the fields a VM checks are then set.
        let mut env: MPLVmEnv = unsafe { std::mem::zeroed() };
        env.struct_size = size_of::<MPLVmEnv>() as u32;
        (env.box_w, env.box_h, env.rate) = (320.0, 160.0, 30.0);
        (env.date_month, env.date_day, env.date_weekday, env.date_day_of_year) = (1, 1, 1, 1);
        (env.session_steps, env.session_minutes, env.pad_layout) = (1, 25, 3);
        env.kit_rgba = [0xFFFF_FFFF; 14];
        env.gestures = MPLVmTouchGestures::default();
        env.sync_gestures = 1;
        env.delta4 = [6.6, -2.4];
        env.force_q = [16, 0, 0, 0, 9];
        env.has_force = 1;
        // SAFETY: live handle and valid stack struct.
        assert_eq!(unsafe { mpl_vm_set_env(vm, &env) }, MPL_VM_OK);
        // SAFETY: inspecting live handle in test.
        let seen = unsafe { (*vm).inner.env().clone() };
        assert_eq!(seen.touch_gestures.delta[4], [7.0, -2.0], "keyboard.canvas: 1-unit grid, finger 4 delta");
        assert_eq!((seen.touch_force_q, seen.touch_has_force), ([16, 0, 0, 0, 9], true));

        // A pre-G-9 host: a buffer of exactly `MPL_VM_ENV_SIZE_V1` bytes, so any read past it would be
        // caught by the allocator/Miri rather than hidden in the new struct's tail.
        let mut old = vec![0u64; MPL_VM_ENV_SIZE_V1 / 8];
        env.struct_size = MPL_VM_ENV_SIZE_V1 as u32;
        // SAFETY: `old` holds `MPL_VM_ENV_SIZE_V1` bytes and `env` is at least that large.
        unsafe { ptr::copy_nonoverlapping((&raw const env).cast::<u8>(), old.as_mut_ptr().cast::<u8>(), MPL_VM_ENV_SIZE_V1) };
        // SAFETY: Core copies only the `struct_size` bytes the host announced.
        assert_eq!(unsafe { mpl_vm_set_env(vm, old.as_ptr().cast::<MPLVmEnv>()) }, MPL_VM_OK);
        // SAFETY: inspecting live handle in test.
        let seen = unsafe { (*vm).inner.env().clone() };
        assert_eq!(seen.touch_gestures.delta[4], [0.0, 0.0], "old size: 4 fingers");
        assert_eq!((seen.touch_force_q, seen.touch_has_force), ([0; 5], false), "old size: no pressure");

        // Any other size, and a malformed tail, are refused without changing anything.
        env.struct_size = MPL_VM_ENV_SIZE_V1 as u32 + 8;
        // SAFETY: live handle and valid stack struct.
        assert_eq!(unsafe { mpl_vm_set_env(vm, &env) }, MPL_VM_E_ARG);
        env.struct_size = size_of::<MPLVmEnv>() as u32;
        env.force_q[0] = 17;
        // SAFETY: as above.
        assert_eq!(unsafe { mpl_vm_set_env(vm, &env) }, MPL_VM_E_ARG);
        env.force_q[0] = 1;
        env.has_force = 2;
        // SAFETY: as above.
        assert_eq!(unsafe { mpl_vm_set_env(vm, &env) }, MPL_VM_E_ARG);
        // SAFETY: NULL env.
        assert_eq!(unsafe { mpl_vm_set_env(vm, ptr::null()) }, MPL_VM_E_NULL);

        // JNI pressure setter: packed steps, then a stray bit.
        let packed = pack_force([16, 0, 0, 0, 9], true);
        // SAFETY: live handle; the JNI env/class arguments are unused.
        let set = |p: i32| unsafe {
            Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmSetForce(ptr::null(), ptr::null_mut(), vm as usize as i64, p)
        };
        assert_eq!(set(packed), MPL_VM_OK);
        // SAFETY: inspecting live handle in test.
        assert_eq!(unsafe { (*vm).inner.env().touch_force_q }, [16, 0, 0, 0, 9]);
        assert_eq!(set(17), MPL_VM_E_ARG, "17 > 16 steps");
        assert_eq!(set(1 << 26), MPL_VM_E_ARG);

        // JNI env call: the battery travels in `packedFlags`.
        // SAFETY: live handle; NULL arrays are "keep", the JNI env/class arguments are unused.
        let set_env = |flags: i32| unsafe {
            Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmSetEnv(
                ptr::null(), ptr::null_mut(), vm as usize as i64, 390.0, 260.0, 1.0, flags, 0, (2026 << 16) | (12 << 8) | 20,
                ptr::null_mut(), 0.0, 0.0, 0, ptr::null_mut(),
            )
        };
        // SAFETY: inspecting live handle in test.
        let battery = || unsafe { (*vm).inner.env() }.clone();
        assert_eq!(set_env((1 << 13) | (36 << 14)), MPL_VM_OK);
        assert_eq!((battery().battery_level, battery().battery_charging), (0.35, true));
        assert_eq!(set_env(0), MPL_VM_OK);
        assert_eq!((battery().battery_level, battery().battery_charging), (0.35, true), "no battery in the call: kept");
        assert_eq!(set_env(1 << 14), MPL_VM_OK);
        assert_eq!((battery().battery_level, battery().battery_charging), (0.0, false), "0 %, unplugged");
        assert_eq!(set_env(102 << 14), MPL_VM_E_ARG, "101 %");

        // SAFETY: destroys live handle once.
        unsafe { mpl_vm_destroy(vm) };
    }

    /// The C router: 5 pointers, a 6th refused, the grid switch and latched pressure.
    #[test]
    #[allow(unsafe_code)]
    fn c_abi_router_five_fingers_unit_and_force() {
        let r = mpl_vm_router_create(0);
        // SAFETY: live router throughout.
        unsafe {
            assert_eq!(mpl_vm_router_set_unit(r, 2), MPL_VM_E_ARG);
            assert_eq!(mpl_vm_router_set_unit(r, 1), MPL_VM_OK);
            for id in 1..=5u64 {
                assert_eq!(mpl_vm_router_down(r, id, 10.0 + id as f32, 5.0), id as i32 - 1);
            }
            assert_eq!(mpl_vm_router_down(r, 6, 1.0, 1.0), -1);
            let mut q = [9u8; 5];
            assert_eq!(mpl_vm_router_forces(r, q.as_mut_ptr()), 0);
            mpl_vm_router_force(r, 5, 0.5);
            assert_eq!(mpl_vm_router_forces(r, q.as_mut_ptr()), 1);
            assert_eq!(q, [0, 0, 0, 0, 8]);
            assert_eq!(mpl_vm_router_forces(ptr::null(), q.as_mut_ptr()), 0);
            let mut out = [MPLVmEvent::default(); MPL_VM_ROUTER_MAX_EVENTS];
            let n = mpl_vm_router_drain(r, out.as_mut_ptr(), out.len());
            assert_eq!(n, 5, "one down per pointer, no pad layout");
            assert_eq!((out[0].touch_id, out[0].x), (0, 11.0), "1-unit grid");
            assert_eq!(pack_force(q, true), (1 << 25) | (8 << 20));
            mpl_vm_router_destroy(r);
        }
    }
}
