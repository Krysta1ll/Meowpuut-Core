//! C ABI integration tests for Open UGC Theme Studio (`mps_theme_*`).
//! Run: cargo test -p meowpuut-ffi --features skin --test ugc_theme_abi
#![cfg(feature = "skin")]
#![allow(unsafe_code)]

use std::ffi::{CStr, CString};
use std::path::PathBuf;
use std::ptr::null_mut;

use meowpuut_ffi::skin::*;
use serde_json::Value;

fn text(buf: &[u8]) -> String {
    CStr::from_bytes_until_nul(buf).unwrap().to_string_lossy().into_owned()
}

#[test]
fn ugc_theme_c_abi_roundtrip() {
    assert!(mps_theme_max_package_len() > 4 * 1024 * 1024);

    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("ugc-theme-abi-{}", std::process::id()));
    let dir2 = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("ugc-theme-abi-2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);

    let themes_dir = CString::new(dir.to_str().unwrap()).unwrap();
    let themes_dir2 = CString::new(dir2.to_str().unwrap()).unwrap();
    let id = CString::new("neon_cat").unwrap();
    let name = CString::new("霓虹小貓").unwrap();
    let mut out = vec![0u8; MPS_RESULT_CAP];

    // 1. Generate starter JSON.
    // SAFETY: live NUL-terminated C strings and output buffer of stated cap.
    let rc = unsafe { mps_theme_default_json(id.as_ptr(), name.as_ptr(), out.as_mut_ptr().cast(), out.len()) };
    assert_eq!(rc, MPS_OK, "{}", text(&out));
    let starter = CString::new(text(&out)).unwrap();

    // 2. Validate JSON.
    // SAFETY: live C string and output buffer.
    let rc = unsafe { mps_theme_validate_json(starter.as_ptr(), out.as_mut_ptr().cast(), out.len()) };
    assert_eq!(rc, MPS_OK, "{}", text(&out));
    let validated: Value = serde_json::from_str(&text(&out)).unwrap();
    assert_eq!(validated["theme"]["meta"]["id"], "neon_cat");

    // 3. Encode & decode MPT2 share code, plus export & decode @meow 2.1 script.
    let mut code_buf = vec![0u8; 16 * 1024];
    // SAFETY: live C string and output buffer.
    let rc = unsafe { mps_theme_encode_code(starter.as_ptr(), code_buf.as_mut_ptr().cast(), code_buf.len()) };
    assert_eq!(rc, MPS_OK, "{}", text(&code_buf));
    let share_code_str = text(&code_buf);
    assert!(share_code_str.starts_with("MPT2-"));
    let share_code = CString::new(share_code_str).unwrap();

    // SAFETY: live C string and output buffer.
    let rc = unsafe { mps_theme_decode_code(share_code.as_ptr(), out.as_mut_ptr().cast(), out.len()) };
    assert_eq!(rc, MPS_OK, "{}", text(&out));

    // 3b. Export @meow 2.1 script and decode it through mps_theme_decode_code.
    let mut script_buf = vec![0u8; 16 * 1024];
    // SAFETY: live C string and output buffer.
    let rc = unsafe { mps_theme_export_script(starter.as_ptr(), script_buf.as_mut_ptr().cast(), script_buf.len()) };
    assert_eq!(rc, MPS_OK, "{}", text(&script_buf));
    let script_str = text(&script_buf);
    assert!(script_str.contains("@meow 6.0"));
    assert!(!script_str.contains("霓虹小貓"));
    let script_c = CString::new(script_str).unwrap();
    // SAFETY: live C string and output buffer.
    let rc = unsafe { mps_theme_decode_code(script_c.as_ptr(), out.as_mut_ptr().cast(), out.len()) };
    assert_eq!(rc, MPS_OK, "{}", text(&out));

    // 4. Buffer-too-small on install_code must return MPS_E_BUFFER (27) without installing.
    let mut tiny = [0u8; 8];
    // SAFETY: live C strings and tiny output buffer.
    let rc = unsafe { mps_theme_install_code(share_code.as_ptr(), themes_dir.as_ptr(), tiny.as_mut_ptr().cast(), tiny.len()) };
    assert_eq!(rc, 27);
    assert!(!dir.join("neon_cat").exists());

    // 5. Install via share code (anonymizes sender text/id into deterministic shared_<hash8> placeholder).
    // SAFETY: live C strings and output buffer.
    let rc = unsafe { mps_theme_install_code(share_code.as_ptr(), themes_dir.as_ptr(), out.as_mut_ptr().cast(), out.len()) };
    assert_eq!(rc, MPS_OK, "{}", text(&out));
    let installed_meta: Value = serde_json::from_str(&text(&out)).unwrap();
    let shared_id_str = installed_meta["id"].as_str().unwrap().to_string();
    assert!(shared_id_str.starts_with("shared_"));
    let shared_id = CString::new(shared_id_str).unwrap();

    // 6. Verify & list installed.
    // SAFETY: live C strings and output buffer.
    let rc = unsafe { mps_theme_verify_installed(themes_dir.as_ptr(), shared_id.as_ptr(), out.as_mut_ptr().cast(), out.len()) };
    assert_eq!(rc, MPS_OK, "{}", text(&out));
    let verified: Value = serde_json::from_str(&text(&out)).unwrap();
    assert!(verified["name"].as_str().unwrap().starts_with("自訂主題 #"));

    // SAFETY: live C string and output buffer.
    let rc = unsafe { mps_theme_list_installed(themes_dir.as_ptr(), out.as_mut_ptr().cast(), out.len()) };
    assert_eq!(rc, MPS_OK, "{}", text(&out));
    let listed: Value = serde_json::from_str(&text(&out)).unwrap();
    assert_eq!(listed["themes"].as_array().unwrap().len(), 1);

    // 7. Export to .mptheme (query size first with NULL buffer, then fill).
    let mut pkg_len = 0usize;
    // SAFETY: NULL out buffer is explicitly allowed to query required length.
    let rc = unsafe { mps_theme_export_installed(themes_dir.as_ptr(), shared_id.as_ptr(), null_mut(), 0, &mut pkg_len) };
    assert_eq!(rc, 27);
    assert!(pkg_len > 42);

    let mut pkg = vec![0u8; pkg_len];
    let mut written = 0usize;
    // SAFETY: live output buffer of size `pkg_len`.
    let rc = unsafe { mps_theme_export_installed(themes_dir.as_ptr(), shared_id.as_ptr(), pkg.as_mut_ptr(), pkg.len(), &mut written) };
    assert_eq!(rc, MPS_OK);
    assert_eq!(written, pkg_len);

    // 8. Install exported .mptheme into a second store directory.
    // SAFETY: live package bytes, C string, and output buffer.
    let rc = unsafe { mps_theme_install_package(pkg.as_ptr(), pkg.len(), themes_dir2.as_ptr(), out.as_mut_ptr().cast(), out.len()) };
    assert_eq!(rc, MPS_OK, "{}", text(&out));

    // 9. Remove & verify NotInstalled (23).
    // SAFETY: live C strings.
    let rc = unsafe { mps_theme_remove(themes_dir.as_ptr(), shared_id.as_ptr()) };
    assert_eq!(rc, MPS_OK);
    // SAFETY: live C strings and output buffer.
    let rc = unsafe { mps_theme_verify_installed(themes_dir.as_ptr(), shared_id.as_ptr(), out.as_mut_ptr().cast(), out.len()) };
    assert_eq!(rc, 23);

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}
