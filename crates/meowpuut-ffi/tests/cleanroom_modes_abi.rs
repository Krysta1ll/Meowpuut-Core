//! C ABI integration tests for clean-room Shuangpin, Cangjie, and Sucheng modes.

use std::ffi::CStr;
use std::path::Path;
use std::ptr::{null, null_mut};

use meowpuut_ffi::*;

#[allow(unsafe_code)]
unsafe fn cstr(ptr: *const std::ffi::c_char) -> &'static str {
    // SAFETY: test helpers inspect NUL-terminated static or session-owned pointers before mutating.
    unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .expect("valid UTF-8 C string")
}

#[test]
#[allow(unsafe_code)]
fn shuangpin_c_abi_presets_custom_keymap_and_hints() {
    let py_tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "bai\tbai2\t白\t白\t5000\n",
        "hao\thao3\t好\t好\t4800\n",
        "ni\tni3\t你\t你\t5000\n",
        "nihao\tni3hao3\t你好\t你好\t5400\n",
    );
    let zy_tsv = "MEOWPUUT-ZHUYIN-1\n5\t5 \t的\t的\t5000\n";

    // SAFETY: valid pointers from Rust slices/CStrs, destroyed once at test end.
    unsafe {
        let py_lex = mpn_lexicon_create(py_tsv.as_ptr().cast(), py_tsv.len());
        let zy_lex = mpn_lexicon_create(zy_tsv.as_ptr().cast(), zy_tsv.len());
        assert!(!py_lex.is_null());
        assert!(!zy_lex.is_null());

        // Reject NULL, invalid presets, and Zhuyin lexicons.
        assert!(mpn_shuangpin_session_create(null(), 0).is_null());
        assert!(mpn_shuangpin_session_create(py_lex, -1).is_null());
        assert!(mpn_shuangpin_session_create(py_lex, 3).is_null());
        assert!(mpn_shuangpin_session_create(zy_lex, 0).is_null());

        // All 3 clean-room presets construct cleanly; test NationalStandard (1).
        for preset in [0, 1, 2] {
            let s = mpn_shuangpin_session_create(py_lex, preset);
            assert!(!s.is_null(), "preset {preset} failed");
            mpn_session_destroy(s);
        }

        let s = mpn_shuangpin_session_create(py_lex, 1);
        assert!(!s.is_null());
        for &b in b"nihk" {
            assert_eq!(mpn_key(s, i32::from(b)), 1);
        }
        assert_eq!(cstr(mpn_preedit(s)), "nihk");
        assert!(mpn_candidate_count(s) >= 1);
        assert_eq!(cstr(mpn_candidate(s, 0)), "你好");

        mpn_shuangpin_set_expanded_preedit(s, 1);
        assert_eq!(cstr(mpn_preedit(s)), "ni'hao");

        // Keymap validation & runtime keymap swap (multi-final 'd' = ai/iang/uang).
        assert_eq!(mpn_shuangpin_validate_keymap(null()), 0);
        assert_eq!(
            mpn_shuangpin_validate_keymap(c"MPSP1:9:viu:aoelzkbjfhgriwxcqmndysuwoyvrpdsvtrp".as_ptr()),
            0
        );
        let custom_spec = c"preset=national;zh=v;ch=i;sh=u;ai=d";
        assert_eq!(mpn_shuangpin_validate_keymap(custom_spec.as_ptr()), 1);
        assert_eq!(mpn_shuangpin_set_keymap(s, custom_spec.as_ptr()), 1);

        let hint_d = cstr(mpn_shuangpin_key_hint(s, i32::from(b'd')));
        assert!(hint_d.contains("ai") && hint_d.contains("iang") && hint_d.contains("uang"));
        assert_eq!(cstr(mpn_shuangpin_key_hint(null_mut(), i32::from(b'd'))), "");

        mpn_clear(s);
        assert_eq!(mpn_key(s, i32::from(b'b')), 1);
        assert_eq!(mpn_key(s, i32::from(b'd')), 1);
        assert_eq!(cstr(mpn_candidate(s, 0)), "白");

        mpn_session_destroy(s);
        mpn_lexicon_destroy(py_lex);
        mpn_lexicon_destroy(zy_lex);
    }
}

#[test]
#[allow(unsafe_code)]
fn cangjie_and_sucheng_c_abi_wildcards_simplified_and_smart_context() {
    let bin_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../DataSources/mimo-cangjie/mimo_cangjie.bin");
    let bin_bytes = std::fs::read(&bin_path).expect("read mimo_cangjie.bin");
    let cj_tsv = concat!(
        "MEOWPUUT-CANGJIE-1\n",
        "abc\t甲\t甲\t9000\n",
        "adc\t乙\t乙\t4000\n",
    );
    let ctx_tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "jia\tjia3\t甲\t甲\t5000\n",
        "jin\tjin1\t今\t今\t5000\n",
        "yi\tyi3\t乙\t乙\t5000\n",
        "# context\n",
        "今乙\t950\n",
    );

    // SAFETY: valid pointers from Rust slices/CStrs, destroyed once at test end.
    unsafe {
        assert!(mpn_cangjie_lexicon_create(null(), 0).is_null());
        assert!(mpn_cangjie_lexicon_create(c"bad".as_ptr(), 3).is_null());
        mpn_cangjie_lexicon_destroy(null_mut());

        let cj_bin = mpn_cangjie_lexicon_create(bin_bytes.as_ptr().cast(), bin_bytes.len());
        let cj_small = mpn_cangjie_lexicon_create(cj_tsv.as_ptr().cast(), cj_tsv.len());
        let py_lex = mpn_lexicon_create(ctx_tsv.as_ptr().cast(), ctx_tsv.len());
        assert!(!cj_bin.is_null());
        assert!(!cj_small.is_null());
        assert!(!py_lex.is_null());

        assert!(mpn_cangjie_session_create(null(), null(), 0).is_null());
        assert!(mpn_cangjie_session_create(cj_bin, null(), 3).is_null());

        // 1. Cangjie full mode without Pinyin lexicon (`wirm` -> 國 / 国, `azc` wildcard).
        let cj_s = mpn_cangjie_session_create(cj_bin, null(), 0);
        assert!(!cj_s.is_null());
        for &b in b"wirm" {
            assert_eq!(mpn_key(cj_s, i32::from(b)), 1);
        }
        assert_eq!(cstr(mpn_preedit(cj_s)), "田戈口一");
        assert_eq!(cstr(mpn_candidate(cj_s, 0)), "國");
        mpn_set_simplified(cj_s, 1);
        assert_eq!(cstr(mpn_candidate(cj_s, 0)), "国");
        mpn_set_simplified(cj_s, 0);

        mpn_clear(cj_s);
        for &b in b"azc" {
            assert_eq!(mpn_key(cj_s, i32::from(b)), 1);
        }
        assert_eq!(cstr(mpn_preedit(cj_s)), "日重金");
        assert!(mpn_candidate_count(cj_s) >= 1);
        mpn_session_destroy(cj_s);

        // 2. Sucheng TraditionalFixed (1) vs SmartContext (2) with context boost.
        let fixed = mpn_cangjie_session_create(cj_small, py_lex, 1);
        let smart = mpn_cangjie_session_create(cj_small, py_lex, 2);
        assert!(!fixed.is_null());
        assert!(!smart.is_null());

        mpn_set_segment_context(fixed, c"今".as_ptr());
        mpn_set_segment_context(smart, c"今".as_ptr());
        for &b in b"ac" {
            assert_eq!(mpn_key(fixed, i32::from(b)), 1);
            assert_eq!(mpn_key(smart, i32::from(b)), 1);
        }
        assert_eq!(cstr(mpn_candidate(fixed, 0)), "甲");
        assert_eq!(cstr(mpn_candidate(smart, 0)), "乙");

        // 3. Reverse Cangjie code hint, lexicon-less empty sentinel safety, and runtime mode switching.
        let mut hint_buf = [0 as std::ffi::c_char; 64];
        let hint_len = mpn_cangjie_code_hint(cj_bin, c"國".as_ptr(), hint_buf.as_mut_ptr(), hint_buf.len());
        assert!(hint_len > 0);
        assert_eq!(cstr(hint_buf.as_ptr()), "田戈口一 (wirm)");

        let no_lex_cj = mpn_cangjie_session_create(cj_bin, null(), 0);
        assert_eq!(mpn_session_mode(no_lex_cj), 4);
        assert_eq!(mpn_lookup_exact(no_lex_cj, c"a".as_ptr(), 0, 16), 0);
        assert_eq!(mpn_cangjie_set_mode(no_lex_cj, 1), 1);
        assert_eq!(mpn_session_mode(no_lex_cj), 5);
        for &b in b"wi" {
            assert_eq!(mpn_key(no_lex_cj, i32::from(b)), 1);
        }
        assert_eq!(cstr(mpn_candidate(no_lex_cj, 0)), "團");
        for i in 0..mpn_candidate_count(no_lex_cj).min(10) {
            assert_ne!(cstr(mpn_candidate(no_lex_cj, i)), "国");
        }
        mpn_clear(no_lex_cj);
        for &b in b"wm" {
            assert_eq!(mpn_key(no_lex_cj, i32::from(b)), 1);
        }
        assert!((0..mpn_candidate_count(no_lex_cj).min(6)).any(|i| cstr(mpn_candidate(no_lex_cj, i)) == "國"));
        mpn_set_simplified(no_lex_cj, 1);
        assert_eq!(mpn_lookup_exact(no_lex_cj, c"a".as_ptr(), 1, 16), 0);
        mpn_session_destroy(no_lex_cj);

        let switch_s = mpn_session_create(py_lex);
        assert_eq!(mpn_session_mode(switch_s), 0);
        assert_eq!(mpn_session_switch_cangjie(switch_s, cj_bin, 2), 1);
        assert_eq!(mpn_session_mode(switch_s), 6);
        assert_eq!(mpn_session_switch_shuangpin(switch_s, 1), 1);
        assert_eq!(mpn_session_mode(switch_s), 3);
        assert_eq!(mpn_session_switch_nine_key(switch_s), 1);
        assert_eq!(mpn_session_mode(switch_s), 2);
        assert_eq!(mpn_session_switch_phonetic(switch_s), 1);
        assert_eq!(mpn_session_mode(switch_s), 0);
        mpn_session_destroy(switch_s);

        mpn_session_destroy(fixed);
        mpn_session_destroy(smart);
        mpn_lexicon_destroy(py_lex);
        mpn_cangjie_lexicon_destroy(cj_small);
        mpn_cangjie_lexicon_destroy(cj_bin);
    }
}
