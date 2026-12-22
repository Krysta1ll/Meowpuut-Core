//! C ABI for the Meowpuut engine: a drop-in replacement for the former C++
//! `MeowpuutCore` (`include/meowpuut.h`).
//!
//! This is the **only** crate in the workspace where `unsafe` is allowed. It is
//! denied crate-wide and re-allowed per item; each unsafe block holds exactly
//! one operation and a `SAFETY` comment (enforced by clippy lints). All engine
//! logic lives in `#![forbid(unsafe_code)]` crates.
//!
//! Contract (unchanged from C++): a session is used on one thread; returned
//! strings stay valid until the next mutating call on the same session; NULL
//! handles are tolerated and yield empty results.
//!
//! # Examples
//!
//! ```
//! use meowpuut_ffi::*;
//! let tsv = "MEOWPUUT-PINYIN-1\nni\tni3\t你\t你\t5000\n";
//! # #[allow(unsafe_code)]
//! // SAFETY: valid pointers from live Rust values; handles destroyed once.
//! unsafe {
//!     let lex = mpn_lexicon_create(tsv.as_ptr().cast(), tsv.len());
//!     let s = mpn_session_create(lex);
//!     mpn_key(s, 'n' as i32);
//!     mpn_key(s, 'i' as i32);
//!     assert_eq!(mpn_candidate_count(s), 1);
//!     assert_eq!(std::ffi::CStr::from_ptr(mpn_candidate(s, 0)).to_str(), Ok("你"));
//!     mpn_session_destroy(s);
//!     mpn_lexicon_destroy(lex);
//! }
//! ```

pub mod api;
pub mod english;
pub mod exact;
#[cfg(any(feature = "script-vm", feature = "kdl"))]
pub mod image_abi;
#[cfg(feature = "glyph")]
pub mod candidate_skin;
#[cfg(feature = "glyph")]
pub mod candidates;
#[cfg(feature = "glyph")]
pub mod glyph_strip;
pub mod japanese;
#[cfg(feature = "kdl")]
pub mod kdl;
#[cfg(feature = "kdl")]
pub mod kdl_jni;
pub mod japanese_next;
#[cfg(feature = "lexicon-zstd")]
pub mod lexicon_zstd;
#[cfg(all(feature = "script", feature = "kdl"))]
pub mod poster;
#[cfg(feature = "script")]
pub mod script;
#[cfg(feature = "script-vm")]
pub mod vm;
#[cfg(feature = "skin")]
mod mew_prompt;
#[cfg(feature = "skin")]
pub mod share;
#[cfg(feature = "skin")]
pub mod skin;
pub mod text;
#[cfg(feature = "theme-render")]
pub mod theme_render;

pub use api::*;
pub use english::*;
pub use exact::*;
#[cfg(any(feature = "script-vm", feature = "kdl"))]
pub use image_abi::*;
#[cfg(feature = "glyph")]
pub use candidates::*;
#[cfg(feature = "glyph")]
pub use glyph_strip::*;
pub use japanese::*;
pub use japanese_next::*;
#[cfg(feature = "lexicon-zstd")]
pub use lexicon_zstd::*;
#[cfg(all(feature = "script", feature = "kdl"))]
pub use poster::*;
#[cfg(feature = "skin")]
pub use share::*;
#[cfg(feature = "script-vm")]
pub use vm::*;

use std::ffi::{c_char, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

use meowpuut_core::exact_lookup::ExactLookupScratch;
use meowpuut_core::predict::Predictor;
use meowpuut_core::{Lexicon, Session};

use crate::text::{CArena, CBuf};

/// Opaque immutable lexicon handle (shared by sessions through `Arc`).
pub struct MPNLexicon {
    pub(crate) value: Arc<Lexicon>,
}

/// Opaque immutable Cangjie / Sucheng lexicon handle (`MEOWPUUT-CANGJIE-1` TSV or `MIMO-CJ-1` binary).
pub struct MPNCangjieLexicon {
    pub(crate) value: Arc<meowpuut_core::cangjie::CangjieTable>,
}

/// Opaque session handle: the engine plus NUL-terminated mirrors of every
/// string the C ABI hands out.
pub struct MPNSession {
    pub(crate) core: Session,
    pub(crate) lexicon: Arc<Lexicon>,
    pub(crate) predictor: Option<Predictor>,
    pub(crate) input: CBuf,
    pub(crate) input_text: CBuf,
    pub(crate) input_text_work: String,
    pub(crate) preedit: CBuf,
    pub(crate) committed: CBuf,
    pub(crate) context: CBuf,
    pub(crate) mixed: CBuf,
    pub(crate) shuangpin_hint: CBuf,
    pub(crate) candidates: CArena,
    pub(crate) nine_key_syllables: CArena,
    pub(crate) predictions: CArena,
    pub(crate) exact_texts: CArena,
    pub(crate) exact_weights: Vec<i32>,
    pub(crate) exact_scratch: ExactLookupScratch,
    pub(crate) simplified: bool,
}

impl MPNSession {
    pub(crate) fn new(lexicon: Arc<Lexicon>) -> Self {
        Self::from_session(Arc::clone(&lexicon), Session::new(lexicon))
    }

    pub(crate) fn from_session(lexicon: Arc<Lexicon>, core: Session) -> Self {
        let mut session = Self {
            core,
            lexicon,
            predictor: None,
            input: CBuf::with_capacity(512),
            input_text: CBuf::with_capacity(1024),
            input_text_work: String::with_capacity(1024),
            preedit: CBuf::with_capacity(1024),
            committed: CBuf::with_capacity(1024),
            context: CBuf::with_capacity(128),
            mixed: CBuf::with_capacity(512),
            shuangpin_hint: CBuf::with_capacity(64),
            candidates: CArena::with_capacity(320, 16 * 1024),
            nine_key_syllables: CArena::with_capacity(32, 256),
            predictions: CArena::with_capacity(0, 0),
            exact_texts: CArena::with_capacity(0, 0),
            exact_weights: Vec::new(),
            exact_scratch: ExactLookupScratch::default(),
            simplified: false,
        };
        session.sync();
        session
    }

    /// Refreshes every C mirror after a mutation (allocation-free once warm).
    pub(crate) fn sync(&mut self) {
        self.input.set(self.core.input());
        self.core.input_text_into(&mut self.input_text_work);
        self.input_text.set(&self.input_text_work);
        self.preedit.set(self.core.preedit());
        self.committed.set(self.core.committed());
        self.context.set(self.core.segment_context());
        self.candidates.clear();
        for i in 0..self.core.candidate_count() {
            self.candidates.push(self.core.candidate(i));
        }
        self.nine_key_syllables.clear();
        let mut sylls = [""; 32];
        let syll_count = self.core.nine_key_syllables(&mut sylls);
        for &syllable in &sylls[..syll_count] {
            self.nine_key_syllables.push(syllable);
        }
    }

    /// Runs a mutation; on an (unexpected) engine panic the composition is
    /// reset instead of unwinding into C, mirroring the C++ `catch (...)`.
    pub(crate) fn mutate<R: Default>(&mut self, f: impl FnOnce(&mut Session) -> R) -> R {
        let result = catch_unwind(AssertUnwindSafe(|| f(&mut self.core)));
        let value = result.unwrap_or_else(|_| {
            self.core.reset();
            R::default()
        });
        self.sync();
        value
    }
}

/// Static empty C string returned for NULL handles.
pub(crate) const EMPTY: &CStr = c"";

/// Borrows a NUL-terminated UTF-8 argument; NULL or invalid UTF-8 → `None`.
///
/// # Safety
/// `ptr` must be NULL or point to a NUL-terminated string valid for `'a`.
#[allow(unsafe_code)]
pub(crate) unsafe fn arg_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: non-null and NUL-terminated per this function's contract.
    let cstr = unsafe { CStr::from_ptr(ptr) };
    cstr.to_str().ok()
}

/// Mutable session from a C handle.
///
/// # Safety
/// `ptr` must be NULL or a live handle from `mpn_session_create`, not aliased.
#[allow(unsafe_code)]
pub(crate) unsafe fn session_mut<'a>(ptr: *mut MPNSession) -> Option<&'a mut MPNSession> {
    // SAFETY: NULL or a unique live Box allocation per the contract.
    unsafe { ptr.as_mut() }
}

/// Shared session from a C handle.
///
/// # Safety
/// `ptr` must be NULL or a live handle from `mpn_session_create`.
#[allow(unsafe_code)]
pub(crate) unsafe fn session_ref<'a>(ptr: *const MPNSession) -> Option<&'a MPNSession> {
    // SAFETY: NULL or a live Box allocation per the contract.
    unsafe { ptr.as_ref() }
}
