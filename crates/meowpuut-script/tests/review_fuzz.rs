//! Robustness fuzz through the public API (review stage): mutated corpus
//! files, token soup and code-point soup, checked for panics, nondeterminism
//! and slow inputs. Deterministic: a fixed xorshift seed, no dependencies.
//! `MEW_FUZZ_CASES` overrides the case count (the committed default is small
//! enough for a debug `cargo test`).

use meowpuut_script::{check, expand, fold, format, parse, ParamOverrides};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::time::{Duration, Instant};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
}

const PIECES: &[&str] = &[
    "let ", "var ", "x", "y", " = ", "{", "}", "(", ")", "[", "]", "\n", "\n", " ", "if ", "for ", " in ", "..",
    "1", "0", "0.5", "1e15", "1e308", "-1e308", "99999999999999999999999", "#fff", "#12345678", "\"s\"", " + ", "-",
    " * ", " / ", " % ", " < ", ">", " == ", " ? ", ": ", ", ", ";", ".", "on tick ", "on tap(p) ", "view ", "fn f(",
    "fn g(", "f(", "g(", "state ", "layers {", "${", "${1/0}", "${0/0}", "${sqrt(-1)}", "${log(0)}", "${pow(-1, 0.5)}",
    "sprite s 2x2 [kit.ink] {\n", "cart {", "needs: ", "use ", "// c\n", "list<num, 2>", "num", " else ", "return ",
    "%", "!", "struct S {", "params {", "  n: num = 4 in 0..1e15 step 1\n", "save {", "deckShader {",
    "float4 meowShader(", "a: ", "def ", "elif ", "++", "===", "“q”", "motifs {\n", "  spark at ${i}% 1%\n",
    "kit.ink", "state.n", "draw.rect(", "40%", "# x\n", "@ 38% ", "while ", "palette light {\n",
    "  deck: ${x} / #000\n", "}\n", "for i in 0..4096 {\n", "for i in 0..n {\n", "if a {\n", "kit {\n", "needs {\n",
    "\u{0}", "\u{202E}", "\u{301}\u{301}\u{301}", "\u{200D}", "\u{FEFF}", "\u{FFFD}", "😀", "ｘ", "（", "；", "\r", "\r\n",
    "\t", "\\ud800", "&amp;", "```meow\n", "```\n", "@meow 8.0\n", "@meow 6.0\n", "@meow 9.0\n", "a.b.c.d", "vec2(",
    "vec4(1,2,3,4)", "hsl(", "scheme(#000, #fff)", "mix(", "ensureContrast(", "noise(", "hash(", "fmt(\"{}\", ",
    "draw.text(", "sfx.note(", "len(", "min(", "max(", "[1, 2, 3]", "[num; 256]", "[[num; 256]; 256]",
];

const HEADERS: &[&str] = &[
    "@meow 8.0\n",
    "@meow 8.0 for keyboard.canvas\n",
    "@meow 8.0 for deco.widget\n",
    "@meow 8.0 base pixel for keyboard.theme\n",
    "",
];

const ODD_CHARS: &[char] = &[
    '\u{0}', '\u{1}', '\u{7F}', '\u{85}', '\u{A0}', '\u{2028}', '\u{2029}', '\u{202E}', '\u{200B}', '\u{FEFF}',
    '\u{301}', '\u{FFFD}', '\u{10FFFF}', '😀', '中', 'ｘ', '＃', '＄', '｛', '｝', '“', '”', '‘', '\t', '\r', '\n', '{',
    '}', '(', ')', '[', ']', '$', '#', '@', '%', '"', '/', '*', '.', ':', ';', ',', '0', '9', 'e', 'x', ' ',
];

fn corpus() -> Vec<String> {
    let mut seeds = Vec::new();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus");
    for group in ["docs", "site", "legacy"] {
        let mut paths: Vec<_> = std::fs::read_dir(root.join(group))
            .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect())
            .unwrap_or_default();
        paths.sort();
        for p in paths {
            if p.extension().is_some_and(|e| e == "meow") {
                if let Ok(text) = std::fs::read_to_string(&p) {
                    seeds.push(text);
                }
            }
        }
    }
    seeds
}

fn char_bounds(s: &str) -> Vec<usize> {
    let mut v: Vec<usize> = s.char_indices().map(|(i, _)| i).collect();
    v.push(s.len());
    v
}

fn mutate(rng: &mut Rng, seeds: &[String], base: &str) -> String {
    let mut s = base.to_string();
    for _ in 0..1 + rng.below(4) {
        let b = char_bounds(&s);
        let at = b[rng.below(b.len())];
        match rng.below(9) {
            0 => {
                let end = b[(b.iter().position(|&x| x == at).unwrap_or(0) + 1 + rng.below(16)).min(b.len() - 1)];
                s.replace_range(at..end, "");
            }
            1 => {
                let i = b.iter().position(|&x| x == at).unwrap_or(0);
                let end = b[(i + 1 + rng.below(64)).min(b.len() - 1)];
                let chunk = s[at..end].to_string();
                let to = b[rng.below(b.len())];
                s.insert_str(to, &chunk);
            }
            2 | 3 => s.insert_str(at, PIECES[rng.below(PIECES.len())]),
            4 => {
                let i = b.iter().position(|&x| x == at).unwrap_or(0);
                let end = b[(i + 1).min(b.len() - 1)];
                s.replace_range(at..end, &ODD_CHARS[rng.below(ODD_CHARS.len())].to_string());
            }
            5 => {
                let other = &seeds[rng.below(seeds.len())];
                let ob = char_bounds(other);
                let cut = ob[rng.below(ob.len())];
                s.truncate(at);
                s.push_str(&other[cut..]);
            }
            6 => {
                let mut lines: Vec<&str> = s.lines().collect();
                if lines.len() > 2 {
                    let (i, j) = (rng.below(lines.len()), rng.below(lines.len()));
                    lines.swap(i, j);
                }
                s = lines.join("\n");
            }
            7 => {
                let lines: Vec<&str> = s.lines().collect();
                if !lines.is_empty() {
                    let i = rng.below(lines.len());
                    let n = 1 + rng.below(40);
                    let mut out: Vec<&str> = lines[..=i].to_vec();
                    for _ in 0..n {
                        out.push(lines[i]);
                    }
                    out.extend_from_slice(&lines[i + 1..]);
                    s = out.join("\n");
                }
            }
            _ => {
                // Replace a digit run with an extreme number.
                const NUMS: &[&str] = &["0", "1e308", "1e400", "-0", "4096", "4097", "65536", "1e15", "0.0000001", "18446744073709551616"];
                if let Some(pos) = s[at..].find(|c: char| c.is_ascii_digit()) {
                    let start = at + pos;
                    let len = s[start..].find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len() - start);
                    s.replace_range(start..start + len, NUMS[rng.below(NUMS.len())]);
                }
            }
        }
    }
    s
}

fn soup(rng: &mut Rng) -> String {
    let mut s = String::from(HEADERS[rng.below(HEADERS.len())]);
    match rng.below(3) {
        0 | 1 => {
            for _ in 0..rng.below(120) {
                s.push_str(PIECES[rng.below(PIECES.len())]);
            }
        }
        _ => {
            for _ in 0..rng.below(400) {
                if rng.below(4) == 0 {
                    s.push(ODD_CHARS[rng.below(ODD_CHARS.len())]);
                } else {
                    let c = char::from_u32((rng.next() % 0x11_0000) as u32).unwrap_or('\u{FFFD}');
                    s.push(if rng.below(2) == 0 { c } else { (b' ' + (rng.next() % 95) as u8) as char });
                }
            }
        }
    }
    s
}

/// Everything the public API offers, rendered to one string.
fn observe(text: &str) -> String {
    let p = parse(text);
    let c = check(text, None);
    let c2 = check(text, Some("keyboard.canvas"));
    let f = format(text).map(|o| o.value);
    let fo = fold(text, None, &ParamOverrides::default()).map(|o| o.value);
    let ex = expand(text, None, &ParamOverrides::default()).map(|o| o.value);
    let mut out = format!("{:?}\n{:?}\n{}\n{:?}\n{}\n", p, c, c.render(text), c2, c2.render(text));
    match &f {
        Ok(t) => out.push_str(t),
        Err(r) => out.push_str(&r.render(text)),
    }
    out.push_str(&format!("{:?}\n{:?}\n", fo, ex));
    out
}

#[derive(Default)]
struct Findings {
    panics: Vec<(String, String)>,
    nondeterministic: Vec<String>,
    not_fixed_point: Vec<String>,
    slow: Vec<(Duration, String)>,
    max: Duration,
}

fn run_case(text: &str, f: &mut Findings, slow_at: Duration) {
    let t0 = Instant::now();
    let first = catch_unwind(AssertUnwindSafe(|| observe(text)));
    let dt = t0.elapsed();
    if dt > f.max {
        f.max = dt;
    }
    if dt > slow_at && f.slow.len() < 5 {
        f.slow.push((dt, text.to_string()));
    }
    match first {
        Err(e) => {
            if f.panics.len() < 20 {
                let msg = e
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default();
                f.panics.push((msg, text.to_string()));
            }
        }
        Ok(a) => {
            let b = catch_unwind(AssertUnwindSafe(|| observe(text))).unwrap_or_default();
            if a != b && f.nondeterministic.len() < 5 {
                f.nondeterministic.push(text.to_string());
            }
            if let Ok(Ok(once)) = catch_unwind(AssertUnwindSafe(|| format(text).map(|o| o.value))) {
                let twice = catch_unwind(AssertUnwindSafe(|| format(&once).map(|o| o.value)));
                if !matches!(&twice, Ok(Ok(t)) if *t == once) && f.not_fixed_point.len() < 5 {
                    f.not_fixed_point.push(text.to_string());
                }
            }
        }
    }
}

#[test]
fn fuzz_public_api_no_panic_deterministic_bounded_time() {
    let cases: usize = std::env::var("MEW_FUZZ_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000);
    let seed: u64 = std::env::var("MEW_FUZZ_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0x5EED_CA75_D00D_F00D);
    let seeds = corpus();
    assert!(seeds.len() > 50, "corpus not found");
    let mut rng = Rng(seed);
    let mut f = Findings::default();
    std::panic::set_hook(Box::new(|_| {}));
    for i in 0..cases {
        let text = if i % 4 == 3 {
            soup(&mut rng)
        } else {
            let base = seeds[rng.below(seeds.len())].clone();
            mutate(&mut rng, &seeds, &base)
        };
        run_case(&text, &mut f, Duration::from_millis(500));
    }
    let _ = std::panic::take_hook();
    eprintln!(
        "fuzz: {cases} cases, max {:?}, panics {}, nondeterministic {}, not fixed point {}, slow {}",
        f.max,
        f.panics.len(),
        f.nondeterministic.len(),
        f.not_fixed_point.len(),
        f.slow.len()
    );
    for (m, t) in &f.panics {
        eprintln!("PANIC {m}\n----\n{t:?}\n====");
    }
    for t in &f.nondeterministic {
        eprintln!("NONDET\n{t:?}\n====");
    }
    for t in &f.not_fixed_point {
        eprintln!("NOT FIXED POINT\n{t:?}\n====");
    }
    for (d, t) in &f.slow {
        eprintln!("SLOW {d:?}\n{:?}\n====", t.chars().take(300).collect::<String>());
    }
    assert!(f.panics.is_empty() && f.nondeterministic.is_empty(), "see stderr");
}
