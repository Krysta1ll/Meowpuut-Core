//! C ABI tests for `mkd_thm_compile_with_options` (sound sizes and `motionBg` assets + rest stills).
#![cfg(feature = "kdl")]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::ffi::CStr;
use std::ptr::{null, null_mut};

use meowpuut_ffi::kdl::thm::{mkd_thm_compile_with_options, mkd_thm_verify, MKDThmCompileOptions, MKDThmSoundAsset};
use meowpuut_ffi::kdl::{mkd_free_buffer, MKDBuffer};

const BASE: &str = "@meow 8.0 for keyboard.theme

palette light {
  deck: #EFE6DE -> #E3D9D0 @ 180deg
  bar: #F4EEE8 ink #2B2520 / #7A7068
  pill: #3E6B68 -> #2E5250 text #FFFFFF
  keys: #F6F1EC util #E4DCD4 text #2B2520 border #CFC5BB accent #3E6B68
}
";

#[repr(C)]
struct RawBuffer {
    data: *const u8,
    len: usize,
    cap: usize,
}

fn empty_buf() -> MKDBuffer {
    unsafe { std::mem::zeroed() }
}

fn take_buf(mut b: MKDBuffer) -> Vec<u8> {
    let raw = unsafe { std::ptr::read(std::ptr::addr_of!(b).cast::<RawBuffer>()) };
    let out = if raw.data.is_null() || raw.len == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(raw.data, raw.len) }.to_vec()
    };
    unsafe { mkd_free_buffer(&mut b) };
    out
}

fn take_diag(diag: *mut u8, diag_len: usize) -> String {
    if diag.is_null() {
        return String::new();
    }
    let s = unsafe { CStr::from_ptr(diag.cast()) }.to_string_lossy().into_owned();
    assert_eq!(s.len(), diag_len);
    drop(unsafe { std::ffi::CString::from_raw(diag.cast()) });
    s
}

#[test]
fn compile_with_options_resolves_feel_sound_size() {
    let sound_sha = [0x11u8; 32];
    let sound_hex: String = sound_sha.iter().map(|b| format!("{b:02x}")).collect();
    let src = format!("{BASE}feel {{\n  sound: snd:{sound_hex} gain 80%\n  cue: letter sound 0\n}}\n");

    let mut out_thm = empty_buf();
    let mut diag: *mut u8 = null_mut();
    let mut diag_len = 0usize;
    let rc_missing = unsafe {
        mkd_thm_compile_with_options(
            src.as_ptr(),
            src.len(),
            null(),
            0,
            null(),
            null(),
            0,
            0,
            0,
            null(),
            0,
            &mut out_thm,
            null_mut(),
            null_mut(),
            &mut diag,
            &mut diag_len,
        )
    };
    assert_eq!(rc_missing, -1);
    let diag_str = take_diag(diag, diag_len);
    assert!(!diag_str.is_empty(), "expected non-empty diag_json for missing sound");

    let bad_opts = MKDThmCompileOptions {
        struct_size: 4,
        flags: 0,
        sounds: null(),
        sound_count: 0,
        motion_bgs: null(),
        motion_bg_count: 0,
        cancel: null(),
        deadline_ms: 0,
    };
    let rc_bad_size = unsafe {
        mkd_thm_compile_with_options(
            src.as_ptr(),
            src.len(),
            null(),
            0,
            &bad_opts,
            null(),
            0,
            0,
            0,
            null(),
            0,
            &mut out_thm,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    assert_eq!(rc_bad_size, -1);

    let sounds = [MKDThmSoundAsset { sha256: sound_sha, byte_len: 4096 }];
    let opts = MKDThmCompileOptions {
        struct_size: std::mem::size_of::<MKDThmCompileOptions>() as u32,
        flags: 0,
        sounds: sounds.as_ptr(),
        sound_count: sounds.len(),
        motion_bgs: null(),
        motion_bg_count: 0,
        cancel: null(),
        deadline_ms: 0,
    };
    let mut out_stills = empty_buf();
    diag = null_mut();
    diag_len = 0;
    let rc_ok = unsafe {
        mkd_thm_compile_with_options(
            src.as_ptr(),
            src.len(),
            null(),
            0,
            &opts,
            null(),
            0,
            0,
            0,
            null(),
            0,
            &mut out_thm,
            null_mut(),
            &mut out_stills,
            &mut diag,
            &mut diag_len,
        )
    };
    assert_eq!(rc_ok, 0, "unexpected compile error: {}", take_diag(diag, diag_len));
    assert!(diag.is_null());

    let thm_bytes = take_buf(out_thm);
    assert_eq!(unsafe { mkd_thm_verify(thm_bytes.as_ptr(), thm_bytes.len()) }, 0);

    let stills_bytes = take_buf(out_stills);
    assert_eq!(stills_bytes, 0u32.to_le_bytes());
}

#[cfg(feature = "motion-decode")]
#[test]
fn compile_with_options_decodes_motion_bg_and_emits_stills() {
    // Minimal valid 2-frame 2x2 GIF89a (500 ms per frame, gentle grey 40 and 60).
    const GIF: [u8; 66] = [
        71, 73, 70, 56, 57, 97, 2, 0, 2, 0, 128, 0, 0, 40, 40, 40, 60, 60, 60, 33, 249, 4, 0, 50, 0, 0, 0, 44, 0, 0,
        0, 0, 2, 0, 2, 0, 0, 2, 2, 132, 81, 0, 33, 249, 4, 0, 50, 0, 0, 0, 44, 0, 0, 0, 0, 2, 0, 2, 0, 0, 2, 2, 140, 83,
        0, 59,
    ];
    const GIF_SHA: [u8; 32] = [
        40, 181, 73, 117, 140, 104, 55, 113, 27, 238, 219, 108, 219, 220, 253, 249, 211, 152, 162, 99, 83, 45, 222,
        172, 32, 176, 232, 44, 74, 96, 186, 141,
    ];
    let hex: String = GIF_SHA.iter().map(|b| format!("{b:02x}")).collect();
    let src = format!("{BASE}surface {{\n  motionBg: img:{hex} gif scrim 30% rest 1 fps 2 delta 0% px 2 2\n}}\n");

    let mut out_thm = empty_buf();
    let mut out_stills = empty_buf();
    let mut diag: *mut u8 = null_mut();
    let mut diag_len = 0usize;
    let rc_missing = unsafe {
        mkd_thm_compile_with_options(
            src.as_ptr(),
            src.len(),
            null(),
            0,
            null(),
            null(),
            0,
            0,
            0,
            null(),
            0,
            &mut out_thm,
            null_mut(),
            &mut out_stills,
            &mut diag,
            &mut diag_len,
        )
    };
    assert_ne!(rc_missing, 0);
    let diag_str = take_diag(diag, diag_len);
    assert!(!diag_str.is_empty(), "expected non-empty diag_json when motionBg asset omitted");

    let motions = [meowpuut_ffi::kdl::thm::MKDThmMotionAsset { sha256: GIF_SHA, bytes: GIF.as_ptr(), len: GIF.len() }];
    let opts = MKDThmCompileOptions {
        struct_size: std::mem::size_of::<MKDThmCompileOptions>() as u32,
        flags: 0,
        sounds: null(),
        sound_count: 0,
        motion_bgs: motions.as_ptr(),
        motion_bg_count: motions.len(),
        cancel: null(),
        deadline_ms: 0,
    };
    diag = null_mut();
    diag_len = 0;
    let rc_ok = unsafe {
        mkd_thm_compile_with_options(
            src.as_ptr(),
            src.len(),
            null(),
            0,
            &opts,
            null(),
            0,
            0,
            0,
            null(),
            0,
            &mut out_thm,
            null_mut(),
            &mut out_stills,
            &mut diag,
            &mut diag_len,
        )
    };
    assert_eq!(rc_ok, 0, "unexpected compile error: {}", take_diag(diag, diag_len));
    assert!(diag.is_null());

    let thm_bytes = take_buf(out_thm);
    assert_eq!(unsafe { mkd_thm_verify(thm_bytes.as_ptr(), thm_bytes.len()) }, 0);

    let stills = take_buf(out_stills);
    assert!(stills.len() > 4 + 32 + 4 + 8, "expected serialized rest still PNG");
    let count = u32::from_le_bytes(stills[0..4].try_into().unwrap());
    assert_eq!(count, 1);
    let png_len = u32::from_le_bytes(stills[36..40].try_into().unwrap()) as usize;
    assert_eq!(stills.len(), 40 + png_len);
    assert_eq!(&stills[40..48], b"\x89PNG\r\n\x1a\n");
}
