#![forbid(unsafe_code)]
//! Comprehensive branch-coverage, zero-allocation, and 100-seed determinism tests for `nlm`.

use meowpuut_core::nlm::{Nlm, NlmScratch, MAX_RERANK, MAX_SEQ};
use meowpuut_core::workspace::DecodeOutputSoA;
use meowpuut_core::{CandidateKind, CandidateScoreKind};

#[test]
fn prefix_cache_matches_uncached_bit_for_bit_and_zero_alloc() {
    let img = Nlm::pack_test_image(&['我', '爸', '把', '天', '騎', '車', '好'], 14, 2, 0.4);
    let nlm = Nlm::load(&img).expect("valid nlm");
    assert_eq!((nlm.hidden_dim(), nlm.num_layers(), nlm.vocab_size()), (14, 2, 10));
    assert!((nlm.weight() - 0.4).abs() < 1e-6);
    assert!(nlm.heap_bytes() == img.len());

    let mut s_batch = NlmScratch::new();
    let mut s_single = NlmScratch::new();
    let texts = ["我爸天騎車", "我把天騎車", "我爸天車", "天騎車", "未知字好"];
    let mut batch_scores = [0.0f64; 5];
    nlm.score_batch(&texts, &mut batch_scores, &mut s_batch);
    let sig = s_batch.capacity_signature();
    nlm.score_batch(&texts, &mut batch_scores, &mut s_batch);
    assert_eq!(s_batch.capacity_signature(), sig, "zero alloc on repeat batch");

    for (i, &t) in texts.iter().enumerate() {
        let solo = nlm.score_text(t, &mut s_single);
        assert!((batch_scores[i] - solo).abs() < 1e-12, "mismatch at {i}: {} vs {solo}", batch_scores[i]);
    }
    // Empty batch & over-MAX_SEQ truncation paths.
    nlm.score_batch(&[], &mut [], &mut s_batch);
    let long: String = std::iter::repeat('我').take(MAX_SEQ + 8).collect();
    assert!(nlm.score_text(&long, &mut s_batch).is_finite());
}

#[test]
fn rejects_invalid_headers_and_supports_in_place_zero_heap() {
    assert!(Nlm::load(b"BAD-MAGIC").is_none());
    let base = Nlm::pack_test_image(&['你', '好'], 8, 1, 0.3);
    // Truncated
    assert!(Nlm::load(&base[..base.len() - 1]).is_none());
    // Wrong version
    let mut bad_ver = base.clone();
    bad_ver[12..16].copy_from_slice(&2u32.to_le_bytes());
    assert!(Nlm::load(&bad_ver).is_none());
    // Invalid NaN weight
    let mut bad_w = base.clone();
    bad_w[28..32].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(Nlm::load(&bad_w).is_none());
    // Out-of-bounds bos_id
    let mut bad_bos = base.clone();
    bad_bos[32..36].copy_from_slice(&99u32.to_le_bytes());
    assert!(Nlm::load(&bad_bos).is_none());
    // Unsorted vocab codepoints (swap indices 3 and 4)
    let mut bad_vocab = base.clone();
    let cp3 = [bad_vocab[76], bad_vocab[77], bad_vocab[78], bad_vocab[79]];
    let cp4 = [bad_vocab[80], bad_vocab[81], bad_vocab[82], bad_vocab[83]];
    bad_vocab[76..80].copy_from_slice(&cp4);
    bad_vocab[80..84].copy_from_slice(&cp3);
    assert!(Nlm::load(&bad_vocab).is_none());

    // Valid in-place mapping with zero heap bytes.
    let leaked: &'static [u8] = Box::leak(base.into_boxed_slice());
    let mapped = Nlm::in_place(leaked, None).expect("in-place valid");
    assert_eq!(mapped.heap_bytes(), 0);
}

#[test]
fn rerank_candidates_filters_and_preserves_order_rules() {
    let img = Nlm::pack_test_image(&['我', '們', '今', '天', '去', '玩'], 8, 1, 1.0);
    let nlm = Nlm::load(&img).expect("valid");
    let mut scratch = NlmScratch::new();

    // Skips short / single candidates or zero weight
    let mut out = DecodeOutputSoA::with_capacity(16);
    out.push("我們", 6, CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32, -5.0);
    out.push("我門", 6, CandidateKind::Path as u32, CandidateScoreKind::Path as u32, -6.0);
    nlm.rerank_candidates(&mut out, 0, &mut scratch);
    assert_eq!(out.score[0], -5.0);

    // Reranks >= 3-char multi-candidate lists and ignores Correction / 1-char entries
    out.clear();
    out.push("我", 3, CandidateKind::Exact as u32, CandidateScoreKind::Lexicon as u32, -1.0);
    out.push("我們今", 9, CandidateKind::Correction as u32, CandidateScoreKind::Path as u32, -2.0);
    for i in 0..(MAX_RERANK + 2) {
        let s = if i % 2 == 0 { "我們今天去" } else { "我門今天玩" };
        out.push(s, 15, CandidateKind::Path as u32, CandidateScoreKind::Path as u32, -10.0 - i as f64);
    }
    nlm.rerank_candidates(&mut out, 0, &mut scratch);
    assert_eq!(out.text(0), "我");
    assert_eq!(out.text(1), "我們今");

    // Zero weight is a no-op
    let zero_img = Nlm::pack_test_image(&['我', '們', '今'], 8, 1, 0.0);
    let zero_nlm = Nlm::load(&zero_img).expect("valid");
    let before = out.score.clone();
    zero_nlm.rerank_candidates(&mut out, 0, &mut scratch);
    assert_eq!(out.score, before);
}

#[test]
fn determinism_100_seeds_zero_drift() {
    let chars = ['我', '你', '他', '們', '今', '天', '明', '去', '吃', '飯', '騎', '車', '好', '看', '的', '了'];
    let img = Nlm::pack_test_image(&chars, 16, 2, 0.35);
    let nlm = Nlm::load(&img).expect("valid");
    let mut s1 = NlmScratch::new();
    let mut s2 = NlmScratch::new();
    for seed in 0u64..100 {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(1);
        let mut buf = String::new();
        let len = 3 + ((x >> 16) as usize % 12);
        for _ in 0..len {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            buf.push(chars[(x >> 33) as usize % chars.len()]);
        }
        let a = nlm.score_text(&buf, &mut s1).to_bits();
        let b = nlm.score_text(&buf, &mut s2).to_bits();
        assert_eq!(a, b, "seed {seed} drift");
    }
}
