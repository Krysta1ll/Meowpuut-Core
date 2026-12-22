//! Mew `MDL1` keyboard draw-list ABI (`mkd_*`, include/meowpuut.h under `MEOWPUUT_KDL`).
//!
//! Every pointer argument is an untrusted boundary: it is checked once here and turned
//! into typed Rust values; the builder, validator and raster below trust those values.

pub(crate) mod cells;
pub(crate) mod layout;
pub mod safety;
pub mod scene;
#[cfg(feature = "studio")]
pub mod studio;
pub mod thm;

use std::mem::ManuallyDrop;
use std::panic::catch_unwind;

use meowpuut_kdl::atlas::{lookup_pixel_glyph, pixel_atlas_r8, PIXEL_ATLAS_LEN};
use meowpuut_kdl::builder::{
    build_keyboard, build_keyboard_from_theme_json, built_cats, built_clock_hz, glyph_eclipse, glyph_event, glyph_event_from_wire, glyph_hide, glyph_release, glyph_show, params_from_json, release_bakes, BuildError, CandidateItem, KeyMetric, KeyRole, KeyTurn, LayoutState, ThemeSource,
};
use meowpuut_kdl::builtins::builtin_meow_source;
use meowpuut_kdl::raster::rasterize_rgba;
use meowpuut_script::text::char_advance;
use meowpuut_script::drawlist::{
    compute_damage, eval_anim_ambient, eval_anim_key, text_width, validate, BudgetCfg, EvalTransform, FrameState,
    HitEvent, TouchSlot, ValidateError, MAX_DAMAGE_RECTS, MAX_RECENT_HITS, MAX_TOUCHES,
};

const ERR_ARG: i32 = -1;
const ERR_SCRIPT: i32 = -2;
const ERR_UNKNOWN_BUILTIN: i32 = -3;
const ERR_THEME_JSON: i32 = -5;
const ERR_INTERNAL: i32 = -6;
const ERR_CAPACITY: i32 = -7;
const ERR_THEME_LINE: i32 = -8;
const ERR_IMAGE_BUDGET: i32 = -9;

/// One key, as laid out by the app (`MKDKeyMetric`).
#[repr(C)]
pub struct MKDKeyMetric {
    id: *const u8,
    id_len: usize,
    label: *const u8,
    label_len: usize,
    hint: *const u8,
    hint_len: usize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    corner_radius: f32,
    row: u16,
    col: u16,
    role: u8,
    icon_id: u8,
    flags: u8,
    /// Legend size in points; 0 = Core's per-role size.
    label_pt: u8,
    /// The Pinyin reading under a Zhuyin letter (or a Cangjie / Shuangpin reading), UTF-8; NULL with length 0: none.
    /// `hint` stays the swipe-tone mark or nine-key digits.
    pinyin_hint: *const u8,
    pinyin_hint_len: usize,
}

/// One candidate cell (`MKDCandidateItem`).
#[repr(C)]
pub struct MKDCandidateItem {
    text: *const u8,
    text_len: usize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    selected: u8,
    /// Nonzero: status text drawn in the secondary ink.
    secondary: u8,
    /// Text size in points (the host's candidate text size); 0 = Core's own (20 pt within 79 % of the cell).
    label_pt: u8,
    reserved: u8,
}

/// A key's turn on a solved page (`MKDKeyTurn`, I1b): `MLY1`'s angle, z and legend mode.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MKDKeyTurn {
    angle: f32,
    z: u16,
    /// bit0: the legend turns with the cap (`legend: follow`).
    flags: u8,
    reserved: u8,
}

/// Layout and appearance snapshot (`MKDLayoutState`).
#[repr(C)]
pub struct MKDLayoutState {
    view_w: f32,
    view_h: f32,
    scale: f32,
    bar_x: f32,
    bar_y: f32,
    bar_w: f32,
    bar_h: f32,
    grid_rows: u16,
    grid_cols: u16,
    dark: u8,
    high_contrast: u8,
    reduce_motion: u8,
    opaque: u8,
    palette_index: u8,
    glass_shape_override: u8,
    effects_tier: u8,
    glyph_scene: u8,
    keys: *const MKDKeyMetric,
    key_count: usize,
    candidates: *const MKDCandidateItem,
    candidate_count: usize,
    popup_key: u16,
    /// Nonzero: the bar's chevron can act (full ink); zero dims it.
    chevron_enabled: u8,
    /// 字景's horizon in points for the places framed on the skyline; 0 = Core's own (formerly reserved, always 0).
    glyph_horizon: u8,
    clock_ms: f32,
    /// 字景 journey distance in engine units (place and within-leg scroll phase).
    glyph_distance: i64,
    /// NULL, or `key_count` turns (a solved page, I1b): each key drawn turned about its centre, in z order.
    key_turns: *const MKDKeyTurn,
    /// NULL, or `candidate_count` angles in radians clockwise (cells on a solved bar's track).
    candidate_turns: *const f32,
    /// The centre of the host's expand key (its hit target; it moves with a solved glass): the bar's chevron is drawn
    /// there. Both finite.
    chevron_x: f32,
    chevron_y: f32,
    /// 1: the host's own keys breathe the Zhuyin keys' Pinyin readings (iOS), and Core's do too; 0: the host draws
    /// them still (Android), and so does Core, with no ambient animation. Anything else fails the build.
    pinyin_breathes: u8,
}

// The C header's `MKDLayoutState` layout on 64-bit targets; Swift and C hosts lay it out from the header.
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::offset_of!(MKDLayoutState, popup_key) == 72);
    assert!(std::mem::offset_of!(MKDLayoutState, chevron_enabled) == 74);
    assert!(std::mem::offset_of!(MKDLayoutState, clock_ms) == 76);
    assert!(std::mem::offset_of!(MKDLayoutState, glyph_distance) == 80);
    assert!(std::mem::offset_of!(MKDLayoutState, key_turns) == 88);
    assert!(std::mem::offset_of!(MKDLayoutState, candidate_turns) == 96);
    assert!(std::mem::offset_of!(MKDLayoutState, chevron_x) == 104);
    assert!(std::mem::offset_of!(MKDLayoutState, chevron_y) == 108);
    assert!(std::mem::offset_of!(MKDLayoutState, pinyin_breathes) == 112);
    assert!(std::mem::size_of::<MKDLayoutState>() == 120);
    assert!(std::mem::size_of::<MKDKeyTurn>() == 8);
    assert!(std::mem::offset_of!(MKDKeyMetric, label_pt) == 75);
    assert!(std::mem::offset_of!(MKDKeyMetric, pinyin_hint) == 80);
    assert!(std::mem::offset_of!(MKDKeyMetric, pinyin_hint_len) == 88);
    assert!(std::mem::size_of::<MKDKeyMetric>() == 96);
    assert!(std::mem::offset_of!(MKDCandidateItem, label_pt) == 34);
    assert!(std::mem::size_of::<MKDCandidateItem>() == 40);
};

/// One touch slot (`MKDTouchSlot`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MKDTouchSlot {
    key_index: u16,
    active: u16,
    down_ms: f32,
    up_ms: f32,
}

/// One recent hit (`MKDHitEvent`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MKDHitEvent {
    norm_x: f32,
    norm_y: f32,
    age_ms: f32,
    key_index: u16,
    reserved: u16,
}

/// Per-frame inputs of the shared animation math (`MKDFrameState`).
#[repr(C)]
pub struct MKDFrameState {
    clock_ms: f32,
    energy: f32,
    wpm: f32,
    combo: u32,
    tap_count: u32,
    return_age_ms: f32,
    space_age_ms: f32,
    touches: [MKDTouchSlot; MAX_TOUCHES],
    recent_hits: [MKDHitEvent; MAX_RECENT_HITS],
}

/// Evaluated animation transform (`MKDEvalTransform`).
#[repr(C)]
pub struct MKDEvalTransform {
    dx: f32,
    dy: f32,
    scale_x: f32,
    scale_y: f32,
    rotation_rad: f32,
    alpha_mul: f32,
    fill_color: u32,
    press_t: f32,
}

/// A damage rectangle in logical points (`MKDRect`).
#[repr(C)]
pub struct MKDRect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// Placement of one glyph in the pixel atlas (`MKDPixelGlyph`).
#[repr(C)]
pub struct MKDPixelGlyph {
    u_px: u16,
    v_px: u16,
    w_px: u8,
    h_px: u8,
    x_offset: i8,
    y_offset: i8,
    advance_px: u8,
    found: u8,
}

/// A Rust-owned byte buffer; release it with [`mkd_free_buffer`].
#[repr(C)]
pub struct MKDBuffer {
    data: *mut u8,
    len: usize,
    cap: usize,
}

/// # Safety
/// `ptr` must point to `len` readable `T`s that stay immutable for the call (NULL with len 0 is fine).
#[allow(unsafe_code)]
unsafe fn slice_in<'a, T>(ptr: *const T, len: usize) -> Option<&'a [T]> {
    if len == 0 {
        Some(&[])
    } else if ptr.is_null() || len > isize::MAX as usize / std::mem::size_of::<T>().max(1) {
        None
    } else {
        // SAFETY: the caller guarantees one live, immutable buffer of `len` elements.
        Some(unsafe { std::slice::from_raw_parts(ptr, len) })
    }
}

/// # Safety
/// As [`slice_in`] for UTF-8 bytes.
#[allow(unsafe_code)]
unsafe fn str_in<'a>(ptr: *const u8, len: usize) -> Option<&'a str> {
    // SAFETY: forwarded caller contract.
    std::str::from_utf8(unsafe { slice_in(ptr, len) }?).ok()
}

/// # Safety
/// Every pointer/length pair inside `l` follows the [`slice_in`] contract.
#[allow(unsafe_code)]
unsafe fn layout_in(l: &MKDLayoutState) -> Option<LayoutState> {
    if !l.clock_ms.is_finite() || l.clock_ms < 0.0 || !l.chevron_x.is_finite() || !l.chevron_y.is_finite() || l.pinyin_breathes > 1 {
        return None;
    }
    // SAFETY: forwarded caller contract for the key array.
    let raw_keys = unsafe { slice_in(l.keys, l.key_count) }?;
    // SAFETY: forwarded caller contract for the candidate array.
    let raw_cands = unsafe { slice_in(l.candidates, l.candidate_count) }?;
    let mut keys = Vec::with_capacity(raw_keys.len());
    for k in raw_keys {
        keys.push(KeyMetric {
            // SAFETY: forwarded caller contract for each key string.
            id: unsafe { str_in(k.id, k.id_len) }?.to_owned(),
            // SAFETY: as above.
            label: unsafe { str_in(k.label, k.label_len) }?.to_owned(),
            // SAFETY: as above.
            hint: unsafe { str_in(k.hint, k.hint_len) }?.to_owned(),
            // SAFETY: as above.
            pinyin_hint: unsafe { str_in(k.pinyin_hint, k.pinyin_hint_len) }?.to_owned(),
            x: k.x,
            y: k.y,
            w: k.w,
            h: k.h,
            corner_radius: k.corner_radius,
            row: k.row,
            col: k.col,
            role: KeyRole::from_u8(k.role),
            icon_id: k.icon_id,
            has_menu_dot: k.flags & 1 != 0,
            dimmed: k.flags & 2 != 0,
            label_pt: f32::from(k.label_pt),
        });
    }
    // SAFETY: forwarded caller contract (NULL, or one per key / candidate).
    let raw_turns = if l.key_turns.is_null() { &[][..] } else { unsafe { slice_in(l.key_turns, l.key_count) }? };
    // SAFETY: as above.
    let raw_cand_turns = if l.candidate_turns.is_null() { &[][..] } else { unsafe { slice_in(l.candidate_turns, l.candidate_count) }? };
    if raw_turns.iter().any(|t| !t.angle.is_finite() || t.flags & !1 != 0 || t.reserved != 0) || raw_cand_turns.iter().any(|a| !a.is_finite()) {
        return None;
    }
    let key_turns: Vec<KeyTurn> = raw_turns.iter().map(|t| KeyTurn { angle: t.angle, z: t.z, legend_follow: t.flags & 1 != 0 }).collect();
    let mut candidates = Vec::with_capacity(raw_cands.len());
    for c in raw_cands {
        candidates.push(CandidateItem {
            // SAFETY: forwarded caller contract for each candidate string.
            text: unsafe { str_in(c.text, c.text_len) }?.to_owned(),
            x: c.x,
            y: c.y,
            w: c.w,
            h: c.h,
            selected: c.selected != 0,
            secondary: c.secondary != 0,
        });
    }
    let (hour, date) = moment();
    Some(LayoutState {
        view_w: l.view_w,
        view_h: l.view_h,
        scale: l.scale,
        bar_x: l.bar_x,
        bar_y: l.bar_y,
        bar_w: l.bar_w,
        bar_h: l.bar_h,
        grid_rows: l.grid_rows,
        grid_cols: l.grid_cols,
        dark: l.dark != 0,
        high_contrast: l.high_contrast != 0,
        reduce_motion: l.reduce_motion != 0,
        opaque: l.opaque != 0,
        palette_index: l.palette_index,
        glass_shape_override: l.glass_shape_override,
        effects_tier: l.effects_tier,
        glyph_scene: l.glyph_scene,
        keys,
        candidates,
        popup_key: (usize::from(l.popup_key) < l.key_count).then_some(l.popup_key),
        clock_ms: l.clock_ms,
        chevron_enabled: l.chevron_enabled != 0,
        chevron_at: Some((l.chevron_x, l.chevron_y)),
        glyph_distance: l.glyph_distance,
        glyph_horizon: f32::from(l.glyph_horizon),
        // The v1 snapshot has no such byte; `MKDBuildInput.flags` bit4 sets it once `mkd_build_thm` builds a layout.
        sensitive: false,
        hour,
        date,
        cats: [None; 2],
        platter_fade: f32::from_bits(PLATTER_FADE.load(std::sync::atomic::Ordering::Relaxed)),
        images: meowpuut_script::host::ImageSlotTable::empty(),
        geometry: None,
        candidate_label_pt: raw_cands.iter().map(|c| f32::from(c.label_pt)).collect(),
        candidate_angle: raw_cand_turns.to_vec(),
        key_turns,
        pinyin_breathes: l.pinyin_breathes != 0,
    })
}

/// `mkd_set_platter_fade`'s points as f32 bits. A setting of the host, not of a layout: `MKDLayoutState` has no byte
/// left, and its size is ABI.
static PLATTER_FADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// `mkd_set_moment`'s minute of the day, day, month and year, packed. The host's, not a layout's, as [`PLATTER_FADE`];
/// noon on 2026-01-01 until it is set, so the same calls always draw the same picture.
static MOMENT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(pack_moment(720, 2026, 1, 1));

const fn pack_moment(minute: u16, year: u16, month: u8, day: u8) -> u64 {
    (minute as u64) << 32 | (year as u64) << 16 | (month as u64) << 8 | day as u64
}

/// The hour (with its part) and the date the next builds draw.
pub(crate) fn moment() -> (f32, (u16, u8, u8)) {
    let m = MOMENT.load(std::sync::atomic::Ordering::Relaxed);
    (f32::from((m >> 32) as u16) / 60.0, ((m >> 16) as u16, (m >> 8) as u8, m as u8))
}

fn frame_in(f: &MKDFrameState) -> FrameState {
    FrameState {
        clock_ms: f.clock_ms,
        energy: f.energy,
        wpm: f.wpm,
        combo: f.combo,
        tap_count: f.tap_count,
        return_age_ms: f.return_age_ms,
        space_age_ms: f.space_age_ms,
        touches: f.touches.map(|t| TouchSlot { key_index: t.key_index, active: t.active != 0, down_ms: t.down_ms, up_ms: t.up_ms }),
        recent_hits: f.recent_hits.map(|h| HitEvent { norm_x: h.norm_x, norm_y: h.norm_y, age_ms: h.age_ms, key_index: h.key_index }),
    }
}

fn xform_out(e: EvalTransform) -> MKDEvalTransform {
    MKDEvalTransform {
        dx: e.dx,
        dy: e.dy,
        scale_x: e.scale_x,
        scale_y: e.scale_y,
        rotation_rad: e.rotation_rad,
        alpha_mul: e.alpha_mul,
        fill_color: e.fill_color,
        press_t: e.press_t,
    }
}

impl MKDBuffer {
    pub(crate) const fn empty() -> Self {
        Self { data: std::ptr::null_mut(), len: 0, cap: 0 }
    }

    /// The bytes of a buffer a successful `mkd_*` call returned.
    ///
    /// # Safety
    /// `self` came from `buffer_out` and has not been freed.
    #[allow(unsafe_code)]
    pub(crate) unsafe fn as_slice(&self) -> &[u8] {
        if self.data.is_null() {
            &[]
        } else {
            // SAFETY: `data` holds `len` initialised bytes until `mkd_free_buffer`.
            unsafe { std::slice::from_raw_parts(self.data, self.len) }
        }
    }
}

pub(crate) fn buffer_out(v: Vec<u8>) -> MKDBuffer {
    let mut v = ManuallyDrop::new(v);
    MKDBuffer { data: v.as_mut_ptr(), len: v.len(), cap: v.capacity() }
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
        BuildError::UnknownBuiltin(_) => ERR_UNKNOWN_BUILTIN,
        BuildError::BadPaletteIndex(_) => ERR_ARG,
        BuildError::Script(_) => ERR_SCRIPT,
        BuildError::ThemeJsonNotObject => ERR_THEME_JSON,
        BuildError::ThemeLine { .. } => ERR_THEME_LINE,
    }
}

/// # Safety
/// `layout` and `out` must be valid, aligned pointers for the call.
#[allow(unsafe_code)]
unsafe fn build_into(layout: *const MKDLayoutState, out: *mut MKDBuffer, src: impl FnOnce(&LayoutState) -> Result<Vec<u8>, i32>) -> i32 {
    if layout.is_null() || out.is_null() {
        return ERR_ARG;
    }
    // SAFETY: non-null, aligned and readable per the caller contract.
    let layout = unsafe { &*layout };
    // SAFETY: the caller guarantees every pointer/length pair inside `layout`.
    let Some(layout) = (unsafe { layout_in(layout) }) else { return ERR_ARG; };
    match src(&layout) {
        Ok(bytes) => {
            // SAFETY: non-null and writable per the caller contract.
            unsafe { out.write(buffer_out(bytes)) };
            0
        }
        Err(code) => code,
    }
}

/// Validates an untrusted `MDL1` buffer. 0 when valid, `-10..=-25` per rejected rule.
///
/// # Safety
/// `mdl` points to `len` readable bytes (NULL with len 0 is fine).
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_validate(mdl: *const u8, len: usize) -> i32 {
    // SAFETY: forwarded caller contract.
    let Some(bytes) = (unsafe { slice_in(mdl, len) }) else { return ERR_ARG; };
    let cfg = BudgetCfg::KEYBOARD_THEME;
    match validate(bytes, cfg.max_bytes, cfg.max_ops) {
        Ok(_) => 0,
        Err(e) => validate_code(e),
    }
}

/// Builds from a built-in skin id or `@meow 8.0` source with optional JSON param overrides.
///
/// # Safety
/// Byte pointers follow [`slice_in`]; `layout` and `out_mdl` are valid pointers.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_build_from_meow(
    meow_src: *const u8,
    src_len: usize,
    params_json: *const u8,
    params_len: usize,
    layout: *const MKDLayoutState,
    out_mdl: *mut MKDBuffer,
) -> i32 {
    catch_unwind(|| {
        // SAFETY: forwarded caller contract.
        let Some(src) = (unsafe { str_in(meow_src, src_len) }) else { return ERR_ARG; };
        // SAFETY: forwarded caller contract.
        let Some(params) = (unsafe { slice_in(params_json, params_len) }) else { return ERR_ARG; };
        let Some(params) = params_from_json(params) else { return ERR_ARG; };
        // SAFETY: forwarded caller contract.
        unsafe { build_into(layout, out_mdl, |l| build_meow(src, &params, l)) }
    })
    .unwrap_or(ERR_INTERNAL)
}

fn build_meow(src: &str, params: &meowpuut_script::ParamOverrides, l: &LayoutState) -> Result<Vec<u8>, i32> {
    build_keyboard(meow_theme(src, params), l).map_err(|e| build_code(&e))
}

/// A built-in id or `@meow 8.0` source as the builder's [`ThemeSource`].
pub(crate) fn meow_theme<'a>(src: &'a str, params: &'a meowpuut_script::ParamOverrides) -> ThemeSource<'a> {
    match builtin_meow_source(src) {
        Some(_) if params.values.is_empty() => ThemeSource::Builtin(src),
        Some(builtin_src) => ThemeSource::Meow { source: builtin_src, params },
        None => ThemeSource::Meow { source: src, params },
    }
}

// --- Local images (G-09, `LANGUAGE.md` §9.5) --------------------------------

/// A `keyboard.theme`'s image references in slot order; built-in ids resolve as in
/// [`mkd_build_from_meow`].
pub(crate) fn theme_image_ids(src: &str) -> Result<Vec<meowpuut_script::host::ImageId>, i32> {
    let source = builtin_meow_source(src).unwrap_or(src);
    meowpuut_script::image_ids(source, Some("keyboard.theme")).map(|o| o.value).map_err(|_| ERR_SCRIPT)
}

/// The theme's slots bound to host-decoded sizes (`{0, 0}` = missing).
pub(crate) fn bind_theme_images(src: &str, slots: &[(u16, u16)]) -> Result<meowpuut_script::host::ImageSlotTable, i32> {
    use meowpuut_script::host::{HostId, ImageBindError, ImageSlotTable};
    ImageSlotTable::bind(HostId::KeyboardTheme, &theme_image_ids(src)?, slots).map_err(|e| match e {
        ImageBindError::Budget { .. } => ERR_IMAGE_BUDGET,
        ImageBindError::SlotCount | ImageBindError::Dimensions { .. } => ERR_ARG,
    })
}

/// Writes a `keyboard.theme` source's image references (or a built-in id's) in slot
/// order. `*n` always gets the count; `-7` when `cap` is smaller; `-2` when the
/// source does not check.
///
/// # Safety
/// `src` follows [`slice_in`]; `out` is NULL or writable for `cap` entries; `n` is NULL or writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_image_refs(
    src: *const u8,
    len: usize,
    out: *mut crate::image_abi::MPLVmImageRef,
    cap: usize,
    n: *mut usize,
) -> i32 {
    catch_unwind(|| {
        // SAFETY: forwarded caller contract.
        let Some(src) = (unsafe { str_in(src, len) }) else { return ERR_ARG; };
        let ids = match theme_image_ids(src) {
            Ok(ids) => ids,
            Err(code) => return code,
        };
        let refs: Vec<_> = ids.iter().map(crate::image_abi::image_ref).collect();
        // SAFETY: forwarded caller contract for `out` / `n`.
        match unsafe { crate::image_abi::write_refs(&refs, out, cap, n) } {
            0 => 0,
            _ => ERR_CAPACITY,
        }
    })
    .unwrap_or(ERR_INTERNAL)
}

/// [`mkd_build_from_meow`] with the theme's image slots bound: slot `i` (as
/// [`mkd_image_refs`] lists it) gets `images[i]`, `{0, 0}` = missing (grey
/// placeholder). `n` must equal the theme's image count (`-1` otherwise); `-9` when
/// `Σ w·h·4` exceeds the `keyboard.theme` `image_bytes` budget.
///
/// # Safety
/// As [`mkd_build_from_meow`]; `images` is readable for `n` entries (NULL when `n == 0`).
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_build_from_meow_images(
    meow_src: *const u8,
    src_len: usize,
    params_json: *const u8,
    params_len: usize,
    images: *const crate::image_abi::MPLVmImage,
    n: usize,
    layout: *const MKDLayoutState,
    out_mdl: *mut MKDBuffer,
) -> i32 {
    catch_unwind(|| {
        // SAFETY: forwarded caller contract.
        let Some(src) = (unsafe { str_in(meow_src, src_len) }) else { return ERR_ARG; };
        // SAFETY: forwarded caller contract.
        let Some(params) = (unsafe { slice_in(params_json, params_len) }) else { return ERR_ARG; };
        let Some(params) = params_from_json(params) else { return ERR_ARG; };
        // SAFETY: forwarded caller contract.
        let Some(slots) = (unsafe { slice_in(images, n) }) else { return ERR_ARG; };
        let images = match bind_theme_images(src, &crate::image_abi::dims(slots)) {
            Ok(t) => t,
            Err(code) => return code,
        };
        // SAFETY: forwarded caller contract.
        unsafe { build_into(layout, out_mdl, |l| build_meow(src, &params, &LayoutState { images, ..l.clone() })) }
    })
    .unwrap_or(ERR_INTERNAL)
}

/// Builds one of the five first-party built-in skins.
///
/// # Safety
/// As [`mkd_build_from_meow`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_build_builtin(
    skin_id: *const u8,
    skin_id_len: usize,
    layout: *const MKDLayoutState,
    out_mdl: *mut MKDBuffer,
) -> i32 {
    catch_unwind(|| {
        // SAFETY: forwarded caller contract.
        let Some(id) = (unsafe { str_in(skin_id, skin_id_len) }) else { return ERR_ARG; };
        // SAFETY: forwarded caller contract.
        unsafe { build_into(layout, out_mdl, |l| build_keyboard(ThemeSource::Builtin(id), l).map_err(|e| build_code(&e))) }
    })
    .unwrap_or(ERR_INTERNAL)
}

/// Compatibility adapter for `@meow <=6.0` themes already imported to `theme.json`.
///
/// # Safety
/// As [`mkd_build_from_meow`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_build_from_theme_json(
    theme_json: *const u8,
    json_len: usize,
    layout: *const MKDLayoutState,
    out_mdl: *mut MKDBuffer,
) -> i32 {
    catch_unwind(|| {
        // SAFETY: forwarded caller contract.
        let Some(bytes) = (unsafe { slice_in(theme_json, json_len) }) else { return ERR_ARG; };
        // SAFETY: forwarded caller contract.
        unsafe { build_into(layout, out_mdl, |l| build_keyboard_from_theme_json(bytes, l).map_err(|e| build_code(&e))) }
    })
    .unwrap_or(ERR_INTERNAL)
}

/// # Safety
/// `frame` and `out` are valid pointers; `payload` follows [`slice_in`].
#[allow(unsafe_code)]
unsafe fn eval_into(
    payload: *const u8,
    len: usize,
    frame: *const MKDFrameState,
    out: *mut MKDEvalTransform,
    eval: impl FnOnce(&[u8], &FrameState) -> Option<EvalTransform>,
) -> i32 {
    if frame.is_null() || out.is_null() {
        return ERR_ARG;
    }
    // SAFETY: forwarded caller contract.
    let Some(p) = (unsafe { slice_in(payload, len) }) else { return ERR_ARG; };
    // SAFETY: non-null, aligned and readable per the caller contract.
    let frame = frame_in(unsafe { &*frame });
    let Some(e) = eval(p, &frame) else { return ERR_ARG; };
    // SAFETY: non-null and writable per the caller contract.
    unsafe { out.write(xform_out(e)) };
    0
}

/// Evaluates one `ANIM_KEY` payload (68 bytes) with zero allocation.
///
/// # Safety
/// As [`eval_into`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_eval_anim_key(
    payload: *const u8,
    payload_len: usize,
    op_flags: u8,
    frame: *const MKDFrameState,
    out_xform: *mut MKDEvalTransform,
) -> i32 {
    // SAFETY: forwarded caller contract.
    unsafe { eval_into(payload, payload_len, frame, out_xform, |p, f| eval_anim_key(p, op_flags, f)) }
}

/// Evaluates one `ANIM_AMBIENT` payload (28 bytes).
///
/// # Safety
/// As [`eval_into`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_eval_anim_ambient(
    payload: *const u8,
    payload_len: usize,
    frame: *const MKDFrameState,
    out_xform: *mut MKDEvalTransform,
) -> i32 {
    // SAFETY: forwarded caller contract.
    unsafe { eval_into(payload, payload_len, frame, out_xform, eval_anim_ambient) }
}

/// Dirty rects between two lists/frames: count (`0..=MKD_MAX_DAMAGE_RECTS`) or a negative code.
///
/// # Safety
/// Byte pointers follow [`slice_in`]; frames are valid; `out_rects` holds `rect_cap` rects.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_compute_damage(
    prev_mdl: *const u8,
    prev_len: usize,
    prev_frame: *const MKDFrameState,
    curr_mdl: *const u8,
    curr_len: usize,
    curr_frame: *const MKDFrameState,
    out_rects: *mut MKDRect,
    rect_cap: usize,
) -> i32 {
    if prev_frame.is_null() || curr_frame.is_null() || (out_rects.is_null() && rect_cap != 0) {
        return ERR_ARG;
    }
    // SAFETY: forwarded caller contract.
    let Some(prev) = (unsafe { slice_in(prev_mdl, prev_len) }) else { return ERR_ARG; };
    // SAFETY: forwarded caller contract.
    let Some(curr) = (unsafe { slice_in(curr_mdl, curr_len) }) else { return ERR_ARG; };
    // SAFETY: non-null, aligned and readable per the caller contract.
    let pf = frame_in(unsafe { &*prev_frame });
    // SAFETY: as above.
    let cf = frame_in(unsafe { &*curr_frame });
    match compute_damage(prev, &pf, curr, &cf, rect_cap.min(MAX_DAMAGE_RECTS)) {
        Ok(rects) => {
            for (i, r) in rects.iter().enumerate() {
                // SAFETY: `i < rects.len() <= rect_cap`, inside the caller's writable array.
                unsafe { out_rects.wrapping_add(i).write(MKDRect { x: r.x, y: r.y, w: r.w, h: r.h }) };
            }
            rects.len() as i32
        }
        Err(e) => validate_code(e),
    }
}

/// Hands one typing event to the 字景 world the last build drew (see `glyph_event_from_wire` for `kind` and
/// `flags`); the next build shows it. For a secret field the host sends no text (`len` 0). 0, or `ERR_ARG` for a
/// kind or flags outside the wire or invalid UTF-8.
///
/// # Safety
/// `utf8` follows [`slice_in`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_glyph_event(kind: u8, x: f32, y: f32, flags: u8, utf8: *const u8, len: usize, graphemes: u32) -> i32 {
    // SAFETY: forwarded caller contract.
    match unsafe { str_in(utf8, len) }.and_then(|t| glyph_event_from_wire(kind, x, y, flags, t, graphemes)) {
        Some(ev) => {
            glyph_event(ev);
            0
        }
        None => ERR_ARG,
    }
}

/// The keyboard showing 字景 is shown: the host's clock may start anew and the world goes on where it was.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn mkd_glyph_show() {
    glyph_show();
}

/// The keyboard went away, whatever skin it wore: what was typed is forgotten, events are refused until the next
/// show, and only the 字景 worlds built since it last went away are kept.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn mkd_glyph_hide() {
    glyph_hide();
}

/// Lets every 字景 world go: a memory warning, or the keyboard no longer wears 字景.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn mkd_glyph_release() {
    glyph_release();
}

/// Lets every baked Mew theme go (at most four, up to about 2 MiB each with views) and every decoded THM model and
/// view bake (at most two and four): the keyboard went away, memory pressure, the IME is destroyed. The next build
/// of a theme bakes or decodes it again and draws the same.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn mkd_release_bakes() {
    release_bakes();
    layout::release_all();
}

/// The sun or moon of the 字景 frame last built, for the host's own type (`MKDGlyphEclipse`).
#[repr(C)]
pub struct MKDGlyphEclipse {
    x: f32,
    y: f32,
    r: f32,
    horizon: f32,
}

/// Where the host's own type (its candidate bar: candidates, the idle row's quick marks and mode label, the chevron)
/// is cut out of 字景's sun or moon, as the keys' legends are: a pixel of the type whose centre is inside the circle and
/// above `horizon` is drawn in the paper and without its halo, so the disc shows round it. 1 when there is such a disc
/// (written to `out`), 0 when there is none (nothing written; draw the type as usual), `ERR_ARG` for a NULL `out`.
/// Read it after each `mkd_build_*` that drew 字景.
///
/// # Safety
/// `out` is NULL or a valid writable pointer.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_glyph_eclipse(out: *mut MKDGlyphEclipse) -> i32 {
    if out.is_null() {
        return ERR_ARG;
    }
    match glyph_eclipse() {
        Some(e) => {
            // SAFETY: `out` is non-null and writable per the caller contract.
            unsafe { out.write(MKDGlyphEclipse { x: e.x as f32, y: e.y as f32, r: e.r as f32, horizon: e.horizon as f32 }) };
            1
        }
        None => 0,
    }
}

/// The host's platter shows above the keyboard and rounds the corners there (iOS: a band of its grey over a
/// third-party keyboard): every later `mkd_build_*` squares the deck's top corners and fades the deck's top `pt` points
/// into the platter; the bar, the keys and the cats keep their full strength. 0 (the default) turns it off. 0, or
/// `ERR_ARG` for `pt` outside 0...40 or not a number (the setting is left as it was).
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn mkd_set_platter_fade(pt: f32) -> i32 {
    if !(0.0..=40.0).contains(&pt) {
        return ERR_ARG;
    }
    PLATTER_FADE.store(pt.to_bits(), std::sync::atomic::Ordering::Relaxed);
    0
}

/// The local time every later `mkd_build_*` draws a theme that reads `clock.*` / `date.*` (and `circadian`) at: the
/// minute of the day, and the date. Such a theme changes once a minute at most: set the moment and build again then.
/// 0, or `ERR_ARG` for a time or date that does not exist (what was set stays).
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn mkd_set_moment(minute: u16, year: u16, month: u8, day: u8) -> i32 {
    if minute >= 24 * 60 || !(1970..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return ERR_ARG;
    }
    MOMENT.store(pack_moment(minute, year, month, day), std::sync::atomic::Ordering::Relaxed);
    0
}

/// How often (Hz) the host must build again with a new `clock_ms` for the list the last `mkd_build_*` on the calling
/// thread returned to stay live; 0 = nothing in it moves with the clock (build again only when the input changes).
/// `ANIM_*` ops run on the host's display clock and are not counted.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn mkd_built_clock_hz() -> u16 {
    built_clock_hz()
}

/// One cat the last `mkd_build_*` on the calling thread drew (`MKDBuiltCat`), in keyboard points from the view's top
/// left: the space of `MKDLayoutState` and `MLY1`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MKDBuiltCat {
    /// 0 not drawn, 1 perched on the glass, 2 edge seating, 3 a seat of the layout's own, 4 a free seat.
    pub seat: u8,
    /// Zero.
    pub reserved: [u8; 3],
    /// Radians clockwise: `frame` turned about its centre (a layout's seat with `rot`), else 0.
    pub rot: f32,
    /// The canvas the cat's `CAT` op draws: x, y, w, h.
    pub frame: [f32; 4],
    /// What of the cat shows, upright: its opaque part cut where the glass covers it (a perched cat down to the glass's
    /// edge under it), a turned seat's turned frame. The pet target and the accessibility frame start from this.
    pub shown: [f32; 4],
}

const _: () = {
    assert!(std::mem::size_of::<MKDBuiltCat>() == 40);
    assert!(std::mem::offset_of!(MKDBuiltCat, rot) == 4);
    assert!(std::mem::offset_of!(MKDBuiltCat, frame) == 8);
    assert!(std::mem::offset_of!(MKDBuiltCat, shown) == 24);
};

/// [`built_cats`] for C: `out[0]` 米米莫, `out[1]` 莫莫, each `seat == 0` when that cat is not drawn.
#[must_use]
pub fn built_cats_c() -> [MKDBuiltCat; 2] {
    built_cats().map(|c| {
        c.map_or(MKDBuiltCat::default(), |c| MKDBuiltCat { seat: c.seat as u8, reserved: [0; 3], rot: c.rot, frame: c.frame, shown: c.shown })
    })
}

/// The two cats the list the last `mkd_build_*` on the calling thread returned draws: `out[0]` 米米莫, `out[1]` 莫莫
/// (`seat` 0: not drawn). These are the frames its `CAT` ops draw, so a host's pet targets and accessibility frames read
/// them instead of seating the cats again. Read right after a build whose input changed (the page, the cells, the
/// theme, the tone), on the build's thread; nothing in them moves with the clock. Returns how many cats are drawn (0, 1
/// or 2), or `ERR_ARG` for a NULL `out`.
///
/// # Safety
/// `out` is NULL or points to two writable `MKDBuiltCat`s.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_built_cats(out: *mut MKDBuiltCat) -> i32 {
    if out.is_null() {
        return ERR_ARG;
    }
    let cats = built_cats_c();
    // SAFETY: `out` points to two writable `MKDBuiltCat`s per the caller contract.
    unsafe { std::ptr::copy_nonoverlapping(cats.as_ptr(), out, 2) };
    cats.iter().filter(|c| c.seat != 0).count() as i32
}

/// Deterministic advance width in points shared by all replayers. 0 for invalid UTF-8.
///
/// # Safety
/// `utf8` follows [`slice_in`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_text_width(utf8: *const u8, len: usize, size_pt: f32) -> f32 {
    // SAFETY: forwarded caller contract.
    unsafe { str_in(utf8, len) }.map_or(0.0, |s| text_width(s, size_pt))
}

/// Per-scalar advance widths in points for TEXT_BOX replay: the table behind
/// [`mkd_text_width`] and Core's text layout (`'\n'` advances 0), at `size_px` (no clamp,
/// as TEXT_BOX stores its laid-out size). `weight` (`0..=3`) does not change advances today;
/// the parameter keeps the replayer call stable. `*n` is the scalar count (also on
/// `ERR_CAPACITY`, when `cap` is smaller); `ERR_ARG` for a NULL `n`, invalid UTF-8, a size
/// that is not finite and positive, or `weight > 3`.
///
/// # Safety
/// `utf8` follows [`slice_in`]; `out` (when non-NULL) is writable for `cap` floats; `n` NULL or writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_text_advances(
    utf8: *const u8,
    len: usize,
    size_px: f32,
    weight: u8,
    out: *mut f32,
    cap: usize,
    n: *mut usize,
) -> i32 {
    if n.is_null() {
        return ERR_ARG;
    }
    // SAFETY: forwarded caller contract.
    let Some(text) = (unsafe { str_in(utf8, len) }) else {
        // SAFETY: `n` is non-null and writable per contract.
        unsafe { n.write(0) };
        return ERR_ARG;
    };
    let count = text.chars().count();
    // SAFETY: `n` is non-null and writable per contract.
    unsafe { n.write(count) };
    if !size_px.is_finite() || size_px <= 0.0 || weight > 3 {
        return ERR_ARG;
    }
    if count > cap || (count > 0 && out.is_null()) {
        return ERR_CAPACITY;
    }
    for (i, ch) in text.chars().enumerate() {
        // SAFETY: `i < count <= cap`, inside the caller's writable array.
        unsafe { out.wrapping_add(i).write(char_advance(ch, size_px)) };
    }
    0
}

/// Copies the 256x256 R8 pixel-font atlas into `out_r8` (at least 65536 bytes).
///
/// # Safety
/// `out_r8` points to `cap` writable bytes.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_pixel_atlas_r8(out_r8: *mut u8, cap: usize) -> i32 {
    if out_r8.is_null() {
        return ERR_ARG;
    }
    if cap < PIXEL_ATLAS_LEN {
        return ERR_CAPACITY;
    }
    let atlas = pixel_atlas_r8();
    // SAFETY: `out_r8` holds at least PIXEL_ATLAS_LEN writable bytes and cannot overlap our static atlas.
    unsafe { std::ptr::copy_nonoverlapping(atlas.as_ptr(), out_r8, atlas.len()) };
    0
}

/// Looks up a codepoint in the pixel atlas; `found = 0` when it is not packed in the sheet.
///
/// # Safety
/// `out_glyph` is a valid writable pointer.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_lookup_pixel_glyph(codepoint: u32, out_glyph: *mut MKDPixelGlyph) -> i32 {
    if out_glyph.is_null() {
        return ERR_ARG;
    }
    let g = lookup_pixel_glyph(codepoint).unwrap_or_default();
    let out = MKDPixelGlyph {
        u_px: g.u_px,
        v_px: g.v_px,
        w_px: g.w_px,
        h_px: g.h_px,
        x_offset: g.x_offset,
        y_offset: g.y_offset,
        advance_px: g.advance_px,
        found: u8::from(g.w_px != 0 && g.u_px != u16::MAX),
    };
    // SAFETY: non-null and writable per the caller contract.
    unsafe { out_glyph.write(out) };
    0
}

/// Reference CPU raster (tests, posters, fallback bitmaps only — never live keyboard rendering).
///
/// # Safety
/// `mdl` follows [`slice_in`]; the other pointers are valid and writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_rasterize_rgba(
    mdl: *const u8,
    mdl_len: usize,
    frame: *const MKDFrameState,
    scale: f32,
    out_w: *mut u32,
    out_h: *mut u32,
    out_rgba: *mut MKDBuffer,
) -> i32 {
    if frame.is_null() || out_w.is_null() || out_h.is_null() || out_rgba.is_null() || !(scale > 0.0 && scale <= 8.0) {
        return ERR_ARG;
    }
    catch_unwind(|| {
        // SAFETY: forwarded caller contract.
        let Some(bytes) = (unsafe { slice_in(mdl, mdl_len) }) else { return ERR_ARG; };
        // SAFETY: non-null, aligned and readable per the caller contract.
        let f = frame_in(unsafe { &*frame });
        match rasterize_rgba(bytes, &f, scale) {
            Ok((w, h, rgba)) => {
                // SAFETY: non-null and writable per the caller contract.
                unsafe { out_w.write(w) };
                // SAFETY: as above.
                unsafe { out_h.write(h) };
                // SAFETY: as above.
                unsafe { out_rgba.write(buffer_out(rgba)) };
                0
            }
            Err(e) => validate_code(e),
        }
    })
    .unwrap_or(ERR_INTERNAL)
}

/// Frees a buffer returned by any `mkd_*` call and zeroes it. NULL data is accepted.
///
/// # Safety
/// `buf` is NULL or a buffer this module returned, freed once.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_free_buffer(buf: *mut MKDBuffer) {
    if buf.is_null() {
        return;
    }
    // SAFETY: non-null and valid per the caller contract.
    let b = unsafe { &mut *buf };
    if !b.data.is_null() {
        // SAFETY: data/len/cap came unmodified from `buffer_out`'s ManuallyDrop<Vec<u8>>.
        drop(unsafe { Vec::from_raw_parts(b.data, b.len, b.cap) });
    }
    *b = MKDBuffer { data: std::ptr::null_mut(), len: 0, cap: 0 };
}

#[cfg(test)]
mod built_cats_tests {
    use super::*;

    /// `mkd_built_cats` hands out the cats the last build on this thread drew, as Core recorded them while drawing.
    #[test]
    #[allow(unsafe_code)]
    fn the_cats_of_the_last_build_are_read_back() {
        let layout = LayoutState { view_w: 402.0, view_h: 297.0, bar_x: 0.0, bar_y: 33.8, bar_w: 402.0, bar_h: 46.0, ..LayoutState::default() };
        build_keyboard(ThemeSource::Builtin("current"), &layout).expect("builds");
        let core = built_cats();
        let mut out = [MKDBuiltCat::default(); 2];
        // SAFETY: two writable entries.
        let n = unsafe { mkd_built_cats(out.as_mut_ptr()) };
        assert_eq!(n, core.iter().flatten().count() as i32);
        assert_eq!(n, 2, "the built-in's perched cats sit on a phone's bar: {core:?}");
        for (c, o) in core.iter().zip(&out) {
            let c = c.expect("drawn");
            assert_eq!((o.seat, o.rot, o.frame, o.shown), (c.seat as u8, c.rot, c.frame, c.shown));
            assert_eq!(o.seat, 1, "perched");
        }
        // SAFETY: NULL is refused before it is written.
        assert_eq!(unsafe { mkd_built_cats(std::ptr::null_mut()) }, ERR_ARG);
        let hidden = LayoutState { bar_w: 0.0, bar_h: 0.0, ..layout };
        let _ = build_keyboard(ThemeSource::Builtin("glyph"), &hidden);
        // SAFETY: two writable entries.
        assert_eq!(unsafe { mkd_built_cats(out.as_mut_ptr()) }, 0, "a list with no cats forgets the last one's");
        assert_eq!(out, [MKDBuiltCat::default(); 2]);
    }
}
