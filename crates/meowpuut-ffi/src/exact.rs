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
    let cap = limit.min(512);
    let simp = simplified != 0;
    s.exact_texts.clear();
    s.exact_weights.clear();
    if let Some(nano) = s.lexicon.nano() {
        let mut ws = meowpuut_core::nano::NanoScratch::new();
        let mut out = meowpuut_core::workspace::DecodeOutputSoA::with_capacity(cap.min(64));
        meowpuut_core::nano::decode_nano_into(
            &nano.model,
            &nano.tables,
            raw,
            s.lexicon.pinyin,
            simp,
            "",
            true,
            12,
            &mut ws,
            &mut out,
        );
        for i in 0..out.len().min(cap) {
            if out.consumed[i] == raw.len() {
                let txt = out.text(i);
                if !txt.is_empty() && !txt.is_ascii() {
                    s.exact_texts.push(txt);
                    let w = (5000.0 + out.score[i] * 250.0).clamp(100.0, 9999.0) as i32;
                    s.exact_weights.push(w);
                }
            }
        }
        return s.exact_texts.len();
    }
    lookup_exact(&s.lexicon, raw, simp, cap, &mut s.exact_scratch);
    let storage: &str = &s.lexicon.storage;
    for &(word_idx, weight) in s.exact_scratch.results() {
        s.exact_texts.push(s.lexicon.words.text(storage, word_idx, simp));
        s.exact_weights.push(weight);
    }
    s.exact_texts.len()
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
