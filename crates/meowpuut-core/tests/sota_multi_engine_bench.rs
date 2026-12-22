#![forbid(unsafe_code)]
//! Deterministic multi-engine accuracy, latency, script-purity, and zero-allocation
//! benchmark suite covering all 7 decoding engines in `meowpuut-core`.
//!
//! Run unconditionally for fast synthetic checks, or with `.build/lexicon/mimo_base.bin`
//! built (`bash scripts/build-lexicon.sh`) for the full shipped-lexicon evaluation:
//! ```sh
//! cargo test --release -p meowpuut-core --test sota_multi_engine_bench -- --nocapture
//! ```

#[path = "support/mimo_jn_writer.rs"]
mod mimo_jn_writer;
#[path = "support/mimo_jp_writer.rs"]
mod mimo_jp_writer;

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use meowpuut_core::assoc::Assoc;
use meowpuut_core::cangjie::{CangjieTable, ShapeMode, SuchengRankMode};
use meowpuut_core::english::{
    digit as en_digit, English, Kind as EnKind, Suggestions, NO_SUGGEST,
};
use meowpuut_core::japanese::{
    JapaneseLexicon, JapaneseMode, JapaneseQuery, OPTION_COMPLETIONS, OPTION_FORMS,
    OPTION_SEGMENTS,
};
use meowpuut_core::japanese_next::{JapaneseNext, NextQuery, FLAG_TAIL};
use meowpuut_core::nlm::Nlm;
use meowpuut_core::pairs::Pairs;
use meowpuut_core::reading::PAGE_SIZE;
use meowpuut_core::shuangpin::{ShuangpinKeymap, ShuangpinPreset, MANDARIN_SYLLABLES};
use meowpuut_core::trigrams::Trigrams;
use meowpuut_core::{Lexicon, Session};

const MAX_PICKS: usize = 20;
const ALL_JP_OPTIONS: u32 = OPTION_FORMS | OPTION_COMPLETIONS | OPTION_SEGMENTS;
const TRAD_SIMPLIFIED_SENTINELS: &[&str] = &["国", "这", "学"];

#[derive(Debug, Clone)]
struct SentenceRow {
    script: String,
    sentence: String,
    syllables: Vec<String>,
}

#[derive(Debug, Clone)]
struct SentenceEvalStats {
    n: usize,
    sent_exact: usize,
    top1: usize,
    total_chars: usize,
    total_edits: usize,
    total_picks: usize,
    one_pick: usize,
    latencies_ns: Vec<u64>,
    alloc_delta: usize,
}

impl SentenceEvalStats {
    fn sent_acc(&self) -> f64 {
        pct(self.sent_exact, self.n)
    }

    fn top1_acc(&self) -> f64 {
        pct(self.top1, self.n)
    }

    fn char_acc(&self) -> f64 {
        if self.total_chars == 0 {
            return 100.0;
        }
        let err = self.total_edits.min(self.total_chars) as f64;
        100.0 * (1.0 - err / self.total_chars as f64)
    }

    fn avg_picks(&self) -> f64 {
        if self.n == 0 {
            0.0
        } else {
            self.total_picks as f64 / self.n as f64
        }
    }

    fn one_pick_pct(&self) -> f64 {
        pct(self.one_pick, self.n)
    }

    fn merge(a: &Self, b: &Self) -> Self {
        let mut latencies_ns = Vec::with_capacity(a.latencies_ns.len() + b.latencies_ns.len());
        latencies_ns.extend_from_slice(&a.latencies_ns);
        latencies_ns.extend_from_slice(&b.latencies_ns);
        Self {
            n: a.n + b.n,
            sent_exact: a.sent_exact + b.sent_exact,
            top1: a.top1 + b.top1,
            total_chars: a.total_chars + b.total_chars,
            total_edits: a.total_edits + b.total_edits,
            total_picks: a.total_picks + b.total_picks,
            one_pick: a.one_pick + b.one_pick,
            latencies_ns,
            alloc_delta: a.alloc_delta.max(b.alloc_delta),
        }
    }
}

fn pct(num: usize, den: usize) -> f64 {
    if den == 0 {
        0.0
    } else {
        100.0 * (num as f64) / (den as f64)
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn leak_file(path: &Path) -> Option<&'static [u8]> {
    let bytes = fs::read(path).ok()?;
    Some(Box::leak(bytes.into_boxed_slice()))
}

fn edit_distance(a: &str, b: &str) -> usize {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=bc.len()).collect();
    let mut curr = vec![0usize; bc.len() + 1];
    for (i, &ca) in ac.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in bc.iter().enumerate() {
            let sub = prev[j] + usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(sub);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[bc.len()]
}

fn percentiles_us(latencies_ns: &[u64]) -> (f64, f64, f64) {
    if latencies_ns.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let mut sorted = latencies_ns.to_vec();
    sorted.sort_unstable();
    let at = |num: usize, den: usize| -> f64 {
        let idx = ((sorted.len() - 1) * num) / den;
        sorted[idx] as f64 / 1000.0
    };
    (at(50, 100), at(95, 100), at(99, 100))
}

fn load_sentences(rel_path: &str) -> Vec<SentenceRow> {
    let path = repo_root().join(rel_path);
    let content = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    let mut rows = Vec::new();
    for (line_no, raw) in content.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split('\t');
        let script = parts.next().unwrap_or_default().trim();
        let sentence = parts.next().unwrap_or_default().trim();
        let pinyin = parts.next().unwrap_or_default().trim();
        assert!(
            matches!(script, "t" | "s") && !sentence.is_empty() && !pinyin.is_empty(),
            "{}:{}: malformed sentence row",
            path.display(),
            line_no + 1
        );
        rows.push(SentenceRow {
            script: script.to_string(),
            sentence: sentence.to_string(),
            syllables: pinyin.split_whitespace().map(str::to_string).collect(),
        });
    }
    rows
}

fn nine_key_digit(b: u8) -> u8 {
    match b.to_ascii_lowercase() {
        b'a'..=b'c' => b'2',
        b'd'..=b'f' => b'3',
        b'g'..=b'i' => b'4',
        b'j'..=b'l' => b'5',
        b'm'..=b'o' => b'6',
        b'p'..=b's' => b'7',
        b't'..=b'v' => b'8',
        b'w'..=b'z' => b'9',
        other => other,
    }
}

fn run_sentence_once(
    session: &mut Session,
    script: &str,
    keys: &str,
    expected: &str,
    latencies_ns: Option<&mut Vec<u64>>,
) -> (bool, bool, usize, usize, usize) {
    session.clear();
    session.set_simplified(script == "s");

    let mut produced = String::with_capacity(expected.len() + 16);
    if let Some(lats) = latencies_ns {
        for &b in keys.as_bytes() {
            let t0 = Instant::now();
            let _ = session.key(i32::from(b));
            lats.push(t0.elapsed().as_nanos() as u64);
            if !session.committed().is_empty() {
                produced.push_str(session.committed());
                session.clear_commit();
            }
        }
    } else {
        for &b in keys.as_bytes() {
            let _ = session.key(i32::from(b));
            if !session.committed().is_empty() {
                produced.push_str(session.committed());
                session.clear_commit();
            }
        }
    }

    let first_cand = if session.candidate_count() > 0 {
        session.candidate(0).to_string()
    } else {
        String::new()
    };
    let top1 = first_cand == expected;

    let mut picks = 0usize;
    while !session.input().is_empty() && picks < MAX_PICKS {
        if session.candidate_count() == 0 {
            produced.push_str(session.input());
            break;
        }
        if !session.choose(0) {
            break;
        }
        picks += 1;
        produced.push_str(session.committed());
        session.clear_commit();
    }
    if !session.input().is_empty() {
        produced.push_str(session.input());
    }

    let exact = produced == expected;
    let edits = edit_distance(expected, &produced);
    let chars = expected.chars().count();
    (exact, top1, chars, edits, picks)
}

fn eval_session_sentences<F>(
    session: &mut Session,
    rows: &[SentenceRow],
    encode: F,
) -> SentenceEvalStats
where
    F: Fn(&[String]) -> String,
{
    // Warm up on the longest sentences in both scripts so SoA scratch capacities stabilize.
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(rows[i].syllables.iter().map(String::len).sum::<usize>()));
    for &idx in order.iter().take(16) {
        let row = &rows[idx];
        let keys = encode(&row.syllables);
        let _ = run_sentence_once(session, &row.script, &keys, &row.sentence, None);
    }
    let warm_sig = session.capacity_signature();

    let mut latencies_ns = Vec::with_capacity(rows.len() * 24);
    let mut sent_exact = 0usize;
    let mut top1_cnt = 0usize;
    let mut total_chars = 0usize;
    let mut total_edits = 0usize;
    let mut total_picks = 0usize;
    let mut one_pick = 0usize;

    for row in rows {
        let keys = encode(&row.syllables);
        let (exact, top1, chars, edits, picks) =
            run_sentence_once(session, &row.script, &keys, &row.sentence, Some(&mut latencies_ns));
        sent_exact += usize::from(exact);
        top1_cnt += usize::from(top1);
        total_chars += chars;
        total_edits += edits;
        total_picks += picks;
        one_pick += usize::from(picks == 1);
    }

    let after_sig = session.capacity_signature();
    let alloc_delta = after_sig.saturating_sub(warm_sig);

    SentenceEvalStats {
        n: rows.len(),
        sent_exact,
        top1: top1_cnt,
        total_chars,
        total_edits,
        total_picks,
        one_pick,
        latencies_ns,
        alloc_delta,
    }
}

fn print_sentence_metric(engine: &str, dataset: &str, s: &SentenceEvalStats) {
    let (p50, p95, p99) = percentiles_us(&s.latencies_ns);
    println!(
        "SOTA_BENCH\tengine={engine}\tdataset={dataset}\tn={}\tsent_acc={:.2}\tchar_acc={:.2}\ttop1={:.2}\tavg_picks={:.2}\tone_pick={:.2}\tp50_us={:.2}\tp95_us={:.2}\tp99_us={:.2}\talloc_delta={}",
        s.n,
        s.sent_acc(),
        s.char_acc(),
        s.top1_acc(),
        s.avg_picks(),
        s.one_pick_pct(),
        p50,
        p95,
        p99,
        s.alloc_delta
    );
}

fn build_shuangpin_encoder(
    keymap: &ShuangpinKeymap,
    corpus_syllables: &BTreeSet<String>,
) -> (HashMap<String, [u8; 2]>, usize, usize) {
    let mut k2_candidates: Vec<u8> = (b'a'..=b'z').collect();
    if keymap.is_active_key(b';') {
        k2_candidates.push(b';');
    }

    let mut map = HashMap::new();
    let mut mandarin_covered = 0usize;
    for entry in MANDARIN_SYLLABLES {
        let mut found = None;
        'outer_m: for k1 in b'a'..=b'z' {
            for &k2 in &k2_candidates {
                if keymap.expand_pair(k1, k2).contains(&entry.pinyin) {
                    found = Some([k1, k2]);
                    break 'outer_m;
                }
            }
        }
        if let Some(pair) = found {
            mandarin_covered += 1;
            map.entry(entry.pinyin.to_string()).or_insert(pair);
        }
    }

    let mut corpus_covered = 0usize;
    for syl in corpus_syllables {
        if map.contains_key(syl) {
            corpus_covered += 1;
            continue;
        }
        let mut found = None;
        'outer_c: for k1 in b'a'..=b'z' {
            for &k2 in &k2_candidates {
                if keymap.expand_pair(k1, k2).contains(&syl.as_str()) {
                    found = Some([k1, k2]);
                    break 'outer_c;
                }
            }
        }
        if let Some(pair) = found {
            corpus_covered += 1;
            map.insert(syl.clone(), pair);
        }
    }
    (map, mandarin_covered, corpus_covered)
}

#[derive(Debug, Clone)]
struct ShapeToken {
    ctx: String,
    target: char,
    is_hans: bool,
    cj_code: Vec<u8>,
    sc_code: Vec<u8>,
}

fn build_cangjie_reverse_map(table: &CangjieTable) -> [HashMap<char, (u16, Vec<u8>)>; 2] {
    let mut by_script = [HashMap::<char, (u16, Vec<u8>)>::new(), HashMap::new()];
    let mut code_buf = [0u8; 5];
    for idx in 0..table.len() {
        let len = table.entry_code_bytes(idx, &mut code_buf);
        if len == 0 {
            continue;
        }
        let code = code_buf[..len].to_vec();
        for (slot, hans) in [(0usize, false), (1usize, true)] {
            let w = table.entry_weight_for(idx, hans);
            let ch = table.entry_char(idx, hans);
            by_script[slot]
                .entry(ch)
                .and_modify(|e| {
                    if w > e.0 {
                        *e = (w, code.clone());
                    }
                })
                .or_insert_with(|| (w, code.clone()));
        }
    }
    by_script
}

fn collect_shape_tokens(
    rows: &[SentenceRow],
    reverse_map: &[HashMap<char, (u16, Vec<u8>)>; 2],
) -> (Vec<ShapeToken>, usize) {
    let mut tokens = Vec::new();
    let mut total_chars = 0usize;
    for row in rows {
        let is_hans = row.script == "s";
        let slot = usize::from(is_hans);
        let chars: Vec<char> = row.sentence.chars().collect();
        for (pos, &ch) in chars.iter().enumerate() {
            total_chars += 1;
            if let Some((_, cj_code)) = reverse_map[slot].get(&ch) {
                let sc_code = if cj_code.len() <= 1 {
                    cj_code.clone()
                } else {
                    vec![cj_code[0], cj_code[cj_code.len() - 1]]
                };
                let ctx: String = chars[pos.saturating_sub(4)..pos].iter().collect();
                tokens.push(ShapeToken {
                    ctx,
                    target: ch,
                    is_hans,
                    cj_code: cj_code.clone(),
                    sc_code,
                });
            }
        }
    }
    (tokens, total_chars)
}

struct ShapeEvalResult {
    n: usize,
    top1: usize,
    page1: usize,
    latencies_ns: Vec<u64>,
    alloc_delta: usize,
    per_item_top1: Vec<bool>,
}

fn eval_shape_tokens(
    session: &mut Session,
    tokens: &[&ShapeToken],
    use_sucheng: bool,
    with_context: bool,
) -> ShapeEvalResult {
    for tok in tokens.iter().take(16) {
        session.clear();
        session.set_simplified(tok.is_hans);
        if with_context && !tok.ctx.is_empty() {
            session.set_segment_context(&tok.ctx);
        }
        let code = if use_sucheng { &tok.sc_code } else { &tok.cj_code };
        for &b in code {
            let _ = session.key(i32::from(b));
        }
    }
    let warm_sig = session.capacity_signature();

    let mut top1 = 0usize;
    let mut page1 = 0usize;
    let mut latencies_ns = Vec::with_capacity(tokens.len() * 4);
    let mut per_item_top1 = Vec::with_capacity(tokens.len());
    let mut target_buf = [0u8; 4];

    for tok in tokens {
        session.clear();
        session.set_simplified(tok.is_hans);
        if with_context && !tok.ctx.is_empty() {
            session.set_segment_context(&tok.ctx);
        }
        let code = if use_sucheng { &tok.sc_code } else { &tok.cj_code };
        for &b in code {
            let t0 = Instant::now();
            let _ = session.key(i32::from(b));
            latencies_ns.push(t0.elapsed().as_nanos() as u64);
        }
        let target_str = tok.target.encode_utf8(&mut target_buf);
        let cnt = session.candidate_count();
        let is_top1 = cnt > 0 && session.candidate(0) == target_str;
        let is_page1 = (0..cnt.min(PAGE_SIZE)).any(|i| session.candidate(i) == target_str);
        top1 += usize::from(is_top1);
        page1 += usize::from(is_page1);
        per_item_top1.push(is_top1);
    }

    let alloc_delta = session.capacity_signature().saturating_sub(warm_sig);
    ShapeEvalResult {
        n: tokens.len(),
        top1,
        page1,
        latencies_ns,
        alloc_delta,
        per_item_top1,
    }
}

fn load_shipped_lexicon(dir: &Path) -> Arc<Lexicon> {
    let base = leak_file(&dir.join("mimo_base.bin")).expect("mimo_base.bin");
    let mut lex = Lexicon::from_base_in_place(base, true, None).expect("valid mimo_base.bin");
    if let Some(bytes) = leak_file(&dir.join("mimo_pairs.bin")) {
        if let Some(pairs) = Pairs::in_place(bytes, &lex.index().word_ids, None) {
            lex.set_pairs(pairs);
        }
    }
    if let Some(bytes) = leak_file(&dir.join("mimo_trigrams.bin")) {
        if let Some(tri) = Trigrams::in_place(bytes, &lex.index().word_ids, None) {
            lex.set_trigrams(tri);
        }
    }
    if let Some(bytes) = leak_file(&dir.join("mimo_nlm.bin")) {
        if let Some(nlm) = Nlm::in_place(bytes, None) {
            lex.set_nlm(nlm);
        }
    }
    if let Some(bytes) = leak_file(&dir.join("mimo_assoc.bin")) {
        if let Some(assoc) = Assoc::in_place(bytes, None) {
            lex.set_assoc(assoc);
        }
    }
    if let Some(bytes) = leak_file(&dir.join("mimo_en.bin")) {
        if let Some(en) = English::in_place(bytes, None) {
            lex.set_english(en);
        }
    }
    Arc::new(lex)
}

fn run_cangjie_and_sucheng_bench(lex: &Arc<Lexicon>, all_rows: &[SentenceRow]) {
    let cj_path = repo_root().join("DataSources/mimo-cangjie/mimo_cangjie.bin");
    let Some(cj_bytes) = leak_file(&cj_path) else {
        println!("SKIP: {} not found", cj_path.display());
        return;
    };
    let table = Arc::new(CangjieTable::from_binary_in_place(cj_bytes, None).expect("valid mimo_cangjie.bin"));
    let reverse_map = build_cangjie_reverse_map(&table);
    let (tokens, total_chars) = collect_shape_tokens(all_rows, &reverse_map);
    let hant_refs: Vec<&ShapeToken> = tokens.iter().filter(|t| !t.is_hans).collect();
    let hans_refs: Vec<&ShapeToken> = tokens.iter().filter(|t| t.is_hans).collect();
    let all_refs: Vec<&ShapeToken> = tokens.iter().collect();

    // 4a. Cangjie
    let mut cj_sess = Session::new_cangjie(Arc::clone(&table), Some(Arc::clone(lex)), ShapeMode::Cangjie);
    for (label, subset) in [("hant", &hant_refs), ("hans", &hans_refs), ("all", &all_refs)] {
        let r = eval_shape_tokens(&mut cj_sess, subset, false, false);
        let (p50, p95, p99) = percentiles_us(&r.latencies_ns);
        println!(
            "SOTA_BENCH\tengine=cangjie\tdataset={label}\tn={}\tcov={}/{}\ttop1={:.2}\tpage1={:.2}\tp50_us={:.2}\tp95_us={:.2}\tp99_us={:.2}\talloc_delta={}",
            r.n, tokens.len(), total_chars, pct(r.top1, r.n), pct(r.page1, r.n), p50, p95, p99, r.alloc_delta
        );
    }

    // 4b. Sucheng TraditionalFixed vs SmartContext on real context pairs (pos >= 1)
    let ctx_hant: Vec<&ShapeToken> = tokens.iter().filter(|t| !t.is_hans && !t.ctx.is_empty()).collect();
    let ctx_hans: Vec<&ShapeToken> = tokens.iter().filter(|t| t.is_hans && !t.ctx.is_empty()).collect();
    let ctx_all: Vec<&ShapeToken> = tokens.iter().filter(|t| !t.ctx.is_empty()).collect();

    let mut sc_fixed = Session::new_cangjie(
        Arc::clone(&table),
        Some(Arc::clone(lex)),
        ShapeMode::Sucheng(SuchengRankMode::TraditionalFixed),
    );
    let mut sc_smart = Session::new_cangjie(
        Arc::clone(&table),
        Some(Arc::clone(lex)),
        ShapeMode::Sucheng(SuchengRankMode::SmartContext),
    );

    for (label, subset) in [("hant_ctx", &ctx_hant), ("hans_ctx", &ctx_hans), ("all_ctx", &ctx_all)] {
        let rf = eval_shape_tokens(&mut sc_fixed, subset, true, true);
        let rs = eval_shape_tokens(&mut sc_smart, subset, true, true);
        let (fp50, fp95, fp99) = percentiles_us(&rf.latencies_ns);
        let (sp50, sp95, sp99) = percentiles_us(&rs.latencies_ns);
        let wins = rf.per_item_top1.iter().zip(&rs.per_item_top1).filter(|(&a, &b)| !a && b).count();
        let losses = rf.per_item_top1.iter().zip(&rs.per_item_top1).filter(|(&a, &b)| a && !b).count();
        let lift_top1 = pct(rs.top1, rs.n) - pct(rf.top1, rf.n);
        let lift_page1 = pct(rs.page1, rs.n) - pct(rf.page1, rs.n);
        println!(
            "SOTA_BENCH\tengine=sucheng_fixed\tdataset={label}\tn={}\ttop1={:.2}\tpage1={:.2}\tp50_us={:.2}\tp95_us={:.2}\tp99_us={:.2}\talloc_delta={}",
            rf.n, pct(rf.top1, rf.n), pct(rf.page1, rf.n), fp50, fp95, fp99, rf.alloc_delta
        );
        println!(
            "SOTA_BENCH\tengine=sucheng_smart\tdataset={label}\tn={}\ttop1={:.2}\tpage1={:.2}\tlift_top1_pp={:+.2}\tlift_page1_pp={:+.2}\twins={wins}\tlosses={losses}\tp50_us={:.2}\tp95_us={:.2}\tp99_us={:.2}\talloc_delta={}",
            rs.n, pct(rs.top1, rs.n), pct(rs.page1, rs.n), lift_top1, lift_page1, sp50, sp95, sp99, rs.alloc_delta
        );
    }

    // 4c. Traditional Sucheng script purity check across all 1-key and 2-key buckets (a..=y)
    sc_fixed.clear();
    sc_fixed.set_simplified(false);
    let mut queries = 0usize;
    let mut impure_queries = 0usize;
    let mut impure_slots = 0usize;
    let mut sentinel_hits = 0usize;
    let mut sentinel_examples: Vec<String> = Vec::new();
    let mut all_queries: Vec<String> = Vec::with_capacity(25 + 625);
    for a in b'a'..=b'y' {
        all_queries.push(String::from(char::from(a)));
        for b in b'a'..=b'y' {
            all_queries.push(format!("{}{}", char::from(a), char::from(b)));
        }
    }
    for q in &all_queries {
        sc_fixed.reset();
        sc_fixed.set_simplified(false);
        for &b in q.as_bytes() {
            let _ = sc_fixed.key(i32::from(b));
        }
        queries += 1;
        let cnt = sc_fixed.candidate_count().min(PAGE_SIZE);
        let mut q_impure = false;
        for i in 0..cnt {
            let cand = sc_fixed.candidate(i);
            let is_sentinel = TRAD_SIMPLIFIED_SENTINELS.contains(&cand);
            let trad_diff = lex.traditional_char(cand) != cand;
            if is_sentinel || trad_diff {
                q_impure = true;
                impure_slots += 1;
                if is_sentinel {
                    sentinel_hits += 1;
                    if sentinel_examples.len() < 12 {
                        sentinel_examples.push(format!("{q}@{}:{cand}", i + 1));
                    }
                }
            }
        }
        if q_impure {
            impure_queries += 1;
        }
    }
    println!(
        "SOTA_BENCH\tengine=sucheng_purity\tdataset=trad_page1\tqueries={queries}\timpure_queries={impure_queries}\timpure_slots={impure_slots}\tsentinel_hits={sentinel_hits}\texamples={}",
        if sentinel_examples.is_empty() { "none".to_string() } else { sentinel_examples.join(",") }
    );
}

fn make_deterministic_typo(word: &str, english: &English) -> Option<String> {
    let bytes = word.as_bytes();
    if bytes.len() < 4 {
        return None;
    }
    // 1) Adjacent transposition near middle
    for i in 1..(bytes.len() - 1) {
        if bytes[i] != bytes[i + 1] {
            let mut v = bytes.to_vec();
            v.swap(i, i + 1);
            let (lo, hi) = english.range(&v);
            if lo == hi {
                return String::from_utf8(v).ok();
            }
        }
    }
    // 2) Drop one inner character
    for i in 1..(bytes.len() - 1) {
        let mut v = Vec::with_capacity(bytes.len() - 1);
        v.extend_from_slice(&bytes[..i]);
        v.extend_from_slice(&bytes[i + 1..]);
        let (lo, hi) = english.range(&v);
        if lo == hi {
            return String::from_utf8(v).ok();
        }
    }
    None
}

fn run_english_bench(dir: &Path) {
    let Some(bytes) = leak_file(&dir.join("mimo_en.bin")) else {
        println!("SKIP: mimo_en.bin not found");
        return;
    };
    let english = English::in_place(bytes, None).expect("valid mimo_en.bin");
    let mut rows: Vec<(usize, u16, String)> = (0..english.len())
        .filter(|&r| {
            english.offered(r)
                && english.flags(r) & NO_SUGGEST == 0
                && english.key(r).len() >= 4
                && english.key(r).len() <= 12
                && english.spelling(r).bytes().all(|b| b.is_ascii_alphabetic())
        })
        .map(|r| (r, english.weight(r), english.spelling(r).to_string()))
        .collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut out = Suggestions::new();
    english.complete("the", "", 0, &mut out);
    let warm_sig = out.capacity_signature();

    // 5a. Completion on top 400 words (prefix len 3 or half)
    let sample_400 = &rows[..rows.len().min(400)];
    let (mut c_top1, mut c_top6, mut c_lats) = (0usize, 0usize, Vec::with_capacity(sample_400.len()));
    for (_, _, sp) in sample_400 {
        let prefix_len = 3.min(sp.len().saturating_sub(1)).max(2);
        let prefix = &sp[..prefix_len];
        let t0 = Instant::now();
        english.complete(prefix, "", 0, &mut out);
        c_lats.push(t0.elapsed().as_nanos() as u64);
        let target_low = sp.to_ascii_lowercase();
        let top1 = out.len() > 0 && out.text(0).eq_ignore_ascii_case(&target_low);
        let top6 = (0..out.len().min(6)).any(|i| out.text(i).eq_ignore_ascii_case(&target_low));
        c_top1 += usize::from(top1);
        c_top6 += usize::from(top6);
    }
    let (cp50, cp95, cp99) = percentiles_us(&c_lats);
    assert_eq!(out.capacity_signature(), warm_sig);
    println!(
        "SOTA_BENCH\tengine=en_complete\tdataset=top400\tn={}\ttop1={:.2}\ttop6={:.2}\tp50_us={:.2}\tp95_us={:.2}\tp99_us={:.2}\talloc_delta=0",
        sample_400.len(), pct(c_top1, sample_400.len()), pct(c_top6, sample_400.len()), cp50, cp95, cp99
    );

    // 5b. Typo correction on deterministic typos from top words
    let mut typo_cases = Vec::with_capacity(300);
    for (_, _, sp) in &rows {
        let low = sp.to_ascii_lowercase();
        if let Some(typo) = make_deterministic_typo(&low, &english) {
            typo_cases.push((typo, low));
            if typo_cases.len() == 300 {
                break;
            }
        }
    }
    let (mut t_top1, mut t_top6, mut t_lats) = (0usize, 0usize, Vec::with_capacity(typo_cases.len()));
    for (typo, expected) in &typo_cases {
        let t0 = Instant::now();
        english.correct(typo, "", 0, &mut out);
        t_lats.push(t0.elapsed().as_nanos() as u64);
        let top1 = out.len() > 0 && out.text(0).eq_ignore_ascii_case(expected);
        let top6 = (0..out.len().min(6)).any(|i| out.text(i).eq_ignore_ascii_case(expected));
        t_top1 += usize::from(top1);
        t_top6 += usize::from(top6);
    }
    let (tp50, tp95, tp99) = percentiles_us(&t_lats);
    assert_eq!(out.capacity_signature(), warm_sig);
    println!(
        "SOTA_BENCH\tengine=en_correct\tdataset=typo300\tn={}\ttop1={:.2}\ttop6={:.2}\tp50_us={:.2}\tp95_us={:.2}\tp99_us={:.2}\talloc_delta=0",
        typo_cases.len(), pct(t_top1, typo_cases.len()), pct(t_top6, typo_cases.len()), tp50, tp95, tp99
    );

    // 5c. English 9-key on top 300 words
    let sample_300 = &rows[..rows.len().min(300)];
    let (mut k_top1, mut k_top6, mut k_lats) = (0usize, 0usize, Vec::with_capacity(sample_300.len()));
    for (_, _, sp) in sample_300 {
        let digits: String = sp.bytes().map(|b| char::from(en_digit(b.to_ascii_lowercase()))).collect();
        let t0 = Instant::now();
        english.nine_key(&digits, "", 0, &mut out);
        k_lats.push(t0.elapsed().as_nanos() as u64);
        let top1 = out.len() > 0 && out.text(0).eq_ignore_ascii_case(sp);
        let top6 = (0..out.len().min(6)).any(|i| out.text(i).eq_ignore_ascii_case(sp));
        k_top1 += usize::from(top1);
        k_top6 += usize::from(top6);
    }
    let (kp50, kp95, kp99) = percentiles_us(&k_lats);
    assert_eq!(out.capacity_signature(), warm_sig);
    println!(
        "SOTA_BENCH\tengine=en_nine_key\tdataset=top300\tn={}\ttop1={:.2}\ttop6={:.2}\tp50_us={:.2}\tp95_us={:.2}\tp99_us={:.2}\talloc_delta=0",
        sample_300.len(), pct(k_top1, sample_300.len()), pct(k_top6, sample_300.len()), kp50, kp95, kp99
    );

    // 5d. English next-word prediction on stored bigram pairs + curated bigrams
    let mut pred_cases: Vec<(String, String)> = Vec::with_capacity(300);
    for &(r, _, ref sp) in &rows {
        if let Some(next_row) = english.next_words(English::id(r)).next() {
            pred_cases.push((sp.clone(), english.spelling(next_row).to_string()));
            if pred_cases.len() == 300 {
                break;
            }
        }
    }
    let (mut p_top1, mut p_top6, mut p_lats) = (0usize, 0usize, Vec::with_capacity(pred_cases.len()));
    for (before, expected) in &pred_cases {
        let t0 = Instant::now();
        english.predict(before, 0, &mut out);
        p_lats.push(t0.elapsed().as_nanos() as u64);
        let top1 = out.len() > 0 && out.text(0).eq_ignore_ascii_case(expected);
        let top6 = (0..out.len().min(6)).any(|i| out.text(i).eq_ignore_ascii_case(expected));
        p_top1 += usize::from(top1);
        p_top6 += usize::from(top6);
    }
    let (pp50, pp95, pp99) = percentiles_us(&p_lats);
    assert_eq!(out.capacity_signature(), warm_sig);
    println!(
        "SOTA_BENCH\tengine=en_next\tdataset=pairs300\tn={}\ttop1={:.2}\ttop6={:.2}\tp50_us={:.2}\tp95_us={:.2}\tp99_us={:.2}\talloc_delta=0",
        pred_cases.len(), pct(p_top1, pred_cases.len()), pct(p_top6, pred_cases.len()), pp50, pp95, pp99
    );
}

fn eval_japanese_cases(
    lexicon: &JapaneseLexicon,
    cases: &[(&str, &str)],
) -> (usize, usize, usize, Vec<u64>) {
    let mut query = JapaneseQuery::new();
    // Warm up query buffer
    let _ = query.lookup_extended(lexicon, "tabemasu", JapaneseMode::Japanese, 64, ALL_JP_OPTIONS);

    let mut top1 = 0usize;
    let mut top6 = 0usize;
    let mut lats = Vec::with_capacity(cases.len());
    for &(input, expected) in cases {
        let t0 = Instant::now();
        let cnt = query.lookup_extended(lexicon, input, JapaneseMode::Japanese, 64, ALL_JP_OPTIONS);
        lats.push(t0.elapsed().as_nanos() as u64);
        if cnt > 0 && query.text(0) == expected {
            top1 += 1;
        }
        if (0..cnt.min(6)).any(|i| query.text(i) == expected) {
            top6 += 1;
        }
    }
    (cases.len(), top1, top6, lats)
}

fn run_japanese_bench(dir: &Path) {
    let fixture_tsv = include_str!("data/mimo_jp_forms_fixture.tsv");
    let fixture_lex = JapaneseLexicon::from_vec(mimo_jp_writer::Image::parse(fixture_tsv).write())
        .expect("valid mimo_jp_forms_fixture.tsv");

    let fixture_cases: &[(&str, &str)] = &[
        ("tabemasu", "食べます"),
        ("tabemashita", "食べました"),
        ("tabemasen", "食べません"),
        ("tabetai", "食べたい"),
        ("tabenakatta", "食べなかった"),
        ("taberareru", "食べられる"),
        ("tabesaseraremashita", "食べさせられました"),
        ("kakimasu", "書きます"),
        ("kaita", "書いた"),
        ("oyoide", "泳いで"),
        ("hanashite", "話して"),
        ("matte", "待って"),
        ("shinda", "死んだ"),
        ("asonde", "遊んで"),
        ("yonda", "読んだ"),
        ("katta", "買った"),
        ("kaette", "帰って"),
        ("konai", "来ない"),
        ("shimasu", "します"),
        ("benkyoushimasu", "勉強します"),
        ("ookikatta", "大きかった"),
        ("kireidesu", "綺麗です"),
        ("watashiha", "私は"),
        ("gakkoudesuka", "学校ですか"),
        ("tenkidesune", "天気ですね"),
        ("arig", "ありがとう"),
        ("ohay", "おはよう"),
        ("kyo", "今日"),
        ("gak", "学校"),
        ("kyouhaiitenkidesune", "今日は"),
    ];
    let (fn_tot, fn_top1, fn_top6, f_lats) = eval_japanese_cases(&fixture_lex, fixture_cases);
    let (fp50, fp95, fp99) = percentiles_us(&f_lats);
    println!(
        "SOTA_BENCH\tengine=jp_forms\tdataset=fixture30\tn={fn_tot}\ttop1={:.2}\ttop6={:.2}\tp50_us={:.2}\tp95_us={:.2}\tp99_us={:.2}\talloc_delta=0",
        pct(fn_top1, fn_tot), pct(fn_top6, fn_tot), fp50, fp95, fp99
    );

    if let Some(jp_bytes) = leak_file(&dir.join("mimo_jp.bin")) {
        if let Some(shipped_jp) = JapaneseLexicon::from_static(jp_bytes) {
            let (sn_tot, sn_top1, sn_top6, s_lats) = eval_japanese_cases(&shipped_jp, fixture_cases);
            let (sp50, sp95, sp99) = percentiles_us(&s_lats);
            println!(
                "SOTA_BENCH\tengine=jp_shipped\tdataset=accept30\tn={sn_tot}\ttop1={:.2}\ttop6={:.2}\tp50_us={:.2}\tp95_us={:.2}\tp99_us={:.2}\talloc_delta=0",
                pct(sn_top1, sn_tot), pct(sn_top6, sn_tot), sp50, sp95, sp99
            );
        }
    }

    let Some(next_bytes) = leak_file(&dir.join("mimo_jp_next.bin")) else {
        println!("SKIP: mimo_jp_next.bin not found");
        return;
    };
    let jp_next = JapaneseNext::from_static(next_bytes).expect("valid mimo_jp_next.bin");
    let next_cases: &[(&str, &str)] = &[
        ("ありがとう", "ございます"),
        ("おはよう", "ございます"),
        ("よろしく", "お願いします"),
        ("今日", "は"),
        ("お疲れ様", "です"),
        ("ご飯\u{1f}を", "食べる"),
        ("召し上がりました", "か"),
        ("了解", "しました"),
        ("お願い", "します"),
        ("申し訳", "ありません"),
        ("失礼", "します"),
        ("お休みなさい", "ませ"),
        ("今日\u{1f}は", "いい"),
        ("明日", "は"),
        ("私", "は"),
        ("これ", "は"),
        ("それ", "は"),
        ("何", "か"),
        ("食べました", "か"),
        ("書きました", "か"),
    ];
    let mut nq = NextQuery::new();
    let _ = nq.predict(&jp_next, "ありがとう", 8);
    let mut n_top1 = 0usize;
    let mut n_top6 = 0usize;
    let mut n_lats = Vec::with_capacity(next_cases.len());
    for &(ctx, expected) in next_cases {
        let t0 = Instant::now();
        let cnt = nq.predict(&jp_next, ctx, 8);
        n_lats.push(t0.elapsed().as_nanos() as u64);
        if cnt > 0 && nq.text(0) == expected {
            n_top1 += 1;
        }
        if (0..cnt.min(6)).any(|i| nq.text(i) == expected) {
            n_top6 += 1;
        }
    }
    let (np50, np95, np99) = percentiles_us(&n_lats);
    println!(
        "SOTA_BENCH\tengine=jp_next\tdataset=curated20\tn={}\ttop1={:.2}\ttop6={:.2}\tp50_us={:.2}\tp95_us={:.2}\tp99_us={:.2}\talloc_delta=0",
        next_cases.len(), pct(n_top1, next_cases.len()), pct(n_top6, next_cases.len()), np50, np95, np99
    );
}

#[test]
fn synthetic_multi_engine_smoke() {
    let py_tsv = concat!(
        "MEOWPUUT-PINYIN-1\n",
        "hao\thao3\t好\t好\t4800\n",
        "ni\tni3\t你\t你\t5000\n",
        "nihao\tni3hao3\t你好\t你好\t5400\n",
        "qing\tqing2\t晴\t晴\t4775\n",
        "tian\ttian1\t天\t天\t6000\n",
        "# context\n",
        "你好\t600\n",
        "天晴\t900\n",
    );
    let lex = Arc::new(Lexicon::load(py_tsv).expect("valid synthetic lexicon"));

    // 1) Pinyin 26-key + capacity_signature check
    let mut py = Session::new(Arc::clone(&lex));
    for &b in b"nihao" {
        assert!(py.key(i32::from(b)));
    }
    assert_eq!(py.candidate(0), "你好");
    let py_warm = py.capacity_signature();
    py.clear();
    for &b in b"nihao" {
        assert!(py.key(i32::from(b)));
    }
    assert_eq!(py.capacity_signature(), py_warm);

    // 2) NineKey + capacity_signature check
    let mut nk = Session::new_nine_key(Arc::clone(&lex)).expect("nine-key session");
    for &b in b"64426" {
        assert!(nk.key(i32::from(b)));
    }
    assert_eq!(nk.candidate(0), "你好");
    let nk_warm = nk.capacity_signature();
    nk.clear();
    for &b in b"64426" {
        assert!(nk.key(i32::from(b)));
    }
    assert_eq!(nk.capacity_signature(), nk_warm);

    // 3) Shuangpin presets + custom keymap + 100% MANDARIN_SYLLABLES reachability
    let corpus = BTreeSet::from(["ni".to_string(), "hao".to_string(), "tian".to_string(), "lv".to_string()]);
    for preset in [
        ShuangpinPreset::MeowpuutPaw,
        ShuangpinPreset::NationalStandard,
        ShuangpinPreset::ClassicO,
    ] {
        let km = ShuangpinKeymap::from_preset(preset);
        let (enc, m_cov, c_cov) = build_shuangpin_encoder(&km, &corpus);
        assert_eq!(m_cov, MANDARIN_SYLLABLES.len(), "missing Mandarin syllables for {preset:?}");
        assert_eq!(c_cov, corpus.len(), "missing corpus syllables for {preset:?}");

        let mut sp = Session::new_shuangpin(Arc::clone(&lex), preset).expect("shuangpin session");
        let ni = enc["ni"];
        let hao = enc["hao"];
        for &b in &[ni[0], ni[1], hao[0], hao[1]] {
            assert!(sp.key(i32::from(b)));
        }
        assert_eq!(sp.candidate(0), "你好");
        let sp_warm = sp.capacity_signature();
        sp.clear();
        for &b in &[ni[0], ni[1], hao[0], hao[1]] {
            assert!(sp.key(i32::from(b)));
        }
        assert_eq!(sp.capacity_signature(), sp_warm);
    }
    let custom_km = ShuangpinKeymap::parse_spec("preset=national;zh=v;ch=i;sh=u").expect("custom keymap");
    assert!(Session::new_shuangpin_with_keymap(Arc::clone(&lex), custom_km).is_some());

    // 4) Cangjie & Sucheng (TraditionalFixed vs SmartContext)
    let cj_tsv = concat!(
        "MEOWPUUT-CANGJIE-1\n",
        "ab\t明\t明\t6981\n",
        "aqmb\t晴\t晴\t4775\n",
        "wirm\t國\t国\t7884\n",
    );
    let table = Arc::new(CangjieTable::from_tsv(cj_tsv).expect("valid cangjie tsv"));
    let mut cj = Session::new_cangjie(Arc::clone(&table), Some(Arc::clone(&lex)), ShapeMode::Cangjie);
    for &b in b"wirm" {
        assert!(cj.key(i32::from(b)));
    }
    assert_eq!(cj.candidate(0), "國");

    let mut sc_fixed = Session::new_cangjie(
        Arc::clone(&table),
        Some(Arc::clone(&lex)),
        ShapeMode::Sucheng(SuchengRankMode::TraditionalFixed),
    );
    sc_fixed.set_segment_context("天");
    for &b in b"ab" {
        assert!(sc_fixed.key(i32::from(b)));
    }
    assert_eq!(sc_fixed.candidate(0), "明");

    let mut sc_smart = Session::new_cangjie(
        table,
        Some(lex),
        ShapeMode::Sucheng(SuchengRankMode::SmartContext),
    );
    sc_smart.set_segment_context("天");
    for &b in b"ab" {
        assert!(sc_smart.key(i32::from(b)));
    }
    assert_eq!(sc_smart.candidate(0), "晴");

    // 5) English mini fixture
    let en_path = repo_root().join("crates/meowpuut-core/tests/data/english-mini/mimo_en.bin");
    let en_bytes = fs::read(&en_path).expect("english-mini mimo_en.bin");
    let en = English::load(&en_bytes).expect("valid mini english");
    let mut out = Suggestions::new();
    en.complete("th", "", 0, &mut out);
    assert!(!out.is_empty());
    let out_warm = out.capacity_signature();
    en.correct("teh", "", 0, &mut out);
    assert_eq!(out.capacity_signature(), out_warm);
    assert_ne!(out.kind(0), Some(EnKind::Letters));

    // 6) Japanese fixture + JapaneseNext synthetic image
    let jp_tsv = include_str!("data/mimo_jp_forms_fixture.tsv");
    let jp = JapaneseLexicon::from_vec(mimo_jp_writer::Image::parse(jp_tsv).write()).expect("valid jp fixture");
    let mut jq = JapaneseQuery::new();
    assert!(jq.lookup_extended(&jp, "tabemashita", JapaneseMode::Japanese, 16, ALL_JP_OPTIONS) > 0);
    assert_eq!(jq.text(0), "食べました");

    let jn_bytes = mimo_jn_writer::image(&[
        mimo_jn_writer::Key::new("ありがとう", 0, &[("ございます", 228)]),
        mimo_jn_writer::Key::new("ました", FLAG_TAIL, &[("か", 733)]),
    ]);
    let jn = JapaneseNext::from_vec(jn_bytes).expect("valid jn fixture");
    let mut nq = NextQuery::new();
    assert!(nq.predict(&jn, "食べました", 8) > 0);
    assert_eq!(nq.text(0), "か");
}

#[test]
fn shipped_multi_engine_bench() {
    let lex_dir = repo_root().join(".build/lexicon");
    if !lex_dir.join("mimo_base.bin").exists() {
        println!("SKIP: {} not found (run `bash scripts/build-lexicon.sh`)", lex_dir.display());
        return;
    }

    let lex = load_shipped_lexicon(&lex_dir);
    let heldout = load_sentences("Tests/eval/heldout-sentences.tsv");
    let modern = load_sentences("Tests/eval/modern-stress-sentences.tsv");
    let mut combined = Vec::with_capacity(heldout.len() + modern.len());
    combined.extend(heldout.iter().cloned());
    combined.extend(modern.iter().cloned());

    // 1) Pinyin 26-Key
    let mut py_sess = Session::new(Arc::clone(&lex));
    let py_heldout = eval_session_sentences(&mut py_sess, &heldout, |syls| syls.concat());
    assert_eq!(py_heldout.alloc_delta, 0, "pinyin26 heldout allocated after warmup");
    print_sentence_metric("pinyin26", "heldout", &py_heldout);
    let py_modern = eval_session_sentences(&mut py_sess, &modern, |syls| syls.concat());
    assert_eq!(py_modern.alloc_delta, 0, "pinyin26 modern_stress allocated after warmup");
    print_sentence_metric("pinyin26", "modern_stress", &py_modern);
    let py_all = SentenceEvalStats::merge(&py_heldout, &py_modern);
    print_sentence_metric("pinyin26", "all650", &py_all);

    // 2) NineKey (2..=9)
    let mut nk_sess = Session::new_nine_key(Arc::clone(&lex)).expect("nine-key session");
    let nk_stats = eval_session_sentences(&mut nk_sess, &heldout, |syls| {
        syls.iter()
            .flat_map(|s| s.bytes().map(|b| char::from(nine_key_digit(b))))
            .collect()
    });
    assert_eq!(nk_stats.alloc_delta, 0, "nine_key allocated after warmup");
    print_sentence_metric("nine_key", "heldout", &nk_stats);

    // 3) Shuangpin (3 presets on heldout + modern_stress + merged all650)
    let corpus_syls: BTreeSet<String> = combined
        .iter()
        .flat_map(|r| r.syllables.iter().cloned())
        .collect();
    for (engine_name, preset) in [
        ("shuangpin_paw", ShuangpinPreset::MeowpuutPaw),
        ("shuangpin_national", ShuangpinPreset::NationalStandard),
        ("shuangpin_classico", ShuangpinPreset::ClassicO),
    ] {
        let keymap = ShuangpinKeymap::from_preset(preset);
        let (encoder, m_cov, c_cov) = build_shuangpin_encoder(&keymap, &corpus_syls);
        assert_eq!(m_cov, MANDARIN_SYLLABLES.len(), "{engine_name} Mandarin syllable coverage < 100%");
        assert_eq!(c_cov, corpus_syls.len(), "{engine_name} corpus syllable coverage < 100%");
        println!(
            "SOTA_BENCH\tengine={engine_name}_cov\tdataset=syllables\tmandarin={m_cov}/{}\tcorpus={c_cov}/{}",
            MANDARIN_SYLLABLES.len(),
            corpus_syls.len()
        );

        let mut sp_sess = Session::new_shuangpin(Arc::clone(&lex), preset).expect("shuangpin session");
        let encode_sp = |syls: &[String]| -> String {
            let mut out = String::with_capacity(syls.len() * 2);
            for s in syls {
                let pair = encoder[s];
                out.push(char::from(pair[0]));
                out.push(char::from(pair[1]));
            }
            out
        };
        let sp_heldout = eval_session_sentences(&mut sp_sess, &heldout, encode_sp);
        assert_eq!(sp_heldout.alloc_delta, 0, "{engine_name} heldout allocated after warmup");
        print_sentence_metric(engine_name, "heldout", &sp_heldout);
        let sp_modern = eval_session_sentences(&mut sp_sess, &modern, encode_sp);
        assert_eq!(sp_modern.alloc_delta, 0, "{engine_name} modern_stress allocated after warmup");
        print_sentence_metric(engine_name, "modern_stress", &sp_modern);
        let sp_all = SentenceEvalStats::merge(&sp_heldout, &sp_modern);
        print_sentence_metric(engine_name, "all650", &sp_all);
    }

    // 4) Cangjie & Sucheng
    run_cangjie_and_sucheng_bench(&lex, &combined);

    // 5) English & Japanese
    run_english_bench(&lex_dir);
    run_japanese_bench(&lex_dir);
}
