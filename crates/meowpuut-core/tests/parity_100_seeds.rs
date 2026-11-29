#![forbid(unsafe_code)]
//! 100-seed deterministic simulation parity test & zero-heap-allocation verification
//! against shipped rankings and their TSV/binary representations. The
//! Zhuyin baseline remains the original C++ reference.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use meowpuut_core::{Lexicon, Session};

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

const PINYIN_POOL: [&str; 50] = [
    "nihao", "woxihuanni", "jintiantianqihenhao", "xuexiaoshitang", "xiansheng",
    "pengyou", "shijieheping", "woxihuannidenekohenkeai", "nihaoshijie",
    "womenshihaopengyou", "zhuyinshurufa", "diannao", "chengxuyuan", "kaixin",
    "xiexieni", "mingtianjian", "bukeqi", "duibuqi", "meiguanxi", "zaoshanghao",
    "wanan", "woaini", "kafeiguan", "shuiguo", "watashixihuanneko", "sakurahenmei",
    "ni3hao3", "xian'an", "zhong1wen2", "ying1wen2", "ri4wen2", "fa3wen2",
    "nihaom", "woxihuanb", "womens", "jintianw", "pengyoum", "xianshengd",
    "nh", "wxhn", "jttqhh", "xxst", "xs", "py", "sjhp",
    "nihaonihao", "nihaoa", "shurufaceshi", "zheshiyigeceshi", "qingwen",
];

const ZHUYIN_POOL: [&str; 19] = [
    "su3cl3", "ji3vu3c0u3", "rupwu0wu0fu4cpcl3", "vm,6vul4", "v0g/ ",
    "q/7u.6", "g4r,4ck6qu/6", "su3cl3g4r,4", "ji3mp3g4cl3q/7u.6",
    "1j6e06", "vm,4vm,4su3", "au/6wu0ru04", "1j4d4f3", "ao6ej0uv7",
    "su3cl3a87", "2u04u/3", "t/6vu4m06", "d9vup ", "2u04sao3",
];

const CONTEXT_POOL: [&str; 10] = [
    "你", "我", "我們", "今天", "喜歡", "學校", "電影", "世界", "朋友", "",
];

const GOLDEN_100_SEEDS: [u64; 100] = [
    0x413cb4508352fce3, 0xb92fb3aa6ba8b87b, 0xc3098189410c081c, 0x6bae68093ca0f1c9,
    0x664f5fa5a0297432, 0x8aa1dc0dfef5a931, 0x89dd81f520ef9242, 0x75d6339436ebd233,
    0x4dbefd2ba328df39, 0x87c6ebef162e39d8, 0x51e451298486e545, 0xe747215b41663f57,
    0xb5d4f2e07becd516, 0x8a45a5f1168cd5d5, 0x1719b174be41adac, 0x4148619639c72a7d,
    0xebc9a9e41431fe55, 0x2f222703407df363, 0xec2dcf1f49b0b406, 0x8da09671d19a3c21,
    0xcd995ffa20dcee85, 0x72a288dfddee1a5a, 0xef001c165a07c52b, 0x70a9e90ff2759a14,
    0xf370294c5cb6d060, 0x48e580c4b1aa3dd3, 0x91bf3a1f7e65c075, 0x011e578b62420152,
    0xf68d14026ee1b447, 0x5aa9edb97da0d2cf, 0xbbe2d942d9149dfc, 0x392dc094d83878ab,
    0x1a0a4fc01947dcbc, 0x908881497976b483, 0x3880e28064fb1bd0, 0x14a512aff8fde191,
    0x413804b333606f53, 0x1872545c3ce7efd9, 0xf1790e5118153eda, 0x6806641cb227ff57,
    0x8b06de63328ba4b8, 0x57db100408901bbe, 0xeaa8383028b7ca8c, 0xca154721767f120b,
    0x6960d22fb02aa275, 0xfcf23d1362c21123, 0x54a1e0f1b7edcc7d, 0xcfa58c9a47da375c,
    0xc772fdd761568beb, 0x10b406f435a3080c, 0xc682b80c70b9171b, 0xb159ef682cc6ab0c,
    0x0db7ded832e5df10, 0xfe7365f40c025f7e, 0x98219de862303fea, 0xcb5ca8c1fe954fd6,
    0x3484562dddde8ae0, 0xa4a73064a2482292, 0xd79b73c154074d1b, 0xc16d3c4fd2a75ece,
    0xf534fc6ebbb83b31, 0x2e86c2a97cf5885b, 0xe0c351c806b7f0a6, 0xdc65418a1817a45e,
    0xb84633c13722b594, 0x6579a10b73b73129, 0x48272e9c8f12f7ed, 0x1406b468de853c9f,
    0x0c212f69023c4f4c, 0x5207eba3b84eb79c, 0x9a95b5d1305d2268, 0x42532efd1880629d,
    0x02fa5d651e16054d, 0x8ef1f94494fdcabe, 0xe9cb000665241b91, 0x2b61cac233926cf3,
    0x89f12d47d9b075a8, 0x3bc8a7143664ab5d, 0xb934fce7cc6ba409, 0x6f92695eb5b0218b,
    0x5e0e9dc149e699b3, 0x4e241bb7470c96cc, 0x70d1d86edbdb4521, 0xe4db923669832520,
    0xb42d4e0cfcbe9d2d, 0x6340acf6ceef3c50, 0x9a003f6ab918c907, 0x781c29e994115bfc,
    0x52bd29da9f6ed3f3, 0xbf9f488d1c59ea7c, 0x4bc392f9b279f73b, 0x1f6f168a814211ea,
    0x4b689e04f306327f, 0xcbf5bc55ba77e63f, 0xe714c7ed74ea7569, 0xa4e88771f435b545,
    0xfbcdd99bf1bcd701, 0x65561e18e699126b, 0x53310930ece5d585, 0xf7f0f981f434b5f6,
];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn mix_bytes(hash: &mut u64, data: &[u8]) {
    for &b in data {
        *hash ^= u64::from(b);
        *hash = hash.wrapping_mul(1099511628211);
    }
}

fn mix_str(hash: &mut u64, s: &str) {
    mix_bytes(hash, s.as_bytes());
    mix_bytes(hash, &[0xff]);
}

fn mix_u64(hash: &mut u64, v: u64) {
    mix_bytes(hash, &v.to_le_bytes());
}

fn run_seed(session: &mut Session, seed: usize, is_pinyin: bool) -> u64 {
    let mut rng = seed as u64;
    let mut hash = 14695981039346656037u64;

    for _step in 0..50 {
        let r = splitmix64(&mut rng);
        let op = r % 100;
        let mut handled = false;

        if op < 55 {
            let phrase = if is_pinyin {
                PINYIN_POOL[((r >> 8) as usize) % PINYIN_POOL.len()]
            } else {
                ZHUYIN_POOL[((r >> 8) as usize) % ZHUYIN_POOL.len()]
            };
            let take = 1 + (((r >> 16) as usize) % phrase.len());
            for &b in &phrase.as_bytes()[..take] {
                handled = session.key(i32::from(b));
            }
        } else if op < 65 {
            handled = session.key(0xff08);
        } else if op < 75 {
            let cnt = session.candidate_count();
            if cnt > 0 {
                let idx = ((r >> 8) as usize) % cnt;
                handled = session.choose(idx);
            }
        } else if op < 82 {
            handled = session.key(if (r & 1) != 0 { 0xff56 } else { 0xff55 });
        } else if op < 88 {
            session.set_simplified(((r >> 8) & 1) != 0);
            handled = true;
        } else if op < 94 {
            let ctx = CONTEXT_POOL[((r >> 8) as usize) % CONTEXT_POOL.len()];
            session.set_segment_context(ctx);
            handled = true;
        } else if op < 97 {
            handled = session.key(0xff0d);
        } else {
            handled = session.key(0xff1b);
        }

        mix_u64(&mut hash, u64::from(handled));
        mix_str(&mut hash, session.input());
        mix_str(&mut hash, session.preedit());
        mix_str(&mut hash, session.committed());
        mix_str(&mut hash, session.segment_context());
        mix_u64(&mut hash, session.page() as u64);

        let cnt = session.candidate_count();
        mix_u64(&mut hash, cnt as u64);
        for i in 0..cnt {
            mix_str(&mut hash, session.candidate(i));
            mix_u64(&mut hash, session.candidate_consumed(i) as u64);
            let info_opt = session.candidate_info(i);
            mix_u64(&mut hash, u64::from(info_opt.is_some()));
            let info = info_opt.unwrap();
            mix_u64(&mut hash, u64::from(info.kind));
            mix_u64(&mut hash, u64::from(info.score_kind));
            mix_u64(&mut hash, info.consumed_bytes);
            mix_u64(&mut hash, info.remaining_offset_bytes);
            let score_str = format!("{:.9}", info.score);
            mix_str(&mut hash, &score_str);
        }

        if is_pinyin {
            let q = PINYIN_POOL[((r >> 24) as usize) % PINYIN_POOL.len()];
            let simp = ((r >> 32) & 1) != 0;
            let mp = session.mixed_pinyin(q, simp);
            mix_str(&mut hash, mp);
            let (pref, pref_cons) = session.mixed_pinyin_prefix(q, simp);
            mix_str(&mut hash, pref);
            mix_u64(&mut hash, pref_cons as u64);
        }
        session.clear_commit();
    }
    hash
}

#[test]
fn parity_100_random_seeds_zero_diff_and_zero_hot_allocs() {
    let root = repo_root();
    let py_tsv = fs::read_to_string(root.join(".build/lexicon/native-pinyin.tsv"))
        .expect("read native-pinyin.tsv");
    let zy_tsv = fs::read_to_string(root.join(".build/lexicon/native-zhuyin.tsv"))
        .expect("read native-zhuyin.tsv");

    let py_lex = Arc::new(Lexicon::load(&py_tsv).expect("load pinyin lexicon"));
    let zy_lex = Arc::new(Lexicon::load(&zy_tsv).expect("load zhuyin lexicon"));
    let base_bytes = fs::read(root.join(".build/lexicon/mimo_base.bin")).expect("read mimo_base.bin");
    let py_base_lex = Arc::new(Lexicon::load_from_base(&base_bytes, true).expect("load pinyin from mimo_base.bin"));
    let zy_base_lex = Arc::new(Lexicon::load_from_base(&base_bytes, false).expect("load zhuyin from mimo_base.bin"));
    assert_eq!(py_base_lex.words.len(), py_lex.words.len());
    assert_eq!(py_base_lex.words.flags, py_lex.words.flags);
    assert_eq!(zy_base_lex.words.len(), zy_lex.words.len());
    assert_eq!(zy_base_lex.words.flags, zy_lex.words.flags);

    let mut py_reused = Session::new(Arc::clone(&py_lex));
    let mut py_bin_session = Session::new(Arc::clone(&py_base_lex));
    for sess in [&mut py_reused, &mut py_bin_session] {
        sess.add_japanese_word("watashi", "私", 5500);
        sess.add_japanese_word("neko", "猫", 5200);
        sess.add_japanese_word("kawaii", "可愛い", 5300);
        sess.add_japanese_word("arigatou", "ありがとう", 5600);
        sess.add_japanese_word("konnichiwa", "こんにちは", 5400);
        sess.add_japanese_word("sakura", "桜", 4800);
        sess.add_japanese_word("tokyo", "東京", 5100);
        sess.add_japanese_word("sushi", "寿司", 4900);
        sess.add_japanese_word("au", "会う", 4200);
        sess.add_japanese_word("ai", "愛", 3500);
    }

    let mut zy_reused = Session::new(Arc::clone(&zy_lex));
    let mut zy_bin_session = Session::new(Arc::clone(&zy_base_lex));

    // MEOWPUUT_PARITY_PRINT=1 prints the table for GOLDEN_100_SEEDS instead of
    // comparing with it (after an intended lexicon or ranking change).
    let print = std::env::var_os("MEOWPUUT_PARITY_PRINT").is_some();
    let mut printed = Vec::with_capacity(GOLDEN_100_SEEDS.len());
    for (seed, &expected_hash) in GOLDEN_100_SEEDS.iter().enumerate() {
        let is_pinyin = seed % 2 == 0;
        let (actual_hash, bin_hash) = if is_pinyin {
            py_reused.clear();
            py_reused.set_simplified(false);
            py_bin_session.clear();
            py_bin_session.set_simplified(false);
            (run_seed(&mut py_reused, seed, true), run_seed(&mut py_bin_session, seed, true))
        } else {
            zy_reused.clear();
            zy_reused.set_simplified(false);
            zy_bin_session.clear();
            zy_bin_session.set_simplified(false);
            (run_seed(&mut zy_reused, seed, false), run_seed(&mut zy_bin_session, seed, false))
        };

        assert_eq!(
            actual_hash, bin_hash,
            "Binary vs TSV mismatch at seed {seed}: tsv={actual_hash:016x}, bin={bin_hash:016x}"
        );
        if print {
            printed.push(actual_hash);
            continue;
        }
        assert_eq!(
            actual_hash, expected_hash,
            "Mismatch at seed {seed}: actual={actual_hash:016x}, expected={expected_hash:016x}"
        );
    }
    if print {
        println!("GOLDEN_100_SEEDS_BEGIN");
        for row in printed.chunks(4) {
            let cells: Vec<String> = row.iter().map(|h| format!("0x{h:016x}")).collect();
            println!("    {},", cells.join(", "));
        }
        println!("GOLDEN_100_SEEDS_END");
    }

    // Verify zero heap allocations across hot simulation loops once warmed up:
    let py_cap_before = py_reused.capacity_signature();
    let zy_cap_before = zy_reused.capacity_signature();
    for seed in 0..20 {
        py_reused.clear();
        py_reused.set_simplified(false);
        let _ = run_seed(&mut py_reused, seed * 2, true);
        zy_reused.clear();
        zy_reused.set_simplified(false);
        let _ = run_seed(&mut zy_reused, seed * 2 + 1, false);
    }
    assert_eq!(
        py_reused.capacity_signature(),
        py_cap_before,
        "Pinyin hot simulation loop grew heap capacity"
    );
    assert_eq!(
        zy_reused.capacity_signature(),
        zy_cap_before,
        "Zhuyin hot simulation loop grew heap capacity"
    );
}
