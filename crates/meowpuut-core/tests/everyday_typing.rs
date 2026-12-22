#![forbid(unsafe_code)]
//! Everyday input that used to give something else first, one or two examples for each cause.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use meowpuut_core::shuangpin::ShuangpinPreset;
use meowpuut_core::{Lexicon, Session};

fn lexicon(pinyin: bool) -> Arc<Lexicon> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.build/lexicon/mimo_base.bin");
    let bytes = fs::read(&path).unwrap_or_else(|_| panic!("{} missing; run scripts/build-lexicon.sh", path.display()));
    Arc::new(Lexicon::from_base_in_place(Box::leak(bytes.into_boxed_slice()), pinyin, None).expect("MEOWNANO-BASE-1 loads"))
}

/// The symbols of `text` as keys of the standard Zhuyin layout.
fn zhuyin(text: &str) -> String {
    const SYMBOLS: &str = "ㄅㄆㄇㄈㄉㄊㄋㄌㄍㄎㄏㄐㄑㄒㄓㄔㄕㄖㄗㄘㄙㄧㄨㄩㄚㄛㄜㄝㄞㄟㄠㄡㄢㄣㄤㄥㄦˉˊˇˋ˙";
    const KEYS: &str = "1qaz2wsxedcrfv5tgbyhnujm8ik,9ol.0p;/- 6347";
    text.chars().map(|c| KEYS.chars().nth(SYMBOLS.chars().position(|s| s == c).unwrap()).unwrap()).collect()
}

fn candidates(session: &mut Session, keys: &str) -> Vec<String> {
    session.clear();
    for key in keys.bytes() {
        assert!(session.key(i32::from(key)), "key {key} rejected in {keys}");
    }
    (0..session.candidate_count()).map(|i| session.candidate(i).to_owned()).collect()
}

fn check_first(session: &mut Session, rows: &[(&str, &str)]) {
    for (keys, expected) in rows {
        let found = candidates(session, keys);
        assert_eq!(found.first().map(String::as_str), Some(*expected), "{keys}: {:?}", &found[..found.len().min(6)]);
    }
}

#[test]
fn zhuyin_neutral_tones_and_abbreviations() {
    let mut session = Session::new(lexicon(false));
    for (symbols, expected) in [
        ("ㄕˋㄛ˙", "是喔"),
        ("ㄖㄤˋㄨㄛˇㄒㄧㄤˇㄒㄧㄤ˙", "讓我想想"),
        ("ㄅㄚˋㄏㄢˋㄇㄚˉ", "爸和媽"),
        ("ㄨㄇㄧㄑㄔㄈ", "我們一起吃飯"),
    ] {
        check_first(&mut session, &[(&zhuyin(symbols), expected)]);
    }
    // Two symbols without a tone abbreviate everyday words as well; a tone makes them one syllable.
    check_first(&mut session, &[(&zhuyin("ㄗㄢ"), "早安"), (&zhuyin("ㄨㄢ"), "晚安"), (&zhuyin("ㄅㄨ"), "不"), (&zhuyin("ㄨㄢˇ"), "晚")]);
    // Without candidates the return key gives the symbols on screen, not the keys behind them.
    assert!(candidates(&mut session, &zhuyin("ㄝˋ")).is_empty());
    session.commit();
    assert_eq!(session.committed(), "ㄝˋ");
}

/// The tones typed are the word's own: 打 has a ㄉㄚˊ and 倒 a ㄉㄠˋ, but 打倒 is neither, and a name has tones too.
#[test]
fn zhuyin_tones_name_the_word_read_so() {
    for (simplified, rows) in [
        (false, [("ㄉㄚˊㄉㄠˋ", "達到"), ("ㄌㄨㄛˊㄐㄧˊ", "邏輯"), ("ㄅㄨˋㄐㄧㄣˇ", "不僅"), ("ㄊㄧㄥˉㄅㄨ˙", "聽不"), ("ㄧˋㄊㄧˇ", "液體"), ("ㄧㄝˋ", "業")]),
        (true, [("ㄉㄚˊㄉㄠˋ", "达到"), ("ㄌㄨㄛˊㄐㄧˊ", "逻辑"), ("ㄅㄨˋㄐㄧㄣˇ", "不仅"), ("ㄊㄧㄥˉㄅㄨ˙", "听不"), ("ㄧˋㄊㄧˇ", "液体"), ("ㄧㄝˋ", "业")]),
    ] {
        let mut session = Session::new(lexicon(false));
        session.set_simplified(simplified);
        for (symbols, expected) in rows {
            check_first(&mut session, &[(&zhuyin(symbols), expected)]);
        }
    }
}

/// A character is placed by the use of the reading typed, not of its other readings: 和 is hardly said ㄏㄢˋ, nor 研 and
/// 沿 ㄧㄢˋ, nor 中 ㄓㄨㄥˋ beside 重. 吧 is ㄅㄚ˙ alone, whatever 酒吧 is.
#[test]
fn single_syllables_rank_by_use_of_the_reading() {
    for (simplified, pinyin, zhuyin_rows) in [
        (
            false,
            [("han", "含"), ("hu", "護"), ("kuo", "擴")],
            [("ㄏㄢˋ", "汗漢", "和"), ("ㄧㄢˋ", "驗厭", "研沿"), ("ㄓㄨㄥˋ", "重種", "中"), ("ㄒㄧㄥˋ", "性幸", "行"), ("ㄓㄤˋ", "帳障", "長"), ("ㄧˋ", "意", "一"), ("ㄅㄚ˙", "吧", "爸"), ("ㄗˇ", "子", "紫")],
        ),
        (
            true,
            [("han", "含"), ("hu", "护"), ("kuo", "扩")],
            [("ㄏㄢˋ", "汗汉", "和"), ("ㄧㄢˋ", "验厌", "研沿"), ("ㄓㄨㄥˋ", "重种", "中"), ("ㄒㄧㄥˋ", "性幸", "行"), ("ㄓㄤˋ", "帐障", "长"), ("ㄧˋ", "意", "一"), ("ㄅㄚ˙", "吧", "爸"), ("ㄗˇ", "子", "紫")],
        ),
    ] {
        let mut session = Session::new(lexicon(true));
        session.set_simplified(simplified);
        check_first(&mut session, &pinyin);
        let mut session = Session::new(lexicon(false));
        session.set_simplified(simplified);
        for (symbols, used, seldom) in zhuyin_rows {
            let found = candidates(&mut session, &zhuyin(symbols));
            let place = |ch: char| found.iter().position(|c| c.chars().eq([ch])).unwrap_or(usize::MAX);
            let last_used = used.chars().map(place).max().unwrap();
            assert!(last_used < seldom.chars().map(place).min().unwrap(), "{symbols}: {:?}", &found[..found.len().min(8)]);
        }
    }
}

#[test]
fn sentences_read_characters_as_they_are_used() {
    for simplified in [false, true] {
        let pick = |trad: &'static str, simp: &'static str| if simplified { simp } else { trad };
        let mut session = Session::new(lexicon(false));
        session.set_simplified(simplified);
        check_first(
            &mut session,
            &[
                // 同 is tong4 in 胡同 only.
                (&zhuyin("ㄊㄨㄥˋㄎ"), "痛"),
                (&zhuyin("ㄏㄨˊㄊㄨㄥˋ"), "胡同"),
                // The last symbol begins a syllable that is still being typed.
                (&zhuyin("ㄋㄚˋㄕˋㄗㄨㄟˋㄓㄨㄥˋㄧ"), "那是最重要"),
                (&zhuyin("ㄨㄛˇㄕ"), pick("我說", "我说")),
                // An abbreviation keeps the tone typed (not 同志).
                (&zhuyin("ㄊㄨㄥˇㄓ"), pick("統治", "统治")),
            ],
        );
        let lunch = candidates(&mut session, &zhuyin("ㄐㄧㄣˉㄊㄧㄢˉㄨˇㄈㄢˋㄋㄧˇㄔˉㄕ"));
        assert_eq!(lunch[0], pick("今天午飯你吃啥", "今天午饭你吃啥"));
        let mut session = Session::new(lexicon(true));
        session.set_simplified(simplified);
        check_first(&mut session, &[("x", "下"), ("d", "的"), ("lizi", "例子"), ("womenmeitianzhishaogan", pick("我們每天至少幹", "我们每天至少干"))]);
        let cut = candidates(&mut session, "womenmeitianzhishaoga");
        assert!(cut[0].starts_with(pick("我們每天至少", "我们每天至少")), "{:?}", &cut[..3]);
    }
}

/// 裳 is ㄕㄤ˙ in 衣裳, but 皇上 is a word and 黃裳 is read otherwise; 略 is typed lue as well as lve; the dictionaries read
/// 誰 differently, which makes neither reading all of it.
#[test]
fn readings_belong_to_words_spellings_and_both_dictionaries() {
    for simplified in [false, true] {
        let pick = |trad: &'static str, simp: &'static str| if simplified { simp } else { trad };
        let mut session = Session::new(lexicon(false));
        session.set_simplified(simplified);
        check_first(&mut session, &[(&zhuyin("ㄏㄨㄤˊㄕㄤ˙"), "皇上")]);
        let mut session = Session::new(lexicon(true));
        session.set_simplified(simplified);
        check_first(&mut session, &[("shuile", "睡了"), ("sheile", pick("誰了", "谁了")), ("lve", "略")]);
    }
    check_first(&mut Session::new(lexicon(true)), &[("lue", "略"), ("nue", "虐")]);
}

#[test]
fn characters_between_japanese_words_fit_the_sentence() {
    let mut session = Session::new(lexicon(true));
    for (reading, word) in [("sushi", "寿司"), ("ramen", "ラーメン"), ("neko", "猫"), ("inu", "犬"), ("shiberu", "食べる")] {
        assert!(session.add_japanese_word(reading, word, 10000));
    }
    for (keys, traditional, simplified) in [
        ("woxihuansushiheramen", "我喜歡寿司和ラーメン", "我喜欢寿司和ラーメン"),
        ("woxiangshiberusushiheramen", "我想食べる寿司和ラーメン", "我想食べる寿司和ラーメン"),
        ("nekoheinu", "猫和犬", "猫和犬"),
        ("sushihenihao", "寿司和你好", "寿司和你好"),
        ("wodenekohenkeai", "我的猫很可愛", "我的猫很可爱"),
    ] {
        assert_eq!(session.mixed_pinyin(keys, false), traditional);
        assert_eq!(session.mixed_pinyin(keys, true), simplified);
    }
}

/// Letters that are Pinyin of a Chinese word and of a Japanese one's kanji are Japanese only as a whole stretch beside a
/// Japanese word; anywhere else in the Chinese around it they stay Chinese.
#[test]
fn kanji_typed_in_pinyin_need_a_japanese_word_beside_them() {
    let mut session = Session::new(lexicon(true));
    for (reading, word, weight) in [("haoki", "好き", 5000), ("neko", "猫", 8000), ("yinyue", "音楽", 3500), ("tianqi", "天気", 3500)] {
        assert!(session.add_japanese_word(reading, word, weight));
    }
    for (keys, expected) in [
        ("wohaokiyinyue", "我好き音楽"),
        ("woxihuannekoheyinyue", "我喜歡猫和音樂"),
        ("nekodeyinyue", "猫的音樂"),
        ("wohaokitianqihenhao", "我好き天氣很好"),
        ("woxihuannekodianhua", "我喜歡猫電話"),
        ("woxihuannekoshijie", "我喜歡猫世界"),
        ("woxihuanyinyue", ""),
    ] {
        assert_eq!(session.mixed_pinyin(keys, false), expected, "{keys}");
    }
}

#[test]
fn pinyin_abbreviations_typos_and_latin_words() {
    let mut session = Session::new(lexicon(true));
    check_first(&mut session, &[("smsh", "什麼時候"), ("jtws", "今天晚上"), ("hangzh", "杭州"), ("dangan", "檔案"), ("okmeiwenti", "OK沒問題")]);
    // Valid Pinyin is taken as meant, its correction comes second; what no Pinyin starts with is corrected first.
    assert_eq!(candidates(&mut session, "dubuqi")[..2], ["讀不起", "對不起"]);
    check_first(&mut session, &[("xeixie", "謝謝")]);
    let music = candidates(&mut session, "le");
    let place = |ch: &str| music.iter().position(|c| c == ch).unwrap_or(usize::MAX);
    assert!(place("樂") < place("勒") && place("勒") < place("乐"), "{music:?}");
}

#[test]
fn nine_key_and_double_pinyin_read_latin_words() {
    let lexicon = lexicon(true);
    let mut nine = Session::new_nine_key(Arc::clone(&lexicon)).expect("nine-key session");
    nine.set_simplified(true);
    check_first(&mut nine, &[("6563493684", "OK没问题")]);
    let mut paw = Session::new_shuangpin(lexicon, ShuangpinPreset::MeowpuutPaw).expect("double pinyin session");
    paw.set_simplified(true);
    check_first(&mut paw, &[("iphone", "iPhone"), ("okmqwfti", "OK没问题"), ("fagepptgqwo", "发个PPT给我")]);
}

#[test]
fn predictions_do_not_stop_inside_a_word() {
    let lexicon = lexicon(true);
    let mut raw = meowpuut_core::workspace::DecodeOutputSoA::with_capacity(64);
    let mut out = meowpuut_core::workspace::DecodeOutputSoA::with_capacity(64);
    lexicon.predict_into("今天", false, 8, &mut raw, &mut out);
    assert!(!out.contains_text("去超") && !out.contains_text("在公"));
    assert!(out.contains_text("去超市"));
}
