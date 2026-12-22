//! did-you-mean (LANGUAGE.md §12.1, §14.3).
//!
//! The compiler reads untrusted input, so the search is bounded: at most
//! [`limits::SUGGEST_CANDIDATES`] candidates are compared, a name longer than
//! [`MAX_NAME`] characters is not looked up, and the edit distance is at most
//! [`limits::SUGGEST_DISTANCE`].

use crate::limits;

/// Longest name a suggestion is looked up for, in characters.
const MAX_NAME: usize = 64;

/// The candidate closest to `name`, or `None` when none is close.
///
/// "Close" is a Levenshtein distance of at most `min(2, len / 3)`, and at
/// least 1 for names of two to five characters (a single character has no
/// suggestion); a candidate must also share the first letter (ignoring
/// case) unless it differs only in case or by one swap of neighbours, so a
/// short name is not offered an unrelated word an LLM would then take as
/// advice. An exact match is not a suggestion. Ties go to the smaller
/// distance, then to the candidate that comes first, so the result depends
/// on nothing but the arguments.
pub fn suggest<'a>(name: &str, candidates: &[&'a str]) -> Option<&'a str> {
    suggest_near(name, candidates).map(|(c, _)| c)
}

/// [`suggest`] with the edit distance of the hit. Callers state a `fix:`
/// only for a hit at distance 1 (a probable typo); farther ones are only a
/// did-you-mean.
pub fn suggest_near<'a>(name: &str, candidates: &[&'a str]) -> Option<(&'a str, usize)> {
    let wanted: Vec<char> = name.chars().take(MAX_NAME + 1).collect();
    let allowed = match wanted.len() {
        0 | 1 => return None,
        n if n > MAX_NAME => return None,
        n => (n / 3).clamp(1, limits::SUGGEST_DISTANCE),
    };
    let mut best: Option<(usize, &'a str)> = None;
    for &candidate in candidates.iter().take(limits::SUGGEST_CANDIDATES) {
        let other: Vec<char> = candidate.chars().take(MAX_NAME + 1).collect();
        if other.len() > MAX_NAME || other.len().abs_diff(wanted.len()) > allowed {
            continue;
        }
        // A case slip or one swap of neighbours is one edit (`socre`).
        let near = case_or_swap(&wanted, &other);
        let d = if near && wanted != other { 1 } else { distance(&wanted, &other) };
        if d == 0 || d > allowed || !(near || same_start(&wanted, &other)) {
            continue;
        }
        if best.is_none_or(|(b, _)| d < b) {
            best = Some((d, candidate));
        }
    }
    best.map(|(d, c)| (c, d))
}

fn same_start(a: &[char], b: &[char]) -> bool {
    match (a.first(), b.first()) {
        (Some(x), Some(y)) => x.to_lowercase().eq(y.to_lowercase()),
        _ => false,
    }
}

/// Equal ignoring case, or equal after swapping one pair of neighbours.
fn case_or_swap(a: &[char], b: &[char]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    if a.iter().zip(b).all(|(x, y)| x.to_lowercase().eq(y.to_lowercase())) {
        return true;
    }
    let diff: Vec<usize> = (0..a.len()).filter(|&i| a.get(i) != b.get(i)).collect();
    matches!(diff[..], [i, j] if j == i + 1 && a.get(i) == b.get(j) && a.get(j) == b.get(i))
}

/// Levenshtein distance, two rows. Both inputs are at most [`MAX_NAME`] long.
fn distance(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut row: Vec<usize> = vec![0; b.len() + 1];
    for (i, &ca) in a.iter().enumerate() {
        let mut left = i + 1;
        if let Some(first) = row.first_mut() {
            *first = left;
        }
        for (j, &cb) in b.iter().enumerate() {
            let diag = prev.get(j).copied().unwrap_or(usize::MAX);
            let up = prev.get(j + 1).copied().unwrap_or(usize::MAX);
            let cost = usize::from(ca != cb);
            let value = diag.saturating_add(cost).min(up.saturating_add(1)).min(left.saturating_add(1));
            if let Some(cell) = row.get_mut(j + 1) {
                *cell = value;
            }
            left = value;
        }
        std::mem::swap(&mut prev, &mut row);
    }
    prev.last().copied().unwrap_or(0)
}
