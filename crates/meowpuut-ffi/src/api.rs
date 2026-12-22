//! Exported `mpn_*` functions (see `include/meowpuut.h`).
//!
//! Every function tolerates NULL handles. Functions taking pointers are
//! `unsafe` for the caller: handles must come from the matching `*_create`
//! and must not be used after `*_destroy`.
//!
//! # Examples
//!
//! ```
//! use meowpuut_ffi::*;
//! use std::ffi::CStr;
//! let tsv = "MEOWPUUT-PINYIN-1\nmen\tmen5\t們\t们\t5000\nwo\two3\t我\t我\t5000\n# context\n我們\t9000\n";
//! # #[allow(unsafe_code)]
//! // SAFETY: valid pointers from live Rust values; handles destroyed once.
//! unsafe {
//!     let lex = mpn_lexicon_create(tsv.as_ptr().cast(), tsv.len());
//!     let s = mpn_session_create(lex);
//!     assert_eq!(mpn_predict(s, c"我".as_ptr(), 4), 1);
//!     assert_eq!(CStr::from_ptr(mpn_prediction(s, 0)).to_str(), Ok("們"));
//!     mpn_set_simplified(s, 1);
//!     mpn_predict(s, c"我".as_ptr(), 4);
//!     assert_eq!(CStr::from_ptr(mpn_prediction(s, 0)).to_str(), Ok("们"));
//!     assert_eq!(mpn_key(std::ptr::null_mut(), 'a' as i32), 0);
//!     mpn_session_destroy(s);
//!     mpn_lexicon_destroy(lex);
//! }
//! ```
//!
//! Runtime mode switching across Pinyin26, NineKey, Shuangpin, Cangjie, and Sucheng:
//!
//! ```
//! use meowpuut_ffi::*;
//! let py = "MEOWPUUT-PINYIN-1\nni\tni3\t你\t你\t5000\n";
//! let cj = "MEOWPUUT-CANGJIE-1\na\t日\t日\t7000\nab\t明\t明\t6000\n";
//! # #[allow(unsafe_code)]
//! // SAFETY: valid pointers from live Rust values; handles destroyed once.
//! unsafe {
//!     assert_eq!(mpn_session_mode(std::ptr::null()), -1);
//!     let lex = mpn_lexicon_create(py.as_ptr().cast(), py.len());
//!     let cj_lex = mpn_cangjie_lexicon_create(cj.as_ptr().cast(), cj.len());
//!     let s = mpn_session_create(lex);
//!     assert_eq!(mpn_session_mode(s), 0);
//!     assert_eq!(mpn_cangjie_set_mode(s, 1), 0);
//!     assert_eq!(mpn_session_switch_nine_key(s), 1);
//!     assert_eq!(mpn_session_mode(s), 2);
//!     assert_eq!(mpn_session_switch_shuangpin(s, 1), 1);
//!     assert_eq!(mpn_session_mode(s), 3);
//!     assert_eq!(mpn_session_switch_cangjie(s, cj_lex, 0), 1);
//!     assert_eq!(mpn_session_mode(s), 4);
//!     assert_eq!(mpn_cangjie_set_mode(s, 1), 1);
//!     assert_eq!(mpn_session_mode(s), 5);
//!     assert_eq!(mpn_cangjie_set_mode(s, 2), 1);
//!     assert_eq!(mpn_session_mode(s), 6);
//!     assert_eq!(mpn_cangjie_set_mode(s, 99), 0);
//!     assert_eq!(mpn_session_switch_phonetic(s), 1);
//!     assert_eq!(mpn_session_mode(s), 0);
//!     mpn_session_destroy(s);
//!     mpn_cangjie_lexicon_destroy(cj_lex);
//!     mpn_lexicon_destroy(lex);
//! }
//! ```

use std::ffi::{c_char, c_int, c_void};
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use meowpuut_core::assoc::Assoc;
use meowpuut_core::cangjie::{CangjieTable, ShapeMode, SuchengRankMode};
use meowpuut_core::english::English;
use meowpuut_core::image::ImageOwner;
use meowpuut_core::nlm::Nlm;
use meowpuut_core::pairs::Pairs;
use meowpuut_core::shuangpin::{ShuangpinKeymap, ShuangpinPreset};
use meowpuut_core::trigrams::Trigrams;
use meowpuut_core::{Lexicon, Session};

use crate::{arg_str, session_mut, session_ref, MPNCangjieLexicon, MPNLexicon, MPNSession, EMPTY};

/// Mirrors `MPNCandidateInfo` in the C header (32 bytes, no padding).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MPNCandidateInfo {
    /// `MPNCandidateKind`.
    pub kind: u32,
    /// `MPNCandidateScoreKind`.
    pub score_kind: u32,
    /// Raw input bytes consumed by selecting the candidate.
    pub consumed_bytes: u64,
    /// First raw input byte retained after selection.
    pub remaining_offset_bytes: u64,
    /// Generation score (not a probability).
    pub score: f64,
}

/// Parses a `MIMO-BIN-1` binary image or UTF-8 TSV lexicon; returns NULL for NULL/empty/invalid data.
///
/// # Safety
/// `data` must be NULL or valid for reads of `size` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_lexicon_create(data: *const c_char, size: usize) -> *mut MPNLexicon {
    if data.is_null() || size == 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: caller guarantees `size` readable bytes at non-null `data`.
    let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size) };
    let loaded = std::panic::catch_unwind(|| Lexicon::load_bytes(bytes)).ok().flatten();
    match loaded {
        Some(lexicon) => Box::into_raw(Box::new(MPNLexicon { value: Arc::new(lexicon) })),
        None => std::ptr::null_mut(),
    }
}

/// Loads either the Pinyin (`pinyin != 0`) or Zhuyin (`pinyin == 0`) lexicon slice
/// from a mapped `MIMO-BASE-1` (`mimo_base.bin`) container; returns NULL on failure.
///
/// # Safety
/// `data` must be NULL or valid for reads of `size` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_lexicon_create_from_base(
    data: *const c_char,
    size: usize,
    pinyin: c_int,
) -> *mut MPNLexicon {
    if data.is_null() || size == 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: caller guarantees `size` readable bytes at non-null `data`.
    let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size) };
    let loaded = std::panic::catch_unwind(|| Lexicon::load_from_base(bytes, pinyin != 0))
        .ok()
        .flatten();
    match loaded {
        Some(lexicon) => Box::into_raw(Box::new(MPNLexicon { value: Arc::new(lexicon) })),
        None => std::ptr::null_mut(),
    }
}

/// Called once with its context when the engine no longer reads the bytes
/// passed to `mpn_lexicon_create_from_base_in_place`.
pub type MPNReleaseFn = Option<unsafe extern "C" fn(context: *mut c_void)>;

/// Calls the release callback when dropped, which happens when the last
/// `Arc<Lexicon>` holding the in-place bytes goes away (or a load fails).
struct Release {
    release: MPNReleaseFn,
    context: *mut c_void,
}

// SAFETY: the header requires the release callback to accept a call from any
// thread; the context pointer is only handed back to it, never dereferenced.
#[allow(unsafe_code)]
unsafe impl Send for Release {}
// SAFETY: as above; `Release` has no methods that use the pointer through `&self`.
#[allow(unsafe_code)]
unsafe impl Sync for Release {}

impl Drop for Release {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        if let Some(release) = self.release {
            // SAFETY: the caller's function and context, called exactly once (drop runs once).
            unsafe { release(self.context) };
        }
    }
}

/// Loads Pinyin (`pinyin != 0`) or Zhuyin from a `MIMO-BASE-1` container
/// without copying it: the lexicon reads `data` in place. Returns NULL on failure.
///
/// The engine takes the bytes over on every call: `release(context)` runs
/// exactly once, when the lexicon handle and every session created from it
/// are destroyed, or before this function returns NULL. `release` may be NULL.
///
/// # Safety
/// `data` must be NULL or valid for reads of `size` bytes, and stay valid and
/// unchanged until `release(context)` is called (with a NULL `release`: until
/// the lexicon and all its sessions are destroyed). `release` must be safe to
/// call from any thread.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_lexicon_create_from_base_in_place(
    data: *const c_char,
    size: usize,
    pinyin: c_int,
    release: MPNReleaseFn,
    context: *mut c_void,
) -> *mut MPNLexicon {
    let guard = Release { release, context };
    if data.is_null() || size == 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: the caller keeps `size` bytes at `data` valid and unchanged until
    // `release` runs. `guard` is stored in the lexicon as its owner, so release
    // runs only after the last reference to these bytes is dropped.
    let bytes: &'static [u8] = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size) };
    let owner = ImageOwner::new(Arc::new(guard));
    let loaded = std::panic::catch_unwind(AssertUnwindSafe(|| Lexicon::from_base_in_place(bytes, pinyin != 0, Some(owner))))
        .ok()
        .flatten();
    match loaded {
        Some(lexicon) => Box::into_raw(Box::new(MPNLexicon { value: Arc::new(lexicon) })),
        None => std::ptr::null_mut(),
    }
}

/// Shared in-place attachment helper for optional lexicon tables.
#[allow(unsafe_code)]
unsafe fn attach_lexicon_table<F>(
    lexicon: *mut MPNLexicon,
    data: *const c_char,
    size: usize,
    release: MPNReleaseFn,
    context: *mut c_void,
    require_pinyin: bool,
    attach: F,
) -> c_int
where
    F: FnOnce(&mut Lexicon, &'static [u8], ImageOwner) -> bool,
{
    let guard = Release { release, context };
    // SAFETY: NULL or a live handle per the contract.
    let Some(handle) = (unsafe { lexicon.as_mut() }) else { return 0 };
    let Some(lex) = Arc::get_mut(&mut handle.value) else { return 0 };
    if data.is_null() || size == 0 || (require_pinyin && !lex.pinyin) {
        return 0;
    }
    // SAFETY: the caller keeps `size` bytes at `data` valid and unchanged until
    // `release` runs; `guard` is stored with the table, so release runs only
    // after the last reference to these bytes is dropped.
    let bytes: &'static [u8] = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size) };
    let owner = ImageOwner::new(Arc::new(guard));
    if std::panic::catch_unwind(AssertUnwindSafe(|| attach(lex, bytes, owner))).unwrap_or(false) { 1 } else { 0 }
}

/// Attaches a word-pair table (`mimo_pairs.bin`) to `lexicon`, read in place.
/// Returns 1 when attached; 0 when `data` is not a MIMO-PAIR-1 image for this
/// lexicon (different word list or corrupt) or sessions already use `lexicon`.
///
/// # Safety
/// `lexicon` must be NULL or a live handle; `data` must be NULL or valid for
/// reads of `size` bytes and stay valid and unchanged until `release(context)`
/// is called. `release` must be safe to call from any thread.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_lexicon_attach_pairs(
    lexicon: *mut MPNLexicon,
    data: *const c_char,
    size: usize,
    release: MPNReleaseFn,
    context: *mut c_void,
) -> c_int {
    // SAFETY: caller upholds the pointer/lifetime contract documented above.
    unsafe {
        attach_lexicon_table(lexicon, data, size, release, context, false, |lex, bytes, owner| {
            if lex.nano().is_some() {
                return true; // MeowNano subsumes legacy pairs; release runs cleanly on drop
            }
            let Some(pairs) = Pairs::in_place(bytes, &lex.index().word_ids, Some(owner)) else {
                return false;
            };
            lex.set_pairs(pairs);
            true
        })
    }
}

/// Attaches a Stage-2 bridge-trigram / skip-1 table (`mimo_trigrams.bin`) to
/// `lexicon`, read in place. Returns 1 when attached; 0 when `data` is not a
/// MIMO-TRI-1 image for this lexicon or sessions already use `lexicon`.
///
/// # Safety
/// As `mpn_lexicon_attach_pairs`.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_lexicon_attach_trigrams(
    lexicon: *mut MPNLexicon,
    data: *const c_char,
    size: usize,
    release: MPNReleaseFn,
    context: *mut c_void,
) -> c_int {
    // SAFETY: caller upholds the pointer/lifetime contract documented above.
    unsafe {
        attach_lexicon_table(lexicon, data, size, release, context, false, |lex, bytes, owner| {
            if lex.nano().is_some() {
                return true; // MeowNano subsumes legacy trigrams
            }
            let Some(trigrams) = Trigrams::in_place(bytes, &lex.index().word_ids, Some(owner)) else {
                return false;
            };
            lex.set_trigrams(trigrams);
            true
        })
    }
}

/// Attaches a Stage-2B INT8 self-normalizing neural reranker (`mimo_nlm.bin`) to
/// `lexicon`, read in place (`heap_bytes() == 0`). Returns 1 when attached; 0 when
/// `data` is not a valid MIMO-NLM-1 image or sessions already use `lexicon`.
///
/// # Safety
/// As `mpn_lexicon_attach_pairs`.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_lexicon_attach_nlm(
    lexicon: *mut MPNLexicon,
    data: *const c_char,
    size: usize,
    release: MPNReleaseFn,
    context: *mut c_void,
) -> c_int {
    // SAFETY: caller upholds the pointer/lifetime contract documented above.
    unsafe {
        attach_lexicon_table(lexicon, data, size, release, context, false, |lex, bytes, owner| {
            if lex.nano().is_some() {
                if bytes.starts_with(b"MEOWDLTA-V1\0") {
                    return lex.attach_hot_delta(bytes);
                }
                return true; // MeowNano already includes INT4 neural core
            }
            let Some(nlm) = Nlm::in_place(bytes, Some(owner)) else {
                return false;
            };
            lex.set_nlm(nlm);
            true
        })
    }
}

/// Attaches a script-aware cross-word association table (`mimo_assoc.bin`) to
/// `lexicon`, read in place. Returns 1 when attached; 0 when `data` is not a
/// MIMO-ASC-1 image or sessions already use `lexicon`.
///
/// # Safety
/// As `mpn_lexicon_attach_pairs`.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_lexicon_attach_assoc(
    lexicon: *mut MPNLexicon,
    data: *const c_char,
    size: usize,
    release: MPNReleaseFn,
    context: *mut c_void,
) -> c_int {
    // SAFETY: caller upholds the pointer/lifetime contract documented above.
    unsafe {
        attach_lexicon_table(lexicon, data, size, release, context, false, |lex, bytes, owner| {
            if lex.nano().is_some() {
                return true; // MeowNano neural core + Emoji triggers subsume 6 MB static assoc
            }
            let Some(assoc) = Assoc::in_place(bytes, Some(owner)) else {
                return false;
            };
            lex.set_assoc(assoc);
            true
        })
    }
}

/// Stacks a weekly `MEOWDLTA-V1` Hot-Delta or on-device User-PREJT layer onto a `MeowNano` lexicon.
///
/// # Safety
/// As `mpn_lexicon_attach_pairs`.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_lexicon_attach_hot_delta(
    lexicon: *mut MPNLexicon,
    data: *const c_char,
    size: usize,
    release: MPNReleaseFn,
    context: *mut c_void,
) -> c_int {
    // SAFETY: forwarded caller contract.
    unsafe {
        attach_lexicon_table(lexicon, data, size, release, context, false, |lex, bytes, _owner| {
            lex.attach_hot_delta(bytes)
        })
    }
}

/// Attaches the English lexicon (`mimo_en.bin`) to a pinyin `lexicon`, read in
/// place: English words beyond mimo-latin inside pinyin and nine-key typing.
/// Returns 1 when attached; 0 when `data` is not a MIMO-EN-1 image, the lexicon
/// is not pinyin, or sessions already use the lexicon.
///
/// Ownership as for `mpn_lexicon_attach_pairs`. The same mapped bytes may also
/// be opened with `mpn_english_open(data, size, 0)` for the English keyboard.
///
/// # Safety
/// As `mpn_lexicon_attach_pairs`.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_lexicon_attach_english(
    lexicon: *mut MPNLexicon,
    data: *const c_char,
    size: usize,
    release: MPNReleaseFn,
    context: *mut c_void,
) -> c_int {
    // SAFETY: caller upholds the pointer/lifetime contract documented above.
    unsafe {
        attach_lexicon_table(lexicon, data, size, release, context, true, |lex, bytes, owner| {
            let Some(english) = English::in_place(bytes, Some(owner)) else {
                return false;
            };
            lex.set_english(english);
            true
        })
    }
}

/// Releases a lexicon handle (sessions keep their own reference).
///
/// # Safety
/// `lexicon` must be NULL or a live handle, destroyed at most once.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_lexicon_destroy(lexicon: *mut MPNLexicon) {
    if !lexicon.is_null() {
        // SAFETY: allocated by `Box::into_raw` in `mpn_lexicon_create`, freed once.
        drop(unsafe { Box::from_raw(lexicon) });
    }
}

/// Heap bytes held by a lexicon (0 for NULL); for memory diagnostics.
///
/// # Safety
/// `lexicon` must be NULL or a live handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_lexicon_heap_bytes(lexicon: *const MPNLexicon) -> usize {
    // SAFETY: NULL or a live handle per the contract.
    unsafe { lexicon.as_ref() }.map_or(0, |l| l.value.heap_bytes())
}

/// Creates a session over a lexicon; NULL for a NULL lexicon.
///
/// # Safety
/// `lexicon` must be NULL or a live handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_session_create(lexicon: *const MPNLexicon) -> *mut MPNSession {
    // SAFETY: NULL or a live handle per the contract.
    match unsafe { lexicon.as_ref() } {
        Some(l) => Box::into_raw(Box::new(MPNSession::new(Arc::clone(&l.value)))),
        None => std::ptr::null_mut(),
    }
}

/// Creates a nine-key session on a Pinyin lexicon, or returns NULL.
///
/// # Safety
/// `lexicon` must be NULL or a live handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_nine_key_session_create(lexicon: *const MPNLexicon) -> *mut MPNSession {
    // SAFETY: NULL or a live handle per the contract.
    unsafe { lexicon.as_ref() }
        .and_then(|l| {
            Session::new_nine_key(Arc::clone(&l.value))
                .map(|core| MPNSession::from_session(Arc::clone(&l.value), core))
        })
        .map_or(std::ptr::null_mut(), |session| Box::into_raw(Box::new(session)))
}

fn parse_shuangpin_preset(preset: c_int) -> Option<ShuangpinPreset> {
    match preset {
        0 => Some(ShuangpinPreset::MeowpuutPaw),
        1 => Some(ShuangpinPreset::NationalStandard),
        2 => Some(ShuangpinPreset::ClassicO),
        _ => None,
    }
}

fn parse_shape_mode(mode: c_int) -> Option<ShapeMode> {
    match mode {
        0 => Some(ShapeMode::Cangjie),
        1 => Some(ShapeMode::Sucheng(SuchengRankMode::TraditionalFixed)),
        2 => Some(ShapeMode::Sucheng(SuchengRankMode::SmartContext)),
        _ => None,
    }
}

/// Creates a clean-room Shuangpin session over a Pinyin lexicon (`0` = MeowpuutPaw,
/// `1` = NationalStandard, `2` = ClassicO), or returns NULL on invalid preset, NULL handle,
/// or Zhuyin lexicon.
///
/// # Safety
/// `lexicon` must be NULL or a live handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_shuangpin_session_create(lexicon: *const MPNLexicon, preset: c_int) -> *mut MPNSession {
    let Some(shuangpin_preset) = parse_shuangpin_preset(preset) else {
        return std::ptr::null_mut();
    };
    // SAFETY: NULL or a live handle per the contract.
    unsafe { lexicon.as_ref() }
        .and_then(|l| {
            Session::new_shuangpin(Arc::clone(&l.value), shuangpin_preset)
                .map(|core| MPNSession::from_session(Arc::clone(&l.value), core))
        })
        .map_or(std::ptr::null_mut(), |session| Box::into_raw(Box::new(session)))
}

/// Replaces the custom keymap of a Shuangpin session from an `MPSP1:` or `key=value` spec.
/// Returns `1` on success, `0` on invalid spec, NULL pointer, or non-Shuangpin session.
///
/// # Safety
/// `session` must be NULL or a live exclusive handle; `spec` must be NULL or NUL-terminated.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_shuangpin_set_keymap(session: *mut MPNSession, spec: *const c_char) -> c_int {
    // SAFETY: NULL or NUL-terminated string valid for this call.
    let Some(spec_str) = (unsafe { arg_str(spec) }) else { return 0 };
    let Ok(keymap) = ShuangpinKeymap::parse_spec(spec_str) else { return 0 };
    // SAFETY: NULL or a live exclusive handle per the contract.
    let Some(s) = (unsafe { session_mut(session) }) else { return 0 };
    s.mutate(|core| c_int::from(core.set_shuangpin_keymap(keymap)))
}

/// Toggles expanded Pinyin syllable preedit (`expanded != 0`) vs raw 2-key Shuangpin preedit.
///
/// # Safety
/// `session` must be NULL or a live exclusive handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_shuangpin_set_expanded_preedit(session: *mut MPNSession, expanded: c_int) {
    // SAFETY: NULL or a live exclusive handle per the contract.
    if let Some(s) = unsafe { session_mut(session) } {
        s.mutate(|core| {
            core.set_shuangpin_expanded_preedit(expanded != 0);
        });
    }
}

/// Validates a custom Shuangpin keymap specification (`MPSP1:` or `key=value`).
/// Returns `1` when valid and every Mandarin syllable is reachable, `0` otherwise.
///
/// # Safety
/// `spec` must be NULL or point to a NUL-terminated string.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_shuangpin_validate_keymap(spec: *const c_char) -> c_int {
    // SAFETY: NULL or NUL-terminated string valid for this call.
    let Some(spec_str) = (unsafe { arg_str(spec) }) else { return 0 };
    c_int::from(ShuangpinKeymap::parse_spec(spec_str).is_ok())
}

/// Returns keycap corner hint string (e.g. `"zh/eng"`) for ASCII `letter` in a Shuangpin session.
/// Returns `""` on NULL, non-Shuangpin sessions, or non-letter bytes.
///
/// # Safety
/// `session` must be NULL or a live exclusive handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_shuangpin_key_hint(session: *mut MPNSession, letter: i32) -> *const c_char {
    // SAFETY: NULL or a live exclusive handle per the contract.
    let Some(s) = (unsafe { session_mut(session) }) else { return EMPTY.as_ptr() };
    let Ok(byte) = u8::try_from(letter) else { return EMPTY.as_ptr() };
    s.shuangpin_hint.set(s.core.shuangpin_key_hint(byte));
    s.shuangpin_hint.as_cstr().as_ptr()
}

/// Loads a Cangjie / Sucheng lexicon table from `MIMO-CJ-1` binary or `MEOWPUUT-CANGJIE-1` TSV.
/// Returns NULL on invalid input.
///
/// # Safety
/// `data` must be NULL or valid for reads of `size` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_cangjie_lexicon_create(data: *const c_char, size: usize) -> *mut MPNCangjieLexicon {
    if data.is_null() || size == 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: caller guarantees `size` readable bytes at non-null `data`.
    let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size) };
    let loaded = std::panic::catch_unwind(|| {
        CangjieTable::from_binary(bytes)
            .or_else(|| std::str::from_utf8(bytes).ok().and_then(CangjieTable::from_tsv))
    })
    .ok()
    .flatten();
    match loaded {
        Some(table) => Box::into_raw(Box::new(MPNCangjieLexicon { value: Arc::new(table) })),
        None => std::ptr::null_mut(),
    }
}

/// Destroys a Cangjie lexicon handle.
///
/// # Safety
/// `lexicon` must be NULL or a live handle destroyed at most once.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_cangjie_lexicon_destroy(lexicon: *mut MPNCangjieLexicon) {
    if !lexicon.is_null() {
        // SAFETY: allocated by `Box::into_raw` in `mpn_cangjie_lexicon_create`, freed once.
        drop(unsafe { Box::from_raw(lexicon) });
    }
}

/// Creates a clean-room Cangjie (`mode = 0`), Traditional Fixed Sucheng (`mode = 1`),
/// or Smart Context Sucheng (`mode = 2`) session over `table` and optional Pinyin `lexicon`.
/// Returns NULL on NULL `table` or invalid `mode`.
///
/// # Safety
/// `table` must be NULL or a live handle; `lexicon` may be NULL or a live handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_cangjie_session_create(
    table: *const MPNCangjieLexicon,
    lexicon: *const MPNLexicon,
    mode: c_int,
) -> *mut MPNSession {
    let Some(shape_mode) = parse_shape_mode(mode) else {
        return std::ptr::null_mut();
    };
    // SAFETY: NULL or a live handle per the contract.
    let Some(cj_table) = (unsafe { table.as_ref() }) else { return std::ptr::null_mut() };
    // SAFETY: NULL or a live handle per the contract.
    let opt_lex = unsafe { lexicon.as_ref() }.map(|l| Arc::clone(&l.value));
    let core = Session::new_cangjie(Arc::clone(&cj_table.value), opt_lex, shape_mode);
    let session = MPNSession::from_session(Arc::clone(core.lexicon()), core);
    Box::into_raw(Box::new(session))
}

/// Switches Cangjie (`0`) / Fixed Sucheng (`1`) / SmartContext Sucheng (`2`) on a Cangjie session.
/// Returns `1` on success, `0` on invalid mode, NULL handle, or non-Cangjie session.
///
/// # Safety
/// `session` must be NULL or a live exclusive handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_cangjie_set_mode(session: *mut MPNSession, mode: c_int) -> c_int {
    let Some(shape_mode) = parse_shape_mode(mode) else {
        return 0;
    };
    // SAFETY: NULL or a live exclusive handle per the contract.
    let Some(s) = (unsafe { session_mut(session) }) else { return 0 };
    s.mutate(|core| c_int::from(core.set_cangjie_mode(shape_mode)))
}

/// Switches `session` to 26-key Pinyin or Zhuyin mode; returns `1` on success, `0` otherwise.
///
/// # Safety
/// `session` must be NULL or a live exclusive handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_session_switch_phonetic(session: *mut MPNSession) -> c_int {
    // SAFETY: NULL or a live exclusive handle per the contract.
    let Some(s) = (unsafe { session_mut(session) }) else { return 0 };
    s.mutate(|core| c_int::from(core.switch_to_phonetic()))
}

/// Switches `session` to nine-key digit mode; returns `1` on success, `0` otherwise.
///
/// # Safety
/// `session` must be NULL or a live exclusive handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_session_switch_nine_key(session: *mut MPNSession) -> c_int {
    // SAFETY: NULL or a live exclusive handle per the contract.
    let Some(s) = (unsafe { session_mut(session) }) else { return 0 };
    s.mutate(|core| c_int::from(core.switch_to_nine_key()))
}

/// Switches `session` to Shuangpin mode (`preset`: `0` = MeowpuutPaw, `1` = NationalStandard, `2` = ClassicO).
/// Returns `1` on success, `0` otherwise.
///
/// # Safety
/// `session` must be NULL or a live exclusive handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_session_switch_shuangpin(session: *mut MPNSession, preset: c_int) -> c_int {
    let Some(shuangpin_preset) = parse_shuangpin_preset(preset) else {
        return 0;
    };
    // SAFETY: NULL or a live exclusive handle per the contract.
    let Some(s) = (unsafe { session_mut(session) }) else { return 0 };
    let keymap = ShuangpinKeymap::from_preset(shuangpin_preset);
    s.mutate(|core| c_int::from(core.switch_to_shuangpin(keymap)))
}

/// Switches `session` to Cangjie (`0`) / Fixed Sucheng (`1`) / SmartContext Sucheng (`2`) over `table`.
/// Returns `1` on success, `0` otherwise.
///
/// # Safety
/// `session` must be NULL or a live exclusive handle; `table` must be NULL or a live handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_session_switch_cangjie(
    session: *mut MPNSession,
    table: *const MPNCangjieLexicon,
    mode: c_int,
) -> c_int {
    let Some(shape_mode) = parse_shape_mode(mode) else {
        return 0;
    };
    // SAFETY: NULL or a live handle per the contract.
    let Some(cj_table) = (unsafe { table.as_ref() }) else { return 0 };
    // SAFETY: NULL or a live exclusive handle per the contract.
    let Some(s) = (unsafe { session_mut(session) }) else { return 0 };
    s.mutate(|core| {
        core.switch_to_cangjie(Arc::clone(&cj_table.value), shape_mode);
        1
    })
}

/// Formats the primary Cangjie radical + ASCII code hint for the first UTF-8 character in
/// `utf8_char` (e.g. `"田戈口一 (wirm)"`) into `out_buf` (`out_cap` bytes including trailing NUL).
/// Returns the number of UTF-8 bytes written (excluding NUL), or `0` on invalid arguments / missing code.
///
/// # Safety
/// `table` must be NULL or a live handle; `utf8_char` must be NULL or NUL-terminated;
/// `out_buf` must be NULL or writable for `out_cap` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_cangjie_code_hint(
    table: *const MPNCangjieLexicon,
    utf8_char: *const c_char,
    out_buf: *mut c_char,
    out_cap: usize,
) -> usize {
    if out_buf.is_null() || out_cap == 0 {
        return 0;
    }
    // SAFETY: NULL or a live handle per the contract.
    let Some(cj_table) = (unsafe { table.as_ref() }) else {
        // SAFETY: `out_buf` is non-null and writable for `out_cap >= 1` bytes.
        unsafe { *out_buf = 0 };
        return 0;
    };
    // SAFETY: NULL or NUL-terminated UTF-8 string valid for this call.
    let Some(ch) = (unsafe { arg_str(utf8_char) }).and_then(|s| s.chars().next()) else {
        // SAFETY: `out_buf` is non-null and writable for `out_cap >= 1` bytes.
        unsafe { *out_buf = 0 };
        return 0;
    };
    let mut formatted = String::with_capacity(32);
    if !cj_table.value.format_char_code_hint(ch, &mut formatted) {
        // SAFETY: `out_buf` is non-null and writable for `out_cap >= 1` bytes.
        unsafe { *out_buf = 0 };
        return 0;
    }
    let max_bytes = out_cap - 1;
    let mut write_len = formatted.len().min(max_bytes);
    while write_len > 0 && !formatted.is_char_boundary(write_len) {
        write_len -= 1;
    }
    // SAFETY: `out_buf` is writable for `out_cap >= write_len + 1` bytes and does not alias `formatted`.
    unsafe {
        std::ptr::copy_nonoverlapping(formatted.as_ptr(), out_buf.cast::<u8>(), write_len);
        *out_buf.add(write_len) = 0;
    }
    write_len
}

/// Destroys a session.
///
/// # Safety
/// `session` must be NULL or a live handle, destroyed at most once.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_session_destroy(session: *mut MPNSession) {
    if !session.is_null() {
        // SAFETY: allocated by `Box::into_raw` in `mpn_session_create`, freed once.
        drop(unsafe { Box::from_raw(session) });
    }
}

/// Maximum ASCII bytes in one composition.
#[no_mangle]
#[allow(unsafe_code)]
pub extern "C" fn mpn_max_input_bytes() -> usize {
    meowpuut_core::max_input_bytes()
}

/// 1 when `text` holds a regional flag under the rule every Meowpuut surface shares
/// (`meowpuut_flags::contains_flag`), 0 when it does not, -1 for NULL or non-UTF-8 text.
/// Needs no session: a keyboard checks theme text it loads before its engine exists.
///
/// # Safety
/// `text` must be NULL or a valid NUL-terminated string.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_text_has_flag(text: *const c_char) -> c_int {
    // SAFETY: forwarded caller contract.
    match unsafe { arg_str(text) } {
        Some(text) => c_int::from(meowpuut_flags::contains_flag(text)),
        None => -1,
    }
}

macro_rules! session_fn {
    ($(#[$doc:meta])* fn $name:ident($s:ident $(, $arg:ident: $ty:ty)*) -> $ret:ty, $none:expr, $body:expr) => {
        $(#[$doc])*
        ///
        /// # Safety
        /// `session` must be NULL or a live handle; pointer arguments must be
        /// NULL or valid NUL-terminated strings.
        #[no_mangle]
        #[allow(unsafe_code)]
        pub unsafe extern "C" fn $name(session: *mut MPNSession $(, $arg: $ty)*) -> $ret {
            // SAFETY: forwarded caller contract.
            match unsafe { session_mut(session) } {
                Some($s) => $body,
                None => $none,
            }
        }
    };
}

macro_rules! getter_fn {
    ($(#[$doc:meta])* fn $name:ident($s:ident $(, $arg:ident: $ty:ty)*) -> $ret:ty, $none:expr, $body:expr) => {
        $(#[$doc])*
        ///
        /// # Safety
        /// `session` must be NULL or a live handle.
        #[no_mangle]
        #[allow(unsafe_code)]
        pub unsafe extern "C" fn $name(session: *const MPNSession $(, $arg: $ty)*) -> $ret {
            // SAFETY: forwarded caller contract.
            match unsafe { session_ref(session) } {
                Some($s) => $body,
                None => $none,
            }
        }
    };
}

session_fn!(/// Feeds one key (printable ASCII or X11 editing key); 1 if handled.
    fn mpn_key(s, key: i32) -> c_int, 0, c_int::from(s.mutate(|core| core.key(key))));
session_fn!(/// Switches simplified (non-zero) / traditional output.
    fn mpn_set_simplified(s, simplified: c_int) -> (), (), {
        s.simplified = simplified != 0;
        s.mutate(|core| core.set_simplified(simplified != 0))
    });
/// One letter key as the host laid it out (`mpn_set_key_centres`): centre and size in points, turn in radians
/// (clockwise).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MPNKeyCentre {
    /// `'a'..='z'`.
    pub letter: u8,
    /// Centre, points.
    pub x: f32,
    /// Centre, points.
    pub y: f32,
    /// Hit width, points.
    pub w: f32,
    /// Hit height, points.
    pub h: f32,
    /// Turn, radians clockwise.
    pub rot: f32,
}

session_fn!(/// Tells the typo search where the letter keys really are (C4c): `count` entries at `keys`. NULL or `count` 0,
    /// or too few letters for a letter keyboard, restores the standard QWERTY neighbours.
    fn mpn_set_key_centres(s, keys: *const MPNKeyCentre, count: usize) -> (), (), {
        let list: Vec<meowpuut_core::keyplane::KeyCentre> = if keys.is_null() {
            Vec::new()
        } else {
            // SAFETY: forwarded caller contract: `keys` points at `count` readable entries.
            unsafe { std::slice::from_raw_parts(keys, count) }
                .iter()
                .map(|k| meowpuut_core::keyplane::KeyCentre { letter: k.letter, x: k.x, y: k.y, w: k.w, h: k.h, rot: k.rot })
                .collect()
        };
        s.mutate(|core| core.set_key_centres(&list))
    });
session_fn!(/// Clears composition and pending commit.
    fn mpn_clear(s) -> (), (), s.mutate(|core| core.clear()));
session_fn!(/// Commits the highlighted candidate (or raw input).
    fn mpn_commit(s) -> (), (), s.mutate(|core| core.commit()));
session_fn!(/// Selects candidate `index`; 1 on success.
    fn mpn_choose(s, index: usize) -> c_int, 0, c_int::from(s.mutate(|core| core.choose(index))));
session_fn!(/// Drops the pending committed text.
    fn mpn_clear_commit(s) -> (), (), s.mutate(|core| core.clear_commit()));
session_fn!(/// Sets the Chinese segment context (NULL/empty/invalid clears it).
    fn mpn_set_segment_context(s, text: *const c_char) -> (), (), {
        // SAFETY: forwarded caller contract for `text`.
        let text = unsafe { arg_str(text) }.unwrap_or("");
        s.mutate(|core| core.set_segment_context(text))
    });
session_fn!(/// Registers a Japanese word for mixed input; 1 if accepted.
    fn mpn_add_japanese_word(s, reading: *const c_char, text: *const c_char, weight: c_int) -> c_int, 0, {
        // SAFETY: forwarded caller contract for `reading`.
        let reading = unsafe { arg_str(reading) };
        // SAFETY: forwarded caller contract for `text`.
        let text = unsafe { arg_str(text) };
        match (reading, text) {
            (Some(r), Some(t)) => {
                let ok = std::panic::catch_unwind(AssertUnwindSafe(|| s.core.add_japanese_word(r, t, weight)))
                    .unwrap_or(false);
                c_int::from(ok)
            }
            _ => 0,
        }
    });
session_fn!(/// Teaches a word chosen `uses` times for `reading` (keys as this session takes them); 1 if kept.
    fn mpn_learn_word(s, reading: *const c_char, text: *const c_char, uses: u32) -> c_int, 0, {
        // SAFETY: forwarded caller contract for `reading`.
        let reading = unsafe { arg_str(reading) };
        // SAFETY: forwarded caller contract for `text`.
        let text = unsafe { arg_str(text) };
        match (reading, text) {
            (Some(r), Some(t)) => {
                let ok = std::panic::catch_unwind(AssertUnwindSafe(|| s.core.learn_word(r, t, uses))).unwrap_or(false);
                c_int::from(ok)
            }
            _ => 0,
        }
    });
session_fn!(/// Forgets every word taught with `mpn_learn_word`.
    fn mpn_clear_learned_words(s) -> (), (), s.core.clear_learned_words());
session_fn!(/// Mixed pinyin + Japanese sentence ("" if none); valid until the next call.
    fn mpn_mixed_pinyin(s, reading: *const c_char, simplified: c_int) -> *const c_char, EMPTY.as_ptr(), {
        // SAFETY: forwarded caller contract for `reading`.
        let reading = unsafe { arg_str(reading) };
        // A panic in the decoder yields "" instead of unwinding into the caller.
        let decoded = std::panic::catch_unwind(AssertUnwindSafe(|| {
            let text = reading.map_or("", |r| s.core.mixed_pinyin(r, simplified != 0));
            s.mixed.set(text);
        }));
        if decoded.is_err() {
            s.mixed.set("");
        }
        s.mixed.as_cstr().as_ptr()
    });
session_fn!(/// Leading mixed segment and the ASCII bytes it consumes.
    fn mpn_mixed_pinyin_prefix(s, reading: *const c_char, simplified: c_int, consumed: *mut usize) -> *const c_char, {
        if !consumed.is_null() {
            // SAFETY: caller passes NULL or a writable `size_t`.
            unsafe { consumed.write(0) };
        }
        EMPTY.as_ptr()
    }, {
        // SAFETY: forwarded caller contract for `reading`.
        let reading = unsafe { arg_str(reading) };
        // A panic in the decoder yields "" and 0 instead of unwinding into the caller.
        let decoded = std::panic::catch_unwind(AssertUnwindSafe(|| {
            let (text, used) = reading.map_or(("", 0), |r| s.core.mixed_pinyin_prefix(r, simplified != 0));
            s.mixed.set(text);
            used
        }));
        let used = decoded.unwrap_or_else(|_| {
            s.mixed.set("");
            0
        });
        if !consumed.is_null() {
            // SAFETY: caller passes NULL or a writable `size_t`.
            unsafe { consumed.write(used) };
        }
        s.mixed.as_cstr().as_ptr()
    });
session_fn!(/// Computes next-word associations for committed `context`; returns the count.
    fn mpn_predict(s, context: *const c_char, limit: usize) -> usize, 0, {
        // SAFETY: forwarded caller contract for `context`.
        let context = unsafe { arg_str(context) }.unwrap_or("");
        let predictor = s.predictor.get_or_insert_with(meowpuut_core::predict::Predictor::new);
        // A panic yields no associations instead of unwinding into the caller.
        let n = std::panic::catch_unwind(AssertUnwindSafe(|| predictor.predict(&s.lexicon, context, s.simplified, limit)))
            .unwrap_or(0);
        s.predictions.clear();
        for i in 0..n {
            s.predictions.push(predictor.text(i));
        }
        n
    });

getter_fn!(/// Raw ASCII input.
    fn mpn_input(s) -> *const c_char, EMPTY.as_ptr(), s.input.as_cstr().as_ptr());
getter_fn!(/// Uncommitted input as the user would write it: Zhuyin as Bopomofo
    /// with tone marks and no ˉ (ㄋㄧˇㄏㄠˇ), Pinyin as the letters typed.
    fn mpn_input_text(s) -> *const c_char, EMPTY.as_ptr(), s.input_text.as_cstr().as_ptr());
getter_fn!(/// Display preedit (Zhuyin symbols or pinyin letters).
    fn mpn_preedit(s) -> *const c_char, EMPTY.as_ptr(), s.preedit.as_cstr().as_ptr());
getter_fn!(/// Text committed by the last action.
    fn mpn_committed(s) -> *const c_char, EMPTY.as_ptr(), s.committed.as_cstr().as_ptr());
getter_fn!(/// Current segment context.
    fn mpn_segment_context(s) -> *const c_char, EMPTY.as_ptr(), s.context.as_cstr().as_ptr());
getter_fn!(/// Number of candidates.
    fn mpn_candidate_count(s) -> usize, 0, s.candidates.len());
getter_fn!(/// Candidate text ("" when out of range).
    fn mpn_candidate(s, index: usize) -> *const c_char, EMPTY.as_ptr(), s.candidates.get(index).as_ptr());
getter_fn!(/// Raw bytes consumed by selecting candidate `index` (0 when invalid).
    fn mpn_candidate_consumed(s, index: usize) -> usize, 0, s.core.candidate_consumed(index));
getter_fn!(/// Current candidate page.
    fn mpn_page(s) -> usize, 0, s.core.page());
getter_fn!(/// Active engine mode (`0..=6` matching `EngineMode`), or `-1` for NULL.
    fn mpn_session_mode(s) -> c_int, -1, s.core.mode() as c_int);
getter_fn!(/// Number of leading Pinyin syllables for the current nine-key unlocked span.
    fn mpn_nine_key_syllable_count(s) -> usize, 0, s.nine_key_syllables.len());
getter_fn!(/// Leading Pinyin syllable `index` for the current nine-key unlocked span ("" when out of range).
    fn mpn_nine_key_syllable(s, index: usize) -> *const c_char, EMPTY.as_ptr(), s.nine_key_syllables.get(index).as_ptr());
getter_fn!(/// Association `index` from the last `mpn_predict` ("" when out of range).
    fn mpn_prediction(s, index: usize) -> *const c_char, EMPTY.as_ptr(), s.predictions.get(index).as_ptr());
getter_fn!(/// 1 when `text` is or holds a word of the never-volunteer list (a word
    /// the lexicon marks `FLAG_NO_SUGGEST`, in either script: 習近平, 習近平說;
    /// not one inside an everyday word that holds it, 總統套房), or holds a flag
    /// (a regional indicator, a tag-sequence flag or crossed flags:
    /// `meowpuut_flags`); 0 otherwise or for NULL.
    /// Clients use it to keep such words out of what they learn and offer
    /// as next words; the engine itself offers them only for their full spelling.
    fn mpn_text_no_suggest(s, text: *const c_char) -> c_int, 0, {
        // SAFETY: caller passes NULL or a valid NUL-terminated string.
        let text = unsafe { arg_str(text) }.unwrap_or("");
        c_int::from(!text.is_empty() && s.lexicon.holds_no_suggest(text))
    });

/// Writes up to `info_size` bytes of candidate metadata; 0 for invalid arguments.
///
/// # Safety
/// `session` must be NULL or live; `info` must be NULL or writable for `info_size` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_candidate_info(
    session: *const MPNSession,
    index: usize,
    info: *mut MPNCandidateInfo,
    info_size: usize,
) -> c_int {
    // SAFETY: forwarded caller contract.
    let Some(s) = (unsafe { session_ref(session) }) else { return 0 };
    if info.is_null() || info_size == 0 {
        return 0;
    }
    let Some(c) = s.core.candidate_info(index) else { return 0 };
    let value = MPNCandidateInfo {
        kind: c.kind,
        score_kind: c.score_kind,
        consumed_bytes: c.consumed_bytes,
        remaining_offset_bytes: c.remaining_offset_bytes,
        score: c.score,
    };
    let mut bytes = [0u8; std::mem::size_of::<MPNCandidateInfo>()];
    bytes[0..4].copy_from_slice(&value.kind.to_ne_bytes());
    bytes[4..8].copy_from_slice(&value.score_kind.to_ne_bytes());
    bytes[8..16].copy_from_slice(&value.consumed_bytes.to_ne_bytes());
    bytes[16..24].copy_from_slice(&value.remaining_offset_bytes.to_ne_bytes());
    bytes[24..32].copy_from_slice(&value.score.to_ne_bytes());
    let n = info_size.min(bytes.len());
    // SAFETY: caller guarantees `info_size` writable bytes; `n <= info_size`, no overlap.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), info.cast::<u8>(), n) };
    1
}
