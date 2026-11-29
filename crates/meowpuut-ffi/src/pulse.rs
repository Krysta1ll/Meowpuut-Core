//! C ABI of the IME-to-pet pulse (`mp_pulse_*`, see the desk block of
//! `include/meowpuut.h`).
//!
//! The input method only ever encodes; the desk-pet process decodes (or hands
//! the raw bytes to `mp_desk_step`). Nothing here keeps state, so every
//! function is thread-safe. NULL pointers return an error code, never crash.

use std::panic::catch_unwind;

use meowpuut_pets::codec::CodecError;
use meowpuut_pets::pulse::{Candidates, Origin, Pulse, PULSE_BYTES};

/// Serialized pulse length (`MP_PULSE_BYTES`).
pub const MP_PULSE_BYTES: usize = PULSE_BYTES;

/// `MPPulse::flags`: the IME is composing.
pub const MP_PULSE_COMPOSING: u32 = 1;
/// The origin fields are valid (the caret was measured).
pub const MP_PULSE_ORIGIN: u32 = 2;
/// The candidate window is expanded (several rows).
pub const MP_PULSE_EXPANDED: u32 = 4;
/// The candidate window opened above the line.
pub const MP_PULSE_ABOVE: u32 = 8;

/// Status: success.
pub const MP_PULSE_OK: i32 = 0;
/// A NULL pointer, a short or oversized buffer, or a non-finite number.
pub const MP_PULSE_E_ARG: i32 = -1;
/// Wrong length, magic or checksum (a torn read of the shared slot): wait for the next pulse.
pub const MP_PULSE_E_CORRUPT: i32 = -2;
/// A pulse format version this build does not know.
pub const MP_PULSE_E_VERSION: i32 = -3;

/// Mirrors the decoded pulse (32 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MPPulse {
    /// +1 per write.
    pub seq: u32,
    /// Running count of key presses (any key; never which).
    pub keys: u32,
    /// Running count of commits.
    pub commits: u32,
    /// Running count of committed graphemes.
    pub graphemes: u32,
    /// The screen the caret is on.
    pub display: u32,
    /// `MP_PULSE_COMPOSING` | `MP_PULSE_ORIGIN` | `MP_PULSE_EXPANDED` | `MP_PULSE_ABOVE`.
    pub flags: u32,
    /// Composition origin x in 8 pt quanta (valid with `MP_PULSE_ORIGIN`).
    pub origin_x: i16,
    /// Composition origin y in 8 pt quanta.
    pub origin_y: i16,
    /// Line height in 8 pt quanta, rounded up.
    pub line: u8,
    /// 0.
    pub reserved: [u8; 3],
}

/// A quantized composition origin (8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MPPulseOrigin {
    /// Quanta of 8 pt, floor.
    pub x: i16,
    /// Quanta of 8 pt, floor.
    pub y: i16,
    /// Line height in quanta, rounded up.
    pub line: u8,
    /// 0.
    pub reserved: [u8; 3],
}

const _: () = assert!(std::mem::size_of::<MPPulse>() == 32);
const _: () = assert!(std::mem::size_of::<MPPulseOrigin>() == 8);

pub(crate) fn to_pulse(p: &MPPulse) -> Pulse {
    let f = |bit: u32| p.flags & bit != 0;
    Pulse {
        seq: p.seq,
        keys: p.keys,
        commits: p.commits,
        graphemes: p.graphemes,
        display: p.display,
        composing: f(MP_PULSE_COMPOSING),
        origin: f(MP_PULSE_ORIGIN).then_some(Origin { x: p.origin_x, y: p.origin_y, line: p.line }),
        candidates: Candidates { expanded: f(MP_PULSE_EXPANDED), above: f(MP_PULSE_ABOVE) },
    }
}

fn from_pulse(p: &Pulse) -> MPPulse {
    let mut flags = 0;
    for (on, bit) in [
        (p.composing, MP_PULSE_COMPOSING),
        (p.origin.is_some(), MP_PULSE_ORIGIN),
        (p.candidates.expanded, MP_PULSE_EXPANDED),
        (p.candidates.above, MP_PULSE_ABOVE),
    ] {
        if on {
            flags |= bit;
        }
    }
    let o = p.origin.unwrap_or(Origin { x: 0, y: 0, line: 0 });
    MPPulse {
        seq: p.seq,
        keys: p.keys,
        commits: p.commits,
        graphemes: p.graphemes,
        display: p.display,
        flags,
        origin_x: o.x,
        origin_y: o.y,
        line: o.line,
        reserved: [0; 3],
    }
}

/// Quantizes the IME's measurement (points) to the 8 pt grid: x and y floor,
/// the line height rounds up. Returns 1 and writes `*out`, or 0 when a value
/// is not finite or `out` is NULL.
///
/// # Safety
/// `out` must be NULL or writable for one `MPPulseOrigin`.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_pulse_origin_measure(x: f64, y: f64, line_height: f64, out: *mut MPPulseOrigin) -> i32 {
    if out.is_null() {
        return 0;
    }
    let Some(o) = Origin::measure(x, y, line_height) else { return 0 };
    // SAFETY: non-null and writable per the contract.
    unsafe { out.write(MPPulseOrigin { x: o.x, y: o.y, line: o.line, reserved: [0; 3] }) };
    1
}

/// Encodes `*pulse` into `out` (exactly `MP_PULSE_BYTES` are written) and
/// returns `MP_PULSE_BYTES`, or 0 for a NULL pointer or `capacity` below
/// `MP_PULSE_BYTES` (nothing is written). Origin fields are ignored (and
/// written as zero) without `MP_PULSE_ORIGIN`; unknown flag bits are ignored.
///
/// # Safety
/// `pulse` NULL or valid for one `MPPulse`; `out` NULL or writable for `capacity` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_pulse_encode(pulse: *const MPPulse, out: *mut u8, capacity: usize) -> usize {
    // SAFETY: NULL or valid per the contract.
    let Some(p) = (unsafe { pulse.as_ref() }) else { return 0 };
    let Ok(encoded) = catch_unwind(|| to_pulse(p).to_bytes()) else { return 0 };
    // SAFETY: forwarded contract.
    if unsafe { crate::pets::write_out(&encoded, out, capacity) } {
        MP_PULSE_BYTES
    } else {
        0
    }
}

/// Decodes `size` bytes (exactly `MP_PULSE_BYTES`) into `*out`. Returns
/// `MP_PULSE_OK`, `MP_PULSE_E_ARG` (NULL pointers), `MP_PULSE_E_CORRUPT` (also
/// the wrong length) or `MP_PULSE_E_VERSION`; `*out` is written only on success.
///
/// # Safety
/// `data` NULL or readable for `size` bytes; `out` NULL or writable for one `MPPulse`.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_pulse_decode(data: *const u8, size: usize, out: *mut MPPulse) -> i32 {
    if data.is_null() || out.is_null() {
        return MP_PULSE_E_ARG;
    }
    // SAFETY: non-null and readable for `size` bytes per the contract.
    let input = unsafe { crate::pets::bytes(data, size) };
    match catch_unwind(|| Pulse::from_bytes(input)) {
        Ok(Ok(p)) => {
            // SAFETY: non-null and writable per the contract.
            unsafe { out.write(from_pulse(&p)) };
            MP_PULSE_OK
        }
        Ok(Err(CodecError::Version(_))) => MP_PULSE_E_VERSION,
        _ => MP_PULSE_E_CORRUPT,
    }
}
