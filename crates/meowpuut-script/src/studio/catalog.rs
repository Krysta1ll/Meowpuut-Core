//! The capability catalog (CORE_API C12): what the studio may offer, each
//! with a status that comes from the code, so a label changes the day the
//! implementation lands. Theme keys come from [`crate::theme_keys`] (the one
//! table the builder and the site read); the P1/P2 entries are the plan's.

use crate::ast::BlockName;
use crate::theme_keys::{self, Kdl};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// Draws and edits today.
    Today,
    /// Valid, read by the keyboard host, not drawn (sound, layout metrics).
    Host,
    /// Valid Mew, no draw list yet (`W-KDL-002`).
    Later,
    /// Planned for the next release; the string is the work package.
    P1(&'static str),
    P2,
}

/// How the studio reaches it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Control {
    /// A tool edits it ([`super::edit`]).
    Tool,
    /// Only through the source panel (still two-way synced).
    Source,
}

#[derive(Clone, Debug)]
pub struct Cap {
    pub id: String,
    pub group: &'static str,
    pub status: Status,
    pub control: Control,
    /// `(block, key)` of `theme_keys.rs`, when the entry is one.
    pub theme_key: Option<(&'static str, &'static str)>,
    /// A trigger that can see typed content (taint, L§10.3).
    pub touches_typing: bool,
}

const BLOCKS: [BlockName; 8] = [
    BlockName::Surface,
    BlockName::PaletteLight,
    BlockName::Keycap,
    BlockName::Effects,
    BlockName::Type,
    BlockName::Layout,
    BlockName::Layers,
    BlockName::Motifs,
];

/// Keys a tool edits today (palette roles, keycap style, layout lines).
fn tool_edits(block: BlockName, key: &str) -> bool {
    matches!(
        (block, key),
        (BlockName::PaletteLight | BlockName::PaletteDark | BlockName::Palette, "keys" | "accent" | "deck" | "bar" | "pill")
            | (BlockName::Keycap, "style")
            | (BlockName::Surface, "material" | "glass" | "deckCorner" | "deckRadius" | "barStyle" | "barGlass" | "cats")
    )
}

/// The catalog, in a fixed order.
pub fn schema() -> Vec<Cap> {
    let mut out = Vec::new();
    for block in BLOCKS {
        let name = block.canonical();
        let status_of = |k: Kdl| match k {
            Kdl::Draw => Status::Today,
            Kdl::Host(_) => Status::Host,
            Kdl::Later(_) => Status::Later,
        };
        for k in theme_keys::keys(block) {
            let control = if tool_edits(block, k.key) { Control::Tool } else { Control::Source };
            out.push(Cap {
                id: format!("{name}.{}", k.key),
                group: "theme_key",
                status: status_of(k.kdl),
                control,
                theme_key: Some((name, k.key)),
                touches_typing: false,
            });
        }
        if let Some(k) = theme_keys::list_block(block) {
            out.push(Cap { id: format!("{name}.*"), group: "theme_key", status: status_of(k), control: Control::Source, theme_key: Some((name, "*")), touches_typing: false });
        }
    }
    // The next release's capabilities (PLAN §6); each flips to `Today` when its package lands.
    for (id, group, pkg) in [
        ("motion.timeline", "motion", "C8"),
        ("motion.react", "motion", "C8"),
        ("motion.emitter", "motion", "C8"),
        ("env.pick", "motion", "C8"),
        ("feel.sound", "feel", "C8"),
        ("feel.haptic", "feel", "C8"),
        ("view.keycap_template", "view", "C6"),
        ("font.custom", "font", "C9"),
        ("shade.fn", "shade", "C7"),
    ] {
        out.push(Cap { id: id.into(), group, status: Status::P1(pkg), control: Control::Source, theme_key: None, touches_typing: id == "motion.react" });
    }
    for id in ["shade.refraction", "shade.crt_barrel", "material.frosted_key", "blur.group", "texture.first_party"] {
        out.push(Cap { id: id.into(), group: "later", status: Status::P2, control: Control::Source, theme_key: None, touches_typing: false });
    }
    out
}
