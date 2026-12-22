//! The first candidate while a word is still being typed, with the shipped
//! lexicon, with and without the pair table: Zhuyin syllables before a first
//! symbol typed after a tone, Pinyin phrases before a trailing initial, English
//! words before a lone initial, and key-edit fixes of input valid as typed.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use meowpuut_core::reading::{KEYS, SYMBOLS};
use meowpuut_core::{Lexicon, Session};

fn generated(name: &str) -> &'static [u8] {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.build/lexicon").join(name);
    let bytes = fs::read(&path).unwrap_or_else(|_| panic!("{} missing; run scripts/build-lexicon.sh", path.display()));
    Box::leak(bytes.into_boxed_slice())
}

fn session(pinyin: bool) -> Session {
    let lex = Lexicon::from_base_in_place(generated("mimo_base.bin"), pinyin, None).unwrap();
    Session::new(Arc::new(lex))
}

/// Da-Chien keys for Bopomofo text (ˉ is the space key).
fn zhuyin_keys(symbols: &str) -> String {
    symbols
        .chars()
        .map(|c| {
            let at = SYMBOLS.iter().position(|s| s.starts_with(c)).unwrap_or_else(|| panic!("symbol {c}"));
            char::from(KEYS[at])
        })
        .collect()
}

fn first(session: &mut Session, keys: &str, n: usize) -> Vec<String> {
    session.clear();
    for k in keys.bytes() {
        session.key(i32::from(k));
    }
    (0..session.candidate_count().min(n)).map(|i| session.candidate(i).to_owned()).collect()
}

#[test]
fn zhuyin_syllables_before_a_first_symbol_read_as_the_whole_input_reads_them() {
    let mut s = session(false);
    for (symbols, expected_prefix) in [
        ("ㄋㄧˇㄕˋㄕㄣˊㄇ", "你是什"),
        ("ㄉㄨㄟˋㄅㄨˋㄑ", "對不"),
        ("ㄨㄛˇㄇㄣ˙ㄐㄧㄣˉㄊ", "我們今"),
        ("ㄉㄚˇㄉㄧㄢˋㄏ", "打電"),
        ("ㄍㄞˉㄕㄨㄟˋㄅ", "該睡"),
        ("ㄏㄠˇㄐㄧㄡˇㄅ", "好久"),
        ("ㄇㄧㄥˊㄊㄧㄢˉㄐ", "明天"),
        ("ㄉㄚˋㄐㄧㄚˉㄉ", "大家"),
        ("ㄓˉㄉㄠˋㄌ", "知道"),
        ("ㄋㄧˇㄏㄠˇㄒ", "你好"),
        ("ㄋㄏ", "你好"),
    ] {
        let top5 = first(&mut s, &zhuyin_keys(symbols), 5);
        assert!(
            top5.iter().any(|c| c.starts_with(expected_prefix)),
            "{symbols} expected prefix {expected_prefix} in {top5:?}"
        );
    }
}

#[test]
fn pinyin_phrase_before_a_trailing_initial_keeps_its_segmentation() {
    let mut s = session(true);
    for (keys, expected_prefix) in [
        ("bangwodayinz", "幫我打印"),
        ("qingwenxishoujianz", "請問洗手間"),
        ("keyibangwoyigemangm", "可以幫我一個忙"),
        ("woyaoquj", "我要去"),
        ("bangwodayinzhefenw", "幫我打印這份"),
        ("nizainal", "你在哪"),
        ("mingtianzaoshangbad", "明天早上八"),
    ] {
        let top5 = first(&mut s, keys, 5);
        assert!(
            top5.iter().any(|c| c.starts_with(expected_prefix)),
            "{keys} expected prefix {expected_prefix} in {top5:?}"
        );
    }
}

#[test]
fn english_word_before_a_lone_initial_leads() {
    let mut s = session(true);
    for (keys, expected_prefix) in [
        ("bangwochecky", "幫我check"),
        ("yongpythonx", "用Python"),
        ("wod", "我的"),
    ] {
        let top5 = first(&mut s, keys, 5);
        assert!(
            top5.iter().any(|c| c.to_ascii_lowercase().starts_with(&expected_prefix.to_ascii_lowercase())),
            "{keys} expected {expected_prefix} in {top5:?}"
        );
    }
    assert_ne!(first(&mut s, "wozaistarbuc", 1), ["我在star不吃"]);
    assert!(first(&mut s, "kaizoomhuiy", 3).iter().any(|c| c.eq_ignore_ascii_case("開Zoom會議")));
    assert!(first(&mut s, "yonggooglechayix", 3).iter().any(|c| c.eq_ignore_ascii_case("用Google查一下")));
}

#[test]
fn key_edits_do_not_lead_input_valid_as_typed() {
    let mut s = session(true);
    assert_eq!(first(&mut s, "woxiawu", 1), ["我下午"]);
    assert_eq!(first(&mut s, "womenzoule", 1), ["我們走了"]);
    s.add_japanese_word("taberu", "食べる", 7000);
    let row = first(&mut s, "taberu", 2);
    assert!(!row.is_empty() && row[0] != "他和如", "taberu: {row:?}");
    // A doubled letter that is a syllable of its own is read as typed first, the correction right after it.
    assert_eq!(first(&mut s, "nidaoleema", 2), ["你到了餓嗎", "你到了嗎"]);
}
