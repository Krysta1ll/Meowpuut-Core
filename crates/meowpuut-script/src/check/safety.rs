//! The safety gate of §7 step 12, pattern part: every string literal and
//! every declared identifier. The brand and game word lists belong to the
//! legacy pipeline (`ugc_safety.rs`, SPEC_NOTES 19) and are
//! injected through [`super::Gate`]; with none, `E-SAF-002` never fires.

use super::{Cx, Gate};
use crate::diag::{Code, Diagnostic};
use crate::span::Span;

pub(crate) fn gate(cx: &mut Cx<'_, '_>, gate: Gate<'_>, literal_policy: &dyn Fn(&str) -> Option<String>) {
    let mut strings = std::mem::take(&mut cx.strings);
    strings.sort_by_key(|(span, _)| *span);
    strings.dedup_by_key(|(span, _)| *span);
    for (span, text) in &strings {
        if let Some(why) = blocked_literal(text, gate).map(str::to_owned).or_else(|| literal_policy(text)) {
            cx.push(
                Diagnostic::new(Code::ESaf001, *span, format!("this literal is blocked: {why}"))
                    .fix("remove the address, handle, brand, emoji or long number from the text."),
            );
        }
    }
    let idents = std::mem::take(&mut cx.idents);
    for (span, name) in &idents {
        blocked_ident(cx, *span, name, gate);
    }
}

fn blocked_ident(cx: &mut Cx<'_, '_>, span: Span, name: &str, gate: Gate<'_>) {
    if gate.blocked.iter().any(|w| !w.is_empty() && w.eq_ignore_ascii_case(name)) {
        cx.push(
            Diagnostic::new(Code::ESaf002, span, format!("`{name}` is on the brand and game name list"))
                .fix("rename it to describe what it does."),
        );
    }
}

/// Why a literal is blocked, or `None`. Patterns are matched on the
/// literal's skeleton (§7 step 12), so look-alike and invisible characters
/// do not hide an address, a handle or a number; emoji on the raw text.
pub fn blocked_literal(text: &str, gate: Gate<'_>) -> Option<&'static str> {
    if text.chars().any(is_emoji) {
        return Some("it contains an emoji");
    }
    let skel = skeleton(text);
    if skel.contains("://") || skel.contains("www.") || [".com", ".net", ".org", ".io"].iter().any(|t| skel.contains(t)) {
        return Some("it looks like a web address");
    }
    let chars: Vec<char> = skel.chars().collect();
    if chars.windows(2).any(|w| matches!(w, ['@', c] if c.is_alphanumeric() || *c == '_')) {
        return Some("it looks like an `@handle`");
    }
    let mut run = 0u32;
    for c in &chars {
        run = if c.is_ascii_digit() { run.saturating_add(1) } else { 0 };
        if run >= 7 {
            return Some("it has seven or more digits in a row");
        }
    }
    if gate.blocked.iter().any(|w| !w.is_empty() && skel.contains(&skeleton(w))) {
        return Some("it contains a blocked word");
    }
    None
}

/// Apply NFKC before the additional §7 step 12 punctuation, digit and case folds.
fn skeleton(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in super::unicode::nfkc(text).chars() {
        if is_invisible(c) {
            continue;
        }
        out.extend(fold(c).to_lowercase());
    }
    out
}

/// Default-ignorable code points: zero-width, joiners, bidi controls,
/// variation selectors, fillers and tags.
fn is_invisible(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00AD | 0x034F | 0x061C | 0x115F..=0x1160 | 0x17B4..=0x17B5 | 0x180B..=0x180F | 0x200B..=0x200F
            | 0x202A..=0x202E | 0x2060..=0x206F | 0x3164 | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xE0000..=0xE0FFF
    )
}

/// One character's ASCII stand-in, or itself.
fn fold(c: char) -> char {
    let cp = u32::from(c);
    match cp {
        // Look-alikes of `.`, `@`, `/`, `:`.
        0x3002 | 0xFF61 | 0x2024 | 0xFE52 | 0x0701 | 0x0702 | 0x06D4 | 0x2E3C | 0x00B7 | 0x30FB | 0x2219 | 0x22C5 => '.',
        0xFE6B => '@',
        0x2215 | 0x2044 | 0x29F8 | 0x2571 => '/',
        0xFE13 | 0xFE55 | 0x2236 | 0xA789 | 0x02D0 | 0x0589 => ':',
        // Any other numeric character (Arabic-Indic, Devanagari, circled,
        // superscript digits, …) counts as a digit for the 7-digit rule.
        _ if c.is_ascii() => c,
        _ => super::unicode::decimal(c).unwrap_or(if c.is_numeric() { '0' } else { c }),
    }
}

/// Emoji: the pictographic blocks, the `Emoji_Presentation` characters
/// outside them, keycaps, the emoji variation selector, the joiner and tag
/// characters of flag sequences.
fn is_emoji(c: char) -> bool {
    matches!(
        u32::from(c),
        0x1F000..=0x1FAFF
            | 0x2600..=0x27BF
            | 0x2B00..=0x2BFF
            | 0x231A..=0x231B
            | 0x23E9..=0x23EC
            | 0x23F0
            | 0x23F3
            | 0x25FD..=0x25FE
            | 0x20E3
            | 0xFE0F
            | 0x200D
            | 0xE0020..=0xE007F
    )
}
