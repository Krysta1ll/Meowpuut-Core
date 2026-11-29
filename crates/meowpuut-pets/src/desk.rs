//! Desktop pets: the deterministic world and behaviour core of the desk-pet
//! process (`meowpuut-desk`; PETS.md §2–§5, FINAL.md §4). The native shells
//! (AppKit, Win32) measure the world, forward input and draw; this module
//! decides where each cat is, which pose it wears and when it next needs to be
//! looked at.
//!
//! Reference implementation: `design-preview/pc/pets/pets-core.js`. The
//! golden vectors `Tests/pets-desk.json` replay its scenes
//! (`tests/golden_desk.rs`); the cases FINAL.md changed are marked there.
//!
//! Same contract as the rest of the crate: time comes in a [`Clock`],
//! randomness is a seeded mulberry32 stream (the prototype's), nothing does
//! IO, there is no unsafe code and no input makes it panic (non-finite
//! numbers are dropped, lists are capped, loops are bounded).
//!
//! # Arbitration, highest first
//! 1 physics (held, airborne) · 2 hidden · 3 yield (keep-out) · 4 reactions
//! (pet, purr, duet, greeting, commit hop; never budgeted) · 5 typing (one key,
//! one step; never budgeted) · 6 own life: a weighted choice among A1 rests,
//! A2 moves and A3 moments, gated by the user's state and token buckets (A3
//! reuses the limits of [`crate::moments`]).
//!
//! # FINAL.md §4 changes from the prototype
//! - **Typing seat 乙** ([`TypingSeat::Split`], default): on the first key
//!   Momo moves onto the candidate glass ([`Body::Glass`], drawn by the IME)
//!   and Mimimo walks along the top edge of the window you type in. If she
//!   cannot get there (no such edge, out of reach) she joins the glass too.
//!   [`TypingSeat::Glass`] (甲, the "walk with typing: off" setting) puts both
//!   on the glass. Cats on the glass drop back to the desk beneath the
//!   candidate window [`GLASS_RETURN_MS`] after the last key.
//! - **May walk with you, never sit down in your way**: a pause on that edge
//!   is spent behind it (`edge_rest`, then `edge_lounge`), and 12 s after the
//!   last key Mimimo leaves it. Own-life choices never hop onto it and a cat
//!   resting there hides behind the edge.
//! - **Clay without walk frames hops**: when the skin lacks [`ART_WALK`], any
//!   move longer than half a body width is a small hop ([`Locomotion::Hop`]).
//! - **Squash ≤ 6 %** ([`SQUASH_MAX`]), hard landings are not doubled.
//! - **Three timer tiers** ([`Tier`]) and no 1 ms spin: `update` runs every
//!   step that can run at once, and [`Desk::schedule`] never asks for a wake
//!   sooner than [`TICK_MS`] unless a cat is walking or moving continuously.
//! - The pulse carries a quantized origin and a fixed-size keep-out box
//!   ([`crate::pulse`]); no demo pace; daily limits reset per local day.
//!
//! # The shell's loop
//! Call [`Desk::update`] when a wake fires, then [`Desk::schedule`]: draw
//! every display frame while `frames`, else arm one timer at `wake_at` (or
//! none), and sample the pointer at the [`Tier`]'s rate. Input methods take
//! the same [`Clock`] and bring time forward first.

use crate::codec::{pet_index, Daily};
use crate::moments::{
    Clock, DayPart, Mode, BUCKET_CAPACITY, BUCKET_REFILL_MS, DAILY_SPONTANEOUS, DUET_DAILY, DUET_WINDOW_MS,
    SESSION_SPONTANEOUS,
};
use crate::pulse::{Pulse, Rect, CANDIDATE_GAP, CANDIDATE_HEIGHT};
use crate::Pet;

// ------------------------------------------------------------------------------------------------ tables

const GRAVITY: f64 = 2600.0;
const TERMINAL: f64 = 2200.0;
const AIR_DRAG: f64 = 0.5;
const WALL_BOUNCE: f64 = 0.35;
/// Landing faster than this (pt/s) is a hard landing.
pub const HARD_LAND: f64 = 900.0;
const MAX_THROW: f64 = 2400.0;
const MIN_THROW: f64 = 150.0;
/// Pointer travel (pt) that turns a press into a lift (Windows `SM_CXDRAG`).
pub const LIFT_PT: f64 = 4.0;
const SWING_K: f64 = 38.0;
const SWING_C: f64 = 7.0;
const SWING_MAX: f64 = 0.42;
const RIDE_LOSE_GRIP: f64 = 1800.0;
/// Landing squash length (ms).
pub const LAND_MS: f64 = 110.0;
/// Crouch before a jump (ms).
pub const PREP_MS: f64 = 120.0;
/// FINAL §4.4: the most a pose may squash (vertical scale ≥ 1 − this).
pub const SQUASH_MAX: f64 = 0.06;
const STRETCH: f64 = 1.05;
const TILT_MAX_DEG: f64 = 18.0;

const TYPING_MS: f64 = 2000.0;
const POINTING_MS: f64 = 2000.0;
const TYPING_SIT_MS: f64 = 1200.0;
const TYPING_LOOK_MS: f64 = 4000.0;
const TYPING_DONE_MS: f64 = 12000.0;
/// The cursor must rest this long on a cat before it can be clicked (shell side).
pub const DWELL_MS: u32 = 250;
/// Breathing and blinking run this long after an event (A0).
pub const AMBIENT_MS: f64 = 20000.0;
const REACT_MS: f64 = 600.0;
const COMMIT_MS: f64 = 320.0;
const PURR_AFTER_MS: f64 = 500.0;
const PURR_MAX_MS: f64 = 4000.0;
const PET_SPACING_MS: f64 = 2000.0;
const CARD_MS: f64 = 3000.0;
const LOOK_MS: f64 = 1500.0;
const HELLO_MS: f64 = 900.0;
const STRETCH_MS: f64 = 300.0;
const DUET_MS: f64 = 600.0;
/// The 12 Hz stop-motion tick; also the shortest wake `schedule` asks for
/// unless a cat walks or moves continuously.
pub const TICK_MS: f64 = 83.0;
/// Cross-fades (Reduce Motion moves, coming out, going onto the glass).
pub const FADE_MS: f64 = 200.0;
const SINK_MS: f64 = 280.0;
/// Without input this long, the cats doze off (Momo 20 s later).
pub const SLEEPY_MS: f64 = 120_000.0;
/// Without input this long, you are away: no timers at all.
pub const AWAY_MS: f64 = 300_000.0;
const WELCOME_MS: f64 = 600_000.0;
const NOVELTY_MS: f64 = 600_000.0;
const HOUR_MS: f64 = 3_600_000.0;
const SETTLED_MS: f64 = 1_800_000.0;
/// FINAL §4.2: cats on the candidate glass come back out this long after the last key.
pub const GLASS_RETURN_MS: f64 = 8000.0;
/// FINAL §4.6: pointer sampling period while a cat on the desk is awake.
pub const AWAKE_SAMPLE_MS: u32 = 100;
/// FINAL §4.6: pointer sampling period while you are here and every cat sleeps.
pub const DROWSY_SAMPLE_MS: u32 = 500;
const KEEP_OUT_MARGIN: f64 = 12.0;
const CARET_LEAD: f64 = 40.0;
const CARET_SPAN: f64 = 420.0;
const KEY_WINDOW_MS: f64 = 1000.0;
const FAST_KEYS: usize = 7;
const A2_CAP: f64 = 2.0;
const A2_DAILY: u16 = 30;
const DAZE_DAILY: u8 = 2;
const MAX_GROUNDS: usize = 256;
const MAX_SIDES: usize = 64;
const DRAIN_ROUNDS: usize = 8;
const KEY_RING: usize = 32;
const NEVER: f64 = -1e9;
const INF: f64 = f64::INFINITY;

const MIMI: usize = 0;
const MOMO: usize = 1;

struct Persona {
    stride: f64,
    trot: f64,
    cadence: f64,
    reach_dx: f64,
    reach_up: f64,
    sit: [f64; 2],
    nap: [f64; 2],
    sleepy_lead: f64,
    slip: f64,
    typing_side: f64,
    door_dx: f64,
    door_vx: f64,
    a2_refill: f64,
}

/// PETS §3.4. Mimimo: playful, first to walk with you. Momo: gentle, stays home.
const PERSONA: [Persona; 2] = [
    Persona {
        stride: 7.0,
        trot: 10.0,
        cadence: 9.0,
        reach_dx: 380.0,
        reach_up: 320.0,
        sit: [20_000.0, 60_000.0],
        nap: [180_000.0, 600_000.0],
        sleepy_lead: 0.0,
        slip: 0.0,
        typing_side: -26.0,
        door_dx: -14.0,
        door_vx: -200.0,
        a2_refill: 180_000.0,
    },
    Persona {
        stride: 5.0,
        trot: 8.0,
        cadence: 7.0,
        reach_dx: 260.0,
        reach_up: 200.0,
        sit: [40_000.0, 120_000.0],
        nap: [300_000.0, 900_000.0],
        sleepy_lead: 20_000.0,
        slip: 1.0 / 6.0,
        typing_side: 26.0,
        door_dx: 14.0,
        door_vx: 120.0,
        a2_refill: 300_000.0,
    },
];

/// Art bits: what a skin can draw (a behaviour whose art is missing is skipped).
pub const ART_LOAF: u8 = 1;
pub const ART_GROOM: u8 = 2;
pub const ART_SLEEP: u8 = 4;
pub const ART_BACK: u8 = 8;
/// Walk frames. Without them the cats hop ([`Locomotion::Hop`]).
pub const ART_WALK: u8 = 16;
/// Hiding behind an edge (`edge_peek`/`edge_rest`/`edge_lounge`, pixel ★peek).
pub const ART_PEEK: u8 = 32;
/// Holding a window's side (`side_hold`).
pub const ART_SIDE: u8 = 64;
/// The clay cats as they ship (FINAL §4.4–4.5): no walk frames yet.
pub const ART_CLAY: u8 = ART_SLEEP | ART_PEEK | ART_SIDE;
/// The pixel cats (`cats-next.json` plus the ★ frames).
pub const ART_PIXEL: u8 = ART_LOAF | ART_SLEEP | ART_BACK | ART_WALK | ART_PEEK;

// ------------------------------------------------------------------------------------------------ public types

/// What a cat is doing (for the debug overlay and the shells' choice of art).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Act {
    Sit,
    Loaf,
    Groom,
    Nap,
    View,
    Daze,
    Stroll,
    Hop,
    Peek,
    Visit,
    Home,
    Side,
    Boop,
    Peekaboo,
    Typing,
    Yield,
    Fall,
    Held,
    Thrown,
    Land,
    Enter,
    Exit,
    Sleep,
    Glass,
}

/// Where a cat is.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Body {
    /// At home in the candidate window (not on the desk).
    Home,
    /// On the candidate glass while you type (FINAL §4.2); drawn by the IME.
    Glass,
    Ground,
    Air,
    /// Lifted by the pointer.
    Held,
}

/// The pose to draw. Shells map it to their art (clay, pixel, festival).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Pose {
    /// Not on the desk (home or on the glass): nothing to draw.
    None,
    Sit,
    Loaf,
    Groom,
    Sleep,
    Back,
    Look,
    Walk,
    Trot,
    Peek,
    Rest,
    Lounge,
    Side,
    Jump,
    Air,
    Happy,
    Stretch,
    Wave,
    Press,
    Held,
    /// Crouching before a jump.
    Prep,
    /// Just landed.
    Land,
}

/// Facial expression (pixel cats).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Face {
    Neutral,
    Up,
    Focus,
    Wide,
    Love,
    Dizzy,
    Left,
}

/// How a cat sits on its ground.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Seat {
    Top,
    /// Behind the edge: only the head and the paws over the edge show.
    Behind,
    /// Holding a window's side.
    Side,
}

/// Why a cat is reacting.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ReactKind {
    Commit,
    Tap,
    Purr,
    Found,
    Duet,
    Hello,
    Stretch,
    Card,
    Boop,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum GroundKind {
    /// The bottom of a screen.
    #[default]
    Floor,
    /// The Dock or the taskbar.
    Shelf,
    /// A window's top edge.
    Edge,
    /// The cats' home in the companion app (the sill).
    Home,
}

/// A horizontal segment a cat can stand on (PETS §2.1), in desktop points, y down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ground {
    /// Stable across measurements (the shell's choice); cats keep their ground by id.
    pub id: u32,
    pub kind: GroundKind,
    pub x0: f64,
    pub x1: f64,
    pub y: f64,
    /// The owner window's x origin: when it moves, cats standing on it ride along.
    pub ox: f64,
    /// A cat can hide behind it.
    pub behind: bool,
    /// Under the window you are using: a cat may pass but only peeks when it stops.
    pub peek_only: bool,
    /// The owner window (0: none). Never a title or an app name.
    pub owner: u32,
}

/// A window side a clay cat can hold (`side_hold`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Side {
    /// −1: the left side (Mimimo holds it), 1: the right side (Momo).
    pub dir: i8,
    /// The ground the cat stands on while holding it.
    pub ground: u32,
    pub stand_x: f64,
}

/// The cat door (menu bar item or tray icon).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Doors {
    /// Where cats appear when they come out, and their initial vertical speed.
    pub out_x: f64,
    pub out_y: f64,
    pub out_vy: f64,
    /// Where cats walk to when called home.
    pub home_x: f64,
}

impl Default for Doors {
    fn default() -> Self {
        Self { out_x: 700.0, out_y: 30.0, out_vy: 0.0, home_x: 700.0 }
    }
}

/// The union of the screens; thrown cats bounce off its sides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Walls {
    pub x0: f64,
    pub x1: f64,
    pub top: f64,
    pub bottom: f64,
}

impl Default for Walls {
    fn default() -> Self {
        Self { x0: 0.0, x1: 1440.0, top: 24.0, bottom: 900.0 }
    }
}

/// What the shell measured.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct World {
    pub grounds: Vec<Ground>,
    pub sides: Vec<Side>,
    pub doors: Doors,
    pub walls: Walls,
}

/// Body box of a cat (points).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}

/// Who sits where while you type (FINAL §4.2).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum TypingSeat {
    /// 乙 (default): Momo on the candidate glass, Mimimo walks along your window's top edge.
    #[default]
    Split,
    /// 甲 ("walk with typing: off"): both on the glass.
    Glass,
}

/// How cats cover distance, from the skin's art.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Locomotion {
    Walk,
    /// FINAL §4.4: clay without walk frames hops from place to place.
    Hop,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    pub reduce_motion: bool,
    pub typing: TypingSeat,
    /// [`ART_CLAY`], [`ART_PIXEL`] or any mix, per cat (Mimimo, Momo).
    pub art: [u8; 2],
    /// Body boxes (Mimimo, Momo), clamped to 8–512 pt.
    pub size: [Size; 2],
}

impl Default for Settings {
    /// Clay cats at the medium size, everything on.
    fn default() -> Self {
        Self {
            mode: Mode::Full,
            reduce_motion: false,
            typing: TypingSeat::Split,
            art: [ART_CLAY; 2],
            size: [Size { w: 34.0, h: 52.0 }, Size { w: 35.0, h: 52.0 }],
        }
    }
}

/// Pointer sampling and timer tier (FINAL §4.6 item 3).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Tier {
    /// No periodic timer, no sampling: hidden (full screen, game), no cat on
    /// the desk, or you are away. Arm only a one-shot "input is back" wake.
    Off,
    /// You are here and every cat on the desk sleeps: sample every [`DROWSY_SAMPLE_MS`].
    Drowsy,
    /// A cat on the desk is awake: sample every [`AWAKE_SAMPLE_MS`].
    Awake,
}

/// What the shell should do until the next call.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Schedule {
    pub tier: Tier,
    /// Something moves continuously (held, airborne, crouching, sinking, fading, landing): draw every frame.
    pub frames: bool,
    /// Monotonic ms of the next discrete change; `None`: nothing until input.
    /// At least [`TICK_MS`] away unless a cat walks.
    pub wake_at: Option<u64>,
}

/// The user's state, from timing only (PETS §3.3).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum UserState {
    Typing,
    Pointing,
    Present,
    Away,
}

/// Transform hints about the paws (clay cats), already within FINAL §4.4's limits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub scale_x: f64,
    /// ≥ 1 − [`SQUASH_MAX`].
    pub scale_y: f64,
    /// Degrees, clockwise.
    pub tilt: f64,
}

/// One cat as the shell draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CatView {
    pub body: Body,
    /// The point between the paws.
    pub x: f64,
    pub y: f64,
    /// 1: facing right, −1: left.
    pub facing: i8,
    pub pose: Pose,
    pub face: Face,
    pub seat: Seat,
    pub act: Act,
    pub react: Option<ReactKind>,
    pub asleep: bool,
    /// 0–1: how far it sank behind its edge (peekaboo).
    pub sink: f64,
    /// Walk frame parity.
    pub phase: u8,
    /// A step was taken within the last tick (clay: lift 3 pt).
    pub fresh_step: bool,
    /// Within [`FADE_MS`] of a cross-fade.
    pub fading: bool,
    /// The ground it stands on (0: none).
    pub ground: u32,
    pub shape: Shape,
}

/// Things the shell records or counts. None of them carries text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeskEvent {
    /// A pet that counts toward the level (at most once per cat every 2 s).
    Petted(Pet),
    /// A purr started (its reward follows the moment rules: 8 s, 12 a day).
    Purr(Pet),
    /// A hiding cat was found (a play).
    Found(Pet),
    /// Both cats were petted within a minute (a play for both; counts toward [`DUET_DAILY`]).
    Duet,
    /// A dropped or thrown cat landed (`edge`: on a window's top edge).
    DropAccepted { cat: Pet, edge: bool },
    /// A spontaneous moment spent the shared daily allowance.
    Moment,
    /// The day's greeting played.
    Hello,
    /// One step with your typing.
    Step,
    /// Went home into the candidate window.
    Home(Pet),
    /// Went onto the candidate glass while you type.
    Glass(Pet),
    /// Hopped onto the top edge of the window you type in.
    Roof(Pet),
    /// Started riding a window you drag.
    Rode(Pet),
}

impl Act {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sit => "sit",
            Self::Loaf => "loaf",
            Self::Groom => "groom",
            Self::Nap => "nap",
            Self::View => "view",
            Self::Daze => "daze",
            Self::Stroll => "stroll",
            Self::Hop => "hop",
            Self::Peek => "peek",
            Self::Visit => "visit",
            Self::Home => "home",
            Self::Side => "side",
            Self::Boop => "boop",
            Self::Peekaboo => "peekaboo",
            Self::Typing => "typing",
            Self::Yield => "yield",
            Self::Fall => "fall",
            Self::Held => "held",
            Self::Thrown => "thrown",
            Self::Land => "land",
            Self::Enter => "enter",
            Self::Exit => "exit",
            Self::Sleep => "sleep",
            Self::Glass => "glass",
        }
    }
}

impl Body {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Glass => "glass",
            Self::Ground => "ground",
            Self::Air => "air",
            Self::Held => "held",
        }
    }
}

impl Pose {
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Sit => "sit",
            Self::Loaf => "loaf",
            Self::Groom => "groom",
            Self::Sleep => "sleep",
            Self::Back => "back",
            Self::Look => "look",
            Self::Walk => "walk",
            Self::Trot => "trot",
            Self::Peek => "peek",
            Self::Rest => "rest",
            Self::Lounge => "lounge",
            Self::Side => "side",
            Self::Jump => "jump",
            Self::Air => "air",
            Self::Happy => "happy",
            Self::Stretch => "stretch",
            Self::Wave => "wave",
            Self::Press => "press",
            Self::Held => "held",
            Self::Prep => "prep",
            Self::Land => "land",
        }
    }
}

impl Face {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Up => "up",
            Self::Focus => "focus",
            Self::Wide => "wide",
            Self::Love => "love",
            Self::Dizzy => "dizzy",
            Self::Left => "left",
        }
    }
}

impl Seat {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Behind => "behind",
            Self::Side => "side",
        }
    }
}

impl ReactKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Commit => "commit",
            Self::Tap => "tap",
            Self::Purr => "purr",
            Self::Found => "found",
            Self::Duet => "duet",
            Self::Hello => "hello",
            Self::Stretch => "stretch",
            Self::Card => "card",
            Self::Boop => "boop",
        }
    }
}

// ------------------------------------------------------------------------------------------------ behaviour table

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Class {
    /// In place.
    A1,
    /// Moving (token bucket per cat).
    A2,
    /// Moments (the shared spontaneous allowance).
    A3,
}

struct Row {
    act: Act,
    class: Class,
    weight: [f64; 2],
    need: u8,
}

/// Shimeji's behaviors table (PETS §3.2). Moving needs no art: without walk
/// frames the move is a hop.
const ROWS: [Row; 14] = [
    Row { act: Act::Sit, class: Class::A1, weight: [1.0, 1.4], need: 0 },
    Row { act: Act::Loaf, class: Class::A1, weight: [0.8, 1.0], need: ART_LOAF },
    Row { act: Act::Groom, class: Class::A1, weight: [0.6, 1.0], need: ART_GROOM },
    Row { act: Act::Nap, class: Class::A1, weight: [0.7, 1.2], need: ART_SLEEP },
    Row { act: Act::View, class: Class::A1, weight: [0.5, 0.4], need: ART_BACK },
    Row { act: Act::Daze, class: Class::A1, weight: [0.0, 0.25], need: 0 },
    Row { act: Act::Stroll, class: Class::A2, weight: [1.4, 0.7], need: 0 },
    Row { act: Act::Hop, class: Class::A2, weight: [1.5, 0.5], need: 0 },
    Row { act: Act::Peek, class: Class::A2, weight: [1.3, 0.6], need: ART_PEEK },
    Row { act: Act::Visit, class: Class::A2, weight: [0.6, 1.5], need: 0 },
    Row { act: Act::Home, class: Class::A2, weight: [0.4, 1.2], need: 0 },
    Row { act: Act::Side, class: Class::A2, weight: [0.6, 0.9], need: ART_SIDE },
    Row { act: Act::Boop, class: Class::A3, weight: [1.0, 1.0], need: 0 },
    Row { act: Act::Peekaboo, class: Class::A3, weight: [1.0, 0.6], need: ART_PEEK },
];
const SIT_ROW: usize = 0;

fn row_of(act: Act) -> Option<usize> {
    ROWS.iter().position(|r| r.act == act)
}

/// Roaming and napping multipliers by day part; Mimimo is a little night owl.
fn day_mult(part: DayPart, cat: usize) -> (f64, f64) {
    match part {
        DayPart::Dawn | DayPart::Evening => (1.5, 0.8),
        DayPart::Day => (1.0, 1.2),
        DayPart::Night => (0.8, 1.2),
        DayPart::LateNight => (if cat == MIMI { 0.8 } else { 0.4 }, 2.0),
    }
}

// ------------------------------------------------------------------------------------------------ internal state

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Sit { ms: f64, pose: Option<Pose>, face: Option<Face> },
    Sleep { ms: f64 },
    Wake,
    Wait { ms: f64 },
    Face { to: usize },
    React { pose: Pose, face: Option<Face>, ms: f64 },
    Seat { seat: Seat, pose: Option<Pose>, ms: f64 },
    Sink { ms: f64 },
    Surface,
    Exit,
    Walk { to: f64, near: Option<f64>, hurry: bool },
    Jump { gid: u32, x: f64 },
}

const fn sit(ms: f64) -> Step {
    Step::Sit { ms, pose: None, face: None }
}

const PLAN_MAX: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Plan {
    steps: [Step; PLAN_MAX],
    len: usize,
}

impl Plan {
    const EMPTY: Self = Self { steps: [Step::Surface; PLAN_MAX], len: 0 };

    fn of(steps: &[Step]) -> Self {
        let mut p = Self::EMPTY;
        for (slot, s) in p.steps.iter_mut().zip(steps) {
            *slot = *s;
        }
        p.len = steps.len().min(PLAN_MAX);
        p
    }

    fn get(&self, i: usize) -> Option<Step> {
        if i < self.len {
            self.steps.get(i).copied()
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct React {
    pose: Pose,
    until: f64,
    kind: ReactKind,
    hop: bool,
    purr: bool,
    from: f64,
    face: Option<Face>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Air {
    /// The cat jumped by itself (no drag, aims for `target`).
    own: bool,
    target: Option<u32>,
    by_user: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Held {
    dx: f64,
    dy: f64,
    ang: f64,
    ang_v: f64,
    /// The last six pointer samples (time, x, y) for the throw.
    hist: [(f64, f64, f64); 6],
    n: usize,
}

/// What a landing does to the plan.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AfterJump {
    /// An ordinary landing: greet or sit.
    Land,
    /// A plan's jump: go on with the next step.
    Next,
    /// Typing and exit hops: keep the act and the current step.
    Resume,
}

#[derive(Clone, Debug, PartialEq)]
struct Cat {
    out: bool,
    body: Body,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    facing: f64,
    gid: Option<u32>,
    g_owner: u32,
    g_kind: GroundKind,
    g_ox: f64,
    g_y: f64,
    seat: Seat,
    act: Act,
    plan: Plan,
    pi: usize,
    t0: f64,
    next_step: f64,
    phase: u8,
    step_at: f64,
    pose: Pose,
    face: Face,
    react: Option<React>,
    asleep: bool,
    air: Option<Air>,
    held: Option<Held>,
    land_at: f64,
    land_hard: bool,
    sink: f64,
    sink_to: f64,
    last_event: f64,
    recent: [f64; ROWS.len()],
    fade_at: f64,
    lean: bool,
    prep_until: f64,
    jump_to: Option<(u32, f64)>,
    after_jump: AfterJump,
    drop_by_user: bool,
    behind_pose: Option<Pose>,
    pressed: bool,
    purred: bool,
    press_at: f64,
    press_x: f64,
    press_y: f64,
    look_until: f64,
    ride_at: f64,
    exit_pending: bool,
}

impl Cat {
    /// As the prototype's `newCat`: allowed out, still at home.
    fn new() -> Self {
        Self {
            out: true,
            body: Body::Home,
            x: 0.0,
            y: 0.0,
            vx: 0.0,
            vy: 0.0,
            facing: 1.0,
            gid: None,
            g_owner: 0,
            g_kind: GroundKind::Floor,
            g_ox: 0.0,
            g_y: 0.0,
            seat: Seat::Top,
            act: Act::Sit,
            plan: Plan::EMPTY,
            pi: 0,
            t0: 0.0,
            next_step: 0.0,
            phase: 0,
            step_at: NEVER,
            pose: Pose::Sit,
            face: Face::Neutral,
            react: None,
            asleep: false,
            air: None,
            held: None,
            land_at: NEVER,
            land_hard: false,
            sink: 0.0,
            sink_to: 0.0,
            last_event: 0.0,
            recent: [NEVER; ROWS.len()],
            fade_at: NEVER,
            lean: false,
            prep_until: 0.0,
            jump_to: None,
            after_jump: AfterJump::Land,
            drop_by_user: false,
            behind_pose: None,
            pressed: false,
            purred: false,
            press_at: 0.0,
            press_x: 0.0,
            press_y: 0.0,
            look_until: 0.0,
            ride_at: 0.0,
            exit_pending: false,
        }
    }

    fn on_desk(&self) -> bool {
        self.out && !matches!(self.body, Body::Home | Body::Glass)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Bucket {
    tokens: f64,
    at: f64,
    day: u16,
}

/// Seeded mulberry32, bit for bit the prototype's.
#[derive(Clone, Copy, Debug)]
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B_79F5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

fn clamp(v: f64, a: f64, b: f64) -> f64 {
    a.max(b.min(v))
}

fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// `Math.sign(v) || fallback`.
fn sign_or(v: f64, fallback: f64) -> f64 {
    let s = sign(v);
    if s == 0.0 {
        fallback
    } else {
        s
    }
}

fn hypot(a: f64, b: f64) -> f64 {
    (a * a + b * b).sqrt()
}

fn sanitize_settings(mut s: Settings) -> Settings {
    for (art, size) in s.art.iter_mut().zip(&mut s.size) {
        *art &= 0x7F;
        let ok = |v: f64, d: f64| if v.is_finite() { v.clamp(8.0, 512.0) } else { d };
        *size = Size { w: ok(size.w, 34.0), h: ok(size.h, 52.0) };
    }
    s
}

fn sanitize_world(w: World) -> World {
    let finite = |v: &[f64]| v.iter().all(|x| x.is_finite());
    let grounds = w
        .grounds
        .into_iter()
        .filter(|g| finite(&[g.x0, g.x1, g.y, g.ox]) && g.x1 >= g.x0)
        .take(MAX_GROUNDS)
        .collect();
    let sides = w.sides.into_iter().filter(|s| s.stand_x.is_finite() && s.dir != 0).take(MAX_SIDES).collect();
    let d = w.doors;
    let doors = if finite(&[d.out_x, d.out_y, d.out_vy, d.home_x]) { d } else { Doors::default() };
    let l = w.walls;
    let walls = if finite(&[l.x0, l.x1, l.top, l.bottom]) && l.x1 > l.x0 && l.bottom > l.top { l } else { Walls::default() };
    World { grounds, sides, doors, walls }
}

/// See the module documentation.
#[derive(Clone, Debug)]
pub struct Desk {
    s: Settings,
    now: f64,
    day: u32,
    minute: u16,
    rng: Rng,
    world: World,
    keep_out: Vec<Rect>,
    caret: Option<Rect>,
    caret_owner: u32,
    composing: bool,
    last_key: f64,
    last_pointer: f64,
    last_input: f64,
    key_times: [f64; KEY_RING],
    key_n: usize,
    cursor: Option<(f64, f64, bool)>,
    present_since: Option<f64>,
    back_at: Option<f64>,
    a2: [Bucket; 2],
    a3: Bucket,
    session: u8,
    daze: u8,
    duet: u8,
    greeted: bool,
    hidden: bool,
    walker: Option<usize>,
    events: Vec<DeskEvent>,
    last_pet: [f64; 2],
    pet_at: [f64; 2],
    last_pulse: Option<(u32, u32, u32)>,
    cats: [Cat; 2],
}

const fn pet_of(i: usize) -> Pet {
    if i == MIMI {
        Pet::Mimimo
    } else {
        Pet::Momo
    }
}

impl Desk {
    /// Both cats start at home in the candidate window; bring them out with
    /// [`Desk::set_out`]. `seed` drives every choice.
    pub fn new(settings: Settings, seed: u32) -> Self {
        let full = Bucket { tokens: 2.0, at: 0.0, day: 0 };
        Self {
            s: sanitize_settings(settings),
            now: 0.0,
            day: 0,
            minute: 900,
            rng: Rng(seed),
            world: World::default(),
            keep_out: Vec::new(),
            caret: None,
            caret_owner: 0,
            composing: false,
            last_key: NEVER,
            last_pointer: NEVER,
            last_input: NEVER,
            key_times: [0.0; KEY_RING],
            key_n: 0,
            cursor: None,
            present_since: None,
            back_at: None,
            a2: [full; 2],
            a3: full,
            session: 0,
            daze: 0,
            duet: 0,
            greeted: false,
            hidden: false,
            walker: None,
            events: Vec::new(),
            last_pet: [NEVER; 2],
            pet_at: [NEVER; 2],
            last_pulse: None,
            cats: [Cat::new(), Cat::new()],
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.s
    }

    /// Mode, Reduce Motion, typing seat, skin art, size: takes effect from the next step.
    pub fn set_settings(&mut self, clock: Clock, settings: Settings) {
        self.advance(clock);
        self.s = sanitize_settings(settings);
    }

    /// Adopt today's shared limits from the state file (the IME's director
    /// and earlier runs of this process): spontaneous moments, duets, greeting.
    pub fn adopt(&mut self, daily: &Daily) {
        if daily.day > self.day {
            self.new_day(daily.day);
        }
        if daily.day == self.day {
            self.a3.day = self.a3.day.max(u16::from(daily.spontaneous));
            self.duet = self.duet.max(daily.duets);
            self.greeted |= daily.greeted;
        }
    }

    /// Drains what happened since the last call.
    pub fn take_events(&mut self) -> Vec<DeskEvent> {
        core::mem::take(&mut self.events)
    }

    pub fn user_state(&self) -> UserState {
        if self.typing_now() {
            UserState::Typing
        } else if self.now - self.last_pointer < POINTING_MS {
            UserState::Pointing
        } else if self.user_idle() < AWAY_MS {
            UserState::Present
        } else {
            UserState::Away
        }
    }

    pub fn locomotion(&self, cat: Pet) -> Locomotion {
        if self.walks(pet_index(cat)) {
            Locomotion::Walk
        } else {
            Locomotion::Hop
        }
    }

    pub fn hidden(&self) -> bool {
        self.hidden
    }

    // ---- world ---------------------------------------------------------------------------------------

    /// A new measurement. Cats keep their ground by id (or, when an edge was
    /// split, the piece of the same window under them), ride along when it
    /// moved, and fall when it is gone (Reduce Motion: fade to the ground below).
    pub fn set_world(&mut self, clock: Clock, world: World) {
        self.advance(clock);
        self.world = sanitize_world(world);
        let now = self.now;
        for i in 0..2 {
            if self.cats[i].body != Body::Ground {
                continue;
            }
            let mut g = self.ground(self.cats[i].gid);
            if g.is_none() && self.cats[i].g_owner != 0 {
                let c = &self.cats[i];
                let m0 = self.s.size[i].w * 0.3;
                g = self
                    .world
                    .grounds
                    .iter()
                    .find(|h| {
                        h.owner == c.g_owner
                            && h.kind == c.g_kind
                            && c.x + (h.ox - c.g_ox) >= h.x0 - m0
                            && c.x + (h.ox - c.g_ox) <= h.x1 + m0
                    })
                    .copied();
                if let Some(h) = g {
                    self.cats[i].gid = Some(h.id);
                }
            }
            let Some(g) = g else {
                self.lose(i, 0.0, 0.0);
                continue;
            };
            let c = &mut self.cats[i];
            let (dx, dy) = (g.ox - c.g_ox, g.y - c.g_y);
            if dx != 0.0 || dy != 0.0 {
                let dt = (now - c.ride_at).max(16.0);
                let speed = hypot(dx, dy) / dt * 1000.0;
                let fresh = now - c.ride_at > 1000.0;
                c.x += dx;
                c.y = g.y;
                c.g_ox = g.ox;
                c.g_y = g.y;
                c.ride_at = now;
                if speed > RIDE_LOSE_GRIP && !self.s.reduce_motion {
                    self.lose(i, dx / dt * 1000.0, dy / dt * 1000.0);
                    continue;
                }
                if dx.abs() > 1.0 && fresh {
                    self.events.push(DeskEvent::Rode(pet_of(i)));
                }
            }
            let m = self.s.size[i].w * 0.3;
            let (x0, x1) = self.span(&g);
            let c = &mut self.cats[i];
            if c.x < x0 - m || c.x > x1 + m {
                self.lose(i, 0.0, 0.0);
            } else {
                c.x = clamp(c.x, x0, x1);
                self.reground(i);
            }
        }
    }

    fn ground(&self, id: Option<u32>) -> Option<Ground> {
        let id = id?;
        self.world.grounds.iter().find(|g| g.id == id).copied()
    }

    /// Grounds on one line that touch form one walkable span.
    fn span(&self, g: &Ground) -> (f64, f64) {
        let (mut x0, mut x1) = (g.x0, g.x1);
        let mut grew = true;
        while grew {
            grew = false;
            for h in &self.world.grounds {
                if (h.y - g.y).abs() < 0.5 && h.kind == g.kind {
                    if h.x1 >= x0 - 1.0 && h.x0 < x0 {
                        x0 = h.x0;
                        grew = true;
                    }
                    if h.x0 <= x1 + 1.0 && h.x1 > x1 {
                        x1 = h.x1;
                        grew = true;
                    }
                }
            }
        }
        (x0, x1)
    }

    fn reground(&mut self, i: usize) {
        let Some(g) = self.ground(self.cats[i].gid) else { return };
        let x = self.cats[i].x;
        if x >= g.x0 && x <= g.x1 {
            return;
        }
        if let Some(h) =
            self.world.grounds.iter().find(|h| (h.y - g.y).abs() < 0.5 && h.kind == g.kind && x >= h.x0 && x <= h.x1)
        {
            self.cats[i].gid = Some(h.id);
            self.cats[i].g_ox = h.ox;
        }
    }

    fn ground_below(&self, x: f64, y: f64, except: Option<u32>) -> Option<Ground> {
        let mut best: Option<Ground> = None;
        for g in &self.world.grounds {
            if Some(g.id) != except && x >= g.x0 && x <= g.x1 && g.y >= y && best.is_none_or(|b| g.y < b.y) {
                best = Some(*g);
            }
        }
        best
    }

    fn home_ground(&self) -> Option<Ground> {
        let gs = &self.world.grounds;
        gs.iter()
            .find(|g| g.kind == GroundKind::Home)
            .or_else(|| gs.iter().find(|g| g.kind == GroundKind::Shelf && !g.peek_only))
            .or_else(|| gs.iter().find(|g| g.kind == GroundKind::Floor))
            .copied()
    }

    fn body_box(&self, i: usize, x: f64, y: f64) -> Rect {
        let s = self.s.size[i];
        Rect { x: x - s.w / 2.0, y: y - s.h, w: s.w, h: s.h }
    }

    fn in_keep_out(&self, i: usize, x: f64, y: f64) -> bool {
        let b = self.body_box(i, x, y);
        self.keep_out.iter().any(|k| b.overlaps(k))
    }

    /// The window you type in (FINAL §4.3): the caret's window, while you typed in the last 5 minutes.
    fn yours(&self, g: &Ground) -> bool {
        self.caret_owner != 0 && g.owner == self.caret_owner && self.now - self.last_key < AWAY_MS
    }

    fn can(&self, i: usize, art: u8) -> bool {
        self.s.art[i] & art == art
    }

    fn walks(&self, i: usize) -> bool {
        self.can(i, ART_WALK)
    }

    fn lose(&mut self, i: usize, vx: f64, vy: f64) {
        if self.s.reduce_motion {
            self.relocate(i);
            return;
        }
        let c = &mut self.cats[i];
        c.body = Body::Air;
        c.vx = vx * 0.6;
        c.vy = vy.min(0.0) * 0.6;
        c.air = Some(Air { own: false, target: None, by_user: false });
        c.gid = None;
        c.act = Act::Fall;
        c.plan = Plan::EMPTY;
        c.react = None;
        c.asleep = false;
        c.sink = 0.0;
        c.sink_to = 0.0;
        // Not in the prototype: a fall cancels a pending jump and the hiding seat.
        c.seat = Seat::Top;
        c.prep_until = 0.0;
        c.jump_to = None;
        c.after_jump = AfterJump::Land;
    }

    /// Reduce Motion: no falls. Fade out, fade in on the ground below (or home).
    fn relocate(&mut self, i: usize) {
        let (x, y) = (self.cats[i].x, self.cats[i].y);
        let g = self
            .ground_below(x, y - 1.0, None)
            .or_else(|| self.home_ground())
            .or_else(|| self.world.grounds.first().copied());
        let Some(g) = g else { return };
        self.place_on(i, &g, clamp(x, g.x0, g.x1));
        let c = &mut self.cats[i];
        c.fade_at = self.now;
        c.plan = Plan::EMPTY;
    }

    fn place_on(&mut self, i: usize, g: &Ground, x: f64) {
        let c = &mut self.cats[i];
        c.body = Body::Ground;
        c.gid = Some(g.id);
        c.g_owner = g.owner;
        c.g_kind = g.kind;
        c.g_ox = g.ox;
        c.g_y = g.y;
        c.x = x;
        c.y = g.y;
        c.vx = 0.0;
        c.vy = 0.0;
        c.seat = Seat::Top;
    }

    // ---- input ---------------------------------------------------------------------------------------

    /// Brings time forward when the clock moved (input handlers call it first).
    fn advance(&mut self, clock: Clock) {
        if clock.mono_ms as f64 > self.now || clock.day > self.day {
            self.update(clock);
        }
    }

    fn typing_now(&self) -> bool {
        self.composing || self.now - self.last_key < TYPING_MS
    }

    fn user_idle(&self) -> f64 {
        self.now - self.last_key.max(self.last_pointer).max(self.last_input)
    }

    /// A pulse from the IME. `caret_owner` is the window holding the composition
    /// origin, found by the shell from window rectangles (0: unknown). Each new
    /// key is one step (steps never queue); a new commit is a happy hop.
    pub fn pulse(&mut self, clock: Clock, pulse: &Pulse, caret_owner: u32) {
        self.advance(clock);
        let (keys, commits) = match self.last_pulse {
            Some((seq, _, _)) if seq == pulse.seq => return,
            Some((_, k, c)) => {
                let d = |now: u32, was: u32| {
                    let n = now.wrapping_sub(was);
                    if n > 1000 {
                        1
                    } else {
                        n
                    }
                };
                (d(pulse.keys, k), d(pulse.commits, c))
            }
            None => (pulse.keys.min(1), pulse.commits.min(1)),
        };
        self.last_pulse = Some((pulse.seq, pulse.keys, pulse.commits));
        self.compose(pulse.composing, pulse.caret_line(), pulse.candidate_box(), caret_owner);
        if keys > 0 {
            self.key(keys);
        }
        if commits > 0 {
            self.commit();
        }
    }

    fn compose(&mut self, on: bool, caret: Option<Rect>, cand: Option<Rect>, owner: u32) {
        self.composing = on;
        if caret.is_some() {
            self.caret = caret;
        }
        self.caret_owner = owner;
        self.keep_out.clear();
        if let (true, Some(k)) = (on, caret) {
            let m = KEEP_OUT_MARGIN;
            self.keep_out.push(Rect { x: k.x - CARET_LEAD - m, y: k.y - m, w: CARET_SPAN + 2.0 * m, h: k.h + 2.0 * m });
            if let Some(b) = cand {
                self.keep_out.push(Rect { x: b.x - m, y: b.y - m, w: b.w + 2.0 * m, h: b.h + 2.0 * m });
            }
        }
        for i in 0..2 {
            let c = &self.cats[i];
            if c.body == Body::Ground && self.in_keep_out(i, c.x, c.y) {
                self.yield_from(i);
            }
        }
    }

    fn key(&mut self, count: u32) {
        self.arrive();
        let now = self.now;
        self.last_key = now;
        for _ in 0..count.min(16) {
            if self.key_n == KEY_RING {
                self.key_times.copy_within(1.., 0);
                self.key_n -= 1;
            }
            self.key_times[self.key_n] = now;
            self.key_n += 1;
        }
        let stale = self.key_times[..self.key_n].iter().take_while(|t| now - **t > KEY_WINDOW_MS).count();
        self.key_times.copy_within(stale..self.key_n, 0);
        self.key_n -= stale;
        if self.hidden {
            return;
        }
        // FINAL §4.2: who sits on the candidate glass while you type.
        if self.s.typing == TypingSeat::Glass {
            self.onto_glass(MIMI);
        }
        self.onto_glass(MOMO);
        let Some(w) = self.walker_for() else { return };
        if self.cats[w].asleep {
            self.wake_up(w);
            return;
        }
        let moved_window = {
            let c = &self.cats[w];
            c.body == Body::Ground
                && c.prep_until == 0.0
                && self.caret_owner != 0
                && self.ground(c.gid).is_some_and(|g| g.owner != self.caret_owner)
        };
        if (self.cats[w].act != Act::Typing || moved_window) && !self.start_typing(w) {
            return;
        }
        if self.s.reduce_motion {
            let cx = self.caret.map_or(self.cats[w].x, |k| k.x);
            let c = &mut self.cats[w];
            c.facing = sign_or(cx - c.x, c.facing);
            c.pose = Pose::Look;
            return;
        }
        let c = &self.cats[w];
        // Keys during a hop are dropped, never queued (the prototype stepped during the crouch).
        if c.body != Body::Ground || c.air.is_some() || c.prep_until > 0.0 {
            return;
        }
        self.step_typing(w);
    }

    fn commit(&mut self) {
        let Some(w) = self.walker else { return };
        if self.cats[w].body != Body::Ground || self.hidden {
            return;
        }
        let now = self.now;
        let hop = !self.s.reduce_motion;
        let c = &mut self.cats[w];
        c.react = Some(React { pose: Pose::Happy, until: now + COMMIT_MS, kind: ReactKind::Commit, hop, purr: false, from: now, face: None });
        c.last_event = now;
    }

    /// A pointer sample (moved, or a button changed). A sample that did not
    /// change is not activity, so the shell may report every sample.
    pub fn pointer(&mut self, clock: Clock, x: f64, y: f64, down: bool) {
        self.advance(clock);
        if !(x.is_finite() && y.is_finite()) || self.cursor == Some((x, y, down)) {
            return;
        }
        self.arrive();
        self.last_pointer = self.now;
        self.cursor = Some((x, y, down));
    }

    /// The system's idle time (`CGEventSourceSecondsSinceLastEventType`,
    /// `GetLastInputInfo`), read at the shell's checkpoints: activity the IME
    /// and the pointer samples did not see.
    pub fn input_idle(&mut self, clock: Clock, idle_ms: u64) {
        self.advance(clock);
        let at = self.now - idle_ms as f64;
        if at > self.last_key.max(self.last_pointer).max(self.last_input) {
            self.arrive();
            self.last_input = at;
        }
    }

    fn arrive(&mut self) {
        let idle = self.user_idle();
        if idle >= AWAY_MS {
            if idle >= WELCOME_MS {
                self.back_at = Some(self.now);
            }
            self.present_since = Some(self.now);
            self.session = 0;
            // Cats that fell asleep because you left sleep on a little, then wake by themselves.
            for i in 0..2 {
                let c = &self.cats[i];
                if c.asleep && matches!(c.plan.get(c.pi), Some(Step::Sleep { ms }) if ms == INF) {
                    let ms = 60_000.0 + 180_000.0 * self.rng.next();
                    let c = &mut self.cats[i];
                    c.plan = Plan::of(&[Step::Sleep { ms }, Step::Wake]);
                    c.pi = 0;
                    c.t0 = self.now;
                }
            }
        } else if self.present_since.is_none() {
            self.present_since = Some(self.now);
        }
    }

    /// Full screen or a game on the cats' screen (or put away): nothing runs, nothing is drawn.
    pub fn set_hidden(&mut self, clock: Clock, hidden: bool) {
        self.advance(clock);
        if self.hidden == hidden {
            return;
        }
        self.hidden = hidden;
        for i in 0..2 {
            if !self.cats[i].out {
                continue;
            }
            self.cats[i].fade_at = self.now;
            if !hidden {
                self.cats[i].last_event = self.now;
                if self.cats[i].body == Body::Ground && self.ground(self.cats[i].gid).is_none() {
                    self.lose(i, 0.0, 0.0);
                }
            }
        }
    }

    /// A press on a cat (only after the dwell made it clickable, shell side).
    pub fn press(&mut self, clock: Clock, cat: Pet, x: f64, y: f64) {
        self.advance(clock);
        let i = pet_index(cat);
        if !(x.is_finite() && y.is_finite()) || !self.cats[i].on_desk() || self.hidden {
            return;
        }
        let c = &mut self.cats[i];
        c.press_at = self.now;
        c.press_x = x;
        c.press_y = y;
        c.pressed = true;
        c.purred = false;
        c.last_event = self.now;
    }

    /// The pointer moved while pressed: past [`LIFT_PT`] the cat is lifted by the scruff.
    pub fn drag(&mut self, clock: Clock, cat: Pet, x: f64, y: f64) {
        self.advance(clock);
        let i = pet_index(cat);
        if !(x.is_finite() && y.is_finite()) || !self.cats[i].on_desk() {
            return;
        }
        let h = self.s.size[i].h;
        let now = self.now;
        let c = &mut self.cats[i];
        if !c.pressed && c.body != Body::Held {
            return;
        }
        if c.body != Body::Held {
            if hypot(x - c.press_x, y - c.press_y) < LIFT_PT {
                return;
            }
            c.body = Body::Held;
            c.gid = None;
            c.plan = Plan::EMPTY;
            c.react = None;
            c.asleep = false;
            c.sink = 0.0;
            c.sink_to = 0.0;
            c.act = Act::Held;
            // Not in the prototype: a lift cancels a pending jump and the hiding seat.
            c.seat = Seat::Top;
            c.prep_until = 0.0;
            c.jump_to = None;
            c.after_jump = AfterJump::Land;
            c.held = Some(Held {
                dx: c.press_x - c.x,
                dy: (c.y - h * 0.82) - c.press_y,
                ang: 0.0,
                ang_v: 0.0,
                hist: [(0.0, 0.0, 0.0); 6],
                n: 0,
            });
            if self.walker == Some(i) {
                self.walker = None;
            }
        }
        let c = &mut self.cats[i];
        let Some(hd) = c.held.as_mut() else { return };
        if hd.n == hd.hist.len() {
            hd.hist.copy_within(1.., 0);
            hd.n -= 1;
        }
        hd.hist[hd.n] = (now, x, y);
        hd.n += 1;
        let nx = x - hd.dx;
        let ny = y + hd.dy + h * 0.82;
        let ax = nx - c.x;
        hd.ang_v += -ax * 0.012 - SWING_K * hd.ang * 0.016 - SWING_C * hd.ang_v * 0.016;
        c.x = nx;
        c.y = ny;
        c.facing = if ax > 0.5 {
            1.0
        } else if ax < -0.5 {
            -1.0
        } else {
            c.facing
        };
        c.last_event = now;
    }

    /// The button came up: a click pets, a long press ends the purr, a lifted
    /// cat drops or flies (velocity of the last 80 ms or so).
    pub fn release(&mut self, clock: Clock, cat: Pet) {
        self.advance(clock);
        let i = pet_index(cat);
        let c = &mut self.cats[i];
        let was_pressed = c.pressed;
        c.pressed = false;
        if c.body != Body::Held {
            if !was_pressed {
                return;
            }
            if c.react.is_some_and(|r| r.purr) {
                if let Some(r) = c.react.as_mut() {
                    r.until = self.now;
                }
            } else {
                self.pet_inner(i, false);
            }
            return;
        }
        let (mut vx, mut vy) = (0.0, 0.0);
        if let Some(h) = c.held {
            if h.n > 1 {
                let (a, b) = (h.hist[0], h.hist[h.n - 1]);
                let dt = (b.0 - a.0).max(16.0);
                vx = (b.1 - a.1) / dt * 1000.0;
                vy = (b.2 - a.2) / dt * 1000.0;
            }
        }
        let sp = hypot(vx, vy);
        if sp > MAX_THROW {
            vx *= MAX_THROW / sp;
            vy *= MAX_THROW / sp;
        }
        if sp < MIN_THROW {
            vx = 0.0;
            vy = 0.0;
        }
        c.held = None;
        if self.s.reduce_motion {
            self.relocate(i);
            self.cats[i].drop_by_user = true;
            let g = self.ground(self.cats[i].gid);
            self.land(i, g, 0.0);
            return;
        }
        let c = &mut self.cats[i];
        c.body = Body::Air;
        c.vx = vx;
        c.vy = vy;
        c.air = Some(Air { own: false, target: None, by_user: true });
        c.act = if sp >= MIN_THROW { Act::Thrown } else { Act::Fall };
    }

    /// The menu's "pet" (a click arrives through [`Desk::release`]).
    pub fn pet(&mut self, clock: Clock, cat: Pet) {
        self.advance(clock);
        self.pet_inner(pet_index(cat), false);
    }

    fn pet_inner(&mut self, i: usize, purr: bool) {
        if !self.cats[i].on_desk() || self.hidden {
            return;
        }
        if self.cats[i].asleep {
            self.wake_up(i);
        }
        let now = self.now;
        let cat = pet_of(i);
        let c = &mut self.cats[i];
        let pose = match (purr, i) {
            (true, MIMI) => Pose::Sleep,
            _ => Pose::Happy,
        };
        let mut react = React {
            pose,
            until: now + if purr { PURR_MAX_MS } else { REACT_MS },
            kind: if purr { ReactKind::Purr } else { ReactKind::Tap },
            hop: false,
            purr,
            from: now,
            face: None,
        };
        if c.act == Act::Peekaboo && c.sink_to > 0.0 {
            c.sink_to = 0.0;
            react.kind = ReactKind::Found;
            self.events.push(DeskEvent::Found(cat));
        }
        c.react = Some(react);
        if purr {
            c.purred = true;
        }
        if now - self.last_pet[i] >= PET_SPACING_MS {
            self.last_pet[i] = now;
            self.events.push(DeskEvent::Petted(cat));
        }
        if purr {
            self.events.push(DeskEvent::Purr(cat));
        }
        self.pet_at[i] = now;
        self.cats[i].last_event = now;
        let o = 1 - i;
        if now - self.pet_at[o] < DUET_WINDOW_MS as f64
            && self.duet < DUET_DAILY
            && self.cats[o].out
            && self.cats[o].body == Body::Ground
        {
            self.duet += 1;
            self.pet_at = [NEVER; 2];
            let hop = !self.s.reduce_motion;
            for k in [i, o] {
                let pose = if k == MOMO { Pose::Jump } else { Pose::Happy };
                self.cats[k].react =
                    Some(React { pose, until: now + DUET_MS, kind: ReactKind::Duet, hop, purr: false, from: now, face: None });
                self.cats[k].last_event = now;
            }
            self.events.push(DeskEvent::Duet);
        }
    }

    /// A click on an edge where a cat is hiding finds it. True when one was found.
    pub fn seat_tap(&mut self, clock: Clock, x: f64, y: f64) -> bool {
        self.advance(clock);
        for i in 0..2 {
            let c = &self.cats[i];
            if c.act == Act::Peekaboo
                && c.sink_to > 0.0
                && (c.x - x).abs() < self.s.size[i].w
                && (c.y - y).abs() < 24.0
            {
                self.pet_inner(i, false);
                return true;
            }
        }
        false
    }

    /// The cursor rested on a cat (it is now clickable): it turns to look,
    /// unless it sleeps, walks with you or is busy.
    pub fn notice(&mut self, clock: Clock, cat: Pet, x: f64) {
        self.advance(clock);
        let i = pet_index(cat);
        let now = self.now;
        let c = &mut self.cats[i];
        if !x.is_finite()
            || c.body != Body::Ground
            || c.asleep
            || c.act == Act::Typing
            || c.react.is_some()
            || c.seat != Seat::Top
        {
            return;
        }
        c.facing = sign_or(x - c.x, c.facing);
        c.face = Face::Up;
        c.look_until = now + LOOK_MS;
        c.last_event = now;
    }

    /// Double-click: the name card is showing; the cat looks at you.
    pub fn card(&mut self, clock: Clock, cat: Pet) {
        self.advance(clock);
        let i = pet_index(cat);
        if !self.cats[i].on_desk() {
            return;
        }
        let now = self.now;
        let c = &mut self.cats[i];
        c.react = Some(React { pose: Pose::Look, until: now + CARD_MS, kind: ReactKind::Card, hop: false, purr: false, from: now, face: None });
        c.last_event = now;
    }

    /// Come out through the cat door, or walk to it and go home (PETS §5).
    pub fn set_out(&mut self, clock: Clock, cat: Pet, out: bool) {
        self.advance(clock);
        let i = pet_index(cat);
        let now = self.now;
        if self.cats[i].out == out && self.cats[i].body != Body::Home {
            return;
        }
        if out {
            let d = self.world.doors;
            let p = &PERSONA[i];
            let c = &mut self.cats[i];
            c.out = true;
            c.body = Body::Air;
            c.x = d.out_x + p.door_dx;
            c.y = d.out_y;
            c.vx = p.door_vx;
            c.vy = d.out_vy;
            c.air = Some(Air { own: false, target: None, by_user: false });
            c.act = Act::Enter;
            c.fade_at = now;
            c.plan = Plan::EMPTY;
            c.pi = 0;
            c.seat = Seat::Top;
            c.asleep = false;
            c.exit_pending = false;
            if self.s.reduce_motion {
                self.relocate(i);
            }
        } else {
            if self.walker == Some(i) {
                self.walker = None;
            }
            let c = &mut self.cats[i];
            if matches!(c.body, Body::Home | Body::Glass) {
                c.body = Body::Home;
                c.out = false;
                self.events.push(DeskEvent::Home(cat));
                return;
            }
            c.act = Act::Exit;
            c.plan = Plan::of(&[Step::Exit]);
            c.pi = 0;
            c.t0 = now;
            c.exit_pending = c.body != Body::Ground;
        }
    }

    /// Puts a cat on a ground directly (restoring the last place at launch,
    /// scripted scenes). False when the ground is unknown.
    pub fn place(&mut self, clock: Clock, cat: Pet, ground: u32, x: f64) -> bool {
        self.advance(clock);
        let i = pet_index(cat);
        let Some(g) = self.ground(Some(ground)) else { return false };
        if !x.is_finite() {
            return false;
        }
        self.place_on(i, &g, x);
        self.cats[i].out = true;
        true
    }

    /// Sit still until something happens to it (debug menu, scripted scenes).
    pub fn stay(&mut self, clock: Clock, cat: Pet) {
        self.advance(clock);
        let c = &mut self.cats[pet_index(cat)];
        c.plan = Plan::of(&[sit(INF)]);
        c.pi = 0;
        c.t0 = self.now;
        c.act = Act::Sit;
    }

    /// Start a behaviour of the table now, regardless of budgets (debug menu,
    /// scripted scenes). False when it cannot run here.
    pub fn force(&mut self, clock: Clock, cat: Pet, act: Act) -> bool {
        self.advance(clock);
        let i = pet_index(cat);
        if self.cats[i].body != Body::Ground || row_of(act).is_none() {
            return false;
        }
        let g = self.ground(self.cats[i].gid);
        let Some(plan) = self.plan_for(act, i, g) else { return false };
        let c = &mut self.cats[i];
        c.plan = plan;
        c.pi = 0;
        c.t0 = self.now;
        c.act = act;
        true
    }

    // ---- typing (PETS §4.2, FINAL §4.2–4.3) ---------------------------------------------------------------

    fn onto_glass(&mut self, i: usize) {
        let now = self.now;
        let c = &mut self.cats[i];
        if !c.out || c.body != Body::Ground || c.pressed {
            return;
        }
        c.body = Body::Glass;
        c.gid = None;
        c.seat = Seat::Top;
        c.plan = Plan::EMPTY;
        c.pi = 0;
        c.react = None;
        c.asleep = false;
        c.sink = 0.0;
        c.sink_to = 0.0;
        c.prep_until = 0.0;
        c.jump_to = None;
        c.after_jump = AfterJump::Land;
        c.act = Act::Glass;
        c.pose = Pose::Sit;
        c.face = Face::Neutral;
        c.lean = false;
        c.fade_at = now;
        if self.walker == Some(i) {
            self.walker = None;
        }
        self.events.push(DeskEvent::Glass(pet_of(i)));
    }

    /// Back from the glass: it drops from where the candidate window was,
    /// beneath the column you typed in (or from the door).
    fn off_glass(&mut self, i: usize) {
        let now = self.now;
        let w = self.world.walls;
        let half = self.s.size[i].w / 2.0;
        let c = &mut self.cats[i];
        c.air = Some(Air { own: false, target: None, by_user: false });
        c.body = Body::Air;
        c.vx = 0.0;
        c.vy = 0.0;
        c.act = Act::Enter;
        c.pose = Pose::Air;
        c.seat = Seat::Top;
        c.fade_at = now;
        match self.caret {
            Some(k) => {
                c.x = clamp(k.x + PERSONA[i].typing_side, w.x0 + half, w.x1 - half);
                c.y = k.y + k.h + CANDIDATE_GAP + CANDIDATE_HEIGHT;
            }
            None => {
                c.x = self.world.doors.out_x + PERSONA[i].door_dx;
                c.y = self.world.doors.out_y;
            }
        }
        if self.s.reduce_motion {
            self.relocate(i);
        }
    }

    fn walker_for(&mut self) -> Option<usize> {
        if let Some(w) = self.walker {
            if self.cats[w].on_desk() {
                return Some(w);
            }
            self.walker = None;
        }
        if self.s.typing != TypingSeat::Split {
            return None;
        }
        let c = &self.cats[MIMI];
        if !c.out || c.body != Body::Ground {
            return None;
        }
        self.walker = Some(MIMI);
        Some(MIMI)
    }

    /// False when the walker went onto the glass instead.
    fn start_typing(&mut self, w: usize) -> bool {
        let now = self.now;
        let owner = self.caret_owner;
        let roof = self
            .world
            .grounds
            .iter()
            .find(|g| g.kind == GroundKind::Edge && g.owner != 0 && g.owner == owner && !g.peek_only)
            .copied();
        let on_roof = self.ground(self.cats[w].gid).is_some_and(|g| g.kind == GroundKind::Edge && g.owner != 0 && g.owner == owner);
        let c = &mut self.cats[w];
        c.act = Act::Typing;
        c.plan = Plan::EMPTY;
        c.t0 = now;
        if on_roof || self.s.reduce_motion {
            return true;
        }
        // The first key hops onto the top edge of the window you type in.
        if let (Some(roof), Some(caret)) = (roof, self.caret) {
            if self.reachable(w, &roof) {
                let x = clamp(caret.x, roof.x0, roof.x1);
                if !self.in_keep_out(w, x, roof.y) {
                    self.jump(w, &roof, x, AfterJump::Resume);
                    self.events.push(DeskEvent::Roof(pet_of(w)));
                    return true;
                }
            }
        }
        // FINAL §4.2: out of reach (maximized, no room above, another screen): the glass, as 甲.
        self.onto_glass(w);
        false
    }

    fn typing_target(&self, w: usize) -> f64 {
        let c = &self.cats[w];
        let (Some(g), Some(caret)) = (self.ground(c.gid), self.caret) else { return c.x };
        let (x0, x1) = self.span(&g);
        let mut x = clamp(caret.x + PERSONA[w].typing_side, x0, x1);
        if self.in_keep_out(w, x, g.y) {
            let half = self.s.size[w].w / 2.0;
            for k in &self.keep_out {
                if !self.body_box(w, x, g.y).overlaps(k) {
                    continue;
                }
                let left = k.x - half - 1.0;
                let right = k.x + k.w + half + 1.0;
                x = if (c.x - left).abs() < (c.x - right).abs() { left } else { right };
                x = clamp(x, x0, x1);
            }
        }
        x
    }

    fn step_typing(&mut self, w: usize) {
        let now = self.now;
        let fast = self.key_n > FAST_KEYS;
        let to = self.typing_target(w);
        let caret_x = self.caret.map_or(self.cats[w].x, |k| k.x);
        let p = &PERSONA[w];
        let hop = !self.walks(w) && (to - self.cats[w].x).abs() > self.s.size[w].w / 2.0;
        let c = &mut self.cats[w];
        let dx = to - c.x;
        let stride = if fast { p.trot } else { p.stride };
        c.lean = fast;
        c.face = if fast {
            Face::Wide
        } else if w == MIMI {
            Face::Focus
        } else {
            Face::Neutral
        };
        if c.seat == Seat::Behind {
            c.seat = Seat::Top;
        }
        if dx.abs() <= 1.0 {
            c.pose = Pose::Sit;
            c.facing = sign_or(caret_x - c.x, c.facing);
            return;
        }
        if hop {
            // FINAL §4.4: no walk frames, so a hop to the new column.
            if let Some(g) = self.ground(self.cats[w].gid) {
                self.jump(w, &g, to, AfterJump::Resume);
            }
            return;
        }
        let nx = c.x + sign(dx) * stride.min(dx.abs());
        if self.in_keep_out(w, nx, self.cats[w].y) {
            self.cats[w].pose = Pose::Sit;
            return;
        }
        let c = &mut self.cats[w];
        c.x = nx;
        c.facing = sign(dx);
        c.phase ^= 1;
        c.step_at = now;
        c.pose = if fast { Pose::Trot } else { Pose::Walk };
        c.seat = Seat::Top;
        c.last_event = now;
        self.reground(w);
        self.events.push(DeskEvent::Step);
    }

    fn typing_tick(&mut self, w: usize) {
        let q = self.now - self.last_key;
        if self.composing && q < TYPING_SIT_MS {
            return;
        }
        let g = self.ground(self.cats[w].gid);
        let yours = g.is_some_and(|g| self.yours(&g));
        let hide = yours && g.is_some_and(|g| g.behind) && self.can(w, ART_PEEK);
        if q >= TYPING_DONE_MS && !self.composing {
            self.walker = None;
            // FINAL §4.3: 12 s after the last key it leaves your window's edge
            // for the door or another window (not budgeted: part of typing).
            if yours {
                for act in [Act::Home, Act::Hop] {
                    if let Some(plan) = self.plan_for(act, w, g) {
                        let c = &mut self.cats[w];
                        c.act = act;
                        c.plan = plan;
                        c.pi = 0;
                        c.t0 = self.now;
                        return;
                    }
                }
            }
            let ms = self.range(PERSONA[w].sit);
            let c = &mut self.cats[w];
            c.act = Act::Sit;
            c.plan = Plan::of(&[sit(ms)]);
            c.pi = 0;
            c.t0 = self.now;
            return;
        }
        let back = self.can(w, ART_BACK);
        let c = &mut self.cats[w];
        if q >= TYPING_LOOK_MS {
            if hide {
                c.seat = Seat::Behind;
                c.pose = Pose::Lounge;
                c.behind_pose = Some(Pose::Lounge);
            } else {
                c.pose = if back { Pose::Back } else { Pose::Look };
            }
            c.face = Face::Neutral;
        } else if q >= TYPING_SIT_MS {
            if hide {
                // FINAL §4.3: never sit down in your way: wait behind the edge.
                c.seat = Seat::Behind;
                c.pose = Pose::Rest;
                c.behind_pose = Some(Pose::Rest);
            } else {
                c.pose = Pose::Sit;
            }
            c.lean = false;
        }
    }

    // ---- director (PETS §3.3) ----------------------------------------------------------------------------

    fn rand(&mut self) -> f64 {
        self.rng.next()
    }

    fn range(&mut self, r: [f64; 2]) -> f64 {
        r[0] + (r[1] - r[0]) * self.rand()
    }

    /// Unknown day or minute: no spontaneous moment (as in `moments.rs`).
    fn doubtful(&self) -> bool {
        self.day == 0 || DayPart::from_minute(self.minute).is_none()
    }

    fn allowed(&self, class: Class, i: usize) -> bool {
        if self.s.mode == Mode::Off {
            return false;
        }
        let u = self.user_state();
        if self.s.mode == Mode::Quiet && class != Class::A1 {
            return false;
        }
        if u == UserState::Typing {
            return class == Class::A1;
        }
        if u == UserState::Away {
            return false;
        }
        if class == Class::A3 && (u == UserState::Pointing || self.doubtful()) {
            return false;
        }
        if u == UserState::Pointing && class == Class::A2 {
            if let Some((x, y, _)) = self.cursor {
                let c = &self.cats[i];
                if (x - c.x).abs() < 240.0 && (y - c.y).abs() < 200.0 {
                    return false;
                }
            }
        }
        true
    }

    /// Back after ≥ 10 min away: roaming refills twice as fast for an hour.
    /// After 30 min of steady presence: half as fast.
    fn rhythm(&self) -> f64 {
        let here = self.now - self.present_since.unwrap_or(0.0);
        if self.back_at.is_some_and(|b| self.now - b < HOUR_MS) {
            return 0.5;
        }
        if here > SETTLED_MS {
            2.0
        } else {
            1.0
        }
    }

    fn refill(now: f64, b: &mut Bucket, every: f64, cap: f64) {
        let n = ((now - b.at) / every).floor();
        if n > 0.0 {
            b.tokens = cap.min(b.tokens + n);
            b.at += n * every;
        }
    }

    fn budget_ok(&mut self, class: Class, i: usize) -> bool {
        match class {
            Class::A1 => true,
            Class::A2 => {
                let every = PERSONA[i].a2_refill * self.rhythm();
                Self::refill(self.now, &mut self.a2[i], every, A2_CAP);
                self.a2[i].tokens > 0.0 && self.a2[i].day < A2_DAILY
            }
            Class::A3 => {
                Self::refill(self.now, &mut self.a3, BUCKET_REFILL_MS as f64, f64::from(BUCKET_CAPACITY));
                self.a3.tokens > 0.0
                    && self.a3.day < u16::from(DAILY_SPONTANEOUS)
                    && self.session < SESSION_SPONTANEOUS
            }
        }
    }

    fn spend(&mut self, class: Class, i: usize) {
        match class {
            Class::A1 => {}
            Class::A2 => {
                self.a2[i].tokens -= 1.0;
                self.a2[i].day = self.a2[i].day.saturating_add(1);
            }
            Class::A3 => {
                self.a3.tokens -= 1.0;
                self.a3.day = self.a3.day.saturating_add(1);
                self.session = self.session.saturating_add(1);
                self.events.push(DeskEvent::Moment);
            }
        }
    }

    fn reachable(&self, i: usize, g: &Ground) -> bool {
        let c = &self.cats[i];
        let gx = clamp(c.x, g.x0, g.x1);
        (gx - c.x).abs() <= PERSONA[i].reach_dx && c.y - g.y <= PERSONA[i].reach_up
    }

    fn hop_target(&self, i: usize, h: &Ground) -> bool {
        Some(h.id) != self.cats[i].gid
            && h.kind == GroundKind::Edge
            && !h.peek_only
            && !self.yours(h)
            && self.reachable(i, h)
    }

    fn choose(&mut self, i: usize) -> Plan {
        let part = DayPart::from_minute(self.minute).unwrap_or(DayPart::LateNight);
        let (roam, nap) = day_mult(part, i);
        let g = self.ground(self.cats[i].gid);
        let mut cands = [(0usize, 0.0f64); ROWS.len()];
        let mut n = 0;
        for (k, row) in ROWS.iter().enumerate() {
            let mut w = row.weight[i];
            if w == 0.0 || !self.can(i, row.need) || (self.s.reduce_motion && row.class == Class::A3) {
                continue;
            }
            if !self.allowed(row.class, i) || !self.budget_ok(row.class, i) {
                continue;
            }
            if row.class == Class::A2 {
                w *= roam;
            }
            if row.act == Act::Nap {
                w *= nap;
            }
            if self.now - self.cats[i].recent[k] < NOVELTY_MS {
                w *= 0.3;
            }
            w *= self.fit(row.act, i, g.as_ref());
            if w > 0.0 {
                cands[n] = (k, w);
                n += 1;
            }
        }
        let sum: f64 = cands[..n].iter().fold(0.0, |s, c| s + c.1);
        let mut r = self.rand() * sum;
        let mut pick = if n > 0 { cands[0].0 } else { SIT_ROW };
        for &(k, w) in &cands[..n] {
            r -= w;
            if r <= 0.0 {
                pick = k;
                break;
            }
        }
        let row = &ROWS[pick];
        let Some(plan) = self.plan_for(row.act, i, g) else {
            let ms = self.range(PERSONA[i].sit);
            return Plan::of(&[sit(ms)]);
        };
        self.spend(row.class, i);
        let c = &mut self.cats[i];
        c.recent[pick] = self.now;
        c.act = row.act;
        if row.act == Act::Daze {
            self.daze = self.daze.saturating_add(1);
        }
        plan
    }

    /// Context fit: 0 rules a behaviour out here, above 1 favours it.
    fn fit(&self, act: Act, i: usize, g: Option<&Ground>) -> f64 {
        let Some(g) = g else { return 0.0 };
        let (c, o) = (&self.cats[i], &self.cats[1 - i]);
        // FINAL §4.3: on your window's edge only a plain sit (behind the edge) or a move away.
        if self.yours(g) && matches!(act, Act::Loaf | Act::Groom | Act::Nap | Act::View | Act::Daze) {
            return 0.0;
        }
        let near = o.out && o.body == Body::Ground && o.gid == c.gid && (o.x - c.x).abs() < self.s.size[i].w * 2.0;
        let yes = |b: bool, w: f64| if b { w } else { 0.0 };
        match act {
            Act::Daze => yes(self.daze < DAZE_DAILY, 1.0),
            Act::Peek => yes(g.behind, 1.2),
            Act::Peekaboo => yes(g.behind && g.kind == GroundKind::Edge, 1.0),
            Act::Hop => yes(self.world.grounds.iter().any(|h| self.hop_target(i, h)), 1.0),
            Act::Visit => {
                let theirs = self.ground(o.gid).is_some_and(|og| self.yours(&og));
                yes(o.out && o.body == Body::Ground && !near && !o.asleep && !theirs, 1.3)
            }
            Act::Boop => yes(
                o.out
                    && o.body == Body::Ground
                    && o.gid == c.gid
                    && !o.asleep
                    && o.act != Act::Typing
                    && (o.x - c.x).abs() < 420.0,
                1.5,
            ),
            Act::Home => yes(self.home_ground().is_some_and(|h| Some(h.id) != c.gid), 1.0),
            Act::Side => yes(self.side_for(i).is_some(), 1.2),
            Act::View => {
                if g.kind == GroundKind::Edge {
                    1.2
                } else {
                    0.4
                }
            }
            Act::Stroll => {
                if g.x1 - g.x0 > 200.0 {
                    1.0
                } else {
                    0.2
                }
            }
            _ => 1.0,
        }
    }

    /// Mimimo holds a window's left side from the left; Momo its right side (as the art is drawn).
    fn side_for(&self, i: usize) -> Option<Side> {
        let want = if i == MIMI { -1 } else { 1 };
        let gid = self.cats[i].gid?;
        self.world.sides.iter().find(|s| s.dir == want && s.ground == gid).copied()
    }

    /// A spot on `g` away from the keep-out zone and the other cat.
    fn free_x(&mut self, i: usize, g: &Ground, lo: f64, hi: f64) -> Option<f64> {
        let o = 1 - i;
        let (x0, x1) = self.span(g);
        for _ in 0..6 {
            let x = clamp(lo + (hi - lo) * self.rand(), x0, x1);
            if self.in_keep_out(i, x, g.y) {
                continue;
            }
            let oc = &self.cats[o];
            if oc.out && oc.gid == Some(g.id) && (oc.x - x).abs() < self.s.size[i].w * 1.1 {
                continue;
            }
            return Some(x);
        }
        None
    }

    fn plan_for(&mut self, act: Act, i: usize, g: Option<Ground>) -> Option<Plan> {
        let p = &PERSONA[i];
        let (cx, cy) = (self.cats[i].x, self.cats[i].y);
        let o = 1 - i;
        Some(match act {
            Act::Sit => Plan::of(&[sit(self.range(p.sit))]),
            Act::Loaf => Plan::of(&[Step::Sit { ms: self.range(p.sit) * 1.5, pose: Some(Pose::Loaf), face: None }]),
            Act::Groom => {
                let first = Step::Sit { ms: 4000.0, pose: Some(Pose::Groom), face: None };
                Plan::of(&[first, sit(self.range(p.sit))])
            }
            Act::Nap => Plan::of(&[Step::Sleep { ms: self.range(p.nap) }, Step::Wake]),
            Act::View => Plan::of(&[Step::Sit { ms: self.range(p.sit), pose: Some(Pose::Back), face: None }]),
            Act::Daze => Plan::of(&[Step::Sit { ms: 9000.0, pose: Some(Pose::Look), face: Some(Face::Left) }]),
            Act::Stroll => {
                let g = g?;
                let x = self.free_x(i, &g, cx - 360.0, cx + 360.0)?;
                if (x - cx).abs() < 80.0 {
                    return None;
                }
                Plan::of(&[Step::Walk { to: x, near: None, hurry: false }, sit(self.range(p.sit))])
            }
            Act::Hop => {
                let g = g?;
                let n = self.world.grounds.iter().filter(|h| self.hop_target(i, h)).count();
                if n == 0 {
                    return None;
                }
                let k = (self.rand() * n as f64).floor() as usize;
                let h = self.world.grounds.iter().filter(|h| self.hop_target(i, h)).nth(k).copied()?;
                let x = match self.free_x(i, &h, cx - 200.0, cx + 200.0) {
                    Some(x) => x,
                    None => self.free_x(i, &h, h.x0, h.x1)?,
                };
                let behind = i == MIMI && h.behind && self.can(i, ART_PEEK) && self.rand() < 0.5;
                let after = if behind {
                    let pose = if self.rand() < 0.5 { Pose::Peek } else { Pose::Rest };
                    Step::Seat { seat: Seat::Behind, pose: Some(pose), ms: self.range(p.sit) }
                } else {
                    sit(self.range(p.sit))
                };
                Plan::of(&[
                    Step::Walk { to: clamp(x, g.x0, g.x1), near: Some(120.0), hurry: false },
                    Step::Jump { gid: h.id, x },
                    after,
                ])
            }
            Act::Peek => {
                let pose = if i == MIMI {
                    if self.rand() < 0.6 {
                        Pose::Peek
                    } else {
                        Pose::Rest
                    }
                } else if self.rand() < 0.5 {
                    Pose::Lounge
                } else {
                    Pose::Rest
                };
                let ms = self.range(p.sit);
                Plan::of(&[
                    Step::Seat { seat: Seat::Behind, pose: Some(pose), ms },
                    Step::Seat { seat: Seat::Top, pose: None, ms: 0.0 },
                ])
            }
            Act::Visit => {
                let g = g?;
                let og = self.ground(self.cats[o].gid)?;
                let ox = self.cats[o].x;
                let side = if cx < ox { -1.0 } else { 1.0 };
                let x = clamp(ox + side * self.s.size[i].w * 1.15, og.x0, og.x1);
                if Some(og.id) == self.cats[i].gid {
                    Plan::of(&[Step::Walk { to: x, near: None, hurry: false }, Step::Face { to: o }, sit(self.range(p.sit))])
                } else {
                    if !self.reachable(i, &og) {
                        return None;
                    }
                    Plan::of(&[
                        Step::Walk { to: clamp(x, g.x0, g.x1), near: Some(140.0), hurry: false },
                        Step::Jump { gid: og.id, x },
                        Step::Face { to: o },
                        sit(self.range(p.sit)),
                    ])
                }
            }
            Act::Home => {
                let h = self.home_ground()?;
                let x = self.free_x(i, &h, h.x0, h.x1)?;
                if Some(h.id) == self.cats[i].gid {
                    Plan::of(&[Step::Walk { to: x, near: None, hurry: false }, sit(self.range(p.sit) * 2.0)])
                } else if self.reachable(i, &h) || h.y > cy {
                    let g = g?;
                    Plan::of(&[
                        Step::Walk { to: clamp(x, g.x0, g.x1), near: Some(160.0), hurry: false },
                        Step::Jump { gid: h.id, x },
                        sit(self.range(p.sit) * 2.0),
                    ])
                } else {
                    return None;
                }
            }
            Act::Side => {
                let s = self.side_for(i)?;
                let ms = self.range(p.sit);
                Plan::of(&[
                    Step::Walk { to: s.stand_x, near: None, hurry: false },
                    Step::Seat { seat: Seat::Side, pose: Some(Pose::Side), ms },
                    Step::Seat { seat: Seat::Top, pose: None, ms: 0.0 },
                ])
            }
            Act::Boop => {
                let ox = self.cats[o].x;
                let meet = (cx + ox) / 2.0;
                let gap = (self.s.size[i].w + self.s.size[o].w) / 2.0 * 1.08;
                let (mine, theirs) = if cx < ox { (meet - gap / 2.0, meet + gap / 2.0) } else { (meet + gap / 2.0, meet - gap / 2.0) };
                let happy = Step::React { pose: Pose::Happy, face: Some(Face::Love), ms: 1200.0 };
                let other = Plan::of(&[
                    Step::Walk { to: theirs, near: None, hurry: false },
                    Step::Face { to: i },
                    Step::Wait { ms: 500.0 },
                    happy,
                    sit(self.range(p.sit)),
                ]);
                let now = self.now;
                let oc = &mut self.cats[o];
                oc.plan = other;
                oc.pi = 0;
                oc.t0 = now;
                oc.act = Act::Boop;
                Plan::of(&[
                    Step::Walk { to: mine, near: None, hurry: false },
                    Step::Face { to: o },
                    Step::Wait { ms: 500.0 },
                    happy,
                    sit(self.range(p.sit)),
                ])
            }
            Act::Peekaboo => {
                let sink = 3000.0 + 6000.0 * self.rand();
                Plan::of(&[
                    Step::Seat { seat: Seat::Behind, pose: Some(Pose::Peek), ms: 1200.0 },
                    Step::Sink { ms: sink },
                    Step::Surface,
                    Step::Seat { seat: Seat::Top, pose: None, ms: 0.0 },
                    sit(self.range(p.sit)),
                ])
            }
            _ => return None,
        })
    }

    // ---- motion primitives ------------------------------------------------------------------------------------

    fn jump(&mut self, i: usize, g: &Ground, x: f64, after: AfterJump) {
        if self.s.reduce_motion {
            self.place_on(i, g, x);
            self.cats[i].fade_at = self.now;
            return;
        }
        let c = &mut self.cats[i];
        c.prep_until = self.now + PREP_MS;
        c.jump_to = Some((g.id, x));
        c.after_jump = after;
    }

    fn launch(&mut self, i: usize) {
        let Some((gid, x)) = self.cats[i].jump_to.take() else { return };
        let Some(g) = self.ground(Some(gid)) else {
            self.cats[i].after_jump = AfterJump::Land;
            return;
        };
        let c = &mut self.cats[i];
        let (dx, dy) = (x - c.x, g.y - c.y);
        let tm = clamp(0.32 + hypot(dx, dy) / 1500.0, 0.32, 0.75);
        c.vx = dx / tm;
        c.vy = (dy - 0.5 * GRAVITY * tm * tm) / tm;
        c.facing = sign_or(dx, c.facing);
        c.body = Body::Air;
        c.gid = None;
        c.seat = Seat::Top;
        c.air = Some(Air { own: true, target: Some(gid), by_user: false });
    }

    fn land(&mut self, i: usize, g: Option<Ground>, impact: f64) {
        let Some(g) = g else {
            // Not in the prototype (it hung in the air): no ground anywhere, so home.
            let c = &mut self.cats[i];
            c.body = Body::Home;
            c.air = None;
            c.gid = None;
            return;
        };
        let now = self.now;
        self.place_on(i, &g, clamp(self.cats[i].x, g.x0, g.x1));
        let c = &mut self.cats[i];
        c.land_at = now;
        c.land_hard = impact > HARD_LAND;
        c.air = None;
        c.last_event = now;
        if c.drop_by_user {
            c.drop_by_user = false;
            self.events.push(DeskEvent::DropAccepted { cat: pet_of(i), edge: g.kind == GroundKind::Edge });
        }
        let c = &mut self.cats[i];
        match c.after_jump {
            AfterJump::Next => {
                c.after_jump = AfterJump::Land;
                self.next(i);
            }
            AfterJump::Resume => c.after_jump = AfterJump::Land,
            AfterJump::Land => {
                if c.act == Act::Enter && !self.greeted {
                    self.greeted = true;
                    c.plan = Plan::EMPTY;
                    c.pi = 0;
                    self.greet();
                } else if c.exit_pending {
                    c.exit_pending = false;
                    c.act = Act::Exit;
                    c.plan = Plan::of(&[Step::Exit]);
                    c.pi = 0;
                    c.t0 = now;
                } else {
                    let hard = c.land_hard;
                    let plan = if hard && self.rand() < PERSONA[i].slip {
                        let dizzy = Step::Sit { ms: 1200.0, pose: Some(Pose::Look), face: Some(Face::Dizzy) };
                        Plan::of(&[dizzy, sit(self.range(PERSONA[i].sit))])
                    } else {
                        Plan::of(&[sit(self.range(PERSONA[i].sit))])
                    };
                    let c = &mut self.cats[i];
                    c.act = Act::Land;
                    c.plan = plan;
                    c.pi = 0;
                    c.t0 = now;
                }
            }
        }
        let (x, y) = (self.cats[i].x, self.cats[i].y);
        if self.in_keep_out(i, x, y) {
            self.yield_from(i);
        }
    }

    /// The first appearance of the local day: Momo waves, Mimimo reaches a beat later.
    fn greet(&mut self) {
        let now = self.now;
        for (i, pose) in [(MOMO, Pose::Wave), (MIMI, Pose::Press)] {
            if self.cats[i].out {
                self.cats[i].react =
                    Some(React { pose, until: now + HELLO_MS, kind: ReactKind::Hello, hop: false, purr: false, from: now, face: None });
            }
        }
        self.events.push(DeskEvent::Hello);
    }

    /// Inside the keep-out zone: leave within [`crate::moments::YIELD_MS`] (it
    /// starts at once), along the same ground, else down.
    fn yield_from(&mut self, i: usize) {
        let Some(g) = self.ground(self.cats[i].gid) else { return };
        let s = self.s.size[i].w;
        let cx = self.cats[i].x;
        let mut found = None;
        let mut d = s;
        'search: while d < 700.0 {
            for x in [cx - d, cx + d] {
                if x >= g.x0 && x <= g.x1 && !self.in_keep_out(i, x, g.y) {
                    found = Some(x);
                    break 'search;
                }
            }
            d += s / 2.0;
        }
        let now = self.now;
        let c = &mut self.cats[i];
        c.act = Act::Yield;
        c.react = None;
        c.asleep = false;
        c.sink = 0.0;
        c.sink_to = 0.0;
        match found {
            Some(x) if !self.s.reduce_motion => {
                let ms = self.range(PERSONA[i].sit);
                self.cats[i].plan = Plan::of(&[Step::Walk { to: x, near: None, hurry: true }, sit(ms)]);
            }
            Some(x) => {
                let ms = self.range(PERSONA[i].sit);
                let c = &mut self.cats[i];
                c.x = x;
                c.fade_at = now;
                c.plan = Plan::of(&[sit(ms)]);
            }
            None => {
                let below = self.ground_below(cx, g.y + 1.0, Some(g.id));
                if below.is_some() && !self.s.reduce_motion {
                    self.lose(i, 0.0, 0.0);
                } else {
                    self.relocate(i);
                }
                return;
            }
        }
        let c = &mut self.cats[i];
        c.pi = 0;
        c.t0 = now;
        c.next_step = now;
        if self.walker == Some(i) {
            self.walker = None;
        }
    }

    fn wake_up(&mut self, i: usize) {
        let ms = self.range(PERSONA[i].sit);
        let now = self.now;
        let c = &mut self.cats[i];
        c.asleep = false;
        c.react = Some(React { pose: Pose::Stretch, until: now + STRETCH_MS, kind: ReactKind::Stretch, hop: false, purr: false, from: now, face: None });
        c.plan = Plan::of(&[sit(ms)]);
        c.pi = 0;
        c.t0 = now;
        c.last_event = now;
    }

    fn next(&mut self, i: usize) {
        let c = &mut self.cats[i];
        c.pi += 1;
        c.t0 = self.now;
        c.next_step = self.now;
    }

    // ---- the step --------------------------------------------------------------------------------------------

    fn new_day(&mut self, day: u32) {
        self.day = day;
        self.a2[0].day = 0;
        self.a2[1].day = 0;
        self.a3.day = 0;
        self.daze = 0;
        self.duet = 0;
        self.greeted = false;
    }

    /// Advance to `clock` and run everything due: physics, reactions, typing,
    /// plans. Every plan step that can run now runs now (no "come back in 1 ms").
    pub fn update(&mut self, clock: Clock) {
        let t = clock.mono_ms as f64;
        let dt = clamp(t - self.now, 0.0, 100.0);
        if t > self.now {
            self.now = t;
        }
        if clock.day > self.day {
            self.new_day(clock.day);
        }
        self.minute = clock.minute;
        if self.hidden {
            return;
        }
        self.step_all(dt);
        for _ in 0..DRAIN_ROUNDS {
            let before = self.cats.clone();
            self.step_all(0.0);
            if self.cats == before {
                break;
            }
        }
    }

    fn step_all(&mut self, dt: f64) {
        let idle = self.user_idle();
        for i in 0..2 {
            self.step_cat(i, dt, idle);
        }
    }

    fn step_cat(&mut self, i: usize, dt: f64, idle: f64) {
        let now = self.now;
        match self.cats[i].body {
            Body::Home => return,
            Body::Glass => {
                if !self.composing && now - self.last_key >= GLASS_RETURN_MS {
                    self.off_glass(i);
                }
                return;
            }
            Body::Held => {
                if let Some(h) = self.cats[i].held.as_mut() {
                    h.ang += h.ang_v * dt / 16.0;
                    h.ang_v *= 0.9f64.powf(dt / 16.0);
                    h.ang = clamp(h.ang, -SWING_MAX, SWING_MAX);
                }
                return;
            }
            Body::Air => {
                self.integrate(i, dt / 1000.0);
                return;
            }
            Body::Ground => {}
        }
        let c = &self.cats[i];
        if c.pressed && !c.purred && !c.react.is_some_and(|r| r.purr) && now - c.press_at >= PURR_AFTER_MS {
            // Held still 0.5 s: purr (once per press).
            self.pet_inner(i, true);
        }
        let c = &mut self.cats[i];
        if c.react.is_some_and(|r| now >= r.until) {
            c.react = None;
            c.last_event = now;
        }
        if c.prep_until > 0.0 && now >= c.prep_until {
            c.prep_until = 0.0;
            self.launch(i);
            return;
        }
        if c.prep_until > 0.0 {
            return;
        }
        if c.sink != c.sink_to {
            let s = sign(c.sink_to - c.sink) * dt / SINK_MS;
            c.sink = clamp(c.sink + s, 0.0, 1.0);
            if (s > 0.0 && c.sink >= c.sink_to) || (s < 0.0 && c.sink <= c.sink_to) {
                c.sink = c.sink_to;
            }
        }
        let c = &self.cats[i];
        if !c.asleep
            && c.act != Act::Typing
            && idle > SLEEPY_MS + PERSONA[i].sleepy_lead
            && self.user_state() != UserState::Typing
            && self.s.mode != Mode::Off
        {
            // You left: both doze (Mimimo first) and nothing is scheduled after that.
            let c = &mut self.cats[i];
            c.asleep = true;
            c.act = Act::Sleep;
            c.pose = Pose::Sleep;
            c.plan = Plan::of(&[Step::Sleep { ms: INF }]);
            c.pi = 0;
            c.t0 = now;
            c.seat = Seat::Top;
            c.sink = 0.0;
            c.sink_to = 0.0;
            c.last_event = now;
            return;
        }
        if c.react.is_some() {
            return;
        }
        if c.act == Act::Typing {
            self.typing_tick(i);
            return;
        }
        self.run(i);
    }

    fn run(&mut self, i: usize) {
        let now = self.now;
        {
            let c = &self.cats[i];
            if c.plan.len == 0 || c.pi >= c.plan.len {
                // FINAL §4.6: no own-life choices while you are away (zero timers).
                if self.user_state() == UserState::Away {
                    return;
                }
                let plan = self.choose(i);
                let c = &mut self.cats[i];
                c.plan = plan;
                c.pi = 0;
                c.t0 = now;
            }
        }
        let Some(st) = self.cats[i].plan.get(self.cats[i].pi) else { return };
        let g = self.ground(self.cats[i].gid);
        let peek = self.can(i, ART_PEEK);
        match st {
            Step::Sit { ms, pose, face } => {
                let yours = g.is_some_and(|g| self.yours(&g) && g.behind);
                let c = &mut self.cats[i];
                c.pose = pose.unwrap_or(if c.seat == Seat::Behind { c.behind_pose.unwrap_or(Pose::Peek) } else { Pose::Sit });
                c.face = if now < c.look_until { Face::Up } else { face.unwrap_or(Face::Neutral) };
                if c.seat == Seat::Side {
                    c.seat = Seat::Top;
                }
                // On a shelf right under the window you use, a resting cat only peeks over the edge.
                if g.is_some_and(|g| g.peek_only) && peek {
                    c.seat = Seat::Behind;
                    c.pose = Pose::Peek;
                } else if yours && peek {
                    // FINAL §4.3: on your window's edge it rests behind the edge.
                    c.seat = Seat::Behind;
                    c.pose = Pose::Rest;
                }
                if now - c.t0 >= ms {
                    self.next(i);
                }
            }
            Step::Sleep { ms } => {
                let c = &mut self.cats[i];
                c.pose = Pose::Sleep;
                c.asleep = true;
                c.seat = Seat::Top;
                if now - c.t0 >= ms {
                    self.next(i);
                }
            }
            Step::Wake => self.wake_up(i),
            Step::Wait { ms } => {
                if now - self.cats[i].t0 >= ms {
                    self.next(i);
                }
            }
            Step::Face { to } => {
                let ox = self.cats[to.min(1)].x;
                let c = &mut self.cats[i];
                c.facing = sign_or(ox - c.x, c.facing);
                self.next(i);
            }
            Step::React { pose, face, ms } => {
                let kind = if self.cats[i].act == Act::Boop { ReactKind::Boop } else { ReactKind::Tap };
                self.cats[i].react = Some(React { pose, until: now + ms, kind, hop: false, purr: false, from: now, face });
                self.next(i);
            }
            Step::Seat { seat, pose, ms } => {
                let side = self.side_for(i).is_some();
                let c = &mut self.cats[i];
                c.seat = seat;
                c.pose = pose.unwrap_or(Pose::Sit);
                if seat == Seat::Behind {
                    c.behind_pose = Some(c.pose);
                }
                if seat == Seat::Side && side {
                    c.facing = if i == MIMI { 1.0 } else { -1.0 };
                }
                if ms == 0.0 || now - c.t0 >= ms {
                    self.next(i);
                }
            }
            Step::Sink { ms } => {
                self.cats[i].sink_to = 1.0;
                if now - self.cats[i].t0 >= ms {
                    self.next(i);
                }
            }
            Step::Surface => {
                self.cats[i].sink_to = 0.0;
                if self.cats[i].sink <= 0.0 {
                    self.next(i);
                }
            }
            Step::Exit => self.exit_step(i, g),
            Step::Walk { to, near, hurry } => {
                if self.s.reduce_motion {
                    let c = &mut self.cats[i];
                    c.x = to;
                    c.fade_at = now;
                    self.next(i);
                    return;
                }
                let x = self.cats[i].x;
                if near.is_some_and(|n| (to - x).abs() <= n) {
                    self.next(i);
                    return;
                }
                if !self.walks(i) {
                    // FINAL §4.4: no walk frames. Skip the approach when the jump that
                    // follows is in reach, otherwise hop along the ground.
                    if near.is_some() {
                        if let Some(Step::Jump { x: jx, .. }) = self.cats[i].plan.get(self.cats[i].pi + 1) {
                            if (jx - x).abs() <= PERSONA[i].reach_dx {
                                self.next(i);
                                return;
                            }
                        }
                    }
                    if (to - x).abs() > self.s.size[i].w / 2.0 {
                        match g {
                            Some(g) => {
                                let (x0, x1) = self.span(&g);
                                self.jump(i, &g, clamp(to, x0, x1), AfterJump::Next);
                                if self.s.reduce_motion {
                                    self.next(i);
                                }
                            }
                            None => self.next(i),
                        }
                        return;
                    }
                }
                self.walk_step(i, to, hurry, true);
            }
            Step::Jump { gid, x } => {
                let Some(g) = self.ground(Some(gid)) else {
                    self.next(i);
                    return;
                };
                self.jump(i, &g, x, AfterJump::Next);
                if self.s.reduce_motion {
                    self.cats[i].after_jump = AfterJump::Land;
                    self.next(i);
                }
            }
        }
    }

    fn exit_step(&mut self, i: usize, g: Option<Ground>) {
        let home_x = self.world.doors.home_x;
        let to = g.map_or(home_x, |g| {
            let (x0, x1) = self.span(&g);
            clamp(home_x, x0, x1)
        });
        let far = (self.cats[i].x - to).abs() > PERSONA[i].stride;
        if far && !self.s.reduce_motion && g.is_some_and(|g| g.kind != GroundKind::Edge) {
            if !self.walks(i) && (self.cats[i].x - to).abs() > self.s.size[i].w / 2.0 {
                if let Some(g) = g {
                    self.jump(i, &g, to, AfterJump::Resume);
                }
                return;
            }
            self.walk_step(i, to, false, false);
            return;
        }
        let c = &mut self.cats[i];
        c.body = Body::Home;
        c.out = false;
        c.gid = None;
        c.fade_at = self.now;
        self.events.push(DeskEvent::Home(pet_of(i)));
    }

    fn walk_step(&mut self, i: usize, to: f64, hurry: bool, is_walk: bool) {
        let now = self.now;
        let p = &PERSONA[i];
        let c = &self.cats[i];
        if now < c.next_step {
            return;
        }
        let dx = to - c.x;
        let stride = if hurry { p.trot } else { p.stride };
        if dx.abs() <= stride {
            let c = &mut self.cats[i];
            c.x = to;
            c.pose = Pose::Sit;
            if is_walk {
                self.next(i);
            }
            return;
        }
        let nx = c.x + sign(dx) * stride;
        if !hurry && self.in_keep_out(i, nx, c.y) {
            let c = &mut self.cats[i];
            c.plan = Plan::of(&[sit(3000.0)]);
            c.pi = 0;
            c.t0 = now;
            return;
        }
        let c = &mut self.cats[i];
        c.x = nx;
        c.facing = sign(dx);
        c.phase ^= 1;
        c.step_at = now;
        c.pose = if hurry { Pose::Trot } else { Pose::Walk };
        c.seat = Seat::Top;
        c.next_step = now + 1000.0 / if hurry { p.cadence * 1.4 } else { p.cadence };
        c.last_event = now;
        self.reground(i);
    }

    fn integrate(&mut self, i: usize, dt: f64) {
        let w = self.world.walls;
        let s = self.s.size[i];
        let n = (dt / 0.008).ceil().max(1.0);
        let h = dt / n;
        let Some(air) = self.cats[i].air else {
            // Airborne without a flight record cannot happen; fall as a drop.
            self.cats[i].air = Some(Air { own: false, target: None, by_user: false });
            return;
        };
        let target_y = self.ground(air.target).map_or(INF, |g| g.y);
        for _ in 0..(n as usize).min(64) {
            let c = &mut self.cats[i];
            let py = c.y;
            c.vy = TERMINAL.min(c.vy + GRAVITY * h);
            if !air.own {
                c.vx *= 1.0 - AIR_DRAG * h;
            }
            c.x += c.vx * h;
            c.y += c.vy * h;
            if c.x < w.x0 + s.w / 2.0 {
                c.x = w.x0 + s.w / 2.0;
                c.vx = -c.vx * WALL_BOUNCE;
            }
            if c.x > w.x1 - s.w / 2.0 {
                c.x = w.x1 - s.w / 2.0;
                c.vx = -c.vx * WALL_BOUNCE;
            }
            if c.y - s.h < w.top {
                c.y = w.top + s.h;
                if c.vy < 0.0 {
                    c.vy = 0.0;
                }
            }
            let (x, y, vy) = (c.x, c.y, c.vy);
            if vy > 0.0 {
                let mut hit: Option<Ground> = None;
                for g in &self.world.grounds {
                    if x < g.x0 || x > g.x1 || g.y < py - 0.01 || g.y > y {
                        continue;
                    }
                    if air.own && air.target.is_some() && Some(g.id) != air.target && y < target_y {
                        continue;
                    }
                    if hit.is_none_or(|b| g.y < b.y) {
                        hit = Some(*g);
                    }
                }
                if let Some(g) = hit {
                    let c = &mut self.cats[i];
                    c.y = g.y;
                    c.vy = 0.0;
                    if air.by_user {
                        c.drop_by_user = true;
                    }
                    self.land(i, Some(g), vy);
                    return;
                }
            }
            if y > w.bottom {
                let g = self.ground_below(x, w.bottom - 40.0, None).or_else(|| self.home_ground());
                self.land(i, g, 0.0);
                return;
            }
        }
        let c = &mut self.cats[i];
        c.pose = if c.vy < -80.0 { Pose::Jump } else { Pose::Air };
        c.last_event = self.now;
    }

    // ---- what the shell should do next -----------------------------------------------------------------------------

    /// The next wake and the timer tier. Never asks to be woken sooner than
    /// [`TICK_MS`] from now unless a cat walks (its next step) or something
    /// moves continuously (`frames`).
    pub fn schedule(&self) -> Schedule {
        if self.hidden {
            return Schedule { tier: Tier::Off, frames: false, wake_at: None };
        }
        let now = self.now;
        let away = self.user_idle() >= AWAY_MS;
        let mut frames = false;
        let mut walking = INF;
        let mut later = INF;
        let mut on_desk = false;
        let mut awake = false;
        for (i, c) in self.cats.iter().enumerate() {
            if c.body == Body::Glass {
                if !self.composing {
                    later = later.min(self.last_key + GLASS_RETURN_MS);
                }
                continue;
            }
            if !c.out || c.body == Body::Home {
                continue;
            }
            on_desk = true;
            if !c.asleep || c.body != Body::Ground {
                awake = true;
            }
            if matches!(c.body, Body::Held | Body::Air) || c.sink != c.sink_to || c.prep_until > now {
                frames = true;
                continue;
            }
            if now - c.fade_at < FADE_MS || now - c.land_at < LAND_MS + 40.0 {
                frames = true;
            }
            if let Some(r) = c.react {
                later = later.min(r.until);
            }
            if c.pressed && !c.purred && !c.react.is_some_and(|r| r.purr) {
                later = later.min(c.press_at + PURR_AFTER_MS);
            }
            let st = c.plan.get(c.pi);
            if c.act == Act::Typing {
                let q = now - self.last_key;
                let next = if q < TYPING_SIT_MS {
                    TYPING_SIT_MS
                } else if q < TYPING_LOOK_MS {
                    TYPING_LOOK_MS
                } else {
                    TYPING_DONE_MS
                };
                later = later.min(self.last_key + next);
            } else if c.react.is_some() || away {
                // A reaction holds the plan; while you are away nothing is chosen.
            } else {
                match st {
                    Some(Step::Walk { .. } | Step::Exit) => walking = walking.min(c.next_step.max(now + 1.0)),
                    Some(
                        Step::Sit { ms, .. } | Step::Sleep { ms } | Step::Wait { ms } | Step::Sink { ms } | Step::Seat { ms, .. },
                    ) if ms > 0.0 => {
                        if ms.is_finite() {
                            later = later.min(c.t0 + ms);
                        }
                    }
                    // A step a command left that runs at once (no 1 ms spin: the next tick).
                    Some(_) => later = later.min(now + TICK_MS),
                    None if !c.asleep => later = later.min(now + TICK_MS),
                    None => {}
                }
            }
            if now - c.step_at < 160.0 {
                later = later.min(c.step_at + TICK_MS);
            }
            if !c.asleep && now - c.last_event < AMBIENT_MS {
                later = later.min(now + TICK_MS);
            }
            if !c.asleep
                && c.body == Body::Ground
                && c.act != Act::Typing
                && self.s.mode != Mode::Off
            {
                let at = self.last_key.max(self.last_pointer).max(self.last_input) + SLEEPY_MS + PERSONA[i].sleepy_lead + 1.0;
                if at > now {
                    later = later.min(at);
                }
            }
        }
        let tier = if !on_desk || away {
            Tier::Off
        } else if awake {
            Tier::Awake
        } else {
            Tier::Drowsy
        };
        if tier != Tier::Off {
            // The moment you count as away, sampling stops.
            later = later.min(self.last_key.max(self.last_pointer).max(self.last_input) + AWAY_MS);
        }
        let wake = walking.min(later.max(now + TICK_MS));
        let wake_at = wake.is_finite().then(|| wake.ceil().max(0.0) as u64);
        Schedule { tier, frames, wake_at }
    }

    // ---- output ------------------------------------------------------------------------------------------------------

    /// One cat as it should be drawn now.
    pub fn cat(&self, cat: Pet) -> CatView {
        let i = pet_index(cat);
        let c = &self.cats[i];
        let now = self.now;
        let pose = self.drawn(i);
        let mut shape = Shape { scale_x: 1.0, scale_y: 1.0, tilt: 0.0 };
        match pose {
            Pose::Prep => shape = Shape { scale_x: 1.0 + SQUASH_MAX / 2.0, scale_y: 1.0 - SQUASH_MAX, tilt: 0.0 },
            Pose::Land => {
                // FINAL §4.4: ≤ 6 %, and a hard landing is not squashed more.
                let q = 1.0 - clamp((now - c.land_at) / LAND_MS, 0.0, 1.0);
                shape = Shape { scale_x: 1.0 + SQUASH_MAX / 2.0 * q, scale_y: 1.0 - SQUASH_MAX * q, tilt: 0.0 };
            }
            Pose::Air | Pose::Jump => {
                let tilt = clamp(c.vx / MAX_THROW * 22.0, -TILT_MAX_DEG, TILT_MAX_DEG);
                shape = Shape { scale_x: 1.0, scale_y: if c.vy < 0.0 { STRETCH } else { 1.0 }, tilt };
            }
            Pose::Held => {
                let ang = c.held.map_or(0.0, |h| h.ang);
                shape = Shape { scale_x: 1.0, scale_y: STRETCH, tilt: ang.to_degrees() };
            }
            Pose::Stretch => shape = Shape { scale_x: 0.98, scale_y: 1.04, tilt: 0.0 },
            _ => {}
        }
        CatView {
            body: c.body,
            x: c.x,
            y: c.y,
            facing: if c.facing < 0.0 { -1 } else { 1 },
            pose,
            face: c.react.and_then(|r| r.face).unwrap_or(c.face),
            seat: c.seat,
            act: c.act,
            react: c.react.map(|r| r.kind),
            asleep: c.asleep,
            sink: c.sink,
            phase: c.phase,
            fresh_step: now - c.step_at < TICK_MS,
            fading: now - c.fade_at < FADE_MS,
            ground: c.gid.unwrap_or(0),
            shape,
        }
    }

    /// The prototype view's `logical()` with its seat overrides.
    fn drawn(&self, i: usize) -> Pose {
        let c = &self.cats[i];
        if matches!(c.body, Body::Home | Body::Glass) {
            return Pose::None;
        }
        if c.seat == Seat::Behind {
            return if matches!(c.pose, Pose::Peek | Pose::Rest | Pose::Lounge) {
                c.pose
            } else {
                c.behind_pose.unwrap_or(Pose::Peek)
            };
        }
        if c.seat == Seat::Side {
            return Pose::Side;
        }
        if let Some(r) = c.react {
            return r.pose;
        }
        match c.body {
            Body::Held => Pose::Held,
            Body::Air => {
                if c.pose == Pose::Jump {
                    Pose::Jump
                } else {
                    Pose::Air
                }
            }
            _ if c.prep_until > 0.0 => Pose::Prep,
            _ if self.now - c.land_at < LAND_MS => Pose::Land,
            _ => c.pose,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pulse::{Candidates, Origin};

    const DAY: u32 = 20_416;

    fn at(t: u64) -> Clock {
        Clock { mono_ms: t, day: DAY, minute: 900 }
    }

    fn ground(id: u32, kind: GroundKind, owner: u32, x0: f64, x1: f64, y: f64, ox: f64) -> Ground {
        Ground { id, kind, x0, x1, y, ox, behind: kind != GroundKind::Floor && kind != GroundKind::Home, peek_only: false, owner }
    }

    /// The prototype's Mac desktop: browser (1), app with its sill (2, 3), memo (4), Dock (5), floors (6, 7).
    fn mac() -> World {
        use GroundKind::*;
        World {
            grounds: vec![
                ground(1, Edge, 1, 784.0, 1328.0, 96.0, 700.0),
                ground(2, Edge, 2, 1088.0, 1328.0, 562.0, 1004.0),
                ground(3, Home, 2, 1034.0, 1310.0, 728.0, 1004.0),
                ground(4, Edge, 3, 214.0, 718.0, 258.0, 130.0),
                ground(5, Shelf, 0, 466.0, 974.0, 832.0, 0.0),
                ground(6, Floor, 0, 14.0, 444.0, 900.0, 0.0),
                ground(7, Floor, 0, 996.0, 1426.0, 900.0, 0.0),
            ],
            sides: vec![Side { dir: -1, ground: 5, stand_x: 520.0 }, Side { dir: 1, ground: 5, stand_x: 900.0 }],
            doors: Doors { out_x: 1180.0, out_y: 84.0, out_vy: 0.0, home_x: 1180.0 },
            walls: Walls { x0: 0.0, x1: 1440.0, top: 24.0, bottom: 940.0 },
        }
    }

    fn pixel() -> Settings {
        Settings { art: [ART_PIXEL; 2], ..Settings::default() }
    }

    fn desk(s: Settings, seed: u32) -> Desk {
        let mut d = Desk::new(s, seed);
        d.set_world(at(0), mac());
        d.pointer(at(0), 60.0, 400.0, false);
        d
    }

    fn put(d: &mut Desk, cat: Pet, ground: u32, x: f64) {
        assert!(d.place(at(d.now as u64), cat, ground, x));
        d.stay(at(d.now as u64), cat);
    }

    fn run(d: &mut Desk, to: u64) {
        let mut t = d.now as u64;
        while t < to {
            t = (t + 16).min(to);
            d.update(at(t));
        }
    }

    /// The memo's typing line: x is the composition origin, top 318, 22 pt tall.
    struct Ime {
        seq: u32,
        keys: u32,
        commits: u32,
        x: f64,
    }

    impl Ime {
        fn new() -> Self {
            Self { seq: 0, keys: 0, commits: 0, x: 300.0 }
        }
        fn pulse(&self, composing: bool) -> Pulse {
            Pulse {
                seq: self.seq,
                keys: self.keys,
                commits: self.commits,
                graphemes: self.commits * 2,
                display: 0,
                composing,
                origin: Origin::measure(self.x, 318.0, 22.0),
                candidates: Candidates::default(),
            }
        }
        fn key(&mut self, d: &mut Desk, t: u64) {
            self.seq += 1;
            self.keys += 1;
            d.pulse(at(t), &self.pulse(true), 3);
        }
        fn commit(&mut self, d: &mut Desk, t: u64) {
            self.seq += 1;
            self.keys += 1;
            self.commits += 1;
            self.x += 32.0;
            d.pulse(at(t), &self.pulse(false), 3);
        }
    }

    fn steps(events: &[DeskEvent]) -> usize {
        events.iter().filter(|e| **e == DeskEvent::Step).count()
    }

    /// FINAL §4.2 乙 and §4.3, end to end.
    #[test]
    fn split_seat_momo_on_the_glass_mimimo_on_your_window_then_both_leave() {
        let mut d = desk(pixel(), 1);
        put(&mut d, Pet::Mimimo, 1, 800.0);
        put(&mut d, Pet::Momo, 5, 700.0);
        run(&mut d, 992);
        let mut ime = Ime::new();
        ime.key(&mut d, 1008);
        let ev = d.take_events();
        assert!(ev.contains(&DeskEvent::Glass(Pet::Momo)) && ev.contains(&DeskEvent::Roof(Pet::Mimimo)), "{ev:?}");
        assert_eq!(d.cat(Pet::Momo).body, Body::Glass);
        assert_eq!(d.cat(Pet::Momo).pose, Pose::None);
        assert!(d.cat(Pet::Momo).fading);
        assert_eq!(d.cat(Pet::Mimimo).pose, Pose::Prep);
        // Keys during the hop are dropped, not queued.
        for t in [1040, 1200, 1500] {
            run(&mut d, t);
            ime.key(&mut d, t);
        }
        run(&mut d, 2400);
        assert_eq!(steps(&d.take_events()), 0);
        let m = d.cat(Pet::Mimimo);
        assert_eq!((m.body, m.ground, m.act), (Body::Ground, 4, Act::Typing), "landed on the memo's top edge, still typing");
        // One key, one step toward the column, then a commit moves the column right.
        let mut t = 2400;
        for _ in 0..8 {
            t += 150;
            run(&mut d, t);
            ime.key(&mut d, t);
        }
        t += 150;
        run(&mut d, t);
        ime.commit(&mut d, t);
        for _ in 0..8 {
            t += 150;
            run(&mut d, t);
            ime.key(&mut d, t);
        }
        t += 150;
        run(&mut d, t);
        ime.commit(&mut d, t);
        let last = t;
        assert!(steps(&d.take_events()) >= 6);
        assert_eq!(d.cat(Pet::Momo).body, Body::Glass, "still on the glass while you type");
        // A pause on your window's edge is spent behind it.
        run(&mut d, last + 1300);
        let m = d.cat(Pet::Mimimo);
        assert_eq!((m.seat, m.pose, m.ground), (Seat::Behind, Pose::Rest, 4));
        run(&mut d, last + 4100);
        assert_eq!(d.cat(Pet::Mimimo).pose, Pose::Lounge);
        // 8 s after the last key Momo drops from beneath the candidate window to the floor below.
        run(&mut d, last + 7900);
        assert_eq!(d.cat(Pet::Momo).body, Body::Glass);
        run(&mut d, last + 8016);
        let m = d.cat(Pet::Momo);
        assert_eq!(m.body, Body::Air);
        // Beneath the column: the origin's grid cell (364 -> 360) plus her side, below the candidate window.
        assert!((m.x - (360.0 + 26.0)).abs() < 1.0 && m.y > 318.0 + 80.0, "{m:?}");
        run(&mut d, last + 9500);
        assert_eq!((d.cat(Pet::Momo).body, d.cat(Pet::Momo).ground), (Body::Ground, 6));
        // 12 s after the last key Mimimo leaves your window's edge.
        run(&mut d, last + 12_100);
        assert!(matches!(d.cat(Pet::Mimimo).act, Act::Home | Act::Hop), "{:?}", d.cat(Pet::Mimimo).act);
        assert_eq!(d.walker, None);
        run(&mut d, last + 25_000);
        assert_ne!(d.cat(Pet::Mimimo).ground, 4);
        assert_eq!(d.cat(Pet::Mimimo).body, Body::Ground);
    }

    #[test]
    fn glass_setting_puts_both_on_the_glass_and_brings_both_back() {
        let mut d = desk(Settings { typing: TypingSeat::Glass, ..pixel() }, 2);
        put(&mut d, Pet::Mimimo, 4, 400.0);
        put(&mut d, Pet::Momo, 5, 700.0);
        let mut ime = Ime::new();
        for k in 0..6 {
            run(&mut d, 500 + k * 150);
            ime.key(&mut d, 500 + k * 150);
        }
        assert_eq!((d.cat(Pet::Mimimo).body, d.cat(Pet::Momo).body), (Body::Glass, Body::Glass));
        assert_eq!(steps(&d.take_events()), 0);
        // Composing: they stay however long you pause.
        run(&mut d, 30_000);
        assert_eq!(d.cat(Pet::Mimimo).body, Body::Glass);
        ime.commit(&mut d, 30_000);
        run(&mut d, 38_100);
        assert_eq!((d.cat(Pet::Mimimo).body, d.cat(Pet::Momo).body), (Body::Air, Body::Air));
        run(&mut d, 40_000);
        assert_eq!((d.cat(Pet::Mimimo).body, d.cat(Pet::Momo).body), (Body::Ground, Body::Ground));
    }

    #[test]
    fn mimimo_joins_the_glass_when_your_window_is_out_of_reach() {
        let mut d = desk(pixel(), 3);
        put(&mut d, Pet::Mimimo, 5, 600.0); // the Dock: 574 pt below the memo's edge
        put(&mut d, Pet::Momo, 5, 800.0);
        let mut ime = Ime::new();
        ime.key(&mut d, 100);
        assert_eq!((d.cat(Pet::Mimimo).body, d.cat(Pet::Momo).body), (Body::Glass, Body::Glass));
        for k in 1..5 {
            run(&mut d, 100 + k * 150);
            ime.key(&mut d, 100 + k * 150);
        }
        assert_eq!(steps(&d.take_events()), 0);
        // No window known at all: the glass too.
        let mut d = desk(pixel(), 3);
        put(&mut d, Pet::Mimimo, 1, 900.0);
        d.pulse(at(100), &Pulse { seq: 1, keys: 1, composing: true, ..Pulse::default() }, 0);
        assert_eq!(d.cat(Pet::Mimimo).body, Body::Glass);
    }

    /// Distance covered in each run of walking frames (FINAL §4.4: ≤ half a body without walk frames).
    fn longest_walk(d: &mut Desk, until: u64, poke: impl Fn(&mut Desk, u64)) -> (f64, usize) {
        let mut start: [Option<f64>; 2] = [None; 2];
        let (mut longest, mut flights) = (0.0f64, 0);
        let mut was_air = [false; 2];
        let mut t = d.now as u64;
        while t < until {
            t += 16;
            d.update(at(t));
            poke(d, t);
            for (i, pet) in [Pet::Mimimo, Pet::Momo].into_iter().enumerate() {
                let v = d.cat(pet);
                let walking = v.body == Body::Ground && matches!(v.pose, Pose::Walk | Pose::Trot);
                match (walking, start[i]) {
                    (true, None) => start[i] = Some(v.x),
                    (true, Some(x0)) => longest = longest.max((v.x - x0).abs()),
                    (false, _) => start[i] = None,
                }
                let air = v.body == Body::Air;
                if air && !was_air[i] {
                    flights += 1;
                }
                was_air[i] = air;
                assert!(v.shape.scale_y >= 1.0 - SQUASH_MAX - 1e-12, "{v:?}");
                assert!(v.shape.tilt.abs() <= TILT_MAX_DEG + 1e-9 || v.body == Body::Held, "{v:?}");
            }
        }
        (longest, flights)
    }

    #[test]
    fn clay_without_walk_frames_hops_instead_of_walking() {
        let mut d = desk(Settings::default(), 11);
        assert_eq!(d.locomotion(Pet::Mimimo), Locomotion::Hop);
        d.set_out(at(16), Pet::Mimimo, true);
        d.set_out(at(16), Pet::Momo, true);
        // Ten minutes of own life, you here but not pointing near them.
        let poke = |d: &mut Desk, t: u64| {
            if t.is_multiple_of(60_000) {
                d.pointer(at(t), 60.0 + (t / 60_000) as f64, 400.0, false);
            }
        };
        let (longest, flights) = longest_walk(&mut d, 600_000, poke);
        assert!(longest <= 17.5 + 1e-9, "walked {longest} pt in one go");
        assert!(flights >= 3, "{flights} flights");
        // The same with walk frames walks.
        let mut d = desk(pixel(), 11);
        assert_eq!(d.locomotion(Pet::Momo), Locomotion::Walk);
        d.set_out(at(16), Pet::Mimimo, true);
        d.set_out(at(16), Pet::Momo, true);
        let (longest, _) = longest_walk(&mut d, 600_000, poke);
        assert!(longest > 60.0, "walked only {longest}");
    }

    #[test]
    fn hop_mode_typing_hops_to_new_columns_and_drops_keys_in_the_air() {
        let mut d = desk(Settings::default(), 5);
        put(&mut d, Pet::Mimimo, 1, 800.0);
        let mut ime = Ime::new();
        let mut t = 500;
        ime.key(&mut d, t);
        assert!(d.take_events().contains(&DeskEvent::Roof(Pet::Mimimo)));
        let mut flights = 0;
        let mut was_air = false;
        for k in 0..60 {
            t += 120;
            run(&mut d, t);
            if k % 12 == 11 {
                ime.commit(&mut d, t);
            } else {
                ime.key(&mut d, t);
            }
            let v = d.cat(Pet::Mimimo);
            if v.body == Body::Air && !was_air {
                flights += 1;
            }
            was_air = v.body == Body::Air;
            assert!(!matches!(v.pose, Pose::Walk | Pose::Trot) || (v.x - d.typing_target(0)).abs() <= 17.0 + 7.0);
        }
        run(&mut d, t + 2000);
        assert!(flights >= 3, "{flights}");
        let v = d.cat(Pet::Mimimo);
        assert_eq!((v.ground, v.act), (4, Act::Typing));
        assert!((v.x - (d.caret.unwrap().x - 26.0)).abs() <= 17.0, "near the column: {}", v.x);
    }

    #[test]
    fn three_timer_tiers_and_zero_timers_when_away() {
        let mut d = desk(pixel(), 4);
        put(&mut d, Pet::Mimimo, 1, 900.0);
        put(&mut d, Pet::Momo, 3, 1124.0);
        run(&mut d, 16);
        assert_eq!(d.schedule().tier, Tier::Awake);
        run(&mut d, 125_000);
        assert!(d.cat(Pet::Mimimo).asleep && !d.cat(Pet::Momo).asleep);
        assert_eq!(d.schedule().tier, Tier::Awake);
        run(&mut d, 145_000);
        let s = d.schedule();
        assert_eq!((s.tier, s.frames, s.wake_at), (Tier::Drowsy, false, Some(300_000)), "2 Hz until you count as away");
        run(&mut d, 300_016);
        assert_eq!(d.schedule(), Schedule { tier: Tier::Off, frames: false, wake_at: None }, "away: no timer at all");
        run(&mut d, 900_000);
        assert_eq!(d.schedule().wake_at, None);
        // Back: they sleep on a little, then wake by themselves (a timer, 2 Hz sampling).
        d.pointer(at(900_000), 70.0, 400.0, false);
        let s = d.schedule();
        assert_eq!(s.tier, Tier::Drowsy);
        assert!(s.wake_at.is_some_and(|w| (960_000..=1_140_001).contains(&w)), "{s:?}");
        // Hidden: nothing.
        d.set_hidden(at(900_100), true);
        assert_eq!(d.schedule(), Schedule { tier: Tier::Off, frames: false, wake_at: None });
        d.set_hidden(at(900_200), false);
        // Nobody on the desk: nothing to sample.
        let mut e = desk(pixel(), 4);
        run(&mut e, 5_000);
        assert_eq!(e.schedule(), Schedule { tier: Tier::Off, frames: false, wake_at: None });
    }

    struct Xs(u64);
    impl Xs {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn f(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * (self.next() % 10_000) as f64 / 10_000.0
        }
    }

    fn walking(d: &Desk) -> bool {
        d.cats.iter().any(|c| {
            c.on_desk() && c.react.is_none() && matches!(c.plan.get(c.pi), Some(Step::Walk { .. } | Step::Exit))
        })
    }

    /// r2 §8.5: unless something moves continuously or a cat walks, the next
    /// wake is at least a tick away; driven by its own schedule over random
    /// input, the core never spins.
    #[test]
    fn schedule_never_spins_under_random_input() {
        for seed in 1..=6u64 {
            let mut r = Xs(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let s = if seed % 2 == 0 { Settings::default() } else { pixel() };
            let mut d = desk(s, seed as u32);
            d.set_out(at(16), Pet::Mimimo, true);
            d.set_out(at(16), Pet::Momo, true);
            let mut ime = Ime::new();
            let (mut t, mut next_input) = (16u64, 1000u64);
            let mut wakes: Vec<u64> = Vec::new();
            while t < 1_800_000 {
                d.update(at(t));
                if t >= next_input {
                    let pet = if r.next().is_multiple_of(2) { Pet::Mimimo } else { Pet::Momo };
                    let v = d.cat(pet);
                    match r.next() % 12 {
                        0..=2 => d.pointer(at(t), r.f(0.0, 1440.0), r.f(24.0, 900.0), false),
                        3 => ime.key(&mut d, t),
                        4 => ime.commit(&mut d, t),
                        5 => {
                            d.press(at(t), pet, v.x, v.y - 30.0);
                            d.drag(at(t), pet, v.x + r.f(-200.0, 200.0), v.y - r.f(0.0, 300.0));
                        }
                        6 => d.release(at(t), pet),
                        7 => d.set_out(at(t), pet, !r.next().is_multiple_of(3)),
                        8 => {
                            let mut w = mac();
                            let dx = r.f(-300.0, 300.0);
                            for g in w.grounds.iter_mut().filter(|g| g.owner == 3) {
                                g.x0 += dx;
                                g.x1 += dx;
                                g.ox += dx;
                            }
                            if r.next().is_multiple_of(4) {
                                w.grounds.retain(|g| g.owner != 1);
                            }
                            d.set_world(at(t), w);
                        }
                        9 => d.set_hidden(at(t), r.next().is_multiple_of(4)),
                        10 => {
                            let act = ROWS[(r.next() % ROWS.len() as u64) as usize].act;
                            d.force(at(t), pet, act);
                        }
                        _ => d.pet(at(t), pet),
                    }
                    next_input = t + 200 + r.next() % 40_000;
                }
                let sc = d.schedule();
                if let Some(w) = sc.wake_at {
                    assert!(w > t, "seed {seed}: wake {w} not after {t}");
                    if !sc.frames && !walking(&d) {
                        assert!(w as f64 >= d.now + TICK_MS, "seed {seed}: wake {w} at {t} ({sc:?})");
                    }
                }
                for pet in [Pet::Mimimo, Pet::Momo] {
                    let v = d.cat(pet);
                    assert!(v.x.is_finite() && v.y.is_finite(), "{v:?}");
                    assert!(v.shape.scale_y >= 1.0 - SQUASH_MAX - 1e-12);
                }
                let next = if sc.frames { t + 16 } else { sc.wake_at.unwrap_or(u64::MAX).min(next_input) };
                if !sc.frames && next < next_input {
                    wakes.push(next);
                }
                t = next.max(t + 1);
            }
            // No second ever needs more than a couple of walking cadences plus the 12 Hz tick.
            let (mut lo, mut busiest) = (0, 0);
            for hi in 0..wakes.len() {
                while wakes[lo] + 1000 <= wakes[hi] {
                    lo += 1;
                }
                busiest = busiest.max(hi - lo + 1);
            }
            assert!(busiest <= 40, "seed {seed}: {busiest} wakes in one second");
            assert!(wakes.len() > 200, "seed {seed}: only {} timer wakes", wakes.len());
        }
    }

    #[test]
    fn spontaneous_moments_keep_the_daily_and_session_limits() {
        let mut d = desk(pixel(), 21);
        d.set_out(at(16), Pet::Mimimo, true);
        d.set_out(at(16), Pet::Momo, true);
        let mut per_day = [0u32; 2];
        let mut t = 16u64;
        for day in 0..2u32 {
            for _session in 0..10 {
                let mut in_session = 0;
                // Ten minutes here (a pointer nudge every 30 s), then six minutes away.
                let start = t;
                let clock = |t: u64| Clock { mono_ms: t, day: DAY + day, minute: 600 };
                while t < start + 960_000 {
                    t += 32;
                    d.update(clock(t));
                    if t < start + 600_000 && t % 30_000 < 32 {
                        d.pointer(clock(t), 60.0 + (t % 7) as f64, 400.0, false);
                    }
                    for e in d.take_events() {
                        if e == DeskEvent::Moment {
                            in_session += 1;
                            per_day[day as usize] += 1;
                        }
                    }
                }
                assert!(in_session <= u32::from(SESSION_SPONTANEOUS));
            }
        }
        assert!(per_day.iter().all(|&n| n <= u32::from(DAILY_SPONTANEOUS)), "{per_day:?}");
        assert!(per_day.iter().sum::<u32>() >= 2, "{per_day:?}: the limits were never reached");
        // The shared state file can say the day's allowance is spent (the IME's moments count too).
        let mut d = desk(pixel(), 21);
        d.update(at(16));
        assert!(d.budget_ok(Class::A3, 0));
        d.adopt(&Daily { day: DAY, spontaneous: DAILY_SPONTANEOUS, duets: DUET_DAILY, greeted: true, ..Daily::default() });
        assert!(!d.budget_ok(Class::A3, 0));
        d.update(Clock { mono_ms: 32, day: DAY + 1, minute: 600 });
        assert!(d.budget_ok(Class::A3, 0) && d.duet == 0 && !d.greeted, "a new local day");
        // An unknown clock allows no spontaneous moment.
        d.update(Clock { mono_ms: 48, day: DAY + 1, minute: 2000 });
        assert!(!d.allowed(Class::A3, 0));
    }

    #[test]
    fn off_mode_still_walks_with_typing_and_reduce_motion_only_turns() {
        for (mode, reduce) in [(Mode::Off, false), (Mode::Full, true)] {
            let mut d = desk(Settings { mode, reduce_motion: reduce, ..pixel() }, 6);
            put(&mut d, Pet::Mimimo, 4, 600.0);
            put(&mut d, Pet::Momo, 5, 700.0);
            let mut ime = Ime::new();
            for k in 0..5 {
                run(&mut d, 500 + k * 150);
                ime.key(&mut d, 500 + k * 150);
            }
            let ev = d.take_events();
            assert_eq!(d.cat(Pet::Momo).body, Body::Glass);
            if reduce {
                assert_eq!(steps(&ev), 0);
                let m = d.cat(Pet::Mimimo);
                assert_eq!((m.pose, m.facing, m.x), (Pose::Look, -1, 600.0));
            } else {
                assert_eq!(steps(&ev), 5, "PETS §3.3: off still walks with your typing");
            }
        }
    }

    #[test]
    fn your_window_is_for_walking_not_for_sitting() {
        let mut d = desk(pixel(), 8);
        put(&mut d, Pet::Mimimo, 1, 800.0);
        let memo = d.ground(Some(4)).unwrap();
        assert!(d.hop_target(0, &memo));
        let mut ime = Ime::new();
        d.s.typing = TypingSeat::Glass;
        ime.key(&mut d, 100);
        d.s.typing = TypingSeat::Split;
        assert!(!d.hop_target(0, &memo), "no spontaneous hop onto the window you type in");
        // A cat put there rests behind the edge.
        assert!(d.place(at(200), Pet::Momo, 4, 500.0));
        assert!(d.force(at(200), Pet::Momo, Act::Sit));
        run(&mut d, 300);
        let m = d.cat(Pet::Momo);
        assert_eq!((m.seat, m.pose), (Seat::Behind, Pose::Rest));
        assert_eq!(d.fit(Act::Nap, 1, Some(&memo)), 0.0);
        // Five minutes after your last key it is an ordinary window again.
        run(&mut d, 100 + AWAY_MS as u64);
        assert!(d.hop_target(0, &memo));
    }

    #[test]
    fn going_home_and_coming_out() {
        for s in [pixel(), Settings::default()] {
            let mut d = desk(s, 9);
            put(&mut d, Pet::Mimimo, 5, 600.0);
            d.set_out(at(100), Pet::Mimimo, false);
            run(&mut d, 20_000);
            let ev = d.take_events();
            assert!(ev.contains(&DeskEvent::Home(Pet::Mimimo)), "{ev:?}");
            let m = d.cat(Pet::Mimimo);
            assert_eq!((m.body, m.pose), (Body::Home, Pose::None));
            assert!(d.cats[0].x >= 974.0 - 7.0, "walked to the Dock's end under the door: {}", d.cats[0].x);
            d.set_out(at(20_000), Pet::Mimimo, true);
            assert_eq!(d.cat(Pet::Mimimo).body, Body::Air);
            run(&mut d, 22_000);
            let ev = d.take_events();
            assert_eq!(d.cat(Pet::Mimimo).body, Body::Ground);
            assert!(ev.contains(&DeskEvent::Hello), "the day's first time out greets");
            d.set_out(at(22_000), Pet::Mimimo, false);
            d.set_out(at(22_000), Pet::Mimimo, false);
            run(&mut d, 40_000);
            d.set_out(at(40_000), Pet::Mimimo, true);
            run(&mut d, 42_000);
            assert!(!d.take_events().contains(&DeskEvent::Hello), "once a day");
        }
    }

    #[test]
    fn pulses_count_keys_once() {
        let mut d = desk(pixel(), 10);
        put(&mut d, Pet::Mimimo, 4, 600.0);
        let p = |seq, keys| Pulse { seq, keys, composing: true, origin: Origin::measure(300.0, 318.0, 22.0), ..Pulse::default() };
        // A pet process started mid-session counts one key, not 5,000.
        d.pulse(at(100), &p(9, 5_000), 3);
        assert_eq!(d.key_n, 1);
        // The same write again is ignored.
        d.pulse(at(200), &p(9, 5_000), 3);
        assert_eq!(d.key_n, 1);
        // Several keys in one wake: one step (steps never queue), all counted for the rhythm.
        d.take_events();
        d.pulse(at(300), &p(10, 5_003), 3);
        assert_eq!((d.key_n, steps(&d.take_events())), (4, 1));
        // Counters wrap; an absurd jump (IME restart) is one key.
        d.pulse(at(400), &p(11, u32::MAX), 3);
        d.pulse(at(500), &p(12, 0), 3);
        assert_eq!(d.key_n, 6);
        // Composition without a key moves nobody but sets the keep-out zone.
        assert_eq!(d.keep_out.len(), 2);
        d.pulse(at(600), &Pulse { seq: 13, keys: 0, ..p(13, 0) }, 3);
        assert_eq!(d.key_n, 6);
    }

    #[test]
    fn hard_landings_stay_within_the_squash_limit() {
        let mut d = desk(Settings::default(), 12);
        put(&mut d, Pet::Momo, 1, 900.0);
        d.press(at(100), Pet::Momo, 900.0, 60.0);
        // Carried over the left floor and held still, then let go: a drop of some 800 pt.
        let mut t = 100;
        for k in 1..=40u64 {
            t += 16;
            let x = 900.0 - 20.0 * k.min(40) as f64;
            d.drag(at(t), Pet::Momo, x, 40.0);
        }
        for _ in 0..8 {
            t += 16;
            d.drag(at(t), Pet::Momo, 100.0, 40.0);
        }
        assert_eq!(d.cat(Pet::Momo).shape.scale_y, STRETCH);
        d.release(at(t), Pet::Momo);
        assert_eq!(d.cat(Pet::Momo).act, Act::Fall, "held still: a drop, not a throw");
        let mut worst: f64 = 1.0;
        while t < 3000 {
            t += 16;
            d.update(at(t));
            worst = worst.min(d.cat(Pet::Momo).shape.scale_y);
            if d.cat(Pet::Momo).pose == Pose::Land {
                assert!(d.cats[1].land_hard, "a drop from the menu bar is a hard landing");
            }
        }
        assert!((1.0 - SQUASH_MAX - 1e-12..1.0).contains(&worst), "{worst}");
    }

    #[test]
    fn garbage_input_never_panics() {
        let mut r = Xs(77);
        let nasty = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1e300, 1e300, 0.0, -0.0, 5e-324];
        for round in 0..300u64 {
            let mut d = Desk::new(
                Settings { size: [Size { w: nasty[round as usize % 8], h: -3.0 }, Size { w: 0.0, h: f64::NAN }], art: [0xFF, 0], ..Settings::default() },
                round as u32,
            );
            let mut w = mac();
            for g in w.grounds.iter_mut().take((round % 7) as usize) {
                g.x0 = nasty[(r.next() % 8) as usize];
                g.y = nasty[(r.next() % 8) as usize];
            }
            w.walls.x1 = nasty[(r.next() % 8) as usize];
            w.doors.out_x = nasty[(r.next() % 8) as usize];
            w.sides.push(Side { dir: 0, ground: 99, stand_x: f64::NAN });
            w.grounds.extend((0..300).map(|i| ground(1000 + i, GroundKind::Edge, i, 0.0, 10.0, 50.0, 0.0)));
            let mut t = (r.next() % 3) * 1_000_000_000_000;
            d.set_world(at(t), w);
            for _ in 0..200 {
                t = match r.next() % 5 {
                    0 => t.saturating_sub(r.next() % 10_000),
                    1 => t.saturating_add(r.next() % 1_000_000_000),
                    _ => t + 16,
                };
                let c = Clock { mono_ms: t, day: (r.next() % 3) as u32 * DAY, minute: (r.next() % 3000) as u16 };
                let x = nasty[(r.next() % 8) as usize];
                let pet = if r.next().is_multiple_of(2) { Pet::Mimimo } else { Pet::Momo };
                match r.next() % 14 {
                    0 => d.pointer(c, x, 3.0, true),
                    1 => d.press(c, pet, x, x),
                    2 => d.drag(c, pet, r.f(-1e6, 1e6), x),
                    3 => d.release(c, pet),
                    4 => d.set_out(c, pet, r.next().is_multiple_of(2)),
                    5 => {
                        let mut b = [0u8; crate::pulse::PULSE_BYTES];
                        for v in &mut b {
                            *v = r.next() as u8;
                        }
                        let p = Pulse::from_bytes(&b).unwrap_or(Pulse {
                            seq: r.next() as u32,
                            keys: r.next() as u32,
                            commits: r.next() as u32,
                            composing: r.next().is_multiple_of(2),
                            origin: Some(Origin { x: r.next() as i16, y: r.next() as i16, line: r.next() as u8 }),
                            ..Pulse::default()
                        });
                        d.pulse(c, &p, (r.next() % 5) as u32);
                    }
                    6 => {
                        d.place(c, pet, (r.next() % 10) as u32, x);
                    }
                    7 => d.stay(c, pet),
                    8 => {
                        d.force(c, pet, ROWS[(r.next() % 14) as usize].act);
                    }
                    9 => d.set_hidden(c, r.next().is_multiple_of(2)),
                    10 => {
                        d.seat_tap(c, x, x);
                        d.notice(c, pet, x);
                        d.card(c, pet);
                    }
                    11 => d.input_idle(c, r.next()),
                    12 => d.set_settings(c, Settings { reduce_motion: r.next().is_multiple_of(2), mode: Mode::Quiet, ..Settings::default() }),
                    _ => d.update(c),
                }
                let _ = d.schedule();
                let _ = d.cat(pet);
                let _ = d.take_events();
            }
        }
    }
}
