//! Check F, robustness: seeded random episodes of keyboard operations (syllables, single keys, tones,
//! backspace, escape, enter, paging, candidate choice, commit, script switch, segment context, invalid
//! keys, inputs past the 256-byte limit) on Pinyin, Zhuyin and nine-key sessions. Invariants:
//! no panic; no step slower than `SLOW` (a step past `HANG` stops the run, writing its reproducer);
//! a composition typed only from whole valid syllables always lists candidates; a key followed by
//! backspace leaves input, preedit and candidates exactly as before. The first failing episodes of each
//! failure kind are shrunk to a minimal reproducer (operations removed while the same kind persists).

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use meowpuut_core::{Lexicon, Session, CANDIDATE_LIMIT};

use crate::out::{Report, Severity};

pub const HEADER: &str = "session\tseed\tfailure\tdetail\treproducer";
pub const SLOW: Duration = Duration::from_millis(250);
/// Wall-clock time, so a bound for a step that does not end, not for a slow one: a Pinyin key at 256
/// bytes decodes for ~1 s of CPU and took 4 s on a machine sharing it with five builds.
const HANG: Duration = Duration::from_secs(120);
const EPISODE: usize = 120;
/// Operations replayed per shrink: a step deep in a 256-byte nine-key input decodes for ~0.1 s.
const SHRINK_STEPS: usize = 6000;
const PER_KIND: usize = 3;

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Key(i32),
    /// The keys of one whole syllable, the last one taken back with backspace when `back` (and
    /// compared as `KeyBack`). One operation, so that shrinking never leaves part of a syllable.
    Syllable { keys: String, back: bool },
    Choose(usize),
    Commit,
    Simplified(bool),
    Context(String),
    Clear,
    /// A key, then backspace, comparing the state with the one before the key.
    KeyBack(i32),
    /// Marks that the composition is whole valid syllables from here (`false`: no longer).
    Valid(bool),
}

impl Op {
    fn show(&self) -> String {
        let key = |k: i32| match k {
            0xff08 => "BS".to_owned(),
            0xff0d => "ENTER".to_owned(),
            0xff1b => "ESC".to_owned(),
            0xff55 => "PGUP".to_owned(),
            0xff56 => "PGDN".to_owned(),
            32..=126 => format!("{:?}", char::from(k as u8)),
            _ => format!("#{k}"),
        };
        match self {
            Op::Key(k) => key(*k),
            Op::Syllable { keys, back } => format!("{keys:?}{}", if *back { "+BS" } else { "" }),
            Op::KeyBack(k) => format!("{}+BS", key(*k)),
            Op::Choose(i) => format!("choose({i})"),
            Op::Commit => "commit".into(),
            Op::Simplified(s) => format!("simplified({s})"),
            Op::Context(t) => format!("context({t:?})"),
            Op::Clear => "clear".into(),
            Op::Valid(_) => String::new(),
        }
    }
}

pub fn show(ops: &[Op]) -> String {
    ops.iter().map(Op::show).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

/// xorshift64*: fixed seed, same episodes on every run.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self { Rng(seed.max(1)) }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize { (self.next() % n.max(1) as u64) as usize }
    pub fn chance(&mut self, percent: u64) -> bool { self.next() % 100 < percent }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pinyin,
    Zhuyin,
    NineKey,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self { Kind::Pinyin => "pinyin", Kind::Zhuyin => "zhuyin", Kind::NineKey => "nine-key" }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub kind: &'static str,
    pub detail: String,
    pub at: usize,
}

/// Shared with the hang watchdog: when the current step started (ms since `epoch`, 0 = idle) and the
/// operations of the running episode.
pub struct Watch {
    pub epoch: Instant,
    pub started: AtomicU64,
    pub episode: Mutex<String>,
}

fn snapshot(s: &Session) -> (String, String, Vec<String>) {
    (s.input().to_owned(), s.preedit().to_owned(), (0..s.candidate_count()).map(|i| s.candidate(i).to_owned()).collect())
}

fn session(lexicon: &Arc<Lexicon>, kind: Kind) -> Session {
    match kind {
        Kind::NineKey => Session::new_nine_key(lexicon.clone()).expect("nine-key session on the Pinyin lexicon"),
        _ => Session::new(lexicon.clone()),
    }
}

/// Runs one episode on a fresh session; the first broken invariant, if any.
pub fn run(lexicon: &Arc<Lexicon>, kind: Kind, ops: &[Op], watch: Option<&Watch>, slow: &mut Vec<(Duration, String)>) -> Option<Failure> {
    let mut s = session(lexicon, kind);
    let mut valid = true;
    for (at, op) in ops.iter().enumerate() {
        if let Some(w) = watch {
            w.started.store(w.epoch.elapsed().as_millis() as u64 + 1, Ordering::SeqCst);
        }
        let begun = Instant::now();
        let outcome = catch_unwind(AssertUnwindSafe(|| apply(&mut s, op, &mut valid)));
        let took = begun.elapsed();
        if let Some(w) = watch { w.started.store(0, Ordering::SeqCst); }
        if took > SLOW {
            slow.push((took, show(&ops[..=at])));
        }
        match outcome {
            Err(panic) => {
                let detail = panic.downcast_ref::<String>().cloned()
                    .or_else(|| panic.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                    .unwrap_or_default();
                return Some(Failure { kind: "panic", detail, at });
            }
            Ok(Some(failure)) => return Some(Failure { at, ..failure }),
            Ok(None) => {}
        }
        if let Some(f) = invariants(&s, valid) {
            return Some(Failure { at, ..f });
        }
    }
    None
}

/// Applies one operation; `Some` when the operation itself shows a broken invariant (backspace).
fn apply(s: &mut Session, op: &Op, valid: &mut bool) -> Option<Failure> {
    match op {
        Op::Key(k) => { s.key(*k); }
        Op::Syllable { keys, back } => {
            // The nine-key keyboards lock syllables (upper case, from the syllable bar) only at the
            // start of a composition: one after digits is no keyboard's input.
            if keys.bytes().all(|b| b.is_ascii_uppercase()) && !s.input().bytes().all(|b| b.is_ascii_uppercase() || b == b'\'') {
                *valid = false;
            }
            let (last, rest) = keys.as_bytes().split_last().expect("syllables are not empty");
            for &k in rest { s.key(i32::from(k)); }
            let last = i32::from(*last);
            if *back { return apply(s, &Op::KeyBack(last), valid); }
            s.key(last);
        }
        Op::KeyBack(k) => {
            let before = snapshot(s);
            let handled = s.key(*k);
            let mut expected = before.0.clone();
            expected.push(char::from(*k as u8));
            // Only a key that simply extended the composition can be taken back by backspace.
            if handled && !before.0.is_empty() && s.input() == expected {
                s.key(0xff08);
                let after = snapshot(s);
                if after != before {
                    let detail = if after.0 != before.0 || after.1 != before.1 {
                        format!("input/preedit {:?}/{:?} became {:?}/{:?}", before.0, before.1, after.0, after.1)
                    } else {
                        let i = before.2.iter().zip(&after.2).position(|(a, b)| a != b).unwrap_or(before.2.len().min(after.2.len()));
                        format!("candidates differ from #{} ({} before, {} after): {:?} vs {:?}", i + 1, before.2.len(), after.2.len(),
                            before.2.get(i), after.2.get(i))
                    };
                    return Some(Failure { kind: "backspace", detail, at: 0 });
                }
            }
        }
        Op::Choose(i) => { s.choose(*i); *valid = false; }
        Op::Commit => { s.commit(); }
        Op::Simplified(v) => s.set_simplified(*v),
        Op::Context(t) => s.set_segment_context(t),
        Op::Clear => s.clear(),
        // Not followed by the empty-input reset below: a mark before a random first key would undo itself.
        Op::Valid(v) => { *valid = *v; return None; }
    }
    if s.input().is_empty() {
        *valid = true;
    }
    None
}

fn invariants(s: &Session, valid: bool) -> Option<Failure> {
    let n = s.candidate_count();
    if n > CANDIDATE_LIMIT + 32 {
        return Some(Failure { kind: "too-many", detail: format!("{n} candidates"), at: 0 });
    }
    for i in 0..n {
        let text = s.candidate(i);
        let consumed = s.candidate_consumed(i);
        if text.is_empty() || text.chars().any(char::is_control) || consumed == 0 || consumed > s.input().len() {
            return Some(Failure { kind: "bad-candidate", detail: format!("#{} {text:?} consumes {consumed} of {:?}", i + 1, s.input()), at: 0 });
        }
    }
    if valid && n == 0 && !s.input().is_empty() && s.input().len() < 200 {
        return Some(Failure { kind: "empty", detail: format!("no candidates for valid input {:?}", s.input()), at: 0 });
    }
    None
}

/// Key sequences of whole syllables for the session kind (from the reference readings).
pub struct Alphabet {
    pub syllables: Vec<String>,
    pub keys: Vec<u8>,
    pub tones: Vec<u8>,
}

const INVALID: [i32; 9] = [0, -1, 9, 31, 127, 0x4e00, 0x10_ffff, b'!' as i32, 0xff09];
const CONTEXTS: [&str; 6] = ["", "我們", "今天天氣", "你好", "的", "這是一個超過六十四個位元組的很長很長很長很長很長的上下文句子喔"];

fn generate(rng: &mut Rng, kind: Kind, alphabet: &Alphabet) -> Vec<Op> {
    let mut ops = Vec::with_capacity(EPISODE + 64);
    while ops.len() < EPISODE {
        let roll = rng.below(100);
        match roll {
            0..=49 => {
                let syllable = &alphabet.syllables[rng.below(alphabet.syllables.len())];
                let keys = if kind == Kind::NineKey && rng.chance(20) { syllable.to_ascii_uppercase() } else { syllable.clone() };
                ops.push(Op::Syllable { keys, back: rng.chance(25) });
            }
            50..=57 => {
                let k = alphabet.keys[rng.below(alphabet.keys.len())];
                ops.push(Op::Valid(false));
                ops.push(if rng.chance(50) { Op::KeyBack(i32::from(k)) } else { Op::Key(i32::from(k)) });
            }
            58..=61 if !alphabet.tones.is_empty() => {
                ops.push(Op::Valid(false));
                ops.push(Op::Key(i32::from(alphabet.tones[rng.below(alphabet.tones.len())])));
            }
            62..=67 => { ops.push(Op::Valid(false)); ops.push(Op::Key(0xff08)); }
            68..=70 => ops.push(Op::Key(INVALID[rng.below(INVALID.len())])),
            71..=74 => ops.push(Op::Key([0xff1b, 0xff0d, 0xff55, 0xff56][rng.below(4)])),
            75..=82 => ops.push(Op::Choose(rng.below(20))),
            83..=85 => ops.push(Op::Commit),
            86..=88 => ops.push(Op::Simplified(rng.chance(50))),
            89..=91 => ops.push(Op::Context(CONTEXTS[rng.below(CONTEXTS.len())].to_owned())),
            92..=93 => ops.push(Op::Clear),
            94 => {
                // Past the input limit: whole syllables until > 256 bytes.
                let mut typed = 0;
                while typed < 300 {
                    let syllable = &alphabet.syllables[rng.below(alphabet.syllables.len())];
                    typed += syllable.len();
                    ops.push(Op::Syllable { keys: syllable.clone(), back: false });
                }
            }
            _ => {
                let k = alphabet.keys[rng.below(alphabet.keys.len())];
                ops.push(Op::Valid(false));
                ops.push(Op::Key(i32::from(k)));
            }
        }
    }
    ops
}

/// Removes runs of operations while the same failure kind persists, halves first, then quarters and
/// so on down to single operations (bounded by operations replayed). Removing one at a time from the end
/// replayed ~100 keys per try, each a full decode of up to 256 bytes: minutes per nine-key failure.
/// Validity marks stay: without the mark before a random key, the key counted as a valid syllable
/// and the reproducer showed a failure the episode never had (nine-key `I`: "no candidates").
fn shrink(lexicon: &Arc<Lexicon>, kind: Kind, ops: &[Op], failure: &Failure) -> Vec<Op> {
    let mut best: Vec<Op> = ops[..=failure.at].to_vec();
    let mut replayed = 0;
    let mut chunk = best.len().div_ceil(2);
    while chunk > 0 && replayed < SHRINK_STEPS {
        let mut start = 0;
        while start < best.len() && best.len() > 1 && replayed < SHRINK_STEPS {
            let end = (start + chunk).min(best.len());
            if best[start..end].iter().all(|op| matches!(op, Op::Valid(_))) {
                start += chunk;
                continue;
            }
            let mut trial: Vec<Op> = best[..start].to_vec();
            trial.extend(best[start..end].iter().filter(|op| matches!(op, Op::Valid(_))).cloned());
            trial.extend_from_slice(&best[end..]);
            replayed += trial.len();
            match run(lexicon, kind, &trial, None, &mut Vec::new()) {
                Some(f) if f.kind == failure.kind => {
                    trial.truncate(f.at + 1);
                    best = trial;
                }
                _ => start += chunk,
            }
        }
        chunk /= 2;
    }
    best
}

/// `f` over `items` on `workers` threads (item i on worker i mod workers); results in item order.
fn on_all_cores<T: Sync, R: Send>(items: &[T], workers: usize, f: impl Fn(usize, &T) -> R + Sync) -> Vec<R> {
    let f = &f;
    let mut out: Vec<(usize, R)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers).map(|w| scope.spawn(move || {
            (w..items.len()).step_by(workers).map(|i| (i, f(w, &items[i]))).collect::<Vec<_>>()
        })).collect();
        handles.into_iter().flat_map(|h| h.join().expect("fuzz worker")).collect()
    });
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, r)| r).collect()
}

/// Runs `episodes` seeded episodes per session kind and records failures with minimal reproducers.
/// Episodes are generated in order from the seed and run on all cores (each on its own session), then
/// judged in episode order, so findings do not depend on scheduling; step times (`F.slow`) do.
pub fn check_f(
    sessions: &[(Kind, Arc<Lexicon>, Alphabet)],
    seed: u64,
    episodes: usize,
    out_dir: &std::path::Path,
    report: &mut Report,
) {
    report.declare("F", HEADER);
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(episodes.max(1));
    let epoch = Instant::now();
    let watches: Arc<Vec<Watch>> = Arc::new((0..workers)
        .map(|_| Watch { epoch, started: AtomicU64::new(0), episode: Mutex::new(String::new()) })
        .collect());
    let hang_file = out_dir.join("F-hang.txt");
    {
        let watches = watches.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(200));
            for watch in watches.iter() {
                let started = watch.started.load(Ordering::SeqCst);
                if started > 0 && watch.epoch.elapsed().as_millis() as u64 > started - 1 + HANG.as_millis() as u64 {
                    let episode = watch.episode.lock().map(|e| e.clone()).unwrap_or_default();
                    let _ = std::fs::write(&hang_file, format!("step over {HANG:?}; episode:\n{episode}\n"));
                    eprintln!("F: a step ran over {HANG:?}; reproducer in {}", hang_file.display());
                    std::process::exit(3);
                }
            }
        });
    }
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut steps = 0usize;
    let started = Instant::now();
    for (kind, lexicon, alphabet) in sessions {
        let mut rng = Rng::new(seed ^ (*kind as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let all: Vec<Vec<Op>> = (0..episodes).map(|_| generate(&mut rng, *kind, alphabet)).collect();
        steps += all.iter().map(Vec::len).sum::<usize>();
        let mut per_kind: std::collections::BTreeMap<&'static str, usize> = Default::default();
        let mut slow_seen = 0usize;
        let kind_started = Instant::now();
        let outcomes = on_all_cores(&all, workers, |w, ops| {
            let watch = &watches[w];
            *watch.episode.lock().unwrap() = show(ops);
            let mut slow = Vec::new();
            let failure = run(lexicon, *kind, ops, Some(watch), &mut slow);
            (failure, slow)
        });
        let mut picked: Vec<(&[Op], Failure)> = Vec::new();
        for (ops, (failure, slow)) in all.iter().zip(outcomes) {
            for (took, ops) in slow {
                slow_seen += 1;
                if slow_seen <= PER_KIND {
                    report.add("F", Severity::S2, "F.slow", vec![
                        kind.name().into(), seed.to_string(), "slow".into(), format!("{} ms", took.as_millis()), ops,
                    ]);
                }
            }
            let Some(failure) = failure else { continue };
            let n = per_kind.entry(failure.kind).or_default();
            *n += 1;
            if *n <= PER_KIND { picked.push((ops, failure)); }
        }
        let shrink_started = Instant::now();
        let shrunk = on_all_cores(&picked, workers, |_, (ops, failure)| {
            let minimal = shrink(lexicon, *kind, ops, failure);
            let detail = run(lexicon, *kind, &minimal, None, &mut Vec::new()).map_or(failure.detail.clone(), |f| f.detail);
            (minimal, detail)
        });
        let shrinking = shrink_started.elapsed();
        for ((_, failure), (minimal, detail)) in picked.iter().zip(shrunk) {
            let severity = match failure.kind { "panic" | "empty" | "bad-candidate" | "too-many" => Severity::S1, _ => Severity::S2 };
            report.add("F", severity, match failure.kind {
                "panic" => "F.panic", "empty" => "F.empty", "backspace" => "F.backspace", "too-many" => "F.too-many", _ => "F.bad-candidate",
            }, vec![kind.name().into(), seed.to_string(), failure.kind.into(), detail, show(&minimal)]);
        }
        report.numbers.insert(format!("F.slow.{}", kind.name()), slow_seen as f64);
        report.numbers.insert(format!("F.seconds.{}", kind.name()), kind_started.elapsed().as_secs_f64());
        report.numbers.insert(format!("F.seconds_shrinking.{}", kind.name()), shrinking.as_secs_f64());
        for (k, n) in per_kind {
            report.numbers.insert(format!("F.{k}.{}", kind.name()), n as f64);
        }
    }
    std::panic::set_hook(previous_hook);
    report.numbers.insert("F.steps".into(), steps as f64);
    report.numbers.insert("F.seconds".into(), started.elapsed().as_secs_f64());
}
