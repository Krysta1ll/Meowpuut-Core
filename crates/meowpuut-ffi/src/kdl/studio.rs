//! `mkd_studio_*` (`include/meowpuut.h` under `MEOWPUUT_STUDIO`): the visual studio's JSON surface for the main app
//! (JNI: `kdl_jni/studio.rs`). Every call takes one JSON request and gives one JSON answer in a `MKDBuffer` (free it
//! with `mkd_free_buffer`); the typed code says whether the request was taken. A refused request still writes a
//! document that says why, so the studio shows the reason. The ops and their fields are `meowpuut_studio_api`'s.
//!
//! A draft (`MKDStudio`) is not thread-safe: calls on one handle must not overlap.

use std::panic::catch_unwind;

use meowpuut_studio_api::{dispatch, Answer, StudioSession};

use super::{buffer_out, slice_in, MKDBuffer, ERR_ARG, ERR_INTERNAL};

/// An open draft: its source, the import it began from, undo and redo.
pub struct MKDStudio {
    session: StudioSession,
}

/// Writes the answer's document and gives its code.
///
/// # Safety
/// `out` is a valid, writable pointer.
#[allow(unsafe_code)]
unsafe fn answer_out(a: &Answer, out: *mut MKDBuffer) -> i32 {
    let bytes = serde_json::to_vec(&a.body).expect("a JSON value serialises");
    // SAFETY: writable per the caller contract.
    unsafe { out.write(buffer_out(bytes)) };
    a.code
}

/// One stateless request: the source travels in it. `0`, or `MKD_E_STUDIO_REQUEST` (-40: malformed, unknown op),
/// `MKD_E_STUDIO_EDIT` (-41: an edit was refused, nothing changed). The document is written with every code.
///
/// # Safety
/// `json` points to `len` readable bytes; `out` is writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_studio_request(json: *const u8, len: usize, out: *mut MKDBuffer) -> i32 {
    catch_unwind(|| {
        if out.is_null() {
            return ERR_ARG;
        }
        // SAFETY: forwarded caller contract.
        let Some(bytes) = (unsafe { slice_in(json, len) }) else { return ERR_ARG };
        // SAFETY: `out` is non-null and writable.
        unsafe { answer_out(&dispatch(bytes), out) }
    })
    .unwrap_or(ERR_INTERNAL)
}

/// Opens a draft over `src` (UTF-8 Mew source). NULL on failure with `*err` = `MKD_E_STUDIO_OPEN` (-43: the source
/// does not check; `*out_diag` holds `{"diagnostics": […]}`) or `MKD_E_STUDIO_REQUEST` (not UTF-8).
///
/// # Safety
/// `src` points to `len` readable bytes; `out_diag` is writable; `err` is NULL or writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_studio_open(src: *const u8, len: usize, out_diag: *mut MKDBuffer, err: *mut i32) -> *mut MKDStudio {
    let result = catch_unwind(|| {
        if out_diag.is_null() {
            return Err(ERR_ARG);
        }
        // SAFETY: forwarded caller contract.
        let bytes = (unsafe { slice_in(src, len) }).ok_or(ERR_ARG)?;
        match StudioSession::open(bytes) {
            Ok(session) => Ok(Box::into_raw(Box::new(MKDStudio { session }))),
            Err(a) => {
                // SAFETY: `out_diag` is non-null and writable.
                Err(unsafe { answer_out(&a, out_diag) })
            }
        }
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

/// One request on a draft: `apply` (its `edits`), `set_source` (`text`), `undo`, `redo`, `source`, and the stateless
/// ops run on the draft's own text. Every document carries the draft's `revision`.
///
/// # Safety
/// `h` is an open handle; `json` points to `len` readable bytes; `out` is writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_studio_session_request(h: *mut MKDStudio, json: *const u8, len: usize, out: *mut MKDBuffer) -> i32 {
    catch_unwind(std::panic::AssertUnwindSafe(|| {
        if h.is_null() || out.is_null() {
            return ERR_ARG;
        }
        // SAFETY: forwarded caller contract.
        let Some(bytes) = (unsafe { slice_in(json, len) }) else { return ERR_ARG };
        // SAFETY: an open handle with no overlapping call, per the caller contract.
        let session = unsafe { &mut (*h).session };
        let answer = session.request(bytes);
        // SAFETY: `out` is non-null and writable.
        unsafe { answer_out(&answer, out) }
    }))
    .unwrap_or(ERR_INTERNAL)
}

/// Closes a draft (NULL is fine).
///
/// # Safety
/// `h` is NULL or an open handle, closed once.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_studio_close(h: *mut MKDStudio) {
    if !h.is_null() {
        // SAFETY: came from Box::into_raw in mkd_studio_open, closed once per the caller contract.
        drop(unsafe { Box::from_raw(h) });
    }
}
