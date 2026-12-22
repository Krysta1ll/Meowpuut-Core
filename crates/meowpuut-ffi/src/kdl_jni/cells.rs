//! JNI mirrors of `kdl/cells.rs`.

use super::{read_bytes, read_ints, write_floats, JByteArray, JClass, JFloatArray, JInt, JIntArray, JNIEnv};
use crate::kdl::cells::cells_lay;

/// `NativeEngine.mkdCellsLay(spec: ByteArray, ask: IntArray, out: FloatArray): Int` — `mkd_cells_lay`; `ask` holds the raw
/// bits of its floats. −1 for a spec or request that is not sound, or an `out` too short.
///
/// # Safety
/// Called by the JVM with its own environment and arrays.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdCellsLay(env: *mut JNIEnv, _cls: JClass, spec: JByteArray, ask: JIntArray, out: JFloatArray) -> JInt {
    // SAFETY: forwarded JNI `env` and array references.
    let (Some(spec), Some(ask)) = (unsafe { read_bytes(env, spec) }, unsafe { read_ints(env, ask) }) else { return -1 };
    let ask: Vec<f32> = ask.iter().map(|v| f32::from_bits(*v as u32)).collect();
    let Some(laid) = cells_lay(&spec, &ask) else { return -1 };
    // SAFETY: as above.
    if unsafe { write_floats(env, out, &laid) } { laid.len() as JInt } else { -1 }
}

/// `NativeEngine.mkdCellsWord(text: ByteArray): Int` — `mkd_cells_word`.
///
/// # Safety
/// As [`Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdCellsLay`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdCellsWord(env: *mut JNIEnv, _cls: JClass, text: JByteArray) -> JInt {
    // SAFETY: forwarded JNI `env` and array reference.
    let Some(bytes) = (unsafe { read_bytes(env, text) }) else { return -1 };
    std::str::from_utf8(&bytes).map_or(-1, meowpuut_kdl::builder::cells::word_cells)
}
