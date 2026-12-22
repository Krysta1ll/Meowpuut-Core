//! JNI mirrors of `kdl/scene.rs` (`NativeEngine.mkdScene*`) and of `mkd_set_moment`. The handle is a `jlong`; the Kotlin owner closes it once.

use super::{new_byte_array, read_bytes, throw_arg, write_floats, JByteArray, JClass, JFloat, JFloatArray, JInt, JNIEnv};
use crate::kdl::scene::{mkd_scene_free, mkd_scene_new, MKDScene, MKD_POSE_FLOATS};

type JLong = i64;
type JDouble = f64;

/// # Safety
/// `handle` is a live `mkdSceneNew` value used by one thread at a time.
#[allow(unsafe_code)]
unsafe fn scene<'a>(handle: JLong) -> Option<&'a mut MKDScene> {
    // SAFETY: forwarded caller contract.
    unsafe { (handle as *mut MKDScene).as_mut() }
}

/// `NativeEngine.mkdSceneNew(): Long`
#[allow(unsafe_code)]
#[no_mangle]
pub extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdSceneNew(_env: *mut JNIEnv, _cls: JClass) -> JLong {
    mkd_scene_new() as JLong
}

/// `NativeEngine.mkdSceneFree(scene: Long)`
///
/// # Safety
/// `handle` came from `mkdSceneNew` and is not used again.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdSceneFree(_env: *mut JNIEnv, _cls: JClass, handle: JLong) {
    // SAFETY: forwarded caller contract.
    unsafe { mkd_scene_free(handle as *mut MKDScene) };
}

/// `NativeEngine.mkdSceneLoad(scene: Long, mdl: ByteArray, nowMs: Double): Int` — the number of poses.
///
/// # Safety
/// `env` is a valid JNI environment; `handle` as [`scene`]. The list passed `mkdValidate` or came from a build.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdSceneLoad(env: *mut JNIEnv, _cls: JClass, handle: JLong, mdl: JByteArray, now_ms: JDouble) -> JInt {
    // SAFETY: forwarded caller contract.
    match (unsafe { scene(handle) }, unsafe { read_bytes(env, mdl) }) {
        (Some(s), Some(list)) if now_ms.is_finite() => s.load(&list, now_ms) as JInt,
        _ => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, "mkdSceneLoad: null scene or list, or a bad time (code=-1)") };
            -1
        }
    }
}

/// `NativeEngine.mkdSceneTell(scene: Long, kind: Int, key: Int, x: Float, nowMs: Double): Int`
///
/// # Safety
/// As [`scene`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdSceneTell(_env: *mut JNIEnv, _cls: JClass, handle: JLong, kind: JInt, key: JInt, x: JFloat, now_ms: JDouble) -> JInt {
    // SAFETY: forwarded caller contract.
    match (unsafe { scene(handle) }, u8::try_from(kind), u16::try_from(key)) {
        (Some(s), Ok(kind), Ok(key)) if now_ms.is_finite() && x.is_finite() => s.tell(kind, key, x, now_ms),
        _ => -1,
    }
}

/// `NativeEngine.mkdSceneFrame(scene: Long, nowMs: Double, out: FloatArray): Int` — `out[0]` is the wait, then seven
/// floats for each pose; the array must hold `1 + 7 * poses` of them. The number of poses.
///
/// # Safety
/// `env` is a valid JNI environment; `handle` as [`scene`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdSceneFrame(env: *mut JNIEnv, _cls: JClass, handle: JLong, now_ms: JDouble, out: JFloatArray) -> JInt {
    // SAFETY: forwarded caller contract.
    let Some(s) = (unsafe { scene(handle) }).filter(|_| now_ms.is_finite()) else { return -1 };
    let floats = s.frame_floats(now_ms);
    // SAFETY: forwarded JNI `env` and `out`.
    unsafe { write_floats(env, out, floats) };
    (floats.len() / MKD_POSE_FLOATS) as JInt
}

/// `NativeEngine.mkdSceneLive(scene: Long, nowMs: Double, out: FloatArray): Int` — `mkd_scene_live`; the array holds
/// [`MKD_LIVE_FLOATS`] of them.
///
/// # Safety
/// `env` is a valid JNI environment; `handle` as [`scene`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdSceneLive(env: *mut JNIEnv, _cls: JClass, handle: JLong, now_ms: JDouble, out: JFloatArray) -> JInt {
    // SAFETY: forwarded caller contract.
    let Some(s) = (unsafe { scene(handle) }).filter(|_| now_ms.is_finite()) else { return -1 };
    let Some(live) = s.live(now_ms) else { return 0 };
    // SAFETY: forwarded JNI `env` and `out`.
    unsafe { write_floats(env, out, &live) };
    1
}

/// `NativeEngine.mkdSceneField(scene: Long, revision: Int): ByteArray?` — `mkd_scene_field`: width, height and revision
/// (three little-endian `u32`), then the pixels. Null when the list has no `FIELD`, or the host has this `revision`.
///
/// # Safety
/// `env` is a valid JNI environment; `handle` as [`scene`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdSceneField(env: *mut JNIEnv, _cls: JClass, handle: JLong, revision: JInt) -> JByteArray {
    // SAFETY: forwarded caller contract.
    let Some((w, h, rev, pixels)) = (unsafe { scene(handle) }).and_then(|s| s.picture()).filter(|p| p.2 != revision as u32) else {
        return std::ptr::null_mut();
    };
    let mut bytes: Vec<u8> = [w as u32, h as u32, rev].iter().flat_map(|v| v.to_le_bytes()).collect();
    bytes.extend_from_slice(pixels);
    // SAFETY: forwarded JNI `env`.
    unsafe { new_byte_array(env, &bytes) }
}

/// `NativeEngine.mkdSetMoment(minute: Int, year: Int, month: Int, day: Int): Int` — `mkd_set_moment`.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdSetMoment(_env: *mut JNIEnv, _cls: JClass, minute: JInt, year: JInt, month: JInt, day: JInt) -> JInt {
    match (u16::try_from(minute), u16::try_from(year), u8::try_from(month), u8::try_from(day)) {
        (Ok(minute), Ok(year), Ok(month), Ok(day)) => crate::kdl::mkd_set_moment(minute, year, month, day),
        _ => -1,
    }
}
