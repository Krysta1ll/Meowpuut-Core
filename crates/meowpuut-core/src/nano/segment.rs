#![forbid(unsafe_code)]
//! Deterministic Continuous Pinyin, Zhuyin, Jianpin, and Spatial-Typo DAG Segmenter.
//!
//! Converts raw unsegmented user keystrokes (`nihaoshijie`, `xi'an`, `ni3hao3`, `su3cl3`,
//! `woxhn`, `jtqkdy`, `zhegebug`, `nangul`, `shijiabugou`) into structured token paths
//! consumable directly by the `MeowNano` neural beam decoder.

use super::tables::NanoTables;
use crate::reading::TONES;

/// Letters of the longest Pinyin syllable (`zhuang`).
pub(super) const MAX_SYLLABLE_LETTERS: usize = 6;

/// One parsed unit in a segmented input sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegUnit {
    /// Normalized syllable/initial/ASCII token (e.g. `"ni"`, `"h"`, `"bug"`, `"raamen"`).
    pub token: String,
    /// Optional tone constraint (`1..=5`, or `0` for untoned).
    pub tone: u8,
    /// Byte span `[start..end)` inside the original raw input string.
    pub byte_start: usize,
    pub byte_end: usize,
    /// Whether this unit is a bare initial / incomplete prefix (not a full Pinyin syllable).
    pub is_initial: bool,
    /// The Zhuyin key of a bare first symbol, 0 for anything else. It says more than its Pinyin `token`: ㄗ is not
    /// ㄓ though both start with `z`, and ㄢ is a first symbol of 安 though `an` is a whole syllable.
    pub symbol: u8,
    /// Penalty applied when generated via typo or fuzzy-pinyin recovery (0.0 for exact).
    pub typo_cost_x10: i16,
}

impl SegUnit {
    /// Whether this bare initial or first symbol begins `syllable`.
    #[inline]
    pub fn begins(&self, tables: &NanoTables, syllable: &str) -> bool {
        if self.symbol != 0 {
            tables.zhuyin.first_key(syllable) == Some(self.symbol)
        } else {
            syllable.starts_with(self.token.as_str())
        }
    }
}

/// `raw` read as nothing but first symbols (ㄗㄕ as 早上), or `None` when it has a tone: then it spells syllables.
pub fn segment_zhuyin_first_symbols(tables: &NanoTables, raw: &str) -> Option<Vec<SegUnit>> {
    raw.bytes()
        .enumerate()
        .filter(|(_, key)| *key != b'\'')
        .map(|(at, key)| {
            Some(SegUnit {
                token: tables.zhuyin.init_to_pinyin(key)?.to_owned(),
                tone: 0,
                byte_start: at,
                byte_end: at + 1,
                is_initial: true,
                symbol: key,
                typo_cost_x10: 0,
            })
        })
        .collect()
}

/// Top-K full-coverage syllable segmentations of continuous unsegmented Pinyin (handles `'` & tones `1..5`).
/// Returns up to `max_paths` segmentations ordered by fewest syllables & exact syllable coverage.
pub fn segment_pinyin_paths(
    tables: &NanoTables,
    raw: &str,
    max_paths: usize,
    allow_latin: bool,
    allow_ja: bool,
) -> Vec<Vec<SegUnit>> {
    let bytes = raw.as_bytes();
    let n = bytes.len();
    if n == 0 {
        return Vec::new();
    }

    // Build per-position DP keeping up to `max_paths` best (cost, path) tuples.
    // Cost model: full valid syllable = 10, embedded English/JA word = 14, bare initial = 35.
    let mut dp: Vec<Vec<(u32, Vec<SegUnit>)>> = vec![Vec::new(); n + 1];
    dp[0].push((0, Vec::new()));

    let mut pos = 0usize;
    while pos < n {
        // Skip apostrophe separator cleanly
        if bytes[pos] == b'\'' || bytes[pos] == b' ' {
            let cur = std::mem::take(&mut dp[pos]);
            for (c, path) in cur {
                push_top_k(&mut dp[pos + 1], c, path, max_paths);
            }
            pos += 1;
            continue;
        }
        if dp[pos].is_empty() {
            pos += 1;
            continue;
        }
        let parents = dp[pos].clone();
        let mut found_full = false;

        // 1) Try full valid Pinyin syllables of length 1..=6 (+ optional trailing tone digit 1..5)
        let max_len = 6.min(n - pos);
        for len in (1..=max_len).rev() {
            let slice = &bytes[pos..pos + len];
            if !slice.iter().all(|b| b.is_ascii_alphabetic()) {
                continue;
            }
            let low: String = slice.iter().map(|b| (*b as char).to_ascii_lowercase()).collect();
            if tables.is_valid_syl(&low) {
                let mut end = pos + len;
                let mut tone = 0u8;
                if end < n && (b'1'..=b'5').contains(&bytes[end]) {
                    tone = bytes[end] - b'0';
                    end += 1;
                }
                found_full = true;
                // Slightly prefer longer valid syllables (`xian` vs `xi + an`, both kept in top-K!)
                let step_cost = 10u32.saturating_sub(len.min(4) as u32);
                for (c, path) in &parents {
                    let mut next = path.clone();
                    next.push(SegUnit {
                        token: low.clone(),
                        tone,
                        byte_start: pos,
                        byte_end: end,
                        is_initial: false,
                        symbol: 0,
                        typo_cost_x10: 0,
                    });
                    push_top_k(&mut dp[end], c + step_cost, next, max_paths);
                }
            }
        }

        // 2) Try embedded spaceless English or Japanese token (len 2..=14) when at word boundary
        //    (e.g. `zhegebug`, `qushibuya`, `chiraamen`, `reviewzhefendoc`)
        let max_en = if allow_latin { 14.min(n - pos) } else { 0 };
        for len in (2..=max_en).rev() {
            let slice = &bytes[pos..pos + len];
            if !slice.iter().all(|b| b.is_ascii_alphabetic()) {
                continue;
            }
            let low: String = slice.iter().map(|b| (*b as char).to_ascii_lowercase()).collect();
            if tables.is_valid_syl(&low) {
                continue; // Already handled by Pinyin syllable arc above
            }
            let is_latin = tables.latin_by_key.contains_key(&low);
            let mut is_en = is_latin || tables.en_words.contains_key(&low);
            if is_en && !is_latin {
                // Never let a generic English word (e.g. `women`) hijack a real multi-syllable
                // Chinese PREJT word (`wo men` -> 我們) inside an unfinished Pinyin sentence!
                let sp = segment_pinyin_strict(tables, &low, 1);
                if let Some(p0) = sp.first() {
                    if p0.len() >= 2 && p0.len() <= tables.prejt.max_len {
                        let mut key = String::with_capacity(low.len() + p0.len());
                        for (k, u) in p0.iter().enumerate() {
                            if k > 0 { key.push(' '); }
                            key.push_str(&u.token);
                        }
                        let mut pbuf = Vec::new();
                        tables.prejt.lookup(false, &key, &mut pbuf);
                        if pbuf.iter().any(|e| e.len as usize == p0.len()) {
                            is_en = false;
                        } else {
                            tables.prejt.lookup(true, &key, &mut pbuf);
                            if pbuf.iter().any(|e| e.len as usize == p0.len()) {
                                is_en = false;
                            }
                        }
                    }
                }
            }
            let is_ja = allow_ja && len >= 4 && tables.ja_entries.contains_key(&low);
            if is_en || is_ja {
                // Guard against generic 2-letter English words (`ox` in `nihaox`, `gm`, `at`) and
                // short 3-letter words (`bad`, `man`) hijacking unfinished Chinese syllables.
                let at_end = pos + len == n;
                if !is_latin && len <= 2 {
                    continue;
                }
                if !at_end && len <= 2 && pos > 0 {
                    continue;
                }
                let step_cost = if len <= 2 && pos > 0 && n > 8 {
                    36
                } else if !is_latin && at_end && pos >= 4 && len == 3 && tables.is_valid_syl(&low[..2]) {
                    34
                } else if is_en && len >= 3 {
                    11
                } else {
                    14
                };
                for (c, path) in &parents {
                    let mut next = path.clone();
                    next.push(SegUnit {
                        token: low.clone(),
                        tone: 0,
                        byte_start: pos,
                        byte_end: pos + len,
                        is_initial: false,
                        symbol: 0,
                        typo_cost_x10: 0,
                    });
                    push_top_k(&mut dp[pos + len], c + step_cost, next, max_paths);
                }
            }
        }

        // 3) Allow bare initials (`zh`/`ch`/`sh` or 1-letter consonant) for mixed full+initial input (`wod`, `woxhn`, `jtqkdy`)
        if !found_full || pos + 1 == n || bytes[pos].is_ascii_alphabetic() {
            let mut try_init = |len: usize, cost: u32| {
                if pos + len <= n && bytes[pos..pos + len].iter().all(|b| b.is_ascii_alphabetic()) {
                    let low: String = bytes[pos..pos + len].iter().map(|b| (*b as char).to_ascii_lowercase()).collect();
                    let mut end = pos + len;
                    let mut tone = 0u8;
                    if end < n && (b'1'..=b'5').contains(&bytes[end]) {
                        tone = bytes[end] - b'0';
                        end += 1;
                    }
                    for (c, path) in &parents {
                        let mut next = path.clone();
                        next.push(SegUnit {
                            token: low.clone(),
                            tone,
                            byte_start: pos,
                            byte_end: end,
                            is_initial: true,
                            symbol: 0,
                            typo_cost_x10: 0,
                        });
                        push_top_k(&mut dp[end], c + cost, next, max_paths);
                    }
                }
            };
            if pos + 2 <= n {
                let two = [bytes[pos].to_ascii_lowercase(), bytes[pos + 1].to_ascii_lowercase()];
                if matches!(&two, b"zh" | b"ch" | b"sh") {
                    try_init(2, 26);
                }
            }
            if bytes[pos].is_ascii_alphabetic() {
                let lc = bytes[pos].to_ascii_lowercase();
                if !matches!(lc, b'i' | b'u' | b'v') {
                    try_init(1, 30);
                }
            }
        }
        pos += 1;
    }

    dp[n].retain(|(_, p)| !p.is_empty());
    dp[n].sort_by_key(|(c, _)| *c);
    let best_c = dp[n].first().map(|(c, _)| *c).unwrap_or(0);
    // Drop drastically worse paths (e.g. `man+g+m` cost 67 vs clean `mang+m` cost 36).
    std::mem::take(&mut dp[n]).into_iter().filter(|(c, _)| *c <= best_c + 16).map(|(_, p)| p).collect()
}

/// Pure full-syllable segmentation (NO bare initials allowed): returns top-K exact full-pinyin paths.
pub fn segment_pinyin_strict(tables: &NanoTables, raw: &str, max_paths: usize) -> Vec<Vec<SegUnit>> {
    let bytes = raw.as_bytes();
    let n = bytes.len();
    if n == 0 {
        return Vec::new();
    }
    let mut dp: Vec<Vec<(u32, Vec<SegUnit>)>> = vec![Vec::new(); n + 1];
    dp[0].push((0, Vec::new()));

    for pos in 0..n {
        if bytes[pos] == b'\'' || bytes[pos] == b' ' {
            let cur = std::mem::take(&mut dp[pos]);
            for (c, path) in cur {
                push_top_k(&mut dp[pos + 1], c, path, max_paths);
            }
            continue;
        }
        if dp[pos].is_empty() {
            continue;
        }
        let parents = dp[pos].clone();
        let max_len = 6.min(n - pos);
        for len in (1..=max_len).rev() {
            let slice = &bytes[pos..pos + len];
            if !slice.iter().all(|b| b.is_ascii_alphabetic()) {
                continue;
            }
            let low: String = slice.iter().map(|b| (*b as char).to_ascii_lowercase()).collect();
            if tables.is_valid_syl(&low) {
                let mut end = pos + len;
                let mut tone = 0u8;
                if end < n && (b'1'..=b'5').contains(&bytes[end]) {
                    tone = bytes[end] - b'0';
                    end += 1;
                }
                let step_cost = 10u32.saturating_sub(len.min(4) as u32);
                for (c, path) in &parents {
                    let mut next = path.clone();
                    next.push(SegUnit {
                        token: low.clone(),
                        tone,
                        byte_start: pos,
                        byte_end: end,
                        is_initial: false,
                        symbol: 0,
                        typo_cost_x10: 0,
                    });
                    push_top_k(&mut dp[end], c + step_cost, next, max_paths);
                }
            }
        }
    }
    dp[n].retain(|(_, p)| !p.is_empty());
    dp[n].sort_by_key(|(c, _)| *c);
    std::mem::take(&mut dp[n]).into_iter().map(|(_, p)| p).collect()
}

/// Parses Da-Chien Zhuyin keystrokes (`su3cl3`, `sc`, `ji3vc`, `rw`) into normalized Pinyin `SegUnit` paths!
pub fn segment_zhuyin_paths(tables: &NanoTables, raw: &str, max_paths: usize) -> Vec<Vec<SegUnit>> {
    let bytes = raw.as_bytes();
    let n = bytes.len();
    if n == 0 {
        return Vec::new();
    }
    let mut dp: Vec<Vec<(u32, Vec<SegUnit>)>> = vec![Vec::new(); n + 1];
    dp[0].push((0, Vec::new()));

    for pos in 0..n {
        if bytes[pos] == b'\'' {
            let cur = std::mem::take(&mut dp[pos]);
            for (c, path) in cur {
                push_top_k(&mut dp[pos + 1], c, path, max_paths);
            }
            continue;
        }
        if dp[pos].is_empty() {
            continue;
        }
        let parents = dp[pos].clone();

        // 1) Full Zhuyin syllable (1..=3 Da-Chien non-tone keys + optional tone key in ` 6347`)
        let max_len = 3.min(n - pos);
        for len in (1..=max_len).rev() {
            let slice = &bytes[pos..pos + len];
            if slice.iter().any(|b| TONES.contains(b) || *b == b'\'') {
                continue;
            }
            let Ok(zstr) = std::str::from_utf8(slice) else { continue };
            if let Some(py) = tables.zhuyin.full_to_pinyin(zstr) {
                let mut end = pos + len;
                let mut tone = 0u8;
                if end < n {
                    if let Some(t_idx) = TONES.iter().position(|&tb| tb == bytes[end]) {
                        tone = (t_idx as u8) + 1; // ' '=1, '6'=2, '3'=3, '4'=4, '7'=5
                        end += 1;
                    }
                }
                let step_cost = 10u32.saturating_sub(len as u32);
                for (c, path) in &parents {
                    let mut next = path.clone();
                    next.push(SegUnit {
                        token: py.to_owned(),
                        tone,
                        byte_start: pos,
                        byte_end: end,
                        is_initial: false,
                        symbol: 0,
                        typo_cost_x10: 0,
                    });
                    push_top_k(&mut dp[end], c + step_cost, next, max_paths);
                }
            }
        }

        // 2) Single first-symbol Zhuyin abbreviation (`sc` -> `n` + `h` -> 你好; `ji3vc` -> `wo3` + `x` + `h`)
        if !TONES.contains(&bytes[pos]) {
            if let Some(pi) = tables.zhuyin.init_to_pinyin(bytes[pos]) {
                let mut end = pos + 1;
                let mut tone = 0u8;
                if end < n {
                    if let Some(t_idx) = TONES.iter().position(|&tb| tb == bytes[end]) {
                        tone = (t_idx as u8) + 1;
                        end += 1;
                    }
                }
                for (c, path) in &parents {
                    let mut next = path.clone();
                    next.push(SegUnit {
                        token: pi.to_owned(),
                        tone,
                        byte_start: pos,
                        byte_end: end,
                        is_initial: true,
                        symbol: bytes[pos],
                        typo_cost_x10: 0,
                    });
                    push_top_k(&mut dp[end], c + 28, next, max_paths);
                }
            }
        }
    }
    dp[n].retain(|(_, p)| !p.is_empty());
    dp[n].sort_by_key(|(c, _)| *c);
    std::mem::take(&mut dp[n]).into_iter().map(|(_, p)| p).collect()
}

/// QWERTY neighbor keys for 1-edit spatial typo recovery (`nangul -> nanguo`, `texiap -> texiao`).
fn qwerty_neighbors(ch: u8) -> &'static [u8] {
    match ch {
        b'q' => b"wa",
        b'w' => b"qeas",
        b'e' => b"wrsd",
        b'r' => b"etdf",
        b't' => b"ryfg",
        b'y' => b"tugh",
        b'u' => b"yihj",
        b'i' => b"uojk",
        b'o' => b"ipkl",
        b'p' => b"ol",
        b'a' => b"qwsz",
        b's' => b"qweadzx",
        b'd' => b"wersfxc",
        b'f' => b"ertdgcv",
        b'g' => b"rtyfhvb",
        b'h' => b"tyugjbn",
        b'j' => b"yuihknm",
        b'k' => b"uiojlm",
        b'l' => b"iopk",
        b'z' => b"asx",
        b'x' => b"asdzc",
        b'c' => b"sdfxv",
        b'v' => b"dfgcb",
        b'b' => b"fghvn",
        b'n' => b"ghjbm",
        b'm' => b"hjkn",
        _ => b"",
    }
}

/// Generates Fuzzy-Pinyin alternatives (`zh<->z`, `ch<->c`, `sh<->s`, `n<->l`, `f<->h`, `r<->l`,
/// `ang<->an`, `eng<->en`, `ing<->in`, `iang<->ian`, `uang<->uan`) for an already-segmented short word.
pub fn generate_fuzzy_paths(tables: &NanoTables, raw: &str, max_out: usize) -> Vec<(i16, Vec<SegUnit>)> {
    let low: String = raw
        .bytes()
        .filter(|b| b.is_ascii_alphabetic() || (b'1'..=b'5').contains(b))
        .map(|b| (b as char).to_ascii_lowercase())
        .collect();
    let n = low.len();
    if n < 2 || n > 16 {
        return Vec::new();
    }
    const FUZZY_PAIRS: &[(&str, &str)] = &[
        ("zh", "z"), ("ch", "c"), ("sh", "s"),
        ("iang", "ian"), ("uang", "uan"),
        ("ang", "an"), ("eng", "en"), ("ing", "in"),
        ("n", "l"), ("f", "h"), ("r", "l"),
    ];
    let mut out: Vec<(i16, Vec<SegUnit>)> = Vec::new();
    let mut seen: Vec<String> = vec![low.clone()];
    for &(a, c) in FUZZY_PAIRS {
        for (src, dst) in [(a, c), (c, a)] {
            let mut start = 0;
            while let Some(pos) = low[start..].find(src) {
                let abs = start + pos;
                let mut cand = String::with_capacity(n + 2);
                cand.push_str(&low[..abs]);
                cand.push_str(dst);
                cand.push_str(&low[abs + src.len()..]);
                if !seen.contains(&cand) {
                    seen.push(cand.clone());
                    let paths = segment_pinyin_strict(tables, &cand, 1);
                    for mut p in paths {
                        if let Some(first) = p.first_mut() { first.byte_start = 0; }
                        if let Some(last) = p.last_mut() {
                            last.byte_end = raw.len();
                            last.typo_cost_x10 = 8;
                        }
                        out.push((8, p));
                        if out.len() >= max_out {
                            return out;
                        }
                    }
                }
                start = abs + 1;
            }
        }
    }
    out
}

/// What a correction makes of the input, the best first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fix {
    /// Of three syllables or more: a word of two is one key away from most input.
    WholeWord,
    HasWord,
    NoWord,
}

/// Generates 1-edit typo valid strict syllable segmentations (`double`, `swap`, `neighbor`, `extra`, `omit`)
/// with a dedicated per-class budget AND PREJT real-word prioritization so no class starves another!
pub fn generate_typo_and_fuzzy_paths(tables: &NanoTables, raw: &str, max_out: usize) -> Vec<(i16, Vec<SegUnit>)> {
    let low: String = raw
        .bytes()
        .filter(|b| b.is_ascii_alphabetic())
        .map(|b| (b as char).to_ascii_lowercase())
        .collect();
    let b = low.as_bytes();
    let n = b.len();
    if n < 2 {
        return Vec::new();
    }
    // Long inputs: edit only from the last syllable of the longest prefix that still parses. A typo sits at or
    // after that point (`xiexienidebang|zhy`, `womenyiqiquchi|fnaba`), and per-class budgets would otherwise be
    // spent on edits at the front. Inputs up to 16 letters keep editing everywhere.
    let starts = parsed_prefix_starts(tables, b);
    let edit_from = if n > 16 { last_parsed_syllable_start(&starts) } else { 0 };
    // Only an edit that can join a prefix and a rest that both split into syllables gives a candidate: the syllables
    // around `b[i..end]`, the letters an edit replaces, start and end within a syllable's length of it. Elsewhere
    // the edited text is not tried, so input that never parses costs no more as it grows.
    let rest = parsed_suffixes(tables, b);
    let may_parse = |i: usize, end: usize| {
        (i.saturating_sub(MAX_SYLLABLE_LETTERS)..=i).any(|j| starts[j] != usize::MAX)
            && (end..=(end + MAX_SYLLABLE_LETTERS).min(n)).any(|j| rest[j])
    };

    let mut raw_cands: Vec<(i16, Fix, Vec<SegUnit>)> = Vec::new();
    let mut seen: Vec<String> = vec![low.clone()];
    let mut prejt_tmp = Vec::new();

    let mut try_cand = |cand: String, cost: i16, bucket_added: &mut usize, cap: usize| {
        if *bucket_added >= cap || seen.contains(&cand) {
            return;
        }
        seen.push(cand.clone());
        let paths = segment_pinyin_strict(tables, &cand, 1);
        for mut p in paths {
            // Check if the full sequence OR any 2-to-4 syllable span is a real PREJT word (e.g. `shi jian` in `shijianbugou`!)
            let mut fix = Fix::NoWord;
            let pl = p.len();
            let mut key_buf = String::with_capacity(32);
            'span_chk: for s in 0..pl {
                for l in (2..=4.min(pl - s)).rev() {
                    key_buf.clear();
                    for k in 0..l {
                        if k > 0 { key_buf.push(' '); }
                        key_buf.push_str(&p[s + k].token);
                    }
                    tables.prejt.lookup(false, &key_buf, &mut prejt_tmp);
                    if !prejt_tmp.is_empty() {
                        fix = if l == pl && l >= 3 { Fix::WholeWord } else { Fix::HasWord };
                        break 'span_chk;
                    }
                }
            }
            if let Some(first) = p.first_mut() { first.byte_start = 0; }
            if let Some(last) = p.last_mut() {
                last.byte_end = raw.len();
                last.typo_cost_x10 = cost;
            }
            raw_cands.push((cost, fix, p));
            *bucket_added += 1;
        }
    };

    // 1) Deduplicate accidental doubled letter (`niihao -> nihao`)
    let mut cnt = 0;
    for i in edit_from..n.saturating_sub(1) {
        if b[i] == b[i + 1] && may_parse(i, i + 1) {
            let mut s = String::with_capacity(n - 1);
            s.push_str(&low[..i]);
            s.push_str(&low[i + 1..]);
            try_cand(s, 4, &mut cnt, 4);
        }
    }

    // 2) Adjacent transposition swap (`nhiao -> nihao`)
    cnt = 0;
    for i in edit_from..n.saturating_sub(1) {
        if b[i] != b[i + 1] && may_parse(i, i + 2) {
            let mut v = b.to_vec();
            v.swap(i, i + 1);
            if let Ok(s) = String::from_utf8(v) {
                try_cand(s, 6, &mut cnt, 6);
            }
        }
    }

    // 3) QWERTY neighbor substitution (`nangul -> nanguo`, `texiap -> texiao`)
    cnt = 0;
    for i in (edit_from..n).filter(|&i| may_parse(i, i + 1)) {
        for &nb in qwerty_neighbors(b[i]) {
            let mut v = b.to_vec();
            v[i] = nb;
            if let Ok(s) = String::from_utf8(v) {
                try_cand(s, 8, &mut cnt, 10);
            }
        }
    }

    // 4) Extra stray key deletion (`nihaox -> nihao`)
    cnt = 0;
    for i in (edit_from..n).filter(|&i| may_parse(i, i + 1)) {
        let mut s = String::with_capacity(n - 1);
        s.push_str(&low[..i]);
        s.push_str(&low[i + 1..]);
        try_cand(s, 10, &mut cnt, 8);
    }

    // 5) Omitted key insertion (`shijiabugou -> shijianbugou`): scan full string for nasal/vowel omissions first!
    const OMIT_PRIORITY: &[u8] = b"ngiaoeu";
    cnt = 0;
    for &ins in OMIT_PRIORITY {
        for i in (edit_from.max(1)..=n).filter(|&i| may_parse(i, i)) {
            let mut s = String::with_capacity(n + 1);
            s.push_str(&low[..i]);
            s.push(ins as char);
            s.push_str(&low[i..]);
            try_cand(s, 11, &mut cnt, 48);
        }
    }
    const OMIT_REST: &[u8] = b"hrszcdlbtmpfjkqwxvy";
    let mut cnt_rest = 0;
    for i in (edit_from.max(1)..=n).filter(|&i| may_parse(i, i)) {
        for &ins in OMIT_REST {
            let mut s = String::with_capacity(n + 1);
            s.push_str(&low[..i]);
            s.push(ins as char);
            s.push_str(&low[i..]);
            try_cand(s, 12, &mut cnt_rest, 16);
        }
    }

    // Corrections that make the whole input one word first, then those with a word in them, keeping at least 2 omit candidates in the final top `max_out`!
    raw_cands.sort_by_key(|(cost, fix, p)| (*fix, *cost, p.len()));
    let mut picked: Vec<(i16, Vec<SegUnit>)> = Vec::with_capacity(max_out);
    let mut omit_picked = 0usize;
    for (cost, fix, p) in &raw_cands {
        if *cost >= 11 && *fix != Fix::NoWord && omit_picked < 2 && picked.len() < max_out {
            picked.push((*cost, p.clone()));
            omit_picked += 1;
        }
    }
    for (cost, _, p) in raw_cands {
        if picked.len() >= max_out {
            break;
        }
        if !picked.iter().any(|(_, ep)| ep == &p) {
            picked.push((cost, p));
        }
    }
    picked
}

/// For each `j`, the smallest start of a final syllable of some full parse of `b[..j]` (`usize::MAX`: no parse).
fn parsed_prefix_starts(tables: &NanoTables, b: &[u8]) -> Vec<usize> {
    let n = b.len();
    let mut starts = vec![usize::MAX; n + 1];
    starts[0] = 0;
    let mut syl = String::with_capacity(MAX_SYLLABLE_LETTERS);
    for i in 0..n {
        if starts[i] == usize::MAX {
            continue;
        }
        for len in 1..=MAX_SYLLABLE_LETTERS.min(n - i) {
            syl.clear();
            syl.extend(b[i..i + len].iter().map(|&c| c as char));
            if tables.is_valid_syl(&syl) {
                starts[i + len] = starts[i + len].min(i);
            }
        }
    }
    starts
}

/// Whether `b[i..]` splits into valid Pinyin syllables, for each `i`.
fn parsed_suffixes(tables: &NanoTables, b: &[u8]) -> Vec<bool> {
    let n = b.len();
    let mut rest = vec![false; n + 1];
    rest[n] = true;
    let mut syl = String::with_capacity(MAX_SYLLABLE_LETTERS);
    for i in (0..n).rev() {
        rest[i] = (1..=MAX_SYLLABLE_LETTERS.min(n - i)).any(|len| {
            rest[i + len] && {
                syl.clear();
                syl.extend(b[i..i + len].iter().map(|&c| c as char));
                tables.is_valid_syl(&syl)
            }
        });
    }
    rest
}

/// Start of the last syllable of the longest parsed prefix (0 if none is).
fn last_parsed_syllable_start(starts: &[usize]) -> usize {
    (1..starts.len()).rev().find(|&j| starts[j] != usize::MAX).map_or(0, |j| starts[j])
}

/// Whether more letters could still make `raw` plain Pinyin: whole syllables, then at most the start of one
/// (`nihap` yes, `yueliangki` no). Input with separators or tone digits counts as Pinyin.
pub fn is_pinyin_prefix(tables: &NanoTables, raw: &str) -> bool {
    let b = raw.as_bytes();
    if !b.iter().all(u8::is_ascii_lowercase) {
        return true;
    }
    let n = b.len();
    let mut reach = vec![false; n + 1];
    reach[0] = true;
    for i in 0..n {
        if !reach[i] {
            continue;
        }
        let rest = &raw[i..];
        let at = tables.valid_syls_sorted.partition_point(|s| s.as_str() < rest);
        if tables.valid_syls_sorted.get(at).is_some_and(|s| s.starts_with(rest)) {
            return true;
        }
        for len in 1..=6.min(n - i) {
            if tables.is_valid_syl(&raw[i..i + len]) {
                reach[i + len] = true;
            }
        }
    }
    reach[n]
}

fn push_top_k(list: &mut Vec<(u32, Vec<SegUnit>)>, cost: u32, path: Vec<SegUnit>, k: usize) {
    if list.iter().any(|(_, existing)| existing.len() == path.len() && existing.iter().zip(&path).all(|(a, b)| a.token == b.token && a.tone == b.tone)) {
        return;
    }
    if list.len() < k {
        list.push((cost, path));
        list.sort_by_key(|(c, _)| *c);
    } else if cost < list[k - 1].0 {
        list[k - 1] = (cost, path);
        list.sort_by_key(|(c, _)| *c);
    }
}
