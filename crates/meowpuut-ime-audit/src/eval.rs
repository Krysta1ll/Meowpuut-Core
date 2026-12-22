//! `ime-audit eval <lexicon-dir> <items.tsv> <out.tsv>`: the held-out evaluation (`.resume/ime/EVAL.md`,
//! scripts/ime-eval.py). Every item is typed key by key into a fresh session opened as the keyboards
//! open it (engine.rs), and the engine's own answer is recorded; scripts/ime-eval.py turns the rows into
//! metrics with bootstrap intervals. Nothing here judges: no thresholds, no pass/fail.
//!
//! Items (written by scripts/ime-eval-build.py, header line first):
//! `id  sentence  set  source  register  script(t|s)  mode(full|nine|zhuyin|abbrev|char|zchar)  text  keys  weight`.
//!
//! Per item, after the last key:
//! - `rank`: 1-based position of `text` in the whole candidate list (0 = not listed);
//! - `greedy`: what a user who always takes the first candidate commits (choose(0) until the input is
//!   used up, at most `MAX_PICKS` picks);
//! - `select_keys`/`selected`: the selection keystrokes of a user who, at each step, takes the listed
//!   candidate that is a prefix of the rest of `text` with the most characters per keystroke, where
//!   candidate i costs `1 + i / PAGE_SIZE` (page-downs plus the tap), ties to the longer one;
//!   `selected` is 1 when that user ends with exactly `text`;
//! - `prefix_rank`: 1-based position of the longest partial candidate (it leaves input composing)
//!   that is a prefix of `text`, the earliest of equal length (0 = none listed);
//! - `key_us`: the wall time of each `Session::key` call (decode + candidate list), comma-separated.

use std::fmt::Write as _;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::Instant;

use meowpuut_core::{Session, PAGE_SIZE};

use crate::engine::Engine;

const MAX_PICKS: usize = 40;

struct Item<'a> {
    cols: Vec<&'a str>,
}

impl<'a> Item<'a> {
    fn mode(&self) -> &str { self.cols[6] }
    fn simplified(&self) -> bool {
        match self.cols[5] {
            "s" => true,
            "t" => false,
            other => panic!("item {}: script {other:?} is not t or s", self.cols[0]),
        }
    }
    fn text(&self) -> &str { self.cols[7] }
    fn keys(&self) -> &str { self.cols[8] }
}

fn session(engine: &Engine, item: &Item) -> Session {
    let mut s = match item.mode() {
        "nine" => Session::new_nine_key(engine.pinyin.clone()).expect("Pinyin lexicon"),
        "full" | "abbrev" | "char" => Session::new(engine.pinyin.clone()),
        "zhuyin" | "zchar" => Session::new(engine.zhuyin.clone()),
        other => panic!("item {}: unknown mode {other:?}", item.cols[0]),
    };
    s.set_simplified(item.simplified());
    s
}

/// Types every key; returns the per-key wall times in microseconds and whether a key was refused.
fn type_timed(s: &mut Session, keys: &str, times: &mut String) -> bool {
    let mut refused = false;
    for (i, key) in keys.bytes().enumerate() {
        let t = Instant::now();
        let ok = s.key(i32::from(key));
        let us = t.elapsed().as_micros();
        if i > 0 {
            times.push(',');
        }
        let _ = write!(times, "{us}");
        refused |= !ok;
    }
    refused
}

fn type_untimed(s: &mut Session, keys: &str) {
    for key in keys.bytes() {
        s.key(i32::from(key));
    }
}

fn greedy(s: &mut Session) -> String {
    let mut out = String::new();
    for _ in 0..MAX_PICKS {
        if s.input().is_empty() || !s.choose(0) {
            break;
        }
        out.push_str(s.committed());
    }
    out
}

/// The selection user (module doc). Returns (selection keystrokes, ended with exactly `text`).
fn select(s: &mut Session, text: &str) -> (usize, bool) {
    let mut done = 0usize;
    let mut keys = 0usize;
    for _ in 0..MAX_PICKS {
        if s.input().is_empty() {
            break;
        }
        let rest = &text[done..];
        let mut best: Option<(usize, usize, usize)> = None; // (index, chars, cost)
        for i in 0..s.candidate_count() {
            let c = s.candidate(i);
            if c.is_empty() || !rest.starts_with(c) {
                continue;
            }
            let chars = c.chars().count();
            let cost = 1 + i / PAGE_SIZE;
            let better = match best {
                None => true,
                // chars/cost compared exactly: chars * best_cost vs best_chars * cost.
                Some((_, bc, bk)) => chars * bk > bc * cost || (chars * bk == bc * cost && chars > bc),
            };
            if better {
                best = Some((i, chars, cost));
            }
        }
        let Some((i, _, cost)) = best else { return (keys, false) };
        let len = s.candidate(i).len();
        keys += cost;
        s.choose(i);
        done += len;
    }
    (keys, s.input().is_empty() && done == text.len())
}

/// The `prefix_rank` column (module doc).
fn prefix_rank(s: &Session, text: &str) -> usize {
    let whole = s.input().len();
    let mut best: Option<(usize, usize)> = None; // (index, chars)
    for i in 0..s.candidate_count() {
        let c = s.candidate(i);
        if c.is_empty() || s.candidate_consumed(i) >= whole || !text.starts_with(c) {
            continue;
        }
        let chars = c.chars().count();
        if best.is_none_or(|(_, bc)| chars > bc) {
            best = Some((i, chars));
        }
    }
    best.map_or(0, |(i, _)| i + 1)
}

fn rss_kb() -> u64 {
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output().expect("ps");
    String::from_utf8_lossy(&out.stdout).trim().parse().expect("ps rss")
}

pub fn run(mut it: impl Iterator<Item = String>) -> std::process::ExitCode {
    let usage = "usage: ime-audit eval <lexicon-dir> <items.tsv> <out.tsv> [--limit N]";
    let dir = it.next().expect(usage);
    let items_path = it.next().expect(usage);
    let out_path = it.next().expect(usage);
    let mut limit = usize::MAX;
    while let Some(a) = it.next() {
        match a.as_str() {
            "--limit" => limit = it.next().expect("--limit N").parse().expect("--limit N"),
            _ => panic!("{usage}"),
        }
    }
    let rss_start = rss_kb();
    let opened = Instant::now();
    let engine = Engine::open(Path::new(&dir));
    let open_ms = opened.elapsed().as_millis();
    let rss_open = rss_kb();
    let raw = fs::read_to_string(&items_path).unwrap_or_else(|e| panic!("{items_path}: {e}"));
    let mut lines = raw.lines();
    let header = lines.next().expect("items.tsv has a header");
    assert!(header.starts_with("id\tsentence\tset\tsource\tregister\tscript\tmode\ttext\tkeys\tweight"), "{items_path}: unexpected header");
    let mut out = BufWriter::new(fs::File::create(&out_path).unwrap_or_else(|e| panic!("{out_path}: {e}")));
    writeln!(out, "# rss_kb start {rss_start} after_open {rss_open} open_ms {open_ms}").unwrap();
    writeln!(out, "id\tsentence\tset\tsource\tregister\tscript\tmode\ttext\tkeys\tweight\trefused\tn\trank\ttop1\tgreedy\tselect_keys\tselected\tprefix_rank\tkey_us").unwrap();
    let started = Instant::now();
    let mut done = 0usize;
    for line in lines.take(limit) {
        let item = Item { cols: line.split('\t').collect() };
        assert_eq!(item.cols.len(), 10, "{items_path}: {line:?}");
        let mut s = session(&engine, &item);
        let mut times = String::new();
        let refused = type_timed(&mut s, item.keys(), &mut times);
        let n = s.candidate_count();
        let rank = (0..n).position(|i| s.candidate(i) == item.text()).map_or(0, |i| i + 1);
        let single = matches!(item.mode(), "char" | "zchar");
        let p_rank = if single { 0 } else { prefix_rank(&s, item.text()) };
        let top1 = if n > 0 { s.candidate(0).to_owned() } else { String::new() };
        let whole = n > 0 && s.candidate_consumed(0) == s.input().len();
        let (greedy_out, select_keys, selected) = if single {
            (top1.clone(), 0, rank > 0)
        } else {
            let greedy_out = if whole { top1.clone() } else {
                let mut b = session(&engine, &item);
                type_untimed(&mut b, item.keys());
                greedy(&mut b)
            };
            let (k, ok) = select(&mut s, item.text());
            (greedy_out, k, ok)
        };
        writeln!(out, "{line}\t{}\t{n}\t{rank}\t{top1}\t{greedy_out}\t{select_keys}\t{}\t{p_rank}\t{times}",
            u8::from(refused), u8::from(selected)).unwrap();
        done += 1;
        if done.is_multiple_of(500) {
            out.flush().unwrap();
            eprintln!("ime-eval: {done} items, {:.0} s", started.elapsed().as_secs_f64());
        }
    }
    writeln!(out, "# rss_kb end {} items {done} seconds {:.1}", rss_kb(), started.elapsed().as_secs_f64()).unwrap();
    out.flush().unwrap();
    std::process::ExitCode::SUCCESS
}
