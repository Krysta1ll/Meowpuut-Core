#![forbid(unsafe_code)]
//! Clean-room Cangjie & Sucheng shape-code decoding engine.
//!
//! Built strictly from official Unicode Consortium `Unihan` (`kCangjie`, Unicode
//! License v3) and Chu Bong-Foo's 1982 Public Domain 24-radical layout
//! (`A=日..Y=卜`, `Z=重` wildcard), joined with Meowpuut's empirical character
//! weights and Traditional/Simplified variants.
//!
//! Shape-code modes never apply QWERTY spatial fuzzy typo substitution
//! (`crate::spatial`).
//!
//! # Examples
//!
//! ```
//! use std::sync::Arc;
//! use meowpuut_core::cangjie::{
//!     format_radical_preedit, radical_label, CangjieEngine, CangjieTable,
//!     ShapeMode, SuchengRankMode,
//! };
//!
//! assert_eq!(radical_label(b'a'), Some("日"));
//! assert_eq!(radical_label(b'Z'), Some("重"));
//! let mut preedit = String::new();
//! format_radical_preedit("ab", &mut preedit);
//! assert_eq!(preedit, "日月");
//!
//! let tsv = concat!(
//!     "MEOWPUUT-CANGJIE-1\n",
//!     "a\t日\t日\t7891\n",
//!     "ab\t明\t明\t6981\n",
//!     "aqmb\t晴\t晴\t4775\n",
//! );
//! let table = Arc::new(CangjieTable::from_tsv(tsv).expect("valid cangjie tsv"));
//! let mut engine = CangjieEngine::new(table, ShapeMode::Sucheng(SuchengRankMode::TraditionalFixed));
//! assert_eq!(engine.lookup("ab"), 2);
//! assert_eq!(engine.candidate(0), "明");
//! assert_eq!(engine.candidate(1), "晴");
//! ```

pub mod engine;
pub mod table;

pub use engine::{CangjieCandidate, CangjieEngine};
pub use table::{CangjieTable, CANGJIE_TSV_HEADER, MIMO_CJ_MAGIC};

/// Maximum keys in standard Cangjie mode (`1..=5`).
pub const MAX_CANGJIE_KEYS: usize = 5;

/// Maximum keys in Sucheng (Quick) mode (`1..=2`).
pub const MAX_SUCHENG_KEYS: usize = 2;

/// Public Domain 1982 Chu Bong-Foo radical labels mapped to `a..=z`.
///
/// `a..=y` represent the 24 basic radicals plus `x` (`難`), and `z` is `重` (wildcard).
const RADICAL_LABELS: [&str; 26] = [
    "日", // A
    "月", // B
    "金", // C
    "木", // D
    "水", // E
    "火", // F
    "土", // G
    "竹", // H
    "戈", // I
    "十", // J
    "大", // K
    "中", // L
    "一", // M
    "弓", // N
    "人", // O
    "心", // P
    "手", // Q
    "口", // R
    "尸", // S
    "廿", // T
    "山", // U
    "女", // V
    "田", // W
    "難", // X
    "卜", // Y
    "重", // Z (wildcard)
];

/// Ranking strategy for two-key Sucheng (`ShapeMode::Sucheng`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuchengRankMode {
    /// Deterministic fixed order (`weight DESC, codepoint ASC`).
    TraditionalFixed,
    /// Keeps deterministic fallback order while boosting top 1–2 contextually
    /// coherent characters via attached `Lexicon` (`pairs`/`assoc` or `segment_context`).
    SmartContext,
}

/// Shape-code decoding mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeMode {
    /// Full Cangjie (up to 5 keys `a..=y`, plus `z` wildcard in positions `1..=4`).
    Cangjie,
    /// Two-key Sucheng (first + last key of Cangjie code, `a..=y`).
    Sucheng(SuchengRankMode),
}

/// Maps an ASCII letter (`a..=z` or `A..=Z`) to its Cangjie radical label.
///
/// # Examples
///
/// ```
/// use meowpuut_core::cangjie::radical_label;
///
/// assert_eq!(radical_label(b'a'), Some("日"));
/// assert_eq!(radical_label(b'Y'), Some("卜"));
/// assert_eq!(radical_label(b'z'), Some("重"));
/// assert_eq!(radical_label(b'1'), None);
/// ```
#[inline]
pub fn radical_label(key: u8) -> Option<&'static str> {
    let low = key.to_ascii_lowercase();
    if low.is_ascii_lowercase() {
        Some(RADICAL_LABELS[usize::from(low - b'a')])
    } else {
        None
    }
}

/// Formats ASCII Cangjie keystrokes into radical labels (e.g. `"ab"` -> `"日月"`).
///
/// Clears `out` before writing. Non-letter bytes are copied verbatim.
///
/// # Examples
///
/// ```
/// use meowpuut_core::cangjie::format_radical_preedit;
///
/// let mut out = String::new();
/// format_radical_preedit("azc", &mut out);
/// assert_eq!(out, "日重金");
/// ```
pub fn format_radical_preedit(input: &str, out: &mut String) {
    out.clear();
    for byte in input.bytes() {
        if let Some(label) = radical_label(byte) {
            out.push_str(label);
        } else {
            out.push(char::from(byte));
        }
    }
}
