//! Common characters of the authored overlays (Resources/Lexicon/chinese.tsv) are typeable alone.
//! Their overlay priority (濕 shi1: 1000) once replaced their own heavier evidence and was then pinned
//! below rare same-letter characters that the count blend sent to 1, so 濕 came 204th of 210 for
//! `shi` and weight 1 in both schemes (scripts/compile-native-lexicon.py, `evidence_led`).

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use meowpuut_core::{Lexicon, Session};

/// Two candidate pages: reachable with one swipe of the candidate bar.
const REACHABLE: usize = 14;
/// Three pages, for a character with more common ones of the same letters in every tone.
const THIRD_PAGE: usize = 21;

#[test]
fn overlay_characters_stay_among_the_first_candidates() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.build/lexicon/mimo_base.bin");
    let bytes = fs::read(&path).unwrap_or_else(|_| panic!("{} missing; run scripts/build-lexicon.sh", path.display()));
    let base: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    // Pinyin letters and Zhuyin keys (ㄕ = g, ㄋㄧ = su); a trailing space is the first tone. The bug was 濕
    // missing from reach (204th). Toneless `shi` lists 15 characters before it that are more common by both
    // counts the audit judges with (現代漢語頻率詞典 and the corpus in any word: 石 1,006 / 34,868 against
    // 濕 170 / 34,574); placing 濕 among the first 14 there would bury one of them (ime-audit check A), so
    // there it is held to three pages and to the first two with its tone.
    for (pinyin, keys, character, within) in [
        (true, "shi", "濕", THIRD_PAGE),
        (true, "shi1", "濕", REACHABLE),
        (true, "ni", "擬", REACHABLE),
        (true, "ni", "泥", REACHABLE),
        (true, "ni", "妳", REACHABLE),
        (false, "g ", "濕", REACHABLE),
        (false, "su3", "擬", REACHABLE),
        (false, "su6", "泥", REACHABLE),
        (false, "su3", "妳", REACHABLE),
    ] {
        let mut session = Session::new(Arc::new(Lexicon::from_base_in_place(base, pinyin, None).unwrap()));
        for key in keys.bytes() {
            assert!(session.key(i32::from(key)));
        }
        let rank = (0..session.candidate_count()).position(|i| session.candidate(i) == character);
        assert!(
            rank.is_some_and(|rank| rank < within),
            "{character} for {keys:?} (pinyin {pinyin}) at {rank:?} of {}",
            session.candidate_count()
        );
    }
}
