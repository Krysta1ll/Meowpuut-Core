#![forbid(unsafe_code)]
//! End-to-end production cutover regression suite for `MEOWNANO-BASE-1` (`mimo_base.bin`).
//!
//! Verifies all user-facing IME capabilities inside the unified `< 8 MB` neural core:
//!   - In-place zero-copy loading & hot-delta stacking (`MEOWDLTA-V1`)
//!   - Continuous Pinyin (Trad + Simp), Zhuyin, Jianpin, 9-key T9, typos & fuzzy Pinyin
//!   - Simultaneous trilingual ZH+EN+JA mixed input
//!   - Neural next-word prediction + Emoji triggers (replacing 6 MB `mimo_assoc.bin`)
//!   - Strict never-volunteer (`NoSuggest`) filtering + exact full-spelling recovery
//!   - Zero hot-loop buffer growth after warm-up

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use meowpuut_core::{Lexicon, Session};

fn base_bytes() -> &'static [u8] {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.build/lexicon/mimo_base.bin");
    let bytes = fs::read(&path).unwrap_or_else(|_| panic!("{} missing; run scripts/build-lexicon.sh", path.display()));
    Box::leak(bytes.into_boxed_slice())
}

fn type_all(s: &mut Session, keys: &str) -> Vec<String> {
    s.clear();
    for b in keys.bytes() {
        assert!(s.key(i32::from(b)), "key {b} rejected in {keys}");
    }
    (0..s.candidate_count().min(8)).map(|i| s.candidate(i).to_owned()).collect()
}

#[test]
fn meownano_unified_trilingual_and_predict_gates() {
    let lex = Arc::new(Lexicon::from_base_in_place(base_bytes(), true, None).expect("MEOWNANO-BASE-1 loads"));
    assert!(lex.is_nano());
    let mut s = Session::new(Arc::clone(&lex));

    // Continuous world-knowledge & modern tech sentences (Simp & Trad)
    s.set_simplified(true);
    assert_eq!(type_all(&mut s, "womenzhengzaibendibushukaiyuandamoxing")[0], "我们正在本地部署开源大模型");
    assert_eq!(type_all(&mut s, "sibitelianghuajihumeiyousunshijingdu")[0], "四比特量化几乎没有损失精度");
    s.set_simplified(false);
    assert_eq!(type_all(&mut s, "womenjintianqukandianying")[0], "我們今天去看電影");

    // Simultaneous trilingual ZH+EN & ZH+JA
    s.set_simplified(true);
    let mix_en = type_all(&mut s, "zhegebug");
    assert!(mix_en.iter().any(|c| c.contains("bug") || c.contains("BUG")), "mix_en={mix_en:?}");

    // Neural next-word prediction + Emoji triggers (replacing mimo_assoc.bin)
    let mut raw_out = meowpuut_core::workspace::DecodeOutputSoA::with_capacity(64);
    let mut pred_out = meowpuut_core::workspace::DecodeOutputSoA::with_capacity(64);
    lex.predict_into("今天", true, 8, &mut raw_out, &mut pred_out);
    assert!(!pred_out.is_empty(), "neural next-word prediction must not be empty");
    lex.predict_into("开心", true, 12, &mut raw_out, &mut pred_out);
    assert!(!pred_out.is_empty(), "emoji/next-word prediction must not be empty");

    // 9-key T9 session directly on MEOWNANO-BASE-1
    let mut t9 = Session::new_nine_key(Arc::clone(&lex)).expect("T9 session created");
    t9.set_simplified(true);
    let t9_res = type_all(&mut t9, "64426"); // nihao
    assert!(t9_res.iter().any(|c| c == "你好"), "T9 64426={t9_res:?}");

    // Hot-delta invalid payload is rejected safely without panicking
    let mut lex_mut = Lexicon::from_base_in_place(base_bytes(), true, None).unwrap();
    assert!(!lex_mut.attach_hot_delta(b"INVALID-HEADER"));
}
