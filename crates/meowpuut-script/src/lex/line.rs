//! Lines, and the top-level line classifier of LANGUAGE.md §4 rule 6.

use super::{is_ident, is_ident_start, sprite_size};
use crate::ast::BlockName;
use crate::diag::Code;
use crate::span::Span;

/// One span per line of `range`, without the line ending (`\n` or `\r\n`).
/// A range that is out of bounds or not on character boundaries has no lines.
pub fn lines(source: &str, range: Span) -> Vec<Span> {
    let start = range.start as usize;
    let Some(text) = source.get(start..range.end as usize) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut offset = start;
    for piece in text.split_inclusive('\n') {
        let body = piece.strip_suffix('\n').unwrap_or(piece);
        let body = body.strip_suffix('\r').unwrap_or(body);
        out.push(Span::new(offset, offset.saturating_add(body.len())));
        offset = offset.saturating_add(piece.len());
    }
    out
}

/// What a line at brace depth 0 is (§4 rule 6).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TopLine {
    Blank,
    /// The whole line is a `//` or `#` comment (§3).
    Comment,
    /// The line has the shape of the start of an item.
    Item(ItemStart),
    /// Anything else: chat, or a line with `{` whose head is not known
    /// (`E-SYN-004` is the parser's call).
    Other,
}

/// The shape a line was recognised by. Recognising a shape promises nothing
/// about the rest of the item.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ItemStart {
    /// A legacy block head, optionally with `@ N%`, before `{`.
    Block(BlockName),
    Cart,
    Kit,
    Params,
    State,
    Save,
    /// `struct Name {`
    Struct,
    /// `fn name(` … `{`
    Fn,
    /// `on name {` or `on name() {`
    On,
    /// `view {` or `view name {`
    View,
    /// `sprite name SIZE [ … ] {`
    Sprite,
    /// `let name =` or `let name: type =`
    Let,
    /// `const name =` or `var name =`: a `let` after `N-NRM-004`.
    LetAlias,
    /// `function name(` or `def name(` … `{`: an `fn` after `N-NRM-005`.
    FnAlias,
    /// A top-level `needs { … }` or `needs: …`: moved into `cart { }` by
    /// `N-NRM-019`.
    Needs,
    /// A block of the pet hosts (PET_OUTFIT §2.2, §3.2), read by lines:
    /// `outfit {`, `fabric name {`, `wear slot {`, `garment {`, `cloth name {`,
    /// `panel name(edges) {`.
    Pet(PetHead),
    /// `seam a.e ~ b.f …`, one line (PET_OUTFIT §3.2).
    Seam,
    /// `pin a.e to Bone`, one line (PET_OUTFIT §3.2).
    Pin,
}

/// The head word of a pet-host block.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PetHead {
    Outfit,
    Fabric,
    Wear,
    Garment,
    Cloth,
    Panel,
}

impl PetHead {
    pub const fn word(self) -> &'static str {
        match self {
            PetHead::Outfit => "outfit",
            PetHead::Fabric => "fabric",
            PetHead::Wear => "wear",
            PetHead::Garment => "garment",
            PetHead::Cloth => "cloth",
            PetHead::Panel => "panel",
        }
    }

    /// Whether the head names the block (`fabric knit {`).
    pub const fn named(self) -> bool {
        !matches!(self, PetHead::Outfit | PetHead::Garment)
    }

    /// The host whose items these are: `pet.outfit` for `outfit`, `fabric`
    /// and `wear`, `pet.pattern` for the rest.
    pub const fn outfit_host(self) -> bool {
        matches!(self, PetHead::Outfit | PetHead::Fabric | PetHead::Wear)
    }
}

/// Every word that opens a pet-host item (compatibility rule C3 applies).
pub const PET_ITEM_KEYWORDS: [&str; 8] = ["outfit", "fabric", "wear", "garment", "cloth", "panel", "seam", "pin"];

impl ItemStart {
    /// True for the starts of program-layer items: everything but legacy
    /// blocks, `cart`, `kit` and the misplaced `needs` (§3.4, §7).
    pub const fn is_program_layer(self) -> bool {
        !matches!(self, ItemStart::Block(_) | ItemStart::Cart | ItemStart::Kit | ItemStart::Needs)
    }

    /// True for anything the legacy grammar does not have (§2.2: "8.0
    /// construct").
    pub const fn is_new_construct(self) -> bool {
        !matches!(self, ItemStart::Block(_))
    }

    /// The normalisation a non-canonical spelling needs.
    pub const fn repair(self) -> Option<Code> {
        match self {
            ItemStart::LetAlias => Some(Code::NNrm004),
            ItemStart::FnAlias => Some(Code::NNrm005),
            ItemStart::Needs => Some(Code::NNrm019),
            _ => None,
        }
    }
}

/// Classifies one line that sits at brace depth 0.
pub fn classify_top_line(text: &str) -> TopLine {
    let line = text.trim();
    if line.is_empty() {
        return TopLine::Blank;
    }
    if line.starts_with("//") || line.starts_with('#') {
        return TopLine::Comment;
    }
    match item_start(line) {
        Some(start) => TopLine::Item(start),
        None => TopLine::Other,
    }
}

fn item_start(line: &str) -> Option<ItemStart> {
    let (word, rest) = split_word(line);
    // Shapes that need no `{` on the line.
    match word {
        "let" if binds(rest) => return Some(ItemStart::Let),
        "const" | "var" if binds(rest) => return Some(ItemStart::LetAlias),
        "needs" if rest.starts_with(':') => return Some(ItemStart::Needs),
        "seam" if names_edge(rest).is_some_and(|after| after.starts_with('~')) => return Some(ItemStart::Seam),
        "pin" if names_edge(rest).is_some_and(|after| split_word(after).0 == "to") => return Some(ItemStart::Pin),
        _ => {}
    }
    let (head, _) = line.split_once('{')?;
    let head = head.trim();
    // A parameter list may hold a record type, so `fn` is matched on the
    // whole line, not on the text before the first `{`.
    match word {
        "fn" if opens_params(rest) => return Some(ItemStart::Fn),
        "function" | "def" if opens_params(rest) => return Some(ItemStart::FnAlias),
        "panel" if opens_params(rest) => return Some(ItemStart::Pet(PetHead::Panel)),
        _ => {}
    }
    let (_, after) = split_word(head);
    let found = match word {
        "cart" if after.is_empty() => ItemStart::Cart,
        "kit" if after.is_empty() => ItemStart::Kit,
        "params" if after.is_empty() => ItemStart::Params,
        "state" if after.is_empty() => ItemStart::State,
        "save" if after.is_empty() => ItemStart::Save,
        "needs" if after.is_empty() => ItemStart::Needs,
        "struct" if is_ident(after) => ItemStart::Struct,
        "view" if after.is_empty() || is_ident(after) => ItemStart::View,
        "on" if names_event(after) => ItemStart::On,
        "sprite" if names_sprite(after) => ItemStart::Sprite,
        "outfit" if after.is_empty() => ItemStart::Pet(PetHead::Outfit),
        "garment" if after.is_empty() => ItemStart::Pet(PetHead::Garment),
        "fabric" if is_ident(after) => ItemStart::Pet(PetHead::Fabric),
        "wear" if is_ident(after) => ItemStart::Pet(PetHead::Wear),
        "cloth" if is_ident(after) => ItemStart::Pet(PetHead::Cloth),
        _ => {
            let name = head.split_once('@').map_or(head, |(name, _)| name);
            return BlockName::from_head(name).map(ItemStart::Block);
        }
    };
    Some(found)
}

/// The leading run of identifier characters and what follows it, trimmed.
fn split_word(text: &str) -> (&str, &str) {
    let end = text.bytes().position(|b| !super::is_ident_continue(b)).unwrap_or(text.len());
    let (word, rest) = text.split_at_checked(end).unwrap_or((text, ""));
    (word, rest.trim_start())
}

/// `name =` or `name: type =`, after the `let`.
fn binds(rest: &str) -> bool {
    let (name, after) = split_word(rest);
    if !is_ident(name) {
        return false;
    }
    if let Some(value) = after.strip_prefix('=') {
        return !value.starts_with('=');
    }
    after.strip_prefix(':').is_some_and(|typed| typed.contains('='))
}

/// `panel.edge` and what follows it, after `seam` or `pin`.
fn names_edge(rest: &str) -> Option<&str> {
    let (panel, after) = split_word(rest);
    let after = after.strip_prefix('.')?;
    let (edge, after) = split_word(after);
    (is_ident(panel) && is_ident(edge)).then_some(after)
}

/// `name(`, after the `fn`.
fn opens_params(rest: &str) -> bool {
    let (name, after) = split_word(rest);
    name.bytes().next().is_some_and(is_ident_start) && after.starts_with('(')
}

/// `name` or `name()` or `name(arg)`, after the `on`.
fn names_event(after: &str) -> bool {
    let (name, rest) = split_word(after);
    if !is_ident(name) {
        return false;
    }
    if rest.is_empty() {
        return true;
    }
    rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')).is_some_and(|arg| {
        let arg = arg.trim();
        arg.is_empty() || is_ident(arg)
    })
}

/// `name SIZE` or `name SIZE [ …`, after the `sprite`.
fn names_sprite(after: &str) -> bool {
    let (name, rest) = split_word(after);
    if !is_ident(name) {
        return false;
    }
    let size_end = rest.find(|c: char| c.is_whitespace() || c == '[').unwrap_or(rest.len());
    let (size, tail) = rest.split_at_checked(size_end).unwrap_or((rest, ""));
    let tail = tail.trim_start();
    sprite_size(size).is_some() && (tail.is_empty() || tail.starts_with('['))
}
