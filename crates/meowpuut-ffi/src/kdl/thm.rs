//! `mkd_abi_version` and `mkd_thm_*` (`include/meowpuut.h`, Mew v2 draft: THM1 entry points), plan C2.
//! `mkd_build_thm` / `mkd_build_thm_studio` read the `layout_id` / `cells_id` that C3's `mkd_layout_*` hand out, so
//! they are exported with C3; until then an app that links against them fails at link time, not at a stub.

use std::ffi::CString;
use std::panic::catch_unwind;

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use meowpuut_kdl::builder::{compile_thm_with_font, params_from_json, CancelCheck, ThmCompileError, ThmCompileOptions, ThmFont};
use meowpuut_kdl::thm::{self, Tag, ThmIndex};

use super::{buffer_out, slice_in, str_in, MKDBuffer, ERR_ARG, ERR_CAPACITY, ERR_INTERNAL, ERR_SCRIPT, ERR_THEME_LINE};

/// `MKD_ABI_VERSION`: both apps assert it at start-up.
pub const ABI_VERSION: u32 = 2;

/// An opened THM: the host's bytes (borrowed for the handle's life) and their checked directory.
pub struct MKDThm {
    bytes: *const u8,
    len: usize,
    index: ThmIndex,
    /// The solved pages and cells of this handle (`kdl/layout.rs`); released by `mkd_release_bakes`.
    layout: std::sync::Arc<super::layout::LayoutSlot>,
}

impl MKDThm {
    /// The THM over the host's bytes.
    ///
    /// # Safety
    /// The bytes given to `mkd_thm_open` are still mapped and unchanged (the `mkd_thm_open` contract).
    #[allow(unsafe_code)]
    pub(crate) unsafe fn bytes(&self) -> &[u8] {
        // SAFETY: checked non-null with `len` bytes at open; the caller keeps them alive and immutable.
        unsafe { std::slice::from_raw_parts(self.bytes, self.len) }
    }

    pub(crate) fn index(&self) -> &ThmIndex {
        &self.index
    }

    pub(crate) fn layout_slot(&self) -> &super::layout::LayoutSlot {
        &self.layout
    }
}

/// `MKD_ABI_VERSION`.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn mkd_abi_version() -> u32 {
    ABI_VERSION
}

pub(crate) fn compile_code(e: &ThmCompileError) -> i32 {
    match e {
        ThmCompileError::Script(_) => ERR_SCRIPT,
        ThmCompileError::Build(_) => ERR_THEME_LINE,
        ThmCompileError::ParamType(_) | ThmCompileError::UnknownSound(_) | ThmCompileError::Font(_) | ThmCompileError::MotionBg(_) => ERR_ARG,
        ThmCompileError::Gate(_) | ThmCompileError::Layout { .. } => ERR_THEME_LINE,
        ThmCompileError::TooLarge { .. } | ThmCompileError::OverBudget(_) | ThmCompileError::SnapshotVersion(_) => ERR_CAPACITY,
    }
}

/// The compile failure as `{"diagnostics": [{code, message, start, end}]}` (byte offsets into the source).
pub(crate) fn diag_json(e: &ThmCompileError) -> String {
    let items: Vec<serde_json::Value> = match (e, e.failure()) {
        (ThmCompileError::Script(r), _) => r
            .diagnostics
            .iter()
            .map(|d| serde_json::json!({"code": d.code.to_string(), "message": d.message, "start": d.span.start, "end": d.span.end}))
            .collect(),
        (_, Some(f)) => {
            let mut item = serde_json::json!({"code": f.code, "message": f.message});
            if let Some(line) = f.line {
                item["line"] = line.into();
            }
            vec![item]
        }
        (_, None) => unreachable!("only a script failure has no coded line"),
    };
    serde_json::json!({ "diagnostics": items }).to_string()
}

/// One `feel` sound asset's hash and file length in bytes (`MKDThmSoundAsset`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MKDThmSoundAsset {
    /// SHA-256 digest of the sound file (`snd:<sha-256>`).
    pub sha256: [u8; 32],
    /// Length of the sound file in bytes.
    pub byte_len: u32,
}

/// One `motionBg` asset's hash and raw file bytes (`MKDThmMotionAsset`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MKDThmMotionAsset {
    /// SHA-256 digest of the `motionBg` file (`img:<sha-256>`).
    pub sha256: [u8; 32],
    /// Pointer to `len` readable bytes of the GIF or animated WebP file.
    pub bytes: *const u8,
    /// Byte length of `bytes`.
    pub len: usize,
}

/// Options for [`mkd_thm_compile_with_options`] (`MKDThmCompileOptions`).
#[repr(C)]
pub struct MKDThmCompileOptions {
    /// `sizeof(MKDThmCompileOptions)`, or [`THM_COMPILE_OPTIONS_SIZE_V1`] from a host built before `cancel`.
    pub struct_size: u32,
    /// Reserved flags; must be `0`.
    pub flags: u32,
    /// Array of `sound_count` sound assets (may be NULL when `sound_count == 0`).
    pub sounds: *const MKDThmSoundAsset,
    /// Number of entries in `sounds`.
    pub sound_count: usize,
    /// Array of `motion_bg_count` motion background files (may be NULL when `motion_bg_count == 0`).
    pub motion_bgs: *const MKDThmMotionAsset,
    /// Number of entries in `motion_bgs`.
    pub motion_bg_count: usize,
    // Everything from `cancel` on is the tail a host built before it does not have: it passes
    // `struct_size == THM_COMPILE_OPTIONS_SIZE_V1` and gets no token and no deadline.
    /// NULL, or a token from [`mkd_cancel_token_new`]: raising it stops the compile (`E-BUD-002`).
    pub cancel: *const MKDCancelToken,
    /// A wall-clock limit in ms from the compile's start, past which it stops with `E-BUD-002`; or
    /// [`THM_NO_DEADLINE`]. Only an interactive preview sets one: an install build must not be refused for running
    /// slowly on a slow or busy device, and its work is bounded by the flash gate's budget (`E-BUD-001`) anyway.
    pub deadline_ms: u32,
}

/// `MKD_THM_NO_DEADLINE`: [`MKDThmCompileOptions::deadline_ms`] for a compile that runs to its verdict unless its
/// token is raised. Core sets no wall-clock limit of its own on any compile.
pub const THM_NO_DEADLINE: u32 = 0;

/// `struct_size` of [`MKDThmCompileOptions`] before the cancel token and deadline, still accepted.
pub const THM_COMPILE_OPTIONS_SIZE_V1: usize = std::mem::offset_of!(MKDThmCompileOptions, cancel);

/// A flag the host raises from any thread to stop the compiles it was given to (`MKDCancelToken`, opaque to C).
pub struct MKDCancelToken(Arc<AtomicBool>);

/// A new, unraised cancel token. Free it with [`mkd_cancel_token_free`].
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn mkd_cancel_token_new() -> *mut MKDCancelToken {
    Box::into_raw(Box::new(MKDCancelToken(Arc::new(AtomicBool::new(false)))))
}

/// Raises the token: each compile given it stops at its next check and returns `E-BUD-002` (not judged, never passed).
/// From any thread, any number of times; NULL is ignored.
///
/// # Safety
/// `t` is NULL or a live token from [`mkd_cancel_token_new`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_cancel_token_cancel(t: *const MKDCancelToken) {
    // SAFETY: NULL or live per the caller contract.
    if let Some(t) = unsafe { t.as_ref() } {
        t.0.store(true, Ordering::Relaxed);
    }
}

/// Frees a token (NULL is fine). A compile still running with it holds its own reference to the flag.
///
/// # Safety
/// `t` is NULL or a token from [`mkd_cancel_token_new`], freed once and not used after.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_cancel_token_free(t: *mut MKDCancelToken) {
    if !t.is_null() {
        // SAFETY: came from Box::into_raw in mkd_cancel_token_new, freed once per the caller contract.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// Appends `[u32 LE count]` followed by `{ [32B sha256][u32 LE png_len][png_bytes] }` to `out`.
pub(crate) fn append_stills(out: &mut Vec<u8>, stills: &[([u8; 32], Vec<u8>)]) -> Result<(), i32> {
    let count = u32::try_from(stills.len()).map_err(|_| ERR_CAPACITY)?;
    out.extend_from_slice(&count.to_le_bytes());
    for (sha, png) in stills {
        let png_len = u32::try_from(png.len()).map_err(|_| ERR_CAPACITY)?;
        out.extend_from_slice(sha);
        out.extend_from_slice(&png_len.to_le_bytes());
        out.extend_from_slice(png);
    }
    Ok(())
}

/// # Safety
/// `opts` is NULL or readable for the `struct_size` bytes its first field announces (the whole struct, or
/// [`THM_COMPILE_OPTIONS_SIZE_V1`]); its slices and buffers follow [`slice_in`], its `cancel` is NULL or a live token.
#[allow(unsafe_code)]
unsafe fn options_in(opts: *const MKDThmCompileOptions) -> Option<ThmCompileOptions> {
    if opts.is_null() {
        return Some(ThmCompileOptions::default());
    }
    // SAFETY: `struct_size` is the first field of any readable `MKDThmCompileOptions`.
    let size = unsafe { opts.cast::<u32>().read_unaligned() } as usize;
    if size != std::mem::size_of::<MKDThmCompileOptions>() && size != THM_COMPILE_OPTIONS_SIZE_V1 {
        return None;
    }
    // An older host's shorter struct is copied into a zeroed one, never read past its end.
    // SAFETY: all-zero is a valid `MKDThmCompileOptions` (integers and raw pointers only).
    let mut o: MKDThmCompileOptions = unsafe { std::mem::zeroed() };
    // SAFETY: the host owns `size` bytes at `opts`; `o` is at least that large.
    unsafe { std::ptr::copy_nonoverlapping(opts.cast::<u8>(), (&raw mut o).cast::<u8>(), size) };
    if o.flags != 0 {
        return None;
    }
    // SAFETY: NULL or a live token per the caller contract.
    let cancel = unsafe { compile_cancel(o.cancel, o.deadline_ms) };
    // SAFETY: forwarded caller contract for `sounds`.
    let sounds_raw = unsafe { slice_in(o.sounds, o.sound_count) }?;
    // SAFETY: forwarded caller contract for `motion_bgs`.
    let motions_raw = unsafe { slice_in(o.motion_bgs, o.motion_bg_count) }?;
    let sounds = sounds_raw.iter().map(|s| (s.sha256, s.byte_len)).collect();
    let mut motion_bg_files = Vec::with_capacity(motions_raw.len());
    for m in motions_raw {
        // SAFETY: forwarded caller contract for each motion asset's bytes.
        let bytes = unsafe { slice_in(m.bytes, m.len) }?;
        motion_bg_files.push((m.sha256, bytes.to_vec()));
    }
    Some(ThmCompileOptions { cancel, sounds, motion_bg_files, ..ThmCompileOptions::default() })
}

/// # Safety
/// `face` and `extra_cps` follow [`slice_in`].
#[allow(unsafe_code)]
unsafe fn font_in(
    face: *const u8,
    face_len: usize,
    face_index: u32,
    flags: u32,
    extra_cps: *const u32,
    extra_len: usize,
) -> Option<ThmFont> {
    // SAFETY: forwarded caller contract.
    let face = unsafe { slice_in(face, face_len) }?;
    // SAFETY: forwarded caller contract.
    let extra = unsafe { slice_in(extra_cps, extra_len) }?;
    if face.is_empty() || flags & !3 != 0 {
        return None;
    }
    Some(ThmFont {
        face: face.to_vec(),
        face_index,
        legends: flags & 1 != 0,
        candidates: flags & 2 != 0,
        extra: extra.iter().copied().collect(),
    })
}

/// Compiles `@meow 8.0 for keyboard.theme` source and JSON params into a `THM1` (main app only). On failure
/// `*diag_json` (when not NULL) is a NUL-terminated JSON report; free it with `mpl_free_json`.
///
/// # Safety
/// Byte pointers follow `slice_in`; `out_thm` is valid; `diag_json`/`diag_len` are NULL or valid.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_thm_compile(
    meow_src: *const u8,
    src_len: usize,
    params_json: *const u8,
    params_len: usize,
    out_thm: *mut MKDBuffer,
    diag_json_out: *mut *mut u8,
    diag_len: *mut usize,
) -> i32 {
    catch_unwind(|| {
        // SAFETY: forwarded caller contract.
        unsafe {
            compile_into(
                meow_src,
                src_len,
                params_json,
                params_len,
                ThmCompileOptions::default(),
                None,
                out_thm,
                null_mut(),
                null_mut(),
                diag_json_out,
                diag_len,
            )
        }
    })
    .unwrap_or(ERR_INTERNAL)
}

/// `mkd_thm_compile` for a theme set in its own type: `face` is the font file (`face_len` bytes; `face_index` picks
/// a face of a collection), cut to the keyboard's characters into the THM's `FONT` section. `flags`: bit0 key legends
/// in it, bit1 candidate words in it. `extra_cps` are `extra_len` further codepoints to cut (the commonest candidate
/// characters). `*out_missing` (NULL is fine) gets the codepoints the font lacks as little-endian `u32`s: a run
/// holding one is drawn in the system's type. Free `out_thm` and `out_missing` with `mkd_free_buffer`.
///
/// # Safety
/// Byte pointers follow `slice_in` (`extra_cps` points to `extra_len` `u32`s); the out-pointers are valid or NULL
/// where said.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_thm_compile_font(
    meow_src: *const u8,
    src_len: usize,
    params_json: *const u8,
    params_len: usize,
    face: *const u8,
    face_len: usize,
    face_index: u32,
    flags: u32,
    extra_cps: *const u32,
    extra_len: usize,
    out_thm: *mut MKDBuffer,
    out_missing: *mut MKDBuffer,
    diag_json_out: *mut *mut u8,
    diag_len: *mut usize,
) -> i32 {
    catch_unwind(|| {
        // SAFETY: forwarded caller contract.
        let Some(font) = (unsafe { font_in(face, face_len, face_index, flags, extra_cps, extra_len) }) else {
            return ERR_ARG;
        };
        // SAFETY: forwarded caller contract.
        unsafe {
            compile_into(
                meow_src,
                src_len,
                params_json,
                params_len,
                ThmCompileOptions::default(),
                Some(&font),
                out_thm,
                out_missing,
                null_mut(),
                diag_json_out,
                diag_len,
            )
        }
    })
    .unwrap_or(ERR_INTERNAL)
}

/// The compile's way out, as the host asked for it (the C options and the JNI entry): its `token`, and a wall-clock
/// limit `deadline_ms` from now unless it is [`THM_NO_DEADLINE`]. `None` when it asked for neither.
///
/// # Safety
/// `token` is NULL or a live token from [`mkd_cancel_token_new`].
#[allow(unsafe_code)]
pub(crate) unsafe fn compile_cancel(token: *const MKDCancelToken, deadline_ms: u32) -> Option<CancelCheck> {
    // SAFETY: NULL or live per the caller contract; the compile keeps its own reference to the flag.
    let flag = unsafe { token.as_ref() }.map(|t| Arc::clone(&t.0));
    cancel_check(flag, std::num::NonZeroU32::new(deadline_ms))
}

#[cfg(not(target_arch = "wasm32"))]
fn cancel_check(flag: Option<Arc<AtomicBool>>, limit_ms: Option<std::num::NonZeroU32>) -> Option<CancelCheck> {
    cancel_check_from(flag, limit_ms, std::time::Instant::now())
}

/// [`cancel_check`] for a compile that started at `start`.
#[cfg(not(target_arch = "wasm32"))]
fn cancel_check_from(flag: Option<Arc<AtomicBool>>, limit_ms: Option<std::num::NonZeroU32>, start: std::time::Instant) -> Option<CancelCheck> {
    let deadline = limit_ms.map(|ms| start + std::time::Duration::from_millis(ms.get().into()));
    if flag.is_none() && deadline.is_none() {
        return None;
    }
    Some(CancelCheck(Arc::new(move || {
        flag.as_ref().is_some_and(|t| t.load(Ordering::Relaxed)) || deadline.is_some_and(|d| std::time::Instant::now() >= d)
    })))
}

/// wasm32 has no `Instant`, so no limit is kept there (the web build checks the page's `performance.now` itself).
#[cfg(target_arch = "wasm32")]
fn cancel_check(flag: Option<Arc<AtomicBool>>, _limit_ms: Option<std::num::NonZeroU32>) -> Option<CancelCheck> {
    flag.map(|t| CancelCheck(Arc::new(move || t.load(Ordering::Relaxed))))
}

/// `mkd_thm_compile` with optional sound sizes, `motionBg` files (for the flicker gate and rest still PNGs), and
/// optional font subsetting (`face` NULL with `face_len == 0` compiles without a custom font). When `out_stills` is
/// non-NULL, receives `[u32 LE count]` followed by `{ [32B sha256][u32 LE png_len][png_bytes] }`. Free `out_thm`,
/// `out_missing`, and `out_stills` with `mkd_free_buffer`. A compile stopped by the options' token or deadline returns
/// `ERR_THEME_LINE` with `E-BUD-002` in `diag_json`: not judged, never a pass. Without options, or with neither set, the
/// compile has no wall-clock limit.
///
/// # Safety
/// Byte pointers and `opts` follow [`slice_in`] / [`MKDThmCompileOptions`]; the out-pointers are valid or NULL where
/// allowed.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "C" fn mkd_thm_compile_with_options(
    meow_src: *const u8,
    src_len: usize,
    params_json: *const u8,
    params_len: usize,
    opts: *const MKDThmCompileOptions,
    face: *const u8,
    face_len: usize,
    face_index: u32,
    font_flags: u32,
    extra_cps: *const u32,
    extra_len: usize,
    out_thm: *mut MKDBuffer,
    out_missing: *mut MKDBuffer,
    out_stills: *mut MKDBuffer,
    diag_json_out: *mut *mut u8,
    diag_len: *mut usize,
) -> i32 {
    catch_unwind(|| {
        // SAFETY: forwarded caller contract.
        let Some(thm_opts) = (unsafe { options_in(opts) }) else { return ERR_ARG };
        let font = if face.is_null() && face_len == 0 {
            None
        } else {
            // SAFETY: forwarded caller contract.
            let Some(f) = (unsafe { font_in(face, face_len, face_index, font_flags, extra_cps, extra_len) }) else {
                return ERR_ARG;
            };
            Some(f)
        };
        // SAFETY: forwarded caller contract.
        unsafe {
            compile_into(
                meow_src,
                src_len,
                params_json,
                params_len,
                thm_opts,
                font.as_ref(),
                out_thm,
                out_missing,
                out_stills,
                diag_json_out,
                diag_len,
            )
        }
    })
    .unwrap_or(ERR_INTERNAL)
}

/// The compile all three entries share.
///
/// # Safety
/// As [`mkd_thm_compile`]; `out_missing` and `out_stills` are NULL or writable.
#[allow(unsafe_code, clippy::too_many_arguments)]
unsafe fn compile_into(
    meow_src: *const u8,
    src_len: usize,
    params_json: *const u8,
    params_len: usize,
    opts: ThmCompileOptions,
    font: Option<&ThmFont>,
    out_thm: *mut MKDBuffer,
    out_missing: *mut MKDBuffer,
    out_stills: *mut MKDBuffer,
    diag_json_out: *mut *mut u8,
    diag_len: *mut usize,
) -> i32 {
    if out_thm.is_null() {
        return ERR_ARG;
    }
    // SAFETY: forwarded caller contract.
    let Some(src) = (unsafe { str_in(meow_src, src_len) }) else { return ERR_ARG };
    // SAFETY: forwarded caller contract.
    let Some(params) = (unsafe { slice_in(params_json, params_len) }).and_then(params_from_json) else { return ERR_ARG };
    match compile_thm_with_font(src, &params, opts, font) {
        Ok(c) => {
            if !out_stills.is_null() {
                let mut packed = Vec::new();
                if let Err(code) = append_stills(&mut packed, &c.stills) {
                    return code;
                }
                // SAFETY: writable per the caller contract.
                unsafe { out_stills.write(buffer_out(packed)) };
            }
            if !out_missing.is_null() {
                let list: Vec<u8> = c.font_missing.iter().flat_map(|cp| cp.to_le_bytes()).collect();
                // SAFETY: writable per the caller contract.
                unsafe { out_missing.write(buffer_out(list)) };
            }
            // SAFETY: non-null and writable per the caller contract.
            unsafe { out_thm.write(buffer_out(c.bytes)) };
            0
        }
        Err(e) => {
            if !diag_json_out.is_null() {
                let text = diag_json(&e);
                let len = text.len();
                let raw = CString::new(text).expect("JSON has no NUL").into_raw().cast::<u8>();
                // SAFETY: writable per the caller contract.
                unsafe { diag_json_out.write(raw) };
                if !diag_len.is_null() {
                    // SAFETY: as above.
                    unsafe { diag_len.write(len) };
                }
            }
            compile_code(&e)
        }
    }
}

/// Checks a whole THM: 0, `MKD_E_THM_FORMAT` or `MKD_E_THM_VERSION`.
///
/// # Safety
/// `thm` points to `len` readable bytes.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_thm_verify(thm_bytes: *const u8, len: usize) -> i32 {
    catch_unwind(|| {
        // SAFETY: forwarded caller contract.
        let Some(bytes) = (unsafe { slice_in(thm_bytes, len) }) else { return ERR_ARG };
        thm::index(bytes).map_or_else(|e| e.code(), |_| 0)
    })
    .unwrap_or(ERR_INTERNAL)
}

/// Opens a THM over the host's mapping (borrowed until `mkd_thm_close`). NULL on failure, with `*err` set.
///
/// # Safety
/// `thm` points to `len` readable bytes that stay mapped and unchanged until the handle is closed; `err` is NULL or
/// writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_thm_open(thm_bytes: *const u8, len: usize, err: *mut i32) -> *mut MKDThm {
    let result = catch_unwind(|| {
        // SAFETY: forwarded caller contract.
        let bytes = (unsafe { slice_in(thm_bytes, len) }).filter(|b| !b.is_empty()).ok_or(ERR_ARG)?;
        let index = thm::index(bytes).map_err(|e| e.code())?;
        Ok::<_, i32>(Box::into_raw(Box::new(MKDThm { bytes: thm_bytes, len, index, layout: super::layout::new_slot() })))
    })
    .unwrap_or(Err(ERR_INTERNAL));
    let (handle, code) = match result {
        Ok(h) => (h, 0),
        Err(code) => (std::ptr::null_mut(), code),
    };
    if !err.is_null() {
        // SAFETY: writable per the caller contract.
        unsafe { err.write(code) };
    }
    handle
}

/// Closes a handle from `mkd_thm_open` (NULL is fine). The decoded model stays cached until `mkd_release_bakes`.
///
/// # Safety
/// `h` is NULL or an open handle, closed once.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_thm_close(h: *mut MKDThm) {
    if !h.is_null() {
        // SAFETY: came from Box::into_raw in mkd_thm_open, closed once per the caller contract.
        drop(unsafe { Box::from_raw(h) });
    }
}

/// A host-visible section (`HINT`, `FEEL`, `ASST`, `FONT`, `SHDR`, `DIAG`) of an open THM, checked at open. 0, or
/// -1 when absent (or a Core-only section).
///
/// # Safety
/// `h` is an open handle; `tag` points to 4 bytes; the out-pointers are writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_thm_section(
    h: *const MKDThm,
    tag: *const u8,
    out: *mut *const u8,
    out_len: *mut usize,
    out_version: *mut u16,
) -> i32 {
    if h.is_null() || out.is_null() || out_len.is_null() || out_version.is_null() {
        return ERR_ARG;
    }
    // SAFETY: forwarded caller contract (4 readable bytes).
    let Some(tag) = (unsafe { slice_in(tag, 4) }) else { return ERR_ARG };
    let tag = Tag(tag.try_into().expect("4 bytes"));
    if matches!(tag, Tag::MODL | Tag::LAYO | Tag::PRMS) {
        return -1;
    }
    // SAFETY: an open handle per the caller contract.
    let h = unsafe { &*h };
    let Some(s) = h.index().find(tag) else { return -1 };
    // SAFETY: the handle's bytes are alive per the open contract.
    let bytes = unsafe { h.bytes() };
    let section = &bytes[s.offset as usize..(s.offset + s.len) as usize];
    // SAFETY: the out-pointers are writable per the caller contract.
    unsafe { out.write(section.as_ptr()) };
    // SAFETY: as above.
    unsafe { out_len.write(section.len()) };
    // SAFETY: as above.
    unsafe { out_version.write(s.version) };
    0
}

/// The static snapshot (an `MDL1` list of version ≤ 2: the theme's colours on the default grid), light or dark.
/// Works on a THM `mkd_thm_open` refused with `MKD_E_THM_VERSION`: only the container is checked. `*out` points into
/// the host's bytes. 0; -1 when the THM carries none (use the built-in default); `MKD_E_THM_FORMAT` when the file is
/// damaged.
///
/// # Safety
/// `thm` points to `len` readable bytes; `out` and `out_len` are writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_thm_snapshot(thm_bytes: *const u8, len: usize, dark: u8, out: *mut *const u8, out_len: *mut usize) -> i32 {
    catch_unwind(|| {
        if out.is_null() || out_len.is_null() {
            return ERR_ARG;
        }
        // SAFETY: forwarded caller contract.
        let Some(bytes) = (unsafe { slice_in(thm_bytes, len) }) else { return ERR_ARG };
        match thm::snapshot(bytes, dark != 0) {
            Ok(Some(list)) => {
                // SAFETY: writable per the caller contract.
                unsafe { out.write(list.as_ptr()) };
                // SAFETY: as above.
                unsafe { out_len.write(list.len()) };
                0
            }
            Ok(None) => -1,
            Err(e) => e.code(),
        }
    })
    .unwrap_or(ERR_INTERNAL)
}

/// The boxes (`view_w`, `view_h` in pt) a built THM had no precompiled views for, oldest first, each once; empties the
/// list (at most 16). `out_wh` takes `2 × cap` floats; `*out_count` is how many boxes were written. Hand them to the
/// main app, which passes them to its next compile as extra boxes.
///
/// # Safety
/// `out_wh` points to `2 * cap` writable floats (NULL with cap 0 is fine); `out_count` is writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_thm_take_view_misses(out_wh: *mut f32, cap: usize, out_count: *mut usize) -> i32 {
    catch_unwind(|| {
        if out_count.is_null() || (out_wh.is_null() && cap > 0) {
            return ERR_ARG;
        }
        let misses = meowpuut_kdl::builder::take_view_misses();
        let n = misses.len().min(cap);
        for (i, (w, h)) in misses.iter().take(n).enumerate() {
            // SAFETY: `2 * cap` floats are writable and `i < cap`.
            unsafe { out_wh.wrapping_add(2 * i).write(*w) };
            // SAFETY: as above.
            unsafe { out_wh.wrapping_add(2 * i + 1).write(*h) };
        }
        // SAFETY: writable per the caller contract.
        unsafe { out_count.write(n) };
        0
    })
    .unwrap_or(ERR_INTERNAL)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::num::NonZeroU32;
    use std::time::{Duration, Instant};

    #[test]
    fn no_token_and_no_deadline_is_no_check_at_all() {
        // An install build must never be stopped by the clock: nothing for the gate to poll.
        assert!(cancel_check_from(None, None, Instant::now() - Duration::from_secs(3600)).is_none());
    }

    #[test]
    fn a_token_alone_never_runs_out_of_time() {
        let flag = Arc::new(AtomicBool::new(false));
        let check = cancel_check_from(Some(Arc::clone(&flag)), None, Instant::now() - Duration::from_secs(3600)).expect("token check");
        assert!(!(check.0)());
        flag.store(true, Ordering::Relaxed);
        assert!((check.0)());
    }

    fn options(cancel: *const MKDCancelToken, deadline_ms: u32) -> MKDThmCompileOptions {
        MKDThmCompileOptions {
            struct_size: std::mem::size_of::<MKDThmCompileOptions>() as u32,
            flags: 0,
            sounds: std::ptr::null(),
            sound_count: 0,
            motion_bgs: std::ptr::null(),
            motion_bg_count: 0,
            cancel,
            deadline_ms,
        }
    }

    #[test]
    #[allow(unsafe_code)]
    fn only_a_deadline_the_host_set_reaches_the_compile() {
        // SAFETY: a whole, readable struct with no slices and no token.
        let none = unsafe { options_in(&options(std::ptr::null(), THM_NO_DEADLINE)) }.expect("options");
        assert!(none.cancel.is_none());
        // SAFETY: as above.
        let set = unsafe { options_in(&options(std::ptr::null(), 5000)) }.expect("options");
        assert!(set.cancel.is_some());
        // An older host's 40 bytes, with the tail it does not have filled with what a deadline would be: never read.
        let mut v1 = options(std::ptr::null(), 1);
        v1.struct_size = THM_COMPILE_OPTIONS_SIZE_V1 as u32;
        // SAFETY: readable for more than the `struct_size` bytes it announces.
        let old = unsafe { options_in(&v1) }.expect("v1 options");
        assert!(old.cancel.is_none());
        // NULL options: no limit either.
        // SAFETY: NULL is allowed.
        assert!(unsafe { options_in(std::ptr::null()) }.expect("null options").cancel.is_none());
    }

    #[test]
    fn a_deadline_stops_only_once_passed() {
        let limit = NonZeroU32::new(1000);
        let passed = cancel_check_from(None, limit, Instant::now() - Duration::from_secs(2)).expect("deadline check");
        assert!((passed.0)());
        let ahead = cancel_check_from(None, NonZeroU32::new(u32::MAX), Instant::now()).expect("deadline check");
        assert!(!(ahead.0)());
    }
}
