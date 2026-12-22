//! Unicode 15.1 NFKC (UAX #15) for the literal safety gate. The tables
//! come from tests/tools/unicode_tables.py. Hangul syllables use §3.12.

include!("tables.in");

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;
const S_COUNT: u32 = L_COUNT * N_COUNT;

fn class(c: char) -> u8 {
    CLASS.binary_search_by_key(&(c as u32), |r| r.0).ok().map_or(0, |i| CLASS[i].1)
}

fn decompose(c: char, out: &mut Vec<(u8, char)>) {
    let cp = c as u32;
    if (S_BASE..S_BASE + S_COUNT).contains(&cp) {
        let s = cp - S_BASE;
        let parts = [L_BASE + s / N_COUNT, V_BASE + (s % N_COUNT) / T_COUNT, T_BASE + s % T_COUNT];
        for part in parts.into_iter().filter(|&v| v != T_BASE).filter_map(char::from_u32) {
            out.push((0, part));
        }
    } else if let Ok(i) = DECOMP.binary_search_by_key(&cp, |r| r.0) {
        out.extend(DECOMP[i].1.chars().map(|part| (class(part), part)));
    } else {
        out.push((class(c), c));
    }
}

fn compose(a: char, b: char) -> Option<char> {
    let (a, b) = (a as u32, b as u32);
    if (L_BASE..L_BASE + L_COUNT).contains(&a) && (V_BASE..V_BASE + V_COUNT).contains(&b) {
        return char::from_u32(S_BASE + (a - L_BASE) * N_COUNT + (b - V_BASE) * T_COUNT);
    }
    if (S_BASE..S_BASE + S_COUNT).contains(&a) && (a - S_BASE).is_multiple_of(T_COUNT)
        && (T_BASE + 1..T_BASE + T_COUNT).contains(&b) {
        return char::from_u32(a + b - T_BASE);
    }
    let i = COMPOSE.binary_search_by_key(&(a, b), |r| r.0).ok()?;
    char::from_u32(COMPOSE[i].1)
}

pub(super) fn nfkc(text: &str) -> String {
    if text.is_ascii() {
        return text.to_owned();
    }
    let mut parts = Vec::new();
    for ch in text.chars() {
        decompose(ch, &mut parts);
    }
    // A stable sort preserves order for marks with the same combining class.
    for marks in parts.split_mut(|&(cc, _)| cc == 0) {
        marks.sort_by_key(|p| p.0);
    }
    let mut result: Vec<char> = Vec::with_capacity(parts.len());
    let mut starter = None;
    let mut previous_class = 0;
    for (cc, ch) in parts {
        if previous_class == 0 || previous_class < cc {
            if let Some(slot) = starter.and_then(|i| result.get_mut(i)) {
                if let Some(composed) = compose(*slot, ch) {
                    *slot = composed;
                    continue;
                }
            }
        }
        if cc == 0 {
            starter = Some(result.len());
        }
        result.push(ch);
        previous_class = cc;
    }
    result.into_iter().collect()
}

/// In the UCD, each decimal digit family occupies ten consecutive scalars.
pub(super) fn decimal(ch: char) -> Option<char> {
    let cp = ch as u32;
    let i = ZEROS.partition_point(|&zero| zero <= cp).checked_sub(1)?;
    char::from_digit(cp - ZEROS[i], 10)
}
