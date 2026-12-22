//! Share verification and the blocklist (`CONTENT_SAFETY.md` §5, §7.1):
//! `mpl_share_*` and `mpl_blocklist_*`. Every function returns a
//! [`ShareStatus`] number; the main app shows `mpl_share_title` /
//! `mpl_share_description` for it, never an English error.

use std::ffi::{c_char, CStr, CString};
use std::panic::catch_unwind;
use std::ptr;

use meowpuut_skin::blocklist::{self, Blocklist};
use meowpuut_skin::share::{ShareId, ShareKeyring, ShareStatus};

use crate::EMPTY;

/// One pointer/length pair; NULL is allowed with length 0.
///
/// # Safety
/// A non-empty input must point to `len` readable bytes in one allocation,
/// immutable for the call.
#[allow(unsafe_code)]
pub(crate) unsafe fn input_bytes<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        Some(&[])
    } else if ptr.is_null() || len > isize::MAX as usize {
        None
    } else {
        // SAFETY: the caller guarantees one live, immutable buffer of this length.
        Some(unsafe { std::slice::from_raw_parts(ptr, len) })
    }
}

/// A 32-byte hash argument; NULL means absent.
///
/// # Safety
/// A non-null pointer must point to 32 readable bytes.
#[allow(unsafe_code)]
unsafe fn hash_arg<'a>(ptr: *const u8) -> Option<&'a [u8; 32]> {
    // SAFETY: NULL or 32 readable bytes per the contract.
    unsafe { ptr.cast::<[u8; 32]>().as_ref() }
}

fn status(result: Result<(), ShareStatus>) -> i32 {
    result.err().unwrap_or(ShareStatus::Ok).number()
}

/// The zh-TW title for a status (§7.1), or "" when the status is not shown
/// to users. Static, NUL-terminated UTF-8.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn mpl_share_title(status: i32) -> *const c_char {
    ShareStatus::from_number(status).and_then(ShareStatus::title).unwrap_or(EMPTY).as_ptr()
}

/// The zh-TW description for a status (§7.1), or "". Static, NUL-terminated.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn mpl_share_description(status: i32) -> *const c_char {
    ShareStatus::from_number(status).and_then(ShareStatus::description).unwrap_or(EMPTY).as_ptr()
}

/// Checks one work against an installed `blocklist.bin` without allocating.
/// Each key is optional (NULL): `share_id` is the NUL-terminated 20-byte ID,
/// the hashes are 32 bytes. An empty blocklist blocks nothing. Returns 0, 3
/// (blocked), 7 (the file is not a blocklist) or 9 (malformed share ID).
///
/// # Safety
/// `bin` holds `len` readable bytes; non-null `share_id` is NUL-terminated;
/// non-null hashes point to 32 readable bytes.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_blocklist_check(
    bin: *const u8,
    len: usize,
    share_id: *const c_char,
    content_hash: *const u8,
    struct_hash: *const u8,
) -> i32 {
    catch_unwind(|| {
        // SAFETY: per this function's contract.
        let Some(bin) = (unsafe { input_bytes(bin, len) }) else {
            return ShareStatus::Argument.number();
        };
        let id = if share_id.is_null() {
            None
        } else {
            // SAFETY: non-null and NUL-terminated per the contract.
            let text = unsafe { CStr::from_ptr(share_id) };
            match ShareId::parse(text.to_bytes()) {
                Some(id) => Some(id),
                None => return ShareStatus::Argument.number(),
            }
        };
        if bin.is_empty() {
            return ShareStatus::Ok.number();
        }
        let Some(list) = Blocklist::parse(bin) else {
            return ShareStatus::BlocklistInvalid.number();
        };
        // SAFETY: NULL or 32 readable bytes per the contract.
        let content = unsafe { hash_arg(content_hash) };
        // SAFETY: NULL or 32 readable bytes per the contract.
        let structure = unsafe { hash_arg(struct_hash) };
        let blocked = list.blocks(id.as_ref(), content, structure);
        if blocked { ShareStatus::Blocked } else { ShareStatus::Ok }.number()
    })
    .unwrap_or(ShareStatus::Argument.number())
}

/// Decides whether a downloaded snapshot may replace the installed one
/// (`current`, empty when none). 0: write `incoming` atomically as
/// `blocklist.bin` (its `seq` is stored in `seq_out` when non-null); 7: not
/// signed by a key of `keys` (33-byte records `key_id ‖ public key`) or
/// malformed; 8: older than `current`; 9: bad arguments.
///
/// # Safety
/// Each pointer/length pair is readable; `seq_out` is NULL or writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mpl_blocklist_apply(
    current: *const u8,
    current_len: usize,
    incoming: *const u8,
    incoming_len: usize,
    keys: *const u8,
    keys_len: usize,
    seq_out: *mut u64,
) -> i32 {
    catch_unwind(|| {
        // SAFETY: per this function's contract.
        let current = unsafe { input_bytes(current, current_len) };
        // SAFETY: per this function's contract.
        let incoming = unsafe { input_bytes(incoming, incoming_len) };
        // SAFETY: per this function's contract.
        let keys = unsafe { input_bytes(keys, keys_len) };
        let (Some(current), Some(incoming), Some(keys)) = (current, incoming, keys) else {
            return ShareStatus::Argument.number();
        };
        let Some(ring) = ShareKeyring::parse(keys) else {
            return ShareStatus::Argument.number();
        };
        let result = blocklist::apply(current, incoming, &ring).map(|seq| {
            // SAFETY: NULL or writable per the contract.
            if let Some(out) = unsafe { seq_out.as_mut() } {
                *out = seq;
            }
        });
        status(result)
    })
    .unwrap_or(ShareStatus::Argument.number())
}

#[cfg(feature = "script")]
pub use script_share::*;

#[cfg(feature = "script")]
mod script_share {
    use super::*;
    use meowpuut_script::share::share_forms;
    use meowpuut_skin::share::{content_hash, decode_code, struct_hash, ShareEnvelopeV1};

    /// What a verified share code says (`mpl_share_verify`). Strings are
    /// NUL-terminated.
    #[repr(C)]
    pub struct MplShareInfo {
        /// Signing key ID.
        pub key_id: u8,
        /// 1 when `struct_hash` is present.
        pub has_struct_hash: u8,
        /// `shr_…`, 20 ASCII bytes and a NUL.
        pub share_id: [u8; 21],
        /// Unix seconds.
        pub issued_at: u64,
        /// `content_hash` of the work.
        pub content_hash: [u8; 32],
        /// `struct_hash`, zero when absent.
        pub struct_hash: [u8; 32],
        /// Host id, NUL-terminated.
        pub host: [u8; 256],
    }

    impl MplShareInfo {
        fn fill(&mut self, env: &ShareEnvelopeV1) {
            self.key_id = env.key_id;
            self.has_struct_hash = u8::from(env.struct_hash.is_some());
            self.share_id = [0; 21];
            self.share_id[..ShareId::LEN].copy_from_slice(env.share_id.as_bytes());
            self.issued_at = env.issued_at;
            self.content_hash = env.content_hash;
            self.struct_hash = env.struct_hash.unwrap_or([0; 32]);
            self.host = [0; 256];
            self.host[..env.host.len()].copy_from_slice(env.host.as_bytes());
        }
    }

    /// The verification of §5.1, in order: structure, signature, hashes of
    /// the content received, then the local blocklist. The envelope comes
    /// back once its signature verified; the canonical source only on `Ok`.
    pub(crate) fn verify_code(code: &str, ring: &ShareKeyring, bin: &[u8]) -> (ShareStatus, Option<ShareEnvelopeV1>, Option<String>) {
        let decoded = match decode_code(code) {
            Ok(decoded) => decoded,
            Err(status) => return (status, None, None),
        };
        let env = decoded.envelope;
        if let Err(status) = env.verify(ring) {
            return (status, None, None);
        }
        let Ok(forms) = share_forms(&decoded.source) else {
            return (ShareStatus::BadSignature, None, None);
        };
        let content = content_hash(&forms.canonical, &[]);
        let structure = struct_hash(forms.structure.as_deref());
        if let Err(status) = env.check_hashes(&content, structure.as_ref()) {
            return (status, None, None);
        }
        if !bin.is_empty() {
            let Some(list) = Blocklist::parse(bin) else {
                return (ShareStatus::BlocklistInvalid, Some(env), None);
            };
            if list.blocks(Some(&env.share_id), Some(&content), structure.as_ref()) {
                return (ShareStatus::Blocked, Some(env), None);
            }
        }
        (ShareStatus::Ok, Some(env), Some(forms.canonical))
    }

    /// Verifies a pasted `MPTS1-` code against the keys (33-byte records)
    /// and the installed `blocklist.bin` (empty when none). Returns 0, 3, 5,
    /// 7 or 9. `info` (nullable) is filled once the signature verified (also
    /// for 3 and 7). On 0, a non-null `source_out` receives the canonical
    /// source (owned UTF-8, free with `mpl_free_json`).
    ///
    /// # Safety
    /// Each pointer/length pair is readable; `info` and `source_out` are NULL
    /// or writable.
    #[allow(unsafe_code)]
    #[no_mangle]
    pub unsafe extern "C" fn mpl_share_verify(
        code: *const u8,
        code_len: usize,
        keys: *const u8,
        keys_len: usize,
        bin: *const u8,
        bin_len: usize,
        info: *mut MplShareInfo,
        source_out: *mut *mut c_char,
    ) -> i32 {
        catch_unwind(|| {
            // SAFETY: per this function's contract.
            let code = unsafe { input_bytes(code, code_len) };
            // SAFETY: per this function's contract.
            let keys = unsafe { input_bytes(keys, keys_len) };
            // SAFETY: per this function's contract.
            let bin = unsafe { input_bytes(bin, bin_len) };
            let (Some(code), Some(keys), Some(bin)) = (code, keys, bin) else {
                return ShareStatus::Argument.number();
            };
            let (Ok(code), Some(ring)) = (std::str::from_utf8(code), ShareKeyring::parse(keys)) else {
                return ShareStatus::Argument.number();
            };
            let (status, env, source) = verify_code(code, &ring, bin);
            // SAFETY: NULL or writable per the contract.
            if let (Some(info), Some(env)) = (unsafe { info.as_mut() }, &env) {
                info.fill(env);
            }
            // SAFETY: NULL or writable per the contract.
            if let (Some(out), Some(source)) = (unsafe { source_out.as_mut() }, source) {
                // A canonical source holds no NUL (the front end rejects it).
                *out = CString::new(source).map_or(ptr::null_mut(), CString::into_raw);
            }
            status.number()
        })
        .unwrap_or(ShareStatus::Argument.number())
    }

    /// The share hashes of a local script (no image assets): `content_hash`
    /// into `content_out` (32 bytes, required), `struct_hash` into
    /// `struct_out` (32 bytes, nullable) with `*has_struct_out` 1, or 0 for a
    /// trivial or legacy script. Returns 0, or 9 when the input is no
    /// shareable script.
    ///
    /// # Safety
    /// `src` holds `len` readable bytes; `content_out` is writable for 32
    /// bytes; `struct_out` and `has_struct_out` are NULL or writable.
    #[allow(unsafe_code)]
    #[no_mangle]
    pub unsafe extern "C" fn mpl_share_hashes(
        src: *const u8,
        len: usize,
        content_out: *mut u8,
        struct_out: *mut u8,
        has_struct_out: *mut u8,
    ) -> i32 {
        catch_unwind(|| {
            // SAFETY: per this function's contract.
            let Some(src) = (unsafe { input_bytes(src, len) }) else {
                return ShareStatus::Argument.number();
            };
            // SAFETY: NULL or writable for 32 bytes per the contract.
            let Some(content_out) = (unsafe { content_out.cast::<[u8; 32]>().as_mut() }) else {
                return ShareStatus::Argument.number();
            };
            let Some(forms) = std::str::from_utf8(src).ok().and_then(|s| share_forms(s).ok()) else {
                return ShareStatus::Argument.number();
            };
            *content_out = content_hash(&forms.canonical, &[]);
            let structure = struct_hash(forms.structure.as_deref());
            // SAFETY: NULL or writable for 32 bytes per the contract.
            if let (Some(out), Some(hash)) = (unsafe { struct_out.cast::<[u8; 32]>().as_mut() }, structure) {
                *out = hash;
            }
            // SAFETY: NULL or writable per the contract.
            if let Some(flag) = unsafe { has_struct_out.as_mut() } {
                *flag = u8::from(structure.is_some());
            }
            ShareStatus::Ok.number()
        })
        .unwrap_or(ShareStatus::Argument.number())
    }
}
