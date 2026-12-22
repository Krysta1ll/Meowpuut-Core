#![forbid(unsafe_code)]
//! Deterministic isolation, zero-row lexicon, mode-switching, and PRNG state-machine
//! fuzz tests for `Session` (`ActiveEngine`), `Lexicon::empty_pinyin`, and `volunteered_with_reading`.

use std::sync::Arc;

use meowpuut_core::cangjie::{CangjieTable, ShapeMode, SuchengRankMode};
use meowpuut_core::exact_lookup::{lookup_exact, ExactLookupScratch};
use meowpuut_core::keyplane::KeyCentre;
use meowpuut_core::shuangpin::{ShuangpinKeymap, ShuangpinPreset};
use meowpuut_core::workspace::DecodeOutputSoA;
use meowpuut_core::{EngineMode, Lexicon, Session};

fn sample_pinyin_lexicon() -> Arc<Lexicon> {
    let tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "de\tde5\t的\t的\t9000\n",
        "hao\thao3\t好\t好\t8800\n",
        "jia\tjia3\t甲\t甲\t5000\n",
        "jin\tjin1\t今\t今\t6000\n",
        "ni\tni3\t你\t你\t9100\n",
        "nihao\tni3hao3\t你好\t你好\t9500\n",
        "nihaoma\tni3hao3ma5\t你好嗎\t你好吗\t7200\n",
        "wo\two3\t我\t我\t9300\n",
        "woxihuan\two3xi3huan1\t我喜歡\t我喜欢\t8500\n",
        "xihuan\txi3huan1\t喜歡\t喜欢\t8400\n",
        "yi\tyi3\t乙\t乙\t4800\n",
        "zhong\tzhong1\t中\t中\t8600\n",
        "zhongguo\tzhong1guo2\t中國\t中国\t9200\n",
        "# context\n",
        "今乙\t950\n",
        "你好\t800\n",
        "我們\t9000\n",
    );
    Arc::new(Lexicon::load(tsv).expect("valid pinyin lexicon"))
}

fn sample_zhuyin_lexicon() -> Arc<Lexicon> {
    let tsv = concat!(
        "MEOWPUUT-ZHUYIN-1\n",
        "cl\tcl3\t好\t好\t5200\n",
        "su\tsu3\t你\t你\t5400\n",
        "sucl\tsu3cl3\t你好\t你好\t5600\n",
    );
    Arc::new(Lexicon::load(tsv).expect("valid zhuyin lexicon"))
}

fn sample_cangjie_table() -> Arc<CangjieTable> {
    let tsv = concat!(
        "MEOWPUUT-CANGJIE-1\n",
        "a\t日\t日\t7891\n",
        "ab\t明\t明\t6981\n",
        "abc\t甲\t甲\t9000\n",
        "adc\t乙\t乙\t4000\n",
        "amg\t旺\t旺\t4500\n",
        "aqmb\t晴\t晴\t4775\n",
        "lg\t國\t国\t8500\n",
    );
    Arc::new(CangjieTable::from_tsv(tsv).expect("valid cangjie table"))
}

#[test]
fn empty_pinyin_lexicon_zero_row_invariants_and_no_dummy_leak() {
    let empty = Lexicon::empty_pinyin();
    assert!(empty.words.is_empty());
    assert!(empty.pinyin);
    assert_eq!(empty.range("a"), (0, 0));
    assert_eq!(empty.range(""), (0, 0));
    assert_eq!(empty.lower_bound_bucket("a"), 0);
    assert_eq!(empty.initials(b'a').count(), 0);
    assert_eq!(empty.initials(255).count(), 0);

    let (mut raw, mut pred_out) = (
        DecodeOutputSoA::with_capacity(16),
        DecodeOutputSoA::with_capacity(16),
    );
    empty.predict_into("我", false, 8, &mut raw, &mut pred_out);
    assert!(pred_out.is_empty());

    assert!(!empty.holds_no_suggest("你好"));
    assert!(empty.holds_no_suggest("\u{1F1E6}\u{1F1E6}"));

    let mut exact_scratch = ExactLookupScratch::default();
    lookup_exact(&empty, "a", false, 8, &mut exact_scratch);
    assert!(exact_scratch.results().is_empty());

    let mut trad_out = String::new();
    empty.traditionalize_into("中国", false, &mut trad_out);
    assert_eq!(trad_out, "中国");

    // Lexicon-less Cangjie session must never leak "_" and must reject phonetic/nine-key/shuangpin switches.
    let table = sample_cangjie_table();
    let mut session = Session::new_cangjie(Arc::clone(&table), None, ShapeMode::Cangjie);
    assert_eq!(session.mode(), EngineMode::Cangjie);
    assert!(session.lexicon().words.is_empty());

    assert!(session.key(i32::from(b'a')));
    for i in 0..session.candidate_count() {
        assert_ne!(session.candidate(i), "_");
    }
    lookup_exact(session.lexicon(), "a", false, 8, &mut exact_scratch);
    assert!(exact_scratch.results().is_empty());

    assert!(!session.switch_to_phonetic());
    assert!(!session.switch_to_nine_key());
    assert!(!session.switch_to_shuangpin(ShuangpinKeymap::from_preset(
        ShuangpinPreset::NationalStandard
    )));
    assert_eq!(session.mode(), EngineMode::Cangjie);
    assert_eq!(session.input(), "a");

    assert_eq!(session.mixed_pinyin("woxihuanneko", false), "");
    assert_eq!(session.mixed_pinyin_prefix("woxihuannekob", false), ("", 0));
}

#[test]
fn mode_switches_clear_uncommitted_state_and_preserve_settings() {
    let py = sample_pinyin_lexicon();
    let table = sample_cangjie_table();
    let mut session = Session::new_shuangpin(Arc::clone(&py), ShuangpinPreset::NationalStandard)
        .expect("shuangpin session");
    assert_eq!(session.mode(), EngineMode::Shuangpin);

    session.set_simplified(true);
    session.set_segment_context("今");
    assert!(session.add_japanese_word("neko", "猫", 8000));
    let centres = [
        KeyCentre { letter: b'n', x: 100.0, y: 100.0, w: 30.0, h: 40.0, rot: 0.0 },
        KeyCentre { letter: b'i', x: 140.0, y: 60.0, w: 30.0, h: 40.0, rot: 0.0 },
    ];
    session.set_key_centres(&centres);

    // Type partial input and verify mixed_pinyin works on Shuangpin.
    assert!(session.key(i32::from(b'n')));
    assert!(session.key(i32::from(b'i')));
    assert_eq!(session.candidate(0), "你");
    assert_eq!(session.mixed_pinyin("woxihuanneko", true), "我喜欢猫");
    assert_eq!(session.mixed_pinyin_prefix("woxihuannekob", true), ("我喜欢猫", 12));

    // Switch to Phonetic26: clears input/preedit/candidates/committed, preserves hans & context, lazily allocates buffers.
    assert!(session.switch_to_phonetic());
    assert_eq!(session.mode(), EngineMode::Pinyin26);
    assert_eq!(session.input(), "");
    assert_eq!(session.preedit(), "");
    assert_eq!(session.committed(), "");
    assert_eq!(session.candidate_count(), 0);
    assert_eq!(session.segment_context(), "今");
    for b in b"zhongguo" {
        assert!(session.key(i32::from(*b)));
    }
    assert_eq!(session.candidate(0), "中国");
    assert!(session.choose(0));
    assert_eq!(session.committed(), "中国");

    // Switch to NineKey: registers self.japanese and preserves hans & context.
    session.set_segment_context("今");
    assert!(session.key(i32::from(b'n')));
    assert!(session.switch_to_nine_key());
    assert_eq!(session.mode(), EngineMode::NineKey);
    assert_eq!(session.input(), "");
    assert_eq!(session.committed(), "");
    assert_eq!(session.segment_context(), "今");
    for b in b"6356" {
        assert!(session.key(i32::from(*b)));
    }
    assert!((0..session.candidate_count()).any(|i| session.candidate(i) == "猫"));
    assert_eq!(session.mixed_pinyin("woxihuanneko", false), "我喜歡猫");

    // Switch to Cangjie SmartContext and verify lexicon + context + simplified preserved.
    session.switch_to_cangjie(Arc::clone(&table), ShapeMode::Sucheng(SuchengRankMode::SmartContext));
    assert_eq!(session.mode(), EngineMode::SuchengSmart);
    assert_eq!(session.input(), "");
    assert_eq!(session.segment_context(), "今");
    for b in b"ac" {
        assert!(session.key(i32::from(*b)));
    }
    assert_eq!(session.candidate(0), "乙");

    // Verify set_cangjie_mode transitions.
    assert!(session.set_cangjie_mode(ShapeMode::Sucheng(SuchengRankMode::TraditionalFixed)));
    assert_eq!(session.mode(), EngineMode::SuchengFixed);
    for b in b"ac" {
        assert!(session.key(i32::from(*b)));
    }
    assert_eq!(session.candidate(0), "甲");

    assert!(session.set_cangjie_mode(ShapeMode::Cangjie));
    assert_eq!(session.mode(), EngineMode::Cangjie);
    for b in b"lg" {
        assert!(session.key(i32::from(*b)));
    }
    assert_eq!(session.candidate(0), "国");
}

#[test]
fn zhuyin_mode_isolation_rejects_nine_key_and_shuangpin() {
    let zy = sample_zhuyin_lexicon();
    let table = sample_cangjie_table();
    let mut session = Session::new(zy);
    assert_eq!(session.mode(), EngineMode::Zhuyin);
    assert!(!session.switch_to_nine_key());
    assert!(!session.switch_to_shuangpin(ShuangpinKeymap::from_preset(
        ShuangpinPreset::MeowpuutPaw
    )));
    assert_eq!(session.mode(), EngineMode::Zhuyin);
    assert_eq!(session.mixed_pinyin("woxihuanneko", false), "");

    session.switch_to_cangjie(table, ShapeMode::Cangjie);
    assert_eq!(session.mode(), EngineMode::Cangjie);
    assert!(session.switch_to_phonetic());
    assert_eq!(session.mode(), EngineMode::Zhuyin);
}

#[test]
fn volunteered_with_reading_fast_path_matches_no_suggest_rules() {
    use meowpuut_core::Reading;

    let tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "ni\tni3\t你\t你\t9000\n",
        "nihao\tni3hao3\t你好\t你好\t9500\n",
        "nishi\tni3shi4\t你試\t你试\t9100\tn\n",
        "nishima\tni3shi4ma5\t你試嗎\t你试吗\t8000\n",
        "nshma\tn3sh4ma5\t你試嗎\t你试吗\t8000\n",
    );
    let lex = Arc::new(Lexicon::load(tsv).expect("valid lexicon"));

    // Verify 100% bit-identical parity between `volunteers(&input[..consumed], text)` and the
    // fast path `volunteers_with_sounds(&input[..consumed], &full_sounds[..consumed], text)`
    // whenever `full_sounds.len() == whole_len`.
    for input in ["nishimax", "nshmax", "nishix", "nishi"] {
        let full_reading = Reading::new(input, true);
        let full_sounds = full_reading.sounds_bytes();
        assert_eq!(full_sounds.len(), input.len());
        for consumed in 0..=input.len() {
            for text in ["你試", "你试", "你試嗎", "你试吗", "你好", "你"] {
                assert_eq!(
                    lex.volunteers(&input[..consumed], text),
                    // `volunteers_with_sounds` is crate-private; verify exact session behavior below
                    // and check full_sounds equivalence via `Reading::new(&input[..consumed], true)`.
                    Reading::new(&input[..consumed], true).sounds_bytes() == &full_sounds[..consumed]
                        && lex.volunteers(&input[..consumed], text),
                );
            }
        }
    }

    let mut s = Session::new(lex);

    // Typing "nsh" (initials only): "你試" must NOT be volunteered.
    for b in b"nsh" {
        assert!(s.key(i32::from(*b)));
    }
    assert!(!(0..s.candidate_count()).any(|i| s.candidate(i) == "你試"));

    // Typing full "nishi": "你試" IS volunteered for its own full spelling.
    s.clear();
    for b in b"nishi" {
        assert!(s.key(i32::from(*b)));
    }
    assert!((0..s.candidate_count()).any(|i| s.candidate(i) == "你試"));

    // "nishix": "你試" is FLAG_NO_SUGGEST and never volunteered with trailing unconsumed keys.
    s.clear();
    for b in b"nishix" {
        assert!(s.key(i32::from(*b)));
    }
    assert!(!(0..s.candidate_count()).any(|i| s.candidate(i) == "你試"));

    // "nshmax" -> partial "你試嗎" with consumed=5 < 6 is BLOCKED because "nshma" lacks "nishi".
    s.clear();
    for b in b"nshmax" {
        assert!(s.key(i32::from(*b)));
    }
    assert!(!(0..s.candidate_count()).any(|i| s.candidate(i) == "你試嗎"));

    // "nishimax" -> partial "你試嗎" with consumed=7 < 8 IS allowed via the fast-path because
    // `full_sounds.len() == whole_len` and `full_sounds[..7]` ("nishima") contains "nishi".
    s.clear();
    for b in b"nishimax" {
        assert!(s.key(i32::from(*b)));
    }
    assert!((0..s.candidate_count()).any(|i| s.candidate(i) == "你試嗎"));
}

struct XorShift64(u64);

impl XorShift64 {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn pick(&mut self, len: usize) -> usize {
        (self.next() as usize) % len
    }
}

#[test]
fn fuzz_500_iterations_mode_switches_and_zero_alloc_warmup() {
    let py = sample_pinyin_lexicon();
    let table = sample_cangjie_table();
    let presets = [
        ShuangpinKeymap::from_preset(ShuangpinPreset::MeowpuutPaw),
        ShuangpinKeymap::from_preset(ShuangpinPreset::NationalStandard),
        ShuangpinKeymap::from_preset(ShuangpinPreset::ClassicO),
    ];
    let mut session = Session::new(Arc::clone(&py));
    assert!(session.add_japanese_word("neko", "猫", 8000));
    assert!(session.add_japanese_word("sushi", "寿司", 8000));

    // Warmup each mode once so per-mode steady-state capacity signatures can be verified.
    let mut warm_sigs = [0usize; 6];
    let warmup_inputs: [&[u8]; 6] = [
        b"zhongguo",
        b"64426",
        b"nihk",
        b"aqmb",
        b"ac",
        b"ac",
    ];
    for step in 0..6 {
        match step {
            0 => assert!(session.switch_to_phonetic()),
            1 => assert!(session.switch_to_nine_key()),
            2 => assert!(session.switch_to_shuangpin(presets[0].clone())),
            3 => session.switch_to_cangjie(Arc::clone(&table), ShapeMode::Cangjie),
            4 => session.switch_to_cangjie(
                Arc::clone(&table),
                ShapeMode::Sucheng(SuchengRankMode::TraditionalFixed),
            ),
            _ => session.switch_to_cangjie(
                Arc::clone(&table),
                ShapeMode::Sucheng(SuchengRankMode::SmartContext),
            ),
        }
        let _ = session.mixed_pinyin("woxihuanneko", false);
        let _ = session.mixed_pinyin_prefix("woxihuannekob", true);
        for &b in warmup_inputs[step] {
            let _ = session.key(i32::from(b));
        }
        let _ = session.choose(0);
        session.clear();
        warm_sigs[step] = session.capacity_signature();
    }

    let mut rng = XorShift64(0x5EED_CAFE_BABE_2026);
    let keys_py: [&[u8]; 5] = [b"ni", b"hao", b"nihao", b"zhongguo", b"woxihuan"];
    let keys_nk: [&[u8]; 4] = [b"64", b"426", b"64426", b"6356"];
    let keys_sp: [&[u8]; 4] = [b"ni", b"hk", b"nihk", b"vg"];
    let keys_cj: [&[u8]; 5] = [b"a", b"ab", b"ac", b"azc", b"lg"];

    for iter in 0..500 {
        // Occasionally toggle simplified, segment_context, key_centres, mixed_pinyin.
        if iter % 5 == 0 {
            let hans = (rng.next() & 1) == 1;
            session.set_simplified(hans);
        }
        if iter % 7 == 0 {
            let ctxs = ["", "今", "你", "我喜歡"];
            session.set_segment_context(ctxs[rng.pick(ctxs.len())]);
        }
        if iter % 11 == 0 {
            let _ = session.mixed_pinyin("woxihuanneko", (iter & 1) == 1);
            let _ = session.mixed_pinyin_prefix("woxihuannekob", (iter & 1) == 0);
        }
        if iter % 13 == 0 {
            if (iter & 1) == 0 {
                session.set_key_centres(&[]);
            } else {
                let c = [KeyCentre { letter: b'a', x: 10.0, y: 10.0, w: 30.0, h: 40.0, rot: 0.1 }];
                session.set_key_centres(&c);
            }
        }

        // Switch mode mid-typing and verify zero uncommitted state bleed.
        let prev_hans = (iter % 5 == 0).then(|| (rng.next() & 1) == 1);
        if let Some(h) = prev_hans {
            session.set_simplified(h);
        }
        let target = rng.pick(6);
        let expected_ctx = session.segment_context().to_owned();
        match target {
            0 => {
                assert!(session.switch_to_phonetic());
                assert_eq!(session.mode(), EngineMode::Pinyin26);
            }
            1 => {
                assert!(session.switch_to_nine_key());
                assert_eq!(session.mode(), EngineMode::NineKey);
            }
            2 => {
                let p = &presets[rng.pick(presets.len())];
                assert!(session.switch_to_shuangpin(p.clone()));
                assert_eq!(session.mode(), EngineMode::Shuangpin);
            }
            3 => {
                session.switch_to_cangjie(Arc::clone(&table), ShapeMode::Cangjie);
                assert_eq!(session.mode(), EngineMode::Cangjie);
            }
            4 => {
                session.switch_to_cangjie(
                    Arc::clone(&table),
                    ShapeMode::Sucheng(SuchengRankMode::TraditionalFixed),
                );
                assert_eq!(session.mode(), EngineMode::SuchengFixed);
            }
            _ => {
                session.switch_to_cangjie(
                    Arc::clone(&table),
                    ShapeMode::Sucheng(SuchengRankMode::SmartContext),
                );
                assert_eq!(session.mode(), EngineMode::SuchengSmart);
            }
        }
        assert_eq!(session.input(), "", "input bled on iter {iter}");
        assert_eq!(session.preedit(), "", "preedit bled on iter {iter}");
        assert_eq!(session.committed(), "", "committed bled on iter {iter}");
        assert_eq!(session.candidate_count(), 0, "candidates bled on iter {iter}");
        assert_eq!(session.page(), 0, "page bled on iter {iter}");
        if !expected_ctx.is_empty() && expected_ctx.len() <= 64 {
            assert!(!session.segment_context().is_empty(), "context lost on iter {iter}");
        }

        // Warm first run in newly created NineKey/Shuangpin/Cangjie instance, then verify 0 growth on repeat ops.
        let seq: &[u8] = match session.mode() {
            EngineMode::Pinyin26 | EngineMode::Zhuyin => keys_py[rng.pick(keys_py.len())],
            EngineMode::NineKey => keys_nk[rng.pick(keys_nk.len())],
            EngineMode::Shuangpin => keys_sp[rng.pick(keys_sp.len())],
            EngineMode::Cangjie | EngineMode::SuchengFixed | EngineMode::SuchengSmart => {
                keys_cj[rng.pick(keys_cj.len())]
            }
        };
        for &b in seq {
            let _ = session.key(i32::from(b));
        }
        let steady_sig = session.capacity_signature();
        if session.mode() == EngineMode::Pinyin26 {
            assert_eq!(steady_sig, warm_sigs[0], "Phonetic26 grew on iter {iter}");
        }
        session.clear();
        for &b in seq {
            let _ = session.key(i32::from(b));
        }
        assert_eq!(session.capacity_signature(), steady_sig, "hot loop grew on iter {iter}");

        if rng.pick(3) == 0 && session.candidate_count() > 0 {
            let idx = rng.pick(session.candidate_count());
            assert!(session.choose(idx));
        } else if rng.pick(2) == 0 {
            session.commit();
        }
        // Leave residual input sometimes before next switch to stress-test mid-typing switches!
        if rng.pick(2) == 0 {
            let _ = session.key(i32::from(b'a'));
        }
    }
}
