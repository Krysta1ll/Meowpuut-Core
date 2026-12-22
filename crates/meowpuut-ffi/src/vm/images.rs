//! `mpl_vm_*` local-image binding (`LANGUAGE.md` §9.5, `CANVAS.md` §8.11, G-09) and
//! the JNI twins of the image calls. Kept apart from `vm.rs` so parallel ABI work
//! merges without touching the same lines.

use std::panic::{catch_unwind, AssertUnwindSafe};

use meowpuut_script::host::{encode_rgba8_png, ImageBindError, ImageId, ImageSlotTable};
use meowpuut_script::limits::IMAGE_MAX_SIDE;

use super::{
    jni_array_len, jni_new_byte_array, jni_read_bytes, jni_write_bytes, JObject, JniEnv, MPLVm, MPL_VM_E_ARG,
    MPL_VM_E_NULL, MPL_VM_E_PANIC, MPL_VM_OK,
};
use crate::image_abi::{dims, dims_le, image_ref, refs_le, write_refs, MPLVmImage, MPLVmImageRef};

/// `Σ w·h·4` of the bound slots exceeds the host's `image_bytes` (`L§17.3a`); the
/// app reports `E-AST-004` at import, so the device never fails later.
pub const MPL_VM_E_IMAGE_BUDGET: i32 = -11;

fn module_ids(vm: &MPLVm) -> Vec<ImageId> {
    vm.inner
        .module()
        .ext
        .assets
        .iter()
        .map(|r| ImageId::from_asset_ref(r).expect("MBC1 verifier checked ext_table asset refs"))
        .collect()
}

fn bind(vm: &mut MPLVm, slots: &[(u16, u16)]) -> i32 {
    match ImageSlotTable::bind(vm.inner.host(), &module_ids(vm), slots) {
        Ok(table) => {
            let mut env = vm.inner.env().clone();
            env.images = table;
            vm.inner.set_env(env).expect("current env with a table inside the image budget");
            MPL_VM_OK
        }
        Err(ImageBindError::Budget { .. }) => MPL_VM_E_IMAGE_BUDGET,
        Err(ImageBindError::SlotCount | ImageBindError::Dimensions { .. }) => MPL_VM_E_ARG,
    }
}

/// Writes the module's image references (`ext_table` assets) in slot order.
/// `*n` always gets the count; `MPL_VM_E_BUFFER` when `cap` is smaller.
///
/// # Safety
/// `vm` is NULL or a live handle; `out` is NULL or writable for `cap` entries; `n` is NULL or writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_image_refs(vm: *const MPLVm, out: *mut MPLVmImageRef, cap: usize, n: *mut usize) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `vm` is NULL or a live handle per contract.
        let Some(vm) = (unsafe { vm.as_ref() }) else {
            return MPL_VM_E_NULL;
        };
        let refs: Vec<MPLVmImageRef> = module_ids(vm).iter().map(image_ref).collect();
        // SAFETY: forwarded caller contract for `out` / `n`.
        unsafe { write_refs(&refs, out, cap, n) }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// Binds host-decoded sizes: slot `i` (as `mpl_vm_image_refs` lists it) gets
/// `slots[i]`; `{0, 0}` = missing (grey placeholder, `asset.width/height == 0`).
/// `n` must equal the module's image count; a side of 0 (not both) or above 2048 is
/// `MPL_VM_E_ARG`; `MPL_VM_E_IMAGE_BUDGET` when `Σ w·h·4 > image_bytes`. Nothing is
/// bound on error.
///
/// # Safety
/// `vm` is NULL or a live exclusive handle; `slots` is readable for `n` entries (NULL when `n == 0`).
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_set_images(vm: *mut MPLVm, slots: *const MPLVmImage, n: usize) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `vm` is NULL or a live exclusive handle per contract.
        let Some(vm) = (unsafe { vm.as_mut() }) else {
            return MPL_VM_E_NULL;
        };
        let slots = if n == 0 {
            &[][..]
        } else if slots.is_null() {
            return MPL_VM_E_NULL;
        } else {
            // SAFETY: `slots` is readable for `n` entries per contract.
            unsafe { std::slice::from_raw_parts(slots, n) }
        };
        bind(vm, &dims(slots))
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// JNI: `NativeEngine.mplVmImageEncode(rgba: ByteArray, w: Int, h: Int, sha256Out: ByteArray): ByteArray?`
///
/// Returns a metadata-free PNG and writes its 32-byte pixel id into `sha256Out`; null when
/// `w`/`h` is 0 or above 2048, `rgba` is not `w * h * 4` bytes, or `sha256Out` is
/// shorter than 32.
///
/// # Safety
/// Valid JNI call frame arguments from Android ART/JVM.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmImageEncode(
    env: JniEnv,
    _cls: JObject,
    rgba: JObject,
    w: i32,
    h: i32,
    sha256_out: JObject,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        let side = 1..=IMAGE_MAX_SIDE as i32;
        if !side.contains(&w) || !side.contains(&h) {
            return std::ptr::null_mut();
        }
        let len = (w as usize) * (h as usize) * 4;
        // SAFETY: `env` and `rgba` belong to the caller's JNI frame.
        let Some(pixels) = (unsafe { jni_read_bytes(env, rgba, len) }) else {
            return std::ptr::null_mut();
        };
        // SAFETY: as above for `sha256_out`.
        if pixels.len() != len || unsafe { jni_array_len(env, sha256_out) }.is_none_or(|n| n < 32) {
            return std::ptr::null_mut();
        }
        let png = encode_rgba8_png(w as u16, h as u16, &pixels).expect("dimensions and buffer length checked above");
        // SAFETY: `sha256_out` has length ≥ 32.
        if !unsafe { jni_write_bytes(env, sha256_out, &png.sha256) } {
            return std::ptr::null_mut();
        }
        // SAFETY: allocates a new `jbyteArray` in the caller's frame.
        unsafe { jni_new_byte_array(env, &png.bytes) }
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// JNI: `NativeEngine.mplVmImageRefs(handle: Long): ByteArray?` — `MPLVmImageRef[]`
/// as 36-byte records (`kind, reserved[3], id[32]`); null for a null handle.
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmImageRefs(
    env: JniEnv,
    _cls: JObject,
    handle: i64,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` is 0 or a live handle from `mplVmCreate`.
        let Some(vm) = (unsafe { (handle as usize as *const MPLVm).as_ref() }) else {
            return std::ptr::null_mut();
        };
        // SAFETY: allocates a new `jbyteArray` in the caller's frame.
        unsafe { jni_new_byte_array(env, &refs_le(&module_ids(vm))) }
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// JNI: `NativeEngine.mplVmSetImages(handle: Long, slots: ByteArray): Int` — `slots` is
/// `MPLVmImage[]` as `u16 w, u16 h` little-endian per slot; codes as `mpl_vm_set_images`.
///
/// # Safety
/// Valid JNI call frame and `handle` from `mplVmCreate`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmSetImages(
    env: JniEnv,
    _cls: JObject,
    handle: i64,
    slots: JObject,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` is 0 or a live handle from `mplVmCreate`.
        let Some(vm) = (unsafe { (handle as usize as *mut MPLVm).as_mut() }) else {
            return MPL_VM_E_NULL;
        };
        // SAFETY: `env` and `slots` belong to the caller's JNI frame.
        let Some(bytes) = (unsafe { jni_read_bytes(env, slots, 4 * meowpuut_script::limits::IMAGES) }) else {
            return MPL_VM_E_ARG;
        };
        let Some(slots) = dims_le(&bytes) else {
            return MPL_VM_E_ARG;
        };
        bind(vm, &slots)
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}
