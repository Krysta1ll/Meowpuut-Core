//! Hosts: who runs a program, what it grants and what it budgets
//! (LANGUAGE.md §8, §17.3; HOSTS.md §2).
//!
//! Each host is one row of static data, [`PROFILES`]. A sibling document that
//! adds or changes a host edits that table and nothing else. The grant-matrix
//! invariant of §8.1 is a compile-time assertion in [`table`].
//!
//! * [`caps`]: capability names and sets.
//! * [`table`]: the twelve profiles of 8.0 (ten of HOSTS.md, two of
//!   PET_OUTFIT.md).
//! * [`kit`]: the kit token table of §9.3 (`kit_map`).

pub mod caps;
pub mod images;
pub mod kit;
pub mod table;

pub use caps::{Cap, CapSet};
pub use images::{
    pixel_id, ImageBindError, ImageId, ImageMeta, ImageSlot, ImageSlotTable, ImageStoreError,
    MISSING_IMAGE_PLACEHOLDER_RGBA,
};
#[cfg(feature = "png")]
pub use images::{decode_rgba8_png, encode_rgba8_png, ContentAddressedImageStore, Rgba8Image, SanitizedPng};
pub use kit::{KitToken, KitType, KIT_TOKENS};
pub use table::PROFILES;

/// A tier of the language (§7). Inferred, never declared.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Tier {
    /// `data`: declarative blocks, `cart`, `kit`.
    T0,
    /// `pure`: params, lets, pure functions, slots, generators, shaders,
    /// sprites, stateless views.
    T1,
    /// `live`: state, save, handlers, lists, rand, sfx, haptic, input.
    T2,
    /// `free`: `while`. Not open in 8.0.
    T3,
}

impl Tier {
    pub const fn name(self) -> &'static str {
        match self {
            Tier::T0 => "data",
            Tier::T1 => "pure",
            Tier::T2 => "live",
            Tier::T3 => "free",
        }
    }
}

/// How a host runs a program (§8.4).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Exec {
    /// Evaluated once in the main app into `theme.json` and shader text.
    BakeTheme,
    /// `view` evaluated per moment or state into draw lists.
    BakeViews,
    /// Handlers and `view` run in the VM.
    Live,
    /// No code at all: the `kit` host. Not in the §8.1 comment, which lists
    /// three; SPEC_NOTES.md, note 7.
    DataOnly,
    /// `pet.outfit`: evaluated once in the main app into an `MOF1` record
    /// (PET_OUTFIT §2.1).
    Outfit,
    /// `pet.pattern`: evaluated once per cat into sewing-pattern panels for
    /// the garment baker (PET_OUTFIT §3.1).
    Pattern,
}

/// The payload type of a host event's parameter (CANVAS.md §7.1).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum EventPayload {
    /// `p` of `press` and `release`: `{index, row, col, id, x, y, held}`.
    Pad,
    /// `t` of `touch`: `{id, phase, x, y}`.
    Touch,
}

/// A host event beyond the core four (`start`, `tick`, `pause`, `resume`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct EventSig {
    pub name: &'static str,
    /// The capability a handler for it needs.
    pub cap: Cap,
    pub payload: EventPayload,
}

/// Which views a host has (HOSTS.md §2.2). A missing required view is
/// `E-TIR-004`; a view the host does not know is `E-TIR-002`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ViewRule {
    /// No view at all; writing one is `E-TIR-002`.
    None,
    /// Exactly one, unnamed: `view { }`.
    Unnamed,
    /// One named view per value of the `cart` key `sizes`.
    PerCartSize,
    /// All of these named views.
    AllOf(&'static [&'static str]),
    /// Zero or more of these optional named views (`keyboard.theme`).
    OptionalOf(&'static [&'static str]),
}

/// The value domain of a `cart` key on one host (LANGUAGE.md §9.2,
/// HOSTS.md §2.3, CANVAS.md §6.2).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum CartDomain {
    /// `needs`: capability names, separated by blanks or commas.
    Caps,
    /// One whole number in `min..=max`.
    Int { min: u32, max: u32 },
    /// Exactly one of these words.
    OneOf(&'static [&'static str]),
    /// A non-empty subset of these words.
    SubsetOf(&'static [&'static str]),
    /// `pads`: a layout (`none one two keys`), then optionally a style
    /// (`outline hidden`).
    Pads,
    /// `min..=max` identifiers, the members of a closed enum (`states`).
    Idents { min: u8, max: u8 },
    /// A string literal of at most this many glyphs (`name` of a pet host).
    Text { max_glyphs: u8 },
}

/// A `cart` key a host recognises.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct CartKey {
    pub name: &'static str,
    pub domain: CartDomain,
    /// The value when the key is omitted. `None` with `required == false`
    /// means the default is derived (`needs` is inferred, `entries` follows
    /// `refresh`).
    pub default: Option<&'static str>,
    pub required: bool,
}

/// The logical coordinate space of a view (HOSTS.md §2.4).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ViewSpace {
    /// The host draws nothing.
    None,
    Fixed { w: u16, h: u16 },
    /// `box.w` by `box.h` points, given at bake or create time.
    Box,
}

/// One row of the per-host budget table (§17.3). `None` is the table's dash:
/// the host has no such entry point.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Budgets {
    /// Tick rate when `cart.rate` is omitted, and the highest allowed.
    pub rate_default: Option<u16>,
    pub rate_max: Option<u16>,
    pub fuel_start: Option<u32>,
    pub fuel_tick: Option<u32>,
    pub fuel_event: Option<u32>,
    /// Static, hard bound of one `view` evaluation.
    pub fuel_view: Option<u32>,
    pub state_slots: u32,
    pub save_slots: u32,
    pub draw_ops: Option<u32>,
    pub area_units: Option<u32>,
    pub glyphs: u32,
    /// Max total `draw.path` points per `view` evaluation (LANGUAGE.md §17.3a, G-08).
    pub path_points: u32,
    /// Decoded RGBA8 byte cap across all `asset.image` slots (§17.3a).
    pub image_bytes: u32,
    /// Capacity of all particle pools together (§17.3a); 0 without `particles`.
    pub particles: u32,
}

impl Budgets {
    /// A host that runs no code.
    pub const NONE: Budgets = Budgets {
        rate_default: None,
        rate_max: None,
        fuel_start: None,
        fuel_tick: None,
        fuel_event: None,
        fuel_view: None,
        state_slots: 0,
        save_slots: 0,
        draw_ops: None,
        area_units: None,
        glyphs: 0,
        path_points: 0,
        image_bytes: 0,
        particles: 0,
    };
}

/// A host, as the specification's §8.1 struct.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct HostProfile {
    pub id: &'static str,
    pub aliases: &'static [&'static str],
    pub max_tier: Tier,
    pub exec: Exec,
    /// The capabilities this host grants.
    pub caps: CapSet,
    /// Events beyond `start`, `tick`, `pause`, `resume`.
    pub events: &'static [EventSig],
    pub views: ViewRule,
    pub cart_keys: &'static [CartKey],
    pub space: ViewSpace,
    pub budgets: Budgets,
    /// Whether the host has any typing-derived signal.
    pub typing_signals: bool,
}

impl HostProfile {
    pub fn cart_key(&self, name: &str) -> Option<&'static CartKey> {
        self.cart_keys.iter().find(|k| k.name == name)
    }

    pub fn event(&self, name: &str) -> Option<&'static EventSig> {
        self.events.iter().find(|e| e.name == name)
    }

    /// Touch coordinate grid (`C§7.3`): `keyboard.canvas` alone has no typing signal to protect (`C§5.3`).
    pub fn touch_unit(&self) -> crate::mbc::TouchUnit {
        if self.id == "keyboard.canvas" {
            crate::mbc::TouchUnit::One
        } else {
            crate::mbc::TouchUnit::Four
        }
    }
}

/// The events every host with handlers has (§6.7). `timer` alone carries a
/// payload and needs the `time` capability; `check::hosts` handles it first.
pub const CORE_EVENTS: [&str; 5] = ["start", "tick", "timer", "pause", "resume"];

/// A host of 8.0, by its row in [`PROFILES`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum HostId {
    KeyboardTheme,
    KeyboardCanvas,
    DecoWidget,
    DecoIsland,
    DecoLock,
    DecoIcon,
    DecoWallpaper,
    DecoCharge,
    DecoPet,
    Kit,
    /// The website playground (HOSTS.md §18, G-19). After the ten app
    /// hosts, so their `MBC1` host indices stay what the apps ship.
    WebPlayground,
    PetOutfit,
    PetPattern,
}

impl HostId {
    pub const ALL: [HostId; 13] = [
        HostId::KeyboardTheme,
        HostId::KeyboardCanvas,
        HostId::DecoWidget,
        HostId::DecoIsland,
        HostId::DecoLock,
        HostId::DecoIcon,
        HostId::DecoWallpaper,
        HostId::DecoCharge,
        HostId::DecoPet,
        HostId::Kit,
        HostId::WebPlayground,
        HostId::PetOutfit,
        HostId::PetPattern,
    ];

    /// The host of a file whose header has no `for` (§2.1).
    pub const DEFAULT: HostId = HostId::KeyboardTheme;

    pub fn profile(self) -> &'static HostProfile {
        // `PROFILES` has one row per variant, in variant order (asserted at
        // compile time in `table`), so the fallback is never taken.
        PROFILES.get(self as usize).unwrap_or(&PROFILES[0])
    }

    pub fn id(self) -> &'static str {
        self.profile().id
    }

    /// Whether this is one of the `deco.*` hosts (`W-KIT-002`).
    pub fn is_deco(self) -> bool {
        self.id().starts_with("deco.")
    }

    /// Whether this is `pet.outfit` or `pet.pattern` (PET_OUTFIT §1).
    pub fn is_pet(self) -> bool {
        matches!(self, HostId::PetOutfit | HostId::PetPattern)
    }
}

/// A host named in a header or by a caller.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Resolved {
    pub host: HostId,
    /// True when an alias was written and should be normalised (`N-NRM-003`).
    pub via_alias: bool,
}

/// The host with this id or alias. `None` is `E-HST-001`.
pub fn resolve(name: &str) -> Option<Resolved> {
    HostId::ALL.into_iter().find_map(|host| {
        let profile = host.profile();
        if profile.id == name {
            Some(Resolved { host, via_alias: false })
        } else if profile.aliases.contains(&name) {
            Some(Resolved { host, via_alias: true })
        } else {
            None
        }
    })
}
