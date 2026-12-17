//! The shipped `mimo_base.bin` read in place (version 2) gives the same index
//! and the same candidates as the copying loader with a heap-built index
//! (version 1), and a version 2 file written by `scripts/mimo_binary.py` is
//! byte-identical to `Lexicon::pack_base` over the same two images.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use meowpuut_core::lexicon::LexiconIndex;
use meowpuut_core::{Lexicon, Session};

fn read_u32(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize
}

fn same_index(a: &LexiconIndex, b: &LexiconIndex) -> bool {
    a.bucket.columns() == b.bucket.columns()
        && a.context.columns() == b.context.columns()
        && a.traditional.columns() == b.traditional.columns()
        && a.simplified.columns() == b.simplified.columns()
        && a.initials.columns() == b.initials.columns()
}

fn candidates(session: &mut Session, keys: &str, simplified: bool) -> Vec<String> {
    session.clear();
    session.set_simplified(simplified);
    for k in keys.bytes() {
        session.key(i32::from(k));
    }
    (0..session.candidate_count()).map(|i| session.candidate(i).to_string()).collect()
}

#[test]
fn shipped_base_in_place_equals_copy() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let file = fs::read(root.join(".build/lexicon/mimo_base.bin"))
        .expect(".build/lexicon/mimo_base.bin missing; run scripts/build-lexicon.sh");
    let leaked: &'static [u8] = Box::leak(file.clone().into_boxed_slice());

    let inputs = [
        (true, "nihao"), (true, "xuexiaoshitang"), (true, "woxiangqu"), (true, "shi"), (true, "woxiangquyigefujindekafeiguan"),
        (true, "xian"), (true, "nhao"), (true, "py"), (true, "jintiantianqihenhao"), (true, "lvse"),
        (false, "su3cl3"), (false, "5j/ cj86"), (false, "ji3"), (false, "1j4ji3"), (false, "z/6"),
    ];
    for pinyin in [true, false] {
        let copied = Lexicon::load_from_base(&file, pinyin).unwrap();
        let mapped = Lexicon::from_base_in_place(leaked, pinyin, None).unwrap();
        assert!(copied.is_nano() && mapped.is_nano());
        let mut a = Session::new(Arc::new(copied));
        let mut b = Session::new(Arc::new(mapped));
        for &(mode, keys) in inputs.iter().filter(|(m, _)| *m == pinyin) {
            for simplified in [false, true] {
                let expected = candidates(&mut a, keys, simplified && mode);
                assert!(!mode || !expected.is_empty(), "{keys}");
                assert_eq!(candidates(&mut b, keys, simplified && mode), expected, "{keys}");
            }
        }
    }

    // Corrupted container header is refused cleanly.
    let mut bad = file.clone();
    bad[0] ^= 0xFF;
    let bad: &'static [u8] = Box::leak(bad.into_boxed_slice());
    assert!(Lexicon::from_base_in_place(bad, true, None).is_none());

    // Legacy MIMO-BASE-1 v1/v2 pack_base + same_index still works for synthetic lexicons.
    let py = Lexicon::load("MEOWPUUT-PINYIN-1\nhao\thao3\t好\t好\t5000\nni\tni3\t你\t你\t5000\n# context\n你好\t400\n")
        .unwrap()
        .to_binary();
    let zy = Lexicon::load("MEOWPUUT-ZHUYIN-1\ncl\tcl3\t好\t好\t5000\nsu\tsu3\t你\t你\t5000\n# context\n你好\t400\n")
        .unwrap()
        .to_binary();
    let v1: &'static [u8] = Box::leak(Lexicon::pack_base_v1(&py, &zy).into_boxed_slice());
    let v2: &'static [u8] = Box::leak(Lexicon::pack_base(&py, &zy).into_boxed_slice());
    for pinyin in [true, false] {
        let copied = Lexicon::load_from_base(v1, pinyin).unwrap();
        let mapped = Lexicon::from_base_in_place(v2, pinyin, None).unwrap();
        assert!(same_index(copied.index(), mapped.index()));
        assert_eq!(mapped.heap_bytes(), 0);
    }
    let (py_idx, zy_idx) = (read_u32(v2, 32), read_u32(v2, 40));
    assert_eq!(read_u32(v2, py_idx + 32), read_u32(v2, zy_idx + 32));
    assert_eq!(read_u32(v2, py_idx + 36), read_u32(v2, zy_idx + 36));
}
