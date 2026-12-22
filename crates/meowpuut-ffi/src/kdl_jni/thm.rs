//! JNI mirrors of `kdl/thm.rs` (`NativeEngine.mkdAbiVersion`, `mkdThm*`), plan C2. Android has no shared mapping to
//! lend, so `mkdThmOpen` copies the bytes into the handle. `mkdBuildThm` comes with C3's layout ids.

use meowpuut_kdl::builder::{compile_thm, compile_thm_with_font, params_from_json, ThmCompileOptions, ThmFont};
use meowpuut_kdl::thm::{self, Tag, ThmIndex};

use super::{
    new_byte_array, read_byte_arrays, read_bytes, read_ints, throw_arg, throw_internal, JByteArray, JClass, JInt,
    JIntArray, JObjectArray, JNIEnv,
};
use crate::kdl::thm::{
    append_stills, compile_cancel, compile_code, diag_json, mkd_cancel_token_cancel, mkd_cancel_token_free, mkd_cancel_token_new, MKDCancelToken,
    ABI_VERSION, THM_NO_DEADLINE,
};

type JLong = i64;

/// A THM the IME opened: its own copy of the bytes and their checked directory.
pub(super) struct OwnedThm {
    pub(super) bytes: Box<[u8]>,
    pub(super) index: ThmIndex,
    /// The solved pages and cells of this handle (`kdl_jni/layout.rs`); released by `mkd_release_bakes`.
    pub(super) layout: std::sync::Arc<crate::kdl::layout::LayoutSlot>,
}

/// `NativeEngine.mkdAbiVersion(): Int` — `mkd_abi_version`.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdAbiVersion(_env: *mut JNIEnv, _cls: JClass) -> JInt {
    ABI_VERSION as JInt
}

/// `NativeEngine.mkdThmCompile(meowSrc: ByteArray, paramsJson: ByteArray?): ByteArray` — `mkd_thm_compile`; a
/// rejected source throws `IllegalArgumentException` carrying the code and the JSON report.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdThmCompile(
    env: *mut JNIEnv,
    _cls: JClass,
    meow_src: JByteArray,
    params_json: JByteArray,
) -> JByteArray {
    // SAFETY: forwarded JNI `env` and array.
    let Some(src) = (unsafe { read_bytes(env, meow_src) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdThmCompile: null meowSrc (code=-1)") };
        return std::ptr::null_mut();
    };
    // SAFETY: forwarded JNI `env` and array; a null array is no overrides.
    let params = if params_json.is_null() { Some(Vec::new()) } else { unsafe { read_bytes(env, params_json) } };
    let (Ok(src), Some(params)) = (String::from_utf8(src), params.as_deref().and_then(params_from_json)) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdThmCompile: source not UTF-8 or params not a JSON object (code=-1)") };
        return std::ptr::null_mut();
    };
    match std::panic::catch_unwind(|| compile_thm(&src, &params, ThmCompileOptions::default())) {
        // SAFETY: forwarded JNI `env`.
        Ok(Ok(c)) => unsafe { new_byte_array(env, &c.bytes) },
        Ok(Err(e)) => {
            let msg = format!("mkdThmCompile: rejected (code={}) {}", compile_code(&e), diag_json(&e));
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, &msg) };
            std::ptr::null_mut()
        }
        Err(_) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_internal(env, "mkdThmCompile") };
            std::ptr::null_mut()
        }
    }
}

/// `NativeEngine.mkdThmVerify(thm: ByteArray): Int` — `mkd_thm_verify`.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdThmVerify(
    env: *mut JNIEnv,
    _cls: JClass,
    thm_bytes: JByteArray,
) -> JInt {
    // SAFETY: forwarded JNI `env` and array.
    let Some(bytes) = (unsafe { read_bytes(env, thm_bytes) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdThmVerify: null thm (code=-1)") };
        return -1;
    };
    thm::index(&bytes).map_or_else(|e| e.code(), |_| 0)
}

/// `NativeEngine.mkdThmOpen(thm: ByteArray): Long` — `mkd_thm_open` over a copy; a THM it cannot use throws
/// `IllegalArgumentException` with `MKD_E_THM_FORMAT` / `MKD_E_THM_VERSION` (the IME then uses the static snapshot).
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdThmOpen(
    env: *mut JNIEnv,
    _cls: JClass,
    thm_bytes: JByteArray,
) -> JLong {
    // SAFETY: forwarded JNI `env` and array.
    let Some(bytes) = (unsafe { read_bytes(env, thm_bytes) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdThmOpen: null thm (code=-1)") };
        return 0;
    };
    match thm::index(&bytes) {
        Ok(index) => Box::into_raw(Box::new(OwnedThm { bytes: bytes.into_boxed_slice(), index, layout: crate::kdl::layout::new_slot() })) as JLong,
        Err(e) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, &format!("mkdThmOpen: {e} (code={})", e.code())) };
            0
        }
    }
}

/// `NativeEngine.mkdThmClose(handle: Long)` — `mkd_thm_close`; 0 is fine.
///
/// # Safety
/// `handle` is 0 or a live handle from `mkdThmOpen`, closed once.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdThmClose(
    _env: *mut JNIEnv,
    _cls: JClass,
    handle: JLong,
) {
    if handle != 0 {
        // SAFETY: came from Box::into_raw in mkdThmOpen, closed once per the caller contract.
        drop(unsafe { Box::from_raw(handle as *mut OwnedThm) });
    }
}

/// `NativeEngine.mkdThmSection(handle: Long, tag: ByteArray): ByteArray?` — a copy of a host-visible section, or
/// null when absent (`mkd_thm_section`).
///
/// # Safety
/// `env` is a valid JNI environment pointer; `handle` is a live handle from `mkdThmOpen`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdThmSection(
    env: *mut JNIEnv,
    _cls: JClass,
    handle: JLong,
    tag: JByteArray,
) -> JByteArray {
    // SAFETY: forwarded JNI `env` and array.
    let tag = (unsafe { read_bytes(env, tag) }).and_then(|t| <[u8; 4]>::try_from(t).ok());
    let (Some(tag), false) = (tag, handle == 0) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdThmSection: null handle or tag not 4 bytes (code=-1)") };
        return std::ptr::null_mut();
    };
    let tag = Tag(tag);
    if matches!(tag, Tag::MODL | Tag::LAYO | Tag::PRMS) {
        return std::ptr::null_mut();
    }
    // SAFETY: a live handle per the caller contract.
    let h = unsafe { &*(handle as *const OwnedThm) };
    match h.index.find(tag) {
        // SAFETY: forwarded JNI `env`.
        Some(s) => unsafe { new_byte_array(env, &h.bytes[s.offset as usize..(s.offset + s.len) as usize]) },
        None => std::ptr::null_mut(),
    }
}

/// `NativeEngine.mkdThmSnapshot(thm: ByteArray, dark: Boolean): ByteArray?` — `mkd_thm_snapshot`: a copy of the
/// static snapshot, null when the THM carries none; a damaged file throws with `MKD_E_THM_FORMAT`.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdThmSnapshot(
    env: *mut JNIEnv,
    _cls: JClass,
    thm_bytes: JByteArray,
    dark: u8,
) -> JByteArray {
    // SAFETY: forwarded JNI `env` and array.
    let Some(bytes) = (unsafe { read_bytes(env, thm_bytes) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdThmSnapshot: null thm (code=-1)") };
        return std::ptr::null_mut();
    };
    match thm::snapshot(&bytes, dark != 0) {
        // SAFETY: forwarded JNI `env`.
        Ok(Some(list)) => unsafe { new_byte_array(env, list) },
        Ok(None) => std::ptr::null_mut(),
        Err(e) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, &format!("mkdThmSnapshot: {e} (code={})", e.code())) };
            std::ptr::null_mut()
        }
    }
}

/// `NativeEngine.mkdThmTakeViewMisses(): FloatArray` — `mkd_thm_take_view_misses`: `w0, h0, w1, h1, …`.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdThmTakeViewMisses(env: *mut JNIEnv, _cls: JClass) -> super::JFloatArray {
    let flat: Vec<f32> = meowpuut_kdl::builder::take_view_misses().into_iter().flat_map(|(w, h)| [w, h]).collect();
    let Ok(len) = super::JSize::try_from(flat.len()) else { return std::ptr::null_mut() };
    // SAFETY: `env` is valid for this JNI call.
    let new_raw = unsafe { super::vtable_ptr(env, super::SLOT_NEW_FLOAT_ARRAY) };
    // SAFETY: slot 181 in `JNINativeInterface` has exact signature `NewFloatArrayFn`.
    let new_arr: super::NewFloatArrayFn = unsafe { std::mem::transmute(new_raw) };
    // SAFETY: `len >= 0`.
    let out = unsafe { new_arr(env, len) };
    // SAFETY: `out` (when non-null) has length `len == flat.len()`.
    if out.is_null() || !unsafe { super::write_floats(env, out, &flat) } {
        return std::ptr::null_mut();
    }
    out
}

/// `NativeEngine.mkdThmCompileFont(meowSrc, paramsJson?, face, faceIndex: Int, flags: Int, extraCps: ByteArray?,
/// missingOut: IntArray?): ByteArray` — `mkd_thm_compile_font`. `flags` bit0 legends, bit1 candidates; `extraCps` are
/// little-endian `u32` codepoints. `missingOut[0]` gets how many codepoints the font lacks and the rest as many of
/// them as fit (a run holding one is drawn in the system's type). Rejections throw as `mkdThmCompile` does.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdThmCompileFont(
    env: *mut JNIEnv,
    _cls: JClass,
    meow_src: JByteArray,
    params_json: JByteArray,
    face: JByteArray,
    face_index: JInt,
    flags: JInt,
    extra_cps: JByteArray,
    missing_out: super::JIntArray,
) -> JByteArray {
    // SAFETY: forwarded JNI `env` and arrays; a null array is none.
    let src = unsafe { read_bytes(env, meow_src) };
    // SAFETY: as above.
    let params = if params_json.is_null() { Some(Vec::new()) } else { unsafe { read_bytes(env, params_json) } };
    // SAFETY: as above.
    let face = unsafe { read_bytes(env, face) };
    // SAFETY: as above.
    let extra = if extra_cps.is_null() { Some(Vec::new()) } else { unsafe { read_bytes(env, extra_cps) } };
    let parsed = (|| {
        let src = String::from_utf8(src?).ok()?;
        let params = params_from_json(&params?)?;
        let (face, extra) = (face?, extra?);
        let flags = u32::try_from(flags).ok().filter(|f| f & !3 == 0)?;
        let face_index = u32::try_from(face_index).ok()?;
        if face.is_empty() || extra.len() % 4 != 0 {
            return None;
        }
        let extra = extra.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        Some((src, params, ThmFont { face, face_index, legends: flags & 1 != 0, candidates: flags & 2 != 0, extra }))
    })();
    let Some((src, params, font)) = parsed else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdThmCompileFont: bad argument (code=-1)") };
        return std::ptr::null_mut();
    };
    match std::panic::catch_unwind(|| compile_thm_with_font(&src, &params, ThmCompileOptions::default(), Some(&font))) {
        Ok(Ok(c)) => {
            if !missing_out.is_null() {
                let mut ints = vec![c.font_missing.len() as JInt];
                ints.extend(c.font_missing.iter().map(|&cp| cp as JInt));
                // SAFETY: forwarded JNI `env` and array; what does not fit is left out, the count says how many.
                let room = unsafe { super::array_len(env, missing_out) }.unwrap_or(0);
                ints.truncate(room);
                // SAFETY: as above.
                let _ = unsafe { super::write_ints(env, missing_out, &ints) };
            }
            // SAFETY: forwarded JNI `env`.
            unsafe { new_byte_array(env, &c.bytes) }
        }
        Ok(Err(e)) => {
            let msg = format!("mkdThmCompileFont: rejected (code={}) {}", compile_code(&e), diag_json(&e));
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, &msg) };
            std::ptr::null_mut()
        }
        Err(_) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_internal(env, "mkdThmCompileFont") };
            std::ptr::null_mut()
        }
    }
}

/// `NativeEngine.mkdThmCompileWithAssets(meowSrc: ByteArray, paramsJson: ByteArray?, soundSha256s: ByteArray?,
/// soundByteLens: IntArray?, motionSha256s: ByteArray?, motionFiles: Array<ByteArray>?): ByteArray` —
/// `mkd_thm_compile_with_options` (without font subsetting): returns `[u32 LE thm_len][thm_bytes][u32 LE still_count]
/// {[32B sha256][u32 LE png_len][png_bytes]}...`. Rejections throw `IllegalArgumentException` carrying the code and
/// JSON diagnostics. No token and no wall-clock limit: `mkdThmCompileWithOptions` with `0, 0`.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdThmCompileWithAssets(
    env: *mut JNIEnv,
    _cls: JClass,
    meow_src: JByteArray,
    params_json: JByteArray,
    sound_sha256s: JByteArray,
    sound_byte_lens: JIntArray,
    motion_sha256s: JByteArray,
    motion_files: JObjectArray,
) -> JByteArray {
    // SAFETY: forwarded JNI `env` and arrays.
    unsafe {
        compile_with_assets(
            env,
            "mkdThmCompileWithAssets",
            meow_src,
            params_json,
            sound_sha256s,
            sound_byte_lens,
            motion_sha256s,
            motion_files,
            std::ptr::null(),
            THM_NO_DEADLINE,
        )
    }
}

/// `NativeEngine.mkdThmCompileWithOptions(meowSrc, paramsJson?, soundSha256s?, soundByteLens?, motionSha256s?,
/// motionFiles?, cancelToken: Long, deadlineMs: Int): ByteArray` — `mkdThmCompileWithAssets` that `cancelToken`
/// (0, or one from `mkdCancelTokenNew`) stops, with a wall-clock limit of `deadlineMs` from its start (0: none; only an
/// interactive preview sets one, an install build must not be refused for being slow). A stopped compile throws with
/// code -8 and `E-BUD-002` in its report: not judged, never a pass. A negative `deadlineMs` throws with code -1.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread; `cancel_token` is 0 or a live token from
/// `mkdCancelTokenNew`.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdThmCompileWithOptions(
    env: *mut JNIEnv,
    _cls: JClass,
    meow_src: JByteArray,
    params_json: JByteArray,
    sound_sha256s: JByteArray,
    sound_byte_lens: JIntArray,
    motion_sha256s: JByteArray,
    motion_files: JObjectArray,
    cancel_token: JLong,
    deadline_ms: JInt,
) -> JByteArray {
    let Ok(deadline_ms) = u32::try_from(deadline_ms) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdThmCompileWithOptions: negative deadlineMs (code=-1)") };
        return std::ptr::null_mut();
    };
    // SAFETY: forwarded JNI `env`, arrays and token.
    unsafe {
        compile_with_assets(
            env,
            "mkdThmCompileWithOptions",
            meow_src,
            params_json,
            sound_sha256s,
            sound_byte_lens,
            motion_sha256s,
            motion_files,
            cancel_token as *const MKDCancelToken,
            deadline_ms,
        )
    }
}

/// `NativeEngine.mkdCancelTokenNew(): Long` — `mkd_cancel_token_new`: an unraised token for
/// `mkdThmCompileWithOptions`. Free it with `mkdCancelTokenFree`.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdCancelTokenNew(_env: *mut JNIEnv, _cls: JClass) -> JLong {
    mkd_cancel_token_new() as JLong
}

/// `NativeEngine.mkdCancelTokenCancel(token: Long)` — `mkd_cancel_token_cancel`: from any thread, any number of times;
/// each compile given the token stops at its next check. 0 is ignored.
///
/// # Safety
/// `token` is 0 or a live token from `mkdCancelTokenNew`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdCancelTokenCancel(_env: *mut JNIEnv, _cls: JClass, token: JLong) {
    // SAFETY: 0 (NULL) or live per the caller contract.
    unsafe { mkd_cancel_token_cancel(token as *const MKDCancelToken) };
}

/// `NativeEngine.mkdCancelTokenFree(token: Long)` — `mkd_cancel_token_free`; 0 is fine. A compile still running with
/// the token keeps its own reference to the flag.
///
/// # Safety
/// `token` is 0 or a token from `mkdCancelTokenNew`, freed once and not used after.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdCancelTokenFree(_env: *mut JNIEnv, _cls: JClass, token: JLong) {
    // SAFETY: 0 (NULL) or from mkdCancelTokenNew, freed once per the caller contract.
    unsafe { mkd_cancel_token_free(token as *mut MKDCancelToken) };
}

/// The compile `mkdThmCompileWithAssets` and `mkdThmCompileWithOptions` share; `name` heads its exceptions.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread; `cancel_token` is NULL or a live token.
#[allow(unsafe_code, clippy::too_many_arguments)]
unsafe fn compile_with_assets(
    env: *mut JNIEnv,
    name: &str,
    meow_src: JByteArray,
    params_json: JByteArray,
    sound_sha256s: JByteArray,
    sound_byte_lens: JIntArray,
    motion_sha256s: JByteArray,
    motion_files: JObjectArray,
    cancel_token: *const MKDCancelToken,
    deadline_ms: u32,
) -> JByteArray {
    // SAFETY: forwarded JNI `env` and arrays; null optional arrays mean empty.
    let src = unsafe { read_bytes(env, meow_src) };
    // SAFETY: as above.
    let params = if params_json.is_null() { Some(Vec::new()) } else { unsafe { read_bytes(env, params_json) } };
    // SAFETY: as above.
    let sound_shas = if sound_sha256s.is_null() { Some(Vec::new()) } else { unsafe { read_bytes(env, sound_sha256s) } };
    // SAFETY: as above.
    let sound_lens = if sound_byte_lens.is_null() { Some(Vec::new()) } else { unsafe { read_ints(env, sound_byte_lens) } };
    // SAFETY: as above.
    let motion_shas = if motion_sha256s.is_null() { Some(Vec::new()) } else { unsafe { read_bytes(env, motion_sha256s) } };
    // SAFETY: as above.
    let motion_blobs = if motion_files.is_null() { Some(Vec::new()) } else { unsafe { read_byte_arrays(env, motion_files) } };

    let parsed = (|| {
        let src = String::from_utf8(src?).ok()?;
        let params = params_from_json(&params?)?;
        let (sound_shas, sound_lens) = (sound_shas?, sound_lens?);
        if sound_shas.len() != sound_lens.len().checked_mul(32)? {
            return None;
        }
        let mut sounds = Vec::with_capacity(sound_lens.len());
        for (&sha, &len) in sound_shas.as_chunks::<32>().0.iter().zip(&sound_lens) {
            let byte_len = u32::try_from(len).ok()?;
            sounds.push((sha, byte_len));
        }
        let (motion_shas, motion_blobs) = (motion_shas?, motion_blobs?);
        if motion_shas.len() != motion_blobs.len().checked_mul(32)? {
            return None;
        }
        let mut motion_bg_files = Vec::with_capacity(motion_blobs.len());
        for (&sha, bytes) in motion_shas.as_chunks::<32>().0.iter().zip(motion_blobs) {
            motion_bg_files.push((sha, bytes));
        }
        Some((src, params, sounds, motion_bg_files))
    })();
    let Some((src, params, sounds, motion_bg_files)) = parsed else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, &format!("{name}: bad argument (code=-1)")) };
        return std::ptr::null_mut();
    };
    match std::panic::catch_unwind(|| {
        // SAFETY: NULL or a live token per the caller contract.
        let cancel = unsafe { compile_cancel(cancel_token, deadline_ms) };
        let opts = ThmCompileOptions { cancel, sounds, motion_bg_files, ..ThmCompileOptions::default() };
        compile_thm(&src, &params, opts)
    }) {
        Ok(Ok(c)) => {
            let Ok(thm_len) = u32::try_from(c.bytes.len()) else {
                // SAFETY: forwarded JNI `env`.
                unsafe { throw_arg(env, &format!("{name}: THM exceeds u32::MAX (code=-7)")) };
                return std::ptr::null_mut();
            };
            let mut packed = Vec::with_capacity(4 + c.bytes.len() + 4);
            packed.extend_from_slice(&thm_len.to_le_bytes());
            packed.extend_from_slice(&c.bytes);
            if let Err(code) = append_stills(&mut packed, &c.stills) {
                // SAFETY: forwarded JNI `env`.
                unsafe { throw_arg(env, &format!("{name}: stills exceed u32::MAX (code={code})")) };
                return std::ptr::null_mut();
            }
            // SAFETY: forwarded JNI `env`.
            unsafe { new_byte_array(env, &packed) }
        }
        Ok(Err(e)) => {
            let msg = format!("{name}: rejected (code={}) {}", compile_code(&e), diag_json(&e));
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, &msg) };
            std::ptr::null_mut()
        }
        Err(_) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_internal(env, name) };
            std::ptr::null_mut()
        }
    }
}
