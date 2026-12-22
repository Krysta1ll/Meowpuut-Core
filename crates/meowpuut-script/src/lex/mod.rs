//! The three lexical layers (LANGUAGE.md §3).
//!
//! The layer is chosen by the item a piece of text belongs to, so lexing is
//! driven by the caller (the item scanner of `parse`), one range at a time:
//!
//! * **Top level and declaration layer (§3.1).** Line-based. [`lines`] splits
//!   a range into lines, [`classify_top_line`] is the top-level classifier of
//!   §4 rule 6 (is this line the start of an item, a comment, blank, or
//!   chat?), [`crate::ast::BlockName::from_head`] is the block-head table, and
//!   [`scan_slots`] finds each balanced `${ … }` and its unit in a
//!   declaration line.
//! * **Program layer (§3.2).** [`lex_program`] turns a byte range into
//!   [`token::Token`]s, with `Newline` tokens kept, numbers before unit
//!   conversion, `..` taking priority over a decimal point (§4 rule 8), and
//!   the glued-`%` exception.
//! * **Sprite layer (§3.2a).** [`sprite_size`] and [`pixel_row`].
//!
//! Every function here is total: any text and any range give a result, and
//! every span points into the source that was passed in.

mod chars;
mod line;
mod program;
mod slot;
mod sprite;
pub mod token;

pub use line::{classify_top_line, lines, ItemStart, PetHead, TopLine, PET_ITEM_KEYWORDS};
pub use program::lex_program;
pub(crate) use program::rgba_of;
pub(crate) use slot::closing_brace as slot_close;
pub use slot::{scan_slots, RawSegment};
pub use sprite::{pixel_row, sprite_size};
pub use token::{Keyword, Rgba, SpriteSize, Token, TokenKind, Unit, RESERVED_NAMESPACES};

/// The bidirectional controls of LANGUAGE.md §3.2: embeddings and overrides
/// (U+202A–202E), isolates (U+2066–2069), the marks U+200E/200F and the
/// Arabic letter mark U+061C.
pub fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}')
}

/// `[A-Za-z_]`
pub(crate) fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

/// `[A-Za-z0-9_]`
pub(crate) fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Whether the whole text is one identifier, `[A-Za-z_][A-Za-z0-9_]*`.
pub(crate) fn is_ident(text: &str) -> bool {
    let mut bytes = text.bytes();
    bytes.next().is_some_and(is_ident_start) && bytes.all(is_ident_continue)
}
