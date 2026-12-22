//! Mew garments (OUTFITS §2): `pet.pattern` source and the cats' `MGB1` body
//! packs → the `MGA1` asset and its `MGI1` record in the app
//! (`mpl_garment_bake`, C and JNI). `mew.wasm` runs the same bake for the
//! studio (`mew_garment_bake`).

use std::ffi::{c_char, c_void, CString};
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use meowpuut_garment::{bake, body, info_bytes, Baked, Failure};
use meowpuut_script::ParamOverrides;

use super::{
    diagnostics_json, jni_array_len, jni_new_byte_array, jni_read_bytes, jni_slot, jni_write_ints, slice_in,
    write_diag, JObject, JniEnv, JNI_SET_OBJECT_ARRAY_ELEMENT, MPL_VM_E_ARG, MPL_VM_E_BAKE, MPL_VM_E_BODIES,
    MPL_VM_E_CANCELLED, MPL_VM_E_COMPILE, MPL_VM_E_NULL, MPL_VM_E_PANIC, MPL_VM_OK,
};

/// What [`mpl_garment_bake`] hands over; release it with [`mpl_garment_free`].
#[repr(C)]
#[derive(Debug)]
pub struct MPLGarment {
    /// `MPL_VM_OK`: the asset (`garments/<id>.mga1`); else NULL.
    pub mga1: *mut u8,
    /// Bytes at `mga1`.
    pub mga1_len: usize,
    /// `MPL_VM_OK`: the `MGI1` record kept beside the asset (what
    /// `mpl_outfit_compile` takes as `gars`); else NULL.
    pub mgi1: *mut u8,
    /// Bytes at `mgi1`.
    pub mgi1_len: usize,
    /// `MPL_VM_OK`: the `gar:<id>`, SHA-256 of the asset before its last 32
    /// bytes (which are this).
    pub id: [u8; 32],
    /// `MPL_VM_E_BAKE`: `n` of `E-BAKE-00n` (`1` seam … `5` budget); else `0`.
    pub bake_code: u32,
    /// `MPL_VM_E_BAKE`: the cat it fails on, `0` 米米莫, `1` 莫莫.
    pub cat: u32,
    /// `MPL_VM_E_BAKE`: the short label the apps show; else NULL.
    pub title: *mut c_char,
    /// `MPL_VM_E_BAKE`, `MPL_VM_E_BODIES`: what is wrong; else NULL.
    pub message: *mut c_char,
    /// `MPL_VM_E_BAKE`: what to change (for the AI repair loop); else NULL.
    pub hint: *mut c_char,
}

impl MPLGarment {
    const EMPTY: Self = Self {
        mga1: ptr::null_mut(),
        mga1_len: 0,
        mgi1: ptr::null_mut(),
        mgi1_len: 0,
        id: [0; 32],
        bake_code: 0,
        cat: 0,
        title: ptr::null_mut(),
        message: ptr::null_mut(),
        hint: ptr::null_mut(),
    };
}

/// Why there is no asset.
enum Fail {
    /// The source is not UTF-8.
    Utf8,
    /// The source does not evaluate; the diagnostics JSON says why.
    Source,
    Bake(Failure),
}

impl Fail {
    fn status(&self) -> i32 {
        match self {
            Fail::Utf8 => MPL_VM_E_ARG,
            Fail::Source => MPL_VM_E_COMPILE,
            Fail::Bake(Failure::Bake(_)) => MPL_VM_E_BAKE,
            Fail::Bake(Failure::Bodies(_)) => MPL_VM_E_BODIES,
            Fail::Bake(Failure::Cancelled) => MPL_VM_E_CANCELLED,
        }
    }
}

/// Evaluates `src` and bakes its patterns on `packs`. The bake runs on a
/// scoped worker and sends its progress back, so `on_progress` always runs
/// on the calling thread: a JNI env is bound to it, while with `threads > 0`
/// the bake itself runs on a private pool. `on_progress` returns `true` to
/// cancel. The JSON comes back whenever the source is UTF-8.
fn garment_bake_inner(
    src: &[u8],
    packs: &[&[u8]],
    threads: u32,
    mut on_progress: impl FnMut(f32) -> bool,
) -> (Result<Baked, Fail>, Option<CString>) {
    let Ok(source) = std::str::from_utf8(src) else {
        return (Err(Fail::Utf8), None);
    };
    // The patterns are cut to the packs' measurements; when a pack does not
    // parse, only the source's structure is checked, so the JSON still comes back.
    let bodies = packs.iter().map(|p| body::parse(p)).collect::<Result<Vec<_>, _>>();
    let measures: Vec<_> = bodies.as_ref().map_or(Vec::new(), |b| b.iter().map(|b| b.measures()).collect());
    let evaluated = match meowpuut_script::evaluate_pattern(source, &ParamOverrides::default(), &measures) {
        Ok(out) => out,
        Err(report) => return (Err(Fail::Source), Some(diagnostics_json(source, false, &report, None))),
    };
    let json = Some(diagnostics_json(source, true, &evaluated.report, None));
    let bodies = match bodies {
        Ok(bodies) => bodies,
        Err(why) => return (Err(Fail::Bake(Failure::Bodies(why))), json),
    };
    let patterns = evaluated.value;
    let threads = (threads > 0).then_some(threads as usize);
    let cancel = &AtomicBool::new(false);
    let (tx, rx) = mpsc::channel();
    let baked = std::thread::scope(|s| {
        // `move` hands `tx` to the worker, so the loop below ends with the bake.
        let worker = s.spawn(move || {
            let mut send = |f: f32| tx.send(f).expect("the caller receives until the bake ends");
            bake(source, &patterns, &bodies, threads, &mut send, cancel)
        });
        for f in rx {
            if on_progress(f) {
                cancel.store(true, Ordering::Relaxed);
            }
        }
        worker.join().unwrap_or_else(|panic| resume_unwind(panic))
    });
    (baked.map_err(Fail::Bake), json)
}

/// Hands `bytes` to the caller until [`mpl_garment_free`].
fn owned(bytes: Vec<u8>) -> (*mut u8, usize) {
    let len = bytes.len();
    (Box::into_raw(bytes.into_boxed_slice()).cast::<u8>(), len)
}

fn c_text(text: &str) -> *mut c_char {
    CString::new(text).expect("bake messages carry no NUL").into_raw()
}

/// Bakes `pet.pattern` source on the cats' `MGB1` body packs into `*out`
/// (OUTFITS §2): the `MGA1` asset, its `MGI1` record and id. `threads` sizes
/// the bake's own pool (`0`: the process-wide pool); the bits never depend on
/// it. `progress` (nullable) gets 0..1 with `ctx` on the calling thread and
/// returns nonzero to cancel (`MPL_VM_E_CANCELLED`). `diag_json_out` as in
/// `mpl_vm_compile_source`; `MPL_VM_E_COMPILE`: the source does not evaluate;
/// `MPL_VM_E_BAKE`: `E-BAKE-00n`, see `*out`; `MPL_VM_E_BODIES`: see
/// `out->message`; `MPL_VM_E_ARG`: the source is not UTF-8. Once past the NULL
/// checks `*out` is overwritten (not freed); release it with
/// [`mpl_garment_free`] after every call.
///
/// # Safety
/// `src` must point to `len` readable bytes; `bodies` and `body_lens` to
/// `body_count` entries, each `bodies[i]` to `body_lens[i]` readable bytes
/// (any pointer may be NULL when its length is 0); `progress` NULL or safe to
/// call with `ctx` from this thread; `out` NULL or writable; `diag_json_out`
/// NULL or valid.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "C" fn mpl_garment_bake(
    src: *const u8,
    len: usize,
    bodies: *const *const u8,
    body_lens: *const usize,
    body_count: usize,
    threads: u32,
    progress: Option<unsafe extern "C" fn(ctx: *mut c_void, fraction: f32) -> i32>,
    ctx: *mut c_void,
    out: *mut MPLGarment,
    diag_json_out: *mut *mut c_char,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        write_diag(diag_json_out, None);
        // SAFETY: `out` is NULL or writable per contract.
        let Some(out) = (unsafe { out.as_mut() }) else {
            return MPL_VM_E_NULL;
        };
        *out = MPLGarment::EMPTY;
        // SAFETY: caller guarantees `src` is readable for `len` bytes.
        let Some(source) = (unsafe { slice_in(src, len) }) else {
            return MPL_VM_E_NULL;
        };
        // SAFETY: caller guarantees `bodies` holds `body_count` pointers.
        let Some(ptrs) = (unsafe { slice_in(bodies, body_count) }) else {
            return MPL_VM_E_NULL;
        };
        // SAFETY: caller guarantees `body_lens` holds `body_count` lengths.
        let Some(lens) = (unsafe { slice_in(body_lens, body_count) }) else {
            return MPL_VM_E_NULL;
        };
        let mut packs = Vec::with_capacity(body_count);
        for (&p, &n) in ptrs.iter().zip(lens) {
            // SAFETY: caller guarantees `bodies[i]` is readable for `body_lens[i]` bytes.
            let Some(pack) = (unsafe { slice_in(p, n) }) else {
                return MPL_VM_E_NULL;
            };
            packs.push(pack);
        }
        let (result, json) = garment_bake_inner(source, &packs, threads, |f| {
            let Some(callback) = progress else {
                return false;
            };
            // SAFETY: caller guarantees `progress` may be called with `ctx` on this thread.
            let stop = unsafe { callback(ctx, f) };
            stop != 0
        });
        write_diag(diag_json_out, json);
        match result {
            Ok(baked) => {
                let mgi1 = info_bytes(&baked);
                out.id = baked.id;
                (out.mga1, out.mga1_len) = owned(baked.mga1);
                (out.mgi1, out.mgi1_len) = owned(mgi1);
                MPL_VM_OK
            }
            Err(fail) => {
                match &fail {
                    Fail::Bake(Failure::Bake(e)) => {
                        out.bake_code = e.code as u32;
                        out.cat = e.cat as u32;
                        out.title = c_text(e.code.title());
                        out.message = c_text(&e.message);
                        out.hint = c_text(&e.hint);
                    }
                    Fail::Bake(Failure::Bodies(why)) => out.message = c_text(why),
                    Fail::Utf8 | Fail::Source | Fail::Bake(Failure::Cancelled) => {}
                }
                fail.status()
            }
        }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// Frees what [`mpl_garment_bake`] put in `*garment` and zeroes it. NULL is
/// ignored.
///
/// # Safety
/// `garment` must be NULL or an `MPLGarment` last written by
/// `mpl_garment_bake` (or zeroed), not freed since.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_garment_free(garment: *mut MPLGarment) {
    // SAFETY: `garment` is NULL or valid per contract.
    let Some(g) = (unsafe { garment.as_mut() }) else {
        return;
    };
    for (data, len) in [(g.mga1, g.mga1_len), (g.mgi1, g.mgi1_len)] {
        if !data.is_null() {
            // SAFETY: `data`/`len` came from `owned` and are freed once.
            drop(unsafe { Box::from_raw(ptr::slice_from_raw_parts_mut(data, len)) });
        }
    }
    for text in [g.title, g.message, g.hint] {
        if !text.is_null() {
            // SAFETY: `text` came from `CString::into_raw` in `c_text` and is freed once.
            drop(unsafe { CString::from_raw(text) });
        }
    }
    *g = MPLGarment::EMPTY;
}

const JNI_DELETE_LOCAL_REF: usize = 23;
const JNI_GET_OBJECT_CLASS: usize = 31;
const JNI_GET_METHOD_ID: usize = 33;
const JNI_CALL_BOOLEAN_METHOD_A: usize = 39;
const JNI_GET_OBJECT_ARRAY_ELEMENT: usize = 173;
const JNI_EXCEPTION_CHECK: usize = 228;

/// `CallBooleanMethodA(env, obj, methodID, const jvalue *args)`.
type CallBoolean = unsafe extern "system" fn(JniEnv, JObject, *const c_void, *const u64) -> u8;

/// A `jvalue` whose `f` member (offset 0) is `f`.
fn jfloat(f: f32) -> u64 {
    let mut v = [0u8; 8];
    v[..4].copy_from_slice(&f.to_ne_bytes());
    u64::from_ne_bytes(v)
}

/// The `byte[]` elements of a non-null `Array<ByteArray>`.
///
/// # Safety
/// `env` and `array` belong to the active JNI frame.
#[allow(unsafe_code)]
unsafe fn jni_read_packs(env: JniEnv, array: JObject) -> Option<Vec<Vec<u8>>> {
    // SAFETY: `array` is NULL or belongs to the caller's JNI frame.
    let n = unsafe { jni_array_len(env, array) }?;
    // SAFETY: valid `env` and vtable slot index `JNI_GET_OBJECT_ARRAY_ELEMENT`.
    let raw = unsafe { jni_slot(env, JNI_GET_OBJECT_ARRAY_ELEMENT) }?;
    // SAFETY: slot 173 has signature `fn(JNIEnv*, jobjectArray, jsize) -> jobject`.
    let get: unsafe extern "system" fn(JniEnv, JObject, i32) -> JObject = unsafe { std::mem::transmute(raw) };
    // SAFETY: valid `env` and vtable slot index `JNI_DELETE_LOCAL_REF`.
    let raw = unsafe { jni_slot(env, JNI_DELETE_LOCAL_REF) }?;
    // SAFETY: slot 23 has signature `fn(JNIEnv*, jobject)`.
    let delete: unsafe extern "system" fn(JniEnv, JObject) = unsafe { std::mem::transmute(raw) };
    (0..n)
        .map(|i| {
            // SAFETY: `i` is below the array's length (`<= i32::MAX`).
            let element = unsafe { get(env, array, i as i32) };
            // SAFETY: `element` is NULL or a `byte[]` local reference of this frame.
            let pack = unsafe { jni_read_bytes(env, element, i32::MAX as usize) };
            if !element.is_null() {
                // SAFETY: `element` is a local reference of this frame, deleted once.
                unsafe { delete(env, element) };
            }
            pack
        })
        .collect()
}

/// `listener.onProgress(F)Z`; `None` (with `NoSuchMethodError` pending) when
/// the listener has no such method.
///
/// # Safety
/// `env` and the non-null `listener` belong to the active JNI frame.
#[allow(unsafe_code)]
unsafe fn jni_on_progress(env: JniEnv, listener: JObject) -> Option<(CallBoolean, *const c_void)> {
    // SAFETY: valid `env` and vtable slot index `JNI_GET_OBJECT_CLASS`.
    let raw = unsafe { jni_slot(env, JNI_GET_OBJECT_CLASS) }?;
    // SAFETY: slot 31 has signature `fn(JNIEnv*, jobject) -> jclass`.
    let class_of: unsafe extern "system" fn(JniEnv, JObject) -> JObject = unsafe { std::mem::transmute(raw) };
    // SAFETY: valid `env` and vtable slot index `JNI_GET_METHOD_ID`.
    let raw = unsafe { jni_slot(env, JNI_GET_METHOD_ID) }?;
    // SAFETY: slot 33 has signature `fn(JNIEnv*, jclass, const char*, const char*) -> jmethodID`.
    let method_id: unsafe extern "system" fn(JniEnv, JObject, *const c_char, *const c_char) -> *const c_void =
        unsafe { std::mem::transmute(raw) };
    // SAFETY: valid `env` and vtable slot index `JNI_CALL_BOOLEAN_METHOD_A`.
    let raw = unsafe { jni_slot(env, JNI_CALL_BOOLEAN_METHOD_A) }?;
    // SAFETY: slot 39 has signature `CallBoolean`.
    let call: CallBoolean = unsafe { std::mem::transmute(raw) };
    // SAFETY: `listener` is a live non-null object.
    let class = unsafe { class_of(env, listener) };
    // SAFETY: `class` is the listener's class; both names are NUL-terminated ASCII.
    let method = unsafe { method_id(env, class, c"onProgress".as_ptr(), c"(F)Z".as_ptr()) };
    (!method.is_null()).then_some((call, method))
}

/// # Safety
/// `env` is the current thread's JNI env.
#[allow(unsafe_code)]
unsafe fn jni_exception(env: JniEnv) -> bool {
    // SAFETY: valid `env` and vtable slot index `JNI_EXCEPTION_CHECK`.
    let Some(raw) = (unsafe { jni_slot(env, JNI_EXCEPTION_CHECK) }) else {
        return false;
    };
    // SAFETY: slot 228 has signature `fn(JNIEnv*) -> jboolean`.
    let check: unsafe extern "system" fn(JniEnv) -> u8 = unsafe { std::mem::transmute(raw) };
    // SAFETY: `env` is this thread's env.
    unsafe { check(env) != 0 }
}

/// Stores a new `byte[]` of `bytes` at `array[index]` when `array` is a
/// non-null `Array<ByteArray?>` that long.
///
/// # Safety
/// `env` and `array` belong to the active JNI frame.
#[allow(unsafe_code)]
unsafe fn jni_put(env: JniEnv, array: JObject, index: usize, bytes: &[u8]) {
    // SAFETY: `array` is NULL or belongs to the caller's JNI frame.
    if !unsafe { jni_array_len(env, array) }.is_some_and(|n| n > index) {
        return;
    }
    // SAFETY: `env` is valid; `bytes` are copied into a new Java array.
    let element = unsafe { jni_new_byte_array(env, bytes) };
    // SAFETY: valid `env` and vtable slot index `JNI_SET_OBJECT_ARRAY_ELEMENT`.
    let Some(raw) = (unsafe { jni_slot(env, JNI_SET_OBJECT_ARRAY_ELEMENT) }) else {
        return;
    };
    // SAFETY: slot 174 has signature `fn(JNIEnv*, jobjectArray, jsize, jobject)`.
    let set: unsafe extern "system" fn(JniEnv, JObject, i32, JObject) = unsafe { std::mem::transmute(raw) };
    // SAFETY: `index` is below the length of `array`, whose elements are `byte[]`.
    unsafe { set(env, array, index as i32, element) };
}

/// JNI: `NativeEngine.mplGarmentBake(source: ByteArray, bodies: Array<ByteArray>, threads: Int, listener: GarmentBakeListener?, errOut: IntArray?, out: Array<ByteArray?>?): ByteArray?`
///
/// [`mpl_garment_bake`]: the `MGA1` asset (its last 32 bytes are the id), or
/// null with `errOut = [status, bakeCode, cat]` as in `MPLGarment`.
/// `listener.onProgress(fraction: Float): Boolean` runs on this thread;
/// `true` cancels. `out` (5 elements): `[0]` the `MGI1` record, `[1]` the
/// diagnostics JSON, `[2]` title, `[3]` message, `[4]` hint (UTF-8). An
/// exception from the listener cancels the bake and is rethrown (nothing is
/// written).
///
/// # Safety
/// Valid JNI call frame arguments from Android ART/JVM.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplGarmentBake(
    env: JniEnv,
    _cls: JObject,
    source: JObject,
    bodies: JObject,
    threads: i32,
    listener: JObject,
    err_out: JObject,
    out: JObject,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: reads `source` from the caller's JNI frame; the front end enforces the size limit.
        let source = unsafe { jni_read_bytes(env, source, i32::MAX as usize) };
        // SAFETY: reads each pack of `bodies` from the caller's JNI frame.
        let packs = unsafe { jni_read_packs(env, bodies) };
        let (Some(source), Some(packs), Ok(threads)) = (source, packs, u32::try_from(threads)) else {
            // SAFETY: writes `[MPL_VM_E_ARG]` if `err_out` is non-null.
            unsafe { jni_write_ints(env, err_out, &[MPL_VM_E_ARG]) };
            return ptr::null_mut();
        };
        let on_progress = if listener.is_null() {
            None
        } else {
            // SAFETY: `listener` is a non-null object of the caller's JNI frame.
            let Some(method) = (unsafe { jni_on_progress(env, listener) }) else {
                return ptr::null_mut();
            };
            Some(method)
        };
        let packs: Vec<&[u8]> = packs.iter().map(Vec::as_slice).collect();
        let mut thrown = false;
        let (result, json) = garment_bake_inner(&source, &packs, threads, |f| {
            let Some((call, method)) = on_progress else {
                return false;
            };
            if thrown {
                return true;
            }
            // SAFETY: `method` is `listener.onProgress(F)Z` and this is the JNI thread.
            let stop = unsafe { call(env, listener, method, &jfloat(f)) };
            // SAFETY: `env` is this thread's env.
            thrown = unsafe { jni_exception(env) };
            stop != 0 || thrown
        });
        if thrown {
            return ptr::null_mut();
        }
        if let Some(json) = &json {
            // SAFETY: `out` belongs to the caller's JNI frame.
            unsafe { jni_put(env, out, 1, json.as_bytes()) };
        }
        let (codes, asset) = match result {
            Ok(baked) => {
                // SAFETY: `out` belongs to the caller's JNI frame.
                unsafe { jni_put(env, out, 0, &info_bytes(&baked)) };
                // SAFETY: `env` is valid; the asset is copied into a new Java array.
                ([MPL_VM_OK, 0, 0], unsafe { jni_new_byte_array(env, &baked.mga1) })
            }
            Err(fail) => {
                let (code, cat, texts) = match &fail {
                    Fail::Bake(Failure::Bake(e)) => {
                        (e.code as i32, e.cat as i32, [Some(e.code.title()), Some(e.message.as_str()), Some(e.hint.as_str())])
                    }
                    Fail::Bake(Failure::Bodies(why)) => (0, 0, [None, Some(*why), None]),
                    Fail::Utf8 | Fail::Source | Fail::Bake(Failure::Cancelled) => (0, 0, [None; 3]),
                };
                for (i, text) in texts.into_iter().enumerate() {
                    if let Some(text) = text {
                        // SAFETY: `out` belongs to the caller's JNI frame.
                        unsafe { jni_put(env, out, 2 + i, text.as_bytes()) };
                    }
                }
                ([fail.status(), code, cat], ptr::null_mut())
            }
        };
        // SAFETY: writes the status triple if `err_out` is non-null.
        unsafe { jni_write_ints(env, err_out, &codes) };
        asset
    }))
    .unwrap_or(ptr::null_mut())
}
