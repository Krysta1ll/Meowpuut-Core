//! The items of the two pet hosts (PET_OUTFIT §2.2, §3.2): declaration-line
//! blocks (`outfit`, `fabric`, `wear`, `garment`, `cloth`), `panel` with its
//! program body, and the one-line `seam` and `pin`.

use super::{Block, DeclLine, Ident};
use crate::lex::PetHead;
use crate::span::{Span, Spanned};

/// `IDENT ":" WORDS` with `${…}` slots: one declaration line (L§ `entry`).
#[derive(Clone, Debug, PartialEq)]
pub struct PetEntry {
    pub key: Ident,
    /// The value after `:`, with its slots cut out.
    pub value: DeclLine,
}

/// `outfit { }`, `fabric name { }`, `wear slot { }`, `garment { }`,
/// `cloth name { }`.
#[derive(Clone, Debug, PartialEq)]
pub struct PetBlock {
    pub head: Spanned<PetHead>,
    /// The name after the head word; `None` for `outfit` and `garment`.
    pub name: Option<Ident>,
    pub entries: Vec<PetEntry>,
}

impl PetBlock {
    /// The entry with this key, the first when it is written twice.
    pub fn entry(&self, key: &str) -> Option<&PetEntry> {
        self.entries.iter().find(|e| e.key.name == key)
    }
}

/// `panel name(edge, …) { entries… statements… }`.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelDecl {
    pub name: Ident,
    pub edges: Vec<Ident>,
    /// `region`, `inside`, `cloth`, `place`: before any statement.
    pub entries: Vec<PetEntry>,
    pub body: Block,
}

/// `panel.edge` in a `seam` or `pin`.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeRef {
    pub panel: Ident,
    pub edge: Ident,
}

impl EdgeRef {
    pub fn span(&self) -> Span {
        self.panel.span.join(self.edge.span)
    }
}

/// `seam a.e ~ b.f [gather g] [flip]`.
#[derive(Clone, Debug, PartialEq)]
pub struct SeamDecl {
    pub a: EdgeRef,
    pub b: EdgeRef,
    pub gather: Option<Spanned<f64>>,
    pub flip: bool,
}

/// `pin a.e to Bone`.
#[derive(Clone, Debug, PartialEq)]
pub struct PinDecl {
    pub edge: EdgeRef,
    pub bone: Ident,
}

/// An item of `pet.outfit` or `pet.pattern`.
#[derive(Clone, Debug, PartialEq)]
pub enum PetItem {
    Block(PetBlock),
    Panel(PanelDecl),
    Seam(SeamDecl),
    Pin(PinDecl),
}

impl PetItem {
    /// Whether the item belongs to `pet.outfit` (else `pet.pattern`).
    pub fn outfit_host(&self) -> bool {
        matches!(self, PetItem::Block(b) if b.head.node.outfit_host())
    }

    pub fn word(&self) -> &'static str {
        match self {
            PetItem::Block(b) => b.head.node.word(),
            PetItem::Panel(_) => "panel",
            PetItem::Seam(_) => "seam",
            PetItem::Pin(_) => "pin",
        }
    }
}
