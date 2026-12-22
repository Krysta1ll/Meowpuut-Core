//! Machine-readable results: one TSV of findings per check and `summary.json`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Cannot be typed, crash or hang.
    S1,
    /// A page flip too many, or the wrong script.
    S2,
    /// Cosmetic or informational.
    S3,
}

pub struct Finding {
    pub severity: Severity,
    /// Sub-check id, e.g. `A.primary`, `D.zero`.
    pub kind: &'static str,
    /// Tab-free columns, in the order of the check's header.
    pub fields: Vec<String>,
}

/// Rank histogram: 1, 2–3, 4–7, 8–14, 15–28, 29+, not listed.
#[derive(Debug, Default, Clone)]
pub struct Histogram(pub [u64; 7]);

impl Histogram {
    pub const LABELS: [&'static str; 7] = ["1", "2-3", "4-7", "8-14", "15-28", "29+", "absent"];
    pub fn add(&mut self, rank: Option<usize>) {
        let i = match rank {
            Some(1) => 0,
            Some(2..=3) => 1,
            Some(4..=7) => 2,
            Some(8..=14) => 3,
            Some(15..=28) => 4,
            Some(_) => 5,
            None => 6,
        };
        self.0[i] += 1;
    }
}

pub struct Report {
    dir: PathBuf,
    /// check → (header, findings)
    checks: BTreeMap<&'static str, (&'static str, Vec<Finding>)>,
    /// name → histogram
    pub histograms: BTreeMap<String, Histogram>,
    /// name → number (items checked, runtimes)
    pub numbers: BTreeMap<String, f64>,
}

fn clean(field: &str) -> String {
    field.replace(['\t', '\n'], " ")
}

fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => { let _ = write!(out, "\\u{:04x}", c as u32); }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl Report {
    pub fn new(dir: &Path) -> Self {
        fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        Report { dir: dir.to_owned(), checks: BTreeMap::new(), histograms: BTreeMap::new(), numbers: BTreeMap::new() }
    }

    /// Declares a check and its column header (so an empty check still writes its file).
    pub fn declare(&mut self, check: &'static str, header: &'static str) {
        self.checks.entry(check).or_insert((header, Vec::new()));
    }

    pub fn add(&mut self, check: &'static str, severity: Severity, kind: &'static str, fields: Vec<String>) {
        let entry = self.checks.get_mut(check).unwrap_or_else(|| panic!("check {check} not declared"));
        entry.1.push(Finding { severity, kind, fields: fields.iter().map(|f| clean(f)).collect() });
    }

    pub fn hist(&mut self, name: String) -> &mut Histogram {
        self.histograms.entry(name).or_default()
    }

    pub fn count(&self, check: &str, severity: Severity) -> usize {
        self.checks.get(check).map_or(0, |(_, f)| f.iter().filter(|f| f.severity == severity).count())
    }

    pub fn write(&self) {
        let mut summary = String::from("{\n  \"checks\": {");
        for (i, (check, (header, findings))) in self.checks.iter().enumerate() {
            let mut tsv = format!("severity\tkind\t{header}\n");
            let mut sorted: Vec<&Finding> = findings.iter().collect();
            sorted.sort_by(|a, b| (a.severity, a.kind, &a.fields).cmp(&(b.severity, b.kind, &b.fields)));
            let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
            for f in sorted {
                let _ = writeln!(tsv, "{:?}\t{}\t{}", f.severity, f.kind, f.fields.join("\t"));
                *kinds.entry(format!("{:?} {}", f.severity, f.kind)).or_default() += 1;
            }
            let path = self.dir.join(format!("{check}.tsv"));
            fs::write(&path, tsv).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let kinds: Vec<String> = kinds.iter().map(|(k, n)| format!("{}: {n}", json_string(k))).collect();
            let _ = write!(summary, "{}\n    {}: {{{}}}", if i > 0 { "," } else { "" }, json_string(check), kinds.join(", "));
        }
        summary.push_str("\n  },\n  \"histograms\": {");
        for (i, (name, h)) in self.histograms.iter().enumerate() {
            let cells: Vec<String> = Histogram::LABELS.iter().zip(h.0).map(|(l, n)| format!("{}: {n}", json_string(l))).collect();
            let _ = write!(summary, "{}\n    {}: {{{}}}", if i > 0 { "," } else { "" }, json_string(name), cells.join(", "));
        }
        summary.push_str("\n  },\n  \"numbers\": {");
        for (i, (name, n)) in self.numbers.iter().enumerate() {
            let _ = write!(summary, "{}\n    {}: {n}", if i > 0 { "," } else { "" }, json_string(name));
        }
        summary.push_str("\n  }\n}\n");
        let path = self.dir.join("summary.json");
        fs::write(&path, summary).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    }
}
