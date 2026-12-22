//! Local-image ABI shared by the VM (`mpl_vm_*`) and the keyboard builder (`mkd_*`)
//! (`LANGUAGE.md` §9.5, `CANVAS.md` §8.11, G-09).
//!
//! The host decodes a picked file with its hardware decoder (≤ 2048 px long side),
//! hands sRGB RGBA8 to [`mpl_vm_image_encode`] once to get a PNG and its pixel id,
//! stores `assets/<sha256>.png`, and later binds only `(w, h)` per slot. No call
//! here returns texel data: pixels go in once (to be encoded) and never come back.

use std::panic::catch_unwind;

use meowpuut_script::host::{encode_rgba8_png, ImageId};
use meowpuut_script::limits::IMAGE_MAX_SIDE;

/// Matches `MPL_VM_OK` / `MPL_VM_E_*` (the encoder lives in the `mpl_vm_` family).
const OK: i32 = 0;
const E_NULL: i32 = -1;
const E_ARG: i32 = -2;
const E_BUFFER: i32 = -6;
const E_PANIC: i32 = -9;

/// One image reference in slot order (`MPLVmImageRef`): kind `0` = `img:` with the
/// SHA-256 in `id`; kind `1` = `builtin:` with the NUL-padded name in `id`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MPLVmImageRef {
    /// `0` = `img:`, `1` = `builtin:`.
    pub kind: u8,
    /// Zero.
    pub reserved: [u8; 3],
    /// Pixel id (`L§9.5`: SHA-256 of `MEWIMG1\0 ‖ w ‖ h ‖ RGBA8`), or the NUL-padded built-in name.
    pub id: [u8; 32],
}

/// Host-decoded size of one slot (`MPLVmImage`); `{0, 0}` = missing or skipped.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MPLVmImage {
    /// Decoded width in px (`0` with `h == 0` = missing).
    pub w: u16,
    /// Decoded height in px.
    pub h: u16,
}

const _: () = {
    assert!(std::mem::size_of::<MPLVmImageRef>() == 36);
    assert!(std::mem::size_of::<MPLVmImage>() == 4);
};

pub(crate) fn image_ref(id: &ImageId) -> MPLVmImageRef {
    let r = id.asset_ref();
    MPLVmImageRef { kind: r.kind, reserved: [0; 3], id: r.hash }
}

pub(crate) fn dims(slots: &[MPLVmImage]) -> Vec<(u16, u16)> {
    slots.iter().map(|s| (s.w, s.h)).collect()
}

/// JNI wire form of `MPLVmImageRef[]`: 36 bytes each, the C struct layout.
pub(crate) fn refs_le(ids: &[ImageId]) -> Vec<u8> {
    let mut out = Vec::with_capacity(ids.len() * 36);
    for id in ids {
        let r = image_ref(id);
        out.push(r.kind);
        out.extend_from_slice(&r.reserved);
        out.extend_from_slice(&r.id);
    }
    out
}

/// JNI wire form of `MPLVmImage[]`: `u16 w, u16 h` little-endian per slot.
pub(crate) fn dims_le(bytes: &[u8]) -> Option<Vec<(u16, u16)>> {
    if bytes.len() % 4 != 0 {
        return None;
    }
    Some(
        bytes
            .chunks_exact(4)
            .map(|c| (u16::from_le_bytes([c[0], c[1]]), u16::from_le_bytes([c[2], c[3]])))
            .collect(),
    )
}

/// Writes `refs` into a caller array of `cap` entries; `*n` always gets the count.
/// `E_BUFFER` when `cap` is too small (`out` may then be NULL).
///
/// # Safety
/// `out` is NULL or writable for `cap` entries; `n` is NULL or writable.
#[allow(unsafe_code)]
pub(crate) unsafe fn write_refs(refs: &[MPLVmImageRef], out: *mut MPLVmImageRef, cap: usize, n: *mut usize) -> i32 {
    if !n.is_null() {
        // SAFETY: `n` is non-null and writable per contract.
        unsafe { n.write(refs.len()) };
    }
    if refs.is_empty() {
        return OK;
    }
    if out.is_null() || cap < refs.len() {
        return E_BUFFER;
    }
    // SAFETY: `out` is non-null and writable for `cap >= refs.len()` entries.
    unsafe { std::ptr::copy_nonoverlapping(refs.as_ptr(), out, refs.len()) };
    OK
}

/// Encodes sRGB straight-alpha RGBA8 (`w * h * 4` bytes, rows top-down, no padding)
/// into a metadata-free PNG (IHDR/IDAT/IEND, real deflate) and writes its id: the
/// pixel hash `sha256("MEWIMG1\0" ‖ w:u16le ‖ h:u16le ‖ rgba8)`, independent of the
/// container bytes. `w` or `h` of 0 or above 2048 is `MPL_VM_E_ARG`. `*out_len`
/// always gets the PNG length; `MPL_VM_E_BUFFER` (nothing copied) when `cap` is
/// smaller, so a host can size the buffer with a first call of `cap = 0` (the
/// second call encodes again).
///
/// # Safety
/// `rgba8` is readable for `w * h * 4` bytes; `png_out` is NULL or writable for `cap`
/// bytes; `out_len` is writable; `sha256_out` is writable for 32 bytes.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_vm_image_encode(
    rgba8: *const u8,
    w: u32,
    h: u32,
    png_out: *mut u8,
    cap: usize,
    out_len: *mut usize,
    sha256_out: *mut u8,
) -> i32 {
    catch_unwind(|| {
        if rgba8.is_null() || out_len.is_null() || sha256_out.is_null() {
            return E_NULL;
        }
        if w == 0 || h == 0 || w > IMAGE_MAX_SIDE || h > IMAGE_MAX_SIDE {
            return E_ARG;
        }
        // SAFETY: the caller guarantees `w * h * 4` readable bytes (both sides ≤ 2048).
        let rgba = unsafe { std::slice::from_raw_parts(rgba8, (w as usize) * (h as usize) * 4) };
        let png = encode_rgba8_png(w as u16, h as u16, rgba).expect("dimensions and buffer length checked above");
        let need = png.bytes.len();
        // SAFETY: `out_len` is non-null and writable per contract.
        unsafe { out_len.write(need) };
        if png_out.is_null() || cap < need {
            return E_BUFFER;
        }
        // SAFETY: `png_out` is writable for `cap >= need` bytes; `sha256_out` for 32.
        unsafe {
            std::ptr::copy_nonoverlapping(png.bytes.as_ptr(), png_out, need);
            std::ptr::copy_nonoverlapping(png.sha256.as_ptr(), sha256_out, 32);
        }
        OK
    })
    .unwrap_or(E_PANIC)
}
