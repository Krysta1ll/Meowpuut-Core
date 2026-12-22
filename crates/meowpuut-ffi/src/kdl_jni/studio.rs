//! JNI mirrors of `kdl/studio.rs` (`NativeEngine.mkdStudio*`). A rejected request throws
//! `IllegalArgumentException` whose message starts with the code (`code=-40`) and carries the answer's JSON, so the
//! studio shows the reason; an accepted one returns the JSON.

use meowpuut_studio_api::{dispatch, Answer, StudioSession};

use super::{new_byte_array, read_bytes, throw_arg, throw_internal, JByteArray, JClass, JNIEnv};

type JLong = i64;

/// The answer's document, or a thrown exception carrying code and document.
///
/// # Safety
/// `env` is the call's valid `JNIEnv`.
#[allow(unsafe_code)]
unsafe fn give(env: *mut JNIEnv, name: &str, a: &Answer) -> JByteArray {
    let doc = serde_json::to_vec(&a.body).expect("a JSON value serialises");
    if a.code == 0 {
        // SAFETY: forwarded JNI `env`.
        return unsafe { new_byte_array(env, &doc) };
    }
    // SAFETY: forwarded JNI `env`.
    unsafe { throw_arg(env, &format!("{name}: code={} {}", a.code, String::from_utf8_lossy(&doc))) };
    std::ptr::null_mut()
}

/// `NativeEngine.mkdStudioRequest(json: ByteArray): ByteArray` — `mkd_studio_request`.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdStudioRequest(env: *mut JNIEnv, _cls: JClass, json: JByteArray) -> JByteArray {
    // SAFETY: forwarded JNI `env` and array.
    let Some(bytes) = (unsafe { read_bytes(env, json) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdStudioRequest: null json (code=-1)") };
        return std::ptr::null_mut();
    };
    match std::panic::catch_unwind(|| dispatch(&bytes)) {
        // SAFETY: forwarded JNI `env`.
        Ok(a) => unsafe { give(env, "mkdStudioRequest", &a) },
        Err(_) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_internal(env, "mkdStudioRequest") };
            std::ptr::null_mut()
        }
    }
}

/// `NativeEngine.mkdStudioOpen(src: ByteArray): Long` — `mkd_studio_open`; a source that does not check throws with
/// `code=-43` and `{"diagnostics": …}`.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdStudioOpen(env: *mut JNIEnv, _cls: JClass, src: JByteArray) -> JLong {
    // SAFETY: forwarded JNI `env` and array.
    let Some(bytes) = (unsafe { read_bytes(env, src) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdStudioOpen: null src (code=-1)") };
        return 0;
    };
    match std::panic::catch_unwind(|| StudioSession::open(&bytes)) {
        Ok(Ok(session)) => Box::into_raw(Box::new(session)) as JLong,
        Ok(Err(a)) => {
            // SAFETY: forwarded JNI `env`.
            let _ = unsafe { give(env, "mkdStudioOpen", &a) };
            0
        }
        Err(_) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_internal(env, "mkdStudioOpen") };
            0
        }
    }
}

/// `NativeEngine.mkdStudioSessionRequest(handle: Long, json: ByteArray): ByteArray` — `mkd_studio_session_request`.
///
/// # Safety
/// `env` is a valid JNI environment pointer; `handle` is a live handle from `mkdStudioOpen`, not used by two calls at
/// once.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdStudioSessionRequest(
    env: *mut JNIEnv,
    _cls: JClass,
    handle: JLong,
    json: JByteArray,
) -> JByteArray {
    // SAFETY: forwarded JNI `env` and array.
    let bytes = unsafe { read_bytes(env, json) };
    let (Some(bytes), false) = (bytes, handle == 0) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdStudioSessionRequest: null handle or json (code=-1)") };
        return std::ptr::null_mut();
    };
    // SAFETY: a live handle per the caller contract.
    let session = unsafe { &mut *(handle as *mut StudioSession) };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| session.request(&bytes))) {
        // SAFETY: forwarded JNI `env`.
        Ok(a) => unsafe { give(env, "mkdStudioSessionRequest", &a) },
        Err(_) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_internal(env, "mkdStudioSessionRequest") };
            std::ptr::null_mut()
        }
    }
}

/// `NativeEngine.mkdStudioClose(handle: Long)` — `mkd_studio_close`; 0 is fine.
///
/// # Safety
/// `handle` is 0 or a live handle from `mkdStudioOpen`, closed once.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdStudioClose(_env: *mut JNIEnv, _cls: JClass, handle: JLong) {
    if handle != 0 {
        // SAFETY: came from Box::into_raw in mkdStudioOpen, closed once per the caller contract.
        drop(unsafe { Box::from_raw(handle as *mut StudioSession) });
    }
}
