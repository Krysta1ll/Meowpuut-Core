//! Android host wrappers that Core's C ABI has no JNI for yet (plan A1a/A1b): the built-in THM getter, the build over
//! a packed `MKDLayoutState` (kept until the host feeds `mkdBuildThm` MLI1 inputs), and the O1 safety entry points.
//! They are thin: no decision lives here, each forwards to the `mkd_*` function of the same name.

use super::thm::OwnedThm;
use super::{new_byte_array, read_bytes, throw_arg, throw_internal, JByteArray, JClass, JInt, JNIEnv};
use crate::kdl::safety::{mkd_crash_begin, mkd_crash_confirm, mkd_deny_check, mkd_safety_choose};
use meowpuut_kdl::thm::Thm;

type JLong = i64;

/// The C ABI's codes for a failed build (`kdl/layout.rs` `build_error_code`): an unreadable `MODL` is `ERR_THM_VERSION`,
/// where the host falls back to the static snapshot; any other build failure is `ERR_SCRIPT`.
const CODE_THM_VERSION: i32 = -32;
const CODE_SCRIPT: i32 = -2;

/// `NativeEngine.mkdThmBuiltin(skinId: ByteArray, palette: Int): ByteArray?` — a copy of the precompiled THM of a
/// built-in skin and candidate palette, or null when there is none.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdThmBuiltin(
    env: *mut JNIEnv,
    _cls: JClass,
    skin_id: JByteArray,
    palette: JInt,
) -> JByteArray {
    // SAFETY: forwarded JNI `env` and `skin_id`.
    let Some(id) = (unsafe { read_bytes(env, skin_id) }).and_then(|b| String::from_utf8(b).ok()) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdThmBuiltin: null or non-UTF-8 skinId (code=-1)") };
        return std::ptr::null_mut();
    };
    let Ok(palette) = u8::try_from(palette) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdThmBuiltin: palette out of range (code=-1)") };
        return std::ptr::null_mut();
    };
    match meowpuut_kdl::builder::builtin_thm(&id, palette) {
        // SAFETY: forwarded JNI `env`.
        Some(bytes) => unsafe { new_byte_array(env, bytes) },
        None => std::ptr::null_mut(),
    }
}

/// `NativeEngine.mkdBuildThmFromLayoutState(handle: Long, layout: ByteArray): ByteArray` — the keyboard `MDL1` of an
/// opened THM at a packed `MKDLayoutState`.
///
/// # Safety
/// `env` is a valid JNI environment pointer; `handle` is a live handle from `mkdThmOpen`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdBuildThmFromLayoutState(
    env: *mut JNIEnv,
    _cls: JClass,
    handle: JLong,
    layout: JByteArray,
) -> JByteArray {
    if handle == 0 {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdBuildThmFromLayoutState: null handle (code=-1)") };
        return std::ptr::null_mut();
    }
    // SAFETY: a live handle from `mkdThmOpen`; the host does not close it while a build runs.
    let owned = unsafe { &*(handle as *const OwnedThm) };
    // SAFETY: forwarded JNI `env` and `layout`.
    let Some(layout_bytes) = (unsafe { read_bytes(env, layout) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdBuildThmFromLayoutState: null layout array (code=-1)") };
        return std::ptr::null_mut();
    };
    let state = match super::decode_layout_le(&layout_bytes) {
        Ok(l) => l,
        Err(reason) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, &format!("mkdBuildThmFromLayoutState: invalid layout (code=-1): {reason}")) };
            return std::ptr::null_mut();
        }
    };
    let thm = Thm::from_checked(&owned.bytes, owned.index.clone());
    match std::panic::catch_unwind(|| meowpuut_kdl::builder::build_keyboard_thm(&thm, &state)) {
        // SAFETY: forwarded JNI `env`.
        Ok(Ok(built)) => unsafe { new_byte_array(env, &built.mdl) },
        Ok(Err(e)) => {
            let code = match e {
                meowpuut_kdl::builder::ThmBuildError::ModlSchema => CODE_THM_VERSION,
                meowpuut_kdl::builder::ThmBuildError::Build(_) => CODE_SCRIPT,
            };
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, &format!("mkdBuildThmFromLayoutState failed (code={code}): {e}")) };
            std::ptr::null_mut()
        }
        Err(_) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_internal(env, "mkdBuildThmFromLayoutState") };
            std::ptr::null_mut()
        }
    }
}

/// `NativeEngine.mkdDenyCheck(text: ByteArray): Long` — `mkd_deny_check`: the file's `serial` (0 or more) for a whole
/// deny file, −1 otherwise. The host replaces its stored file only by a strictly larger serial.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdDenyCheck(
    env: *mut JNIEnv,
    _cls: JClass,
    text: JByteArray,
) -> JLong {
    // SAFETY: forwarded JNI `env` and `text`.
    let Some(t) = (unsafe { read_bytes(env, text) }) else { return -1 };
    let mut serial = 0u32;
    // SAFETY: `t` is a live slice for the call; `serial` is a local.
    let rc = unsafe { mkd_deny_check(t.as_ptr(), t.len(), &raw mut serial) };
    if rc == 0 { JLong::from(serial) } else { -1 }
}

/// `NativeEngine.mkdSafetyChoose(deny, thm, live, dark: Boolean, unconfirmed: Int): ByteArray?` — `mkd_safety_choose`:
/// byte 0 the tier (0 live, 1 still, 2 default), byte 1 the reason, then the still list at tier 1. Null when the call
/// failed (the host then draws live as before).
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdSafetyChoose(
    env: *mut JNIEnv,
    _cls: JClass,
    deny: JByteArray,
    thm_bytes: JByteArray,
    live: JByteArray,
    dark: u8,
    unconfirmed: JInt,
) -> JByteArray {
    // One array at a time: a failed read leaves a pending exception, and no further JNI call may follow it. A null deny
    // array is an empty deny file (the C ABI allows it; no deny file is the normal case).
    let deny = if deny.is_null() {
        Vec::new()
    } else {
        // SAFETY: forwarded JNI `env` and array.
        let Some(d) = (unsafe { read_bytes(env, deny) }) else { return std::ptr::null_mut() };
        d
    };
    // SAFETY: forwarded JNI `env` and array.
    let Some(thm) = (unsafe { read_bytes(env, thm_bytes) }) else { return std::ptr::null_mut() };
    // SAFETY: forwarded JNI `env` and array.
    let Some(live) = (unsafe { read_bytes(env, live) }) else { return std::ptr::null_mut() };
    let (mut tier, mut reason) = (0u8, 0u8);
    let mut still: *const u8 = std::ptr::null();
    let mut still_len = 0usize;
    // SAFETY: slices live for the call; the out pointers are locals.
    let rc = unsafe {
        mkd_safety_choose(
            deny.as_ptr(), deny.len(), thm.as_ptr(), thm.len(), live.as_ptr(), live.len(), dark,
            u8::try_from(unconfirmed.clamp(0, 255)).unwrap_or(255), &raw mut tier, &raw mut reason, &raw mut still, &raw mut still_len,
        )
    };
    if rc != 0 {
        return std::ptr::null_mut();
    }
    let mut out = vec![tier, reason];
    if tier == 1 && !still.is_null() {
        // SAFETY: `still` points into `thm`, `still_len` bytes, still alive.
        out.extend_from_slice(unsafe { std::slice::from_raw_parts(still, still_len) });
    }
    // SAFETY: forwarded JNI `env`.
    unsafe { new_byte_array(env, &out) }
}

/// Shared body of begin / confirm: the new ledger (and for begin the prior count first), or null on any failure
/// (a damaged THM writes nothing).
///
/// # Safety
/// `env` is a valid JNI environment pointer; arrays are valid or null.
#[allow(unsafe_code)]
unsafe fn ledger_call(env: *mut JNIEnv, ledger: JByteArray, thm_bytes: JByteArray, begin: bool, tier: u8) -> JByteArray {
    // One array at a time, for the same reason as `mkdSafetyChoose`: no JNI call after a failed read.
    // SAFETY: forwarded JNI `env` and array.
    let Some(ledger) = (unsafe { read_bytes(env, ledger) }) else { return std::ptr::null_mut() };
    // SAFETY: forwarded JNI `env` and array.
    let Some(thm) = (unsafe { read_bytes(env, thm_bytes) }) else { return std::ptr::null_mut() };
    let mut out = [0u8; 265];
    let mut len = 0usize;
    let mut prior = 0u8;
    // SAFETY: slices live for the call; `out` holds the 265 bytes the ABI asks for.
    let rc = unsafe {
        if begin {
            mkd_crash_begin(ledger.as_ptr(), ledger.len(), thm.as_ptr(), thm.len(), out.as_mut_ptr(), &raw mut len, &raw mut prior)
        } else {
            mkd_crash_confirm(ledger.as_ptr(), ledger.len(), thm.as_ptr(), thm.len(), out.as_mut_ptr(), &raw mut len, tier)
        }
    };
    if rc != 0 || len > out.len() {
        return std::ptr::null_mut();
    }
    let mut res = Vec::with_capacity(len + 1);
    if begin {
        res.push(prior);
    }
    res.extend_from_slice(&out[..len]);
    // SAFETY: forwarded JNI `env`.
    unsafe { new_byte_array(env, &res) }
}

/// `NativeEngine.mkdCrashBegin(ledger: ByteArray, thm: ByteArray): ByteArray?` — `mkd_crash_begin`: byte 0 the earlier
/// unconfirmed starts, then the new ledger; null when the THM container is damaged (nothing to persist).
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdCrashBegin(
    env: *mut JNIEnv,
    _cls: JClass,
    ledger: JByteArray,
    thm_bytes: JByteArray,
) -> JByteArray {
    // SAFETY: forwarded JNI `env` and arrays.
    unsafe { ledger_call(env, ledger, thm_bytes, true, 0) }
}

/// `NativeEngine.mkdCrashConfirm(ledger: ByteArray, thm: ByteArray, tier: Int): ByteArray?` — `mkd_crash_confirm`: the
/// new ledger; `tier` is the one drawn (live clears the count, still and default only undo this start).
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdCrashConfirm(
    env: *mut JNIEnv,
    _cls: JClass,
    ledger: JByteArray,
    thm_bytes: JByteArray,
    tier: JInt,
) -> JByteArray {
    // Null means "the THM is damaged"; a tier outside 0..=2 is the caller's bug and says so.
    let Some(tier) = u8::try_from(tier).ok().filter(|t| *t <= 2) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdCrashConfirm: tier must be 0, 1 or 2 (code=-1)") };
        return std::ptr::null_mut();
    };
    // SAFETY: forwarded JNI `env` and arrays.
    unsafe { ledger_call(env, ledger, thm_bytes, false, tier) }
}
