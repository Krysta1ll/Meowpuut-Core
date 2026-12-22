//! The thirteen host profiles of 8.0: the ten of HOSTS.md, `web.playground`
//! (HOSTS.md §18, G-19) and the two pet hosts of PET_OUTFIT.md §1.1
//! (`pet.outfit`, `pet.pattern`).
//!
//! Sources, row by row: capabilities from HOSTS.md §2.1 (which must equal
//! LANGUAGE.md §8.2); tiers, aliases and execution from LANGUAGE.md §8.3;
//! events and views from HOSTS.md §2.2; `cart` keys from LANGUAGE.md §9.2,
//! HOSTS.md §2.3 and CANVAS.md §6.2; coordinate spaces from HOSTS.md §2.4;
//! budgets from LANGUAGE.md §17.3. Every number is a starting value the
//! specification marks as unverified.

use super::{
    Budgets, Cap, CapSet, CartDomain, CartKey, EventPayload, EventSig, Exec, HostProfile, Tier,
    ViewRule, ViewSpace,
};
use crate::limits;

const NEEDS: CartKey =
    CartKey { name: "needs", domain: CartDomain::Caps, default: None, required: false };
const POSTER: CartKey = CartKey {
    name: "poster",
    domain: CartDomain::Int { min: 0, max: limits::POSTER_FRAMES },
    default: Some("0"),
    required: false,
};
/// The menu's motion poster (CANVAS-LIMITS G-11): seconds of the looped L§8.5 input after the poster state.
const POSTER_LOOP: CartKey = CartKey {
    name: "posterLoop",
    domain: CartDomain::Int { min: 0, max: limits::POSTER_LOOP_SECONDS },
    default: Some("0"),
    required: false,
};
const RATES: CartDomain = CartDomain::OneOf(&["12", "24", "30", "60"]);
const REFRESH: CartKey = CartKey {
    name: "refresh",
    domain: CartDomain::OneOf(&["5min", "15min", "30min", "60min", "180min", "daily"]),
    default: Some("30min"),
    required: false,
};

const fn rate(default: &'static str) -> CartKey {
    CartKey { name: "rate", domain: RATES, default: Some(default), required: false }
}

const fn entries(max: u32, default: Option<&'static str>) -> CartKey {
    CartKey { name: "entries", domain: CartDomain::Int { min: 1, max }, default, required: false }
}

/// Granted to every host that draws from baked data (the four baked `deco.*`).
const BAKED_DECO: CapSet = CapSet::of(&[
    Cap::Asset,
    Cap::Kit,
    Cap::Device,
    Cap::Draw,
    Cap::Cats,
    Cap::Text,
    Cap::Clock,
    Cap::Date,
    Cap::Battery,
]);

/// Granted to the three live `deco.*` hosts. No `text` (decision D-029).
const LIVE_DECO: CapSet = CapSet::of(&[
    Cap::Asset,
    Cap::Kit,
    Cap::Device,
    Cap::Draw,
    Cap::Cats,
    Cap::Time,
    Cap::Rand,
    Cap::Clock,
    Cap::Date,
    Cap::Battery,
    Cap::Save,
    Cap::Particles,
]);

const LIVE_DECO_BUDGETS: Budgets = Budgets {
    rate_default: Some(12),
    rate_max: Some(30),
    fuel_start: Some(100_000),
    fuel_tick: Some(30_000),
    fuel_event: Some(4_000),
    fuel_view: Some(40_000),
    state_slots: 512,
    save_slots: limits::SAVE_CELLS,
    draw_ops: Some(384),
    area_units: Some(384),
    glyphs: 64,
    path_points: 4096,
    image_bytes: 16 * 1024 * 1024,
    particles: 256,
};

/// `for` of a pet host (PET_OUTFIT §1.5).
const PET_FOR: CartKey =
    CartKey { name: "for", domain: CartDomain::OneOf(&["mimimo", "momo", "both"]), default: None, required: false };
/// `name` of a pet host: a string of at most 16 glyphs (PET_OUTFIT §2.2, §3.2).
const PET_NAME: CartKey = CartKey { name: "name", domain: CartDomain::Text { max_glyphs: 16 }, default: None, required: false };

/// One row per [`super::HostId`] variant, in variant order.
pub const PROFILES: [HostProfile; 13] = [
    HostProfile {
        id: "keyboard.theme",
        aliases: &["theme", "keyboard"],
        max_tier: Tier::T1,
        exec: Exec::BakeTheme,
        // `asset` only bakes a background image in the main app; the
        // program never reads pixels (HOSTS.md §2.1, L§9.5).
        caps: CapSet::of(&[Cap::Asset, Cap::Kit, Cap::Device, Cap::Clock, Cap::Date, Cap::Draw, Cap::Cats, Cap::Text]),
        events: &[],
        views: ViewRule::OptionalOf(&["backdrop", "overlay", "keycap", "popover", "bar", "pill", "chevron"]),
        cart_keys: &[NEEDS, POSTER],
        space: ViewSpace::Box,
        budgets: Budgets {
            fuel_view: Some(2_000_000),
            draw_ops: Some(2048),
            area_units: Some(2048),
            glyphs: 64,
            path_points: 16_384,
            image_bytes: 6 * 1024 * 1024, // as the legacy theme.json (`ugc_schema.rs`), MDL1.md §3.8
            ..Budgets::NONE
        },
        typing_signals: true,
    },
    HostProfile {
        id: "keyboard.canvas",
        aliases: &["canvas"],
        max_tier: Tier::T2,
        exec: Exec::Live,
        caps: CapSet::of(&[
            Cap::Asset,
            Cap::Kit,
            Cap::Device,
            Cap::Draw,
            Cap::Cats,
            Cap::Time,
            Cap::Rand,
            Cap::Clock,
            Cap::Date,
            Cap::Pads,
            Cap::Touch,
            Cap::Save,
            Cap::Sfx,
            Cap::Haptic,
            // G-18: opt-in device motion (`CANVAS.md` §7.5).
            Cap::Motion,
            Cap::Particles,
        ]),
        events: &[
            EventSig { name: "press", cap: Cap::Pads, payload: EventPayload::Pad },
            EventSig { name: "release", cap: Cap::Pads, payload: EventPayload::Pad },
            EventSig { name: "touch", cap: Cap::Touch, payload: EventPayload::Touch },
        ],
        views: ViewRule::Unnamed,
        cart_keys: &[
            NEEDS,
            POSTER,
            POSTER_LOOP,
            rate("30"),
            CartKey { name: "pads", domain: CartDomain::Pads, default: Some("one"), required: false },
        ],
        space: ViewSpace::Fixed { w: 320, h: 160 },
        budgets: Budgets {
            rate_default: Some(30),
            rate_max: Some(60),
            fuel_start: Some(100_000),
            fuel_tick: Some(40_000),
            fuel_event: Some(8_000),
            // CANVAS-LIMITS G-2: the showcase works layer ~40 bubbles x 6 and 字景 scenery.
            fuel_view: Some(80_000),
            state_slots: 1024,
            save_slots: limits::SAVE_CELLS,
            draw_ops: Some(1024),
            area_units: Some(1024),
            glyphs: 256,
            path_points: 4096,
            image_bytes: 4 * 1024 * 1024,
            particles: 512,
        },
        typing_signals: false,
    },
    HostProfile {
        id: "deco.widget",
        aliases: &["widget"],
        max_tier: Tier::T1,
        exec: Exec::BakeViews,
        caps: BAKED_DECO,
        events: &[],
        views: ViewRule::PerCartSize,
        cart_keys: &[
            NEEDS,
            POSTER,
            CartKey {
                name: "sizes",
                domain: CartDomain::SubsetOf(&["small", "medium", "large"]),
                default: Some("small"),
                required: false,
            },
            REFRESH,
            entries(48, None),
        ],
        space: ViewSpace::Box,
        budgets: Budgets {
            fuel_view: Some(200_000),
            draw_ops: Some(256),
            area_units: Some(768),
            glyphs: 256,
            path_points: 4096,
            image_bytes: 4 * 1024 * 1024,
            ..Budgets::NONE
        },
        typing_signals: false,
    },
    HostProfile {
        id: "deco.island",
        aliases: &["island"],
        max_tier: Tier::T1,
        exec: Exec::BakeViews,
        caps: BAKED_DECO.with(Cap::Session),
        events: &[],
        views: ViewRule::AllOf(&[
            "compactLeading",
            "compactTrailing",
            "minimal",
            "expanded",
            "lock",
        ]),
        cart_keys: &[
            NEEDS,
            POSTER,
            CartKey {
                name: "session",
                domain: CartDomain::OneOf(&["focus", "countdown", "charge", "outing"]),
                default: None,
                required: true,
            },
            CartKey {
                name: "states",
                domain: CartDomain::Idents { min: 1, max: 6 },
                default: Some("active"),
                required: false,
            },
            CartKey {
                name: "steps",
                domain: CartDomain::Int { min: 1, max: 8 },
                default: Some("1"),
                required: false,
            },
        ],
        space: ViewSpace::Box,
        budgets: Budgets {
            fuel_view: Some(60_000),
            draw_ops: Some(96),
            area_units: Some(384),
            glyphs: 64,
            path_points: 1024,
            image_bytes: 1024 * 1024,
            ..Budgets::NONE
        },
        typing_signals: false,
    },
    HostProfile {
        id: "deco.lock",
        aliases: &["lock"],
        max_tier: Tier::T1,
        exec: Exec::BakeViews,
        caps: BAKED_DECO,
        events: &[],
        views: ViewRule::PerCartSize,
        cart_keys: &[
            NEEDS,
            POSTER,
            CartKey {
                name: "sizes",
                domain: CartDomain::SubsetOf(&["circular", "rectangular"]),
                default: Some("circular"),
                required: false,
            },
            REFRESH,
            entries(24, None),
        ],
        space: ViewSpace::Box,
        budgets: Budgets {
            fuel_view: Some(200_000),
            draw_ops: Some(128),
            area_units: Some(384),
            glyphs: 128,
            path_points: 2048,
            image_bytes: 2 * 1024 * 1024,
            ..Budgets::NONE
        },
        typing_signals: false,
    },
    HostProfile {
        id: "deco.icon",
        aliases: &["icon"],
        max_tier: Tier::T1,
        exec: Exec::BakeViews,
        caps: BAKED_DECO,
        events: &[],
        views: ViewRule::Unnamed,
        cart_keys: &[NEEDS, POSTER],
        space: ViewSpace::Fixed { w: 108, h: 108 },
        budgets: Budgets {
            fuel_view: Some(500_000),
            draw_ops: Some(512),
            area_units: Some(768),
            glyphs: 16,
            path_points: 4096,
            image_bytes: 4 * 1024 * 1024,
            ..Budgets::NONE
        },
        typing_signals: false,
    },
    HostProfile {
        id: "deco.wallpaper",
        aliases: &["wallpaper"],
        max_tier: Tier::T2,
        exec: Exec::Live,
        // G-18: opt-in device motion on Android Live (`HOSTS.md` §2.1).
        caps: LIVE_DECO.with(Cap::Motion),
        events: &[],
        views: ViewRule::Unnamed,
        cart_keys: &[NEEDS, POSTER, rate("12"), entries(8, Some("1"))],
        space: ViewSpace::Box,
        budgets: LIVE_DECO_BUDGETS,
        typing_signals: false,
    },
    HostProfile {
        id: "deco.charge",
        aliases: &["charge"],
        max_tier: Tier::T2,
        exec: Exec::Live,
        caps: LIVE_DECO,
        events: &[],
        views: ViewRule::Unnamed,
        cart_keys: &[NEEDS, POSTER, rate("24"), entries(8, Some("1"))],
        space: ViewSpace::Box,
        budgets: Budgets { rate_default: Some(24), ..LIVE_DECO_BUDGETS },
        typing_signals: false,
    },
    HostProfile {
        id: "deco.pet",
        aliases: &["pet"],
        max_tier: Tier::T2,
        exec: Exec::Live,
        // `touch` here is a tap on Android only (HOSTS.md §14.3); the profile
        // does not distinguish platforms. G-18 adds opt-in `motion` (`HOSTS.md` §2.1).
        caps: LIVE_DECO.with(Cap::Touch).with(Cap::Motion),
        events: &[EventSig { name: "touch", cap: Cap::Touch, payload: EventPayload::Touch }],
        views: ViewRule::Unnamed,
        cart_keys: &[NEEDS, POSTER, rate("12"), entries(8, Some("1"))],
        space: ViewSpace::Box,
        budgets: LIVE_DECO_BUDGETS,
        typing_signals: false,
    },
    HostProfile {
        id: "kit",
        aliases: &[],
        max_tier: Tier::T0,
        exec: Exec::DataOnly,
        caps: CapSet::of(&[Cap::Kit]),
        events: &[],
        views: ViewRule::None,
        cart_keys: &[NEEDS, POSTER],
        space: ViewSpace::None,
        budgets: Budgets::NONE,
        typing_signals: false,
    },
    // Native mode (`@meow 8.0 for web.playground`): the canvas's input and
    // space at the playground's own budgets (LANGUAGE.md §17.3, §17.3a).
    HostProfile {
        id: "web.playground",
        aliases: &["playground", "web"],
        max_tier: Tier::T2,
        exec: Exec::Live,
        caps: PLAYGROUND_NATIVE,
        events: &[
            EventSig { name: "press", cap: Cap::Pads, payload: EventPayload::Pad },
            EventSig { name: "release", cap: Cap::Pads, payload: EventPayload::Pad },
            EventSig { name: "touch", cap: Cap::Touch, payload: EventPayload::Touch },
        ],
        views: ViewRule::Unnamed,
        cart_keys: &[
            NEEDS,
            POSTER,
            POSTER_LOOP,
            rate("60"),
            CartKey { name: "pads", domain: CartDomain::Pads, default: Some("keys"), required: false },
        ],
        space: ViewSpace::Fixed { w: 320, h: 160 },
        budgets: Budgets {
            rate_default: Some(60),
            rate_max: Some(60),
            fuel_start: Some(200_000),
            fuel_tick: Some(80_000),
            fuel_event: Some(8_000),
            fuel_view: Some(80_000),
            state_slots: 1024,
            save_slots: limits::SAVE_CELLS,
            // At least the canvas's budgets, so a canvas program runs here unchanged (CANVAS-LIMITS G-2).
            draw_ops: Some(1024),
            area_units: Some(1024),
            glyphs: 256,
            path_points: 4096,
            image_bytes: 16 * 1024 * 1024,
            particles: 512,
        },
        typing_signals: false,
    },
    HostProfile {
        id: "pet.outfit",
        aliases: &["outfit"],
        max_tier: Tier::T1,
        exec: Exec::Outfit,
        // `kit` colour tokens only (checked in `check::field`); `asset` for
        // the one print of an outfit (PET_OUTFIT §1.1, §2.2).
        caps: CapSet::of(&[Cap::Kit, Cap::Asset]),
        events: &[],
        views: ViewRule::None,
        cart_keys: &[
            PET_NAME,
            PET_FOR,
            CartKey { name: "set", domain: CartDomain::Int { min: 128, max: 191 }, default: None, required: false },
        ],
        space: ViewSpace::None,
        // One print, decoded at most 512 × 512 RGBA8 (PET_OUTFIT §2.7).
        budgets: Budgets { image_bytes: 512 * 512 * 4, ..Budgets::NONE },
        typing_signals: false,
    },
    HostProfile {
        id: "pet.pattern",
        aliases: &["pattern"],
        max_tier: Tier::T1,
        exec: Exec::Pattern,
        caps: CapSet::of(&[Cap::Path, Cap::Body]),
        events: &[],
        views: ViewRule::None,
        cart_keys: &[
            PET_NAME,
            CartKey {
                name: "slot",
                domain: CartDomain::OneOf(&["body", "outer", "neck", "head", "tail", "feet"]),
                default: None,
                required: false,
            },
            PET_FOR,
        ],
        space: ViewSpace::None,
        // Evaluation fuel per cat and path points per garment (PET_OUTFIT §3.6).
        budgets: Budgets { fuel_view: Some(200_000), path_points: 3072, ..Budgets::NONE },
        typing_signals: false,
    },
];

/// `web.playground`'s own grants (HOSTS.md §2.1 column). `text`, `battery`
/// and `session` are marked 模擬 there: they exist only in simulate-host
/// mode, when the simulated host grants them ([`simulate`]).
pub const PLAYGROUND_NATIVE: CapSet = CapSet::of(&[
    Cap::Asset,
    Cap::Kit,
    Cap::Device,
    Cap::Draw,
    Cap::Cats,
    Cap::Time,
    Cap::Rand,
    Cap::Clock,
    Cap::Date,
    Cap::Pads,
    Cap::Touch,
    Cap::Save,
    Cap::Sfx,
    Cap::Haptic,
    Cap::Motion,
    Cap::Particles,
]);

/// The snapshot capabilities whose values the playground page supplies
/// from its simulation panel (HOSTS.md §18.2), recorded as environment
/// input (`L§15`).
pub const PANEL_DATA: CapSet = CapSet::of(&[Cap::Clock, Cap::Date, Cap::Battery, Cap::Session]);

/// How `web.playground` runs a program whose header names `header`
/// (HOSTS.md §18.2).
#[derive(Clone, Copy, Debug)]
pub struct Simulation {
    /// The header's host.
    pub host: super::HostId,
    /// Its own row, never widened by the playground's: its
    /// capabilities, budgets, space and view names. `web.playground` itself
    /// for native mode.
    pub profile: &'static HostProfile,
    /// The members of [`PANEL_DATA`] that row grants: what the panel feeds.
    pub panel: CapSet,
}

pub fn simulate(header: super::HostId) -> Simulation {
    let profile = header.profile();
    Simulation { host: header, profile, panel: profile.caps.intersect(PANEL_DATA) }
}

/// The grants a host with typing-derived signals never has (LANGUAGE.md
/// §8.1, §8.6 #12): storing, emitting, input, sensor and clock channels,
/// and `particles`.
pub const TYPING_FORBIDDEN: CapSet =
    CapSet::of(&[Cap::Save, Cap::Pads, Cap::Touch, Cap::Sfx, Cap::Haptic, Cap::Motion, Cap::Time, Cap::Particles]);

/// The grant-matrix invariant of LANGUAGE.md §8.1: a host with typing-derived
/// signals has none of [`TYPING_FORBIDDEN`] and is at most T1. A host gets
/// typing signals or a channel that can store or emit state, never both.
pub const fn grant_matrix_holds(profiles: &[HostProfile]) -> bool {
    let mut i = 0;
    while i < profiles.len() {
        let p = &profiles[i];
        if p.typing_signals {
            let clean = p.caps.minus(TYPING_FORBIDDEN);
            if !p.caps.is_subset_of(clean) || p.max_tier as u8 > Tier::T1 as u8 {
                return false;
            }
        }
        // `image_bytes` is positive iff the host grants `Cap::Asset` (§17.3a).
        if p.caps.contains(Cap::Asset) != (p.budgets.image_bytes > 0) {
            return false;
        }
        i += 1;
    }
    true
}

// A profile that breaks the invariant does not compile.
const _: () = assert!(grant_matrix_holds(&PROFILES));

/// Everything a pet host may grant (PET_OUTFIT §1.1): neither host draws,
/// stores, emits, reads input, sensors or the clock, or has typing signals.
pub const PET_GRANTS: CapSet = CapSet::of(&[Cap::Kit, Cap::Asset, Cap::Path, Cap::Body]);
/// The grants only a pet host has.
pub const PET_ONLY: CapSet = CapSet::of(&[Cap::Path, Cap::Body]);

/// The pet-host invariant of PET_OUTFIT §1.1 and G-20: a pet host is at most
/// T1, has no typing signals, events or views, and grants nothing outside
/// [`PET_GRANTS`]; no other host grants [`PET_ONLY`].
pub const fn pet_matrix_holds(profiles: &[HostProfile]) -> bool {
    let mut i = 0;
    while i < profiles.len() {
        let p = &profiles[i];
        let pet = matches!(p.exec, Exec::Outfit | Exec::Pattern);
        if pet {
            if p.typing_signals
                || p.max_tier as u8 > Tier::T1 as u8
                || !p.events.is_empty()
                || !matches!(p.views, ViewRule::None)
                || !p.caps.is_subset_of(PET_GRANTS)
            {
                return false;
            }
        } else if !p.caps.minus(PET_ONLY).eq_bits(p.caps) {
            return false;
        }
        i += 1;
    }
    true
}

const _: () = assert!(pet_matrix_holds(&PROFILES));
