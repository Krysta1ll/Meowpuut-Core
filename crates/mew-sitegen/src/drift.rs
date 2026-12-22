//! The documentation must name exactly what the compiler has. One check,
//! run on every build, in both directions:
//!
//! * every diagnostic code written in the site's Markdown exists in the
//!   compiler's catalogue (the specification's prose may also name verifier,
//!   share-pipeline, planned and retired codes, so only its catalogue counts);
//! * the LANGUAGE.md §12.3 table lists exactly the compiler's codes;
//! * the functions in the signature blocks of LANGUAGE.md §11 are exactly
//!   the compiler's standard functions, and each one has a §17.1 cost row;
//! * a written count of standard functions ("N 個標準內建函式") is the real one.

use meowpuut_script_wasm::Reference;
use std::collections::BTreeSet;

/// One Markdown document by its display name.
pub struct Doc<'a> {
    pub name: String,
    pub text: &'a str,
}

const COUNT_PHRASE: &str = " 個標準內建函式";

pub fn check(reference: &Reference, language: &str, docs: &[Doc<'_>]) -> Vec<String> {
    let codes: BTreeSet<&str> = reference.diagnostics.iter().map(|d| d.code).collect();
    let builtins: BTreeSet<&str> = reference.builtins.iter().map(|b| b.name).collect();
    let mut out = Vec::new();

    for doc in docs {
        for (line, code) in code_mentions(doc.text) {
            if !codes.contains(code) {
                out.push(format!("{}:{line}: `{code}` is not a diagnostic code of the compiler", doc.name));
            }
        }
    }

    let catalogue: BTreeSet<String> = table_codes(section(language, "### 12.3 ", "## 13."));
    for code in codes.iter().filter(|c| !catalogue.contains(**c)) {
        out.push(format!("LANGUAGE.md §12.3: the compiler's `{code}` has no row"));
    }
    for code in catalogue.iter().filter(|c| !codes.contains(c.as_str())) {
        out.push(format!("LANGUAGE.md §12.3: `{code}` is not a diagnostic code of the compiler"));
    }

    let listed = signature_names(section(language, "## 11. ", "### 11.5 "));
    for name in builtins.difference(&listed) {
        out.push(format!("LANGUAGE.md §11: the compiler's standard function `{name}` has no signature"));
    }
    for name in listed.difference(&builtins) {
        out.push(format!("LANGUAGE.md §11: `{name}` is not a standard function of the compiler"));
    }
    let costs = section(language, "### 17.1 ", "### 17.2 ");
    for name in &builtins {
        if !backticked_words(costs).contains(name) {
            out.push(format!("LANGUAGE.md §17.1: the standard function `{name}` has no cost row"));
        }
    }

    for (line, n) in counts(language) {
        if n != builtins.len() {
            out.push(format!("LANGUAGE.md:{line}: says {n}{COUNT_PHRASE}, the compiler has {}", builtins.len()));
        }
    }
    out
}

/// The text from the line starting with `start` to the next line starting
/// with `end`; empty when `start` is missing, which the callers report as
/// every row missing.
fn section<'t>(text: &'t str, start: &str, end: &str) -> &'t str {
    let Some(from) = line_start(text, start, 0) else { return "" };
    let to = line_start(text, end, from + 1).unwrap_or(text.len());
    &text[from..to]
}

fn line_start(text: &str, prefix: &str, after: usize) -> Option<usize> {
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if at >= after && line.starts_with(prefix) {
            return Some(at);
        }
        at += line.len();
    }
    None
}

/// Code-shaped tokens with their 1-based line: `X-AAA-nnn` or `X-AAAA-nnn`
/// (`X` one of `E W N R`, letters and digits after the first letter), and
/// the four-letter runtime codes `R-AAAA`.
fn code_mentions(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let b = line.as_bytes();
        for at in 0..b.len() {
            if at > 0 && (b[at - 1].is_ascii_alphanumeric() || b[at - 1] == b'-') {
                continue;
            }
            if let Some(len) = code_len(&b[at..]) {
                out.push((i + 1, &line[at..at + len]));
            }
        }
    }
    out
}

fn code_len(b: &[u8]) -> Option<usize> {
    let upper_or_digit = |c: &u8| c.is_ascii_uppercase() || c.is_ascii_digit();
    if !matches!(b.first(), Some(b'E' | b'W' | b'N' | b'R')) || b.get(1) != Some(&b'-') || !b.get(2)?.is_ascii_uppercase() {
        return None;
    }
    let family = b[2..].iter().take_while(|c| upper_or_digit(c)).count();
    let end = 2 + family;
    let ends_word = |at: usize| b.get(at).is_none_or(|c| !(c.is_ascii_alphanumeric() || *c == b'-'));
    let numbered = b.get(end) == Some(&b'-') && b.get(end + 1..end + 4).is_some_and(|d| d.iter().all(u8::is_ascii_digit));
    match family {
        3 | 4 if numbered && ends_word(end + 4) => Some(end + 4),
        4 if b[0] == b'R' && ends_word(end) && b[2..end].iter().all(u8::is_ascii_uppercase) => Some(end),
        _ => None,
    }
}

/// The first-column codes of a Markdown table (rows "| `CODE` |"); a row
/// "| `N-NRM-001`–`024` |" stands for the whole range.
fn table_codes(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for row in text.lines().filter_map(|l| l.strip_prefix("| ")) {
        let cell = row.split_once(" |").map_or(row, |(c, _)| c);
        let mentioned = code_mentions(cell);
        let Some(&(_, first)) = mentioned.first() else { continue };
        if !cell.starts_with(&format!("`{first}`")) {
            continue;
        }
        let range_end = cell.strip_prefix(&format!("`{first}`–`")).and_then(|r| r.strip_suffix('`'));
        match range_end.and_then(|e| e.parse::<u16>().ok()) {
            Some(last) => {
                let (family, from) = first.rsplit_once('-').expect("a numbered code");
                let from: u16 = from.parse().expect("three digits");
                out.extend((from..=last).map(|n| format!("{family}-{n:03}")));
            }
            None => {
                out.insert(first.to_string());
            }
        }
    }
    out
}

/// Identifiers called in the fenced blocks of a section, comments removed.
fn signature_names(text: &str) -> BTreeSet<&str> {
    let mut out = BTreeSet::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if !fenced {
            continue;
        }
        let code = line.split_once("//").map_or(line, |(c, _)| c);
        let b = code.as_bytes();
        let mut start = None;
        for (i, &c) in b.iter().enumerate() {
            let word = c.is_ascii_alphanumeric() || c == b'_';
            match (word, start) {
                (true, None) if !c.is_ascii_digit() => start = Some(i),
                (false, Some(s)) => {
                    if c == b'(' && (s == 0 || b[s - 1] != b'.') {
                        out.insert(&code[s..i]);
                    }
                    start = None;
                }
                _ => {}
            }
        }
    }
    out
}

/// Words inside backticks, split on what is not part of an identifier, so
/// `` `sin cos tan` `` and `` `noise2` `` both count.
fn backticked_words(text: &str) -> BTreeSet<&str> {
    text.split('`')
        .skip(1)
        .step_by(2)
        .flat_map(|span| span.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')))
        .filter(|w| !w.is_empty())
        .collect()
}

/// Every "N 個標準內建函式" with its line.
fn counts(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        for (at, _) in line.match_indices(COUNT_PHRASE) {
            let digits: String =
                line[..at].chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
            if let Ok(n) = digits.parse() {
                out.push((i + 1, n));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_mentions_need_the_whole_shape_and_word_edges() {
        let found: Vec<&str> =
            code_mentions("`E-TIR-003`, W-A11Y-001; R-FUEL R-29, XE-TIR-003, E-TIR-0031, E-tir-003, W-RUN-*, R-AREAS")
                .into_iter()
                .map(|(_, c)| c)
                .collect();
        assert_eq!(found, ["E-TIR-003", "W-A11Y-001", "R-FUEL"]);
    }

    #[test]
    fn table_rows_expand_ranges() {
        let rows = "| `E-TIR-003` | x |\n| `N-NRM-001`–`003` | y |\n| `R-FUEL` | z |\n| see `E-VER-001` | no |\n";
        let got: Vec<String> = table_codes(rows).into_iter().collect();
        assert_eq!(got, ["E-TIR-003", "N-NRM-001", "N-NRM-002", "N-NRM-003", "R-FUEL"]);
    }

    #[test]
    fn signature_names_skip_comments_and_members() {
        let block = "```\nmod(a, b) min(a, b) -> num // like floor(a/b)\nx.len(y)\n```\nprose(x)\n";
        assert_eq!(signature_names(block).into_iter().collect::<Vec<_>>(), ["min", "mod"]);
    }

    #[test]
    fn counts_read_the_number_before_the_phrase() {
        assert_eq!(counts("a\n共 54 個標準內建函式，"), [(2, 54)]);
    }
}
