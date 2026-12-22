//! JNI mirrors of `kdl/layout.rs` (`NativeEngine.mkdLayout*`, `mkdBuildThm`), plan C3. The handle is `mkdThmOpen`'s.
//!
//! A stale id (`MKD_E_STALE_ID`, −30: the solve was evicted from the two-entry LRU, or `mkd_release_bakes` ran) is a normal
//! state, not an error, so it never throws; the app resolves again:
//! - `mkdLayoutCells` and `mkdBuildThm` return `null`;
//! - `mkdLayoutHit` returns `STALE_HIT` (−2; −1 is "nothing hit");
//! - `mkdLayoutCellAt` returns −30 (and 0 when it wrote `out`).
//!
//! Every other failure throws `IllegalArgumentException` carrying the `mkd_*` code, as the rest of this module does.
//!
//! `mkdBuildThm` takes the `MKDBuildInput` as three byte arrays, little-endian:
//! - `input` (56 bytes): `u32 flags`, `u64 layout_id`, `u64 cells_id`, `f32 scroll`, `f32 clock_ms`, `u16 popup_key`
//!   (`0xFFFF` none), `u8 palette_index`, `u8 effects_tier`, `u8 glass_shape_override`, `u8 glyph_scene`, `u16 0`,
//!   `i64 glyph_distance`, then the 12 `MKDEnv` bytes in struct order (daypart, season, weather, temp, battery, power,
//!   festival, mode, field_kind, `known` (bit0 power, bit1 mode, bit2 field_kind), 2 reserved);
//! - `faces`: per slot, `u8 icon_id`, `u8 flags`, `u8 label_pt`, `u8 0`, `u16 text_len`, `u16 hint_len`, the text, the
//!   hint (UTF-8);
//! - `cellTexts`: per request cell, `u16 len`, the text.

use super::thm::OwnedThm;
use super::{new_byte_array, read_bytes, throw_arg, throw_internal, write_floats, JByteArray, JClass, JFloat, JFloatArray, JInt, JNIEnv};
use crate::kdl::layout::{
    build_thm_entry, layout_cell_at, layout_cells, layout_hit, layout_parts, layout_resolve, LayoutHost, MKDBuildInput, MKDCellText, MKDEnv, MKDKeyFace, MKDLayoutBox,
    ThmHost,
};
use crate::kdl::{mkd_free_buffer, MKDBuffer};
use meowpuut_kdl::layout::LayoutCache;
use meowpuut_kdl::layout::LayoutTheme;
use meowpuut_kdl::thm::Thm;

type JLong = i64;

/// `mkdLayoutHit`'s answer for a stale id.
pub const STALE_HIT: JInt = -2;
const STALE: i32 = -30;

impl LayoutHost for OwnedThm {
    fn with_layout<R>(&self, f: impl FnOnce(&mut LayoutCache, &LayoutTheme) -> R) -> Result<R, i32> {
        self.layout.with(|| self.thm(), f)
    }
}

impl ThmHost for OwnedThm {
    fn thm(&self) -> Thm<'_> {
        Thm::from_checked(&self.bytes, self.index.clone())
    }
}

fn empty() -> MKDBuffer {
    MKDBuffer::empty()
}

/// Copies a result buffer into a Java array and frees it.
///
/// # Safety
/// `env` is a valid JNI environment; `buf` came from an `mkd_*` call that returned 0.
#[allow(unsafe_code)]
unsafe fn take_buffer(env: *mut JNIEnv, buf: &mut MKDBuffer) -> JByteArray {
    // SAFETY: a returned buffer holds `len` readable bytes until freed.
    let arr = unsafe { new_byte_array(env, buf.as_slice()) };
    // SAFETY: freed once.
    unsafe { mkd_free_buffer(buf) };
    arr
}

#[allow(unsafe_code)]
unsafe fn fail(env: *mut JNIEnv, what: &str, code: i32) {
    if code == -6 {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_internal(env, what) };
    } else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, &format!("{what}: failed (code={code})")) };
    }
}

/// `NativeEngine.mkdThmLayoutParts(handle: Long): Int` — `mkd_thm_layout_parts`: the parts bits (≥ 0), or the
/// negative error code (an unreadable `MODL`).
///
/// # Safety
/// `handle` is a live handle from `mkdThmOpen`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdThmLayoutParts(_env: *mut JNIEnv, _cls: JClass, handle: JLong) -> JInt {
    let mut parts = 0u32;
    // SAFETY: a live handle per the caller contract; `parts` is writable.
    match unsafe { layout_parts(handle as *const OwnedThm, &mut parts) } {
        0 => parts as JInt,
        code => code,
    }
}

/// `NativeEngine.mkdLayoutResolve(handle: Long, mli: ByteArray): ByteArray` — `mkd_layout_resolve`.
///
/// # Safety
/// `env` is a valid JNI environment pointer; `handle` is a live handle from `mkdThmOpen`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdLayoutResolve(
    env: *mut JNIEnv,
    _cls: JClass,
    handle: JLong,
    mli: JByteArray,
) -> JByteArray {
    // SAFETY: forwarded JNI `env` and array.
    let Some(mli) = (unsafe { read_bytes(env, mli) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdLayoutResolve: null mli (code=-1)") };
        return std::ptr::null_mut();
    };
    let mut out = empty();
    // SAFETY: a live handle per the caller contract; `out` is writable.
    let code = unsafe { layout_resolve(handle as *const OwnedThm, mli.as_ptr(), mli.len(), &mut out) };
    if code != 0 {
        // SAFETY: forwarded JNI `env`.
        unsafe { fail(env, "mkdLayoutResolve", code) };
        return std::ptr::null_mut();
    }
    // SAFETY: forwarded JNI `env`; `out` was filled by a successful call.
    unsafe { take_buffer(env, &mut out) }
}

/// `NativeEngine.mkdLayoutCells(handle: Long, layoutId: Long, mlc: ByteArray): ByteArray` — `mkd_layout_cells`.
///
/// # Safety
/// As [`Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdLayoutResolve`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdLayoutCells(
    env: *mut JNIEnv,
    _cls: JClass,
    handle: JLong,
    layout_id: JLong,
    mlc: JByteArray,
) -> JByteArray {
    // SAFETY: forwarded JNI `env` and array.
    let Some(mlc) = (unsafe { read_bytes(env, mlc) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdLayoutCells: null mlc (code=-1)") };
        return std::ptr::null_mut();
    };
    let mut out = empty();
    // SAFETY: a live handle per the caller contract; `out` is writable.
    let code = unsafe { layout_cells(handle as *const OwnedThm, layout_id as u64, mlc.as_ptr(), mlc.len(), &mut out) };
    if code == STALE {
        return std::ptr::null_mut();
    }
    if code != 0 {
        // SAFETY: forwarded JNI `env`.
        unsafe { fail(env, "mkdLayoutCells", code) };
        return std::ptr::null_mut();
    }
    // SAFETY: forwarded JNI `env`; `out` was filled by a successful call.
    unsafe { take_buffer(env, &mut out) }
}

/// `NativeEngine.mkdLayoutHit(handle, layoutId, cellsId, target: Int, scroll, x, y): Int` — `mkd_layout_hit`; the index
/// or −1.
///
/// # Safety
/// As [`Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdLayoutResolve`].
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdLayoutHit(
    env: *mut JNIEnv,
    _cls: JClass,
    handle: JLong,
    layout_id: JLong,
    cells_id: JLong,
    target: JInt,
    scroll: JFloat,
    x: JFloat,
    y: JFloat,
) -> JInt {
    let mut index = -1i32;
    let target = u8::try_from(target).unwrap_or(u8::MAX);
    // SAFETY: a live handle per the caller contract.
    let code = unsafe { layout_hit(handle as *const OwnedThm, layout_id as u64, cells_id as u64, target, scroll, x, y, &mut index) };
    if code == STALE {
        return STALE_HIT;
    }
    if code != 0 {
        // SAFETY: forwarded JNI `env`.
        unsafe { fail(env, "mkdLayoutHit", code) };
        return -1;
    }
    index
}

/// `NativeEngine.mkdLayoutCellAt(handle, cellsId, index: Int, scroll, out: FloatArray): Int` — `mkd_layout_cell_at`:
/// `out` (length ≥ 5) gets `cx, cy, w, h, angle`; returns 0, or −30 when the cells were evicted (`out` untouched).
///
/// # Safety
/// As [`Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdLayoutResolve`]; `out` is a Java float array.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdLayoutCellAt(
    env: *mut JNIEnv,
    _cls: JClass,
    handle: JLong,
    cells_id: JLong,
    index: JInt,
    scroll: JFloat,
    out: JFloatArray,
) -> JInt {
    let mut b = MKDLayoutBox::default();
    let index = u16::try_from(index).unwrap_or(u16::MAX);
    // SAFETY: a live handle per the caller contract; `b` is writable.
    let code = unsafe { layout_cell_at(handle as *const OwnedThm, cells_id as u64, index, scroll, &mut b) };
    if code == STALE {
        return STALE;
    }
    if code != 0 {
        // SAFETY: forwarded JNI `env`.
        unsafe { fail(env, "mkdLayoutCellAt", code) };
        return code;
    }
    // SAFETY: forwarded JNI `env` and array.
    if !unsafe { write_floats(env, out, &b.to_array()) } {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdLayoutCellAt: out must be a float array of length >= 5 (code=-1)") };
        return -1;
    }
    0
}

fn le_u16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

/// The `faces` blob as `(icon_id, flags, label_pt, text, hint)`.
fn read_faces(b: &[u8]) -> Option<Vec<(u8, u8, u8, &str, &str)>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < b.len() {
        let head = b.get(at..at + 8)?;
        let (text_len, hint_len) = (usize::from(le_u16(head, 4)?), usize::from(le_u16(head, 6)?));
        at += 8;
        let text = std::str::from_utf8(b.get(at..at + text_len)?).ok()?;
        at += text_len;
        let hint = std::str::from_utf8(b.get(at..at + hint_len)?).ok()?;
        at += hint_len;
        out.push((head[0], head[1], head[2], text, hint));
    }
    Some(out)
}

fn read_cell_texts(b: &[u8]) -> Option<Vec<&str>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < b.len() {
        let len = usize::from(le_u16(b, at)?);
        at += 2;
        out.push(std::str::from_utf8(b.get(at..at + len)?).ok()?);
        at += len;
    }
    Some(out)
}

/// `NativeEngine.mkdBuildThm(handle: Long, input: ByteArray, faces: ByteArray, cellTexts: ByteArray): ByteArray?` —
/// `mkd_build_thm` (blob layouts in the module doc); `null` when the page or cells it names were evicted.
///
/// # Safety
/// As [`Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdLayoutResolve`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdBuildThm(
    env: *mut JNIEnv,
    _cls: JClass,
    handle: JLong,
    input: JByteArray,
    faces: JByteArray,
    cell_texts: JByteArray,
) -> JByteArray {
    // SAFETY: forwarded JNI `env` and arrays.
    let (input, faces, texts) = unsafe { (read_bytes(env, input), read_bytes(env, faces), read_bytes(env, cell_texts)) };
    let (Some(input), Some(faces), Some(texts)) = (input, faces, texts) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdBuildThm: null input, faces or cellTexts (code=-1)") };
        return std::ptr::null_mut();
    };
    let (Some(faces), Some(texts)) = (read_faces(&faces), read_cell_texts(&texts)) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdBuildThm: faces or cellTexts blob is malformed (code=-1)") };
        return std::ptr::null_mut();
    };
    if input.len() != 56 {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdBuildThm: input must be 56 bytes (code=-33)") };
        return std::ptr::null_mut();
    }
    let u32_at = |at: usize| u32::from_le_bytes(input[at..at + 4].try_into().expect("4 bytes"));
    let u64_at = |at: usize| u64::from_le_bytes(input[at..at + 8].try_into().expect("8 bytes"));
    let raw_faces: Vec<MKDKeyFace> = faces
        .iter()
        .map(|&(icon_id, flags, label_pt, text, hint)| MKDKeyFace {
            text: text.as_ptr(),
            text_len: text.len(),
            hint: hint.as_ptr(),
            hint_len: hint.len(),
            icon_id,
            flags,
            label_pt,
            reserved0: 0,
            reserved1: 0,
        })
        .collect();
    let raw_texts: Vec<MKDCellText> = texts.iter().map(|t| MKDCellText::new(t)).collect();
    let build = MKDBuildInput {
        struct_size: 96,
        flags: u32_at(0),
        layout_id: u64_at(4),
        cells_id: u64_at(12),
        env: MKDEnv::from_bytes(input[44..56].try_into().expect("12 bytes")),
        scroll: f32::from_bits(u32_at(20)),
        clock_ms: f32::from_bits(u32_at(24)),
        popup_key: u16::from_le_bytes([input[28], input[29]]),
        palette_index: input[30],
        effects_tier: input[31],
        glass_shape_override: input[32],
        glyph_scene: input[33],
        replay_max_version: 0,
        studio_flags: 0,
        reserved1: 0,
        glyph_distance: u64_at(36) as i64,
        faces: raw_faces.as_ptr(),
        face_count: raw_faces.len(),
        cell_texts: raw_texts.as_ptr(),
        cell_text_count: raw_texts.len(),
    };
    let mut out = empty();
    // SAFETY: a live handle per the caller contract; the pointers inside `build` borrow the arrays above.
    let code = unsafe { build_thm_entry(handle as *const OwnedThm, &build, &mut out) };
    if code == STALE {
        return std::ptr::null_mut();
    }
    if code != 0 {
        // SAFETY: forwarded JNI `env`.
        unsafe { fail(env, "mkdBuildThm", code) };
        return std::ptr::null_mut();
    }
    // SAFETY: forwarded JNI `env`; `out` was filled by a successful call.
    unsafe { take_buffer(env, &mut out) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(icon: u8, flags: u8, pt: u8, text: &str, hint: &str) -> Vec<u8> {
        let mut v = vec![icon, flags, pt, 0];
        v.extend_from_slice(&(text.len() as u16).to_le_bytes());
        v.extend_from_slice(&(hint.len() as u16).to_le_bytes());
        v.extend_from_slice(text.as_bytes());
        v.extend_from_slice(hint.as_bytes());
        v
    }

    #[test]
    fn the_blobs_the_kotlin_side_sends_parse_and_damage_is_refused() {
        let blob = [face(1, 3, 17, "ㄅ", "b"), face(0, 0, 0, "", ""), face(0x80, 1, 0, "q", "")].concat();
        let faces = read_faces(&blob).expect("parses");
        assert_eq!(faces, vec![(1, 3, 17, "ㄅ", "b"), (0, 0, 0, "", ""), (0x80, 1, 0, "q", "")]);
        assert!(read_faces(&blob[..blob.len() - 1]).is_none(), "a cut text");
        assert!(read_faces(&[0, 0, 0, 0, 2, 0, 0, 0, 0xFF, 0xFE]).is_none(), "not UTF-8");
        let mut texts = Vec::new();
        for t in ["喵", "", "撲a"] {
            texts.extend_from_slice(&(t.len() as u16).to_le_bytes());
            texts.extend_from_slice(t.as_bytes());
        }
        assert_eq!(read_cell_texts(&texts).expect("parses"), vec!["喵", "", "撲a"]);
        assert!(read_cell_texts(&texts[..texts.len() - 1]).is_none());
    }
}
