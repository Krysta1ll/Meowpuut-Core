//! Clean-room Cangjie & Sucheng integration tests.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use meowpuut_core::assoc::{pack_image, Assoc};
use meowpuut_core::cangjie::{
    format_radical_preedit, radical_label, CangjieEngine, CangjieTable, ShapeMode,
    SuchengRankMode, MIMO_CJ_MAGIC,
};
use meowpuut_core::lexicon::WordIds;
use meowpuut_core::pairs::Pairs;
use meowpuut_core::{CandidateKind, Lexicon};

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../DataSources/mimo-cangjie")
}

fn load_shipped_binary() -> Arc<CangjieTable> {
    let bin_path = data_dir().join("mimo_cangjie.bin");
    let bytes = std::fs::read(&bin_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", bin_path.display()));
    assert!(
        bytes.len() < 500_000,
        "mimo_cangjie.bin must be < 500 KB, got {} bytes",
        bytes.len()
    );
    let table = CangjieTable::from_binary(&bytes).expect("valid MIMO-CJ-1 binary");
    assert!(
        table.len() > 20_000,
        "expected > 20,000 entries, got {}",
        table.len()
    );
    Arc::new(table)
}

#[test]
fn shipped_tsv_and_binary_parity_and_blocked_terms_absent() {
    let tsv_path = data_dir().join("cangjie_unihan.tsv");
    let tsv = std::fs::read_to_string(&tsv_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", tsv_path.display()));
    assert!(!tsv.contains('婊') && !tsv.contains('嫖'));

    let tsv_table = Arc::new(CangjieTable::from_tsv(&tsv).expect("valid cangjie_unihan.tsv"));
    let bin_table = load_shipped_binary();
    assert_eq!(tsv_table.len(), bin_table.len());

    // Roundtrip from_tsv -> to_binary -> from_binary
    let recompiled = tsv_table.to_binary();
    let roundtrip = CangjieTable::from_binary(&recompiled).expect("roundtrip valid");
    assert_eq!(roundtrip.len(), bin_table.len());

    let mut e_tsv = CangjieEngine::new(tsv_table, ShapeMode::Cangjie);
    let mut e_bin = CangjieEngine::new(bin_table, ShapeMode::Cangjie);
    for query in ["a", "ab", "wirm", "azc", "az", "hqi", "onf"] {
        let c1 = e_tsv.lookup(query);
        let c2 = e_bin.lookup(query);
        assert_eq!(c1, c2, "count mismatch for {query}");
        for i in 0..c1 {
            assert_eq!(e_tsv.candidate(i), e_bin.candidate(i));
        }
    }
}

#[test]
fn in_place_binary_uses_zero_heap_bytes() {
    let bin_path = data_dir().join("mimo_cangjie.bin");
    let leaked: &'static [u8] = Box::leak(
        std::fs::read(&bin_path)
            .expect("read mimo_cangjie.bin")
            .into_boxed_slice(),
    );
    let table = CangjieTable::from_binary_in_place(leaked, None).expect("valid in-place binary");
    assert!(table.is_in_place());
    assert_eq!(table.heap_bytes(), 0);
    assert!(table.len() > 20_000);
}

#[test]
fn strict_header_and_bounds_validation_rejects_corrupt_inputs() {
    // TSV validation failures
    assert!(CangjieTable::from_tsv("").is_none());
    assert!(CangjieTable::from_tsv("WRONG-HEADER\na\t日\t日\t100\n").is_none());
    assert!(CangjieTable::from_tsv("MEOWPUUT-CANGJIE-1\naz\t日\t日\t100\n").is_none());
    assert!(CangjieTable::from_tsv("MEOWPUUT-CANGJIE-1\naaaaaa\t日\t日\t100\n").is_none());
    assert!(CangjieTable::from_tsv("MEOWPUUT-CANGJIE-1\na\t日月\t日\t100\n").is_none());
    assert!(CangjieTable::from_tsv("MEOWPUUT-CANGJIE-1\na\t日\t日\tbad\n").is_none());

    // Binary validation failures
    let mini = CangjieTable::from_tsv("MEOWPUUT-CANGJIE-1\na\t日\t日\t7891\nab\t明\t明\t6981\n")
        .unwrap()
        .to_binary();
    assert!(CangjieTable::from_binary(&[]).is_none());
    assert!(CangjieTable::from_binary(&mini[..mini.len() - 1]).is_none());

    let mut bad_magic = mini.clone();
    bad_magic[0..9].copy_from_slice(b"MIMO-XX-1");
    assert!(CangjieTable::from_binary(&bad_magic).is_none());
    assert_eq!(&mini[..12], MIMO_CJ_MAGIC);

    let mut bad_version = mini.clone();
    bad_version[12..16].copy_from_slice(&99u32.to_le_bytes());
    assert!(CangjieTable::from_binary(&bad_version).is_none());

    let mut bad_file_len = mini.clone();
    bad_file_len[56..60].copy_from_slice(&(mini.len() as u32 + 4).to_le_bytes());
    assert!(CangjieTable::from_binary(&bad_file_len).is_none());
}

#[test]
fn public_domain_radicals_and_preedit_formatting() {
    let expected = [
        (b'a', "日"),
        (b'b', "月"),
        (b'c', "金"),
        (b'd', "木"),
        (b'e', "水"),
        (b'f', "火"),
        (b'g', "土"),
        (b'h', "竹"),
        (b'i', "戈"),
        (b'j', "十"),
        (b'k', "大"),
        (b'l', "中"),
        (b'm', "一"),
        (b'n', "弓"),
        (b'o', "人"),
        (b'p', "心"),
        (b'q', "手"),
        (b'r', "口"),
        (b's', "尸"),
        (b't', "廿"),
        (b'u', "山"),
        (b'v', "女"),
        (b'w', "田"),
        (b'x', "難"),
        (b'y', "卜"),
        (b'z', "重"),
    ];
    for (k, label) in expected {
        assert_eq!(radical_label(k), Some(label));
        assert_eq!(radical_label(k.to_ascii_uppercase()), Some(label));
    }
    assert_eq!(radical_label(b'1'), None);

    let mut preedit = String::new();
    format_radical_preedit("wirm", &mut preedit);
    assert_eq!(preedit, "田戈口一");
    format_radical_preedit("azc", &mut preedit);
    assert_eq!(preedit, "日重金");
}

#[test]
fn cangjie_exact_prefix_wildcard_hans_and_no_spatial_fuzzy() {
    let table = load_shipped_binary();
    let mut engine = CangjieEngine::new(Arc::clone(&table), ShapeMode::Cangjie);

    // Exact match first, then prefix completions (3..=5 keys)
    assert!(engine.lookup("ab") > 1);
    assert_eq!(engine.candidate(0), "明");
    assert_eq!(
        engine.candidate_info(0).unwrap().kind,
        CandidateKind::Exact as u32
    );
    let mut saw_prefix = false;
    for i in 1..engine.candidate_count() {
        if !engine.candidate_detail(i).unwrap().is_exact {
            saw_prefix = true;
            assert_eq!(
                engine.candidate_info(i).unwrap().kind,
                CandidateKind::Partial as u32
            );
            break;
        }
    }
    assert!(saw_prefix, "expected prefix completions after exact match");

    // Traditional vs Simplified (`hans: bool`)
    assert!(engine.lookup("wirm") >= 1);
    assert_eq!(engine.candidate(0), "國");
    engine.set_simplified(true);
    assert_eq!(engine.candidate(0), "国");
    engine.set_simplified(false);
    assert_eq!(engine.candidate(0), "國");

    // Middle wildcard `azc`: matches 3..=5-code chars starting with `a` and ending with `c`
    let mut code_buf = [0u8; 5];
    assert!(engine.lookup("azc") > 0);
    for i in 0..engine.candidate_count() {
        let idx = engine.candidate_detail(i).unwrap().entry_index as usize;
        let len = table.entry_code_bytes(idx, &mut code_buf);
        assert!(
            (3..=5).contains(&len),
            "azc matched non-3..=5 code {:?}",
            std::str::from_utf8(&code_buf[..len])
        );
        assert_eq!(code_buf[0], b'a');
        assert_eq!(code_buf[len - 1], b'c');
    }

    // Trailing wildcard `az`: matches `a*`
    assert!(engine.lookup("az") > 10);
    let az_cands: Vec<&str> = (0..engine.candidate_count())
        .map(|i| engine.candidate(i))
        .collect();
    assert!(az_cands.contains(&"日"));
    assert!(az_cands.contains(&"明"));

    // Position 0 rejects 'z' wildcard
    assert_eq!(engine.lookup("za"), 0);
    assert!(!engine.key(i32::from(b'z')));

    // Max 5 keys enforced
    engine.reset();
    for b in b"abcde" {
        assert!(engine.key(i32::from(*b)));
    }
    assert!(!engine.key(i32::from(b'f')));

    // Zero spatial.rs QWERTY fuzzy substitution (`wirn` must NOT fuzzy-match `wirm` -> `國`)
    let _ = engine.lookup("wirn");
    for i in 0..engine.candidate_count() {
        assert_ne!(engine.candidate(i), "國");
    }
}

#[test]
fn sucheng_1_key_and_2_key_traditional_fixed() {
    let table = load_shipped_binary();
    let mut engine = CangjieEngine::new(
        table,
        ShapeMode::Sucheng(SuchengRankMode::TraditionalFixed),
    );

    // 1 key: single-radical exact chars first + top chars starting with 'a'
    assert!(engine.lookup("a") > 10);
    assert_eq!(engine.candidate(0), "日");
    assert!(engine.candidate_detail(0).unwrap().is_exact);
    assert_eq!(engine.candidate(1), "曰");
    assert!(engine.candidate_detail(1).unwrap().is_exact);

    // 2 keys: precomputed Sucheng bucket (`first == k1 && last == k2` for len >= 2)
    assert!(engine.lookup("ab") > 2);
    assert_eq!(engine.candidate(0), "明");

    assert!(engine.lookup("ir") > 1);
    assert_eq!(engine.candidate(0), "台");

    // Max 2 keys and no 'z' wildcard in Sucheng
    engine.reset();
    assert!(engine.key(i32::from(b'a')));
    assert!(!engine.key(i32::from(b'z')));
    assert!(engine.key(i32::from(b'b')));
    assert!(!engine.key(i32::from(b'c')));
}

#[test]
fn sucheng_smart_context_boosts_top_1_to_2_keeping_deterministic_fallback() {
    let cj_tsv = concat!(
        "MEOWPUUT-CANGJIE-1\n",
        "ab\t明\t明\t6981\n",
        "anb\t閒\t闲\t5236\n",
        "aqmb\t晴\t晴\t4775\n",
        "ayrb\t暠\t暠\t2564\n",
        "aijb\t晡\t晡\t2061\n",
    );
    let table = Arc::new(CangjieTable::from_tsv(cj_tsv).unwrap());

    let lex_tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "ming\tming2\t明\t明\t6981\n",
        "qing\tqing2\t晴\t晴\t4775\n",
        "tian\ttian1\t天\t天\t8000\n",
        "# context\n",
        "天晴\t900\n",
    );
    let mut lex = Lexicon::load(lex_tsv).unwrap();
    let assoc_bytes = pack_image(&[("天", &[("晴", 8500)])], &[]).unwrap();
    lex.set_assoc(Assoc::load(&assoc_bytes).unwrap());
    let lex = Arc::new(lex);

    // TraditionalFixed baseline order
    let mut fixed = CangjieEngine::new(
        Arc::clone(&table),
        ShapeMode::Sucheng(SuchengRankMode::TraditionalFixed),
    );
    fixed.set_lexicon(Some(Arc::clone(&lex)));
    fixed.set_segment_context("天");
    assert_eq!(fixed.lookup("ab"), 5);
    let fixed_order: Vec<&str> = (0..5).map(|i| fixed.candidate(i)).collect();
    assert_eq!(fixed_order, ["明", "閒", "晴", "暠", "晡"]);

    // SmartContext without context keeps exact TraditionalFixed order
    let mut smart = CangjieEngine::new(
        table,
        ShapeMode::Sucheng(SuchengRankMode::SmartContext),
    );
    smart.set_lexicon(Some(lex));
    assert_eq!(smart.lookup("ab"), 5);
    let no_ctx_order: Vec<&str> = (0..5).map(|i| smart.candidate(i)).collect();
    assert_eq!(no_ctx_order, fixed_order);

    // SmartContext with "天" boosts "晴" to #1 while preserving fallback order for the rest
    smart.set_segment_context("天");
    assert_eq!(smart.lookup("ab"), 5);
    let boosted_order: Vec<&str> = (0..5).map(|i| smart.candidate(i)).collect();
    assert_eq!(boosted_order, ["晴", "明", "閒", "暠", "晡"]);
    assert!(smart.candidate_detail(0).unwrap().context_boosted);
    assert!(!smart.candidate_detail(1).unwrap().context_boosted);

    // SmartContext boosting top 2 candidates ("暠" and "晴") preserves fallback order for remaining 3
    let lex2_tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "gao\tgao3\t暠\t暠\t2564\n",
        "ming\tming2\t明\t明\t6981\n",
        "qing\tqing2\t晴\t晴\t4775\n",
        "tian\ttian1\t天\t天\t8000\n",
        "# context\n",
        "天晴\t500\n",
        "天暠\t1200\n",
    );
    let lex2 = Arc::new(Lexicon::load(lex2_tsv).unwrap());
    smart.set_lexicon(Some(lex2));
    smart.set_segment_context("天");
    assert_eq!(smart.lookup("ab"), 5);
    let top2_order: Vec<&str> = (0..5).map(|i| smart.candidate(i)).collect();
    assert_eq!(top2_order, ["暠", "晴", "明", "閒", "晡"]);
    assert!(smart.candidate_detail(0).unwrap().context_boosted);
    assert!(smart.candidate_detail(1).unwrap().context_boosted);
    assert!(!smart.candidate_detail(2).unwrap().context_boosted);

    // Also test WordIds / Pairs-capable Lexicon wiring compiles & runs cleanly
    let _ = WordIds::default();
}

#[test]
fn interactive_session_keys_and_zero_alloc_hot_loop() {
    let table = load_shipped_binary();
    let mut engine = CangjieEngine::new(table, ShapeMode::Cangjie);

    // Warm up
    assert_eq!(engine.lookup("ab"), engine.candidate_count());
    assert_eq!(engine.lookup("azc"), engine.candidate_count());
    let warm_sig = engine.capacity_signature();

    // Interactive typing: 'w','i','r','m', Space commit
    engine.reset();
    for b in b"wirm" {
        assert!(engine.key(i32::from(*b)));
    }
    assert_eq!(engine.preedit(), "田戈口一");
    assert_eq!(engine.candidate(0), "國");
    assert!(engine.key(i32::from(b' ')));
    assert_eq!(engine.committed(), "國");
    assert_eq!(engine.segment_context(), "國");
    assert_eq!(engine.input(), "");

    // Backspace, Escape, PageDown/PageUp
    assert!(engine.key(i32::from(b'a')));
    assert!(engine.key(i32::from(b'b')));
    assert!(engine.key(0xff08)); // Backspace
    assert_eq!(engine.input(), "a");
    assert!(engine.key(0xff56)); // PageDown
    assert_eq!(engine.page(), 1);
    assert!(engine.key(0xff55)); // PageUp
    assert_eq!(engine.page(), 0);
    assert!(engine.key(0xff1b)); // Escape
    assert_eq!(engine.input(), "");

    // Zero heap allocations during lookups after warm-up
    for q in ["a", "ab", "azc", "az", "wirm", "onf", "hqi"] {
        let _ = engine.lookup(q);
    }
    assert_eq!(engine.capacity_signature(), warm_sig);
}

fn encode_pair(follower: u32, score: i32) -> u32 {
    (follower << 12) | ((score as u32) & 0xFFF)
}

fn build_pairs(lex: &Lexicon, edges: &[(u32, u32, i32)]) -> Pairs {
    let ids = &lex.index().word_ids;
    let n = ids.count as usize;
    let mut adj: Vec<Vec<(u32, i32)>> = vec![Vec::new(); n];
    for &(l, r, sc) in edges {
        adj[l as usize].push((r, sc));
    }
    for row in &mut adj {
        row.sort_by_key(|&(r, _)| r);
    }
    let mut offsets = Vec::with_capacity(n + 1);
    let mut flat_pairs = Vec::new();
    for row in &adj {
        offsets.push(flat_pairs.len() as u32);
        for &(r, sc) in row {
            flat_pairs.push(encode_pair(r, sc));
        }
    }
    offsets.push(flat_pairs.len() as u32);

    let mut bytes = b"MIMO-PAIR-1\0".to_vec();
    for v in [n as u32, flat_pairs.len() as u32, 0u32] {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    bytes.extend_from_slice(&ids.fingerprint.to_le_bytes());
    bytes.resize(64, 0);
    for o in offsets {
        bytes.extend_from_slice(&o.to_le_bytes());
    }
    for _ in 0..n {
        bytes.extend_from_slice(&0i16.to_le_bytes());
    }
    while bytes.len() % 4 != 0 {
        bytes.push(0);
    }
    for p in flat_pairs {
        bytes.extend_from_slice(&p.to_le_bytes());
    }
    Pairs::load(&bytes, ids).expect("valid MIMO-PAIR-1")
}

fn build_base_lexicon(py_tsv: &str) -> Lexicon {
    let py = Lexicon::load(py_tsv).expect("valid py tsv");
    let zy = Lexicon::load("MEOWPUUT-ZHUYIN-1\n5\t5 \t的\t的\t5000\n").expect("valid zy tsv");
    let base = Lexicon::pack_base(&py.to_binary(), &zy.to_binary());
    Lexicon::load_from_base(&base, true).expect("valid v2 base")
}

fn word_id_for(lex: &Lexicon, bare: &str, text: &str) -> u32 {
    let (lo, hi) = lex.range(bare);
    for idx in lo..hi {
        if lex.words.text(&lex.storage, idx, false) == text
            || lex.words.text(&lex.storage, idx, true) == text
        {
            return lex.index().word_ids.ids.get(idx);
        }
    }
    panic!("word {text} ({bare}) not found in lexicon");
}

#[test]
fn dual_script_purity_and_simplified_ranking() {
    let table = load_shipped_binary();

    // Traditional Sucheng purity (`hans = false`):
    // - `wi` page 1 (`0..7`) & top 10 excludes Simplified-only `国` (and `團` is rank 0)
    // - `yk` page 1 excludes `这`; `fd` top 10 excludes `学`; `os` page 1 excludes `们`
    let mut tc_sc = CangjieEngine::new(
        Arc::clone(&table),
        ShapeMode::Sucheng(SuchengRankMode::TraditionalFixed),
    );
    assert!(tc_sc.lookup("wi") > 15);
    let wi_top10: Vec<&str> = (0..10).map(|i| tc_sc.candidate(i)).collect();
    assert_eq!(wi_top10[0], "團");
    assert!(
        !wi_top10.contains(&"国"),
        "Simplified `国` polluted Traditional `wi` top 10: {wi_top10:?}"
    );
    assert!(tc_sc.lookup("yk") > 10);
    let yk_top10: Vec<&str> = (0..10).map(|i| tc_sc.candidate(i)).collect();
    assert!(!yk_top10.contains(&"这"));
    assert!(tc_sc.lookup("fd") > 10);
    let fd_top10: Vec<&str> = (0..10).map(|i| tc_sc.candidate(i)).collect();
    assert!(!fd_top10.contains(&"学"));
    assert!(tc_sc.lookup("os") > 8);
    let os_page1: Vec<&str> = (0..7).map(|i| tc_sc.candidate(i)).collect();
    assert!(!os_page1.contains(&"们"));

    // Traditional Cangjie `yy` puts `這` before `这`, while exact `yyk` still finds `这`.
    let mut tc_cj = CangjieEngine::new(Arc::clone(&table), ShapeMode::Cangjie);
    assert!(tc_cj.lookup("yy") > 5);
    let yy_pos_trad = (0..tc_cj.candidate_count())
        .position(|i| tc_cj.candidate(i) == "這")
        .expect("這 in Cangjie yy");
    let yy_pos_simp = (0..tc_cj.candidate_count()).position(|i| tc_cj.candidate(i) == "这");
    assert!(
        yy_pos_simp.is_none_or(|p| yy_pos_trad < p),
        "這 (pos {yy_pos_trad}) should precede 这 (pos {yy_pos_simp:?})"
    );
    assert!(tc_cj.lookup("yyk") >= 1);
    assert_eq!(tc_cj.candidate(0), "这");

    // Simplified Cangjie accuracy (`hans = true`):
    tc_cj.set_simplified(true);
    for (code, expected) in [
        ("wirm", "国"),
        ("wmgi", "国"),
        ("yymr", "这"),
        ("yyk", "这"),
        ("ols", "们"),
    ] {
        assert!(tc_cj.lookup(code) >= 1, "no candidates for {code}");
        assert_eq!(
            tc_cj.candidate(0),
            expected,
            "Simplified Cangjie `{code}` expected `{expected}` rank 0"
        );
    }

    // Simplified Sucheng re-ranking (`hans = true`): `wi` -> `国`, `os` -> `们`
    let mut sc_hans = CangjieEngine::new(
        table,
        ShapeMode::Sucheng(SuchengRankMode::TraditionalFixed),
    );
    sc_hans.set_simplified(true);
    assert!(sc_hans.lookup("wi") >= 1);
    let sc_wi_top6: Vec<&str> = (0..6.min(sc_hans.candidate_count()))
        .map(|i| sc_hans.candidate(i))
        .collect();
    assert!(
        sc_wi_top6.contains(&"国"),
        "Simplified Sucheng `wi` should rank `国` in top 6: {sc_wi_top6:?}"
    );

    assert!(sc_hans.lookup("os") >= 1);
    assert_eq!(
        sc_hans.candidate(0),
        "们",
        "Simplified Sucheng `os` should rank `们` at rank 0"
    );
}

#[test]
fn reverse_cangjie_code_and_radical_hint_zero_alloc() {
    let bin_path = data_dir().join("mimo_cangjie.bin");
    let leaked: &'static [u8] = Box::leak(
        std::fs::read(&bin_path)
            .expect("read mimo_cangjie.bin")
            .into_boxed_slice(),
    );
    let table = CangjieTable::from_binary_in_place(leaked, None).expect("valid in-place binary");
    assert_eq!(table.heap_bytes(), 0);

    let mut hint = String::with_capacity(64);
    assert!(table.format_char_code_hint('國', &mut hint));
    assert_eq!(hint, "田戈口一 (wirm)");
    assert!(table.is_in_place());

    let mut codes = [([0u8; 5], 0u8); 4];
    let n = table.codes_for_char('國', &mut codes);
    assert_eq!(n, 1);
    assert_eq!(&codes[0].0[..usize::from(codes[0].1)], b"wirm");

    // Simplified `国` maps to its native `wmgi` first, and also Traditional origin `wirm`.
    let n_simp = table.codes_for_char('国', &mut codes);
    assert_eq!(n_simp, 2);
    assert_eq!(&codes[0].0[..usize::from(codes[0].1)], b"wmgi");
    assert_eq!(&codes[1].0[..usize::from(codes[1].1)], b"wirm");

    assert!(!table.format_char_code_hint('!', &mut hint));
    assert_eq!(hint, "");

    let cap = hint.capacity();
    for ch in ['國', '国', '這', '这', '明', '日', '!'] {
        let _ = table.format_char_code_hint(ch, &mut hint);
    }
    assert_eq!(hint.capacity(), cap);
}

#[test]
fn smart_context_multichar_pairs_no_suggest_and_flag_block() {
    let cj_tsv = concat!(
        "MEOWPUUT-CANGJIE-1\n",
        "a\t\u{1F1E6}\t\u{1F1E6}\t9999\n",
        "a\t日\t日\t7891\n",
        "ab\t明\t明\t6981\n",
        "anb\t閒\t闲\t5236\n",
        "aqmb\t晴\t晴\t4775\n",
    );
    let table = Arc::new(CangjieTable::from_tsv(cj_tsv).unwrap());

    // 1. Multi-char Assoc specificity beats single generic particle even with lower raw score.
    let lex_tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "qi\tqi4\t氣\t气\t6000\n",
        "qing\tqing2\t晴\t晴\t4775\n",
        "tian\ttian1\t天\t天\t8000\n",
        "xian\txian2\t閒\t闲\t5236\n",
    );
    let mut lex = Lexicon::load(lex_tsv).unwrap();
    let assoc_bytes = pack_image(
        &[("氣", &[("閒", 9500)]), ("天氣", &[("晴", 6500)])],
        &[],
    )
    .unwrap();
    lex.set_assoc(Assoc::load(&assoc_bytes).unwrap());

    let mut smart = CangjieEngine::new(
        Arc::clone(&table),
        ShapeMode::Sucheng(SuchengRankMode::SmartContext),
    );
    smart.set_lexicon(Some(Arc::new(lex)));
    smart.set_segment_context("天氣");
    assert_eq!(smart.lookup("ab"), 3);
    assert_eq!(smart.candidate(0), "晴");
    assert!(smart.candidate_detail(0).unwrap().context_boosted);

    // 2. Pairs table scaling (`180.0 / crate::pairs::STEP`) promotes `晴` after `天`.
    let mut base_lex = build_base_lexicon(lex_tsv);
    let id_tian = word_id_for(&base_lex, "tian", "天");
    let id_qing = word_id_for(&base_lex, "qing", "晴");
    let pairs = build_pairs(&base_lex, &[(id_tian, id_qing, 128)]);
    base_lex.set_pairs(pairs);
    smart.set_lexicon(Some(Arc::new(base_lex)));
    smart.set_segment_context("天");
    assert_eq!(smart.lookup("ab"), 3);
    assert_eq!(smart.candidate(0), "晴");
    assert!(smart.candidate_detail(0).unwrap().context_boosted);

    // 3. `completes_no_suggest` prevents SmartContext from boosting `晴` after `天` when `天晴` is marked `n`,
    //    and `is_no_suggest_text` blocks non-exact candidates while keeping exact match, plus flag block.
    let blocked_tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "ming\tming2\t明\t明\t6981\n",
        "qing\tqing2\t晴\t晴\t4775\tn\n",
        "tian\ttian1\t天\t天\t8000\n",
        "tianqing\ttian1qing2\t天晴\t天晴\t5000\tn\n",
        "# context\n",
        "天晴\t1200\n",
    );
    let mut blocked_lex = Lexicon::load(blocked_tsv).unwrap();
    let blocked_assoc = pack_image(&[("天", &[("晴", 9500), ("明", 1000)])], &[]).unwrap();
    blocked_lex.set_assoc(Assoc::load(&blocked_assoc).unwrap());
    let blocked_lex = Arc::new(blocked_lex);

    // Flag char `\u{1F1E6}` is always dropped even on exact match; `晴` (partial in `ab`) is skipped.
    let mut cj = CangjieEngine::new(Arc::clone(&table), ShapeMode::Cangjie);
    cj.set_lexicon(Some(Arc::clone(&blocked_lex)));
    assert_eq!(cj.lookup("a"), 3);
    for i in 0..cj.candidate_count() {
        assert_ne!(cj.candidate(i), "\u{1F1E6}");
        assert_ne!(cj.candidate(i), "晴");
    }
    assert_eq!(cj.lookup("aqmb"), 1);
    assert_eq!(cj.candidate(0), "晴");

    // In SmartContext, `晴` is not boosted (and skipped on non-exact `ab`).
    smart.set_lexicon(Some(blocked_lex));
    smart.set_segment_context("天");
    assert_eq!(smart.lookup("ab"), 2);
    assert_eq!(smart.candidate(0), "明");

    // Independent `completes_no_suggest` check where `晴` itself is NOT marked `n`, only `天晴` is `n`:
    // `晴` remains in `ab` candidates, but SmartContext skips boosting it after `天`.
    let pair_blocked_tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "ming\tming2\t明\t明\t6981\n",
        "qing\tqing2\t晴\t晴\t4775\n",
        "tian\ttian1\t天\t天\t8000\n",
        "tianqing\ttian1qing2\t天晴\t天晴\t5000\tn\n",
        "# context\n",
        "天晴\t1200\n",
    );
    let mut pair_blocked_lex = Lexicon::load(pair_blocked_tsv).unwrap();
    let pair_blocked_assoc = pack_image(&[("天", &[("晴", 9500)])], &[]).unwrap();
    pair_blocked_lex.set_assoc(Assoc::load(&pair_blocked_assoc).unwrap());
    smart.set_lexicon(Some(Arc::new(pair_blocked_lex)));
    smart.set_segment_context("天");
    assert_eq!(smart.lookup("ab"), 3);
    assert_eq!(smart.candidate(0), "明");
    assert!(!smart.candidate_detail(0).unwrap().context_boosted);
    assert!(!smart.candidate_detail(2).unwrap().context_boosted);
}

#[test]
fn dual_weight_tsv_and_legacy_v1_binary_compat() {
    let tsv = concat!(
        "MEOWPUUT-CANGJIE-1\n",
        "a\t日\t日\t7891\n",
        "yyk\t这\t这\t1\t8733\n",
        "yymr\t這\t这\t8150\t8733\n",
    );
    let table = CangjieTable::from_tsv(tsv).expect("4-col and 5-col TSV");
    assert_eq!(table.entry_weight(0), 7891);
    assert_eq!(table.entry_weight_for(0, true), 7891);
    assert_eq!(table.entry_weight(1), 1);
    assert_eq!(table.entry_weight_for(1, true), 8733);
    assert_eq!(table.entry_weight(2), 8150);
    assert_eq!(table.entry_weight_for(2, true), 8733);

    let bin = table.to_binary();
    let rt = CangjieTable::from_binary(&bin).expect("roundtrip dual-weight binary");
    assert_eq!(rt.entry_weight_for(1, false), 1);
    assert_eq!(rt.entry_weight_for(1, true), 8733);

    // Legacy v1 binary (`off_hans_weight == 0`, no trailing hans_weight section) remains valid.
    let off_hans_weight = u32::from_le_bytes(bin[60..64].try_into().unwrap()) as usize;
    let mut legacy = bin[..off_hans_weight].to_vec();
    legacy[56..60].copy_from_slice(&(off_hans_weight as u32).to_le_bytes());
    legacy[60..64].copy_from_slice(&0u32.to_le_bytes());
    let legacy_table = CangjieTable::from_binary(&legacy).expect("legacy v1 binary");
    assert_eq!(legacy_table.entry_weight_for(1, true), 1);

    // Corrupt `off_hans_weight` (overlapping `sucheng_indices` or past EOF) is rejected.
    let mut bad_overlap = bin.clone();
    bad_overlap[60..64].copy_from_slice(&(off_hans_weight as u32 - 4).to_le_bytes());
    assert!(CangjieTable::from_binary(&bad_overlap).is_none());

    let mut bad_oob = bin;
    bad_oob[60..64].copy_from_slice(&(off_hans_weight as u32 + 64).to_le_bytes());
    assert!(CangjieTable::from_binary(&bad_oob).is_none());
}

#[test]
fn zero_alloc_hot_loop_across_all_modes_and_large_buckets() {
    let table = load_shipped_binary();
    for (mode, hans) in [
        (ShapeMode::Cangjie, false),
        (ShapeMode::Cangjie, true),
        (ShapeMode::Sucheng(SuchengRankMode::TraditionalFixed), false),
        (ShapeMode::Sucheng(SuchengRankMode::TraditionalFixed), true),
        (ShapeMode::Sucheng(SuchengRankMode::SmartContext), false),
        (ShapeMode::Sucheng(SuchengRankMode::SmartContext), true),
    ] {
        let mut engine = CangjieEngine::new(Arc::clone(&table), mode);
        engine.set_simplified(hans);
        for q in ["a", "d", "o", "ab", "wi", "yy", "ol"] {
            let _ = engine.lookup(q);
        }
        let warm_sig = engine.capacity_signature();
        for q in ["a", "d", "o", "ab", "wi", "yy", "ol"] {
            let _ = engine.lookup(q);
        }
        assert_eq!(
            engine.capacity_signature(),
            warm_sig,
            "allocation occurred for mode={mode:?}, hans={hans}"
        );
    }
}
