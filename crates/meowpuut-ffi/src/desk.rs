//! C ABI of the desk-pet core (`mp_desk_*`, see the desk block of
//! `include/meowpuut.h`).
//!
//! One opaque [`MPDesk`] handle per desk-pet process. The shell crosses the
//! boundary once per update: [`mp_desk_step`] takes the world, the pulses and
//! the pointer/cat events since the last step, runs the core and returns both
//! cats' poses, the schedule and the events taken. All memory is caller-owned;
//! only the opaque handle is allocated here. A handle is used on one thread.
//! Every function tolerates NULL (an error code or no-op); no input panics.
//!
//! Coordinates are desktop points, y down. Time is [`MPPetsClock`] (monotonic
//! ms plus the local day and minute).

use std::panic::{catch_unwind, AssertUnwindSafe};

use meowpuut_pets::codec::{PetState, STATE_BYTES};
use meowpuut_pets::desk::{
    Act, Body, DeskEvent, Doors, Face, Ground, GroundKind, Locomotion, Pose, ReactKind, Seat, Settings, Side, Size, Tier, TypingSeat,
    UserState, Walls, World,
};
use meowpuut_pets::desk::Desk;
use meowpuut_pets::moments::Mode;
use meowpuut_pets::pulse::{Pulse, PULSE_BYTES};
use meowpuut_pets::Pet;

use crate::pets::{clock, MPPetsClock};
use crate::pulse::MP_PULSE_BYTES;

/// Opaque handle (`MPDesk` in C).
pub struct MPDesk {
    desk: Desk,
}

/// Status: success.
pub const MP_DESK_OK: i32 = 0;
/// NULL handle or NULL required pointer.
pub const MP_DESK_E_NULL: i32 = -1;
/// `struct_size` or `out_size` below the size of this ABI version. Nothing was changed.
pub const MP_DESK_E_SIZE: i32 = -2;
/// An invalid enum value, a count over its limit, or a NULL array with a count. Nothing was changed.
pub const MP_DESK_E_ARG: i32 = -3;
/// Damaged or wrong-length data (adopt). Nothing was changed.
pub const MP_DESK_E_DATA: i32 = -4;
/// An internal failure was contained; the handle should be freed and recreated.
pub const MP_DESK_E_PANIC: i32 = -5;

/// Most grounds per step (the core keeps 256).
pub const MP_DESK_MAX_GROUNDS: usize = 256;
/// Most window sides per step (the core keeps 64).
pub const MP_DESK_MAX_SIDES: usize = 64;
/// Most pulses per step.
pub const MP_DESK_MAX_PULSES: usize = 64;
/// Most input events per step.
pub const MP_DESK_MAX_EVENTS: usize = 256;

/// `MPDeskSettings::mode` (same values as `MP_PETS_MODE_*`).
pub const MP_DESK_MODE_FULL: u32 = 0;
/// Only what the user starts, plus greeting and doze.
pub const MP_DESK_MODE_QUIET: u32 = 1;
/// No spontaneous behaviour.
pub const MP_DESK_MODE_OFF: u32 = 2;
/// `MPDeskSettings::flags`: Reduce Motion.
pub const MP_DESK_REDUCE_MOTION: u32 = 1;
/// `MPDeskSettings::typing`: 乙, Momo on the glass and Mimimo walks on your window (default).
pub const MP_DESK_TYPING_SPLIT: u32 = 0;
/// 甲: both cats on the glass.
pub const MP_DESK_TYPING_GLASS: u32 = 1;
/// `MPDeskSettings::art` bits: loaf pose.
pub const MP_DESK_ART_LOAF: u8 = 1;
/// Groom pose.
pub const MP_DESK_ART_GROOM: u8 = 2;
/// Sleep pose.
pub const MP_DESK_ART_SLEEP: u8 = 4;
/// Back pose.
pub const MP_DESK_ART_BACK: u8 = 8;
/// Walk frames (without them the cats hop).
pub const MP_DESK_ART_WALK: u8 = 16;
/// Hiding behind an edge.
pub const MP_DESK_ART_PEEK: u8 = 32;
/// Holding a window's side.
pub const MP_DESK_ART_SIDE: u8 = 64;

/// `MPDeskGround::kind`: the bottom of a screen.
pub const MP_DESK_GROUND_FLOOR: u32 = 0;
/// The Dock or the taskbar.
pub const MP_DESK_GROUND_SHELF: u32 = 1;
/// A window's top edge.
pub const MP_DESK_GROUND_EDGE: u32 = 2;
/// The cats' home in the companion app.
pub const MP_DESK_GROUND_HOME: u32 = 3;
/// `MPDeskGround::flags`: a cat can hide behind it.
pub const MP_DESK_GROUND_BEHIND: u32 = 1;
/// Under the window you are using: a cat may pass but only peeks when it stops.
pub const MP_DESK_GROUND_PEEK_ONLY: u32 = 2;

/// `MPDeskInput::flags`: the world arrays, doors and walls replace the last measurement.
pub const MP_DESK_WORLD_SET: u32 = 1;

/// `MPDeskEvent::kind`: pointer sample; `x`, `y`, `arg` = button down (0/1).
pub const MP_DESK_EV_POINTER: u32 = 1;
/// Press on a cat; `cat`, `x`, `y`.
pub const MP_DESK_EV_PRESS: u32 = 2;
/// Drag of a held cat; `cat`, `x`, `y`.
pub const MP_DESK_EV_DRAG: u32 = 3;
/// Release of a held cat; `cat`.
pub const MP_DESK_EV_RELEASE: u32 = 4;
/// Pet (stroke) a cat; `cat`.
pub const MP_DESK_EV_PET: u32 = 5;
/// Tap on a cat's seat (the glass, a sill); `x`, `y`.
pub const MP_DESK_EV_SEAT_TAP: u32 = 6;
/// The cursor rested on a cat; `cat`, `x` (the cursor's x).
pub const MP_DESK_EV_NOTICE: u32 = 7;
/// Double click: the name card; `cat`.
pub const MP_DESK_EV_CARD: u32 = 8;
/// Come out (`arg` 1) or go home (`arg` 0) through the cat door; `cat`.
pub const MP_DESK_EV_OUT: u32 = 9;
/// Hidden (`arg` 1: full screen, a game, put away) or shown (`arg` 0).
pub const MP_DESK_EV_HIDDEN: u32 = 10;
/// The system's idle time in ms (`arg`), read at the shell's checkpoints.
pub const MP_DESK_EV_IDLE: u32 = 11;

/// `MPDeskEventOut::kind`: a pet that counts toward the level; `cat`.
pub const MP_DESK_OUT_PETTED: u32 = 1;
/// A purr started; `cat`.
pub const MP_DESK_OUT_PURR: u32 = 2;
/// A hiding cat was found; `cat`.
pub const MP_DESK_OUT_FOUND: u32 = 3;
/// Both cats were petted within a minute.
pub const MP_DESK_OUT_DUET: u32 = 4;
/// A dropped or thrown cat landed; `cat`, `arg` 1 on a window's top edge.
pub const MP_DESK_OUT_DROP: u32 = 5;
/// A spontaneous moment spent the shared daily allowance.
pub const MP_DESK_OUT_MOMENT: u32 = 6;
/// The day's greeting played.
pub const MP_DESK_OUT_HELLO: u32 = 7;
/// One step with your typing.
pub const MP_DESK_OUT_STEP: u32 = 8;
/// Went home into the candidate window; `cat`.
pub const MP_DESK_OUT_HOME: u32 = 9;
/// Went onto the candidate glass; `cat`.
pub const MP_DESK_OUT_GLASS: u32 = 10;
/// Hopped onto the top edge of the window you type in; `cat`.
pub const MP_DESK_OUT_ROOF: u32 = 11;
/// Started riding a window you drag; `cat`.
pub const MP_DESK_OUT_RODE: u32 = 12;

/// `MPDeskCat::flags`: asleep.
pub const MP_DESK_CAT_ASLEEP: u32 = 1;
/// A step was taken within the last tick (clay: lift 3 pt).
pub const MP_DESK_CAT_FRESH_STEP: u32 = 2;
/// Within the cross-fade window.
pub const MP_DESK_CAT_FADING: u32 = 4;

/// `MPDeskOutput::tier`: no timer, no pointer sampling.
pub const MP_DESK_TIER_OFF: u32 = 0;
/// Sample the pointer every 500 ms.
pub const MP_DESK_TIER_DROWSY: u32 = 1;
/// Sample the pointer every 100 ms.
pub const MP_DESK_TIER_AWAKE: u32 = 2;
/// `MPDeskOutput::flags`: draw every display frame.
pub const MP_DESK_OUT_FRAMES: u32 = 1;
/// `wake_at_ms` is valid.
pub const MP_DESK_OUT_HAS_WAKE: u32 = 2;
/// The desk is hidden.
pub const MP_DESK_OUT_IS_HIDDEN: u32 = 4;
/// `MPDeskOutput::user_state`: typing.
pub const MP_DESK_USER_TYPING: u32 = 0;
/// Using the pointer.
pub const MP_DESK_USER_POINTING: u32 = 1;
/// Here, idle.
pub const MP_DESK_USER_PRESENT: u32 = 2;
/// Away.
pub const MP_DESK_USER_AWAY: u32 = 3;
/// `MPDeskOutput::locomotion[i]`: walks.
pub const MP_DESK_LOCO_WALK: u8 = 0;
/// Hops from place to place.
pub const MP_DESK_LOCO_HOP: u8 = 1;

/// `mp_desk_enum_name` group: `MPDeskCat::act`.
pub const MP_DESK_GROUP_ACT: u32 = 0;
/// `MPDeskCat::body`.
pub const MP_DESK_GROUP_BODY: u32 = 1;
/// `MPDeskCat::pose`.
pub const MP_DESK_GROUP_POSE: u32 = 2;
/// `MPDeskCat::face`.
pub const MP_DESK_GROUP_FACE: u32 = 3;
/// `MPDeskCat::seat`.
pub const MP_DESK_GROUP_SEAT: u32 = 4;
/// `MPDeskCat::react` (0 is none).
pub const MP_DESK_GROUP_REACT: u32 = 5;

/// Size of `MPDeskInput` in this version (`struct_size` must be at least this): 160 on 64-bit targets.
pub const MP_DESK_INPUT_BYTES: usize = std::mem::size_of::<MPDeskInput>();
/// Size of `MPDeskOutput` in this version (`out_size` must be at least this).
pub const MP_DESK_OUTPUT_BYTES: usize = 168;

/// Skin and size settings (48 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MPDeskSettings {
    /// `MP_DESK_MODE_*`.
    pub mode: u32,
    /// `MP_DESK_REDUCE_MOTION`; unknown bits are ignored.
    pub flags: u32,
    /// `MP_DESK_TYPING_*`.
    pub typing: u32,
    /// `MP_DESK_ART_*` bits per cat (Mimimo, Momo).
    pub art: [u8; 2],
    /// 0.
    pub reserved: [u8; 2],
    /// Body boxes in points (Mimimo, Momo), clamped to 8-512 by the core.
    pub size: [MPDeskSize; 2],
}

/// A body box in points (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MPDeskSize {
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

/// A horizontal segment a cat can stand on, desktop points, y down (48 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MPDeskGround {
    /// Stable across measurements; cats keep their ground by id.
    pub id: u32,
    /// `MP_DESK_GROUND_*`.
    pub kind: u32,
    /// Left end.
    pub x0: f64,
    /// Right end.
    pub x1: f64,
    /// Height of the line.
    pub y: f64,
    /// The owner window's x origin: when it moves, cats on it ride along.
    pub ox: f64,
    /// The owner window (0: none). Never a title or an app name.
    pub owner: u32,
    /// `MP_DESK_GROUND_BEHIND` | `MP_DESK_GROUND_PEEK_ONLY`.
    pub flags: u32,
}

/// A window side a clay cat can hold (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MPDeskSide {
    /// -1: the left side (Mimimo), 1: the right side (Momo).
    pub dir: i32,
    /// The ground the cat stands on while holding it.
    pub ground: u32,
    /// Where it stands.
    pub stand_x: f64,
}

/// The cat door: menu bar item or tray icon (32 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MPDeskDoors {
    /// Where cats appear when they come out.
    pub out_x: f64,
    /// Where cats appear when they come out.
    pub out_y: f64,
    /// Their initial vertical speed (pt/s).
    pub out_vy: f64,
    /// Where cats walk to when called home.
    pub home_x: f64,
}

/// The union of the screens; thrown cats bounce off its sides (32 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MPDeskWalls {
    /// Left.
    pub x0: f64,
    /// Right.
    pub x1: f64,
    /// Top.
    pub top: f64,
    /// Bottom.
    pub bottom: f64,
}

/// One pulse as received: the 36 bytes and the window holding the composition origin (40 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MPDeskPulse {
    /// `MP_PULSE_BYTES` bytes, as the IME wrote them.
    pub bytes: [u8; MP_PULSE_BYTES],
    /// The window holding the composition origin, found by the shell from window rectangles (0: unknown).
    pub caret_owner: u32,
}

/// One input event (32 bytes); which fields count depends on `kind`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MPDeskEvent {
    /// `MP_DESK_EV_*`.
    pub kind: u32,
    /// `MP_PETS_MIMIMO` (1) or `MP_PETS_MOMO` (2).
    pub cat: u32,
    /// Flag or count, see the kind.
    pub arg: u32,
    /// 0.
    pub reserved: u32,
    /// Points.
    pub x: f64,
    /// Points.
    pub y: f64,
}

/// One event the core reports (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MPDeskEventOut {
    /// `MP_DESK_OUT_*`.
    pub kind: u32,
    /// `MP_PETS_MIMIMO` or `MP_PETS_MOMO`, 0 when no cat is involved.
    pub cat: u32,
    /// See the kind.
    pub arg: u32,
    /// 0.
    pub reserved: u32,
}

/// Everything one step takes in (160 bytes on 64-bit targets).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MPDeskInput {
    /// `sizeof(MPDeskInput)` of the caller; at least `MP_DESK_INPUT_BYTES`.
    pub struct_size: usize,
    /// `MP_DESK_WORLD_SET`.
    pub flags: u32,
    /// 0.
    pub reserved: u32,
    /// With `MP_DESK_WORLD_SET`: the grounds (NULL with count 0 for none).
    pub grounds: *const MPDeskGround,
    /// At most `MP_DESK_MAX_GROUNDS`.
    pub ground_count: usize,
    /// With `MP_DESK_WORLD_SET`: the window sides.
    pub sides: *const MPDeskSide,
    /// At most `MP_DESK_MAX_SIDES`.
    pub side_count: usize,
    /// With `MP_DESK_WORLD_SET`.
    pub doors: MPDeskDoors,
    /// With `MP_DESK_WORLD_SET`.
    pub walls: MPDeskWalls,
    /// Pulses received since the last step, oldest first.
    pub pulses: *const MPDeskPulse,
    /// At most `MP_DESK_MAX_PULSES`.
    pub pulse_count: usize,
    /// Events since the last step, in order.
    pub events: *const MPDeskEvent,
    /// At most `MP_DESK_MAX_EVENTS`.
    pub event_count: usize,
    /// Where the core writes the events it took (NULL: they are counted as dropped).
    pub events_out: *mut MPDeskEventOut,
    /// Capacity of `events_out`, in entries.
    pub events_out_capacity: usize,
}

/// One cat as the shell draws it (64 bytes). Index 0 is Mimimo, 1 is Momo.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MPDeskCat {
    /// `MP_DESK_BODY_*`.
    pub body: u8,
    /// `MP_DESK_POSE_*`.
    pub pose: u8,
    /// `MP_DESK_FACE_*`.
    pub face: u8,
    /// `MP_DESK_SEAT_*`.
    pub seat: u8,
    /// `MP_DESK_ACT_*`.
    pub act: u8,
    /// `MP_DESK_REACT_*` (0: none).
    pub react: u8,
    /// 1: facing right, -1: left.
    pub facing: i8,
    /// Walk frame parity.
    pub phase: u8,
    /// `MP_DESK_CAT_*`.
    pub flags: u32,
    /// The ground it stands on (0: none).
    pub ground: u32,
    /// The point between the paws, points.
    pub x: f64,
    /// The point between the paws, points.
    pub y: f64,
    /// 0-1: how far it sank behind its edge.
    pub sink: f64,
    /// Horizontal scale (clay).
    pub scale_x: f64,
    /// Vertical scale, at least 0.94.
    pub scale_y: f64,
    /// Degrees, clockwise.
    pub tilt: f64,
}

/// Everything one step gives back (168 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MPDeskOutput {
    /// Mimimo, Momo.
    pub cats: [MPDeskCat; 2],
    /// Monotonic ms of the next discrete change (valid with `MP_DESK_OUT_HAS_WAKE`).
    pub wake_at_ms: u64,
    /// `MP_DESK_TIER_*`.
    pub tier: u32,
    /// `MP_DESK_OUT_FRAMES` | `MP_DESK_OUT_HAS_WAKE` | `MP_DESK_OUT_IS_HIDDEN`.
    pub flags: u32,
    /// `MP_DESK_USER_*`.
    pub user_state: u32,
    /// `MP_DESK_LOCO_*` per cat.
    pub locomotion: [u8; 2],
    /// 0.
    pub reserved: [u8; 2],
    /// Entries written to `events_out`.
    pub event_count: u32,
    /// Events that did not fit (or had no buffer).
    pub events_dropped: u32,
    /// Pulses that were not valid and were skipped.
    pub pulses_rejected: u32,
    /// 0.
    pub reserved2: u32,
}

const _: () = assert!(std::mem::size_of::<MPDeskSettings>() == 48);
const _: () = assert!(std::mem::size_of::<MPDeskSize>() == 16);
const _: () = assert!(std::mem::size_of::<MPDeskGround>() == 48);
const _: () = assert!(std::mem::size_of::<MPDeskSide>() == 16);
const _: () = assert!(std::mem::size_of::<MPDeskDoors>() == 32);
const _: () = assert!(std::mem::size_of::<MPDeskWalls>() == 32);
const _: () = assert!(std::mem::size_of::<MPDeskPulse>() == 40);
const _: () = assert!(std::mem::size_of::<MPDeskEvent>() == 32);
const _: () = assert!(std::mem::size_of::<MPDeskEventOut>() == 16);
const _: () = assert!(std::mem::size_of::<MPDeskCat>() == 64);
const _: () = assert!(std::mem::size_of::<MPDeskOutput>() == MP_DESK_OUTPUT_BYTES);
#[cfg(target_pointer_width = "64")]
const _: () = assert!(MP_DESK_INPUT_BYTES == 160);
const _: () = assert!(PULSE_BYTES == MP_PULSE_BYTES);
const _: () = assert!(STATE_BYTES == 2884);


// Enum values are the declaration order of `meowpuut_pets::desk`; `mp_desk_enum_name` gives the `name()`.
const ACTS: [Act; 24] = [
    Act::Sit,
    Act::Loaf,
    Act::Groom,
    Act::Nap,
    Act::View,
    Act::Daze,
    Act::Stroll,
    Act::Hop,
    Act::Peek,
    Act::Visit,
    Act::Home,
    Act::Side,
    Act::Boop,
    Act::Peekaboo,
    Act::Typing,
    Act::Yield,
    Act::Fall,
    Act::Held,
    Act::Thrown,
    Act::Land,
    Act::Enter,
    Act::Exit,
    Act::Sleep,
    Act::Glass,
];
const BODIES: [Body; 5] = [Body::Home, Body::Glass, Body::Ground, Body::Air, Body::Held];
const POSES: [Pose; 22] = [
    Pose::None,
    Pose::Sit,
    Pose::Loaf,
    Pose::Groom,
    Pose::Sleep,
    Pose::Back,
    Pose::Look,
    Pose::Walk,
    Pose::Trot,
    Pose::Peek,
    Pose::Rest,
    Pose::Lounge,
    Pose::Side,
    Pose::Jump,
    Pose::Air,
    Pose::Happy,
    Pose::Stretch,
    Pose::Wave,
    Pose::Press,
    Pose::Held,
    Pose::Prep,
    Pose::Land,
];
const FACES: [Face; 7] = [Face::Neutral, Face::Up, Face::Focus, Face::Wide, Face::Love, Face::Dizzy, Face::Left];
const SEATS: [Seat; 3] = [Seat::Top, Seat::Behind, Seat::Side];
const REACTS: [ReactKind; 9] = [
    ReactKind::Commit,
    ReactKind::Tap,
    ReactKind::Purr,
    ReactKind::Found,
    ReactKind::Duet,
    ReactKind::Hello,
    ReactKind::Stretch,
    ReactKind::Card,
    ReactKind::Boop,
];

fn index_of<T: Copy + PartialEq>(all: &[T], v: T) -> u8 {
    all.iter().position(|x| *x == v).unwrap_or(0) as u8
}

fn cat_bits(p: Pet) -> u32 {
    match p {
        Pet::Mimimo => crate::pets::MP_PETS_MIMIMO,
        Pet::Momo => crate::pets::MP_PETS_MOMO,
    }
}

fn pet(bits: u32) -> Option<Pet> {
    match bits {
        crate::pets::MP_PETS_MIMIMO => Some(Pet::Mimimo),
        crate::pets::MP_PETS_MOMO => Some(Pet::Momo),
        _ => None,
    }
}

fn settings(s: &MPDeskSettings) -> Option<Settings> {
    Some(Settings {
        mode: match s.mode {
            MP_DESK_MODE_FULL => Mode::Full,
            MP_DESK_MODE_QUIET => Mode::Quiet,
            MP_DESK_MODE_OFF => Mode::Off,
            _ => return None,
        },
        reduce_motion: s.flags & MP_DESK_REDUCE_MOTION != 0,
        typing: match s.typing {
            MP_DESK_TYPING_SPLIT => TypingSeat::Split,
            MP_DESK_TYPING_GLASS => TypingSeat::Glass,
            _ => return None,
        },
        art: s.art,
        size: [Size { w: s.size[0].w, h: s.size[0].h }, Size { w: s.size[1].w, h: s.size[1].h }],
    })
}

fn ground_kind(kind: u32) -> Option<GroundKind> {
    Some(match kind {
        MP_DESK_GROUND_FLOOR => GroundKind::Floor,
        MP_DESK_GROUND_SHELF => GroundKind::Shelf,
        MP_DESK_GROUND_EDGE => GroundKind::Edge,
        MP_DESK_GROUND_HOME => GroundKind::Home,
        _ => return None,
    })
}

fn cat_view(d: &Desk, p: Pet) -> MPDeskCat {
    let v = d.cat(p);
    let mut flags = 0;
    for (on, bit) in [(v.asleep, MP_DESK_CAT_ASLEEP), (v.fresh_step, MP_DESK_CAT_FRESH_STEP), (v.fading, MP_DESK_CAT_FADING)] {
        if on {
            flags |= bit;
        }
    }
    MPDeskCat {
        body: index_of(&BODIES, v.body),
        pose: index_of(&POSES, v.pose),
        face: index_of(&FACES, v.face),
        seat: index_of(&SEATS, v.seat),
        act: index_of(&ACTS, v.act),
        react: v.react.map_or(0, |r| 1 + index_of(&REACTS, r)),
        facing: v.facing,
        phase: v.phase,
        flags,
        ground: v.ground,
        x: v.x,
        y: v.y,
        sink: v.sink,
        scale_x: v.shape.scale_x,
        scale_y: v.shape.scale_y,
        tilt: v.shape.tilt,
    }
}

fn event_out(e: DeskEvent) -> MPDeskEventOut {
    let (kind, cat, arg) = match e {
        DeskEvent::Petted(p) => (MP_DESK_OUT_PETTED, cat_bits(p), 0),
        DeskEvent::Purr(p) => (MP_DESK_OUT_PURR, cat_bits(p), 0),
        DeskEvent::Found(p) => (MP_DESK_OUT_FOUND, cat_bits(p), 0),
        DeskEvent::Duet => (MP_DESK_OUT_DUET, 0, 0),
        DeskEvent::DropAccepted { cat, edge } => (MP_DESK_OUT_DROP, cat_bits(cat), u32::from(edge)),
        DeskEvent::Moment => (MP_DESK_OUT_MOMENT, 0, 0),
        DeskEvent::Hello => (MP_DESK_OUT_HELLO, 0, 0),
        DeskEvent::Step => (MP_DESK_OUT_STEP, 0, 0),
        DeskEvent::Home(p) => (MP_DESK_OUT_HOME, cat_bits(p), 0),
        DeskEvent::Glass(p) => (MP_DESK_OUT_GLASS, cat_bits(p), 0),
        DeskEvent::Roof(p) => (MP_DESK_OUT_ROOF, cat_bits(p), 0),
        DeskEvent::Rode(p) => (MP_DESK_OUT_RODE, cat_bits(p), 0),
    };
    MPDeskEventOut { kind, cat, arg, reserved: 0 }
}

/// Borrows `count` items; NULL with a zero count is empty, NULL with a count is `None`.
///
/// # Safety
/// `ptr` must be NULL or aligned and valid for reads of `count` items for `'a`.
#[allow(unsafe_code)]
unsafe fn items<'a, T>(ptr: *const T, count: usize) -> Option<&'a [T]> {
    if count == 0 {
        return Some(&[]);
    }
    if ptr.is_null() {
        return None;
    }
    // SAFETY: non-null, aligned and readable for `count` items per the contract.
    Some(unsafe { std::slice::from_raw_parts(ptr, count) })
}

/// Creates a desk. Both cats start at home in the candidate window; bring
/// them out with `MP_DESK_EV_OUT`. `settings` NULL means the defaults (clay
/// cats, medium size, everything on, seat 乙); `seed` drives every choice.
/// Returns NULL for an invalid `settings` (unknown mode or typing value).
///
/// # Safety
/// `settings` NULL or valid for one `MPDeskSettings`.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_desk_create(settings_in: *const MPDeskSettings, seed: u32) -> *mut MPDesk {
    // SAFETY: NULL or valid per the contract.
    let s = match unsafe { settings_in.as_ref() } {
        None => Settings::default(),
        Some(s) => match settings(s) {
            Some(s) => s,
            None => return std::ptr::null_mut(),
        },
    };
    match catch_unwind(|| Desk::new(s, seed)) {
        Ok(desk) => Box::into_raw(Box::new(MPDesk { desk })),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Frees a desk.
///
/// # Safety
/// `desk` NULL or a live handle, freed at most once.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_desk_free(desk: *mut MPDesk) {
    if !desk.is_null() {
        // SAFETY: a live Box allocation from `mp_desk_create`, freed once.
        drop(unsafe { Box::from_raw(desk) });
    }
}

/// Mode, Reduce Motion, typing seat, skin art, size: takes effect from the
/// next step. Returns `MP_DESK_OK`, `MP_DESK_E_NULL` or `MP_DESK_E_ARG`
/// (nothing changed).
///
/// # Safety
/// `desk` NULL or live and not aliased; `clock_in` and `settings_in` NULL or valid.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_desk_set_settings(desk: *mut MPDesk, clock_in: *const MPPetsClock, settings_in: *const MPDeskSettings) -> i32 {
    // SAFETY: NULL or a unique live handle per the contract.
    let Some(d) = (unsafe { desk.as_mut() }) else { return MP_DESK_E_NULL };
    // SAFETY: NULL or valid per the contract.
    let (Some(c), Some(s)) = (unsafe { clock_in.as_ref() }, unsafe { settings_in.as_ref() }) else { return MP_DESK_E_NULL };
    let Some(s) = settings(s) else { return MP_DESK_E_ARG };
    let c = clock(c);
    match catch_unwind(AssertUnwindSafe(|| d.desk.set_settings(c, s))) {
        Ok(()) => MP_DESK_OK,
        Err(_) => MP_DESK_E_PANIC,
    }
}

/// Adopts today's shared limits (spontaneous moments, duets, greeting) from
/// the ledger: `data` is the persisted pet state, `MP_PETS_STATE_BYTES`
/// bytes as written by `mp_pets_to_bytes`. Returns `MP_DESK_OK`,
/// `MP_DESK_E_NULL` or `MP_DESK_E_DATA` (damaged or wrong-length data).
///
/// # Safety
/// `desk` NULL or live and not aliased; `data` NULL or readable for `size` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_desk_adopt(desk: *mut MPDesk, data: *const u8, size: usize) -> i32 {
    // SAFETY: NULL or a unique live handle per the contract.
    let Some(d) = (unsafe { desk.as_mut() }) else { return MP_DESK_E_NULL };
    if data.is_null() {
        return MP_DESK_E_NULL;
    }
    // SAFETY: non-null and readable for `size` bytes per the contract.
    let input = unsafe { crate::pets::bytes(data, size) };
    let Ok(Ok(state)) = catch_unwind(|| PetState::from_bytes(input)) else { return MP_DESK_E_DATA };
    match catch_unwind(AssertUnwindSafe(|| d.desk.adopt(&state.daily))) {
        Ok(()) => MP_DESK_OK,
        Err(_) => MP_DESK_E_PANIC,
    }
}

/// One update: applies the world (with `MP_DESK_WORLD_SET`), the pulses, then
/// the events in order, runs the core at `clock_in`, and fills `*out` with
/// both cats' poses, the schedule, the user state and the events taken.
///
/// `input` NULL means no input (just run). The call validates everything
/// first and returns an error without changing the desk when `struct_size`
/// or `out_size` is smaller than this version's structs (`MP_DESK_E_SIZE`) or
/// when a count is over its limit, an array is NULL with a count, or an enum
/// value is unknown (`MP_DESK_E_ARG`); `*out` is written only on `MP_DESK_OK`.
/// A pulse that fails to decode is skipped and counted, not an error. A
/// larger `out_size` is accepted and the extra bytes are left alone.
///
/// # Safety
/// `desk` NULL or live and not aliased; `clock_in` valid; `input` NULL or
/// valid with every array valid for its count and `events_out` writable for
/// `events_out_capacity` entries; `out` writable for `out_size` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_desk_step(
    desk: *mut MPDesk,
    clock_in: *const MPPetsClock,
    input: *const MPDeskInput,
    out: *mut MPDeskOutput,
    out_size: usize,
) -> i32 {
    // SAFETY: NULL or a unique live handle per the contract.
    let Some(d) = (unsafe { desk.as_mut() }) else { return MP_DESK_E_NULL };
    // SAFETY: NULL or valid per the contract.
    let Some(c) = (unsafe { clock_in.as_ref() }) else { return MP_DESK_E_NULL };
    if out.is_null() {
        return MP_DESK_E_NULL;
    }
    if out_size < MP_DESK_OUTPUT_BYTES {
        return MP_DESK_E_SIZE;
    }
    let c = clock(c);
    // SAFETY: NULL or valid per the contract.
    let input = unsafe { input.as_ref() };
    let mut world = None;
    let mut pulses: &[MPDeskPulse] = &[];
    let mut events: &[MPDeskEvent] = &[];
    if let Some(i) = input {
        if i.struct_size < MP_DESK_INPUT_BYTES {
            return MP_DESK_E_SIZE;
        }
        if i.ground_count > MP_DESK_MAX_GROUNDS
            || i.side_count > MP_DESK_MAX_SIDES
            || i.pulse_count > MP_DESK_MAX_PULSES
            || i.event_count > MP_DESK_MAX_EVENTS
        {
            return MP_DESK_E_ARG;
        }
        // SAFETY: arrays valid for their counts per the contract (NULL only with a zero count).
        let (Some(g), Some(s), Some(p), Some(e)) = (
            unsafe { items(i.grounds, i.ground_count) },
            unsafe { items(i.sides, i.side_count) },
            unsafe { items(i.pulses, i.pulse_count) },
            unsafe { items(i.events, i.event_count) },
        ) else {
            return MP_DESK_E_ARG;
        };
        pulses = p;
        events = e;
        if i.flags & MP_DESK_WORLD_SET != 0 {
            let mut grounds = Vec::with_capacity(g.len());
            for x in g {
                let Some(kind) = ground_kind(x.kind) else { return MP_DESK_E_ARG };
                grounds.push(Ground {
                    id: x.id,
                    kind,
                    x0: x.x0,
                    x1: x.x1,
                    y: x.y,
                    ox: x.ox,
                    behind: x.flags & MP_DESK_GROUND_BEHIND != 0,
                    peek_only: x.flags & MP_DESK_GROUND_PEEK_ONLY != 0,
                    owner: x.owner,
                });
            }
            world = Some(World {
                grounds,
                sides: s
                    .iter()
                    .map(|x| Side { dir: x.dir.clamp(-1, 1) as i8, ground: x.ground, stand_x: x.stand_x })
                    .collect(),
                doors: Doors { out_x: i.doors.out_x, out_y: i.doors.out_y, out_vy: i.doors.out_vy, home_x: i.doors.home_x },
                walls: Walls { x0: i.walls.x0, x1: i.walls.x1, top: i.walls.top, bottom: i.walls.bottom },
            });
        }
        for e in events {
            let ok = match e.kind {
                MP_DESK_EV_POINTER | MP_DESK_EV_SEAT_TAP | MP_DESK_EV_HIDDEN | MP_DESK_EV_IDLE => true,
                MP_DESK_EV_PRESS | MP_DESK_EV_DRAG | MP_DESK_EV_RELEASE | MP_DESK_EV_PET | MP_DESK_EV_NOTICE | MP_DESK_EV_CARD
                | MP_DESK_EV_OUT => pet(e.cat).is_some(),
                _ => false,
            };
            if !ok {
                return MP_DESK_E_ARG;
            }
        }
    }
    let mut rejected = 0u32;
    let run = catch_unwind(AssertUnwindSafe(|| {
        if let Some(w) = world {
            d.desk.set_world(c, w);
        }
        for p in pulses {
            match Pulse::from_bytes(&p.bytes) {
                Ok(pulse) => d.desk.pulse(c, &pulse, p.caret_owner),
                Err(_) => rejected += 1,
            }
        }
        for e in events {
            let cat = pet(e.cat);
            match (e.kind, cat) {
                (MP_DESK_EV_POINTER, _) => d.desk.pointer(c, e.x, e.y, e.arg != 0),
                (MP_DESK_EV_PRESS, Some(p)) => d.desk.press(c, p, e.x, e.y),
                (MP_DESK_EV_DRAG, Some(p)) => d.desk.drag(c, p, e.x, e.y),
                (MP_DESK_EV_RELEASE, Some(p)) => d.desk.release(c, p),
                (MP_DESK_EV_PET, Some(p)) => d.desk.pet(c, p),
                (MP_DESK_EV_SEAT_TAP, _) => {
                    d.desk.seat_tap(c, e.x, e.y);
                }
                (MP_DESK_EV_NOTICE, Some(p)) => d.desk.notice(c, p, e.x),
                (MP_DESK_EV_CARD, Some(p)) => d.desk.card(c, p),
                (MP_DESK_EV_OUT, Some(p)) => d.desk.set_out(c, p, e.arg != 0),
                (MP_DESK_EV_HIDDEN, _) => d.desk.set_hidden(c, e.arg != 0),
                (MP_DESK_EV_IDLE, _) => d.desk.input_idle(c, u64::from(e.arg)),
                _ => {}
            }
        }
        d.desk.update(c);
        (d.desk.schedule(), d.desk.take_events())
    }));
    let Ok((schedule, taken)) = run else { return MP_DESK_E_PANIC };
    let mut o = MPDeskOutput {
        cats: [cat_view(&d.desk, Pet::Mimimo), cat_view(&d.desk, Pet::Momo)],
        wake_at_ms: schedule.wake_at.unwrap_or(0),
        tier: match schedule.tier {
            Tier::Off => MP_DESK_TIER_OFF,
            Tier::Drowsy => MP_DESK_TIER_DROWSY,
            Tier::Awake => MP_DESK_TIER_AWAKE,
        },
        flags: 0,
        user_state: match d.desk.user_state() {
            UserState::Typing => MP_DESK_USER_TYPING,
            UserState::Pointing => MP_DESK_USER_POINTING,
            UserState::Present => MP_DESK_USER_PRESENT,
            UserState::Away => MP_DESK_USER_AWAY,
        },
        locomotion: [Pet::Mimimo, Pet::Momo].map(|p| match d.desk.locomotion(p) {
            Locomotion::Walk => MP_DESK_LOCO_WALK,
            Locomotion::Hop => MP_DESK_LOCO_HOP,
        }),
        reserved: [0; 2],
        event_count: 0,
        events_dropped: 0,
        pulses_rejected: rejected,
        reserved2: 0,
    };
    for (on, bit) in [(schedule.frames, MP_DESK_OUT_FRAMES), (schedule.wake_at.is_some(), MP_DESK_OUT_HAS_WAKE), (d.desk.hidden(), MP_DESK_OUT_IS_HIDDEN)] {
        if on {
            o.flags |= bit;
        }
    }
    let (buf, cap) = input.map_or((std::ptr::null_mut(), 0), |i| (i.events_out, i.events_out_capacity));
    for (n, e) in taken.into_iter().enumerate() {
        if !buf.is_null() && n < cap {
            // SAFETY: `n` < `cap`, so the offset stays inside the caller's buffer.
            let slot = unsafe { buf.add(n) };
            // SAFETY: `slot` is writable per the contract.
            unsafe { slot.write(event_out(e)) };
            o.event_count += 1;
        } else {
            o.events_dropped += 1;
        }
    }
    // SAFETY: `out` is non-null and writable for at least `MP_DESK_OUTPUT_BYTES` ≥ size_of::<MPDeskOutput>().
    unsafe { out.write(o) };
    MP_DESK_OK
}

/// The `name()` of an enum value as the core spells it (static NUL-terminated
/// UTF-8), for logs and for checking the tables of the header: `group` is
/// `MP_DESK_GROUP_*`. NULL for an out-of-range value; `react` 0 is `"none"`.
#[no_mangle]
#[allow(unsafe_code)]
pub extern "C" fn mp_desk_enum_name(group: u32, value: u32) -> *const std::ffi::c_char {
    macro_rules! name {
        ($all:expr) => {
            $all.get(value as usize).map(|v| v.name())
        };
    }
    let n = match group {
        MP_DESK_GROUP_ACT => name!(ACTS),
        MP_DESK_GROUP_BODY => name!(BODIES),
        MP_DESK_GROUP_POSE => name!(POSES),
        MP_DESK_GROUP_FACE => name!(FACES),
        MP_DESK_GROUP_SEAT => name!(SEATS),
        MP_DESK_GROUP_REACT if value == 0 => Some("none"),
        MP_DESK_GROUP_REACT => REACTS.get(value as usize - 1).map(|v| v.name()),
        _ => None,
    };
    // Names are static ASCII; the NUL-terminated copies below are static too.
    match n {
        Some(s) => c_name(s),
        None => std::ptr::null(),
    }
}

/// Static NUL-terminated copy of a core name (interned once).
fn c_name(s: &'static str) -> *const std::ffi::c_char {
    use std::collections::BTreeMap;
    use std::ffi::CString;
    use std::sync::{Mutex, OnceLock};
    static CELL: OnceLock<Mutex<BTreeMap<&'static str, CString>>> = OnceLock::new();
    let Ok(mut map) = CELL.get_or_init(|| Mutex::new(BTreeMap::new())).lock() else { return std::ptr::null() };
    // CString heap data does not move when the map rebalances, and entries are never removed.
    map.entry(s).or_insert_with(|| CString::new(s).unwrap_or_default()).as_ptr()
}
