//! App-only C and JNI ABI for canonical posters, the interaction preview and
//! the output gate (`mpl_poster_*`, `LANGUAGE.md` §8.5, §7 step 13). The
//! keyboard never links this module: it only replays the stored `.mdl`.

use std::ffi::CString;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;

use meowpuut_kdl::poster::{self, BakeError, MotionLists, PackError, Packed, StaticWhy, Which};
use meowpuut_script::host::HostId;
use meowpuut_script::mbc::vm::{VmEnv, VmError, VmTrap};

use crate::kdl::{buffer_out, MKDBuffer};
use crate::vm::{
    diagnostics_json, jni_array_len, jni_new_byte_array, jni_put_first_bytes, jni_read_bytes, jni_slot, jni_write_ints,
    slice_in, slice_out, JNI_GET_INT_ARRAY_REGION,
    read_env, unpack_rgba_u32, write_len, JObject, JniEnv, MPLVmEnv, MPL_VM_E_ARG, MPL_VM_E_BUFFER, MPL_VM_E_COMPILE,
    MPL_VM_E_HOST_ABI, MPL_VM_E_NULL, MPL_VM_E_PANIC, MPL_VM_E_TRAP, MPL_VM_E_VERIFY, MPL_VM_OK,
    MPL_VM_OUT_OF_FUEL,
};

/// The output gate hit (`E-SAF-003`, see the diagnostics JSON); no list is returned.
pub const MPL_POSTER_E_GATE: i32 = -11;
/// `which` for [`mpl_poster_bake`]: the canonical poster.
pub const MPL_POSTER_CANONICAL: u8 = 0;
/// `which` for [`mpl_poster_bake`]: the interaction preview. A host granting
/// neither `pads` nor `touch` has none: `MPL_VM_E_ARG`.
pub const MPL_POSTER_PREVIEW: u8 = 1;

fn status_and_diag(err: BakeError) -> (i32, Option<CString>) {
    match err {
        BakeError::Compile { source, report } => (MPL_VM_E_COMPILE, Some(diagnostics_json(&source, false, &report, None))),
        BakeError::Vm(VmError::Verify(_)) => (MPL_VM_E_VERIFY, None),
        BakeError::Vm(VmError::UnknownHostFn { .. } | VmError::HostArity { .. }) => (MPL_VM_E_HOST_ABI, None),
        BakeError::Vm(VmError::UnsupportedHost { .. } | VmError::BadEnv { .. }) | BakeError::NoInput => (MPL_VM_E_ARG, None),
        BakeError::Trap(VmTrap::OutOfFuel) => (MPL_VM_OUT_OF_FUEL, None),
        BakeError::Trap(VmTrap::BadStringHandle { .. }) => (MPL_VM_E_TRAP, None),
        BakeError::Gate { code, why } => (MPL_POSTER_E_GATE, Some(gate_diag(code, why))),
    }
}

/// The diagnostics JSON of an output-gate hit.
fn gate_diag(code: meowpuut_script::Code, why: &str) -> CString {
    let doc = serde_json::json!({ "ok": false, "diagnostics": [{
        "code": code.as_str(),
        "severity": "error",
        "title_zh": code.title_zh(),
        "message": why,
    }]});
    CString::new(doc.to_string()).expect("serde_json escapes NUL")
}

/// The user's kit and appearance from `e` (§8.5 menu thumbnail).
fn user_look(e: &MPLVmEnv) -> VmEnv {
    let mut env = VmEnv::default();
    env.scheme = e.scheme;
    for (dst, &rgba) in env.kit_colors.iter_mut().zip(e.kit_rgba.iter()) {
        *dst = unpack_rgba_u32(rgba);
    }
    env.kit_radius = e.kit_radius;
    env.kit_stroke = e.kit_stroke;
    env.kit_font = e.kit_font;
    env
}

/// Bakes and maps the outcome to a status, the list and the diagnostics.
fn bake_inner(src: &[u8], host: u32, which: u8, user: Option<VmEnv>) -> (i32, Option<Vec<u8>>, Option<CString>) {
    let Ok(source) = std::str::from_utf8(src) else {
        return (MPL_VM_E_ARG, None, None);
    };
    let Some(&host_id) = HostId::ALL.get(host as usize) else {
        return (MPL_VM_E_ARG, None, None);
    };
    let which = match which {
        MPL_POSTER_CANONICAL => Which::Poster,
        MPL_POSTER_PREVIEW => Which::Preview,
        _ => return (MPL_VM_E_ARG, None, None),
    };
    match poster::bake(source, host_id, which, user.as_ref()) {
        Ok(mdl) => (MPL_VM_OK, Some(mdl), None),
        Err(e) => {
            let (code, diag) = status_and_diag(e);
            (code, None, diag)
        }
    }
}

/// Writes the C out-parameters of a bake.
#[allow(unsafe_code)]
unsafe fn finish_c(
    (code, mdl, diag): (i32, Option<Vec<u8>>, Option<CString>),
    mdl_out: *mut u8,
    cap: usize,
    out_len: *mut usize,
    diag_json: *mut *mut u8,
    diag_len: *mut usize,
) -> i32 {
    // SAFETY: diagnostics out-pointers per this function's contract.
    unsafe { put_diag(diag, diag_json, diag_len) };
    let Some(mdl) = mdl else {
        write_len(out_len, 0);
        return code;
    };
    write_len(out_len, mdl.len());
    // SAFETY: caller guarantees `mdl_out` is writable for `cap` bytes.
    match unsafe { slice_out(mdl_out, cap) } {
        Some(dst) if dst.len() >= mdl.len() => {
            dst[..mdl.len()].copy_from_slice(&mdl);
            MPL_VM_OK
        }
        _ => MPL_VM_E_BUFFER,
    }
}

/// Bakes the canonical poster (`which = 0`) or the interaction preview
/// (`which = 1`) of `@meow 8.0` source for `host` (index in `HostId::ALL`) into
/// `MDL1` bytes at `mdl_out` (`*out_len` is the length, also on
/// `MPL_VM_E_BUFFER`). Seed `FNV-1a64(canonical source)`, canonical env, `on
/// start`, `cart.poster` ticks, (preview: 90 ticks of §8.5 synthetic input),
/// `view` — the same bytes on every device. `MPL_POSTER_E_GATE` means the
/// `E-SAF-003` text gate hit. A non-null `diag_json` receives the
/// diagnostics JSON (`*diag_len` bytes, NUL-terminated; free with
/// `mpl_free_json`) for `MPL_VM_E_COMPILE` and `MPL_POSTER_E_GATE`, else NULL.
///
/// # Safety
/// `src` must point to `len` readable bytes; `mdl_out` to `cap` writable bytes
/// or NULL; `out_len`, `diag_json` and `diag_len` NULL or valid.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "C" fn mpl_poster_bake(
    src: *const u8,
    len: usize,
    host: u32,
    which: u8,
    mdl_out: *mut u8,
    cap: usize,
    out_len: *mut usize,
    diag_json: *mut *mut u8,
    diag_len: *mut usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees `src` is readable for `len` bytes.
        let Some(bytes) = (unsafe { slice_in(src, len) }) else {
            return MPL_VM_E_NULL;
        };
        let result = bake_inner(bytes, host, which, None);
        // SAFETY: out-pointers per this function's contract.
        unsafe { finish_c(result, mdl_out, cap, out_len, diag_json, diag_len) }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// [`mpl_poster_bake`] of the canonical poster in the user's kit and
/// appearance (`env.scheme`, `env.kit_rgba`, `kit_radius`, `kit_stroke`,
/// `kit_font`; every other field stays canonical): the menu thumbnail, not
/// guaranteed equal across devices.
///
/// # Safety
/// As [`mpl_poster_bake`]; `env` must point to a readable `MPLVmEnv`.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "C" fn mpl_poster_bake_user(
    src: *const u8,
    len: usize,
    host: u32,
    env: *const MPLVmEnv,
    mdl_out: *mut u8,
    cap: usize,
    out_len: *mut usize,
    diag_json: *mut *mut u8,
    diag_len: *mut usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees `src` is readable for `len` bytes.
        let Some(bytes) = (unsafe { slice_in(src, len) }) else {
            return MPL_VM_E_NULL;
        };
        // SAFETY: `env` is NULL or readable for the `struct_size` bytes it announces.
        let e = match unsafe { read_env(env) } {
            Ok(e) => e,
            Err(code) => return code,
        };
        let result = bake_inner(bytes, host, MPL_POSTER_CANONICAL, Some(user_look(&e)));
        // SAFETY: out-pointers per this function's contract.
        unsafe { finish_c(result, mdl_out, cap, out_len, diag_json, diag_len) }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// The motion poster's frame lists as one buffer: per frame, `u32` LE display ms, `u32` LE
/// list length, the `MDL1` list.
fn motion_lists_bytes(lists: &MotionLists) -> Vec<u8> {
    let mut out = Vec::with_capacity(lists.frames.iter().map(|f| 8 + f.len()).sum());
    for (mdl, &ms) in lists.frames.iter().zip(&lists.durations_ms) {
        out.extend_from_slice(&ms.to_le_bytes());
        out.extend_from_slice(&(mdl.len() as u32).to_le_bytes());
        out.extend_from_slice(mdl);
    }
    out
}

/// Bakes the motion poster's lists; `Ok(None)` when the cart has no `posterLoop`.
fn motion_lists_inner(src: &[u8], host: u32, user: Option<VmEnv>) -> Result<Option<MotionLists>, (i32, Option<CString>)> {
    let source = std::str::from_utf8(src).map_err(|_| (MPL_VM_E_ARG, None))?;
    let &host_id = HostId::ALL.get(host as usize).ok_or((MPL_VM_E_ARG, None))?;
    poster::bake_motion_lists(source, host_id, user.as_ref()).map_err(status_and_diag)
}

/// `static_reason` of [`mpl_poster_motion_pack`]: 0 animated, else why the static poster stays.
fn static_code(why: StaticWhy) -> u8 {
    match why {
        StaticWhy::TooManyFrames => 1,
        StaticWhy::Flashes => 2,
        StaticWhy::Still => 3,
        StaticWhy::TooLarge => 4,
    }
}

/// Checks and packs host-rendered frames: `(status, webp, static reason, ANMF count, diagnostics)`.
fn motion_pack_inner(rgba: &[u8], frame_count: u32, w: u32, h: u32, durations: &[u32]) -> (i32, Option<Vec<u8>>, u8, u32, Option<CString>) {
    let frame_bytes = (w as usize).saturating_mul(h as usize).saturating_mul(4);
    if frame_count == 0 || frame_bytes == 0 || rgba.len() != frame_bytes.saturating_mul(frame_count as usize) {
        return (MPL_VM_E_ARG, None, 0, 0, None);
    }
    let frames: Vec<&[u8]> = rgba.chunks_exact(frame_bytes).collect();
    match poster::pack_motion(&frames, w, h, durations) {
        Ok(Packed::Animated { webp, frames }) => (MPL_VM_OK, Some(webp), 0, frames, None),
        Ok(Packed::Static(why)) => (MPL_VM_OK, None, static_code(why), 0, None),
        Err(PackError::Arg(_)) => (MPL_VM_E_ARG, None, 0, 0, None),
        Err(PackError::Gate { code, why }) => (MPL_POSTER_E_GATE, None, 0, 0, Some(gate_diag(code, why))),
    }
}

/// Writes `*diag_json` / `*diag_len` when the caller asked for them.
#[allow(unsafe_code)]
unsafe fn put_diag(diag: Option<CString>, diag_json: *mut *mut u8, diag_len: *mut usize) {
    if !diag_json.is_null() {
        write_len(diag_len, diag.as_ref().map_or(0, |d| d.as_bytes().len()));
        // SAFETY: non-null out-pointer valid for one pointer write per C ABI contract.
        unsafe { *diag_json = diag.map_or(ptr::null_mut(), |d| CString::into_raw(d).cast()) };
    }
}

/// Step 1 of the motion poster (CANVAS-LIMITS G-11, `LANGUAGE.md` §8.5): the poster state, then
/// `cart.posterLoop` seconds of the looped synthetic input, `view` on every tick, one frame every
/// `max(1, round(rate / 15))` ticks. `env` NULL is the canonical look; non-NULL the user's
/// (as [`mpl_poster_bake_user`]). On `MPL_VM_OK`, `*lists_out` holds `*frame_count` frames, each
/// `u32` LE display ms, `u32` LE length, an `MDL1` list (text gate passed; the first is the
/// static poster's list); render each at `*px_w` × `*px_h` with the app's replayer and pass the
/// pixels to [`mpl_poster_motion_pack`]. A cart without `posterLoop` gives `*frame_count = 0`
/// and an empty buffer. Free `*lists_out` with `mkd_free_buffer`. Diagnostics as [`mpl_poster_bake`].
///
/// # Safety
/// `src` must point to `len` readable bytes; `env` NULL or a readable `MPLVmEnv`; `lists_out`,
/// `frame_count`, `px_w`, `px_h` writable; `diag_json` and `diag_len` NULL or valid.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "C" fn mpl_poster_motion_lists(
    src: *const u8,
    len: usize,
    host: u32,
    env: *const MPLVmEnv,
    lists_out: *mut MKDBuffer,
    frame_count: *mut u32,
    px_w: *mut u32,
    px_h: *mut u32,
    diag_json: *mut *mut u8,
    diag_len: *mut usize,
) -> i32 {
    if lists_out.is_null() || frame_count.is_null() || px_w.is_null() || px_h.is_null() {
        return MPL_VM_E_NULL;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees `src` is readable for `len` bytes.
        let Some(bytes) = (unsafe { slice_in(src, len) }) else {
            return MPL_VM_E_NULL;
        };
        // SAFETY: `env` is NULL or points to a readable `MPLVmEnv`.
        let user = match unsafe { env.as_ref() } {
            None => None,
            Some(e) if e.struct_size as usize == std::mem::size_of::<MPLVmEnv>() => Some(user_look(e)),
            Some(_) => return MPL_VM_E_ARG,
        };
        let (code, lists, diag) = match motion_lists_inner(bytes, host, user) {
            Ok(lists) => (MPL_VM_OK, lists, None),
            Err((code, diag)) => (code, None, diag),
        };
        let (n, w, h, buf) = lists.map_or((0, 0, 0, Vec::new()), |l| (l.frames.len() as u32, l.px_w, l.px_h, motion_lists_bytes(&l)));
        // SAFETY: the four out-pointers are non-null and writable per the contract.
        unsafe { frame_count.write(n) };
        // SAFETY: as above.
        unsafe { px_w.write(w) };
        // SAFETY: as above.
        unsafe { px_h.write(h) };
        // SAFETY: as above; the buffer is released by `mkd_free_buffer`.
        unsafe { lists_out.write(buffer_out(buf)) };
        // SAFETY: diagnostics out-pointers per this function's contract.
        unsafe { put_diag(diag, diag_json, diag_len) };
        code
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// Step 2 of the motion poster: `frame_count` frames of straight RGBA8, `w * h * 4` bytes each
/// back to back (the app's renders of [`mpl_poster_motion_lists`], `w`, `h` ≤ 480), shown for
/// `durations_ms[i]` each and looped. Runs the `E-SAF-004` QR gate on every frame
/// (`MPL_POSTER_E_GATE` with diagnostics), then the flash check on the looped sequence and the
/// 90-frame / 2 MiB caps. `MPL_VM_OK` with a non-empty `*webp_out` (lossless animated WebP,
/// `*static_reason = 0`), or with an empty one and `*static_reason` 1 too many frames, 2 flashes,
/// 3 nothing moves, 4 too large: keep the static poster. Free `*webp_out` with `mkd_free_buffer`.
///
/// # Safety
/// `rgba_frames` must point to `frame_count * w * h * 4` readable bytes, `durations_ms` to
/// `frame_count` readable `u32`s; `webp_out` and `static_reason` writable; `diag_json` and
/// `diag_len` NULL or valid.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "C" fn mpl_poster_motion_pack(
    rgba_frames: *const u8,
    frame_count: u32,
    w: u32,
    h: u32,
    durations_ms: *const u32,
    webp_out: *mut MKDBuffer,
    static_reason: *mut u8,
    diag_json: *mut *mut u8,
    diag_len: *mut usize,
) -> i32 {
    if webp_out.is_null() || static_reason.is_null() {
        return MPL_VM_E_NULL;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let Some(n) = (w as usize).checked_mul(h as usize).and_then(|p| p.checked_mul(4)).and_then(|p| p.checked_mul(frame_count as usize)) else {
            return MPL_VM_E_ARG;
        };
        // SAFETY: caller guarantees the frames are readable for `n` bytes.
        let Some(rgba) = (unsafe { slice_in(rgba_frames, n) }) else {
            return MPL_VM_E_NULL;
        };
        // SAFETY: caller guarantees `frame_count` readable durations.
        let Some(durations) = (unsafe { slice_in(durations_ms, frame_count as usize) }) else {
            return MPL_VM_E_NULL;
        };
        let (code, webp, why, _, diag) = motion_pack_inner(rgba, frame_count, w, h, durations);
        // SAFETY: non-null and writable per the contract; the buffer is released by `mkd_free_buffer`.
        unsafe { webp_out.write(buffer_out(webp.unwrap_or_default())) };
        // SAFETY: as above.
        unsafe { static_reason.write(why) };
        // SAFETY: diagnostics out-pointers per this function's contract.
        unsafe { put_diag(diag, diag_json, diag_len) };
        code
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// `E-SAF-004`: `1` when the straight RGBA8 pixels (`w * h * 4` bytes, the
/// app's one GPU render of a poster or preview, read back once at import)
/// hold three QR finder patterns, `0` when not, `MPL_VM_E_NULL` /
/// `MPL_VM_E_ARG` for a missing or mis-sized buffer.
///
/// # Safety
/// `rgba8` must point to `w * h * 4` readable bytes.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_poster_qr_scan(rgba8: *const u8, w: u32, h: u32) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(n) = (w as usize).checked_mul(h as usize).and_then(|p| p.checked_mul(4)) else {
            return MPL_VM_E_ARG;
        };
        if rgba8.is_null() {
            return MPL_VM_E_NULL;
        }
        // SAFETY: caller guarantees `rgba8` is readable for `w * h * 4` bytes.
        let Some(px) = (unsafe { slice_in(rgba8, n) }) else {
            return MPL_VM_E_ARG;
        };
        i32::from(poster::qr_scan(px, w as usize, h as usize))
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// Hands a bake's outcome to Java: status in `err_out[0]`, diagnostics JSON in
/// `diag_out[0]`, the list as the return value (`null` unless `MPL_VM_OK`).
#[allow(unsafe_code)]
unsafe fn finish_jni(
    env: JniEnv,
    (code, mdl, diag): (i32, Option<Vec<u8>>, Option<CString>),
    err_out: JObject,
    diag_out: JObject,
) -> JObject {
    // SAFETY: `err_out` is NULL or an `IntArray` of the caller's frame.
    unsafe { jni_write_ints(env, err_out, &[code]) };
    if let Some(d) = diag {
        // SAFETY: `diag_out` is NULL or an `Array<ByteArray?>` of the caller's frame.
        unsafe { jni_put_first_bytes(env, diag_out, d.as_bytes()) };
    }
    // SAFETY: `env` is valid; the list is copied into a new Java array.
    mdl.map_or(ptr::null_mut(), |m| unsafe { jni_new_byte_array(env, &m) })
}

/// JNI: `NativeEngine.mplPosterBake(source: ByteArray, host: Int, which: Int, errOut: IntArray?,
/// diagOut: Array<ByteArray?>?): ByteArray?` — [`mpl_poster_bake`].
///
/// # Safety
/// Valid JNI call frame arguments from Android ART/JVM.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplPosterBake(
    env: JniEnv,
    _cls: JObject,
    source: JObject,
    host: i32,
    which: i32,
    err_out: JObject,
    diag_out: JObject,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: reads `source` from the caller's JNI frame; the front end enforces the size limit.
        let result = match (unsafe { jni_read_bytes(env, source, i32::MAX as usize) }, u8::try_from(which)) {
            (Some(bytes), Ok(which)) => bake_inner(&bytes, host as u32, which, None),
            _ => (MPL_VM_E_ARG, None, None),
        };
        // SAFETY: out-arrays per this function's contract.
        unsafe { finish_jni(env, result, err_out, diag_out) }
    }))
    .unwrap_or(ptr::null_mut())
}

/// JNI: `NativeEngine.mplPosterBakeUser(source: ByteArray, host: Int, scheme: Int, kitRgba: IntArray,
/// kitRadius: Double, kitStroke: Double, kitFont: Int, errOut: IntArray?, diagOut: Array<ByteArray?>?):
/// ByteArray?` — [`mpl_poster_bake_user`]; `kitRgba` holds the 14 `0xRRGGBBAA` kit colours.
///
/// # Safety
/// Valid JNI call frame arguments from Android ART/JVM.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplPosterBakeUser(
    env: JniEnv,
    _cls: JObject,
    source: JObject,
    host: i32,
    scheme: i32,
    kit_rgba: JObject,
    kit_radius: f64,
    kit_stroke: f64,
    kit_font: i32,
    err_out: JObject,
    diag_out: JObject,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: reads `source` from the caller's JNI frame.
        let bytes = unsafe { jni_read_bytes(env, source, i32::MAX as usize) };
        // SAFETY: `kit_rgba` is NULL or an `IntArray` of the caller's frame.
        let look = (!kit_rgba.is_null()).then(|| unsafe { jni_user_look(env, scheme, kit_rgba, kit_radius, kit_stroke, kit_font) });
        let (Some(bytes), Some(Some(look))) = (bytes, look) else {
            // SAFETY: out-arrays per this function's contract.
            return unsafe { finish_jni(env, (MPL_VM_E_ARG, None, None), err_out, diag_out) };
        };
        let result = bake_inner(&bytes, host as u32, MPL_POSTER_CANONICAL, Some(look));
        // SAFETY: out-arrays per this function's contract.
        unsafe { finish_jni(env, result, err_out, diag_out) }
    }))
    .unwrap_or(ptr::null_mut())
}

/// Reads `n` ints of a Java `IntArray` of exactly that length.
///
/// # Safety
/// `env` and non-null `array` belong to the caller's JNI frame.
#[allow(unsafe_code)]
unsafe fn jni_read_ints(env: JniEnv, array: JObject, n: usize) -> Option<Vec<i32>> {
    // SAFETY: forwarded caller contract.
    if unsafe { jni_array_len(env, array) } != Some(n) {
        return None;
    }
    let mut raw = vec![0i32; n];
    // SAFETY: valid `env` and vtable slot index `JNI_GET_INT_ARRAY_REGION`.
    let f = unsafe { jni_slot(env, JNI_GET_INT_ARRAY_REGION) }?;
    // SAFETY: slot 203 has signature `fn(JNIEnv*, jintArray, jsize, jsize, jint*)`.
    let get: unsafe extern "system" fn(JniEnv, JObject, i32, i32, *mut i32) = unsafe { std::mem::transmute(f) };
    // SAFETY: `array` has exactly `n` elements and `raw` holds `n` `i32`s.
    unsafe { get(env, array, 0, i32::try_from(n).ok()?, raw.as_mut_ptr()) };
    Some(raw)
}

/// The user's look from the JNI arguments (`kit_rgba`: the 14 `0xRRGGBBAA` kit colours).
///
/// # Safety
/// `env` and non-null `kit_rgba` belong to the caller's JNI frame.
#[allow(unsafe_code)]
unsafe fn jni_user_look(env: JniEnv, scheme: i32, kit_rgba: JObject, kit_radius: f64, kit_stroke: f64, kit_font: i32) -> Option<VmEnv> {
    // SAFETY: forwarded caller contract.
    let raw = unsafe { jni_read_ints(env, kit_rgba, 14) }?;
    let mut look = VmEnv::default();
    look.scheme = u8::try_from(scheme).ok()?;
    for (dst, &v) in look.kit_colors.iter_mut().zip(raw.iter()) {
        *dst = unpack_rgba_u32(v as u32);
    }
    look.kit_radius = kit_radius;
    look.kit_stroke = kit_stroke;
    look.kit_font = u8::try_from(kit_font).ok()?;
    Some(look)
}

/// JNI: `NativeEngine.mplPosterMotionLists(source: ByteArray, host: Int, scheme: Int, kitRgba: IntArray?,
/// kitRadius: Double, kitStroke: Double, kitFont: Int, errOut: IntArray?, diagOut: Array<ByteArray?>?):
/// ByteArray?` — [`mpl_poster_motion_lists`]; `kitRgba` null is the canonical look. `errOut` receives
/// `[status, frameCount, pxW, pxH]` (as many as it holds); the return value is the lists buffer.
///
/// # Safety
/// Valid JNI call frame arguments from Android ART/JVM.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplPosterMotionLists(
    env: JniEnv,
    _cls: JObject,
    source: JObject,
    host: i32,
    scheme: i32,
    kit_rgba: JObject,
    kit_radius: f64,
    kit_stroke: f64,
    kit_font: i32,
    err_out: JObject,
    diag_out: JObject,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: reads `source` from the caller's JNI frame.
        let bytes = unsafe { jni_read_bytes(env, source, i32::MAX as usize) };
        // SAFETY: `kit_rgba` is NULL or an `IntArray` of the caller's frame.
        let user = (!kit_rgba.is_null()).then(|| unsafe { jni_user_look(env, scheme, kit_rgba, kit_radius, kit_stroke, kit_font) });
        let result = match (bytes, user) {
            (Some(bytes), None) => motion_lists_inner(&bytes, host as u32, None),
            (Some(bytes), Some(Some(look))) => motion_lists_inner(&bytes, host as u32, Some(look)),
            _ => Err((MPL_VM_E_ARG, None)),
        };
        let (code, lists, diag) = match result {
            Ok(lists) => (MPL_VM_OK, lists, None),
            Err((code, diag)) => (code, None, diag),
        };
        let info = lists.as_ref().map_or([0; 3], |l| [l.frames.len() as i32, l.px_w as i32, l.px_h as i32]);
        // SAFETY: `err_out` is NULL or an `IntArray` of the caller's frame.
        unsafe { jni_write_ints(env, err_out, &[code, info[0], info[1], info[2]]) };
        // SAFETY: `diag_out` per this function's contract (the status went out above).
        unsafe { finish_jni(env, (code, lists.map(|l| motion_lists_bytes(&l)), diag), ptr::null_mut(), diag_out) }
    }))
    .unwrap_or(ptr::null_mut())
}

/// JNI: `NativeEngine.mplPosterMotionPack(rgbaFrames: ByteArray, frameCount: Int, w: Int, h: Int,
/// durationsMs: IntArray, errOut: IntArray?, diagOut: Array<ByteArray?>?): ByteArray?` —
/// [`mpl_poster_motion_pack`]. `errOut` receives `[status, staticReason, anmfFrames]`; the return
/// value is the WebP, `null` when the static poster stays or on an error.
///
/// # Safety
/// Valid JNI call frame arguments from Android ART/JVM.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplPosterMotionPack(
    env: JniEnv,
    _cls: JObject,
    rgba_frames: JObject,
    frame_count: i32,
    w: i32,
    h: i32,
    durations_ms: JObject,
    err_out: JObject,
    diag_out: JObject,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        let (Ok(n), Ok(w), Ok(h)) = (u32::try_from(frame_count), u32::try_from(w), u32::try_from(h)) else {
            // SAFETY: `err_out` is NULL or an `IntArray` of the caller's frame.
            unsafe { jni_write_ints(env, err_out, &[MPL_VM_E_ARG, 0, 0]) };
            return ptr::null_mut();
        };
        // SAFETY: reads `rgba_frames` from the caller's JNI frame.
        let rgba = unsafe { jni_read_bytes(env, rgba_frames, i32::MAX as usize) };
        // SAFETY: `durations_ms` is NULL or an `IntArray` of the caller's frame.
        let durations = (!durations_ms.is_null()).then(|| unsafe { jni_read_ints(env, durations_ms, n as usize) }).flatten();
        let (code, webp, why, frames, diag) = match (rgba, durations) {
            (Some(rgba), Some(d)) => {
                let d: Vec<u32> = d.into_iter().map(|v| u32::try_from(v).unwrap_or(0)).collect();
                motion_pack_inner(&rgba, n, w, h, &d)
            }
            _ => (MPL_VM_E_ARG, None, 0, 0, None),
        };
        // SAFETY: `err_out` is NULL or an `IntArray` of the caller's frame.
        unsafe { jni_write_ints(env, err_out, &[code, i32::from(why), frames as i32]) };
        // SAFETY: out-arrays per this function's contract.
        unsafe { finish_jni(env, (code, webp, diag), ptr::null_mut(), diag_out) }
    }))
    .unwrap_or(ptr::null_mut())
}

/// JNI: `NativeEngine.mplPosterQrScan(rgba: ByteArray, w: Int, h: Int): Int` — [`mpl_poster_qr_scan`].
///
/// # Safety
/// Valid JNI call frame arguments from Android ART/JVM.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplPosterQrScan(
    env: JniEnv,
    _cls: JObject,
    rgba: JObject,
    w: i32,
    h: i32,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let (Ok(w), Ok(h)) = (u32::try_from(w), u32::try_from(h)) else {
            return MPL_VM_E_ARG;
        };
        // SAFETY: reads `rgba` from the caller's JNI frame.
        let Some(px) = (unsafe { jni_read_bytes(env, rgba, i32::MAX as usize) }) else {
            return MPL_VM_E_ARG;
        };
        if px.len() as u64 != u64::from(w) * u64::from(h) * 4 {
            return MPL_VM_E_ARG;
        }
        i32::from(poster::qr_scan(&px, w as usize, h as usize))
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}
