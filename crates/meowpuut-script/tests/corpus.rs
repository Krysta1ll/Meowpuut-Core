//! Conformance corpus (LANGUAGE.md §18): every ```meow block of the spec
//! documents (`corpus/docs/`), of the developer site (`corpus/site/`) and the
//! shipped legacy samples of the skin crate (`corpus/legacy/`), run through
//! the public API. `tests/tools/extract_corpus.py` rebuilds the files.
//!
//! Each `<id>.meow` has an `<id>.expect` (`key: value` lines) whose `kind` is
//! - `legacy`: routes to the legacy path, no tree, no error;
//! - `valid`: checks with no error and exactly the warnings in `warn`, and
//!   `format()` is a fixed point whose output still checks clean;
//! - `error`: produces `code` (docs: among the errors; site: the only error
//!   code, as the site's `fail=` fences promise);
//! - `fragment`: not a whole file; only run for determinism;
//! - `unchecked`: not run.
//!
//! A case that fails today is listed in `corpus/ALLOWLIST` with the judgement
//! of `corpus/RESULTS.md`; the suite stays green while the debt is counted.
//! An allow-listed case that passes fails the suite, so the list cannot rot.

use meowpuut_script::{check, format, parse, Diagnostic, Phase, Report, Route, Severity};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const GROUPS: [&str; 3] = ["docs", "site", "legacy"];

struct Case {
    name: String,
    group: &'static str,
    source: String,
    fields: BTreeMap<String, String>,
}

impl Case {
    fn field(&self, key: &str) -> Option<&str> {
        self.fields.get(key).map(String::as_str)
    }
}

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("corpus")
}

fn load() -> Vec<Case> {
    let mut cases = Vec::new();
    for group in GROUPS {
        let dir = corpus_dir().join(group);
        let mut names: Vec<PathBuf> = fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .map(|entry| entry.expect("directory entry").path())
            .filter(|p| p.extension().is_some_and(|x| x == "meow"))
            .collect();
        names.sort();
        for path in names {
            let stem = path.file_stem().and_then(|s| s.to_str()).expect("utf-8 name").to_owned();
            let source = fs::read_to_string(&path).expect("read .meow");
            let sidecar = fs::read_to_string(path.with_extension("expect"))
                .unwrap_or_else(|e| panic!("{group}/{stem}.expect: {e}"));
            let fields = sidecar
                .lines()
                .filter_map(|l| l.split_once(": "))
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect();
            cases.push(Case { name: format!("{group}/{stem}"), group, source, fields });
        }
    }
    cases
}

/// `group/id` → reason, from `corpus/ALLOWLIST`.
fn allow_list() -> BTreeMap<String, String> {
    let text = fs::read_to_string(corpus_dir().join("ALLOWLIST")).expect("read ALLOWLIST");
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| match l.split_once(char::is_whitespace) {
            Some((name, reason)) => (name.to_owned(), reason.trim().to_owned()),
            None => (l.to_owned(), String::new()),
        })
        .collect()
}

fn line_col(source: &str, offset: u32) -> (usize, usize) {
    let upto = source.get(..offset as usize).unwrap_or(source);
    let line = upto.matches('\n').count() + 1;
    let col = upto.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    (line, col)
}

fn describe(source: &str, d: &Diagnostic) -> String {
    let (line, col) = line_col(source, d.span.start);
    format!("{} {line}:{col} {}", d.code, d.message)
}

fn codes(report: &Report, severity: Severity) -> BTreeSet<&'static str> {
    report.diagnostics.iter().filter(|d| d.severity() == severity).map(|d| d.code.as_str()).collect()
}

fn all_diagnostics(report: &Report, source: &str) -> String {
    let list: Vec<String> = report.diagnostics.iter().map(|d| describe(source, d)).collect();
    if list.is_empty() {
        "no diagnostics".to_owned()
    } else {
        list.join("; ")
    }
}

fn run_legacy(case: &Case) -> Result<(), String> {
    let report = check(&case.source, None);
    let route = report.routing.as_ref().map(|r| r.route);
    if !matches!(route, Some(Route::Legacy(_))) {
        return Err(format!("route {route:?}, expected Legacy"));
    }
    if report.has_errors() || parse(&case.source).file.is_some() || format(&case.source).map(|o| o.value).is_ok() {
        return Err(format!("the new path touched a legacy file: {}", all_diagnostics(&report, &case.source)));
    }
    Ok(())
}

fn run_valid(case: &Case) -> Result<(), String> {
    let report = check(&case.source, None);
    if report.has_errors() || report.reached != Phase::Checked {
        return Err(format!("reached {:?}: {}", report.reached, all_diagnostics(&report, &case.source)));
    }
    let want: BTreeSet<&str> = case.field("warn").map_or_else(BTreeSet::new, |w| w.split(',').collect());
    let got = codes(&report, Severity::Warning);
    if got != want {
        return Err(format!("warnings {got:?}, expected {want:?}: {}", all_diagnostics(&report, &case.source)));
    }
    let once = format(&case.source).map(|o| o.value).map_err(|r| format!("format failed: {}", all_diagnostics(&r, &case.source)))?;
    let twice = format(&once).map(|o| o.value).map_err(|r| format!("format output does not re-parse: {}", all_diagnostics(&r, &once)))?;
    if twice != once {
        return Err(format!("format is not idempotent\n--- once\n{once}\n--- twice\n{twice}"));
    }
    let again = check(&once, None);
    if again.has_errors() {
        return Err(format!("formatted text does not check: {}", all_diagnostics(&again, &once)));
    }
    Ok(())
}

fn run_error(case: &Case) -> Result<(), String> {
    let code = case.field("code").ok_or("error case without `code`")?;
    let report = check(&case.source, None);
    let errors = codes(&report, Severity::Error);
    let ok = if !code.starts_with("E-") {
        report.diagnostics.iter().any(|d| d.code.as_str() == code)
    } else if case.group == "site" {
        // `fail=` promises exactly that code: the only error code reported.
        errors.len() == 1 && errors.contains(code)
    } else {
        errors.contains(code)
    };
    if ok {
        Ok(())
    } else {
        Err(format!("expected {code}: {}", all_diagnostics(&report, &case.source)))
    }
}

fn run_fragment(case: &Case) -> Result<(), String> {
    let a = check(&case.source, None);
    let b = check(&case.source, None);
    if a.render(&case.source) == b.render(&case.source) {
        Ok(())
    } else {
        Err("check is not deterministic".to_owned())
    }
}

fn run(case: &Case) -> Option<Result<(), String>> {
    match case.field("kind") {
        Some("legacy") => Some(run_legacy(case)),
        Some("valid") => Some(run_valid(case)),
        Some("error") => Some(run_error(case)),
        Some("fragment") => Some(run_fragment(case)),
        Some("unchecked") => None,
        other => Some(Err(format!("unknown kind {other:?}"))),
    }
}

#[test]
fn corpus_conforms_or_is_allow_listed() {
    let cases = load();
    let allowed = allow_list();
    let mut totals: BTreeMap<String, [usize; 3]> = BTreeMap::new(); // pass, allow-listed fail, skipped
    let mut problems = Vec::new();
    let mut known = Vec::new();
    for case in &cases {
        let kind = format!("{}/{}", case.group, case.field("kind").unwrap_or("?"));
        let slot = totals.entry(kind).or_default();
        let listed = allowed.get(&case.name);
        match (run(case), listed) {
            (None, _) => slot[2] += 1,
            (Some(Ok(())), None) => slot[0] += 1,
            (Some(Ok(())), Some(_)) => {
                problems.push(format!("{}: passes now; remove it from ALLOWLIST", case.name));
            }
            (Some(Err(why)), Some(reason)) => {
                slot[1] += 1;
                known.push(format!("{} [{reason}]: {why}", case.name));
            }
            (Some(Err(why)), None) => {
                let source = case.field("source").unwrap_or("?");
                problems.push(format!("{} ({source}): {why}", case.name));
            }
        }
    }
    let names: BTreeSet<&str> = cases.iter().map(|c| c.name.as_str()).collect();
    for name in allowed.keys().filter(|n| !names.contains(n.as_str())) {
        problems.push(format!("{name}: in ALLOWLIST but not in the corpus"));
    }
    eprintln!("corpus: {} cases", cases.len());
    for (kind, [pass, fail, skip]) in &totals {
        eprintln!("  {kind:<18} pass {pass:>3}  allow-listed fail {fail:>3}  not run {skip:>3}");
    }
    for line in &known {
        eprintln!("  known: {line}");
    }
    for group in GROUPS {
        assert!(cases.iter().any(|c| c.group == group), "corpus group {group} is empty");
    }
    assert!(problems.is_empty(), "{} corpus problem(s):\n{}", problems.len(), problems.join("\n"));
}
