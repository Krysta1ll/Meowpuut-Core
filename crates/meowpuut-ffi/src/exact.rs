//! Exact-reading dictionary lookup FFI (`mpn_lookup_exact`, `mpn_exact_text`, `mpn_exact_weight`).
//!
//! # Examples
//!
//! ```
//! use meowpuut_ffi::*;
//! use std::ffi::CStr;
//! let tsv = "MEOWPUUT-PINYIN-1\nni\tni3\t你\t你\t5000\nni\tni4\t逆\t逆\t2400\n";
//! # #[allow(unsafe_code)]
//! // SAFETY: valid pointers from live Rust values; handles destroyed once.
//! unsafe {
//!     let lex = mpn_lexicon_create(tsv.as_ptr().cast(), tsv.len());
//!     let s = mpn_session_create(lex);
//!     assert_eq!(mpn_lookup_exact(s, c"ni3".as_ptr(), 0, 16), 1);
//!     assert_eq!(CStr::from_ptr(mpn_exact_text(s, 0)).to_str(), Ok("你"));
//!     assert_eq!(mpn_exact_weight(s, 0), 5000);
//!     mpn_session_destroy(s);
//!     mpn_lexicon_destroy(lex);
//! }
//! ```

use std::ffi::{c_char, c_int};
use std::panic::{catch_unwind, AssertUnwindSafe};

use meowpuut_core::exact_lookup::lookup_exact;

use crate::{arg_str, session_mut, session_ref, MPNSession, EMPTY};

/// Looks up exact full-spelling Chinese dictionary rows for `input` from the
/// session's mapped lexicon (`mimo_base.bin`).
///
/// # Safety
/// `session` must be NULL or a live handle; `input` must be NULL or NUL-terminated.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_lookup_exact(
    session: *mut MPNSession,
    input: *const c_char,
    simplified: c_int,
    limit: usize,
) -> usize {
    // SAFETY: forwarded caller contract.
    let Some(s) = (unsafe { session_mut(session) }) else { return 0 };
    // SAFETY: forwarded caller contract.
    let Some(raw) = (unsafe { arg_str(input) }) else {
        s.exact_texts.clear();
        s.exact_weights.clear();
        return 0;
    };
    // An engine panic must not unwind into C; the lookup then found nothing (as `MPNSession::mutate` does for keys).
    if catch_unwind(AssertUnwindSafe(|| fill_exact(s, raw, simplified != 0, limit.min(512)))).is_err() {
        s.exact_texts.clear();
        s.exact_weights.clear();
    }
    s.exact_texts.len()
}

/// Replaces the session's exact results with the rows that `raw` spells.
pub(crate) fn fill_exact(s: &mut MPNSession, raw: &str, simp: bool, cap: usize) {
    s.exact_texts.clear();
    s.exact_weights.clear();
    if let Some(nano) = s.lexicon.nano() {
        let mut texts = Vec::new();
        let mut weights = Vec::new();
        meowpuut_core::nano::lookup_exact_nano(
            &nano.model,
            &nano.tables,
            raw,
            s.lexicon.pinyin,
            simp,
            cap,
            &mut texts,
            &mut weights,
        );
        for (txt, w) in texts.into_iter().zip(weights.into_iter()) {
            s.exact_texts.push(&txt);
            s.exact_weights.push(w);
        }
        return;
    }
    lookup_exact(&s.lexicon, raw, simp, cap, &mut s.exact_scratch);
    let storage: &str = &s.lexicon.storage;
    for &(word_idx, weight) in s.exact_scratch.results() {
        s.exact_texts.push(s.lexicon.words.text(storage, word_idx, simp));
        s.exact_weights.push(weight);
    }
}

/// Text of result `index` from the last `mpn_lookup_exact` call, or `""`.
///
/// # Safety
/// `session` must be NULL or a live handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_exact_text(session: *const MPNSession, index: usize) -> *const c_char {
    // SAFETY: forwarded caller contract.
    match unsafe { session_ref(session) } {
        Some(s) => s.exact_texts.get(index).as_ptr(),
        None => EMPTY.as_ptr(),
    }
}

/// Weight of result `index` from the last `mpn_lookup_exact` call, or `0`.
///
/// # Safety
/// `session` must be NULL or a live handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mpn_exact_weight(session: *const MPNSession, index: usize) -> i32 {
    // SAFETY: forwarded caller contract.
    match unsafe { session_ref(session) } {
        Some(s) => s.exact_weights.get(index).copied().unwrap_or(0),
        None => 0,
    }
}
