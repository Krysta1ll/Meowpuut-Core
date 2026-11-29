//! C ABI for cross-platform CRDT pet & achievement sync (`mp_sync_*`).
//!
//! Enables iOS (Swift), Android (JNI), macOS, and Windows to merge 3,072-byte `SyncEnvelope`
//! snapshots with the exact same Rust CRDT rules and read the 128-bit unlocked achievement bitset.

use std::panic::{catch_unwind, AssertUnwindSafe};

use meowpuut_pets::sync::{SyncEnvelope, SYNC_BYTES};

/// Fixed byte length of a serialized `SyncEnvelope` (3,072 bytes).
#[no_mangle]
#[allow(unsafe_code)]
pub extern "C" fn mp_sync_bytes() -> usize {
    SYNC_BYTES
}

/// CRDT-merges two serialized 3,072-byte sync envelopes `a` and `b`, writing the merged envelope to `out`.
/// Returns `SYNC_BYTES` on success, or 0 on invalid input, NULL pointer, or insufficient `out_capacity`.
///
/// # Safety
/// `a` readable for `a_len` bytes, `b` readable for `b_len` bytes, `out` writable for `out_capacity` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_sync_merge(
    a: *const u8,
    a_len: usize,
    b: *const u8,
    b_len: usize,
    out: *mut u8,
    out_capacity: usize,
) -> usize {
    if a.is_null() || b.is_null() || out.is_null() || out_capacity < SYNC_BYTES {
        return 0;
    }
    // SAFETY: non-null and readable for `a_len` bytes per contract.
    let slice_a = unsafe { std::slice::from_raw_parts(a, a_len) };
    // SAFETY: non-null and readable for `b_len` bytes per contract.
    let slice_b = unsafe { std::slice::from_raw_parts(b, b_len) };
    let Ok(Ok(merged)) = catch_unwind(AssertUnwindSafe(|| -> Result<[u8; SYNC_BYTES], ()> {
        let env_a = SyncEnvelope::from_bytes(slice_a).map_err(|_| ())?;
        let env_b = SyncEnvelope::from_bytes(slice_b).map_err(|_| ())?;
        Ok(env_a.merge(&env_b).to_bytes())
    })) else {
        return 0;
    };
    // SAFETY: `out` is non-null and writable for at least `SYNC_BYTES` bytes.
    unsafe { std::ptr::copy_nonoverlapping(merged.as_ptr(), out, SYNC_BYTES) };
    SYNC_BYTES
}

/// Decodes `envelope` and writes its 16-byte (128-bit) unlocked achievement bitset to `out_bits`.
/// Returns 1 on success, or 0 on invalid envelope or NULL pointer.
///
/// # Safety
/// `envelope` readable for `envelope_len` bytes; `out_bits` writable for 16 bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_sync_unlocked_bits(envelope: *const u8, envelope_len: usize, out_bits: *mut u8) -> i32 {
    if envelope.is_null() || out_bits.is_null() {
        return 0;
    }
    // SAFETY: non-null and readable for `envelope_len` bytes per contract.
    let slice = unsafe { std::slice::from_raw_parts(envelope, envelope_len) };
    let Ok(Ok(env)) = catch_unwind(AssertUnwindSafe(|| SyncEnvelope::from_bytes(slice))) else {
        return 0;
    };
    // SAFETY: `out_bits` is non-null and writable for 16 bytes per contract.
    unsafe { std::ptr::copy_nonoverlapping(env.unlocked_bits.as_ptr(), out_bits, 16) };
    1
}
