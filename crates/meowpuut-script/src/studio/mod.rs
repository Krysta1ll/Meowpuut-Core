//! 工作室（STUDIO_V2 §4）: the website studio's components, their section
//! ownership, the neutral base a lone component is checked and previewed on,
//! and the deterministic combine of a project's heads.
//!
//! A component is one host (`kit`, `canvas`, `deco.*`) or one section set
//! of `keyboard.theme` (`theme.deck`, `theme.keys`, …). Theme pieces own
//! legacy-block lines by their key (`palette.*.deck`, `effects.press`, …),
//! so one `surface { }` can be split between `theme.deck` (material) and
//! `theme.bar` (`barStyle`). Everything works on the parsed tree; text is
//! copied only by spans the parser produced.
//!
//! * [`ownership`]: `E-STU-001`, the header and the sections a component may hold.
//! * [`merge`]: one component onto the neutral base, with a span map back.
//! * [`combine`]: kit + heads → one canonical script and its SHA-256.
//!
//! The visual studio (S0, `CORE_API.md` C1–C21) sits on top: [`session`]
//! (C1, C6), [`edit`] (C5, C11), [`parts`] (C2, C4, C15), [`layout_check`]
//! (C8), [`catalog`] (C12), [`replay`] (C21) and [`bridge`], the seam to the
//! geometry, cost and feel that `meowpuut-kdl` supplies.

mod assemble;
pub mod bridge;
pub mod canvas;
pub mod catalog;
pub mod combine;
pub mod edit;
pub mod layout_check;
mod lines;
pub mod merge;
mod names;
pub mod ownership;
pub mod parts;
pub mod replay;
pub mod session;

pub use canvas::{parse_canvas_nodes, CanvasNode};
pub use edit::{apply as apply_edits, scoped, Applied, Attr, Edit, EditError, Half, KeySel, Scheme, Scope};
pub use lines::{apply_patches, Patch};
pub use parts::{changed_ranges, parts, parts_at, source_map, Origin, Part, PartKind, SourceSpan, SpanKind};
pub use session::{diagnose, Fixed, Session};
pub use combine::{combine, CombineError, Combined, Head};
pub use merge::Merged;
pub use ownership::check as check_ownership;

use crate::ast::{BlockName, File, ItemKind};
use crate::diag::{Code, Diagnostic};
use crate::host::HostId;
use crate::span::Span;

/// The first-party neutral theme a lone theme piece is merged onto
/// (STUDIO_V2 §4.3): `skins/builtin/current.meow` with its `palette` param at
/// the default (`rose`) and the four `let`s it selects inlined, so the base
/// declares no name a component could borrow (§4.3 rule 2).
pub const NEUTRAL_THEME: &str = include_str!("neutral.meow");

/// One studio component (STUDIO_V2 §4.1). [`Component::ALL`] is the table's
/// order, which is also the renaming order of [`combine`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Component {
    Kit,
    ThemeAll,
    ThemeDeck,
    ThemeKeys,
    ThemeBar,
    ThemePopup,
    ThemePress,
    ThemeSound,
    ThemeCats,
    ThemeLayout,
    Canvas,
    DecoWidget,
    DecoIsland,
    DecoLock,
    DecoIcon,
    DecoWallpaper,
    DecoCharge,
    DecoPet,
}

impl Component {
    pub const ALL: [Component; 18] = [
        Component::Kit,
        Component::ThemeAll,
        Component::ThemeDeck,
        Component::ThemeKeys,
        Component::ThemeBar,
        Component::ThemePopup,
        Component::ThemePress,
        Component::ThemeSound,
        Component::ThemeCats,
        Component::ThemeLayout,
        Component::Canvas,
        Component::DecoWidget,
        Component::DecoIsland,
        Component::DecoLock,
        Component::DecoIcon,
        Component::DecoWallpaper,
        Component::DecoCharge,
        Component::DecoPet,
    ];

    /// The id the site and the wasm exports use: `theme.deck`, `deco.widget`.
    pub const fn id(self) -> &'static str {
        match self {
            Component::Kit => "kit",
            Component::ThemeAll => "theme.all",
            Component::ThemeDeck => "theme.deck",
            Component::ThemeKeys => "theme.keys",
            Component::ThemeBar => "theme.bar",
            Component::ThemePopup => "theme.popup",
            Component::ThemePress => "theme.press",
            Component::ThemeSound => "theme.sound",
            Component::ThemeCats => "theme.cats",
            Component::ThemeLayout => "theme.layout",
            Component::Canvas => "canvas",
            Component::DecoWidget => "deco.widget",
            Component::DecoIsland => "deco.island",
            Component::DecoLock => "deco.lock",
            Component::DecoIcon => "deco.icon",
            Component::DecoWallpaper => "deco.wallpaper",
            Component::DecoCharge => "deco.charge",
            Component::DecoPet => "deco.pet",
        }
    }

    pub fn from_id(id: &str) -> Option<Component> {
        Component::ALL.into_iter().find(|c| c.id() == id)
    }

    /// The `<component>` of a renamed name `<component>_<name>` (§4.4).
    pub fn prefix(self) -> &'static str {
        let id = self.id();
        id.rsplit('.').next().unwrap_or(id)
    }

    pub const fn host(self) -> HostId {
        match self {
            Component::Kit => HostId::Kit,
            Component::ThemeAll
            | Component::ThemeDeck
            | Component::ThemeKeys
            | Component::ThemeBar
            | Component::ThemePopup
            | Component::ThemePress
            | Component::ThemeSound
            | Component::ThemeCats
            | Component::ThemeLayout => HostId::KeyboardTheme,
            Component::Canvas => HostId::KeyboardCanvas,
            Component::DecoWidget => HostId::DecoWidget,
            Component::DecoIsland => HostId::DecoIsland,
            Component::DecoLock => HostId::DecoLock,
            Component::DecoIcon => HostId::DecoIcon,
            Component::DecoWallpaper => HostId::DecoWallpaper,
            Component::DecoCharge => HostId::DecoCharge,
            Component::DecoPet => HostId::DecoPet,
        }
    }

    /// A section set of `keyboard.theme` (not the whole theme).
    pub const fn is_theme_piece(self) -> bool {
        matches!(
            self,
            Component::ThemeDeck
                | Component::ThemeKeys
                | Component::ThemeBar
                | Component::ThemePopup
                | Component::ThemePress
                | Component::ThemeSound
                | Component::ThemeCats
                | Component::ThemeLayout
        )
    }
}

/// The theme piece that owns line `key` of legacy block `block` (§4.1).
/// `key` is the word before `:`, or the line's first word.
pub fn line_owner(block: BlockName, key: &str) -> Component {
    use BlockName as B;
    use Component as C;
    match (block, key) {
        (B::Surface, "barStyle" | "barGlass" | "barMetrics") => C::ThemeBar,
        (B::Surface, "cats") => C::ThemeCats,
        (B::PaletteLight | B::PaletteDark | B::Palette, "bar" | "pill") => C::ThemeBar,
        (B::PaletteLight | B::PaletteDark | B::Palette, "keys" | "accent") => C::ThemeKeys,
        (B::Keycap, "popup") => C::ThemePopup,
        (B::Keycap | B::Type, _) => C::ThemeKeys,
        (B::CapShader, _) => C::ThemePress,
        (B::Effects, "popups") => C::ThemePopup,
        (B::Effects, "sound") => C::ThemeSound,
        (B::Effects, "cats") => C::ThemeCats,
        (B::Effects, "scene") => C::ThemeDeck,
        (B::Effects, "deckMode" | "mode") => C::ThemeLayout,
        // press, particles, keyLight, triggers, kinematics: how a key reacts.
        (B::Effects, _) => C::ThemePress,
        (B::Layout, _) => C::ThemeLayout,
        (B::Feel, _) => C::ThemeSound,
        (B::Hint | B::Env, _) => C::ThemeDeck,
        (B::Surface | B::PaletteLight | B::PaletteDark | B::Palette | B::Layers | B::Motifs | B::Rigs | B::DeckShader, _) => {
            C::ThemeDeck
        }
    }
}

/// Every `(block, key, piece)` the pieces' cards name, in table order.
pub const NAMED_KEYS: &[(BlockName, &str, Component)] = &[
    (BlockName::Surface, "material", Component::ThemeDeck),
    (BlockName::Surface, "glass", Component::ThemeDeck),
    (BlockName::Surface, "deckCorner", Component::ThemeDeck),
    (BlockName::Surface, "deckRadius", Component::ThemeDeck),
    (BlockName::PaletteLight, "deck", Component::ThemeDeck),
    (BlockName::PaletteDark, "deck", Component::ThemeDeck),
    (BlockName::Effects, "scene", Component::ThemeDeck),
    (BlockName::PaletteLight, "keys", Component::ThemeKeys),
    (BlockName::PaletteDark, "keys", Component::ThemeKeys),
    (BlockName::Surface, "barStyle", Component::ThemeBar),
    (BlockName::Surface, "barGlass", Component::ThemeBar),
    (BlockName::PaletteLight, "bar", Component::ThemeBar),
    (BlockName::PaletteLight, "pill", Component::ThemeBar),
    (BlockName::PaletteDark, "bar", Component::ThemeBar),
    (BlockName::PaletteDark, "pill", Component::ThemeBar),
    (BlockName::Keycap, "popup", Component::ThemePopup),
    (BlockName::Effects, "popups", Component::ThemePopup),
    (BlockName::Effects, "press", Component::ThemePress),
    (BlockName::Effects, "kinematics", Component::ThemePress),
    (BlockName::Effects, "particles", Component::ThemePress),
    (BlockName::Effects, "keyLight", Component::ThemePress),
    (BlockName::Effects, "sound", Component::ThemeSound),
    (BlockName::Surface, "cats", Component::ThemeCats),
    (BlockName::Effects, "cats", Component::ThemeCats),
    (BlockName::Effects, "deckMode", Component::ThemeLayout),
];

/// The whole blocks a piece owns (every line of them), for its card.
pub fn whole_blocks(piece: Component) -> Vec<BlockName> {
    let all = [
        BlockName::Keycap,
        BlockName::Layers,
        BlockName::Motifs,
        BlockName::DeckShader,
        BlockName::CapShader,
        BlockName::Rigs,
        BlockName::Layout,
        BlockName::Type,
    ];
    all.into_iter()
        .filter(|&b| line_owner(b, "") == piece && NAMED_KEYS.iter().all(|&(nb, _, c)| nb != b || c == piece))
        .collect()
}

/// The key of one legacy line: the word before `:`, else the first word;
/// empty when the line starts with a slot.
pub(crate) fn line_key<'s>(line: &crate::ast::DeclLine, source: &'s str) -> &'s str {
    let Some(crate::ast::DeclSegment::Raw(span)) = line.segments.first() else {
        return "";
    };
    let head = span.slice(source).trim_start();
    let word_end = head.find(|c: char| c.is_whitespace() || c == ':' || c == '{').unwrap_or(head.len());
    &head[..word_end]
}

/// `E-STU-002` when `revision` is the same program as `head` (canonical
/// forms equal; whitespace and comments do not count as a change). The
/// studio's turn validator runs it after [`crate::site::verify_component`].
pub fn unchanged(revision: &str, head: &str) -> Option<Diagnostic> {
    let canonical = |s: &str| crate::format(s).map_or_else(|_| s.trim().to_string(), |o| o.value);
    (canonical(revision) == canonical(head)).then(|| {
        Diagnostic::new(Code::EStu002, Span::new(0, revision.len()), "the revision is the same program as the current version")
            .fix("change what the request asked for; an identical script is not a new version.")
    })
}

/// `view backdrop` / `view overlay` of a theme draw on the deck.
pub(crate) fn item_owner(kind: &ItemKind) -> Option<Component> {
    match kind {
        ItemKind::Kit(_) => Some(Component::Kit),
        ItemKind::View(_) => Some(Component::ThemeDeck),
        _ => None,
    }
}

/// The parsed file of a source the caller already checked parses.
pub(crate) fn parse_ok(source: &str) -> File {
    crate::parse(source).file.unwrap_or_else(|| panic!("studio: a source that parsed once no longer parses:\n{source}"))
}
