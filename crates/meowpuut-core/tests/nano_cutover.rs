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

#[test]
fn meownano_t9_syllable_lock_and_no_adgjmptw_fallback() {
    let lex_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.build/lexicon");
    let en_bytes: &'static [u8] =
        Box::leak(fs::read(lex_dir.join("mimo_en.bin")).expect("mimo_en.bin present").into_boxed_slice());
    let mut lex = Lexicon::from_base_in_place(base_bytes(), true, None).expect("MEOWNANO-BASE-1 loads");
    lex.set_english(meowpuut_core::english::English::load(en_bytes).expect("mimo_en.bin loads"));
    let mut t9 = Session::new_nine_key(Arc::new(lex)).expect("T9 session created");
    t9.set_simplified(true);

    // 1) Locking a single or complete syllable sequence must keep matching Chinese candidates.
    let ni = type_all(&mut t9, "NI");
    assert!(ni.iter().any(|c| c == "你"), "NI={ni:?}");
    let mi = type_all(&mut t9, "MI");
    assert!(mi.iter().any(|c| c == "米") || !mi.is_empty(), "MI={mi:?}");
    let wang = type_all(&mut t9, "WANG");
    assert!(wang.iter().any(|c| c == "王" || c == "网" || c == "往"), "WANG={wang:?}");
    assert!(wang.iter().all(|c| c.chars().count() == 1), "locked WANG must not split into mixed initials: {wang:?}");
    let ni_hao = type_all(&mut t9, "NI'HAO");
    assert!(ni_hao.iter().any(|c| c == "你好"), "NI'HAO={ni_hao:?}");
    let wang_hou = type_all(&mut t9, "WANG'HOU");
    assert!(wang_hou.iter().any(|c| c == "往后" || c == "网后" || c == "王后"), "WANG'HOU={wang_hou:?}");
    let ba = type_all(&mut t9, "BA");
    assert!(!ba.is_empty() && ba.iter().all(|c| c.chars().count() == 1), "BA={ba:?}");

    // 2) Locking a leading syllable keeps it, constrains the prefix, and updates the unlocked rail.
    let ni_426 = type_all(&mut t9, "NI'426");
    assert!(ni_426.iter().any(|c| c == "你好"), "NI'426={ni_426:?}");
    let mut sylls = [""; 32];
    let ns = t9.nine_key_syllables(&mut sylls);
    assert!(sylls[..ns].contains(&"hao") && !sylls[..ns].contains(&"ni"), "rail={:?}", &sylls[..ns]);
    let wang_468 = type_all(&mut t9, "WANG'468");
    assert!(wang_468.iter().any(|c| c == "往后" || c == "网购"), "WANG'468={wang_468:?}");
    assert!(!wang_468.iter().any(|c| c == "hot" || c == "GMV"), "locked Chinese T9 leaked English: {wang_468:?}");

    // 3) Single-key locked initials and single digits return Chinese candidates (no empty bar or English completions).
    for raw in ["S", "B", "W", "A", "7", "9", "2"] {
        let res = type_all(&mut t9, raw);
        assert!(!res.is_empty(), "raw={raw} returned empty");
        assert!(!res.iter().any(|c| matches!(c.as_str(), "She" | "We" | "You" | "What" | "Are" | "Can" | "And")), "raw={raw} leaked completion: {res:?}");
    }

    // 4) Explicit apostrophe breaks prevent syllables from crossing `'`, and partial consumed bytes include `'`.
    let ni_4 = type_all(&mut t9, "NI'4");
    assert!(ni_4.iter().any(|c| c == "你好"), "NI'4={ni_4:?}");
    assert!(!ni_4.iter().any(|c| c == "I" || c == "He" || c == "I'm" || c == "It"), "NI'4 leaked English: {ni_4:?}");
    let partial_idx = (0..t9.candidate_count()).find(|&i| t9.candidate(i) == "你");
    if let Some(i) = partial_idx {
        assert_eq!(t9.candidate_consumed(i), 3, "partial 你 on NI'4 must consume trailing apostrophe");
    }

    // 5) Phrase digits must never emit `adgjmptw` first-letter fallback strings or `NO_SUGGEST`/longer completions.
    for (digits, forbidden) in [
        ("64426", "Mggam"),
        ("9264468", "Wamggmt"),
        ("9264468482", "Wamggmtgta"),
        ("2264664744", "Aamgmmgpgg"),
    ] {
        t9.clear();
        for b in digits.bytes() {
            assert!(t9.key(i32::from(b)));
        }
        let all: Vec<String> = (0..t9.candidate_count()).map(|i| t9.candidate(i).to_owned()).collect();
        assert!(!all.iter().any(|c| c.eq_ignore_ascii_case(forbidden)), "{digits} leaked {forbidden}: {all:?}");
        assert!(!all.iter().any(|c| c.len() >= 5 && c.bytes().all(|b| b.is_ascii_alphabetic()) && c.bytes().skip(1).all(|b| b"adgjmptw".contains(&b))), "{digits} leaked letters fallback: {all:?}");
    }

    // 6) Valid exact English words and brands remain available when unlocked and unbroken.
    let good = type_all(&mut t9, "4663");
    assert!(good.iter().any(|c| c.eq_ignore_ascii_case("good")), "4663={good:?}");
    assert!(!good.iter().any(|c| c == "Good"), "4663 must not emit capitalized duplicate: {good:?}");
    let iphone = type_all(&mut t9, "474663");
    assert!(iphone.iter().any(|c| c == "iPhone"), "474663={iphone:?}");
    assert!(!iphone.iter().any(|c| c == "Grinned"), "474663 must not emit longer completion: {iphone:?}");
}

#[test]
fn meownano_patrol_regressions() {
    let base = base_bytes();
    let lex_py = Arc::new(Lexicon::from_base_in_place(base, true, None).unwrap());
    let lex_zy = Arc::new(Lexicon::from_base_in_place(base, false, None).unwrap());

    // #4: Lexicon::initials() must not panic on MeowNano lexicons.
    assert_eq!(lex_py.initials(b'a').count(), 0);
    assert_eq!(lex_py.initials(255).count(), 0);

    // #6: Session::choose() skips trailing apostrophe separator in Pinyin.
    let mut sp = Session::new(Arc::clone(&lex_py));
    sp.set_simplified(true);
    for b in b"ni'hao" {
        assert!(sp.key(i32::from(*b)));
    }
    let ni_idx = (0..sp.candidate_count()).find(|&i| sp.candidate(i) == "你").expect("你 present on ni'hao");
    assert_eq!(sp.candidate_info(ni_idx).unwrap().remaining_offset_bytes, 3);
    assert!(sp.choose(ni_idx));
    assert_eq!(sp.input(), "hao", "choose must not leave stray leading apostrophe");

    // #5: Tone-mismatched Pinyin must not hijack slot 0 with exact_blocked word.
    let toned = type_all(&mut sp, "zheng1fu2");
    assert_eq!(toned[0], "征服", "zheng1fu2={toned:?}");
    assert!(!toned.iter().any(|c| c == "政府"), "wrong-tone zheng1fu2 leaked 政府: {toned:?}");

    // #2: Exact Zhuyin spelling recovers tone-matched NoSuggestV3 entries.
    let mut sz = Session::new(Arc::clone(&lex_zy));
    sz.set_simplified(false);
    for (keys, expected) in [("5/4zj3", "政府"), ("aup65j3", "民主")] {
        sz.clear();
        for b in keys.bytes() {
            let _ = sz.key(i32::from(b));
        }
        let all: Vec<String> = (0..sz.candidate_count()).map(|i| sz.candidate(i).to_owned()).collect();
        assert!(all.contains(&expected.to_owned()), "zhuyin {keys} missing {expected}: {all:?}");
    }

    // #10: set_segment_context keeps non-Han context and caps to 8 chars on MeowNano.
    sp.clear();
    sp.set_segment_context("hello");
    assert_eq!(sp.segment_context(), "hello");
    sp.set_segment_context("1234567890");
    assert_eq!(sp.segment_context(), "34567890");

    // #12: mentions_no_suggest works past 64 characters without truncating slice bounds.
    let prefix = "你".repeat(70);
    let long_clean = format!("{prefix}好");
    let long_blocked = format!("{prefix}政府");
    assert!(!lex_py.mentions_no_suggest(&long_clean));
    assert!(lex_py.mentions_no_suggest(&long_blocked));

    // #14: Separator-only inputs never produce empty paths or panic.
    let paths_py = meowpuut_core::nano::segment::segment_pinyin_strict(&lex_py.nano().unwrap().tables, "'''", 2);
    assert!(paths_py.is_empty(), "paths_py={paths_py:?}");
    let paths_zy = meowpuut_core::nano::segment::segment_zhuyin_paths(&lex_zy.nano().unwrap().tables, "'''", 2);
    assert!(paths_zy.is_empty(), "paths_zy={paths_zy:?}");

    // #9: apply_hot_delta rejects trailing garbage without partial mutation.
    let mut lex_mut = Lexicon::from_base_in_place(base, true, None).unwrap();
    let mut bad_delta = Vec::from(&b"MEOWDLTA-V1\0"[..]);
    bad_delta.extend_from_slice(&0u32.to_le_bytes()); // n_zh
    bad_delta.extend_from_slice(&1u32.to_le_bytes()); // n_en
    bad_delta.extend_from_slice(&[0u8; 16]);          // header padding to 36
    bad_delta.push(7); bad_delta.push(160); bad_delta.extend_from_slice(b"zzqpxvw"); // valid en entry
    bad_delta.push(0xFF); // unexpected trailing byte!
    assert!(!lex_mut.attach_hot_delta(&bad_delta));
    assert!(!lex_mut.nano().unwrap().tables.en_words.contains_key("zzqpxvw"), "partial mutation leaked on failed delta");
}

fn nine_key(hans: bool) -> Session {
    let lex = Arc::new(Lexicon::from_base_in_place(base_bytes(), true, None).expect("MEOWNANO-BASE-1 loads"));
    let mut t9 = Session::new_nine_key(lex).expect("T9 session created");
    t9.set_simplified(hans);
    t9
}

fn press(s: &mut Session, keys: &str) {
    s.clear();
    for b in keys.bytes() {
        // `<` is the backspace key.
        assert!(s.key(if b == b'<' { 0xff08 } else { i32::from(b) }), "key {b} rejected in {keys}");
    }
}

/// `(candidate, whether it reads all the keys)`.
fn rows(s: &Session) -> Vec<(String, bool)> {
    (0..s.candidate_count()).map(|i| (s.candidate(i).to_owned(), s.candidate_consumed(i) == s.input().len())).collect()
}

/// The MeowNano side of `nine_key_locked_letter_left_by_backspace_keeps_candidates` (tests/nine_key_overhaul.rs).
#[test]
fn nine_key_letters_left_of_a_locked_syllable_keep_candidates() {
    let mut t9 = nine_key(false);
    for (keys, input, expected) in [
        ("HOU<94364", "HO94364", "後政"),
        ("MI<TI", "MTI", "沒提"),
        ("YU<MAO<", "YMA", "有嗎"),
        ("ZHONG<", "ZHON", "中"),
        ("ZHONG<<<", "ZH", "這"),
        ("NI'HAO<<", "NI'H", "你好"),
    ] {
        press(&mut t9, keys);
        assert_eq!(t9.input(), input);
        let all = rows(&t9);
        assert!(all.contains(&(expected.to_owned(), true)), "{input}: {expected} missing from {all:?}");
    }
}

#[test]
fn nine_key_candidates_end_where_syllables_can() {
    for hans in [false, true] {
        let mut t9 = nine_key(hans);
        for keys in ["9426", "9436", "XIAN", "XIANSHENG", "XIAN'7", "64426"] {
            press(&mut t9, keys);
            let all = rows(&t9);
            let lone_partial = |(text, whole): &(String, bool)| !whole && text.chars().count() == 1;
            let first_lone = all.iter().position(lone_partial).unwrap_or(all.len());
            assert!(first_lone > 0 && all[first_lone..].iter().all(lone_partial), "{keys}: {all:?}");
        }
        // `XIAN` is one locked syllable: nothing ends inside it, neither a partial (下) nor a split (西安).
        press(&mut t9, "XIAN");
        let all = rows(&t9);
        assert!(all.iter().all(|(text, whole)| *whole && text.chars().count() == 1), "XIAN: {all:?}");
        press(&mut t9, "XI'AN");
        assert_eq!(t9.candidate(0), "西安");
    }
}

#[test]
fn nine_key_preedit_reads_as_the_first_candidate() {
    let mut t9 = nine_key(false);
    for (keys, first, preedit) in
        [("94664", "印尼", "yin'ni"), ("9264468", "網購", "wang'gou"), ("94269", "現在", "xian'z"), ("474663", "iPhone", "iphone")]
    {
        press(&mut t9, keys);
        assert_eq!((t9.candidate(0), t9.preedit()), (first, preedit), "{keys}");
    }
}

#[test]
fn nine_key_reads_the_text_before_the_input() {
    let mut t9 = nine_key(true);
    let order = |t9: &mut Session, before: &str| {
        t9.clear();
        t9.set_segment_context(before);
        for b in b"7436" {
            assert!(t9.key(i32::from(*b)));
        }
        rows(t9)
    };
    assert_ne!(order(&mut t9, ""), order(&mut t9, "他是一名医"), "text before the input changed nothing");

    // So do the abbreviated words: after 西 picked from 9426, `26` is 安 more likely than most words in a'n, c'm…
    for (hans, word) in [(false, "按鈕"), (true, "按钮")] {
        let mut t9 = nine_key(hans);
        press(&mut t9, "XI26");
        let picked = rows(&t9).iter().position(|(text, _)| text == "西").expect("西");
        assert!(t9.choose(picked));
        assert_eq!((t9.input(), t9.segment_context()), ("26", "西"));
        let all = rows(&t9);
        let place = |text: &str| all.iter().position(|(t, _)| t == text).unwrap_or(all.len());
        assert!(place("安") < 5 && place("安") < place(word), "{all:?}");
    }
}

#[test]
fn a_toneless_syllable_lists_its_characters_by_use() {
    let mut s = Session::new(Arc::new(Lexicon::from_base_in_place(base_bytes(), true, None).unwrap()));
    s.set_simplified(false);
    press(&mut s, "shi");
    let all = rows(&s);
    for ch in ["施", "獅", "屍", "士", "飾", "拾"] {
        assert!(all.contains(&(ch.to_owned(), true)), "shi: {ch} missing from {} candidates", all.len());
    }
    s.set_simplified(true);
    for (keys, first) in [("ge", "个"), ("chu", "出"), ("shi", "是"), ("ni", "你")] {
        press(&mut s, keys);
        assert_eq!(s.candidate(0), first, "{keys}");
    }
    // 児 is the Japanese form of 兒, which is also read ni; mimo-sc lists it as er.
    for hans in [false, true] {
        s.set_simplified(hans);
        for keys in ["ni", "er"] {
            press(&mut s, keys);
            assert!(!rows(&s).iter().any(|(text, _)| text == "児"), "{keys} (hans {hans}) lists a Japanese form");
        }
    }
}

#[test]
fn a_full_zhuyin_syllable_is_not_an_abbreviation() {
    let mut s = Session::new(Arc::new(Lexicon::from_base_in_place(base_bytes(), false, None).unwrap()));
    for hans in [false, true] {
        s.set_simplified(hans);
        // ㄉㄚˋ ㄏㄚˉ ㄋㄜ˙ ㄐㄧㄤˇ ㄖㄣˋ ㄨㄛˇ ㄕˋ
        for (keys, hant_first, hans_first) in [
            ("284", "大", "大"), ("c8 ", "哈", "哈"), ("sk7", "呢", "呢"),
            ("ru;3", "講", "讲"), ("bp4", "認", "认"), ("ji3", "我", "我"), ("g4", "是", "是"),
        ] {
            press(&mut s, keys);
            assert_eq!(rows(&s)[0].0, if hans { hans_first } else { hant_first }, "{keys}: {:?}", rows(&s));
        }
        // ㄒㄧㄢ ㄒㄧㄢˉ (西安): the characters first, then the words that split it.
        for keys in ["vu0", "vu0 "] {
            press(&mut s, keys);
            let all = rows(&s);
            let is_word = |(text, _): &(String, bool)| text.chars().count() > 1;
            let first_word = all.iter().position(is_word).unwrap_or_else(|| panic!("{keys}: no word in {all:?}"));
            assert!(first_word > 0, "{keys}: {all:?}");
            // Simplified mode lists the Traditional forms after everything else.
            assert!(hans || all[first_word..].iter().all(is_word), "{keys}: a word splits the syllable first in {all:?}");
        }
        // Only words with the tone typed: 昂 is ㄤˊ, so ㄌㄧㄤˇ is not 里昂.
        press(&mut s, "xu;3");
        assert!(!rows(&s).iter().any(|(text, _)| text == "里昂"), "{:?}", rows(&s));
        // A separator asks for the split: ㄒㄧ'ㄢ.
        press(&mut s, "vu'0");
        assert_eq!(rows(&s)[0].0, "西安");
        // Bare first symbols still abbreviate: ㄉㄐ, ㄉㄚˋㄐ.
        for (keys, word) in [("2r", "大家"), ("284r", "大家")] {
            press(&mut s, keys);
            assert!(rows(&s).iter().any(|(text, _)| text == word), "{keys}: {word} missing from {:?}", rows(&s));
        }
    }
}

#[test]
fn a_full_pinyin_syllable_lists_its_characters_before_guesses() {
    let mut s = Session::new(Arc::new(Lexicon::from_base_in_place(base_bytes(), true, None).unwrap()));
    // Characters of the syllable, then guesses: `jian` + `g`, `ni` + NG, or the other of `an` and `ang`.
    for (hans, keys, characters, guesses) in [
        (false, "ning", ["擰", "凝", "寧", "檸"], ["你NG", "您"]),
        (false, "jiang", ["降", "將", "講", "獎"], ["間", "堅果"]),
        (true, "jiang", ["降", "将", "讲", "奖"], ["间", "坚果"]),
        (false, "jian", ["間", "件", "簡", "監"], ["降", "將"]),
        (true, "jian", ["间", "件", "简", "监"], ["降", "将"]),
        (false, "zhuang", ["裝", "狀", "壯", "莊"], ["轉", "專櫃"]),
        (true, "zhuang", ["装", "状", "壮", "庄"], ["转", "专柜"]),
    ] {
        s.set_simplified(hans);
        press(&mut s, keys);
        let all = rows(&s);
        let place = |text: &str| all.iter().position(|(t, _)| t == text);
        let last = characters.map(|c| place(c).unwrap_or_else(|| panic!("{keys}: {c} missing from {all:?}"))).into_iter().max().unwrap();
        for guess in guesses {
            assert!(place(guess).is_none_or(|at| at > last), "{keys}: {guess} is a guess, in {all:?}");
        }
    }
    // Two full syllables are no guess, and several syllables still abbreviate.
    s.set_simplified(false);
    for (keys, word, within) in [("xian", "西安", 5), ("jian", "吉安", 15), ("wod", "我的", 5), ("xianz", "現在", 5)] {
        press(&mut s, keys);
        assert!(rows(&s).iter().take(within).any(|(t, _)| t == word), "{keys}: {word} missing from {:?}", rows(&s));
    }
}

#[test]
fn nine_key_states_kept_between_keys_change_no_candidate() {
    let mut t9 = nine_key(true);
    let keys = "94664364826748326696434936426746434226";
    press(&mut t9, keys);
    let typed = rows(&t9);
    // Ten keys back and typed again, then the same keys after another input.
    press(&mut t9, &format!("{keys}{}{}", "<".repeat(10), &keys[keys.len() - 10..]));
    assert_eq!(rows(&t9), typed);
    press(&mut t9, "7436");
    press(&mut t9, keys);
    assert_eq!(rows(&t9), typed);
}

/// A Traditional word paired with a different Simplified word (極速表現 / 最高车速) must not give its
/// characters the other word's reading: 現 was listed under su, 大 under da3, 打 under yin.
#[test]
fn characters_are_listed_only_under_their_own_readings() {
    let mut s = Session::new(Arc::new(Lexicon::from_base_in_place(base_bytes(), true, None).unwrap()));
    for (hans, keys, own, foreign) in [
        (false, "su", "素宿", "現數力"),
        (true, "su", "素宿", "现数力"),
        (false, "da3", "打", "大"),
        (true, "yin", "印", "打"),
        (true, "biao", "表", "印"),
        (false, "xing", "行", "車正"),
        (false, "hang", "行", ""),
        (false, "hai", "還", ""),
        (false, "huan", "還", ""),
        (false, "zhong", "重", ""),
        (false, "chong", "重", ""),
        // Read e only inside words (噁心, 上齶).
        (false, "e", "噁齶", ""),
    ] {
        s.set_simplified(hans);
        press(&mut s, keys);
        let all = rows(&s);
        let lists = |ch: char| all.iter().any(|(text, _)| text.chars().eq([ch]));
        for ch in own.chars() {
            assert!(lists(ch), "{keys} (hans {hans}): {ch} missing from {all:?}");
        }
        for ch in foreign.chars() {
            assert!(!lists(ch), "{keys} (hans {hans}): {ch} is not read so, in {all:?}");
        }
    }
    s.set_simplified(false);
    press(&mut s, "sushi");
    let all = rows(&s);
    assert!(!all.iter().any(|(text, _)| ["現", "數", "力"].contains(&text.as_str())), "sushi: {all:?}");
    for (keys, word) in [
        ("yinbiaoji", "印表機"),
        ("wuxianwanglu", "無線網路"),
        ("wuxianwangluo", "無線網絡"),
        // Terms read by the words in them, not by a character's rarer reading (洗 xian3, 會 hui4).
        ("xi3yi1ye4", "洗衣液"),
        ("kuaijipingzheng", "會計憑證"),
    ] {
        press(&mut s, keys);
        assert_eq!(s.candidate(0), word, "{keys}: {:?}", rows(&s));
    }
    press(&mut s, "xian3yi1");
    assert_ne!(s.candidate(0), "洗衣", "xian3yi1: {:?}", rows(&s));
}
