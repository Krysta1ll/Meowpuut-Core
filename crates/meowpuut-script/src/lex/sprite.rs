//! The sprite layer's two units (LANGUAGE.md §3.2a).
//!
//! They exist so that `7x5` and `.11..1.` never meet the program layer's
//! number rules, where the first is a number with an unknown unit and the
//! second splits into `.11`, `..`, `1.`.

use super::token::SpriteSize;

/// `SIZE`: `[0-9]+x[0-9]+` with nothing around it. A side too large for the
/// type saturates; the side limit is the parser's and the host's (`E-SPR-001`).
pub fn sprite_size(text: &str) -> Option<SpriteSize> {
    let (w, h) = text.split_once('x')?;
    Some(SpriteSize { w: side(w)?, h: side(h)? })
}

fn side(digits: &str) -> Option<u16> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(digits.bytes().fold(0u16, |n, b| n.saturating_mul(10).saturating_add(u16::from(b - b'0'))))
}

/// `PIXELROW`: the line, trimmed, is `[.1-9a-f]+`. `.` is 0 (transparent), a
/// digit or `a`–`f` is its palette index (`a` = 10 … `f` = 15). The host's
/// palette size is the checker's (`E-SPR-001`). `None` for anything else,
/// including an empty line and a line with blanks or other characters inside.
pub fn pixel_row(text: &str) -> Option<Vec<u8>> {
    let row = text.trim();
    if row.is_empty() {
        return None;
    }
    row.bytes()
        .map(|b| match b {
            b'.' => Some(0),
            b'1'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        })
        .collect()
}
