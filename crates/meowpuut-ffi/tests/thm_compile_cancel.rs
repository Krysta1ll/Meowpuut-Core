//! `mkd_thm_compile_with_options`' cancel token: a raised token stops the compile as `E-BUD-002` (not judged), a
//! compile with `MKD_THM_NO_DEADLINE` runs to its verdict, and a host built before the token
//! (`MKD_THM_COMPILE_OPTIONS_SIZE_V1`) still compiles.
#![cfg(feature = "kdl")]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::ffi::CStr;
use std::ptr::{null, null_mut};

use meowpuut_ffi::kdl::thm::{
    mkd_cancel_token_cancel, mkd_cancel_token_free, mkd_cancel_token_new, mkd_thm_compile_with_options, MKDCancelToken, MKDThmCompileOptions,
    THM_COMPILE_OPTIONS_SIZE_V1, THM_NO_DEADLINE,
};
use meowpuut_ffi::kdl::{mkd_free_buffer, MKDBuffer};

const SRC: &str = "@meow 8.0 for keyboard.theme

palette light {
  deck: #EFE6DE -> #E3D9D0 @ 180deg
  bar: #F4EEE8 ink #2B2520 / #7A7068
  pill: #3E6B68 -> #2E5250 text #FFFFFF
  keys: #F6F1E9 util #E4DCD4 text #2B2520 border #CFC5BB accent #3E6B68
}

effects {
  triggers: return burst
}
";

fn options(cancel: *const MKDCancelToken) -> MKDThmCompileOptions {
    MKDThmCompileOptions {
        struct_size: std::mem::size_of::<MKDThmCompileOptions>() as u32,
        flags: 0,
        sounds: null(),
        sound_count: 0,
        motion_bgs: null(),
        motion_bg_count: 0,
        cancel,
        deadline_ms: THM_NO_DEADLINE,
    }
}

/// The return code and the diagnostic JSON (empty on success).
fn compile(opts: *const MKDThmCompileOptions) -> (i32, String) {
    let mut out: MKDBuffer = unsafe { std::mem::zeroed() };
    let mut diag: *mut u8 = null_mut();
    let mut diag_len = 0usize;
    let rc = unsafe {
        mkd_thm_compile_with_options(SRC.as_ptr(), SRC.len(), null(), 0, opts, null(), 0, 0, 0, null(), 0, &mut out, null_mut(), null_mut(), &mut diag, &mut diag_len)
    };
    unsafe { mkd_free_buffer(&mut out) };
    let text = if diag.is_null() {
        String::new()
    } else {
        let s = unsafe { CStr::from_ptr(diag.cast()) }.to_string_lossy().into_owned();
        drop(unsafe { std::ffi::CString::from_raw(diag.cast()) });
        s
    };
    (rc, text)
}

#[test]
fn a_raised_token_stops_the_compile_unjudged() {
    let token = mkd_cancel_token_new();
    let (rc, diag) = compile(&options(token));
    assert_eq!(rc, 0, "{diag}");
    unsafe { mkd_cancel_token_cancel(token) };
    let (rc, diag) = compile(&options(token));
    assert_eq!(rc, -8, "{diag}");
    let doc: serde_json::Value = serde_json::from_str(&diag).expect("diag JSON");
    assert_eq!(doc["diagnostics"][0]["code"], "E-BUD-002", "{diag}");
    unsafe { mkd_cancel_token_free(token) };
    // Raising and freeing NULL are no-ops.
    unsafe { mkd_cancel_token_cancel(null()) };
    unsafe { mkd_cancel_token_free(null_mut()) };
}

#[test]
fn a_host_built_before_the_token_still_compiles() {
    // Exactly the bytes an older host owns, so a read past them is caught rather than hidden in the new tail.
    let full = options(null());
    let mut old = vec![0u64; THM_COMPILE_OPTIONS_SIZE_V1 / 8];
    unsafe { std::ptr::copy_nonoverlapping((&raw const full).cast::<u8>(), old.as_mut_ptr().cast::<u8>(), THM_COMPILE_OPTIONS_SIZE_V1) };
    unsafe { old.as_mut_ptr().cast::<u32>().write(THM_COMPILE_OPTIONS_SIZE_V1 as u32) };
    let (rc, diag) = compile(old.as_ptr().cast());
    assert_eq!(rc, 0, "{diag}");
    // Any other size is refused.
    let mut odd = options(null());
    odd.struct_size = THM_COMPILE_OPTIONS_SIZE_V1 as u32 + 4;
    assert_eq!(compile(&odd).0, -1);
}
