//! Main-app import and bake ABI for `@meow` keyboard themes.

use std::ffi::{c_char, CString};
use std::panic::catch_unwind;
use std::ptr;

use meowpuut_theme_import::{import_theme, rebind_edited_theme};

use crate::share::input_bytes;

/// Rebinds workbench edits in `theme_json` onto an existing `@meow 8.0` source,
/// preserving Mew-8-only items (`params`, `let`, `sprite`, `fn`, `deckShader`,
/// `capShader`, `view`, `feel`/`hint`/`env`). Empty or `< 8.0` `base_src` upgrades
/// cleanly to `@meow 8.0 for keyboard.theme`. Returns NULL when `base_src` is
/// invalid `@meow 8.0` or the rebound script fails checks. Free non-null returns
/// with [`mpl_free_json`].
///
/// # Safety
/// Both pointer/length pairs must be readable for the duration of the call.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_rebind_theme_meow8(
    theme_json: *const u8,
    json_len: usize,
    base_src: *const u8,
    base_len: usize,
) -> *mut c_char {
    catch_unwind(|| {
        // SAFETY: callers guarantee both pointer/length pairs are readable.
        let Some(json) = (unsafe { input_bytes(theme_json, json_len) }) else {
            return ptr::null_mut();
        };
        // SAFETY: same caller contract.
        let Some(base) = (unsafe { input_bytes(base_src, base_len) }) else {
            return ptr::null_mut();
        };
        rebind_edited_theme(json, base)
            .and_then(|s| CString::new(s).ok())
            .map_or(ptr::null_mut(), CString::into_raw)
    }).unwrap_or(ptr::null_mut())
}

/// [`mpl_rebind_theme_meow8`] with the theme's media written into the source: `media_json` is
/// `{"<file>": {"sha256": "<64 hex>", "px": [w, h]}}` for every media file `theme_json`'s `assets` names (the
/// SHA-256 of the file's bytes, its size in pixels: a `motionBg`'s frame). Returns one JSON document:
/// `{"ok": true, "source": "...", "redrawn": [{path, kind, why}]}`, `{"ok": false, "media": {"path", "why"}}` when
/// the media is missing or malformed, or `{"ok": false}` where [`mpl_rebind_theme_meow8`] returns NULL. NULL signals
/// a bad pointer/length pair or an internal failure. Free with [`mpl_free_json`].
///
/// # Safety
/// Each pointer/length pair must be readable for the duration of the call.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_rebind_theme_meow8_media(
    theme_json: *const u8,
    json_len: usize,
    base_src: *const u8,
    base_len: usize,
    media_json: *const u8,
    media_len: usize,
) -> *mut c_char {
    use meowpuut_theme_import::media::parse_media_json;
    use meowpuut_theme_import::rebind::{rebind_edited_theme_with_media, RebindError};
    catch_unwind(|| {
        // SAFETY: callers guarantee every pointer/length pair is readable.
        let Some(json) = (unsafe { input_bytes(theme_json, json_len) }) else {
            return ptr::null_mut();
        };
        // SAFETY: same caller contract.
        let Some(base) = (unsafe { input_bytes(base_src, base_len) }) else {
            return ptr::null_mut();
        };
        // SAFETY: same caller contract.
        let Some(media) = (unsafe { input_bytes(media_json, media_len) }) else {
            return ptr::null_mut();
        };
        let doc = match parse_media_json(media) {
            Err(why) => serde_json::json!({ "ok": false, "media": { "path": "media", "why": why } }),
            Ok(files) => match rebind_edited_theme_with_media(json, base, &files) {
                Ok(r) => serde_json::json!({ "ok": true, "source": r.source, "redrawn": r.redrawn }),
                Err(RebindError::Media(m)) => serde_json::json!({ "ok": false, "media": { "path": m.path, "why": m.why } }),
                Err(RebindError::Refused) => serde_json::json!({ "ok": false }),
            },
        };
        CString::new(doc.to_string()).map_or(ptr::null_mut(), CString::into_raw)
    }).unwrap_or(ptr::null_mut())
}

/// Returns one owned NUL-terminated UTF-8 JSON result. A script or params
/// error is returned as a JSON diagnostic. NULL signals a bad pointer/length
/// pair or an internal failure. Free the result with [`mpl_free_json`].
///
/// # Safety
///
/// Each non-empty input must point to that many readable bytes in one
/// allocation and remain immutable for the call. NULL is allowed with len 0.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_import_theme(
    source: *const u8,
    len: usize,
    params_json: *const u8,
    params_len: usize,
) -> *mut c_char {
    catch_unwind(|| {
        // SAFETY: the caller promises both pointer/length pairs are readable.
        let Some(source) = (unsafe { input_bytes(source, len) }) else {
            return ptr::null_mut();
        };
        // SAFETY: the caller promises both pointer/length pairs are readable.
        let Some(params) = (unsafe { input_bytes(params_json, params_len) }) else {
            return ptr::null_mut();
        };
        let json = import_theme(source, params).to_json();
        json.ok().and_then(|bytes| CString::new(bytes).ok())
            .map_or(ptr::null_mut(), CString::into_raw)
    }).unwrap_or(ptr::null_mut())
}

/// Frees a JSON result or a source from `mpl_share_verify`. NULL is accepted.
///
/// # Safety
///
/// Any non-null pointer must be the unmodified return of [`mpl_import_theme`]
/// or a `source_out` of `mpl_share_verify`,
/// and may only be freed once.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_free_json(json: *mut c_char) {
    if !json.is_null() {
        // SAFETY: the caller guarantees this pointer came from CString::into_raw.
        drop(unsafe { CString::from_raw(json) });
    }
}
