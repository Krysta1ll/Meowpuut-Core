//! The syntax tree of a `@meow 8.0` file (LANGUAGE.md §4), with spans.
//!
//! This is what `parse` produces and `fmt`, `check`, `fold` and `expand`
//! read. It holds what was written, after the lossless spelling repairs of
//! §13: there are no parentheses nodes (the formatter re-derives them), a
//! trailing comma leaves no trace, and `40%` is already `0.4`. It does not
//! hold meaning: names are unresolved and types unchecked.
//!
//! * [`decl`]: the declaration layer: legacy blocks, slots, generators,
//!   `cart`/`kit` entries, sprites.
//! * [`program`]: program-layer items and type expressions.
//! * [`expr`]: statements, places and expressions.

pub mod decl;
pub mod expr;
pub mod pet;
pub mod program;

pub use decl::*;
pub use expr::*;
pub use pet::*;
pub use program::*;

use crate::host::HostId;
use crate::span::{Span, Spanned};

/// An identifier as written. The parser guarantees the shape
/// `[A-Za-z_][A-Za-z0-9_]*` and the 32-character limit; whether the name is
/// reserved or known is the checker's question.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

impl Ident {
    pub fn new(name: impl Into<String>, span: Span) -> Ident {
        Ident { name: name.into(), span }
    }
}

/// `<major>.<minor>` of the header (§2.1). `8` reads as `8.0`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Version {
    pub major: u16,
    pub minor: u16,
}

/// The `base` of the header. Its meaning is the legacy path's.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Base {
    Current,
    Classic,
    Pixel,
}

impl Base {
    pub const fn as_str(self) -> &'static str {
        match self {
            Base::Current => "current",
            Base::Classic => "classic",
            Base::Pixel => "pixel",
        }
    }

    pub fn from_text(text: &str) -> Option<Base> {
        [Base::Current, Base::Classic, Base::Pixel].into_iter().find(|b| b.as_str() == text)
    }
}

/// The header line: `@meow <major>.<minor> [base …] [for <host>]`.
///
/// `version` is `None` when the line has none (legacy route). `host` is `None`
/// when `for` is absent, which means `keyboard.theme`; an alias has already
/// been resolved to the full id (`N-NRM-003`).
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub span: Span,
    pub version: Option<Spanned<Version>>,
    pub base: Option<Spanned<Base>>,
    pub host: Option<Spanned<HostId>>,
}

/// Text after the script's end that was ignored (§4 rule 6, `W-SYN-008`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrailingChat {
    /// From the first ignored line to the end of the script.
    pub span: Span,
    /// How many lines in it looked like the start of an item.
    pub dropped_items: u32,
}

/// One parsed file.
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub header: Header,
    /// In source order. Order carries no meaning (§4 rule 10).
    pub items: Vec<Item>,
    pub trailing: Option<TrailingChat>,
    /// How many [`ExprId`]s the parser handed out; side tables are this long.
    pub expr_count: u32,
    /// How many [`LoopId`]s the parser handed out.
    pub loop_count: u32,
}

/// A top-level item.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub span: Span,
    pub kind: ItemKind,
}

/// The twelve item forms of the grammar, and the pet-host items.
#[derive(Clone, Debug, PartialEq)]
pub enum ItemKind {
    /// A legacy declarative block: `palette light { … }`.
    Decl(DeclBlock),
    Cart(EntryBlock),
    Kit(EntryBlock),
    Params(Vec<ParamDecl>),
    Struct(StructDecl),
    Let(Binding),
    Fn(FnDecl),
    State(Vec<Field>),
    Save(Vec<SaveField>),
    Sprite(SpriteDecl),
    Handler(Handler),
    View(ViewDecl),
    /// An item of `pet.outfit` or `pet.pattern` (PET_OUTFIT §2.2, §3.2).
    Pet(PetItem),
}

impl ItemKind {
    /// True for the items that make a file a program rather than data: every
    /// form except legacy blocks, `cart` and `kit` (§7, tier T0). Such a file
    /// has the 32 KiB source limit instead of 64 KiB (§3.4).
    pub fn is_program_layer(&self) -> bool {
        !matches!(self, ItemKind::Decl(_) | ItemKind::Cart(_) | ItemKind::Kit(_))
    }
}

/// The keywords that open a new-style top-level item. Compatibility rule C3:
/// none of them may equal a legacy block name or alias (tested).
pub const ITEM_KEYWORDS: [&str; 11] =
    ["cart", "kit", "params", "struct", "let", "fn", "state", "save", "sprite", "on", "view"];
