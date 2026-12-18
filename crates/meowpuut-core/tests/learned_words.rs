//! Words taught with `Session::learn_word` are offered inside longer inputs, only under the reading they were
//! chosen for, in Pinyin and Zhuyin, and go away with `clear_learned_words`.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use meowpuut_core::reading::{KEYS, SYMBOLS};
use meowpuut_core::{Lexicon, Session};

fn session(pinyin: bool) -> Session {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.build/lexicon/mimo_base.bin");
    let bytes = fs::read(&path).unwrap_or_else(|_| panic!("{} missing; run scripts/build-lexicon.sh", path.display()));
    let lex = Lexicon::from_base_in_place(Box::leak(bytes.into_boxed_slice()), pinyin, None).unwrap();
    Session::new(Arc::new(lex))
}

/// Da-Chien keys for Bopomofo text (ˉ is the space key).
fn zhuyin_keys(symbols: &str) -> String {
    symbols
        .chars()
        .map(|c| char::from(KEYS[SYMBOLS.iter().position(|s| s.starts_with(c)).unwrap_or_else(|| panic!("symbol {c}"))]))
        .collect()
}

fn first(session: &mut Session, keys: &str) -> String {
    session.clear();
    for k in keys.bytes() {
        session.key(i32::from(k));
    }
    session.candidate(0).to_owned()
}

#[test]
fn learned_word_leads_inside_a_sentence_until_cleared() {
    let mut s = session(true);
    assert_eq!(first(&mut s, "wogenxiaowenshuole"), "我跟小雯說了");
    assert!(s.learn_word("xiaowen", "曉雯", 2));
    assert_eq!(first(&mut s, "wogenxiaowenshuole"), "我跟曉雯說了");
    // A reading the word was not chosen for, or that does not give one syllable per character, teaches nothing.
    assert!(!s.learn_word("xiaowen", "曉雯們", 2));
    assert!(!s.learn_word("shiyan", "曉雯", 2));
    s.clear_learned_words();
    assert_eq!(first(&mut s, "wogenxiaowenshuole"), "我跟小雯說了");
}

#[test]
fn zhuyin_learns_from_its_own_keys() {
    let mut s = session(false);
    let sentence = zhuyin_keys("ㄨㄛˇㄍㄣㄒㄧㄠˇㄨㄣˊㄕㄨㄛㄌㄜ˙");
    assert_ne!(first(&mut s, &sentence), "我跟曉雯說了");
    assert!(s.learn_word(&zhuyin_keys("ㄒㄧㄠˇㄨㄣˊ"), "曉雯", 2));
    assert_eq!(first(&mut s, &sentence), "我跟曉雯說了");
}
