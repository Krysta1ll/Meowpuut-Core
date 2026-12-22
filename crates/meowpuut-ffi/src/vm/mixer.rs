//! Core's one audio mixer over C and JNI (`CANVAS.md` §9.3, G-16; abi item 12): `meowpuut-script`'s
//! [`FxMixer`] over PCM the host owns. Kept apart from `vm.rs` so parallel ABI work merges without
//! touching the same lines.

use std::ffi::c_void;
use std::mem::size_of;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr::{self, NonNull};

use meowpuut_script::mbc::fx::{FxMixer, FX_MAX_VOICES};

use super::{
    jni_array_len, jni_slot, JObject, JniEnv, MPL_VM_E_ARG, MPL_VM_E_BUFFER, MPL_VM_E_NULL, MPL_VM_E_PANIC, MPL_VM_OK,
};

/// Voices a mixer sounds at once (`CANVAS.md` §9.3); a start beyond them steals the oldest.
pub const MPL_VM_MIXER_VOICES: usize = FX_MAX_VOICES;

/// A voice to start in [`mpl_vm_mixer_render`]: 48 kHz mono s16 host PCM (e.g. from
/// `mpl_vm_synth_pcm`) that stays alive and unchanged until `id` is reported ended.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MPLVmMixVoice {
    /// Host id, reported back in `ended_ids`.
    pub id: u64,
    /// `len` samples; may be NULL when `len` is 0.
    pub pcm: *const i16,
    /// Sample count; 0 ends at once and steals nothing.
    pub len: usize,
    /// `0..=1`.
    pub gain: f32,
}

const NO_VOICE: MPLVmMixVoice = MPLVmMixVoice { id: 0, pcm: ptr::null(), len: 0, gain: 0.0 };

/// Host PCM a voice reads until the mixer reports its id ended (and drops it).
#[derive(Debug)]
struct HostPcm {
    ptr: NonNull<i16>,
    len: usize,
}

impl HostPcm {
    fn new(v: &MPLVmMixVoice) -> Self {
        let ptr = if v.len == 0 {
            NonNull::dangling()
        } else {
            NonNull::new(v.pcm.cast_mut()).expect("mpl_vm_mixer_render rejected NULL pcm with samples")
        };
        Self { ptr, len: v.len }
    }
}

impl AsRef<[i16]> for HostPcm {
    fn as_ref(&self) -> &[i16] {
        // SAFETY: `mpl_vm_mixer_render`'s contract keeps `pcm[..len]` readable and unchanged until the
        // voice's id is reported ended, which is when the mixer drops this value; an empty voice uses
        // an aligned dangling pointer.
        #[allow(unsafe_code)]
        unsafe {
            std::slice::from_raw_parts(self.ptr.as_ptr(), self.len)
        }
    }
}

/// Opaque mixer. One thread owns it (the platform audio render thread); the host queues starts to it.
pub struct MPLVmMixer {
    inner: FxMixer<HostPcm>,
}

/// Creates a mixer (48 kHz mono s16, [`MPL_VM_MIXER_VOICES`] voices). Free with [`mpl_vm_mixer_destroy`].
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn mpl_vm_mixer_create() -> *mut MPLVmMixer {
    Box::into_raw(Box::new(MPLVmMixer { inner: FxMixer::new() }))
}

/// Destroys a mixer; the PCM of its sounding voices is the host's again. NULL is a no-op.
///
/// # Safety
/// `m` must be NULL or a live mixer from [`mpl_vm_mixer_create`], destroyed once, not during a render.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_mixer_destroy(m: *mut MPLVmMixer) {
    if !m.is_null() {
        // SAFETY: `m` came from `Box::into_raw` in `mpl_vm_mixer_create` and is freed once.
        drop(unsafe { Box::from_raw(m) });
    }
}

fn unit(x: f32) -> bool {
    (0.0..=1.0).contains(&x)
}

/// `MPL_VM_E_ARG` for a gain or volume outside `0..=1` (NaN included), `MPL_VM_E_NULL` for NULL PCM
/// with samples.
fn check(starts: &[MPLVmMixVoice], volume: f32) -> i32 {
    if !unit(volume) || starts.iter().any(|v| !unit(v.gain)) {
        MPL_VM_E_ARG
    } else if starts.iter().any(|v| v.pcm.is_null() && v.len > 0) {
        MPL_VM_E_NULL
    } else {
        MPL_VM_OK
    }
}

/// Starts `starts` in order, then mixes `out`; returns how many ids went to `ended`
/// (≤ `starts.len() + MPL_VM_MIXER_VOICES`: every voice ends at most once).
fn render(mixer: &mut FxMixer<HostPcm>, starts: &[MPLVmMixVoice], volume: f32, out: &mut [i16], ended: &mut [u64]) -> usize {
    let mut n = 0;
    let mut sink = |id| {
        ended[n] = id;
        n += 1;
    };
    for v in starts {
        mixer.start(v.id, HostPcm::new(v), f64::from(v.gain), &mut sink);
    }
    mixer.mix(out, f64::from(volume), &mut sink);
    n
}

/// Starts `starts[0..n_starts]` at the first frame of this buffer, in order (a start beyond
/// [`MPL_VM_MIXER_VOICES`] sounding voices steals the oldest), then mixes `frames` frames into `out`.
/// `ended_ids[0..*n_ended]` = ids whose PCM the mixer no longer reads: stolen or empty starts in
/// start order, then voices that finished in this buffer in start order. `ended_cap` must be
/// ≥ `n_starts + MPL_VM_MIXER_VOICES`, else `MPL_VM_E_BUFFER` with `*n_ended` = that need; a gain or
/// `volume` outside `0..=1` is `MPL_VM_E_ARG`; NULL `pcm` with samples is `MPL_VM_E_NULL`. On any
/// error nothing changes. Audio thread: no allocation, lock or syscall; `O(frames × 8)`.
///
/// # Safety
/// `m` NULL or a live mixer owned by the calling thread; `starts` (when `n_starts > 0`) readable for
/// `n_starts` voices whose PCM stays readable and unchanged until reported ended; `out` (when
/// `frames > 0`) writable for `frames` samples; `ended_ids` NULL or writable for `ended_cap` ids;
/// `n_ended` NULL or writable.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_mixer_render(
    m: *mut MPLVmMixer,
    starts: *const MPLVmMixVoice,
    n_starts: usize,
    volume: f32,
    out: *mut i16,
    frames: usize,
    ended_ids: *mut u64,
    ended_cap: usize,
    n_ended: *mut usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `m` is NULL or a live mixer owned by this thread per contract.
        let Some(m) = (unsafe { m.as_mut() }) else {
            return MPL_VM_E_NULL;
        };
        // SAFETY: `n_ended` is NULL or writable per contract.
        let Some(n_ended) = (unsafe { n_ended.as_mut() }) else {
            return MPL_VM_E_NULL;
        };
        *n_ended = 0;
        if (starts.is_null() && n_starts > 0) || (out.is_null() && frames > 0) {
            return MPL_VM_E_NULL;
        }
        let need = n_starts.saturating_add(MPL_VM_MIXER_VOICES);
        if ended_ids.is_null() || ended_cap < need {
            *n_ended = need;
            return MPL_VM_E_BUFFER;
        }
        let starts = if n_starts == 0 {
            &[][..]
        } else {
            // SAFETY: non-NULL `starts` holds `n_starts` readable voices per contract.
            unsafe { std::slice::from_raw_parts(starts, n_starts) }
        };
        let rc = check(starts, volume);
        if rc != MPL_VM_OK {
            return rc;
        }
        let out = if frames == 0 {
            &mut [][..]
        } else {
            // SAFETY: non-NULL `out` is writable for `frames` samples per contract.
            unsafe { std::slice::from_raw_parts_mut(out, frames) }
        };
        // SAFETY: non-NULL `ended_ids` is writable for `ended_cap` ids per contract.
        let ended = unsafe { std::slice::from_raw_parts_mut(ended_ids, ended_cap) };
        *n_ended = render(&mut m.inner, starts, volume, out, ended);
        MPL_VM_OK
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

// --- JNI twins (`NativeEngine.mplVmMixer*`) ---

const JNI_DELETE_LOCAL_REF: usize = 23;
const JNI_GET_OBJECT_ARRAY_ELEMENT: usize = 173;
const JNI_GET_LONG_ARRAY_REGION: usize = 204;
const JNI_GET_FLOAT_ARRAY_REGION: usize = 205;
const JNI_SET_LONG_ARRAY_REGION: usize = 212;
const JNI_GET_DIRECT_BUFFER_ADDRESS: usize = 230;
const JNI_GET_DIRECT_BUFFER_CAPACITY: usize = 231;

/// Function-table entry `slot` of `env` as `F`, which must be that entry's exact function-pointer type.
#[allow(unsafe_code)]
unsafe fn jni_fn<F: Copy>(env: JniEnv, slot: usize) -> F {
    assert_eq!(size_of::<F>(), size_of::<*const c_void>(), "JNI entry {slot} is a function pointer");
    // SAFETY: `env` is the caller's live `JNIEnv*`.
    let raw = unsafe { jni_slot(env, slot) }.expect("JNI 1.6 function table entry");
    // SAFETY: the caller names `slot`'s exact signature as `F`, a function pointer of `raw`'s size.
    unsafe { std::mem::transmute_copy(&raw) }
}

/// `Get<T>ArrayRegion(array, i, 1)` through `slot`, for an array longer than `i`.
#[allow(unsafe_code)]
unsafe fn jni_get_one<T: Copy + Default>(env: JniEnv, slot: usize, array: JObject, i: usize) -> T {
    let mut v = T::default();
    // SAFETY: `slot` is a `Get<T>ArrayRegion` entry: `fn(JNIEnv*, jarray, jsize, jsize, T*)`.
    let f: unsafe extern "system" fn(JniEnv, JObject, i32, i32, *mut T) = unsafe { jni_fn(env, slot) };
    // SAFETY: `i < len(array) ≤ i32::MAX`; `v` is one writable `T`.
    unsafe { f(env, array, i as i32, 1, &mut v) };
    v
}

/// `SetLongArrayRegion(array, at, ids)` for an array of length ≥ `at + ids.len()`.
#[allow(unsafe_code)]
unsafe fn jni_set_longs(env: JniEnv, array: JObject, at: usize, ids: &[u64]) {
    if ids.is_empty() {
        return;
    }
    // SAFETY: slot 212 is `SetLongArrayRegion`: `fn(JNIEnv*, jlongArray, jsize, jsize, const jlong*)`.
    let f: unsafe extern "system" fn(JniEnv, JObject, i32, i32, *const u64) =
        unsafe { jni_fn(env, JNI_SET_LONG_ARRAY_REGION) };
    // SAFETY: the range is inside `array` (caller); `u64` and `jlong` share size and alignment.
    unsafe { f(env, array, at as i32, ids.len() as i32, ids.as_ptr()) };
}

/// A direct `ByteBuffer` as native-order s16 samples: `(address, capacity / 2)`, NULL for capacity 0.
/// `MPL_VM_E_NULL` for a null buffer, `MPL_VM_E_ARG` for a heap buffer, odd capacity or odd address.
#[allow(unsafe_code)]
unsafe fn jni_direct_i16(env: JniEnv, buf: JObject) -> Result<(*mut i16, usize), i32> {
    if buf.is_null() {
        return Err(MPL_VM_E_NULL);
    }
    // SAFETY: slot 231 is `GetDirectBufferCapacity`: `fn(JNIEnv*, jobject) -> jlong`.
    let cap_fn: unsafe extern "system" fn(JniEnv, JObject) -> i64 =
        unsafe { jni_fn(env, JNI_GET_DIRECT_BUFFER_CAPACITY) };
    // SAFETY: slot 230 is `GetDirectBufferAddress`: `fn(JNIEnv*, jobject) -> void*`.
    let addr_fn: unsafe extern "system" fn(JniEnv, JObject) -> *mut c_void =
        unsafe { jni_fn(env, JNI_GET_DIRECT_BUFFER_ADDRESS) };
    // SAFETY: `buf` is a live local reference of the caller's frame.
    let Ok(bytes) = usize::try_from(unsafe { cap_fn(env, buf) }) else {
        return Err(MPL_VM_E_ARG); // -1: not a direct buffer
    };
    if bytes == 0 {
        return Ok((ptr::null_mut(), 0));
    }
    // SAFETY: as above.
    let addr = unsafe { addr_fn(env, buf) }.cast::<i16>();
    if addr.is_null() || !bytes.is_multiple_of(2) || !addr.is_aligned() {
        return Err(MPL_VM_E_ARG);
    }
    Ok((addr, bytes / 2))
}

/// Start `i` of the JNI arrays (each longer than `i`) as a checked [`MPLVmMixVoice`].
#[allow(unsafe_code)]
unsafe fn jni_voice(env: JniEnv, ids: JObject, pcm: JObject, gains: JObject, i: usize, volume: f32) -> Result<MPLVmMixVoice, i32> {
    // SAFETY: `ids` is a `long[]` longer than `i`.
    let id: u64 = unsafe { jni_get_one(env, JNI_GET_LONG_ARRAY_REGION, ids, i) };
    // SAFETY: `gains` is a `float[]` longer than `i`.
    let gain: f32 = unsafe { jni_get_one(env, JNI_GET_FLOAT_ARRAY_REGION, gains, i) };
    // SAFETY: slot 173 is `GetObjectArrayElement`: `fn(JNIEnv*, jobjectArray, jsize) -> jobject`.
    let get: unsafe extern "system" fn(JniEnv, JObject, i32) -> JObject =
        unsafe { jni_fn(env, JNI_GET_OBJECT_ARRAY_ELEMENT) };
    // SAFETY: slot 23 is `DeleteLocalRef`: `fn(JNIEnv*, jobject)`.
    let delete: unsafe extern "system" fn(JniEnv, JObject) = unsafe { jni_fn(env, JNI_DELETE_LOCAL_REF) };
    // SAFETY: `pcm` is a `ByteBuffer[]` longer than `i`.
    let buf = unsafe { get(env, pcm, i as i32) };
    // SAFETY: `buf` is null or a fresh local reference.
    let direct = unsafe { jni_direct_i16(env, buf) };
    if !buf.is_null() {
        // SAFETY: the local reference is not used again; the host keeps the buffer itself reachable.
        unsafe { delete(env, buf) };
    }
    let (pcm, len) = direct?;
    let v = MPLVmMixVoice { id, pcm, len, gain };
    match check(&[v], volume) {
        MPL_VM_OK => Ok(v),
        rc => Err(rc),
    }
}

/// JNI: `NativeEngine.mplVmMixerCreate(): Long` — [`mpl_vm_mixer_create`].
#[allow(unsafe_code)]
#[no_mangle]
pub extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmMixerCreate(_env: JniEnv, _cls: JObject) -> i64 {
    mpl_vm_mixer_create() as usize as i64
}

/// JNI: `NativeEngine.mplVmMixerDestroy(mixer: Long)` — [`mpl_vm_mixer_destroy`].
///
/// # Safety
/// `mixer` is 0 or from `mplVmMixerCreate`, destroyed once, not during a render.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmMixerDestroy(
    _env: JniEnv,
    _cls: JObject,
    mixer: i64,
) {
    // SAFETY: forwarded caller contract.
    unsafe { mpl_vm_mixer_destroy(mixer as usize as *mut MPLVmMixer) };
}

/// JNI: `NativeEngine.mplVmMixerRender(mixer: Long, ids: LongArray, pcm: Array<ByteBuffer>, gains: FloatArray,
/// nStarts: Int, volume: Float, out: ByteBuffer, frames: Int, ended: LongArray): Int` — [`mpl_vm_mixer_render`]
/// with starts `0 until nStarts` of the three arrays (host-reused, may be longer). `pcm[i]` and `out` are
/// direct buffers in native byte order (`ByteBuffer.allocateDirect(n * 2).order(ByteOrder.nativeOrder())`);
/// a start's samples are the whole capacity of `pcm[i]` (`slice()` for a sub-range) and the host keeps that
/// buffer reachable until its id is reported ended; `out` holds ≥ `frames * 2` bytes. Returns the number of
/// ids written to `ended` (size ≥ `nStarts + MPL_VM_MIXER_VOICES`, else `MPL_VM_E_BUFFER`) or a negative
/// `MPL_VM_E_*` (heap or misaligned buffer: `MPL_VM_E_ARG`). Audio thread; no allocation; on error nothing changes.
///
/// # Safety
/// Valid JNI call frame; `mixer` is 0 or a live mixer owned by the calling thread.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmMixerRender(
    env: JniEnv,
    _cls: JObject,
    mixer: i64,
    ids: JObject,
    pcm: JObject,
    gains: JObject,
    n_starts: i32,
    volume: f32,
    out: JObject,
    frames: i32,
    ended: JObject,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let m = mixer as usize as *mut MPLVmMixer;
        if m.is_null() {
            return MPL_VM_E_NULL;
        }
        let (Ok(n), Ok(frames)) = (usize::try_from(n_starts), usize::try_from(frames)) else {
            return MPL_VM_E_ARG;
        };
        let mut lens = [0usize; 4];
        for (len, array) in lens.iter_mut().zip([ids, pcm, gains, ended]) {
            // SAFETY: each is null or an array of the caller's frame.
            let Some(l) = (unsafe { jni_array_len(env, array) }) else {
                return MPL_VM_E_NULL;
            };
            *len = l;
        }
        if lens[..3].iter().any(|&l| l < n) {
            return MPL_VM_E_ARG;
        }
        if lens[3] < n + MPL_VM_MIXER_VOICES {
            return MPL_VM_E_BUFFER;
        }
        // SAFETY: `out` is null or a local reference of the caller's frame.
        let (out, out_samples) = match unsafe { jni_direct_i16(env, out) } {
            Ok(direct) => direct,
            Err(rc) => return rc,
        };
        if out_samples < frames {
            return MPL_VM_E_BUFFER;
        }
        // Every start is checked before the mixer changes.
        for i in 0..n {
            // SAFETY: the three arrays are longer than `i` (checked above).
            if let Err(rc) = unsafe { jni_voice(env, ids, pcm, gains, i, volume) } {
                return rc;
            }
        }
        // The C entry, MPL_VM_MIXER_VOICES starts at a time (no allocation); only the last call mixes.
        let mut written = 0;
        let mut i = 0;
        loop {
            let take = (n - i).min(MPL_VM_MIXER_VOICES);
            let mut chunk = [NO_VOICE; MPL_VM_MIXER_VOICES];
            for (j, slot) in chunk[..take].iter_mut().enumerate() {
                // SAFETY: as in the check loop.
                *slot = unsafe { jni_voice(env, ids, pcm, gains, i + j, volume) }.expect("start checked above");
            }
            i += take;
            let last = i == n;
            let mut ids_out = [0u64; 2 * MPL_VM_MIXER_VOICES];
            let mut k = 0;
            // SAFETY: `chunk[..take]` are checked voices; `out` holds ≥ `frames` samples (only passed
            // with the last chunk); `ids_out` holds `take + MPL_VM_MIXER_VOICES` ids.
            let rc = unsafe {
                mpl_vm_mixer_render(
                    m,
                    chunk.as_ptr(),
                    take,
                    volume,
                    if last { out } else { ptr::null_mut() },
                    if last { frames } else { 0 },
                    ids_out.as_mut_ptr(),
                    ids_out.len(),
                    &mut k,
                )
            };
            if rc != MPL_VM_OK {
                return rc;
            }
            // SAFETY: at most `n + MPL_VM_MIXER_VOICES ≤ ended.size` ids end across the chunks.
            unsafe { jni_set_longs(env, ended, written, &ids_out[..k]) };
            written += k;
            if last {
                return written as i32;
            }
        }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}
