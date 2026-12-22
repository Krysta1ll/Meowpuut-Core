//! Declaration-layer syntax: legacy blocks with slots and generators,
//! `cart`/`kit` entry blocks, and sprites (LANGUAGE.md §3.1, §3.2a, §4, §9).

use super::{Expr, Ident};
use crate::lex::SpriteSize;
use crate::span::{Span, Spanned};

/// The thirteen legacy blocks, by canonical name.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum BlockName {
    Surface,
    PaletteLight,
    PaletteDark,
    Palette,
    Keycap,
    Layers,
    Motifs,
    DeckShader,
    CapShader,
    Rigs,
    Effects,
    Layout,
    Type,
    /// `feel { … }`: sounds, haptics and the cues that play them (THM `FEEL`); see `theme_feel`.
    Feel,
    /// `hint { … }`: what the theme says for THM `HINT`.
    Hint,
    /// `env { … }`: tones picked by the keyboard's quantized environment.
    Env,
}

impl BlockName {
    /// Every spelling the legacy parser accepts, lower-cased with inner
    /// whitespace folded to one space, and the block it means (§4,
    /// `BLOCKHEAD`). This is the Core copy of the alias table; once the three
    /// skin crates converge (milestone L0) the trunk's table wins.
    pub const ALIASES: [(&'static str, BlockName); 31] = [
        ("surface", BlockName::Surface),
        ("palette light", BlockName::PaletteLight),
        ("light palette", BlockName::PaletteLight),
        ("palette dark", BlockName::PaletteDark),
        ("dark palette", BlockName::PaletteDark),
        ("palette", BlockName::Palette),
        ("keycap", BlockName::Keycap),
        ("keycaps", BlockName::Keycap),
        ("keys", BlockName::Keycap),
        ("layers", BlockName::Layers),
        ("layer", BlockName::Layers),
        ("motifs", BlockName::Motifs),
        ("motif", BlockName::Motifs),
        ("deckshader", BlockName::DeckShader),
        ("deck shader", BlockName::DeckShader),
        ("shader", BlockName::DeckShader),
        ("capshader", BlockName::CapShader),
        ("cap shader", BlockName::CapShader),
        ("keycapshader", BlockName::CapShader),
        ("keyshader", BlockName::CapShader),
        ("rigs", BlockName::Rigs),
        ("rig", BlockName::Rigs),
        ("effects", BlockName::Effects),
        ("effect", BlockName::Effects),
        ("layout", BlockName::Layout),
        ("type", BlockName::Type),
        ("typography", BlockName::Type),
        ("font", BlockName::Type),
        ("feel", BlockName::Feel),
        ("hint", BlockName::Hint),
        ("env", BlockName::Env),
    ];

    /// The block a head means: one or two words, case-insensitive, inner
    /// whitespace folded (§4). `None` for anything else.
    pub fn from_head(head: &str) -> Option<BlockName> {
        let mut folded = String::new();
        for word in head.split_whitespace().take(3) {
            if !folded.is_empty() {
                folded.push(' ');
            }
            folded.push_str(&word.to_ascii_lowercase());
        }
        BlockName::ALIASES.iter().find(|(alias, _)| *alias == folded).map(|&(_, name)| name)
    }

    /// The name the formatter prints and the legacy parser reports.
    pub const fn canonical(self) -> &'static str {
        match self {
            BlockName::Surface => "surface",
            BlockName::PaletteLight => "palette light",
            BlockName::PaletteDark => "palette dark",
            BlockName::Palette => "palette",
            BlockName::Keycap => "keycap",
            BlockName::Layers => "layers",
            BlockName::Motifs => "motifs",
            BlockName::DeckShader => "deckShader",
            BlockName::CapShader => "capShader",
            BlockName::Rigs => "rigs",
            BlockName::Effects => "effects",
            BlockName::Layout => "layout",
            BlockName::Type => "type",
            BlockName::Feel => "feel",
            BlockName::Hint => "hint",
            BlockName::Env => "env",
        }
    }

    /// The two blocks that hold a shader: a `use` line or a legacy C body.
    pub const fn is_shader(self) -> bool {
        matches!(self, BlockName::DeckShader | BlockName::CapShader)
    }

    /// The three list blocks a generator may appear in (§4 rule 5).
    pub const fn allows_generators(self) -> bool {
        matches!(self, BlockName::Layers | BlockName::Motifs | BlockName::Rigs)
    }
}

/// `BLOCKHEAD [ "@" PCT ] "{" declBody "}"`.
#[derive(Clone, Debug, PartialEq)]
pub struct DeclBlock {
    pub name: Spanned<BlockName>,
    /// The percent after `@` in the head (`38%` is 38), from 0 to 100.
    pub opacity: Option<Spanned<f64>>,
    pub body: DeclBody,
}

/// What a legacy block holds.
#[derive(Clone, Debug, PartialEq)]
pub enum DeclBody {
    /// Lines of the 2.1–6.0 grammar, with slots, generators and `use` lines.
    Lines(Vec<DeclNode>),
    /// The raw text of a C-style shader body: everything between the block's
    /// braces, containing `float4 meowShader(` or `float4 meowCapShader(`
    /// (§10.6). Only in `deckShader` and `capShader`.
    LegacyShader(Span),
}

/// One entry of a block body. Where each may appear (generators only in list
/// blocks, `use` only in shader blocks) is checked, not encoded.
#[derive(Clone, Debug, PartialEq)]
pub enum DeclNode {
    Line(DeclLine),
    /// `for i in a..b { … }`
    For(GenFor),
    /// `if cond { … }`
    If(GenIf),
    /// `use name`
    Use(Ident),
}

/// One line of the legacy grammar: raw text with slots cut out of it. Raw
/// segments and slots alternate in source order and together cover the line.
#[derive(Clone, Debug, PartialEq)]
pub struct DeclLine {
    pub span: Span,
    pub segments: Vec<DeclSegment>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DeclSegment {
    /// Text handed to the legacy parser as it is.
    Raw(Span),
    Slot(Slot),
}

/// A unit written right after a slot's closing brace: `${v}%`, `${tilt}deg`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SlotUnit {
    Percent,
    X,
    Pt,
    Px,
    Deg,
    Rad,
    Ms,
    S,
}

impl SlotUnit {
    pub const ALL: [SlotUnit; 8] = [
        SlotUnit::Percent,
        SlotUnit::X,
        SlotUnit::Pt,
        SlotUnit::Px,
        SlotUnit::Deg,
        SlotUnit::Rad,
        SlotUnit::Ms,
        SlotUnit::S,
    ];

    pub const fn suffix(self) -> &'static str {
        match self {
            SlotUnit::Percent => "%",
            SlotUnit::X => "x",
            SlotUnit::Pt => "pt",
            SlotUnit::Px => "px",
            SlotUnit::Deg => "deg",
            SlotUnit::Rad => "rad",
            SlotUnit::Ms => "ms",
            SlotUnit::S => "s",
        }
    }
}

/// `"${" expr "}" [ UNIT ]`
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    /// From `$` to the end of the unit.
    pub span: Span,
    pub expr: Expr,
    pub unit: Option<Spanned<SlotUnit>>,
}

/// `"for" IDENT "in" expr ".." expr "{" … "}"` in a list block.
#[derive(Clone, Debug, PartialEq)]
pub struct GenFor {
    pub id: super::LoopId,
    pub span: Span,
    pub var: Ident,
    pub lo: Expr,
    pub hi: Expr,
    pub body: Vec<DeclNode>,
}

/// `"if" expr "{" … "}"` in a list block.
#[derive(Clone, Debug, PartialEq)]
pub struct GenIf {
    pub span: Span,
    pub cond: Expr,
    pub body: Vec<DeclNode>,
}

/// The body of `cart { }` or `kit { }`.
#[derive(Clone, Debug, PartialEq)]
pub struct EntryBlock {
    pub entries: Vec<Entry>,
}

/// A declaration-layer value, parsed before checking the host-specific domain.
#[derive(Clone, Debug, PartialEq)]
pub enum CartValue {
    Words(Vec<String>),
    Integer(u32),
    Points(f64),
    Colors { light: crate::lex::Rgba, dark: Option<crate::lex::Rgba> },
    Invalid,
}

impl CartValue {
    pub(crate) fn cart(text: &str) -> Self {
        match text.parse() {
            Ok(n) => Self::Integer(n),
            Err(_) => Self::Words(text.split(|c: char| c.is_whitespace() || c == ',')
                .filter(|w| !w.is_empty()).map(str::to_owned).collect()),
        }
    }
}

/// Keep the spelling for formatting even when the host rejects the value.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: Ident,
    pub value: Span,
    pub spelling: String,
    pub parsed: CartValue,
}

/// One row of a sprite: `.` is 0 (transparent), `1`–`7` are palette indices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PixelRow {
    pub span: Span,
    pub cells: Vec<u8>,
}

/// `"sprite" IDENT SIZE "[" expr { "," expr } "]" "{" { PIXELROW } "}"`
#[derive(Clone, Debug, PartialEq)]
pub struct SpriteDecl {
    pub name: Ident,
    pub size: Spanned<SpriteSize>,
    pub palette: Vec<Expr>,
    pub rows: Vec<PixelRow>,
}
