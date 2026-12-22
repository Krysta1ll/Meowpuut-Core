//! `ime-audit`: drives the input-method engine (`meowpuut_core::Session` over a built lexicon, opened
//! as the keyboards open it) through checks A–H and writes one TSV of findings per check plus
//! `summary.json`. Driven by scripts/ime-audit.py, whose `--gate` judges the findings (the lexicon gate,
//! scripts/check-lexicon.py).
//!
//! ```text
//! ime-audit <lexicon-dir> <refs-dir> <out-dir> --counts counts.tsv [--checks ABCDEFGH]
//!           [--words words.tsv] [--fuzz-episodes N] [--seed N]
//! ```

mod chars;
mod engine;
mod eval;
mod fuzz;
mod keys;
mod modes;
mod out;
mod rank;
mod refs;
mod words;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use engine::{Engine, Scheme, Typist};
use out::{Report, Severity};

struct Args {
    lexicon: PathBuf,
    refs: PathBuf,
    out: PathBuf,
    checks: String,
    words: Option<PathBuf>,
    counts: Option<PathBuf>,
    episodes: usize,
    seed: u64,
}

fn parse_args() -> Args {
    let mut positional = Vec::new();
    let mut args = Args {
        lexicon: PathBuf::new(), refs: PathBuf::new(), out: PathBuf::new(), checks: "ABCDEFGH".into(),
        words: None, counts: None, episodes: 24, seed: 0x6d65_6f77,
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut value = || it.next().unwrap_or_else(|| panic!("{a} needs a value"));
        match a.as_str() {
            "--checks" => args.checks = value(),
            "--words" => args.words = Some(value().into()),
            "--counts" => args.counts = Some(value().into()),
            "--fuzz-episodes" => args.episodes = value().parse().expect("--fuzz-episodes N"),
            "--seed" => args.seed = value().parse().expect("--seed N"),
            _ if a.starts_with("--") => panic!("unknown option {a}"),
            _ => positional.push(PathBuf::from(a)),
        }
    }
    assert_eq!(positional.len(), 3, "usage: ime-audit <lexicon-dir> <refs-dir> <out-dir> [options]");
    args.out = positional.pop().unwrap();
    args.refs = positional.pop().unwrap();
    args.lexicon = positional.pop().unwrap();
    args
}

/// `ime-audit probe <lexicon-dir> <pinyin|zhuyin|nine-key> <hans|hant> <keys>...`: the candidates each
/// key sequence shows (the reproductions in the report).
fn probe(mut it: impl Iterator<Item = String>) -> ExitCode {
    let usage = "usage: ime-audit probe <lexicon-dir> <pinyin|zhuyin|nine-key> <hans|hant> <keys>...";
    let dir = PathBuf::from(it.next().expect(usage));
    let (scheme, script) = (it.next().expect(usage), it.next().expect(usage));
    let engine = Engine::open(&dir);
    let script = match script.as_str() { "hans" => engine::Script::Simplified, "hant" => engine::Script::Traditional, _ => panic!("{usage}") };
    let mut session = match scheme.as_str() {
        "pinyin" => engine.session(Scheme::Pinyin, script),
        "zhuyin" => engine.session(Scheme::Zhuyin, script),
        "nine-key" => {
            let mut s = meowpuut_core::Session::new_nine_key(engine.pinyin.clone()).expect("Pinyin lexicon");
            s.set_simplified(script == engine::Script::Simplified);
            s
        }
        _ => panic!("{usage}"),
    };
    for keys in it {
        let typed = engine::type_keys(&mut session, &keys);
        println!("{keys:?} ({} candidates{}):", typed.candidates.len(), typed.refused.map_or(String::new(), |i| format!(", key {i} refused")));
        for (i, page) in typed.candidates.chunks(7).enumerate() {
            println!("  {:>3}: {}", i * 7 + 1, page.join(" "));
        }
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let mut it = std::env::args().skip(1).peekable();
    if it.peek().is_some_and(|a| a == "probe") {
        it.next();
        return probe(it);
    }
    if it.peek().is_some_and(|a| a == "eval") {
        it.next();
        return eval::run(it);
    }
    let args = parse_args();
    let started = Instant::now();
    let engine = Engine::open(&args.lexicon);
    let refs = refs::Refs::load(&args.refs);
    let mut report = Report::new(&args.out);
    let mut typist = Typist::new(&engine);
    let has = |c: char| args.checks.contains(c);
    let evidence = rank::Evidence::new(&engine, &refs, refs::load_counts(args.counts.as_deref().expect("--counts is required")));
    let timed = |report: &mut Report, name: &str, t: Instant| {
        report.numbers.insert(format!("seconds.{name}"), t.elapsed().as_secs_f64());
    };
    if has('A') || has('D') || has('B') || has('E') {
        let t = Instant::now();
        chars::check_a_d(&refs, &evidence, &chars::ReadingUse::load(&args.lexicon), &mut typist, &mut report);
        timed(&mut report, "A+D", t);
    }
    if has('B') {
        let t = Instant::now();
        rank::check_b(&refs, &evidence, &typist, &mut report);
        timed(&mut report, "B", t);
    }
    if has('E') {
        let t = Instant::now();
        chars::check_e(&refs, &typist, &mut report);
        timed(&mut report, "E", t);
    }
    drop(typist);
    if has('C') {
        let words = refs::load_words(args.words.as_deref().expect("check C needs --words"));
        let t = Instant::now();
        let mut typist = Typist::uncached(&engine);
        words::check_c(&words, &mut typist, &mut report);
        timed(&mut report, "C", t);
    }
    if has('G') {
        let t = Instant::now();
        modes::check_g(&refs, &engine, &mut report);
        timed(&mut report, "G", t);
    }
    if has('H') {
        let t = Instant::now();
        modes::check_h(&refs, &engine, &args.lexicon, &mut report);
        timed(&mut report, "H", t);
    }
    if has('F') {
        let t = Instant::now();
        let sessions = fuzz_sessions(&engine, &refs);
        fuzz::check_f(&sessions, args.seed, args.episodes, &args.out, &mut report);
        timed(&mut report, "F", t);
    }
    report.numbers.insert("seconds.total".into(), started.elapsed().as_secs_f64());
    report.write();
    eprintln!(
        "ime-audit: A S1 {} S2 {} | F S1 {} | {:.1} s -> {}",
        report.count("A", Severity::S1), report.count("A", Severity::S2), report.count("F", Severity::S1),
        started.elapsed().as_secs_f64(), args.out.display(),
    );
    ExitCode::SUCCESS
}

/// Whole-syllable key sequences of the reference readings, per fuzzed session kind.
fn fuzz_sessions(engine: &Engine, refs: &refs::Refs) -> Vec<(fuzz::Kind, std::sync::Arc<meowpuut_core::Lexicon>, fuzz::Alphabet)> {
    let mut syllables: Vec<keys::Syllable> = refs.chars.iter()
        .filter(|c| c.tgh1 || c.hant)
        .flat_map(|c| c.all_readings().cloned())
        .collect();
    syllables.sort();
    syllables.dedup();
    let mut pinyin: Vec<String> = syllables.iter().flat_map(|s| [keys::pinyin_keys(s, false), keys::pinyin_keys(s, true)]).collect();
    let mut zhuyin: Vec<String> = syllables.iter()
        .flat_map(|s| [keys::zhuyin_keys(s, false), keys::zhuyin_keys(s, true)]).flatten().collect();
    let mut nine: Vec<String> = syllables.iter().map(|s| keys::nine_key_digits(&s.sound)).collect();
    for list in [&mut pinyin, &mut zhuyin, &mut nine] {
        list.sort();
        list.dedup();
    }
    nine.extend(syllables.iter().map(|s| s.sound.to_ascii_uppercase()));
    vec![
        (fuzz::Kind::Pinyin, engine.lexicon(Scheme::Pinyin).clone(), fuzz::Alphabet {
            syllables: pinyin, keys: (b'a'..=b'z').chain(*b"12345'").collect(), tones: b"12345".to_vec(),
        }),
        (fuzz::Kind::Zhuyin, engine.lexicon(Scheme::Zhuyin).clone(), fuzz::Alphabet {
            syllables: zhuyin, keys: meowpuut_core::reading::KEYS.to_vec(), tones: meowpuut_core::reading::TONES.to_vec(),
        }),
        (fuzz::Kind::NineKey, engine.lexicon(Scheme::Pinyin).clone(), fuzz::Alphabet {
            syllables: nine, keys: (b'2'..=b'9').chain(*b"'").chain(b'A'..=b'Z').collect(), tones: Vec::new(),
        }),
    ]
}
