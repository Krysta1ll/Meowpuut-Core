#![forbid(unsafe_code)]

use std::sync::Arc;

use meowpuut_core::english::pack as pack_english;
use meowpuut_core::english::English;
use meowpuut_core::keyplane::{KeyCentre, KeyPlane};
use meowpuut_core::nlm::Nlm;
use meowpuut_core::pairs::{Pairs, END, START};
use meowpuut_core::shuangpin::{
    Final, ShuangpinEngine, ShuangpinKeymap, ShuangpinPreset, ShuangpinSpecError, ShuangpinState,
    ZeroInitialRule, MANDARIN_SYLLABLES,
};
use meowpuut_core::soa::CandidatePoolSoA;
use meowpuut_core::trigrams::pack_image;
use meowpuut_core::trigrams::Trigrams;
use meowpuut_core::{CandidateKind, CandidateScoreKind, Lexicon, Session};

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
fn presets_reachability_names_and_hints() {
    let presets = [
        (ShuangpinPreset::MeowpuutPaw, "喵撲雙拼", ZeroInitialRule::RepeatOrFinalKey),
        (ShuangpinPreset::NationalStandard, "國標通用雙拼", ZeroInitialRule::RepeatOrFinalKey),
        (ShuangpinPreset::ClassicO, "經典 O 引導雙拼", ZeroInitialRule::FixedLeadKey(b'o')),
    ];

    for (preset, expected_name, expected_zero) in presets {
        assert_eq!(preset.name(), expected_name);
        let km = ShuangpinKeymap::from_preset(preset);
        assert_eq!(km.zero_initial_rule(), expected_zero);
        km.validate_reachability().expect("every Mandarin syllable reachable");

        let compact = km.to_compact_code();
        let reparsed = ShuangpinKeymap::parse_spec(&compact).expect("roundtrip MPSP1");
        assert_eq!(reparsed, km);

        assert!(km.key_hint(b'v').contains("zh"));
        assert!(km.key_hint(b'i').contains("ch"));
        assert!(km.key_hint(b'u').contains("sh"));
        assert!(!km.key_hint(b'a').is_empty());
        assert_eq!(km.key_hint(b'1'), "");
    }

    let paw = ShuangpinKeymap::from_preset(ShuangpinPreset::MeowpuutPaw);
    assert_eq!(paw.key_hint(b';'), "");
    let nat = ShuangpinKeymap::from_preset(ShuangpinPreset::NationalStandard);
    assert_eq!(nat.key_hint(b';'), "");
    assert_ne!(paw, nat);

    let classic = ShuangpinKeymap::from_preset(ShuangpinPreset::ClassicO);
    assert_eq!(classic.key_hint(b';'), "ing");
    assert!(classic.expand_pair(b'j', b';').contains(&"jing"));
}

#[test]
fn parse_spec_kv_custom_and_validation_errors() {
    // Full key=value roundtrip
    let full_kv = concat!(
        "zero=o;zh=v;ch=i;sh=u;",
        "a=a;o=o;e=e;ai=l;ei=z;ao=k;ou=b;an=j;en=f;ang=h;eng=g;er=r;",
        "i=i;ia=w;ie=x;iao=c;iu=q;ian=m;in=n;iang=d;ing=;;iong=s;",
        "u=u;ua=w;uo=o;uai=y;ui=v;uan=r;un=p;uang=d;ong=s;",
        "v=v;ve=t;van=r;vn=y"
    );
    let parsed_classic = ShuangpinKeymap::parse_spec(full_kv).expect("valid full key=value");
    assert_eq!(parsed_classic, ShuangpinKeymap::from_preset(ShuangpinPreset::ClassicO));

    // Preset overlay with multi-final collision on 'd' (ai + iang + uang)
    let custom = ShuangpinKeymap::parse_spec("preset=national;zh=v;ch=i;sh=u;ai=d")
        .expect("valid preset override");
    assert_eq!(custom.final_key(Final::Ai), b'd');
    assert!(custom.key_hint(b'd').contains("ai"));
    assert!(custom.key_hint(b'd').contains("iang"));
    assert!(custom.key_hint(b'd').contains("uang"));
    // Both 'ai' (via literal 'ai') and 'bai' (via 'bd') work cleanly.
    assert!(custom.expand_pair(b'a', b'i').contains(&"ai"));
    assert!(custom.expand_pair(b'b', b'd').contains(&"bai"));

    // Error cases
    assert!(matches!(
        ShuangpinKeymap::parse_spec(""),
        Err(ShuangpinSpecError::InvalidFormat(_))
    ));
    assert!(matches!(
        ShuangpinKeymap::parse_spec("MPSP1:R:viu:short"),
        Err(ShuangpinSpecError::InvalidFormat(_))
    ));
    assert!(matches!(
        ShuangpinKeymap::parse_spec("MPSP1:R:vvu:aoelzkbjfhgriwxcqmndysuwoyvrpdsvtrp"),
        Err(ShuangpinSpecError::DuplicateInitialKey(b'v'))
    ));
    assert!(matches!(
        ShuangpinKeymap::parse_spec("MPSP1:9:viu:aoelzkbjfhgriwxcqmndysuwoyvrpdsvtrp"),
        Err(ShuangpinSpecError::InvalidZeroRule)
    ));
    assert!(matches!(
        ShuangpinKeymap::parse_spec("zh=v;ch=i;sh=u;ai=d"),
        Err(ShuangpinSpecError::MissingEntry(_))
    ));
    assert!(matches!(
        ShuangpinKeymap::parse_spec("preset=national;bogus=x"),
        Err(ShuangpinSpecError::UnknownEntry(_))
    ));
}

#[test]
fn jqx_v_normalization_nl_v_preservation_and_zero_initial_yw_spellings() {
    // Build a lexicon containing ALL tricky syllables:
    // j/q/x + v -> ju, jue, juan, jun, qu, que, quan, qun, xu, xue, xuan, xun
    // n/l + v -> nv, lv, nve, lve
    // all y/w spellings -> ya, ye, yao, you, yan, yin, yang, ying, yong, yi,
    //                      wa, wo, wai, wei, wan, wen, wang, weng, wu,
    //                      yu, yue, yuan, yun
    // and bare zero-initials -> a, o, e, ai, ei, ao, ou, an, en, ang, eng, er
    let mut rows = vec![
        ("a", "a1", "啊"),
        ("ai", "ai4", "愛"),
        ("an", "an1", "安"),
        ("ang", "ang2", "昂"),
        ("ao", "ao4", "奧"),
        ("e", "e4", "餓"),
        ("ei", "ei1", "誒"),
        ("en", "en1", "恩"),
        ("eng", "eng1", "鞥"),
        ("er", "er4", "二"),
        ("ju", "ju1", "居"),
        ("juan", "juan3", "捲"),
        ("jue", "jue2", "絕"),
        ("jun", "jun1", "軍"),
        ("lu", "lu4", "路"),
        ("lv", "lv4", "綠"),
        ("lve", "lve4", "略"),
        ("nu", "nu4", "怒"),
        ("nv", "nv3", "女"),
        ("nve", "nve4", "虐"),
        ("o", "o2", "哦"),
        ("ou", "ou1", "歐"),
        ("qu", "qu4", "去"),
        ("quan", "quan2", "全"),
        ("que", "que4", "卻"),
        ("qun", "qun2", "群"),
        ("wa", "wa1", "蛙"),
        ("wai", "wai4", "外"),
        ("wan", "wan4", "萬"),
        ("wang", "wang4", "望"),
        ("wei", "wei4", "為"),
        ("wen", "wen4", "問"),
        ("weng", "weng1", "翁"),
        ("wo", "wo3", "我"),
        ("wu", "wu3", "五"),
        ("xu", "xu1", "需"),
        ("xuan", "xuan3", "選"),
        ("xue", "xue2", "學"),
        ("xun", "xun2", "尋"),
        ("ya", "ya2", "牙"),
        ("yan", "yan3", "眼"),
        ("yang", "yang2", "陽"),
        ("yao", "yao4", "要"),
        ("ye", "ye3", "也"),
        ("yi", "yi1", "一"),
        ("yin", "yin1", "因"),
        ("ying", "ying1", "應"),
        ("yong", "yong4", "用"),
        ("you", "you3", "有"),
        ("yu", "yu2", "魚"),
        ("yuan", "yuan2", "元"),
        ("yue", "yue4", "月"),
        ("yun", "yun2", "雲"),
    ];
    rows.sort_by_key(|r| r.0);

    let mut tsv = String::from("MEOWPUUT-PINYIN-1\n");
    for (bare, read, han) in &rows {
        tsv.push_str(&format!("{bare}\t{read}\t{han}\t{han}\t6000\n"));
    }
    let lex = Arc::new(Lexicon::load(&tsv).expect("valid lexicon"));

    // Test NationalStandard (RepeatOrFinalKey)
    let mut nat = ShuangpinState::from_preset(Arc::clone(&lex), ShuangpinPreset::NationalStandard);
    let nat_cases = [
        // j/q/x + v and + u
        ("jv", "居"),
        ("ju", "居"),
        ("jt", "絕"),
        ("jr", "捲"),
        ("jp", "軍"),
        ("qv", "去"),
        ("qt", "卻"),
        ("qr", "全"),
        ("qp", "群"),
        ("xv", "需"),
        ("xt", "學"),
        ("xr", "選"),
        ("xp", "尋"),
        // n/l + v preserved vs n/l + u
        ("nv", "女"),
        ("nu", "怒"),
        ("nt", "虐"),
        ("lv", "綠"),
        ("lu", "路"),
        ("lt", "略"),
        // y/w spellings
        ("ya", "牙"),
        ("ye", "也"),
        ("yk", "要"),
        ("yb", "有"),
        ("yj", "眼"),
        ("yn", "因"),
        ("yh", "陽"),
        ("yy", "應"),
        ("ys", "用"),
        ("yi", "一"),
        ("wa", "蛙"),
        ("wo", "我"),
        ("wl", "外"),
        ("wz", "為"),
        ("wj", "萬"),
        ("wf", "問"),
        ("wh", "望"),
        ("wg", "翁"),
        ("wu", "五"),
        ("yu", "魚"),
        ("yt", "月"),
        ("yr", "元"),
        ("yp", "雲"),
        // bare zero-initials (RepeatOrFinalKey)
        ("aa", "啊"),
        ("oo", "哦"),
        ("ee", "餓"),
        ("ai", "愛"),
        ("ei", "誒"),
        ("ao", "奧"),
        ("ou", "歐"),
        ("an", "安"),
        ("en", "恩"),
        ("ah", "昂"),
        ("eg", "鞥"),
        ("er", "二"),
    ];
    for (keys, expected) in nat_cases {
        nat.clear();
        assert!(nat.push_str(keys), "failed keys {keys}");
        assert_eq!(nat.candidate(0), expected, "NationalStandard keys '{keys}'");
    }

    // Test ClassicO (FixedLeadKey('o') and ';' for ing, 'y' for vn)
    let mut cls = ShuangpinState::from_preset(Arc::clone(&lex), ShuangpinPreset::ClassicO);
    let cls_cases = [
        ("oa", "啊"),
        ("oo", "哦"),
        ("oe", "餓"),
        ("ol", "愛"),
        ("oz", "誒"),
        ("ok", "奧"),
        ("ob", "歐"),
        ("oj", "安"),
        ("of", "恩"),
        ("oh", "昂"),
        ("og", "鞥"),
        ("or", "二"),
        ("y;", "應"),
        ("yy", "雲"),
        ("jy", "軍"),
        ("qy", "群"),
        ("xy", "尋"),
    ];
    for (keys, expected) in cls_cases {
        cls.clear();
        assert!(cls.push_str(keys), "ClassicO failed keys {keys}");
        assert_eq!(cls.candidate(0), expected, "ClassicO keys '{keys}'");
    }

    // Verify all MANDARIN_SYLLABLES have clean lowercase ASCII Pinyin spellings
    for entry in MANDARIN_SYLLABLES {
        assert!(!entry.pinyin.is_empty());
        assert!(entry.pinyin.bytes().all(|b| b.is_ascii_lowercase()));
    }
}

#[test]
fn multi_final_disambiguation_never_collapses_prematurely() {
    // Map `an` and `ang` onto the SAME key `'j'` so `vj` -> ["zhan", "zhang"]
    // and `dj` -> ["dan", "dang"], forcing multi-syllable DAG disambiguation!
    let custom = ShuangpinKeymap::parse_spec("preset=national;an=j;ang=j").unwrap();
    let expanded_vj = custom.expand_pair(b'v', b'j');
    assert!(expanded_vj.contains(&"zhan"));
    assert!(expanded_vj.contains(&"zhang"));
    let expanded_dj = custom.expand_pair(b'd', b'j');
    assert!(expanded_dj.contains(&"dan"));
    assert!(expanded_dj.contains(&"dang"));

    // 1. Multi-syllable dictionary word disambiguation: "zhangdan" (賬單) vs "zhandan" (炸彈)
    let tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "dan\tdan1\t單\t单\t4600\n",
        "dang\tdang1\t當\t当\t4500\n",
        "zhan\tzhan4\t站\t站\t5200\n",
        "zhandan\tzhan4dan4\t戰丹\t战丹\t4100\n",
        "zhang\tzhang1\t張\t张\t4900\n",
        "zhangdan\tzhang4dan1\t賬單\t账单\t6800\n",
    );
    let mut lex = Lexicon::load(tsv).unwrap();

    let mut state = ShuangpinState::new(Arc::new(lex.clone()), custom.clone());
    assert!(state.push_str("vjdj"));
    assert_eq!(state.candidate(0), "賬單");
    state.set_hans(true);
    assert_eq!(state.candidate(0), "账单");

    // 2. Pairs + Trigrams disambiguation across separate single-syllable words ("站" + "當" vs "張" + "單")
    // Build a lexicon without the multi-syllable words so the DAG must compose paths from 1-char edges.
    let path_tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "dan\tdan1\t單\t单\t4600\n",
        "dang\tdang1\t當\t当\t4500\n",
        "wo\two3\t我\t我\t6000\n",
        "zhan\tzhan4\t站\t站\t5200\n",
        "zhang\tzhang1\t張\t张\t4900\n",
    );
    let mut path_lex = build_base_lexicon(path_tsv);
    let id_wo = word_id_for(&path_lex, "wo", "我");
    let id_zhang = word_id_for(&path_lex, "zhang", "張");
    let id_dan = word_id_for(&path_lex, "dan", "單");
    let id_zhan = word_id_for(&path_lex, "zhan", "站");
    let id_dang = word_id_for(&path_lex, "dang", "當");

    // Pairs boost (START -> zhang) and (zhang -> dan) so "張單" beats higher-unigram "站當"
    let pairs = build_pairs(
        &path_lex,
        &[
            (START, id_zhang, 400),
            (id_zhang, id_dan, 500),
            (id_dan, END, 200),
            (START, id_zhan, -100),
            (id_zhan, id_dang, -200),
        ],
    );
    path_lex.set_pairs(pairs);
    let mut pair_state = ShuangpinState::new(Arc::new(path_lex.clone()), custom.clone());
    assert!(pair_state.push_str("vjdj"));
    assert_eq!(pair_state.candidate(0), "張單");
    assert_eq!(pair_state.candidate_info(0).unwrap().kind, CandidateKind::Path as u32);

    // Now test Trigrams: "我" (wo) + "張" (zhang) + "單" (dan) vs "我" + "站" + "當"
    let tri_bytes = pack_image(
        &path_lex.index().word_ids,
        &[id_zhan, id_zhang],
        &[(id_wo, 0, id_dang, 1500), (id_wo, 1, id_dan, -1500)],
        &[],
        512,
        256,
    )
    .expect("valid MIMO-TRI-1");
    let trigrams = Trigrams::load(&tri_bytes, &path_lex.index().word_ids).unwrap();
    path_lex.set_trigrams(trigrams);
    let mut tri_state = ShuangpinState::new(Arc::new(path_lex), custom.clone());
    assert!(tri_state.push_str("wovjdj"));
    assert_eq!(tri_state.candidate(0), "我站當");

    // 3. NLM reranker attached (verifies Nlm::rerank_candidates executes cleanly on 3+ char paths)
    let nlm_bytes = Nlm::pack_test_image(&['我', '張', '單', '站', '當'], 8, 2, 0.5);
    let nlm = Nlm::load(&nlm_bytes).unwrap();
    lex.set_nlm(nlm);
    let mut nlm_state = ShuangpinState::new(Arc::new(lex), custom);
    assert!(nlm_state.push_str("vjdj"));
    assert!(!nlm_state.candidate(0).is_empty());
}

#[test]
fn segment_context_odd_key_prefix_separator_preedit_and_hant_hans() {
    let tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "hao\thao3\t好\t好\t4800\n",
        "he\the2\t和\t和\t5100\n",
        "ni\tni3\t你\t你\t5000\n",
        "nihao\tni3hao3\t你好\t你好\t5400\n",
        "shi\tshi4\t是\t是\t5200\n",
        "shijie\tshi4jie4\t世界\t世界\t5600\n",
        "xian\txian1\t先\t先\t5300\n",
        "xian\txi1an1\t西安\t西安\t5200\n",
        "xie\txie4\t謝\t谢\t5500\n",
        "xiexie\txie4xie4\t謝謝\t谢谢\t6000\n",
        "# context\n",
        "你好\t800\n",
        "你謝\t10\n",
    );
    let lex = Arc::new(Lexicon::load(tsv).unwrap());

    // 1. Hant / Hans + expanded_preedit ("nihk" vs "ni'hao")
    let mut paw = ShuangpinState::from_preset(Arc::clone(&lex), ShuangpinPreset::MeowpuutPaw);
    assert!(paw.push_str("xzz")); // Note: in MeowpuutPaw, ie=z, so xie=xz -> xiexie = xzxz!
    paw.clear();
    assert!(paw.push_str("xzxz"));
    assert_eq!(paw.candidate(0), "謝謝");
    assert_eq!(paw.preedit(), "xzxz");
    paw.set_expanded_preedit(true);
    assert_eq!(paw.preedit(), "xie'xie");
    paw.set_hans(true);
    assert_eq!(paw.candidate(0), "谢谢");

    // 2. Trailing odd initial key prefix ("nih" = ni + h) and lone initial ("n")
    let mut nat = ShuangpinState::from_preset(Arc::clone(&lex), ShuangpinPreset::NationalStandard);
    nat.set_expanded_preedit(true);
    assert!(nat.push_str("n"));
    assert_eq!(nat.candidate(0), "你");
    assert_eq!(nat.candidate_info(0).unwrap().kind, CandidateKind::Partial as u32);
    assert_eq!(nat.candidate_info(0).unwrap().consumed_bytes, 1);

    assert!(nat.key(b'i'));
    assert_eq!(nat.candidate(0), "你");
    assert_eq!(nat.preedit(), "ni");

    assert!(nat.key(b'h')); // now "nih" -> trailing odd initial 'h'
    assert_eq!(nat.preedit(), "ni'h");
    let cands: Vec<&str> = (0..nat.candidate_count()).map(|i| nat.candidate(i)).collect();
    assert!(cands.contains(&"你"));
    assert!(cands.contains(&"你好"));

    assert!(nat.key(b'k')); // now "nihk"
    assert_eq!(nat.preedit(), "ni'hao");
    assert_eq!(nat.candidate(0), "你好");

    // 3. Explicit separator `'` and leading partial choose()
    nat.clear();
    assert!(nat.push_str("ni'hk'uijx")); // ni'hao'shi'jie (in NationalStandard: shi=ui, jie=jx)
    assert_eq!(nat.preedit(), "ni'hao'shi'jie");
    assert_eq!(nat.candidate(0), "你好世界");
    let partial_idx = (0..nat.candidate_count())
        .find(|&i| nat.candidate(i) == "你好" && nat.candidate_info(i).unwrap().consumed_bytes < 10)
        .expect("leading partial 你好");
    assert!(nat.choose(partial_idx));
    assert_eq!(nat.committed(), "你好");
    assert_eq!(nat.input(), "uijx");
    assert_eq!(nat.candidate(0), "世界");

    // 4. Syllable boundary separation: "xm" (xian -> 先) vs "xian" (xi + an -> 西安)
    nat.clear();
    assert!(nat.push_str("xm"));
    assert_eq!(nat.candidate(0), "先");
    assert!(!(0..nat.candidate_count()).any(|i| nat.candidate(i) == "西安"));

    nat.clear();
    assert!(nat.push_str("xian"));
    assert_eq!(nat.candidate(0), "西安");

    // 5. segment_context reranking (# context: "你好" = 800)
    let mut ctx_state = ShuangpinState::from_preset(Arc::clone(&lex), ShuangpinPreset::NationalStandard);
    ctx_state.set_segment_context("你");
    assert!(ctx_state.push_str("hk"));
    assert_eq!(ctx_state.candidate(0), "好");
}

#[test]
fn hot_loop_decoding_is_zero_allocation_after_warmup() {
    let tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "IPHONE\tIPHONE5\tiPhone\tiPhone\t4553\n",
        "hao\thao3\t好\t好\t4800\n",
        "ni\tni3\t你\t你\t5000\n",
        "nihao\tni3hao3\t你好\t你好\t5400\n",
        "shi\tshi4\t是\t是\t5200\n",
        "shijie\tshi4jie4\t世界\t世界\t5600\n",
        "wo\two3\t我\t我\t5800\n",
        "wsm\tw4s2m5\t為什麼\t为什么\t900\n",
        "yong\tyong4\t用\t用\t5100\n",
        "zai\tzai4\t在\t在\t5200\n",
    );
    let mut lex = Lexicon::load(tsv).unwrap();
    let en_bytes = pack_english("app\tApp\t1000\t-\niphone\tiPhone\t800\t-\n", "<s>\tapp\t10\n", 100).unwrap();
    lex.set_english(English::load(&en_bytes).unwrap());

    let mut engine = ShuangpinEngine::from_preset(ShuangpinPreset::NationalStandard);
    let mut pool = CandidatePoolSoA::with_capacity(64);
    let mut preedit = String::with_capacity(128);

    // Warm up internal capacities across Shuangpin DAG, abbreviations, English, mixed, and typo rescue.
    for warmup in ["nihkuijx", "wum", "app", "iphone", "wozlysiphone", "inhk", "nohk"] {
        engine.decode_into(&lex, warmup, false, true, "我", START, &mut pool, &mut preedit);
    }
    let warm_sig = engine.capacity_signature() + pool.arena.capacity() + preedit.capacity();

    for input in [
        "n",
        "ni",
        "nih",
        "nihk",
        "nihkui",
        "nihkuijx",
        "ni'hk'uijx",
        "wum",
        "wsm",
        "app",
        "iphone",
        "wozlysiphone",
        "inhk",
        "nohk",
    ] {
        engine.decode_into(&lex, input, false, true, "我", START, &mut pool, &mut preedit);
        assert!(!pool.is_empty(), "empty candidates for {input}");
    }
    let after_sig = engine.capacity_signature() + pool.arena.capacity() + preedit.capacity();
    assert_eq!(after_sig, warm_sig, "hot loop must not grow buffers after warmup");
}

#[test]
fn span_edge_bucket_cap_keeps_top_24_by_weight() {
    let mut tsv = String::from("MEOWPUUT-PINYIN-1\n");
    // 30 distinct CJK characters in "shi" bucket, weight DESC (6000 down to 5971).
    let chars = [
        '是', '時', '十', '使', '實', '事', '市', '世', '師', '始',
        '士', '示', '式', '視', '識', '試', '室', '石', '失', '史',
        '詩', '施', '食', '適', '釋', '飾', '誓', '逝', '侍', '獅',
    ];
    for (i, ch) in chars.iter().enumerate() {
        let w = 6000 - i * 10;
        tsv.push_str(&format!("shi\tshi4\t{ch}\t{ch}\t{w}\n"));
    }
    let lex = Arc::new(Lexicon::load(&tsv).unwrap());
    let mut state = ShuangpinState::from_preset(lex, ShuangpinPreset::NationalStandard);
    assert!(state.push_str("ui"));
    assert_eq!(state.candidate_count(), 24);
    assert_eq!(state.candidate(0), "是");
    assert_eq!(state.candidate(23), "適");
}

#[test]
fn initial_abbreviations_respect_complete_shuangpin_and_digraphs() {
    let tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "nang\tnang2\t囊\t囊\t4200\n",
        "nh\tn3h3\t你好\t你好\t700\n",
        "wsm\tw4s2m5\t為什麼\t为什么\t900\n",
        "wu\twu3\t五\t五\t5000\n",
        "xiao\txiao3\t小\t小\t4800\n",
        "xkl\tx3k3l2\t小可憐\t小可怜\t850\n",
    );
    let lex = Arc::new(Lexicon::load(tsv).unwrap());
    let mut state = ShuangpinState::from_preset(lex, ShuangpinPreset::NationalStandard);

    // 1. Complete 2-key Shuangpin match stays rank 0; abbreviation follows it.
    assert!(state.push_str("nh"));
    assert_eq!(state.candidate(0), "囊");
    assert_eq!(state.candidate_info(0).unwrap().kind, CandidateKind::Exact as u32);
    assert_eq!(state.candidate(1), "你好");
    assert_eq!(state.candidate_info(1).unwrap().kind, CandidateKind::Correction as u32);
    assert_eq!(state.candidate_info(1).unwrap().score_kind, CandidateScoreKind::Lexicon as u32);

    // 2. No complete 2-key Shuangpin match -> abbreviations go at rank 0 (including u -> sh -> s).
    for keys in ["wsm", "wum"] {
        state.clear();
        assert!(state.push_str(keys));
        assert_eq!(state.candidate(0), "為什麼", "keys={keys}");
        assert_eq!(state.candidate_info(0).unwrap().kind, CandidateKind::Correction as u32);
        assert_eq!(state.candidate_info(0).unwrap().consumed_bytes, 3);
    }

    state.clear();
    assert!(state.push_str("xkl"));
    assert_eq!(state.candidate(0), "小可憐");
    assert_eq!(state.candidate_info(0).unwrap().kind, CandidateKind::Correction as u32);

    // 3. Fallback for small test TSVs (2 keys with NO `!is_fully_spelled` row).
    let small_tsv_no_nang = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "hao\thao3\t好\t好\t4800\n",
        "ni\tni3\t你\t你\t5000\n",
        "nihao\tni3hao3\t你好\t你好\t5400\n",
    );
    let small_lex = Arc::new(Lexicon::load(small_tsv_no_nang).unwrap());
    let mut small_state = ShuangpinState::from_preset(small_lex, ShuangpinPreset::NationalStandard);
    assert!(small_state.push_str("nh"));
    assert_eq!(small_state.candidate(0), "你好");
    assert_eq!(small_state.candidate_info(0).unwrap().kind, CandidateKind::Correction as u32);

    let small_tsv_with_nang = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "hao\thao3\t好\t好\t4800\n",
        "nang\tnang2\t囊\t囊\t4200\n",
        "ni\tni3\t你\t你\t5000\n",
        "nihao\tni3hao3\t你好\t你好\t5400\n",
    );
    let small_lex2 = Arc::new(Lexicon::load(small_tsv_with_nang).unwrap());
    let mut small_state2 = ShuangpinState::from_preset(small_lex2, ShuangpinPreset::NationalStandard);
    assert!(small_state2.push_str("nh"));
    assert_eq!(small_state2.candidate(0), "囊");
    assert_eq!(small_state2.candidate(1), "你好");
}

#[test]
fn inline_english_latin_passthrough_and_mixed_prefix() {
    let tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "APP\tAPP5\tApp\tApp\t4800\n",
        "IPHONE\tIPHONE5\tiPhone\tiPhone\t4553\n",
        "OK\tOK5\tOK\tOK\t5000\n",
        "PDF\tPDF5\tPDF\tPDF\t4200\n",
        "ai\tai4\t愛\t爱\t5500\n",
        "ai\tai1\t哀\t哀\t4700\n",
        "ai\tai2\t癌\t癌\t4600\n",
        "ao\tao4\t奧\t奥\t5200\n",
        "ao\tao2\t熬\t熬\t4500\n",
        "ao\tao4\t傲\t傲\t4400\n",
        "pdf\tp3d1f1\t裴多菲\t裴多菲\t700\n",
        "wo\two3\t我\t我\t5800\n",
        "yong\tyong4\t用\t用\t5100\n",
        "zai\tzai4\t在\t在\t5200\n",
    );
    let mut lex = Lexicon::load(tsv).unwrap();
    let en_bytes = pack_english(
        "ai\tAI\t500\t-\napp\tApp\t900\t-\niphone\tiPhone\t800\t-\nok\tOK\t950\t-\nwifi\tWi-Fi\t850\t-\n",
        "<s>\tapp\t10\n",
        100,
    )
    .unwrap();
    lex.set_english(English::load(&en_bytes).unwrap());

    let lex = Arc::new(lex);
    let mut state = ShuangpinState::from_preset(Arc::clone(&lex), ShuangpinPreset::NationalStandard);

    // 1. No complete 2-key Shuangpin match + English vowel -> rank 0.
    for (keys, expected) in [("iphone", "iPhone"), ("app", "App"), ("wifi", "Wi-Fi"), ("ok", "OK")] {
        state.clear();
        assert!(state.push_str(keys));
        assert_eq!(state.candidate(0), expected, "keys={keys}");
        assert_eq!(state.candidate_info(0).unwrap().kind, CandidateKind::Exact as u32);
    }

    // 2. Complete 2-key Shuangpin matches exist -> inserted after top 2.
    state.clear();
    assert!(state.push_str("ai"));
    assert_eq!(state.candidate(0), "愛");
    assert_eq!(state.candidate(1), "哀");
    assert_eq!(state.candidate(2), "AI");

    // In ClassicO, "ok" maps to "ao" (奧/熬/傲), so "OK" is inserted after top 2.
    let mut classic = ShuangpinState::from_preset(Arc::clone(&lex), ShuangpinPreset::ClassicO);
    assert!(classic.push_str("ok"));
    assert_eq!(classic.candidate(0), "奧");
    assert_eq!(classic.candidate(1), "熬");
    assert_eq!(classic.candidate(2), "OK");

    // 3. No English vowel (a/e/i/o/u/y) -> after abbreviations / top 2.
    state.clear();
    assert!(state.push_str("pdf"));
    assert_eq!(state.candidate(0), "裴多菲");
    assert_eq!(state.candidate(1), "PDF");

    // 4. Mixed Shuangpin Chinese prefix + English suffix ("我在用iPhone").
    state.clear();
    state.set_expanded_preedit(true);
    assert!(state.push_str("wozlysiphone"));
    assert_eq!(state.candidate(0), "我在用iPhone");
    assert_eq!(state.candidate_info(0).unwrap().kind, CandidateKind::Path as u32);
    assert_eq!(state.candidate_info(0).unwrap().consumed_bytes, 12);
    assert_eq!(state.preedit(), "wo'zai'yong'iphone");
}

#[test]
fn empty_decode_typo_rescue_and_custom_keyplane() {
    let tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "hao\thao3\t好\t好\t4800\n",
        "ni\tni3\t你\t你\t5000\n",
        "nihao\tni3hao3\t你好\t你好\t5400\n",
    );
    let lex = Arc::new(Lexicon::load(tsv).unwrap());
    let mut state = ShuangpinState::from_preset(Arc::clone(&lex), ShuangpinPreset::NationalStandard);

    // (a) Adjacent transposition: "inhk" -> "nihk" -> "你好"
    assert!(state.push_str("inhk"));
    assert_eq!(state.candidate(0), "你好");
    assert_eq!(state.candidate_info(0).unwrap().kind, CandidateKind::Correction as u32);
    assert_eq!(state.candidate_info(0).unwrap().score_kind, CandidateScoreKind::Fallback as u32);

    // (b) Standard QWERTY tight-neighbor substitution: "nohk" (o -> i) -> "nihk" -> "你好"
    state.clear();
    assert!(state.push_str("nohk"));
    assert_eq!(state.candidate(0), "你好");
    assert_eq!(state.candidate_info(0).unwrap().kind, CandidateKind::Correction as u32);
    assert_eq!(state.candidate_info(0).unwrap().score_kind, CandidateScoreKind::Fallback as u32);

    // (c) KeyPlane-aware rescue: "nphk" fails on standard QWERTY (p's tight neighbors are only o/l),
    // but succeeds when a custom KeyPlane places 'p' adjacent to 'i'.
    state.clear();
    assert!(state.push_str("nphk"));
    assert_eq!(state.candidate_count(), 0);

    let mut centres: Vec<KeyCentre> = (b'a'..=b'z')
        .enumerate()
        .map(|(idx, letter)| KeyCentre {
            letter,
            x: (idx as f32) * 100.0,
            y: 0.0,
            w: 40.0,
            h: 48.0,
            rot: 0.0,
        })
        .collect();
    // Move 'p' right next to 'i' (distance 1.0 key width).
    let i_x = centres[usize::from(b'i' - b'a')].x;
    centres[usize::from(b'p' - b'a')].x = i_x + 40.0;
    let custom_plane = KeyPlane::from_centres(&centres).expect("valid custom KeyPlane");
    state.set_key_plane(custom_plane);
    assert_eq!(state.candidate(0), "你好");
    assert_eq!(state.candidate_info(0).unwrap().kind, CandidateKind::Correction as u32);
}

#[test]
fn context_threshold_no_suggest_cross_word_and_flag_safety() {
    let tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "de\tde5\t的\t的\t5500\n",
        "fei\tfei1\t啡\t啡\t3500\n",
        "guan\tguan3\t館\t馆\t4000\n",
        "hao\thao4\t號\t号\t5100\n",
        "hao\thao4\t耗\t耗\t4900\n",
        "hao\thao3\t好\t好\t4800\n",
        "he\the2\t和\t和\t5100\n",
        "ka\tka1\t咖\t咖\t3500\n",
        "kafei\tka1fei1\t咖啡\t咖啡\t5000\n",
        "kafeiguan\tka1fei1guan3\t咖啡館\t咖啡馆\t4800\tn\n",
        "kfg\tk1f1g3\t咖啡館\t咖啡馆\t600\tn\n",
        "ni\tni3\t你\u{1F1FA}\u{1F1F8}\t你\u{1F1FA}\u{1F1F8}\t9000\n",
        "ni\tni3\t你\t你\t5000\n",
        "wo\two3\t我\t我\t5800\n",
        "wode\two3de5\t我的\t我的\t5600\n",
        "xie\txie4\t謝\t谢\t5500\n",
        "# context\n",
        "你好\t800\n",
        "你耗\t10\n",
    );
    let lex = Arc::new(Lexicon::load(tsv).unwrap());
    let mut state = ShuangpinState::from_preset(Arc::clone(&lex), ShuangpinPreset::NationalStandard);

    // 1. Flag safety: escaped regional-indicator flag entry must be filtered out even with highest weight.
    assert!(state.push_str("ni"));
    assert!(!(0..state.candidate_count()).any(|i| state.candidate(i).contains('\u{1F1FA}')));
    assert_eq!(state.candidate(0), "你");

    // 2. Context threshold (>= 2.5):
    // "你耗" (freq=10 -> bonus ~0.96 < 2.5) must NOT boost "耗" (4900) over "號" (5100),
    // while "你好" (freq=800 -> bonus ~2.67 >= 2.5) DOES boost "好" (4800) to rank 0!
    state.clear();
    state.set_segment_context("你");
    assert!(state.push_str("hk"));
    assert_eq!(state.candidate(0), "好");
    assert_eq!(state.candidate(1), "號");
    assert_eq!(state.candidate(2), "耗");

    // 3. FLAG_NO_SUGGEST cross-word & full-spelling rules:
    // Full Shuangpin "kafzgr" -> "咖啡館" IS offered; "wodekafzgr" -> "我的咖啡館" IS offered.
    state.set_segment_context("");
    state.clear();
    assert!(state.push_str("kafzgr"));
    assert!((0..state.candidate_count()).any(|i| state.candidate(i) == "咖啡館"));

    state.clear();
    assert!(state.push_str("wodekafzgr"));
    assert!((0..state.candidate_count()).any(|i| state.candidate(i) == "我的咖啡館"));

    // Abbreviations ("kfg"), odd-tail cross-word ("kafzg", "wodekafzg"), and typos ("kafzgn", "kafzgp")
    // must NEVER volunteer "咖啡館" or "我的咖啡館".
    for forbidden_keys in ["kfg", "kafzg", "wodekafzg", "kafzgn", "kafzgp"] {
        state.clear();
        assert!(state.push_str(forbidden_keys));
        assert!(
            !(0..state.candidate_count()).any(|i| state.candidate(i).contains("咖啡館")),
            "must not volunteer 咖啡館 for '{forbidden_keys}'"
        );
    }
}

#[test]
fn shuangpin_session_offers_registered_japanese_words_on_a_whole_romaji_match() {
    let lexicon = Arc::new(Lexicon::load(concat!(
        "MEOWPUUT-PINYIN-1\n",
        "hao\thao3\t好\t好\t4800\n",
        "ni\tni3\t你\t你\t5000\n",
        "shi\tshi4\t是\t是\t5600\n",
        "su\tsu1\t蘇\t苏\t4200\n",
    )).unwrap());
    let japanese_at = |session: &Session| {
        (0..session.candidate_count()).find(|&i| {
            session.candidate(i) == "寿司"
                && session.candidate_info(i).unwrap().kind == CandidateKind::Japanese as u32
        })
    };
    let type_keys = |session: &mut Session, keys: &str| {
        session.clear();
        for key in keys.bytes() {
            assert!(session.key(i32::from(key)));
        }
    };

    // Registered while Shuangpin is active.
    let mut session = Session::new_shuangpin(Arc::clone(&lexicon), ShuangpinPreset::NationalStandard).unwrap();
    assert!(session.add_japanese_word("sushi", "寿司", 10000));
    type_keys(&mut session, "sushi");
    assert!(japanese_at(&session).is_some(), "寿司 offered for `sushi`");
    type_keys(&mut session, "sush");
    assert!(japanese_at(&session).is_none(), "only a whole-reading match is offered");

    // Registered before switching into Shuangpin.
    let mut session = Session::new(Arc::clone(&lexicon));
    assert!(session.add_japanese_word("sushi", "寿司", 10000));
    assert!(session.switch_to_shuangpin(ShuangpinKeymap::from_preset(ShuangpinPreset::NationalStandard)));
    type_keys(&mut session, "sushi");
    assert!(japanese_at(&session).is_some(), "words registered before the switch carry over");
}
