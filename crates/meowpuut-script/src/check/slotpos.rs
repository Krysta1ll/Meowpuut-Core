//! The slot position table (§3.1 rule 1): for a slot in a legacy line, which
//! reader the legacy parser uses at that position. Read from the Core copy
//! of `ugc_dsl.rs` (`parse_palette_block`, `parse_surface_block`,
//! `parse_keycap_block`, `parse_motif_line`, `parse_layer_line`,
//! `parse_rig_line`). A position not in the table accepts no slot
//! (`E-SLT-001`); `effects`, `layout` and `type` have no entries yet
//! (SPEC_NOTES 61).

use crate::ast::{BlockName, DeclLine, DeclSegment, SlotUnit};

/// How the legacy parser reads the number or colour at a position.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SlotKind {
    /// `parse_pct_or_unit`: a slot here must carry `%` or `x` (rule 2).
    PctOrUnit,
    /// An angle: `deg` or no unit.
    Deg,
    /// A whole number, no unit.
    Int,
    /// A number whose legacy reader strips this unit: it or no unit.
    Plain(SlotUnit),
    /// One colour.
    Color,
    /// A colour of a `#light / #dark` position, where `scheme(a, b)` fits
    /// (rule 5).
    ColorPair,
}

impl SlotKind {
    pub fn is_colour(self) -> bool {
        matches!(self, SlotKind::Color | SlotKind::ColorPair)
    }

    /// Whether the unit written after the slot fits (`E-SLT-004`).
    pub fn accepts(self, unit: Option<SlotUnit>) -> bool {
        match (self, unit) {
            (SlotKind::PctOrUnit, Some(u)) => matches!(u, SlotUnit::Percent | SlotUnit::X),
            (SlotKind::PctOrUnit, None) => false,
            (_, None) => true,
            (SlotKind::Deg, Some(u)) => u == SlotUnit::Deg,
            (SlotKind::Plain(want), Some(u)) => u == want,
            (SlotKind::Int | SlotKind::Color | SlotKind::ColorPair, Some(_)) => false,
        }
    }

    /// What a message says the position takes.
    pub fn units_text(self) -> String {
        match self {
            SlotKind::PctOrUnit => "`%` or `x` right after the slot".into(),
            SlotKind::Deg => "`deg` or no unit".into(),
            SlotKind::Plain(u) => format!("`{}` or no unit", u.suffix()),
            SlotKind::Int | SlotKind::Color | SlotKind::ColorPair => "no unit".into(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tok<'s> {
    Word(&'s str),
    Slot(usize),
}

/// The kind of the `slot`-th slot of a line in `block`, or `None` when the
/// table has no entry for that position.
pub(crate) fn kind(source: &str, block: BlockName, line: &DeclLine, slot: usize) -> Option<SlotKind> {
    let mut toks: Vec<Tok<'_>> = Vec::new();
    let mut n = 0usize;
    for seg in &line.segments {
        match seg {
            DeclSegment::Raw(span) => {
                for w in span.slice(source).split_whitespace() {
                    match w.split_once(':') {
                        Some((k, rest)) if toks.is_empty() => {
                            toks.push(Tok::Word(k));
                            toks.push(Tok::Word(":"));
                            if !rest.is_empty() {
                                toks.push(Tok::Word(rest));
                            }
                        }
                        _ => toks.push(Tok::Word(w)),
                    }
                }
            }
            DeclSegment::Slot(_) => {
                toks.push(Tok::Slot(n));
                n = n.saturating_add(1);
            }
        }
    }
    let at = toks.iter().position(|t| *t == Tok::Slot(slot))?;
    let first = match toks.first() {
        Some(Tok::Word(w)) => *w,
        _ => "",
    };
    let (key, value) = match toks.get(1) {
        Some(Tok::Word(":")) => (Some(first), toks.get(2..).unwrap_or(&[])),
        _ => (None, toks.as_slice()),
    };
    let at = if key.is_some() { at.checked_sub(2)? } else { at };
    match block {
        BlockName::PaletteLight | BlockName::PaletteDark | BlockName::Palette => palette(key?, value, at),
        BlockName::Surface => surface(key?, value, at),
        BlockName::Keycap => keycap(first, key, value, at),
        BlockName::Motifs => list(value, at, &MOTIF),
        BlockName::Rigs => list(value, at, &RIG),
        BlockName::Layers => {
            let dots = matches!(first, "dots" | "polka" | "halftone");
            list(value, at, if dots { &LAYER_DOTS } else { &LAYER })
        }
        _ => None,
    }
}

fn word<'s>(toks: &[Tok<'s>], i: Option<usize>) -> Option<&'s str> {
    match toks.get(i?) {
        Some(Tok::Word(w)) => Some(w),
        _ => None,
    }
}

fn palette(key: &str, toks: &[Tok<'_>], at: usize) -> Option<SlotKind> {
    match key {
        "deck" if toks.iter().take(at).any(|t| *t == Tok::Word("@")) => Some(SlotKind::Deg),
        "deck" | "bar" | "pill" | "keys" => Some(SlotKind::Color),
        _ => None,
    }
}

fn surface(key: &str, toks: &[Tok<'_>], at: usize) -> Option<SlotKind> {
    let prev = word(toks, at.checked_sub(1));
    match (key, prev) {
        ("material", _) if at == 1 => Some(SlotKind::PctOrUnit),
        ("shader", Some("speed" | "scale")) => Some(SlotKind::Plain(SlotUnit::X)),
        ("shader", Some("/")) => Some(SlotKind::Color),
        ("circadian", Some("warmth" | "shift")) => Some(SlotKind::PctOrUnit),
        ("circadian", Some("dawn" | "noon" | "day" | "dusk" | "sunset" | "night" | "midnight")) => Some(SlotKind::Color),
        _ => None,
    }
}

fn keycap(first: &str, key: Option<&str>, toks: &[Tok<'_>], at: usize) -> Option<SlotKind> {
    let prev = word(toks, at.checked_sub(1));
    let pair = if word(toks, at.checked_add(1)) == Some("/") { SlotKind::Color } else { SlotKind::ColorPair };
    match (first, key, prev) {
        ("artisan", _, Some("accent" | "color")) => Some(pair),
        ("artisan", _, Some("/")) => Some(SlotKind::Color),
        ("artisan", _, Some("resin" | "depth")) => Some(SlotKind::PctOrUnit),
        ("override", _, Some("fill" | "fill2" | "text" | "border" | "glow" | "->")) => Some(SlotKind::Color),
        ("override", _, Some("r" | "radius")) => Some(SlotKind::Plain(SlotUnit::Pt)),
        (_, Some("sculpt"), Some("depth")) => Some(SlotKind::Plain(SlotUnit::Pt)),
        (_, Some("sculpt"), Some("skirt")) => Some(pair),
        (_, Some("sculpt"), Some("/")) => Some(SlotKind::Color),
        (_, Some("sculpt"), Some("light")) => Some(SlotKind::Deg),
        (_, Some("sculpt"), Some("subsurface")) => Some(SlotKind::PctOrUnit),
        ("artisan" | "override", _, _) | (_, Some("sculpt"), _) => None,
        (_, None | Some("style"), Some("r" | "radius" | "border")) => Some(SlotKind::Plain(SlotUnit::Pt)),
        (_, None | Some("style"), Some("opacity" | "shadow")) => Some(SlotKind::PctOrUnit),
        _ => None,
    }
}

/// A keyword of a list line, how many values follow it and their kind
/// (`None`: a word, never a slot).
type Keyword = (&'static str, usize, Option<SlotKind>);

const PCT: Option<SlotKind> = Some(SlotKind::PctOrUnit);
const X: Option<SlotKind> = Some(SlotKind::Plain(SlotUnit::X));
const DEG: Option<SlotKind> = Some(SlotKind::Deg);

const MOTIF: [Keyword; 5] = [("at", 2, PCT), ("scale", 1, X), ("rot", 1, DEG), ("rotation", 1, DEG), ("angle", 1, DEG)];
const RIG: [Keyword; 4] = [("at", 2, PCT), ("scale", 1, X), ("gain", 1, X), ("bind", 1, None)];
const LAYER: [Keyword; 21] = [
    ("at", 2, PCT),
    ("size", 2, PCT),
    ("from", 2, PCT),
    ("to", 2, PCT),
    ("r", 1, PCT),
    ("radius", 1, PCT),
    ("stroke", 1, Some(SlotKind::Plain(SlotUnit::Pt))),
    ("y", 1, PCT),
    ("amp", 1, PCT),
    ("amplitude", 1, PCT),
    ("spacing", 1, PCT),
    ("width", 1, PCT),
    ("freq", 1, X),
    ("frequency", 1, X),
    ("speed", 1, X),
    ("phase", 1, Some(SlotKind::Plain(SlotUnit::Rad))),
    ("count", 1, Some(SlotKind::Int)),
    ("seed", 1, Some(SlotKind::Int)),
    ("angle", 1, DEG),
    ("anim", 1, None),
    ("metallic", 0, None),
];
/// `dots`, `polka` and `halftone` read `r` in points.
const LAYER_DOTS: [Keyword; 21] = {
    let mut table = LAYER;
    table[4] = ("r", 1, Some(SlotKind::Plain(SlotUnit::Pt)));
    table[5] = ("radius", 1, Some(SlotKind::Plain(SlotUnit::Pt)));
    table
};

/// A motif, layer or rig line: `kind [keyword values…] [#light [/ #dark]]
/// [@ opacity]`.
fn list(toks: &[Tok<'_>], at: usize, keywords: &[Keyword]) -> Option<SlotKind> {
    if at == 0 {
        return None;
    }
    let keyword = |i: Option<usize>| word(toks, i).and_then(|w| keywords.iter().find(|k| k.0 == w));
    let opacity = toks.iter().position(|t| *t == Tok::Word("@"));
    if let Some(o) = opacity {
        if at > o {
            return (at == o.saturating_add(1)).then_some(SlotKind::PctOrUnit);
        }
    }
    if let Some(&(_, 1.., kind)) = keyword(at.checked_sub(1)) {
        return kind;
    }
    if let Some(&(_, 2, kind)) = keyword(at.checked_sub(2)) {
        if keyword(at.checked_sub(1)).is_none() {
            return kind;
        }
    }
    let end = opacity.unwrap_or(toks.len());
    if at.saturating_add(1) == end {
        return Some(if word(toks, at.checked_sub(1)) == Some("/") { SlotKind::Color } else { SlotKind::ColorPair });
    }
    if at.saturating_add(3) == end && word(toks, at.checked_add(1)) == Some("/") {
        return Some(SlotKind::Color);
    }
    None
}
