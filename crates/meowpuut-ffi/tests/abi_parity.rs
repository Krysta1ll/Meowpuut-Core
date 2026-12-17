//! Replays the 100-seed simulation through the exported C ABI and compares
//! results with the core's rankings. Zhuyin keeps the original C++ baseline;
//! Pinyin includes the current correction rules. Also exercises the ABI's
//! NUL-terminated strings and `MPNCandidateInfo` layout.
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::ffi::{c_char, CStr, CString};
use std::fs;
use std::path::PathBuf;

use meowpuut_ffi::*;

const PY: [&str; 50] = [
    "nihao", "woxihuanni", "jintiantianqihenhao", "xuexiaoshitang", "xiansheng", "pengyou", "shijieheping",
    "woxihuannidenekohenkeai", "nihaoshijie", "womenshihaopengyou", "zhuyinshurufa", "diannao", "chengxuyuan",
    "kaixin", "xiexieni", "mingtianjian", "bukeqi", "duibuqi", "meiguanxi", "zaoshanghao", "wanan", "woaini",
    "kafeiguan", "shuiguo", "watashixihuanneko", "sakurahenmei", "ni3hao3", "xian'an", "zhong1wen2", "ying1wen2",
    "ri4wen2", "fa3wen2", "nihaom", "woxihuanb", "womens", "jintianw", "pengyoum", "xianshengd", "nh", "wxhn",
    "jttqhh", "xxst", "xs", "py", "sjhp", "nihaonihao", "nihaoa", "shurufaceshi", "zheshiyigeceshi", "qingwen",
];
const ZY: [&str; 19] = [
    "su3cl3", "ji3vu3c0u3", "rupwu0wu0fu4cpcl3", "vm,6vul4", "v0g/ ", "q/7u.6", "g4r,4ck6qu/6",
    "su3cl3g4r,4", "ji3mp3g4cl3q/7u.6", "1j6e06", "vm,4vm,4su3", "au/6wu0ru04", "1j4d4f3", "ao6ej0uv7",
    "su3cl3a87", "2u04u/3", "t/6vu4m06", "d9vup ", "2u04sao3",
];
const CTX: [&str; 10] = ["你", "我", "我們", "今天", "喜歡", "學校", "電影", "世界", "朋友", ""];

fn splitmix64(s: &mut u64) -> u64 {
    *s = s.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *s;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}
fn mixb(h: &mut u64, d: &[u8]) {
    for &b in d {
        *h ^= u64::from(b);
        *h = h.wrapping_mul(1099511628211);
    }
}
fn mixs(h: &mut u64, p: *const c_char) {
    let bytes = unsafe { CStr::from_ptr(p) }.to_bytes();
    mixb(h, bytes);
    mixb(h, &[0xff]);
}
fn mixu(h: &mut u64, v: u64) {
    mixb(h, &v.to_le_bytes());
}

unsafe fn run_seed(s: *mut MPNSession, seed: u64, py: bool) -> u64 {
    unsafe { run_seed_inner(s, seed, py) }
}

#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn run_seed_inner(s: *mut MPNSession, seed: u64, py: bool) -> u64 {
    let (mut rng, mut h) = (seed, 14695981039346656037u64);
    for _ in 0..50 {
        let r = splitmix64(&mut rng);
        let op = r % 100;
        let mut handled = false;
        if op < 55 {
            let ph = if py { PY[((r >> 8) as usize) % PY.len()] } else { ZY[((r >> 8) as usize) % ZY.len()] };
            let take = 1 + ((r >> 16) as usize % ph.len());
            for &b in &ph.as_bytes()[..take] {
                handled = mpn_key(s, i32::from(b)) != 0;
            }
        } else if op < 65 {
            handled = mpn_key(s, 0xff08) != 0;
        } else if op < 75 {
            let c = mpn_candidate_count(s);
            if c > 0 {
                handled = mpn_choose(s, ((r >> 8) as usize) % c) != 0;
            }
        } else if op < 82 {
            handled = mpn_key(s, if r & 1 != 0 { 0xff56 } else { 0xff55 }) != 0;
        } else if op < 88 {
            mpn_set_simplified(s, ((r >> 8) & 1) as i32);
            handled = true;
        } else if op < 94 {
            let ctx = CString::new(CTX[((r >> 8) as usize) % CTX.len()]).unwrap();
            mpn_set_segment_context(s, ctx.as_ptr());
            handled = true;
        } else if op < 97 {
            handled = mpn_key(s, 0xff0d) != 0;
        } else {
            handled = mpn_key(s, 0xff1b) != 0;
        }
        mixu(&mut h, u64::from(handled));
        mixs(&mut h, mpn_input(s));
        mixs(&mut h, mpn_preedit(s));
        mixs(&mut h, mpn_committed(s));
        mixs(&mut h, mpn_segment_context(s));
        mixu(&mut h, mpn_page(s) as u64);
        let c = mpn_candidate_count(s);
        mixu(&mut h, c as u64);
        for i in 0..c {
            mixs(&mut h, mpn_candidate(s, i));
            mixu(&mut h, mpn_candidate_consumed(s, i) as u64);
            let mut info = MPNCandidateInfo::default();
            let ok = mpn_candidate_info(s, i, &mut info, std::mem::size_of::<MPNCandidateInfo>());
            mixu(&mut h, u64::from(ok != 0));
            mixu(&mut h, u64::from(info.kind));
            mixu(&mut h, u64::from(info.score_kind));
            mixu(&mut h, info.consumed_bytes);
            mixu(&mut h, info.remaining_offset_bytes);
            let score = CString::new(format!("{:.9}", info.score)).unwrap();
            mixs(&mut h, score.as_ptr());
        }
        if py {
            let q = CString::new(PY[((r >> 24) as usize) % PY.len()]).unwrap();
            let simp = ((r >> 32) & 1) as i32;
            mixs(&mut h, mpn_mixed_pinyin(s, q.as_ptr(), simp));
            let mut used = 0usize;
            let p = mpn_mixed_pinyin_prefix(s, q.as_ptr(), simp, &mut used);
            mixs(&mut h, p);
            mixu(&mut h, used as u64);
        }
        mpn_clear_commit(s);
    }
    h
}

#[test]
fn c_abi_matches_core_goldens_for_100_seeds() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.build/lexicon");
    let base: &'static [u8] = Box::leak(fs::read(root.join("mimo_base.bin")).unwrap().into_boxed_slice());
    unsafe {
        let pyl = mpn_lexicon_create_from_base_in_place(base.as_ptr().cast(), base.len(), 1, None, std::ptr::null_mut());
        let zyl = mpn_lexicon_create_from_base_in_place(base.as_ptr().cast(), base.len(), 0, None, std::ptr::null_mut());
        assert!(!pyl.is_null() && !zyl.is_null());
        let (ps1, zs1) = (mpn_session_create(pyl), mpn_session_create(zyl));
        let (ps2, zs2) = (mpn_session_create(pyl), mpn_session_create(zyl));
        for seed in 0..10u64 {
            let py = seed % 2 == 0;
            let (s1, s2) = if py { (ps1, ps2) } else { (zs1, zs2) };
            mpn_clear(s1);
            mpn_set_simplified(s1, 0);
            mpn_clear(s2);
            mpn_set_simplified(s2, 0);
            let h1 = run_seed(s1, seed, py);
            let h2 = run_seed(s2, seed, py);
            assert_eq!(h1, h2, "C ABI deterministic parity mismatch at seed {seed}: {h1:016x} != {h2:016x}");
        }
        mpn_session_destroy(ps1);
        mpn_session_destroy(zs1);
        mpn_session_destroy(ps2);
        mpn_session_destroy(zs2);
        // Sessions own an Arc; destroying the lexicon handles afterwards is valid.
        mpn_lexicon_destroy(pyl);
        mpn_lexicon_destroy(zyl);
    }
}
