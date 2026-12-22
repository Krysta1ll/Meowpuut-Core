//! Android JNI entry points (`com.krysta1ll.meowpuut.android.engine.NativeEngine.mkd*`)
//! mirroring the `mkd_*` C ABI over flat primitive and byte arrays with zero silent error
//! swallowing: every invalid argument, malformed buffer, or rejected script throws a Java
//! `IllegalArgumentException` (or `IllegalStateException` on internal panic) carrying the
//! exact `mkd_*` code and detail.

pub(crate) mod cells;
mod a1b;
mod layout;
mod scene;
#[cfg(feature = "studio")]
mod studio;
mod thm;

use std::ffi::{c_char, c_void, CString};
use std::panic::catch_unwind;
use std::ptr;

use meowpuut_kdl::atlas::{lookup_pixel_glyph, pixel_atlas_r8};
use meowpuut_kdl::builder::{
    build_keyboard, build_keyboard_from_theme_json, params_from_json, BuildError, CandidateItem,
    KeyMetric, KeyRole, KeyTurn, LayoutState, ThemeSource,
};
use meowpuut_kdl::builtins::builtin_meow_source;
use meowpuut_script::drawlist::{
    compute_damage, eval_anim_ambient, eval_anim_key, validate, BudgetCfg, EvalTransform,
    FrameState, HitEvent, TouchSlot, ValidateError, MAX_DAMAGE_RECTS, MAX_RECENT_HITS,
    MAX_TOUCHES,
};

/// Opaque JNI `JNIEnv` (`const struct JNINativeInterface *`).
pub type JNIEnv = *const [*const c_void; 233];
/// Opaque JNI `jclass`.
pub type JClass = *mut c_void;
/// Opaque JNI `jbyteArray`.
pub type JByteArray = *mut c_void;
/// Opaque JNI `jintArray`.
pub type JIntArray = *mut c_void;
/// Opaque JNI `jobjectArray`.
pub type JObjectArray = *mut c_void;
/// Opaque JNI `jfloatArray`.
pub type JFloatArray = *mut c_void;

type JSize = i32;
type JInt = i32;
type JFloat = f32;
type JBoolean = u8;

// Frozen `JNINativeInterface` vtable indices (JDK 1.2+ / Android NDK `<jni.h>`).
const SLOT_FIND_CLASS: usize = 6;
const SLOT_THROW_NEW: usize = 14;
const SLOT_DELETE_LOCAL_REF: usize = 23;
const SLOT_GET_ARRAY_LENGTH: usize = 171;
const SLOT_GET_OBJECT_ARRAY_ELEMENT: usize = 173;
const SLOT_NEW_BYTE_ARRAY: usize = 176;
const SLOT_NEW_FLOAT_ARRAY: usize = 181;
const SLOT_GET_BYTE_ARRAY_REGION: usize = 200;
const SLOT_GET_INT_ARRAY_REGION: usize = 203;
const SLOT_SET_BYTE_ARRAY_REGION: usize = 208;
const SLOT_SET_INT_ARRAY_REGION: usize = 211;
const SLOT_SET_FLOAT_ARRAY_REGION: usize = 213;
const SLOT_EXCEPTION_CHECK: usize = 228;

const FRAME_WIRE_BYTES: usize = 204;
const LAYOUT_HEADER_BYTES: usize = 76;
/// Header byte 54 bit2: the wire is revision 3 (revision 2's expand key centre at 64..72 and 36-byte key headers with
/// the Pinyin reading's length, plus whether the readings breathe at 72 in a 76-byte header). Required, and revision
/// 2's bit1 is refused, so an older packer, whose keys would be read off, is refused instead of misread.
const LAYOUT_REVISION_3: u8 = 4;

type FindClassFn = unsafe extern "system" fn(*mut JNIEnv, *const c_char) -> JClass;
type ThrowNewFn = unsafe extern "system" fn(*mut JNIEnv, JClass, *const c_char) -> JInt;
type DeleteLocalRefFn = unsafe extern "system" fn(*mut JNIEnv, *mut c_void);
type GetArrayLengthFn = unsafe extern "system" fn(*mut JNIEnv, *mut c_void) -> JSize;
type GetObjectArrayElementFn = unsafe extern "system" fn(*mut JNIEnv, JObjectArray, JSize) -> *mut c_void;
type NewByteArrayFn = unsafe extern "system" fn(*mut JNIEnv, JSize) -> JByteArray;
type NewFloatArrayFn = unsafe extern "system" fn(*mut JNIEnv, JSize) -> JFloatArray;
type GetByteArrayRegionFn =
    unsafe extern "system" fn(*mut JNIEnv, JByteArray, JSize, JSize, *mut i8);
type GetIntArrayRegionFn =
    unsafe extern "system" fn(*mut JNIEnv, JIntArray, JSize, JSize, *mut JInt);
type SetByteArrayRegionFn =
    unsafe extern "system" fn(*mut JNIEnv, JByteArray, JSize, JSize, *const i8);
type SetIntArrayRegionFn =
    unsafe extern "system" fn(*mut JNIEnv, JIntArray, JSize, JSize, *const JInt);
type SetFloatArrayRegionFn =
    unsafe extern "system" fn(*mut JNIEnv, JFloatArray, JSize, JSize, *const JFloat);
type ExceptionCheckFn = unsafe extern "system" fn(*mut JNIEnv) -> JBoolean;

#[allow(unsafe_code)]
unsafe fn vtable_ptr(env: *mut JNIEnv, slot: usize) -> *const c_void {
    // SAFETY: JNI passes a valid thread-bound `JNIEnv*` pointing to `JNINativeInterface`.
    let table_ptr = unsafe { *env };
    // SAFETY: `JNINativeInterface` holds 233 function-pointer slots for the lifetime of the JVM.
    let table = unsafe { &*table_ptr };
    table[slot]
}

#[allow(unsafe_code)]
unsafe fn has_exception(env: *mut JNIEnv) -> bool {
    // SAFETY: `env` is the caller's live `JNIEnv*`.
    let raw = unsafe { vtable_ptr(env, SLOT_EXCEPTION_CHECK) };
    // SAFETY: slot 228 in `JNINativeInterface` has exact signature `ExceptionCheckFn`.
    let f: ExceptionCheckFn = unsafe { std::mem::transmute(raw) };
    // SAFETY: `env` is valid for this JNI call.
    unsafe { f(env) != 0 }
}

#[allow(unsafe_code)]
unsafe fn throw_java(env: *mut JNIEnv, class_desc: &'static [u8], msg: &str) {
    // SAFETY: `env` is valid for this JNI call.
    if unsafe { has_exception(env) } {
        return;
    }
    // SAFETY: `env` is valid for this JNI call.
    let find_raw = unsafe { vtable_ptr(env, SLOT_FIND_CLASS) };
    // SAFETY: slot 6 in `JNINativeInterface` has exact signature `FindClassFn`.
    let find_class: FindClassFn = unsafe { std::mem::transmute(find_raw) };
    // SAFETY: `class_desc` is a NUL-terminated static descriptor literal.
    let cls = unsafe { find_class(env, class_desc.as_ptr().cast()) };
    if cls.is_null() {
        return;
    }
    let clean: String = msg.chars().map(|c| if c == '\0' { ' ' } else { c }).collect();
    let Ok(c_msg) = CString::new(clean) else { return; };
    // SAFETY: `env` is valid for this JNI call.
    let throw_raw = unsafe { vtable_ptr(env, SLOT_THROW_NEW) };
    // SAFETY: slot 14 in `JNINativeInterface` has exact signature `ThrowNewFn`.
    let throw_new: ThrowNewFn = unsafe { std::mem::transmute(throw_raw) };
    // SAFETY: `cls` is non-null and `c_msg` is NUL-terminated.
    let _ = unsafe { throw_new(env, cls, c_msg.as_ptr()) };
}

#[allow(unsafe_code)]
pub(crate) unsafe fn throw_arg(env: *mut JNIEnv, msg: &str) {
    // SAFETY: forwarded JNI `env`.
    unsafe { throw_java(env, b"java/lang/IllegalArgumentException\0", msg) };
}

#[allow(unsafe_code)]
pub(crate) unsafe fn throw_internal(env: *mut JNIEnv, fn_name: &str) {
    // SAFETY: forwarded JNI `env`.
    unsafe {
        throw_java(
            env,
            b"java/lang/IllegalStateException\0",
            &format!("{fn_name}: internal engine panic (code=-6)"),
        )
    };
}

#[allow(unsafe_code)]
pub(crate) unsafe fn array_len(env: *mut JNIEnv, arr: *mut c_void) -> Option<usize> {
    if arr.is_null() {
        return None;
    }
    // SAFETY: `env` is valid for this JNI call.
    let raw = unsafe { vtable_ptr(env, SLOT_GET_ARRAY_LENGTH) };
    // SAFETY: slot 171 in `JNINativeInterface` has exact signature `GetArrayLengthFn`.
    let f: GetArrayLengthFn = unsafe { std::mem::transmute(raw) };
    // SAFETY: `arr` is a non-null Java array reference.
    let n = unsafe { f(env, arr) };
    usize::try_from(n).ok()
}

#[allow(unsafe_code)]
pub(crate) unsafe fn read_bytes(env: *mut JNIEnv, arr: JByteArray) -> Option<Vec<u8>> {
    // SAFETY: forwarded JNI `env` and array reference.
    let len = unsafe { array_len(env, arr) }?;
    let mut out = vec![0u8; len];
    if len > 0 {
        // SAFETY: `env` is valid for this JNI call.
        let raw = unsafe { vtable_ptr(env, SLOT_GET_BYTE_ARRAY_REGION) };
        // SAFETY: slot 200 in `JNINativeInterface` has exact signature `GetByteArrayRegionFn`.
        let f: GetByteArrayRegionFn = unsafe { std::mem::transmute(raw) };
        // SAFETY: `out` holds `len` writable bytes matching the Java array length.
        unsafe { f(env, arr, 0, len as JSize, out.as_mut_ptr().cast()) };
        // SAFETY: `env` is valid for this JNI call.
        if unsafe { has_exception(env) } {
            return None;
        }
    }
    Some(out)
}

#[allow(unsafe_code)]
pub(crate) unsafe fn read_ints(env: *mut JNIEnv, arr: JIntArray) -> Option<Vec<JInt>> {
    // SAFETY: forwarded JNI `env` and array reference.
    let len = unsafe { array_len(env, arr) }?;
    let mut out = vec![0 as JInt; len];
    if len > 0 {
        // SAFETY: `env` is valid for this JNI call.
        let raw = unsafe { vtable_ptr(env, SLOT_GET_INT_ARRAY_REGION) };
        // SAFETY: slot 203 in `JNINativeInterface` has exact signature `GetIntArrayRegionFn`.
        let f: GetIntArrayRegionFn = unsafe { std::mem::transmute(raw) };
        // SAFETY: `out` holds `len` writable ints matching the Java array length.
        unsafe { f(env, arr, 0, len as JSize, out.as_mut_ptr()) };
        // SAFETY: `env` is valid for this JNI call.
        if unsafe { has_exception(env) } {
            return None;
        }
    }
    Some(out)
}

#[allow(unsafe_code)]
pub(crate) unsafe fn read_byte_arrays(env: *mut JNIEnv, arr: JObjectArray) -> Option<Vec<Vec<u8>>> {
    // SAFETY: forwarded JNI `env` and array reference.
    let len = unsafe { array_len(env, arr) }?;
    // SAFETY: `env` is valid for this JNI call.
    let get_raw = unsafe { vtable_ptr(env, SLOT_GET_OBJECT_ARRAY_ELEMENT) };
    // SAFETY: slot 173 in `JNINativeInterface` has exact signature `GetObjectArrayElementFn`.
    let get: GetObjectArrayElementFn = unsafe { std::mem::transmute(get_raw) };
    // SAFETY: `env` is valid for this JNI call.
    let del_raw = unsafe { vtable_ptr(env, SLOT_DELETE_LOCAL_REF) };
    // SAFETY: slot 23 in `JNINativeInterface` has exact signature `DeleteLocalRefFn`.
    let delete: DeleteLocalRefFn = unsafe { std::mem::transmute(del_raw) };
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        // SAFETY: `i < len <= JSize::MAX`.
        let elem = unsafe { get(env, arr, i as JSize) };
        // SAFETY: `env` is valid for this JNI call.
        if unsafe { has_exception(env) } {
            if !elem.is_null() {
                // SAFETY: `elem` is a local reference of this JNI frame, deleted once.
                unsafe { delete(env, elem) };
            }
            return None;
        }
        // SAFETY: `elem` is NULL or a `byte[]` local reference of this frame.
        let bytes = unsafe { read_bytes(env, elem) };
        if !elem.is_null() {
            // SAFETY: `elem` is a local reference of this JNI frame, deleted once.
            unsafe { delete(env, elem) };
        }
        out.push(bytes?);
    }
    Some(out)
}

#[allow(unsafe_code)]
pub(crate) unsafe fn new_byte_array(env: *mut JNIEnv, bytes: &[u8]) -> JByteArray {
    let Ok(len) = JSize::try_from(bytes.len()) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "MDL1 output exceeds jsize::MAX") };
        return ptr::null_mut();
    };
    // SAFETY: `env` is valid for this JNI call.
    let new_raw = unsafe { vtable_ptr(env, SLOT_NEW_BYTE_ARRAY) };
    // SAFETY: slot 176 in `JNINativeInterface` has exact signature `NewByteArrayFn`.
    let new_arr: NewByteArrayFn = unsafe { std::mem::transmute(new_raw) };
    // SAFETY: `len >= 0`.
    let out = unsafe { new_arr(env, len) };
    if out.is_null() {
        return ptr::null_mut();
    }
    if len > 0 {
        // SAFETY: `env` is valid for this JNI call.
        let set_raw = unsafe { vtable_ptr(env, SLOT_SET_BYTE_ARRAY_REGION) };
        // SAFETY: slot 208 in `JNINativeInterface` has exact signature `SetByteArrayRegionFn`.
        let set_region: SetByteArrayRegionFn = unsafe { std::mem::transmute(set_raw) };
        // SAFETY: `out` has length `len` and `bytes` has `len` readable bytes.
        unsafe { set_region(env, out, 0, len, bytes.as_ptr().cast()) };
    }
    out
}

#[allow(unsafe_code)]
pub(crate) unsafe fn write_ints(env: *mut JNIEnv, arr: JIntArray, vals: &[JInt]) -> bool {
    // SAFETY: forwarded JNI `env` and array reference.
    let Some(len) = (unsafe { array_len(env, arr) }) else { return false; };
    if len < vals.len() {
        return false;
    }
    if !vals.is_empty() {
        // SAFETY: `env` is valid for this JNI call.
        let raw = unsafe { vtable_ptr(env, SLOT_SET_INT_ARRAY_REGION) };
        // SAFETY: slot 211 in `JNINativeInterface` has exact signature `SetIntArrayRegionFn`.
        let f: SetIntArrayRegionFn = unsafe { std::mem::transmute(raw) };
        // SAFETY: `arr` has length `>= vals.len()`.
        unsafe { f(env, arr, 0, vals.len() as JSize, vals.as_ptr()) };
        // SAFETY: `env` is valid for this JNI call.
        if unsafe { has_exception(env) } {
            return false;
        }
    }
    true
}

#[allow(unsafe_code)]
unsafe fn write_floats(env: *mut JNIEnv, arr: JFloatArray, vals: &[JFloat]) -> bool {
    // SAFETY: forwarded JNI `env` and array reference.
    let Some(len) = (unsafe { array_len(env, arr) }) else { return false; };
    if len < vals.len() {
        return false;
    }
    if !vals.is_empty() {
        // SAFETY: `env` is valid for this JNI call.
        let raw = unsafe { vtable_ptr(env, SLOT_SET_FLOAT_ARRAY_REGION) };
        // SAFETY: slot 213 in `JNINativeInterface` has exact signature `SetFloatArrayRegionFn`.
        let f: SetFloatArrayRegionFn = unsafe { std::mem::transmute(raw) };
        // SAFETY: `arr` has length `>= vals.len()`.
        unsafe { f(env, arr, 0, vals.len() as JSize, vals.as_ptr()) };
        // SAFETY: `env` is valid for this JNI call.
        if unsafe { has_exception(env) } {
            return false;
        }
    }
    true
}

fn validate_code(e: ValidateError) -> i32 {
    match e {
        ValidateError::BadHeader => -10,
        ValidateError::BadMagic => -11,
        ValidateError::UnsupportedVersion(_) => -12,
        ValidateError::LengthMismatch => -13,
        ValidateError::ExceedsHostLimit => -14,
        ValidateError::BadOpAlignment { .. } => -15,
        ValidateError::BadFlags { .. } => -16,
        ValidateError::BadPayloadSize { .. } => -17,
        ValidateError::InvalidUtf8 { .. } => -18,
        ValidateError::StackOverflow => -19,
        ValidateError::StackUnderflow => -20,
        ValidateError::UnbalancedStack => -21,
        ValidateError::ClipDepthOverflow => -22,
        ValidateError::ScopedOpOutsidePush { .. } => -23,
        ValidateError::DuplicateA11y => -24,
        ValidateError::OpCountMismatch { .. } => -25,
        ValidateError::UnknownOpcode { .. } => -26,
    }
}

fn build_code(e: &BuildError) -> i32 {
    match e {
        BuildError::UnknownBuiltin(_) => -3,
        BuildError::BadPaletteIndex(_) => -1,
        BuildError::Script(_) => -2,
        BuildError::ThemeJsonNotObject => -5,
        BuildError::ThemeLine { .. } => -8,
    }
}

fn rd_u16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn rd_u32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn rd_f32(b: &[u8], at: usize) -> f32 {
    f32::from_bits(rd_u32(b, at))
}

fn decode_frame_le(b: &[u8]) -> Result<FrameState, &'static str> {
    if b.len() != FRAME_WIRE_BYTES {
        return Err("MKDFrameState wire buffer must be 204 bytes");
    }
    let mut touches = [TouchSlot::default(); MAX_TOUCHES];
    for (i, slot) in touches.iter_mut().enumerate() {
        let p = 28 + i * 12;
        *slot = TouchSlot {
            key_index: rd_u16(b, p),
            active: rd_u16(b, p + 2) != 0,
            down_ms: rd_f32(b, p + 4),
            up_ms: rd_f32(b, p + 8),
        };
    }
    let mut recent_hits = [HitEvent::default(); MAX_RECENT_HITS];
    for (i, hit) in recent_hits.iter_mut().enumerate() {
        let p = 76 + i * 16;
        *hit = HitEvent {
            norm_x: rd_f32(b, p),
            norm_y: rd_f32(b, p + 4),
            age_ms: rd_f32(b, p + 8),
            key_index: rd_u16(b, p + 12),
        };
    }
    Ok(FrameState {
        clock_ms: rd_f32(b, 0),
        energy: rd_f32(b, 4),
        wpm: rd_f32(b, 8),
        combo: rd_u32(b, 12),
        tap_count: rd_u32(b, 16),
        return_age_ms: rd_f32(b, 20),
        space_age_ms: rd_f32(b, 24),
        touches,
        recent_hits,
    })
}

fn read_utf8_step<'a>(b: &'a [u8], at: &mut usize, len: usize) -> Result<&'a str, &'static str> {
    let end = at.checked_add(len).ok_or("layout wire length overflow")?;
    let slice = b.get(*at..end).ok_or("truncated layout wire buffer")?;
    *at = end;
    std::str::from_utf8(slice).map_err(|_| "invalid UTF-8 in layout wire buffer")
}

/// Decodes the flat little-endian `MKDLayoutState` wire buffer:
/// - `0..52` header part one: `7 * f32` (`view_w, view_h, scale, bar_x, bar_y, bar_w, bar_h`),
///   `u16 grid_rows, grid_cols`, `8 * u8` (`dark, high_contrast, reduce_motion, opaque,
///   palette_index, glass_shape_override, effects_tier, glyph_scene`),
///   `4 * u16` (`popup_key`, `key_count`, `candidate_count`, reserved `0`), `f32 clock_ms`.
/// - `52..64`: `u8 chevron_enabled`, `u8 glyph_horizon` (points; 0 = Core's own), `u8` flags (bit0: turns follow;
///   bit2: revision 3, required; bit1, revision 2, refused), `u8` candidate text size in points for the cells that are not status text (0 = Core's
///   own), `i64 glyph_distance`.
/// - `64..72`: `2 * f32` (`chevron_x, chevron_y`): the centre of the host's expand key (its hit target), where the bar's
///   chevron is drawn; both finite.
/// - `72..76`: `u8 pinyin_breathes` (1: the host's own keys breathe the Zhuyin keys' Pinyin readings, as iOS does; 0:
///   they stay still, as Android's `KeysView` draws them, and Core draws them still with no ambient animation),
///   `3 * u8` reserved 0.
/// - `key_count` keys: `5 * f32` (`x, y, w, h, corner_radius`), `u16 row, col`,
///   `4 * u8` (`role, icon_id, flags, label_pt`), `4 * u16` (`id_len, label_len, hint_len, pinyin_hint_len`),
///   followed by `id`, `label`, `hint`, `pinyin_hint` UTF-8 bytes (`hint`: the swipe-tone mark or nine-key digits;
///   `pinyin_hint`: the reading under a Zhuyin letter, drawn at the cap's foot).
/// - `candidate_count` candidates: `4 * f32` (`x, y, w, h`), `u8 selected`, `u8` 0 a word, 1 status text or above a
///   word's own text size in points (instead of byte 55's),
///   `u16 text_len`, followed by `text` UTF-8 bytes.
/// - When header byte 54 bit0 is set (a solved page, A1b): `key_count` turns of 8 B (`f32 angle` radians clockwise,
///   `u16 z`, `u8 flags` bit0 legend follows, `u8 0`), then `candidate_count` `f32` candidate angles.
fn decode_layout_le(b: &[u8]) -> Result<LayoutState, &'static str> {
    if b.len() < LAYOUT_HEADER_BYTES {
        return Err("layout wire buffer shorter than the 76-byte header");
    }
    if b[54] & LAYOUT_REVISION_3 == 0 {
        return Err("layout offset 54 bit2 (revision 3: whether the Pinyin readings breathe at 72) must be set");
    }
    if b[72] > 1 || b[73..76] != [0, 0, 0] {
        return Err("layout offset 72 (the Pinyin readings breathe) must be 0 or 1 and 73..76 reserved 0");
    }
    let chevron_at = (rd_f32(b, 64), rd_f32(b, 68));
    if !chevron_at.0.is_finite() || !chevron_at.1.is_finite() {
        return Err("layout chevron centre (64..72) must be finite");
    }
    let popup_raw = rd_u16(b, 40);
    let key_count = usize::from(rd_u16(b, 42));
    let cand_count = usize::from(rd_u16(b, 44));
    // Formerly the preedit length: a packer that still sends a reading must fail, not shift every later field.
    if rd_u16(b, 46) != 0 {
        return Err("layout offset 46 is reserved and must be 0 (the preedit field was removed)");
    }
    let clock_ms = rd_f32(b, 48);
    if !clock_ms.is_finite() || clock_ms < 0.0 {
        return Err("layout clock_ms must be finite and >= 0");
    }

    let mut at = LAYOUT_HEADER_BYTES;

    let mut keys = Vec::with_capacity(key_count);
    for _ in 0..key_count {
        let hdr = b.get(at..at + 36).ok_or("truncated key header in layout wire buffer")?;
        at += 36;
        let id_len = usize::from(rd_u16(hdr, 28));
        let label_len = usize::from(rd_u16(hdr, 30));
        let hint_len = usize::from(rd_u16(hdr, 32));
        let pinyin_hint_len = usize::from(rd_u16(hdr, 34));
        let id = read_utf8_step(b, &mut at, id_len)?.to_owned();
        let label = read_utf8_step(b, &mut at, label_len)?.to_owned();
        let hint = read_utf8_step(b, &mut at, hint_len)?.to_owned();
        let pinyin_hint = read_utf8_step(b, &mut at, pinyin_hint_len)?.to_owned();
        let flags = hdr[26];
        keys.push(KeyMetric {
            id,
            label,
            hint,
            pinyin_hint,
            x: rd_f32(hdr, 0),
            y: rd_f32(hdr, 4),
            w: rd_f32(hdr, 8),
            h: rd_f32(hdr, 12),
            corner_radius: rd_f32(hdr, 16),
            row: rd_u16(hdr, 20),
            col: rd_u16(hdr, 22),
            role: KeyRole::from_u8(hdr[24]),
            icon_id: hdr[25],
            has_menu_dot: flags & 1 != 0,
            dimmed: flags & 2 != 0,
            label_pt: f32::from(hdr[27]),
        });
    }

    let mut candidates = Vec::with_capacity(cand_count);
    let mut candidate_label_pt = Vec::with_capacity(cand_count);
    for _ in 0..cand_count {
        let hdr = b.get(at..at + 20).ok_or("truncated candidate header in layout wire buffer")?;
        at += 20;
        let text_len = usize::from(rd_u16(hdr, 18));
        let text = read_utf8_step(b, &mut at, text_len)?.to_owned();
        candidate_label_pt.push(f32::from(match hdr[17] {
            0 => b[55],
            1 => 0,
            pt => pt,
        }));
        candidates.push(CandidateItem {
            text,
            x: rd_f32(hdr, 0),
            y: rd_f32(hdr, 4),
            w: rd_f32(hdr, 8),
            h: rd_f32(hdr, 12),
            selected: hdr[16] != 0,
            secondary: hdr[17] == 1,
        });
    }

    if b[54] & !(1 | LAYOUT_REVISION_3) != 0 {
        return Err("layout offset 54: only bit0 (turns follow) and bit2 (revision 3) may be set");
    }
    let mut key_turns = Vec::new();
    let mut candidate_angle = Vec::new();
    if b[54] & 1 != 0 {
        for _ in 0..key_count {
            let t = b.get(at..at + 8).ok_or("truncated key turn in layout wire buffer")?;
            at += 8;
            let angle = rd_f32(t, 0);
            if !angle.is_finite() || t[6] & !1 != 0 || t[7] != 0 {
                return Err("key turn: angle must be finite, flags bit0 only, reserved 0");
            }
            key_turns.push(KeyTurn { angle, z: rd_u16(t, 4), legend_follow: t[6] & 1 != 0 });
        }
        for _ in 0..cand_count {
            let a = rd_f32(b.get(at..at + 4).ok_or("truncated candidate angle in layout wire buffer")?, 0);
            at += 4;
            if !a.is_finite() {
                return Err("candidate angle must be finite");
            }
            candidate_angle.push(a);
        }
    }
    if at != b.len() {
        return Err("trailing bytes after layout wire buffer");
    }
    // Status text keeps the size its cell's height gives (Core's own).

    let (hour, date) = crate::kdl::moment();
    Ok(LayoutState {
        view_w: rd_f32(b, 0),
        view_h: rd_f32(b, 4),
        scale: rd_f32(b, 8),
        bar_x: rd_f32(b, 12),
        bar_y: rd_f32(b, 16),
        bar_w: rd_f32(b, 20),
        bar_h: rd_f32(b, 24),
        grid_rows: rd_u16(b, 28),
        grid_cols: rd_u16(b, 30),
        dark: b[32] != 0,
        high_contrast: b[33] != 0,
        reduce_motion: b[34] != 0,
        opaque: b[35] != 0,
        palette_index: b[36],
        glass_shape_override: b[37],
        effects_tier: b[38],
        glyph_scene: b[39],
        keys,
        candidates,
        popup_key: (usize::from(popup_raw) < key_count).then_some(popup_raw),
        clock_ms,
        chevron_enabled: b[52] != 0,
        chevron_at: Some(chevron_at),
        glyph_distance: i64::from_le_bytes(b[56..64].try_into().expect("8-byte slice of the checked header")),
        glyph_horizon: f32::from(b[53]),
        // The v1 snapshot has no such byte; `MKDBuildInput.flags` bit4 sets it once `mkd_build_thm` builds a layout.
        sensitive: false,
        hour,
        date,
        cats: [None; 2],
        // Android lays its keyboard on its own window: no platter shows above it.
        platter_fade: 0.0,
        images: meowpuut_script::host::ImageSlotTable::empty(),
        geometry: None,
        candidate_label_pt,
        candidate_angle,
        key_turns,
        pinyin_breathes: b[72] != 0,
    })
}

#[allow(unsafe_code)]
unsafe fn build_jni_common(
    env: *mut JNIEnv,
    fn_name: &str,
    layout_arr: JByteArray,
    build: impl FnOnce(&LayoutState) -> Result<Vec<u8>, BuildError>,
) -> JByteArray {
    // SAFETY: forwarded JNI `env` and `layout_arr`.
    let Some(layout_bytes) = (unsafe { read_bytes(env, layout_arr) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, &format!("{fn_name}: null layout array (code=-1)")) };
        return ptr::null_mut();
    };
    let layout = match decode_layout_le(&layout_bytes) {
        Ok(l) => l,
        Err(reason) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, &format!("{fn_name}: invalid layout (code=-1): {reason}")) };
            return ptr::null_mut();
        }
    };
    match build(&layout) {
        // SAFETY: forwarded JNI `env`.
        Ok(mdl) => unsafe { new_byte_array(env, &mdl) },
        Err(err) => {
            let code = build_code(&err);
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, &format!("{fn_name} failed (code={code}): {err}")) };
            ptr::null_mut()
        }
    }
}

/// `NativeEngine.mkdValidate(mdl: ByteArray): Int`
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdValidate(
    env: *mut JNIEnv,
    _cls: JClass,
    mdl: JByteArray,
) -> JInt {
    // SAFETY: forwarded JNI `env` and `mdl`.
    let Some(bytes) = (unsafe { read_bytes(env, mdl) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdValidate: null mdl array (code=-1)") };
        return -1;
    };
    let cfg = BudgetCfg::KEYBOARD_THEME;
    match validate(&bytes, cfg.max_bytes, cfg.max_ops) {
        Ok(_) => 0,
        Err(e) => validate_code(e),
    }
}

/// `NativeEngine.mkdBuildFromMeow(meowSrc: ByteArray, paramsJson: ByteArray?, layout: ByteArray): ByteArray`
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdBuildFromMeow(
    env: *mut JNIEnv,
    _cls: JClass,
    meow_src: JByteArray,
    params_json: JByteArray,
    layout: JByteArray,
) -> JByteArray {
    match catch_unwind(|| {
        // SAFETY: forwarded JNI `env` and `meow_src`.
        let Some(src_bytes) = (unsafe { read_bytes(env, meow_src) }) else {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, "mkdBuildFromMeow: null meowSrc array (code=-1)") };
            return ptr::null_mut();
        };
        let Ok(src) = std::str::from_utf8(&src_bytes) else {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, "mkdBuildFromMeow: meowSrc is not valid UTF-8 (code=-1)") };
            return ptr::null_mut();
        };
        let params_bytes = if params_json.is_null() {
            Vec::new()
        } else {
            // SAFETY: forwarded JNI `env` and non-null `params_json`.
            let Some(b) = (unsafe { read_bytes(env, params_json) }) else {
                return ptr::null_mut();
            };
            b
        };
        let Some(params) = params_from_json(&params_bytes) else {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, "mkdBuildFromMeow: invalid paramsJson object (code=-1)") };
            return ptr::null_mut();
        };
        // SAFETY: forwarded JNI `env` and `layout`.
        unsafe {
            build_jni_common(env, "mkdBuildFromMeow", layout, |l| {
                let theme = match builtin_meow_source(src) {
                    Some(_) if params.values.is_empty() => ThemeSource::Builtin(src),
                    Some(builtin_src) => ThemeSource::Meow { source: builtin_src, params: &params },
                    None => ThemeSource::Meow { source: src, params: &params },
                };
                build_keyboard(theme, l)
            })
        }
    }) {
        Ok(arr) => arr,
        Err(_) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_internal(env, "mkdBuildFromMeow") };
            ptr::null_mut()
        }
    }
}

// --- Local images (G-09, `LANGUAGE.md` §9.5) --------------------------------

/// `NativeEngine.mkdImageRefs(meowSrc: ByteArray): ByteArray` — the theme's
/// `MPLVmImageRef[]` as 36-byte records in slot order; throws (code=-2) when the
/// source does not check.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdImageRefs(
    env: *mut JNIEnv,
    _cls: JClass,
    meow_src: JByteArray,
) -> JByteArray {
    match catch_unwind(|| {
        // SAFETY: forwarded JNI `env` and `meow_src`.
        let src = unsafe { read_bytes(env, meow_src) }.and_then(|b| String::from_utf8(b).ok());
        let Some(src) = src else {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, "mkdImageRefs: null or non-UTF-8 meowSrc (code=-1)") };
            return ptr::null_mut();
        };
        match crate::kdl::theme_image_ids(&src) {
            // SAFETY: forwarded JNI `env`.
            Ok(ids) => unsafe { new_byte_array(env, &crate::image_abi::refs_le(&ids)) },
            Err(code) => {
                // SAFETY: forwarded JNI `env`.
                unsafe { throw_arg(env, &format!("mkdImageRefs: source does not check (code={code})")) };
                ptr::null_mut()
            }
        }
    }) {
        Ok(arr) => arr,
        Err(_) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_internal(env, "mkdImageRefs") };
            ptr::null_mut()
        }
    }
}

/// `NativeEngine.mkdBuildFromMeowImages(meowSrc: ByteArray, paramsJson: ByteArray?, images: ByteArray, layout: ByteArray): ByteArray`
///
/// `images` is `MPLVmImage[]` as `u16 w, u16 h` little-endian per slot (`{0, 0}` =
/// missing); throws with code -1 (bad slots) or -9 (over the `image_bytes` budget).
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdBuildFromMeowImages(
    env: *mut JNIEnv,
    _cls: JClass,
    meow_src: JByteArray,
    params_json: JByteArray,
    images: JByteArray,
    layout: JByteArray,
) -> JByteArray {
    match catch_unwind(|| {
        // SAFETY: forwarded JNI `env` and `meow_src`.
        let src = unsafe { read_bytes(env, meow_src) }.and_then(|b| String::from_utf8(b).ok());
        let Some(src) = src else {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, "mkdBuildFromMeowImages: null or non-UTF-8 meowSrc (code=-1)") };
            return ptr::null_mut();
        };
        let params = if params_json.is_null() {
            Some(Vec::new())
        } else {
            // SAFETY: forwarded JNI `env` and non-null `params_json`.
            unsafe { read_bytes(env, params_json) }
        };
        let Some(params) = params.as_deref().and_then(params_from_json) else {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, "mkdBuildFromMeowImages: invalid paramsJson object (code=-1)") };
            return ptr::null_mut();
        };
        // SAFETY: forwarded JNI `env` and `images`.
        let slots = unsafe { read_bytes(env, images) }.and_then(|b| crate::image_abi::dims_le(&b));
        let Some(slots) = slots else {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, "mkdBuildFromMeowImages: images is not u16 w/h pairs (code=-1)") };
            return ptr::null_mut();
        };
        let table = match crate::kdl::bind_theme_images(&src, &slots) {
            Ok(t) => t,
            Err(code) => {
                // SAFETY: forwarded JNI `env`.
                unsafe { throw_arg(env, &format!("mkdBuildFromMeowImages: image slots refused (code={code})")) };
                return ptr::null_mut();
            }
        };
        // SAFETY: forwarded JNI `env` and `layout`.
        unsafe {
            build_jni_common(env, "mkdBuildFromMeowImages", layout, |l| {
                build_keyboard(crate::kdl::meow_theme(&src, &params), &LayoutState { images: table, ..l.clone() })
            })
        }
    }) {
        Ok(arr) => arr,
        Err(_) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_internal(env, "mkdBuildFromMeowImages") };
            ptr::null_mut()
        }
    }
}

/// `NativeEngine.mkdBuildBuiltin(skinId: ByteArray, layout: ByteArray): ByteArray`
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdBuildBuiltin(
    env: *mut JNIEnv,
    _cls: JClass,
    skin_id: JByteArray,
    layout: JByteArray,
) -> JByteArray {
    match catch_unwind(|| {
        // SAFETY: forwarded JNI `env` and `skin_id`.
        let Some(id_bytes) = (unsafe { read_bytes(env, skin_id) }) else {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, "mkdBuildBuiltin: null skinId array (code=-1)") };
            return ptr::null_mut();
        };
        let Ok(id) = std::str::from_utf8(&id_bytes) else {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, "mkdBuildBuiltin: skinId is not valid UTF-8 (code=-1)") };
            return ptr::null_mut();
        };
        // SAFETY: forwarded JNI `env` and `layout`.
        unsafe { build_jni_common(env, "mkdBuildBuiltin", layout, |l| build_keyboard(ThemeSource::Builtin(id), l)) }
    }) {
        Ok(arr) => arr,
        Err(_) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_internal(env, "mkdBuildBuiltin") };
            ptr::null_mut()
        }
    }
}

/// `NativeEngine.mkdBuildFromThemeJson(themeJson: ByteArray, layout: ByteArray): ByteArray`
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdBuildFromThemeJson(
    env: *mut JNIEnv,
    _cls: JClass,
    theme_json: JByteArray,
    layout: JByteArray,
) -> JByteArray {
    match catch_unwind(|| {
        // SAFETY: forwarded JNI `env` and `theme_json`.
        let Some(json_bytes) = (unsafe { read_bytes(env, theme_json) }) else {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, "mkdBuildFromThemeJson: null themeJson array (code=-1)") };
            return ptr::null_mut();
        };
        // SAFETY: forwarded JNI `env` and `layout`.
        unsafe { build_jni_common(env, "mkdBuildFromThemeJson", layout, |l| build_keyboard_from_theme_json(&json_bytes, l)) }
    }) {
        Ok(arr) => arr,
        Err(_) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_internal(env, "mkdBuildFromThemeJson") };
            ptr::null_mut()
        }
    }
}

#[allow(unsafe_code)]
unsafe fn eval_anim_common(
    env: *mut JNIEnv,
    fn_name: &str,
    payload_arr: JByteArray,
    frame_arr: JByteArray,
    out_xform: JFloatArray,
    eval: impl FnOnce(&[u8], &FrameState) -> Option<EvalTransform>,
) -> JInt {
    // SAFETY: forwarded JNI `env` and `payload_arr`.
    let Some(payload) = (unsafe { read_bytes(env, payload_arr) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, &format!("{fn_name}: null payload array (code=-1)")) };
        return 0;
    };
    // SAFETY: forwarded JNI `env` and `frame_arr`.
    let Some(frame_bytes) = (unsafe { read_bytes(env, frame_arr) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, &format!("{fn_name}: null frame array (code=-1)")) };
        return 0;
    };
    let frame = match decode_frame_le(&frame_bytes) {
        Ok(f) => f,
        Err(reason) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, &format!("{fn_name}: {reason} (code=-1)")) };
            return 0;
        }
    };
    let Some(ev) = eval(&payload, &frame) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, &format!("{fn_name}: invalid payload length {} (code=-1)", payload.len())) };
        return 0;
    };
    let floats = [ev.dx, ev.dy, ev.scale_x, ev.scale_y, ev.rotation_rad, ev.alpha_mul, ev.press_t];
    // SAFETY: forwarded JNI `env` and `out_xform`.
    if !(unsafe { write_floats(env, out_xform, &floats) }) {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, &format!("{fn_name}: outXform must hold >= 7 floats (code=-1)")) };
        return 0;
    }
    ev.fill_color as JInt
}

/// `NativeEngine.mkdEvalAnimKey(payload: ByteArray, opFlags: Int, frame: ByteArray, outXform: FloatArray): Int`
///
/// Writes `[dx, dy, scaleX, scaleY, rotationRad, alphaMul, pressT]` to `outXform` (`len >= 7`)
/// and returns `fillColor` (`0xRRGGBBAA`, `0` = unchanged).
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdEvalAnimKey(
    env: *mut JNIEnv,
    _cls: JClass,
    payload: JByteArray,
    op_flags: JInt,
    frame: JByteArray,
    out_xform: JFloatArray,
) -> JInt {
    let Ok(flags) = u8::try_from(op_flags) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdEvalAnimKey: opFlags out of u8 range (code=-1)") };
        return 0;
    };
    // SAFETY: forwarded JNI `env` and array references.
    unsafe { eval_anim_common(env, "mkdEvalAnimKey", payload, frame, out_xform, |p, f| eval_anim_key(p, flags, f)) }
}

/// `NativeEngine.mkdEvalAnimAmbient(payload: ByteArray, frame: ByteArray, outXform: FloatArray): Int`
///
/// Writes `[dx, dy, scaleX, scaleY, rotationRad, alphaMul, pressT]` to `outXform` (`len >= 7`)
/// and returns `fillColor` (`0`).
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdEvalAnimAmbient(
    env: *mut JNIEnv,
    _cls: JClass,
    payload: JByteArray,
    frame: JByteArray,
    out_xform: JFloatArray,
) -> JInt {
    // SAFETY: forwarded JNI `env` and array references.
    unsafe { eval_anim_common(env, "mkdEvalAnimAmbient", payload, frame, out_xform, eval_anim_ambient) }
}

/// `NativeEngine.mkdComputeDamage(prevMdl: ByteArray, prevFrame: ByteArray, currMdl: ByteArray, currFrame: ByteArray, outRects: FloatArray): Int`
///
/// Writes `4 * count` floats `[x, y, w, h, ...]` into `outRects` (`len >= 4`) and returns `count` (`0..=8`).
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdComputeDamage(
    env: *mut JNIEnv,
    _cls: JClass,
    prev_mdl: JByteArray,
    prev_frame: JByteArray,
    curr_mdl: JByteArray,
    curr_frame: JByteArray,
    out_rects: JFloatArray,
) -> JInt {
    // SAFETY: forwarded JNI `env` and `prev_mdl`.
    let Some(prev) = (unsafe { read_bytes(env, prev_mdl) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdComputeDamage: null prevMdl array (code=-1)") };
        return -1;
    };
    // SAFETY: forwarded JNI `env` and `curr_mdl`.
    let Some(curr) = (unsafe { read_bytes(env, curr_mdl) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdComputeDamage: null currMdl array (code=-1)") };
        return -1;
    };
    // SAFETY: forwarded JNI `env` and `prev_frame`.
    let Some(pf_bytes) = (unsafe { read_bytes(env, prev_frame) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdComputeDamage: null prevFrame array (code=-1)") };
        return -1;
    };
    // SAFETY: forwarded JNI `env` and `curr_frame`.
    let Some(cf_bytes) = (unsafe { read_bytes(env, curr_frame) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdComputeDamage: null currFrame array (code=-1)") };
        return -1;
    };
    // SAFETY: forwarded JNI `env` and `out_rects`.
    let Some(out_len) = (unsafe { array_len(env, out_rects) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdComputeDamage: null outRects array (code=-1)") };
        return -1;
    };
    if out_len < 4 {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdComputeDamage: outRects must hold >= 4 floats (code=-1)") };
        return -1;
    }
    let pf = match decode_frame_le(&pf_bytes) {
        Ok(f) => f,
        Err(reason) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, &format!("mkdComputeDamage: prevFrame: {reason} (code=-1)")) };
            return -1;
        }
    };
    let cf = match decode_frame_le(&cf_bytes) {
        Ok(f) => f,
        Err(reason) => {
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, &format!("mkdComputeDamage: currFrame: {reason} (code=-1)")) };
            return -1;
        }
    };
    let cap = (out_len / 4).min(MAX_DAMAGE_RECTS);
    match compute_damage(&prev, &pf, &curr, &cf, cap) {
        Ok(rects) => {
            let mut flat = Vec::with_capacity(rects.len() * 4);
            for r in &rects {
                flat.extend_from_slice(&[r.x, r.y, r.w, r.h]);
            }
            // SAFETY: forwarded JNI `env` and `out_rects`.
            if !(unsafe { write_floats(env, out_rects, &flat) }) {
                return -1;
            }
            rects.len() as JInt
        }
        Err(e) => {
            let code = validate_code(e);
            // SAFETY: forwarded JNI `env`.
            unsafe { throw_arg(env, &format!("mkdComputeDamage: invalid MDL1 (code={code}): {e:?}")) };
            code
        }
    }
}

/// `NativeEngine.mkdPixelAtlasR8(): ByteArray`
///
/// Returns the 65,536-byte `256x256` R8 pixel-font atlas (`MPGT` Cubic 11 + Fusion Pixel 12).
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdPixelAtlasR8(
    env: *mut JNIEnv,
    _cls: JClass,
) -> JByteArray {
    // SAFETY: forwarded JNI `env`.
    unsafe { new_byte_array(env, pixel_atlas_r8()) }
}

/// `NativeEngine.mkdGlyphEvent(kind: Int, x: Float, y: Float, flags: Int, utf8: ByteArray?, graphemes: Int): Int`
///
/// `mkd_glyph_event` (a null `utf8` is no text); throws `IllegalArgumentException` for a kind or flags outside the
/// wire or invalid UTF-8.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdGlyphEvent(
    env: *mut JNIEnv,
    _cls: JClass,
    kind: JInt,
    x: JFloat,
    y: JFloat,
    flags: JInt,
    utf8: JByteArray,
    graphemes: JInt,
) -> JInt {
    // A null array is no text (a copy that failed leaves its Java exception pending for the caller).
    // SAFETY: forwarded JNI `env` and array reference.
    let bytes = unsafe { read_bytes(env, utf8) }.unwrap_or_default();
    let (Ok(kind), Ok(flags), Ok(graphemes)) = (u8::try_from(kind), u8::try_from(flags), u32::try_from(graphemes)) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdGlyphEvent: kind, flags or graphemes out of range (code=-1)") };
        return -1;
    };
    // SAFETY: `bytes` is a live slice for this call.
    let rc = unsafe { crate::kdl::mkd_glyph_event(kind, x, y, flags, bytes.as_ptr(), bytes.len(), graphemes) };
    if rc != 0 {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, &format!("mkdGlyphEvent: kind or flags outside the wire, or invalid UTF-8 (code={rc})")) };
    }
    rc
}

/// `NativeEngine.mkdGlyphShow()` — `mkd_glyph_show`.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdGlyphShow(_env: *mut JNIEnv, _cls: JClass) {
    crate::kdl::mkd_glyph_show();
}

/// `NativeEngine.mkdGlyphHide()` — `mkd_glyph_hide`.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdGlyphHide(_env: *mut JNIEnv, _cls: JClass) {
    crate::kdl::mkd_glyph_hide();
}

/// `NativeEngine.mkdGlyphRelease()` — `mkd_glyph_release`.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdGlyphRelease(_env: *mut JNIEnv, _cls: JClass) {
    crate::kdl::mkd_glyph_release();
}

/// `NativeEngine.mkdReleaseBakes()` — `mkd_release_bakes`.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdReleaseBakes(_env: *mut JNIEnv, _cls: JClass) {
    crate::kdl::mkd_release_bakes();
}

/// `NativeEngine.mkdBuiltClockHz(): Int` — `mkd_built_clock_hz` for the last build on the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdBuiltClockHz(_env: *mut JNIEnv, _cls: JClass) -> JInt {
    JInt::from(crate::kdl::mkd_built_clock_hz())
}

/// `NativeEngine.mkdBuiltCats(): FloatArray` — `mkd_built_cats` for the last build on the calling thread: 20 floats,
/// 米米莫 then 莫莫, each `[seat, rot, frameX, frameY, frameW, frameH, shownX, shownY, shownW, shownH]` (seat 0 not
/// drawn, 1 perched, 2 edge, 3 the layout's own seat, 4 a free seat; rot in radians clockwise; the rects in keyboard
/// points, as `MKDBuiltCat`). `null` only when the array cannot be made.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdBuiltCats(env: *mut JNIEnv, _cls: JClass) -> JFloatArray {
    let mut vals = [0.0f32; 20];
    for (slot, c) in vals.chunks_exact_mut(10).zip(crate::kdl::built_cats_c()) {
        slot[0] = f32::from(c.seat);
        slot[1] = c.rot;
        slot[2..6].copy_from_slice(&c.frame);
        slot[6..10].copy_from_slice(&c.shown);
    }
    // SAFETY: `env` is valid for this JNI call.
    let new_raw = unsafe { vtable_ptr(env, SLOT_NEW_FLOAT_ARRAY) };
    // SAFETY: slot 181 in `JNINativeInterface` has exact signature `NewFloatArrayFn`.
    let new_arr: NewFloatArrayFn = unsafe { std::mem::transmute(new_raw) };
    // SAFETY: the length is 20.
    let out = unsafe { new_arr(env, 20) };
    // SAFETY: `out` (when non-null) has length 20 == `vals.len()`.
    if out.is_null() || !unsafe { write_floats(env, out, &vals) } {
        return ptr::null_mut();
    }
    out
}

/// `NativeEngine.mkdTextAdvances(utf8: ByteArray, sizePx: Float, weight: Int): FloatArray`
///
/// One advance per Unicode scalar (`mkd_text_advances`); throws `IllegalArgumentException` for
/// invalid UTF-8, a non-positive size or `weight` outside `0..=3`.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdTextAdvances(
    env: *mut JNIEnv,
    _cls: JClass,
    utf8: JByteArray,
    size_px: JFloat,
    weight: JInt,
) -> JFloatArray {
    // SAFETY: forwarded JNI `env` and array reference.
    let Some(bytes) = (unsafe { read_bytes(env, utf8) }) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdTextAdvances: null utf8 (code=-1)") };
        return ptr::null_mut();
    };
    let Ok(weight) = u8::try_from(weight) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdTextAdvances: weight outside 0..=3 (code=-1)") };
        return ptr::null_mut();
    };
    let mut n = 0usize;
    // SAFETY: `bytes` is a live slice; the NULL `out` with `cap = 0` only queries the count.
    let _ = unsafe { crate::kdl::mkd_text_advances(bytes.as_ptr(), bytes.len(), size_px, weight, ptr::null_mut(), 0, &mut n) };
    let mut adv = vec![0.0f32; n];
    // SAFETY: `adv` holds `n` writable floats.
    let rc = unsafe { crate::kdl::mkd_text_advances(bytes.as_ptr(), bytes.len(), size_px, weight, adv.as_mut_ptr(), n, &mut n) };
    if rc != 0 {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, &format!("mkdTextAdvances: invalid UTF-8, size or weight (code={rc})")) };
        return ptr::null_mut();
    }
    let Ok(len) = JSize::try_from(n) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdTextAdvances: text exceeds jsize::MAX") };
        return ptr::null_mut();
    };
    // SAFETY: `env` is valid for this JNI call.
    let new_raw = unsafe { vtable_ptr(env, SLOT_NEW_FLOAT_ARRAY) };
    // SAFETY: slot 181 in `JNINativeInterface` has exact signature `NewFloatArrayFn`.
    let new_arr: NewFloatArrayFn = unsafe { std::mem::transmute(new_raw) };
    // SAFETY: `len >= 0`.
    let out = unsafe { new_arr(env, len) };
    // SAFETY: `out` (when non-null) has length `len == adv.len()`.
    if out.is_null() || !unsafe { write_floats(env, out, &adv) } {
        return ptr::null_mut();
    }
    out
}

/// `NativeEngine.mkdGlyphEclipse(): FloatArray?` — `mkd_glyph_eclipse`: `[x, y, r, horizon]` of 字景's sun or moon in
/// the frame last built, or `null` when there is none (the bar's type is drawn as usual).
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdGlyphEclipse(env: *mut JNIEnv, _cls: JClass) -> JFloatArray {
    let Some(e) = meowpuut_kdl::builder::glyph_eclipse() else {
        return ptr::null_mut();
    };
    let vals = [e.x as f32, e.y as f32, e.r as f32, e.horizon as f32];
    // SAFETY: `env` is valid for this JNI call.
    let new_raw = unsafe { vtable_ptr(env, SLOT_NEW_FLOAT_ARRAY) };
    // SAFETY: slot 181 in `JNINativeInterface` has exact signature `NewFloatArrayFn`.
    let new_arr: NewFloatArrayFn = unsafe { std::mem::transmute(new_raw) };
    // SAFETY: the length is 4.
    let out = unsafe { new_arr(env, 4) };
    // SAFETY: `out` (when non-null) has length 4 == `vals.len()`.
    if out.is_null() || !unsafe { write_floats(env, out, &vals) } {
        return ptr::null_mut();
    }
    out
}

/// `NativeEngine.mkdLookupPixelGlyph(codepoint: Int, outGlyph: IntArray): Boolean`
///
/// Writes `[uPx, vPx, wPx, hPx, xOffset, yOffset, advancePx]` into `outGlyph` (`len >= 7`)
/// and returns `true` when packed in the pixel atlas.
///
/// # Safety
/// `env` is a valid JNI environment pointer for the calling thread.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdLookupPixelGlyph(
    env: *mut JNIEnv,
    _cls: JClass,
    codepoint: JInt,
    out_glyph: JIntArray,
) -> JBoolean {
    let Ok(cp) = u32::try_from(codepoint) else {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdLookupPixelGlyph: negative codepoint (code=-1)") };
        return 0;
    };
    let g = lookup_pixel_glyph(cp).unwrap_or_default();
    let found = g.w_px != 0 && g.u_px != u16::MAX;
    let vals = [
        JInt::from(g.u_px),
        JInt::from(g.v_px),
        JInt::from(g.w_px),
        JInt::from(g.h_px),
        JInt::from(g.x_offset),
        JInt::from(g.y_offset),
        JInt::from(g.advance_px),
    ];
    // SAFETY: forwarded JNI `env` and `out_glyph`.
    if !(unsafe { write_ints(env, out_glyph, &vals) }) {
        // SAFETY: forwarded JNI `env`.
        unsafe { throw_arg(env, "mkdLookupPixelGlyph: outGlyph must hold >= 7 ints (code=-1)") };
        return 0;
    }
    JBoolean::from(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct FakeHeap {
        bytes: Vec<Vec<u8>>,
        ints: Vec<Vec<JInt>>,
        floats: Vec<Vec<JFloat>>,
        objs: Vec<Vec<*mut c_void>>,
        thrown: Option<(String, String)>,
    }

    thread_local! {
        static HEAP: RefCell<FakeHeap> = const {
            RefCell::new(FakeHeap { bytes: Vec::new(), ints: Vec::new(), floats: Vec::new(), objs: Vec::new(), thrown: None })
        };
    }

    // Tag bits in fake array handles: 1 = byte[], 2 = int[], 3 = float[], 4 = Object[].
    fn pack_handle(tag: usize, idx: usize) -> *mut c_void {
        ptr::without_provenance_mut((tag << 28) | (idx + 1))
    }

    fn unpack_handle(h: *mut c_void) -> (usize, usize) {
        let v = h.addr();
        (v >> 28, (v & 0x0FFF_FFFF) - 1)
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn fake_find_class(_env: *mut JNIEnv, name: *const c_char) -> JClass {
        // SAFETY: test passes NUL-terminated static class descriptors.
        let s = unsafe { std::ffi::CStr::from_ptr(name) }.to_string_lossy().into_owned();
        HEAP.with(|h| h.borrow_mut().thrown = Some((s, String::new())));
        ptr::without_provenance_mut(1)
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn fake_throw_new(_env: *mut JNIEnv, _cls: JClass, msg: *const c_char) -> JInt {
        // SAFETY: `throw_java` passes a NUL-terminated `CString`.
        let m = unsafe { std::ffi::CStr::from_ptr(msg) }.to_string_lossy().into_owned();
        HEAP.with(|h| {
            let mut b = h.borrow_mut();
            let cls = b.thrown.as_ref().map_or_else(String::new, |(c, _)| c.clone());
            b.thrown = Some((cls, m));
        });
        0
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn fake_exception_check(_env: *mut JNIEnv) -> JBoolean {
        HEAP.with(|h| JBoolean::from(h.borrow().thrown.as_ref().is_some_and(|(_, m)| !m.is_empty())))
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn fake_delete_local_ref(_env: *mut JNIEnv, _obj: *mut c_void) {}

    #[allow(unsafe_code)]
    unsafe extern "system" fn fake_get_obj_elem(_env: *mut JNIEnv, arr: JObjectArray, index: JSize) -> *mut c_void {
        let (_, idx) = unpack_handle(arr);
        HEAP.with(|h| h.borrow().objs[idx][index as usize])
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn fake_get_len(_env: *mut JNIEnv, arr: *mut c_void) -> JSize {
        let (tag, idx) = unpack_handle(arr);
        HEAP.with(|h| {
            let b = h.borrow();
            match tag {
                1 => b.bytes[idx].len() as JSize,
                2 => b.ints[idx].len() as JSize,
                3 => b.floats[idx].len() as JSize,
                4 => b.objs[idx].len() as JSize,
                _ => 0,
            }
        })
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn fake_new_bytes(_env: *mut JNIEnv, len: JSize) -> JByteArray {
        HEAP.with(|h| {
            let mut b = h.borrow_mut();
            let idx = b.bytes.len();
            b.bytes.push(vec![0u8; len as usize]);
            pack_handle(1, idx)
        })
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn fake_get_bytes(_env: *mut JNIEnv, arr: JByteArray, start: JSize, len: JSize, dst: *mut i8) {
        let (_, idx) = unpack_handle(arr);
        HEAP.with(|h| {
            let b = h.borrow();
            let src = &b.bytes[idx][start as usize..(start + len) as usize];
            // SAFETY: caller allocated `len` writable bytes.
            unsafe { ptr::copy_nonoverlapping(src.as_ptr(), dst.cast(), len as usize) };
        });
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn fake_get_ints(_env: *mut JNIEnv, arr: JIntArray, start: JSize, len: JSize, dst: *mut JInt) {
        let (_, idx) = unpack_handle(arr);
        HEAP.with(|h| {
            let b = h.borrow();
            let src = &b.ints[idx][start as usize..(start + len) as usize];
            // SAFETY: caller allocated `len` writable ints.
            unsafe { ptr::copy_nonoverlapping(src.as_ptr(), dst, len as usize) };
        });
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn fake_set_bytes(_env: *mut JNIEnv, arr: JByteArray, start: JSize, len: JSize, src: *const i8) {
        let (_, idx) = unpack_handle(arr);
        // SAFETY: caller provides `len` readable bytes.
        let slice = unsafe { std::slice::from_raw_parts(src.cast::<u8>(), len as usize) };
        HEAP.with(|h| h.borrow_mut().bytes[idx][start as usize..(start + len) as usize].copy_from_slice(slice));
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn fake_set_ints(_env: *mut JNIEnv, arr: JIntArray, start: JSize, len: JSize, src: *const JInt) {
        let (_, idx) = unpack_handle(arr);
        // SAFETY: caller provides `len` readable ints.
        let slice = unsafe { std::slice::from_raw_parts(src, len as usize) };
        HEAP.with(|h| h.borrow_mut().ints[idx][start as usize..(start + len) as usize].copy_from_slice(slice));
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn fake_set_floats(_env: *mut JNIEnv, arr: JFloatArray, start: JSize, len: JSize, src: *const JFloat) {
        let (_, idx) = unpack_handle(arr);
        // SAFETY: caller provides `len` readable floats.
        let slice = unsafe { std::slice::from_raw_parts(src, len as usize) };
        HEAP.with(|h| h.borrow_mut().floats[idx][start as usize..(start + len) as usize].copy_from_slice(slice));
    }

    fn make_table() -> [*const c_void; 233] {
        let mut t = [ptr::null(); 233];
        t[SLOT_FIND_CLASS] = fake_find_class as *const c_void;
        t[SLOT_THROW_NEW] = fake_throw_new as *const c_void;
        t[SLOT_DELETE_LOCAL_REF] = fake_delete_local_ref as *const c_void;
        t[SLOT_GET_ARRAY_LENGTH] = fake_get_len as *const c_void;
        t[SLOT_GET_OBJECT_ARRAY_ELEMENT] = fake_get_obj_elem as *const c_void;
        t[SLOT_NEW_BYTE_ARRAY] = fake_new_bytes as *const c_void;
        t[SLOT_GET_BYTE_ARRAY_REGION] = fake_get_bytes as *const c_void;
        t[SLOT_GET_INT_ARRAY_REGION] = fake_get_ints as *const c_void;
        t[SLOT_SET_BYTE_ARRAY_REGION] = fake_set_bytes as *const c_void;
        t[SLOT_SET_INT_ARRAY_REGION] = fake_set_ints as *const c_void;
        t[SLOT_SET_FLOAT_ARRAY_REGION] = fake_set_floats as *const c_void;
        t[SLOT_EXCEPTION_CHECK] = fake_exception_check as *const c_void;
        t
    }

    fn put_ints(v: &[JInt]) -> JIntArray {
        HEAP.with(|h| {
            let mut b = h.borrow_mut();
            let idx = b.ints.len();
            b.ints.push(v.to_vec());
            pack_handle(2, idx)
        })
    }

    #[cfg(feature = "motion-decode")]
    fn put_objs(v: &[*mut c_void]) -> JObjectArray {
        HEAP.with(|h| {
            let mut b = h.borrow_mut();
            let idx = b.objs.len();
            b.objs.push(v.to_vec());
            pack_handle(4, idx)
        })
    }

    fn put_bytes(v: &[u8]) -> JByteArray {
        HEAP.with(|h| {
            let mut b = h.borrow_mut();
            let idx = b.bytes.len();
            b.bytes.push(v.to_vec());
            pack_handle(1, idx)
        })
    }

    fn sample_layout_wire() -> Vec<u8> {
        let mut b = Vec::new();
        for f in [402.0f32, 297.0, 3.0, 4.0, 34.0, 394.0, 46.0] {
            b.extend_from_slice(&f.to_le_bytes());
        }
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&10u16.to_le_bytes());
        b.extend_from_slice(&[0, 0, 0, 0, 0, 0, 1, 1]);
        b.extend_from_slice(&0xFFFFu16.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes()); // 1 key
        b.extend_from_slice(&0u16.to_le_bytes()); // 0 cands
        b.extend_from_slice(&0u16.to_le_bytes()); // reserved
        b.extend_from_slice(&0.0f32.to_le_bytes()); // clock_ms
        b.extend_from_slice(&[1, 0, LAYOUT_REVISION_3, 0]); // chevron_enabled, horizon, flags, candidate pt
        b.extend_from_slice(&0i64.to_le_bytes()); // glyph_distance
        for f in [374.0f32, 57.0] {
            b.extend_from_slice(&f.to_le_bytes()); // the expand key's centre
        }
        b.extend_from_slice(&[0, 0, 0, 0]); // the readings stay still (Android), reserved
        for f in [10.0f32, 90.0, 36.0, 43.0, 8.5] {
            b.extend_from_slice(&f.to_le_bytes());
        }
        b.extend_from_slice(&0u16.to_le_bytes());
        b.extend_from_slice(&0u16.to_le_bytes());
        b.extend_from_slice(&[0, 0, 0, 0]);
        for n in [4u16, 1, 0, 0] {
            b.extend_from_slice(&n.to_le_bytes());
        }
        b.extend_from_slice(b"r0c0a");
        b
    }

    /// Bytes 64..72 are the host's expand key centre, where the bar's chevron is drawn; it must be finite.
    #[test]
    fn layout_bytes_64_to_72_place_the_chevron() {
        let mut b = sample_layout_wire();
        assert_eq!(decode_layout_le(&b).expect("decodes").chevron_at, Some((374.0, 57.0)));
        b[64..68].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(decode_layout_le(&b).is_err(), "a chevron that is not a number");
    }

    /// A key's fourth string is the Pinyin reading, apart from the swipe-tone `hint`.
    #[test]
    fn a_key_carries_its_pinyin_reading_apart_from_its_hint() {
        let mut b = sample_layout_wire();
        assert_eq!(decode_layout_le(&b).expect("decodes").keys[0].pinyin_hint, "");
        let at = LAYOUT_HEADER_BYTES + 34;
        b[at..at + 2].copy_from_slice(&3u16.to_le_bytes());
        b.extend_from_slice(b"ang");
        let k = &decode_layout_le(&b).expect("decodes").keys[0];
        assert_eq!((k.label.as_str(), k.hint.as_str(), k.pinyin_hint.as_str()), ("a", "", "ang"));
    }

    /// Byte 72 says whether the host's own keys breathe the Pinyin readings; Android's do not.
    #[test]
    fn layout_byte_72_says_whether_the_readings_breathe() {
        let mut b = sample_layout_wire();
        assert!(!decode_layout_le(&b).expect("still").pinyin_breathes);
        b[72] = 1;
        assert!(decode_layout_le(&b).expect("breathing").pinyin_breathes);
        b[72] = 2;
        assert!(decode_layout_le(&b).is_err(), "0 or 1");
        b[72] = 0;
        b[75] = 1;
        assert!(decode_layout_le(&b).is_err(), "73..76 are reserved");
    }

    /// Byte 55 is the candidates' text size (最小／較小); status text keeps Core's own size.
    #[test]
    fn layout_byte_55_sizes_the_candidate_text() {
        let mut b = sample_layout_wire();
        b[44..46].copy_from_slice(&2u16.to_le_bytes());
        for (text, secondary) in [(&b"\xe4\xbd\xa0"[..], 0u8), (&b"ABC"[..], 1)] {
            for f in [10.0f32, 4.0, 40.0, 32.0] {
                b.extend_from_slice(&f.to_le_bytes());
            }
            b.extend_from_slice(&[0, secondary]);
            b.extend_from_slice(&(text.len() as u16).to_le_bytes());
            b.extend_from_slice(text);
        }
        assert_eq!(decode_layout_le(&b).expect("default").candidate_label_pt, [0.0, 0.0]);
        b[55] = 14;
        assert_eq!(decode_layout_le(&b).expect("sized").candidate_label_pt, [14.0, 0.0]);
        b[54] = LAYOUT_REVISION_3 | 8;
        assert!(decode_layout_le(&b).is_err(), "byte 54 keeps only bits 0 and 2");
        b[54] = 2;
        assert!(decode_layout_le(&b).is_err(), "a revision-2 packer is refused");
        b[54] = 0;
        assert!(decode_layout_le(&b).is_err(), "a revision-1 packer is refused");
    }

    #[test]
    #[allow(unsafe_code)]
    fn jni_entrypoints_roundtrip_and_surface_errors() {
        HEAP.with(|h| {
            *h.borrow_mut() = FakeHeap { bytes: Vec::new(), ints: Vec::new(), floats: Vec::new(), objs: Vec::new(), thrown: None };
        });
        let table = make_table();
        let mut env_ptr: JNIEnv = &raw const table;
        let env: *mut JNIEnv = &raw mut env_ptr;

        let skin = put_bytes(b"current");
        let layout = put_bytes(&sample_layout_wire());
        // SAFETY: fake JNI table implements every slot invoked by `kdl_jni`.
        let mdl_arr = unsafe {
            Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdBuildBuiltin(env, ptr::null_mut(), skin, layout)
        };
        assert!(!mdl_arr.is_null());
        // SAFETY: as above.
        let rc = unsafe {
            Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdValidate(env, ptr::null_mut(), mdl_arr)
        };
        assert_eq!(rc, 0);

        let frame = put_bytes(&[0u8; FRAME_WIRE_BYTES]);
        let rects = HEAP.with(|h| {
            let mut b = h.borrow_mut();
            let idx = b.floats.len();
            b.floats.push(vec![0.0; 16]);
            pack_handle(3, idx)
        });
        // SAFETY: as above.
        let dirty = unsafe {
            Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdComputeDamage(
                env, ptr::null_mut(), mdl_arr, frame, mdl_arr, frame, rects,
            )
        };
        assert_eq!(dirty, 0);

        // SAFETY: as above.
        let atlas = unsafe { Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdPixelAtlasR8(env, ptr::null_mut()) };
        assert_eq!(HEAP.with(|h| h.borrow().bytes[unpack_handle(atlas).1].len()), 65_536);

        let glyph_out = HEAP.with(|h| {
            let mut b = h.borrow_mut();
            let idx = b.ints.len();
            b.ints.push(vec![0; 7]);
            pack_handle(2, idx)
        });
        // SAFETY: as above.
        let found = unsafe {
            Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdLookupPixelGlyph(env, ptr::null_mut(), 'A' as i32, glyph_out)
        };
        assert_eq!(found, 1);

        // Invalid built-in id must throw IllegalArgumentException with code=-3 instead of swallowing.
        let bad_skin = put_bytes(b"nonexistent_skin");
        // SAFETY: as above.
        let bad_out = unsafe {
            Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdBuildBuiltin(env, ptr::null_mut(), bad_skin, layout)
        };
        assert!(bad_out.is_null());
        let thrown = HEAP.with(|h| h.borrow().thrown.clone()).expect("must throw on bad builtin");
        assert_eq!(thrown.0, "java/lang/IllegalArgumentException");
        assert!(thrown.1.contains("code=-3"), "unexpected message: {}", thrown.1);
    }

    #[test]
    #[allow(unsafe_code)]
    fn jni_thm_compile_with_assets_roundtrip_and_validation() {
        HEAP.with(|h| {
            *h.borrow_mut() = FakeHeap { bytes: Vec::new(), ints: Vec::new(), floats: Vec::new(), objs: Vec::new(), thrown: None };
        });
        let table = make_table();
        let mut env_ptr: JNIEnv = &raw const table;
        let env: *mut JNIEnv = &raw mut env_ptr;

        let sound_sha = [0x22u8; 32];
        let sound_hex: String = sound_sha.iter().map(|b| format!("{b:02x}")).collect();
        let base = "@meow 8.0 for keyboard.theme\npalette light {\n  keys: #F6F1EC util #E4DCD4 text #2B2520 border #CFC5BB accent #3E6B68\n}\n";
        let src_sound = format!("{base}feel {{\n  sound: snd:{sound_hex}\n  cue: letter sound 0\n}}\n");
        let src_arr = put_bytes(src_sound.as_bytes());
        let shas_arr = put_bytes(&sound_sha);
        let lens_arr = put_ints(&[2048]);

        // Mismatched lengths throw IllegalArgumentException.
        let bad_lens = put_ints(&[2048, 1024]);
        // SAFETY: fake JNI table implements every slot invoked by `kdl_jni`.
        let bad_out = unsafe {
            thm::Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdThmCompileWithAssets(
                env, ptr::null_mut(), src_arr, ptr::null_mut(), shas_arr, bad_lens, ptr::null_mut(), ptr::null_mut(),
            )
        };
        assert!(bad_out.is_null());
        let thrown = HEAP.with(|h| h.borrow_mut().thrown.take()).expect("must throw on length mismatch");
        assert_eq!(thrown.0, "java/lang/IllegalArgumentException");

        // Valid sound asset compiles and packs [thm_len][thm_bytes][still_count=0].
        // SAFETY: fake JNI table implements every slot invoked by `kdl_jni`.
        let ok_out = unsafe {
            thm::Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdThmCompileWithAssets(
                env, ptr::null_mut(), src_arr, ptr::null_mut(), shas_arr, lens_arr, ptr::null_mut(), ptr::null_mut(),
            )
        };
        assert!(!ok_out.is_null());
        let packed = HEAP.with(|h| h.borrow().bytes[unpack_handle(ok_out).1].clone());
        let thm_len = u32::from_le_bytes(packed[0..4].try_into().unwrap()) as usize;
        assert_eq!(packed.len(), 4 + thm_len + 4);
        assert_eq!(u32::from_le_bytes(packed[4 + thm_len..].try_into().unwrap()), 0);
        assert!(meowpuut_kdl::thm::index(&packed[4..4 + thm_len]).is_ok());

        #[cfg(feature = "motion-decode")]
        {
            const GIF: [u8; 66] = [
                71, 73, 70, 56, 57, 97, 2, 0, 2, 0, 128, 0, 0, 40, 40, 40, 60, 60, 60, 33, 249, 4, 0, 50, 0, 0, 0, 44,
                0, 0, 0, 0, 2, 0, 2, 0, 0, 2, 2, 132, 81, 0, 33, 249, 4, 0, 50, 0, 0, 0, 44, 0, 0, 0, 0, 2, 0, 2, 0, 0,
                2, 2, 140, 83, 0, 59,
            ];
            const GIF_SHA: [u8; 32] = [
                40, 181, 73, 117, 140, 104, 55, 113, 27, 238, 219, 108, 219, 220, 253, 249, 211, 152, 162, 99, 83, 45,
                222, 172, 32, 176, 232, 44, 74, 96, 186, 141,
            ];
            let gif_hex: String = GIF_SHA.iter().map(|b| format!("{b:02x}")).collect();
            let src_motion = format!("{base}surface {{\n  motionBg: img:{gif_hex} gif scrim 30% rest 1 fps 2 delta 0% px 2 2\n}}\n");
            let m_src_arr = put_bytes(src_motion.as_bytes());
            let m_shas_arr = put_bytes(&GIF_SHA);
            let m_file_arr = put_bytes(&GIF);
            let m_files_arr = put_objs(&[m_file_arr]);
            // SAFETY: fake JNI table implements every slot invoked by `kdl_jni`.
            let m_out = unsafe {
                thm::Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkdThmCompileWithAssets(
                    env, ptr::null_mut(), m_src_arr, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), m_shas_arr,
                    m_files_arr,
                )
            };
            let thrown = HEAP.with(|h| h.borrow_mut().thrown.take());
            assert!(!m_out.is_null(), "unexpected JNI throw: {thrown:?}");
            let m_packed = HEAP.with(|h| h.borrow().bytes[unpack_handle(m_out).1].clone());
            let m_thm_len = u32::from_le_bytes(m_packed[0..4].try_into().unwrap()) as usize;
            assert!(meowpuut_kdl::thm::index(&m_packed[4..4 + m_thm_len]).is_ok());
            let stills_off = 4 + m_thm_len;
            assert_eq!(u32::from_le_bytes(m_packed[stills_off..stills_off + 4].try_into().unwrap()), 1);
            let png_len = u32::from_le_bytes(m_packed[stills_off + 36..stills_off + 40].try_into().unwrap()) as usize;
            assert_eq!(m_packed.len(), stills_off + 40 + png_len);
            assert_eq!(&m_packed[stills_off + 40..stills_off + 48], b"\x89PNG\r\n\x1a\n");
        }
    }
}
