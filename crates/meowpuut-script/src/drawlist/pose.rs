//! `POSE 0x5F` and `RIG 0x60` (`docs/mew/MDL1.md` §3.9): motion a list describes and Core works out.
//!
//! A `POSE` moves and fades the scope it opens. What it follows (a key going down, a key held, a thing that changed
//! place since the last list, a piece of a puppet) is in its payload; the arithmetic is only here. A host keeps one
//! [`Scene`] per keyboard, tells it what happened, and asks before each frame for one [`PoseOut`] per `POSE` in list
//! order. It never reads a payload itself, so a new kind of motion needs no change on a phone.

use super::rope::{mul, Link, Rope};
use super::steps::{CountPose, Phase, StepPose};
use super::*;

/// What a `POSE` follows (`MDL1.md` §3.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PoseKind {
    Key = 0,
    Layer = 1,
    Change = 2,
    Part = 3,
    Knot = 4,
    Strand = 5,
    Pile = 6,
    /// 7 is free (`MDL1.md` §3.9).
    Step = 8,
    Count = 9,
}

/// What a [`LayerPose`] reads of its key's press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Driver {
    /// How far down the key is.
    Press = 0,
    /// The same, until the key counts as held; nothing after it.
    Tap = 1,
    /// The same, only once the key counts as held.
    Hold = 2,
    /// A second movement of its own: it starts `delay` after the touch, takes `enter`, and goes in `leave`.
    Lift = 3,
    /// No key: whether the bar offers words. `LayerPose::key` is the answer, 0 or 1, and the scene goes from one to
    /// the other.
    Typing = 4,
    /// How near the touches of all keys are to the pivot: the nearest one counts, gone in `leave` after it. No key's own.
    Near = 5,
}

impl Driver {
    pub const NAMES: &'static [&'static str] = &["press", "tap", "hold", "lift", "typing", "near"];

    pub fn from_u8(v: u8) -> Option<Self> {
        [Self::Press, Self::Tap, Self::Hold, Self::Lift, Self::Typing, Self::Near].get(usize::from(v)).copied()
    }

    /// The driver `draw.follow` calls by this name.
    pub(crate) fn named(name: &str) -> Option<Self> {
        Self::NAMES.iter().position(|n| *n == name).and_then(|i| Self::from_u8(i as u8))
    }
}

/// How a key goes down and comes back, and what it does to the keys beside it. Times in ms, lengths in pt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyFeel {
    pub attack: f32,
    /// The way back is `exp(-t / fall) * cos(t / wave)`.
    pub fall: f32,
    pub wave: f32,
    /// How long the key stays down after the finger is gone.
    pub latch: f32,
    /// From here on the key counts as held.
    pub hold: f32,
    /// The push a neighbour gets along the line between the two centres.
    pub push: (f32, f32),
    /// How much larger a neighbour gets (a share of its size).
    pub swell: f32,
    /// The push is whole up to `reach` from centre to centre and falls by `1/e` every `falloff` after it.
    pub reach: f32,
    pub falloff: f32,
    /// What lies between two caps that still count as neighbours.
    pub margin: f32,
    pub hold_gain: f32,
    /// Added to the push along x, for a key that gives to one side.
    pub lean: f32,
    /// Above 0 the push comes from the finger, kept this far inside the key's ends.
    pub finger: f32,
    /// While held, the press weakens by up to `pulse` and back every `pulse_ms` from each repeat.
    pub pulse: f32,
    pub pulse_ms: f32,
    /// The key narrows by this share toward its left edge.
    pub squash: f32,
}

impl Default for KeyFeel {
    /// A press that only goes down and comes back.
    fn default() -> Self {
        Self {
            attack: 55.0,
            fall: 60.0,
            wave: 1e6,
            latch: 0.0,
            hold: 420.0,
            push: (0.0, 0.0),
            swell: 0.0,
            reach: 40.0,
            falloff: 34.0,
            margin: 12.0,
            hold_gain: 1.0,
            lean: 0.0,
            finger: 0.0,
            pulse: 0.0,
            pulse_ms: 90.0,
            squash: 0.0,
        }
    }
}

impl KeyFeel {
    const FLOATS: usize = 17;

    fn floats(&self) -> [f32; Self::FLOATS] {
        [
            self.attack, self.fall, self.wave, self.latch, self.hold, self.push.0, self.push.1, self.swell, self.reach,
            self.falloff, self.margin, self.hold_gain, self.lean, self.finger, self.pulse, self.pulse_ms, self.squash,
        ]
    }

    fn from_floats(f: &[f32]) -> Self {
        Self {
            attack: f[0],
            fall: f[1],
            wave: f[2],
            latch: f[3],
            hold: f[4],
            push: (f[5], f[6]),
            swell: f[7],
            reach: f[8],
            falloff: f[9],
            margin: f[10],
            hold_gain: f[11],
            lean: f[12],
            finger: f[13],
            pulse: f[14],
            pulse_ms: f[15],
            squash: f[16],
        }
    }

    /// It is down and back at once (`touch: in 1ms out 1ms`).
    fn jumps(&self) -> bool {
        self.attack <= 1.0 && self.fall <= 1.0 && self.latch == 0.0
    }

    /// The same press with nothing in it that shows a neighbour where the finger is.
    #[must_use]
    pub fn alone(self) -> Self {
        Self { push: (0.0, 0.0), swell: 0.0, lean: 0.0, ..self }
    }
}

/// The whole of one key: its scope is pushed and swells as the keys beside it go down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyPose {
    pub key: u16,
    pub rect: [f32; 4],
    pub feel: KeyFeel,
}

/// One layer of a key, between its look at rest and its look when the driver is at 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerPose {
    pub key: u16,
    pub driver: Driver,
    pub alpha: (f32, f32),
    pub from: (f32, f32),
    pub to: (f32, f32),
    /// Extra size per unit the key springs past its rest.
    pub over: (f32, f32),
    pub shift: (f32, f32),
    pub pivot: (f32, f32),
    /// The layer's pivot follows the finger along x between these; an empty range keeps it in place. A [`Driver::Near`]
    /// layer stays in place: its second number is how far a touch shines (there it is `1/e` as strong), in pt.
    pub finger: (f32, f32),
    pub delay: f32,
    pub enter: f32,
    pub leave: f32,
    /// Radians about the pivot, at rest and down.
    pub turn: (f32, f32),
    /// The layer turns about the end of this range of x that is further from the finger, so the finger's end comes up:
    /// `turn` is for the right end and is mirrored for the left. An empty range turns about the pivot.
    pub hinge: (f32, f32),
    /// 1 = the front of something that turns over as the driver goes to 1, -1 = its back, 0 = it does not turn over.
    pub flip: f32,
}

impl LayerPose {
    const FLOATS: usize = 22;

    pub fn new(key: u16, driver: Driver, pivot: (f32, f32)) -> Self {
        Self {
            key,
            driver,
            alpha: (1.0, 1.0),
            from: (1.0, 1.0),
            to: (1.0, 1.0),
            over: (0.0, 0.0),
            shift: (0.0, 0.0),
            pivot,
            finger: (0.0, -1.0),
            delay: 270.0,
            enter: 130.0,
            leave: 120.0,
            turn: (0.0, 0.0),
            hinge: (0.0, -1.0),
            flip: 0.0,
        }
    }

    fn floats(&self) -> [f32; Self::FLOATS] {
        [
            self.alpha.0, self.alpha.1, self.from.0, self.from.1, self.to.0, self.to.1, self.over.0, self.over.1,
            self.shift.0, self.shift.1, self.pivot.0, self.pivot.1, self.finger.0, self.finger.1, self.delay, self.enter, self.leave,
            self.turn.0, self.turn.1, self.hinge.0, self.hinge.1, self.flip,
        ]
    }
}

/// Something a new list may put elsewhere, or fill anew: it goes from where `slot` was to where it is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChangePose {
    pub slot: u16,
    /// What it holds: another value starts the change, and the fade from `alpha_from`.
    pub hash: u32,
    pub centre: (f32, f32),
    /// 0 = only the fade.
    pub w: f32,
    pub ms: f32,
    /// On the way it is longer by `stretch` and thinner by `squash`.
    pub stretch: f32,
    pub squash: f32,
    pub alpha_from: f32,
    /// Where nothing was before, it is laid down: its size and its turn when it appears.
    pub laid: (f32, f32),
}

/// One piece of a puppet: which of its rig's channels turn it, lift it and stretch it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartPose {
    /// Which `RIG` of the list it belongs to, from 0.
    pub rig: u8,
    /// Channel numbers, [`PartPose::NONE`] for none.
    pub turn: u8,
    pub rise: u8,
    pub swell: u8,
    /// The piece shows only while the rig's state is this one.
    pub state: u8,
    pub pivot: (f32, f32),
    /// Radians, pt and share of the height for one unit of each channel.
    pub turn_by: f32,
    pub rise_by: f32,
    pub swell_by: f32,
    /// `(channel, by)`: pt to the right and share of the width for one unit.
    pub slide: (u8, f32),
    pub widen: (u8, f32),
    /// `(channel, from, until)`: the piece shows only while the channel is in this range. Two drawings of one body, each
    /// with its half of the range, change places at one moment.
    pub within: (u8, f32, f32),
}

/// One of the things that pile up as words are chosen: it falls into place with the `nth` one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PilePose {
    /// From 1 to [`PILE_MAX`]; 0 never shows.
    pub nth: u8,
    pub pivot: (f32, f32),
    /// Where it starts, seen from its place, and its turn at the start and in its place.
    pub shift: (f32, f32),
    pub turn: (f32, f32),
    pub delay: f32,
    pub enter: f32,
}

/// The most a scene counts. It says how often a word was chosen since the last new line, so it is kept small, only in
/// memory, and out of reach of imported themes (`meowpuut-theme-import`).
pub const PILE_MAX: usize = 5;

impl PartPose {
    pub const NONE: u8 = u8::MAX;

    /// A piece of puppet `rig` that follows nothing yet.
    pub fn new(rig: u8, pivot: (f32, f32)) -> Self {
        let none = Self::NONE;
        Self {
            rig,
            turn: none,
            rise: none,
            swell: none,
            state: none,
            pivot,
            turn_by: 0.0,
            rise_by: 0.0,
            swell_by: 0.0,
            slide: (none, 0.0),
            widen: (none, 0.0),
            within: (none, 0.0, 0.0),
        }
    }

    /// The second half of the payload, which a piece without any of these goes without.
    fn more(&self) -> Option<([u8; 4], [f32; 4])> {
        let (heads, nums) = ([self.slide.0, self.widen.0, self.within.0, 0], [self.slide.1, self.widen.1, self.within.1, self.within.2]);
        heads[..3].iter().any(|&c| c != Self::NONE).then_some((heads, nums))
    }
}

/// Where one end of a rope is tied: a point of the scope it is in, wherever that scope goes. It moves nothing itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KnotPose {
    pub rope: u8,
    /// 0 or 1.
    pub end: u8,
    pub at: (f32, f32),
}

/// Piece `piece` of `of` along a rope: the scope's line from (0, 0) to (1, 0) lies on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrandPose {
    pub rope: u8,
    pub piece: u8,
    pub of: u8,
    /// How long the rope is, and the height it lies down on, in the strand's scope (pt).
    pub slack: f32,
    pub floor: f32,
    /// How hard it is pulled down (pt/s²), and how long until half of a swing is gone (ms).
    pub weight: f32,
    pub swing: f32,
    /// `(rig, channel)`: at 1 the rope has no slack left.
    pub pull: (u8, u8),
}

impl StrandPose {
    /// A ribbon, not a chain.
    pub const WEIGHT: f32 = 420.0;
    pub const SWING: f32 = 125.0;
}

/// The affine `[a, b, c, d, tx, ty]` and the opacity a `POSE` gives its scope now.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct PoseOut {
    pub m: [f32; 6],
    pub alpha: f32,
}

impl PoseOut {
    pub const REST: Self = Self { m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], alpha: 1.0 };

    /// Scaled by `s` and turned by `a` about `p`, then moved by `d`.
    fn about(p: (f32, f32), s: (f32, f32), a: f32, d: (f32, f32), alpha: f32) -> Self {
        let (sn, cs) = a.sin_cos();
        let m = [cs * s.0, sn * s.0, -sn * s.1, cs * s.1];
        Self { m: [m[0], m[1], m[2], m[3], p.0 + d.0 - m[0] * p.0 - m[2] * p.1, p.1 + d.1 - m[1] * p.0 - m[3] * p.1], alpha }
    }
}

// ---- the rig ---------------------------------------------------------------------------------------------------

/// Movement channels of a rig; the state (which eyes it has) is apart from them.
pub const RIG_CHANNELS: usize = 12;
/// The track of a clip that sets the state.
const STATE_TRACK: u8 = RIG_CHANNELS as u8;
/// A clip asked for again goes on until this share of it has been played, so quick typing never makes it jump back.
const REPLAY_AFTER: f32 = 0.6;

/// How the puppet is when nothing plays.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moment {
    pub state: u8,
    pub at: [f32; RIG_CHANNELS],
}

/// One channel of a clip: `(ms, value)` with smoothstep between; on the state track a value below 0 gives it back. On a
/// spring's channel each value is a push at that moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub channel: u8,
    pub keys: Vec<(u16, f32)>,
}

/// What a clip does when it is asked for while it plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Replay {
    /// It goes on until [`REPLAY_AFTER`] of it has been played.
    #[default]
    Late = 0,
    /// It starts over.
    Always = 1,
    /// It plays to its end.
    Never = 2,
}

impl Replay {
    fn from_u8(v: u8) -> Option<Self> {
        [Self::Late, Self::Always, Self::Never].get(usize::from(v)).copied()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    pub ms: u16,
    pub replay: Replay,
    pub tracks: Vec<Track>,
}

/// When a rule of the rig acts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RigOn {
    Never = 0,
    Key = 1,
    Pick = 2,
    Delete = 3,
    /// Nothing happened for `a` ms, in moment `when`; `clip` plays as it goes to the next.
    Quiet = 4,
    /// Every `a..b` ms, in moment `when`: `clip` with chance `p`, else `alt`.
    Every = 5,
    /// `clip`, `times` times over after everything that happens.
    Settle = 6,
    /// The bar shows words where it had none.
    Words = 7,
}

impl RigOn {
    fn from_u8(v: u8) -> Option<Self> {
        [Self::Never, Self::Key, Self::Pick, Self::Delete, Self::Quiet, Self::Every, Self::Settle, Self::Words].get(usize::from(v)).copied()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    pub on: RigOn,
    pub when: u8,
    /// The moment it goes to, [`PartPose::NONE`] to stay.
    pub to: u8,
    pub clip: u8,
    /// On an event the clips take turns; on [`RigOn::Every`] it is the other choice.
    pub alt: u8,
    pub times: u8,
    /// On an event: going to `to` takes this long instead of `Rig::shift_ms`, when above 0.
    pub a: f32,
    pub b: f32,
    pub p: f32,
}

/// A channel with a weight on it: it falls back to its moment by `k` (1/s²), slowed by `c` (1/s), and what clips write
/// on it are pushes (units per second), not places. A push gives at least its own speed in its direction, so quick
/// typing never adds up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub channel: u8,
    pub k: f32,
    pub c: f32,
}

impl Spring {
    /// Where a weight at `x` with speed `v` is after `s` seconds; exact, so the frame rate does not change the swing.
    fn after(&self, (x, v): (f32, f32), s: f32) -> (f32, f32) {
        let half = self.c * 0.5;
        let w = (self.k - half * half).sqrt();
        let (sn, cs) = (w * s).sin_cos();
        let b = (v + half * x) / w;
        let fade = (-half * s).exp();
        (fade * (x * cs + b * sn), fade * (v * cs - (half * b + w * x) * sn))
    }

    /// How far it would still swing, in units of the channel.
    fn left(&self, (x, v): (f32, f32)) -> f32 {
        x.abs().max(v.abs() / self.k.sqrt())
    }
}

/// `RIG 0x60`: how one puppet rests and moves. The first moment is where it starts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rig {
    /// Going from one moment to the next takes this long, through state `via`.
    pub shift_ms: f32,
    pub via: u8,
    /// While a moment has this state no clip gives it another (eyes shut in sleep stay shut).
    pub shut: u8,
    pub moments: Vec<Moment>,
    pub clips: Vec<Clip>,
    pub rules: Vec<Rule>,
    pub springs: Vec<Spring>,
}

/// The puppets of one list, each with a `RIG` of its own.
pub const RIGS_MAX: usize = 8;
pub const RIG_MOMENTS_MAX: usize = 8;
pub const RIG_CLIPS_MAX: usize = 16;
pub const RIG_RULES_MAX: usize = 16;
const RIG_KEYS_MAX: usize = 16;

impl Rig {
    pub(super) fn encode(&self) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&self.shift_ms.to_le_bytes());
        b.extend_from_slice(&[self.via, self.moments.len() as u8, self.clips.len() as u8, self.rules.len() as u8]);
        b.extend_from_slice(&[self.shut, self.springs.len() as u8, 0, 0]);
        for m in &self.moments {
            b.extend_from_slice(&[m.state, 0, 0, 0]);
            m.at.iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
        }
        for s in &self.springs {
            b.extend_from_slice(&[s.channel, 0, 0, 0]);
            [s.k, s.c].iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
        }
        for r in &self.rules {
            b.extend_from_slice(&[r.on as u8, r.when, r.to, r.clip, r.alt, r.times, 0, 0]);
            [r.a, r.b, r.p].iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
        }
        for c in &self.clips {
            b.extend_from_slice(&c.ms.to_le_bytes());
            b.extend_from_slice(&[c.tracks.len() as u8, c.replay as u8]);
            for t in &c.tracks {
                b.extend_from_slice(&[t.channel, t.keys.len() as u8, 0, 0]);
                for &(ms, v) in &t.keys {
                    b.extend_from_slice(&ms.to_le_bytes());
                    b.extend_from_slice(&[0, 0]);
                    b.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
        b
    }

    /// Reads a `RIG` payload; `None` when anything in it is out of range (the list is then refused).
    pub fn parse(p: &[u8]) -> Option<Self> {
        let mut r = Reader { p, at: 0 };
        let shift_ms = r.num(1.0, 5000.0)?;
        let [via, moments, clips, rules] = r.bytes()?;
        let [shut, springs, ..] = r.bytes::<4>()?;
        let within = |n: u8, lo: usize, hi: usize| (lo..=hi).contains(&usize::from(n));
        if !within(moments, 1, RIG_MOMENTS_MAX) || !within(clips, 0, RIG_CLIPS_MAX) || !within(rules, 0, RIG_RULES_MAX) {
            return None;
        }
        let mut rig = Self { shift_ms, via, shut, ..Self::default() };
        for _ in 0..moments {
            let [state, ..] = r.bytes::<4>()?;
            let mut at = [0.0; RIG_CHANNELS];
            for v in &mut at {
                *v = r.num(-360.0, 360.0)?;
            }
            rig.moments.push(Moment { state, at });
        }
        for _ in 0..springs {
            let [channel, ..] = r.bytes::<4>()?;
            let s = Spring { channel, k: r.num(1.0, 1e4)?, c: r.num(0.5, 100.0)? };
            // Without friction it never rests, with too much it is no swing.
            if usize::from(channel) >= RIG_CHANNELS || s.c * s.c >= 3.9 * s.k || rig.springs.iter().any(|o| o.channel == channel) {
                return None;
            }
            rig.springs.push(s);
        }
        let clip_ok = |c: u8| c == PartPose::NONE || c < clips;
        for _ in 0..rules {
            let [on, when, to, clip, alt, times, ..] = r.bytes::<8>()?;
            let on = RigOn::from_u8(on)?;
            let (a, b, p) = (r.num(0.0, 3.6e6)?, r.num(0.0, 3.6e6)?, r.num(0.0, 1.0)?);
            let timed = matches!(on, RigOn::Quiet | RigOn::Every);
            // A clock rule that fires every frame would keep the display link running for good.
            if (timed && a < 100.0) || (to != PartPose::NONE && to >= moments) || !clip_ok(clip) || !clip_ok(alt) {
                return None;
            }
            rig.rules.push(Rule { on, when, to, clip, alt, times, a, b: b.max(a), p });
        }
        for _ in 0..clips {
            let [lo, hi, tracks, replay] = r.bytes()?;
            let ms = u16::from_le_bytes([lo, hi]);
            if ms == 0 || usize::from(tracks) > RIG_CHANNELS + 1 {
                return None;
            }
            let mut clip = Clip { ms, replay: Replay::from_u8(replay)?, tracks: Vec::with_capacity(usize::from(tracks)) };
            for _ in 0..tracks {
                let [channel, keys, ..] = r.bytes::<4>()?;
                if channel > STATE_TRACK || !within(keys, 1, RIG_KEYS_MAX) {
                    return None;
                }
                let mut track = Track { channel, keys: Vec::with_capacity(usize::from(keys)) };
                for _ in 0..keys {
                    let [lo, hi, ..] = r.bytes::<4>()?;
                    let t = u16::from_le_bytes([lo, hi]);
                    if t > ms || track.keys.last().map_or(t != 0, |k| t < k.0) {
                        return None;
                    }
                    track.keys.push((t, r.num(-360.0, 360.0)?));
                }
                clip.tracks.push(track);
            }
            rig.clips.push(clip);
        }
        (r.at == p.len()).then_some(rig)
    }
}

struct Reader<'a> {
    p: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let b = self.p.get(self.at..self.at + N)?.try_into().ok()?;
        self.at += N;
        Some(b)
    }

    fn num(&mut self, lo: f32, hi: f32) -> Option<f32> {
        let v = f32::from_le_bytes(self.bytes()?);
        (lo..=hi).contains(&v).then_some(v)
    }
}

// ---- writing and checking --------------------------------------------------------------------------------------

/// The most ropes a list may have.
pub const ROPES_MAX: usize = 4;
/// The most `POSE` scopes a list may have: every key with its layers, the bar and a puppet.
pub const POSES_MAX: usize = 1024;
/// The widest a pose's number may be; nothing on a keyboard is further away or slower.
const POSE_NUM_MAX: f32 = 1e7;

fn floats(p: &[u8]) -> Option<Vec<f32>> {
    p.chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .map(|v| (v.abs() <= POSE_NUM_MAX).then_some(v))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pose {
    Key(KeyPose),
    Layer(LayerPose),
    Change(ChangePose),
    Part(PartPose),
    Knot(KnotPose),
    Strand(StrandPose),
    Pile(PilePose),
    Step(StepPose),
    Count(CountPose),
}

impl Pose {
    /// Reads a `POSE` op; `None` when it is malformed (the list is then refused).
    pub fn parse(flags: u8, p: &[u8]) -> Option<Self> {
        if flags == PoseKind::Count as u8 {
            return CountPose::parse(p).map(Self::Count);
        }
        let head: [u8; 4] = p.get(..4)?.try_into().ok()?;
        let id = u16::from_le_bytes([head[0], head[1]]);
        // A hash stands where the others have their first number, and may read as none.
        if flags == PoseKind::Change as u8 {
            let (hash, f) = (p.get(4..8)?, floats(p.get(8..)?)?);
            let ok = head[2..] == [0, 0] && f.len() == 9;
            return ok.then(|| {
                Self::Change(ChangePose {
                    slot: id,
                    hash: u32::from_le_bytes([hash[0], hash[1], hash[2], hash[3]]),
                    centre: (f[0], f[1]),
                    w: f[2],
                    ms: f[3].max(1.0),
                    stretch: f[4],
                    squash: f[5],
                    alpha_from: f[6],
                    laid: (f[7], f[8]),
                })
            });
        }
        let f = floats(p.get(4..)?)?;
        match flags {
            0 if head[2..] == [0, 0] && f.len() == 4 + KeyFeel::FLOATS => {
                let feel = KeyFeel::from_floats(&f[4..]);
                let ok = [feel.attack, feel.fall, feel.wave, feel.reach, feel.falloff, feel.pulse_ms].iter().all(|&v| v >= 1.0);
                ok.then_some(Self::Key(KeyPose { key: id, rect: [f[0], f[1], f[2], f[3]], feel }))
            }
            1 if head[3] == 0 && f.len() == LayerPose::FLOATS => Some(Self::Layer(LayerPose {
                key: id,
                driver: Driver::from_u8(head[2])?,
                alpha: (f[0], f[1]),
                from: (f[2], f[3]),
                to: (f[4], f[5]),
                over: (f[6], f[7]),
                shift: (f[8], f[9]),
                pivot: (f[10], f[11]),
                finger: (f[12], f[13]),
                delay: f[14].max(0.0),
                enter: f[15].max(1.0),
                leave: f[16].max(1.0),
                turn: (f[17], f[18]),
                hinge: (f[19], f[20]),
                flip: f[21],
            })),
            // The number of its rig stands as a float, which holds it exactly.
            3 if f.len() == 6 || f.len() == 11 => {
                let ok = (0..RIGS_MAX).any(|r| f[5] == r as f32) && head[..3].iter().all(|&c| c == PartPose::NONE || usize::from(c) < RIG_CHANNELS);
                let mut piece = PartPose::new(f[5] as u8, (f[0], f[1]));
                if f.len() == 11 {
                    let more = p.get(28..32)?;
                    if more[3] != 0 || more[..3].iter().any(|&c| c != PartPose::NONE && usize::from(c) >= RIG_CHANNELS) {
                        return None;
                    }
                    (piece.slide, piece.widen, piece.within) = ((more[0], f[7]), (more[1], f[8]), (more[2], f[9], f[10]));
                }
                ok.then_some(Self::Part(PartPose {
                    turn: head[0],
                    rise: head[1],
                    swell: head[2],
                    state: head[3],
                    turn_by: f[2],
                    rise_by: f[3],
                    swell_by: f[4],
                    ..piece
                }))
            }
            6 if usize::from(head[0]) <= PILE_MAX && head[1..] == [0, 0, 0] && f.len() == 8 => Some(Self::Pile(PilePose {
                nth: head[0],
                pivot: (f[0], f[1]),
                shift: (f[2], f[3]),
                turn: (f[4], f[5]),
                delay: f[6].max(0.0),
                enter: f[7].max(1.0),
            })),
            4 if f.len() == 2 && usize::from(head[0]) < ROPES_MAX && head[1] < 2 && head[2..] == [0, 0] => {
                Some(Self::Knot(KnotPose { rope: head[0], end: head[1], at: (f[0], f[1]) }))
            }
            5 if f.len() == 5 => {
                let [rope, piece, of, _] = head;
                let pull = p.get(4..8)?;
                let pulls = usize::from(pull[0]) < RIGS_MAX && usize::from(pull[1]) < RIG_CHANNELS;
                let ok = usize::from(rope) < ROPES_MAX && piece < of && head[3] == 0 && f[1] >= 1.0 && pull[2..] == [0, 0];
                (ok && (pulls || pull[0] == PartPose::NONE)).then(|| {
                    let (weight, swing) = (f[3].clamp(0.0, 4000.0), f[4].clamp(10.0, 5000.0));
                    Self::Strand(StrandPose { rope, piece, of, slack: f[1], floor: f[2], weight, swing, pull: (pull[0], pull[1]) })
                })
            }
            8 if head[3] == 0 && f.len() == StepPose::FLOATS => Some(Self::Step(StepPose {
                key: id,
                phase: Phase::from_u8(head[2])?,
                at: (f[0], f[1]),
                shift: (f[2], f[3]),
                alpha: (f[4], f[5]),
            })),
            _ => None,
        }
    }

    pub(super) fn encode(&self) -> (u8, Vec<u8>) {
        let mut b = Vec::new();
        let mut put = |head: [u8; 4], nums: &[f32]| {
            b.extend_from_slice(&head);
            nums.iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
        };
        let kind = match self {
            Self::Key(k) => {
                let [lo, hi] = k.key.to_le_bytes();
                put([lo, hi, 0, 0], &k.rect);
                k.feel.floats().iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
                PoseKind::Key
            }
            Self::Layer(l) => {
                let [lo, hi] = l.key.to_le_bytes();
                put([lo, hi, l.driver as u8, 0], &l.floats());
                PoseKind::Layer
            }
            Self::Change(c) => {
                let [lo, hi] = c.slot.to_le_bytes();
                put([lo, hi, 0, 0], &[]);
                put(c.hash.to_le_bytes(), &[c.centre.0, c.centre.1, c.w, c.ms, c.stretch, c.squash, c.alpha_from, c.laid.0, c.laid.1]);
                PoseKind::Change
            }
            Self::Part(p) => {
                put([p.turn, p.rise, p.swell, p.state], &[p.pivot.0, p.pivot.1, p.turn_by, p.rise_by, p.swell_by, f32::from(p.rig)]);
                if let Some((heads, nums)) = p.more() {
                    put(heads, &nums);
                }
                PoseKind::Part
            }
            Self::Knot(k) => {
                put([k.rope, k.end, 0, 0], &[k.at.0, k.at.1]);
                PoseKind::Knot
            }
            Self::Strand(s) => {
                put([s.rope, s.piece, s.of, 0], &[]);
                put([s.pull.0, s.pull.1, 0, 0], &[s.slack, s.floor, s.weight, s.swing]);
                PoseKind::Strand
            }
            Self::Step(s) => {
                let [lo, hi] = s.key.to_le_bytes();
                put([lo, hi, s.phase as u8, 0], &s.floats());
                PoseKind::Step
            }
            Self::Count(c) => return (PoseKind::Count as u8, c.encode()),
            Self::Pile(c) => {
                put([c.nth, 0, 0, 0], &[c.pivot.0, c.pivot.1, c.shift.0, c.shift.1, c.turn.0, c.turn.1, c.delay, c.enter]);
                PoseKind::Pile
            }
        };
        (kind as u8, b)
    }
}

/// The front of something that turns over stays as it lies, and its back out of sight.
fn rested(l: LayerPose) -> LayerPose {
    if l.flip < 0.0 { LayerPose { alpha: (0.0, 0.0), flip: 0.0, ..l } } else { LayerPose { flip: 0.0, ..l } }
}

/// What [`sensitive::strip_hit_following`] makes of a `POSE` or `RIG`: nothing shows which key was near the finger or
/// that one was touched, apart from the pressed key's own face, as `ANIM_KEY` keeps it.
pub(super) fn hide_hits(opcode: u8, flags: u8, p: &mut [u8]) {
    if opcode == OP_RIG {
        if let Some(mut rig) = Rig::parse(p) {
            for r in &mut rig.rules {
                if matches!(r.on, RigOn::Key | RigOn::Pick | RigOn::Delete | RigOn::Words) {
                    r.on = RigOn::Never;
                }
            }
            p.copy_from_slice(&rig.encode());
        }
        return;
    }
    let quiet = match Pose::parse(flags, p) {
        Some(Pose::Key(k)) => Pose::Key(KeyPose { feel: k.feel.alone(), ..k }),
        Some(Pose::Layer(l)) if l.driver == Driver::Lift => Pose::Layer(LayerPose {
            alpha: (l.alpha.0, l.alpha.0),
            to: l.from,
            shift: (0.0, 0.0),
            turn: (l.turn.0, l.turn.0),
            hinge: (0.0, -1.0),
            ..rested(l)
        }),
        Some(Pose::Layer(l)) if l.driver == Driver::Near => Pose::Layer(LayerPose { alpha: (l.alpha.0, l.alpha.0), ..l }),
        // No finger to follow: the layer that marks where it is goes away with it.
        Some(Pose::Layer(l)) if l.finger.0 <= l.finger.1 => Pose::Layer(LayerPose { alpha: (0.0, 0.0), finger: (0.0, -1.0), ..l }),
        Some(Pose::Layer(l)) if l.hinge.0 <= l.hinge.1 => Pose::Layer(LayerPose { turn: (l.turn.0, l.turn.0), hinge: (0.0, -1.0), ..l }),
        Some(Pose::Pile(c)) => Pose::Pile(PilePose { nth: 0, ..c }),
        Some(Pose::Count(c)) => Pose::Count(c.still()),
        _ => return,
    };
    p.copy_from_slice(&quiet.encode().1);
}

// ---- the scene -------------------------------------------------------------------------------------------------

/// What a host tells a [`Scene`]; times are ms on the host's own clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SceneEvent {
    /// Key `key` is touched, the finger at `x` pt.
    Down { key: u16, x: f32 },
    /// The finger moved while on `key`.
    Move { key: u16, x: f32 },
    Up { key: u16 },
    /// Every finger is gone without a key being typed.
    Cancel,
    /// Something was deleted (each repeat of a held key is one).
    Delete,
    Pick,
    /// A line was ended: what piled up is swept away.
    NewLine,
    /// For a picture: the words are in place, not on their way in.
    Rest,
}

#[derive(Clone, Copy, Debug)]
struct Press {
    key: u16,
    down: f64,
    up: Option<f64>,
    x: f32,
    again: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    hash: u32,
    /// Where it was when the running change began, and where it goes.
    from: Option<(f32, f32)>,
    to: (f32, f32),
    since: f64,
    live: bool,
}

/// Whether the bar offers words, since when, and how long it had been the other way before.
#[derive(Clone, Copy, Debug)]
struct Typing {
    on: bool,
    since: f64,
    before: f32,
}

impl Typing {
    /// 0 while there is nothing to pick, 1 while there is; a change that is cut short goes on from where it was.
    fn depth(&self, l: &LayerPose, now: f64) -> f32 {
        let (here, there) = if self.on { (l.enter, l.leave) } else { (l.leave, l.enter) };
        let gone = lerp(1.0 - ease_out(self.before / there), 1.0, ease_out((now - self.since) as f32 / here));
        if self.on { gone } else { 1.0 - gone }
    }
}

struct Puppet {
    /// The payload `rig` was read from: the same bytes are the same puppet.
    bytes: Vec<u8>,
    rig: Rig,
    moment: usize,
    from: Moment,
    since: f32,
    /// How long the way to this moment takes.
    shift: f32,
    /// Place and speed of each of the rig's springs.
    swings: [(f32, f32); RIG_CHANNELS],
    /// `(clip, age)`, in the order they began.
    playing: Vec<(u8, f32)>,
    quiet: f32,
    settled: u8,
    /// One turn of the two clips of each rule.
    turns: [bool; RIG_RULES_MAX],
    /// How long each `Every` rule still waits.
    wait: [f32; RIG_RULES_MAX],
    seed: u32,
    last: f64,
}

/// The state behind a keyboard's poses: what is pressed, what changed, how the puppet is.
#[derive(Default)]
pub struct Scene {
    poses: Vec<Pose>,
    /// The key poses among `poses`, kept so that a frame allocates nothing.
    keys: Vec<KeyPose>,
    presses: Vec<Press>,
    slots: std::collections::BTreeMap<u16, Slot>,
    /// `None` while the list has nothing that follows it.
    typing: Option<Typing>,
    /// In the order of the list's rigs.
    puppets: Vec<Puppet>,
    /// How often a word was picked while lists that show it were loaded, and when last.
    picks: u32,
    picked: Option<f64>,
    ropes: Vec<Rope>,
    /// When each of the first [`PILE_MAX`] words since the last new line was chosen.
    pile: Vec<f64>,
    live: field::Live,
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A press is over when what is left of its spring moves nothing by a quarter of a pixel.
const SPRING_LIVES: f32 = 6.0;
/// A spring that would swing no further than this is over (units of its channel: pt or rad).
const SWING_OVER: f32 = 0.004;
/// The same place, less than this away: no stretch on the way (pt).
const MOVED: f32 = 8.0;
/// The `Change` slot of the bar's words.
pub const SLOT_WORDS: u16 = 0;

impl Press {
    fn age(&self, now: f64) -> f32 {
        (now - self.down) as f32
    }

    fn since_up(&self, now: f64) -> Option<f32> {
        self.up.map(|u| (now - u) as f32)
    }

    /// 1 pressed, 0 at rest, below 0 as it springs past.
    fn depth(&self, f: &KeyFeel, now: f64) -> f32 {
        let at = |t: f32| ease_out(t / f.attack);
        match self.up {
            None => at(self.age(now)),
            Some(up) => {
                let u = ((now - up) as f32 - f.latch).max(0.0);
                // A quick tap still goes down visibly: it counts as 30 ms longer than it was.
                at((up - self.down) as f32 + 30.0) * (-u / f.fall).exp() * (u / f.wave).cos()
            }
        }
    }

    /// How long it has been in `phase`.
    fn phase(&self, phase: Phase, now: f64) -> Option<f32> {
        match phase {
            Phase::Down => self.up.is_none().then(|| self.age(now)),
            Phase::Up => self.since_up(now),
            Phase::Again => self.again.filter(|_| self.up.is_none()).map(|at| (now - at) as f32),
        }
    }

    fn held(&self, f: &KeyFeel, now: f64) -> bool {
        self.up.is_none() && self.age(now) > f.hold
    }

    /// What is left of the press between two repeats of a held key.
    fn pulse(&self, f: &KeyFeel, now: f64) -> f32 {
        match self.again {
            Some(again) if f.pulse > 0.0 => 1.0 - f.pulse + f.pulse * ((now - again) as f32 / f.pulse_ms * core::f32::consts::TAU).cos(),
            _ => 1.0,
        }
    }

    fn lift(&self, l: &LayerPose, now: f64) -> f32 {
        match self.up {
            None => ease_out((self.age(now) - l.delay) / l.enter),
            Some(up) => ease_out(((up - self.down) as f32 - l.delay) / l.enter) * (1.0 - ease_out((now - up) as f32 / l.leave)),
        }
    }
}

impl Scene {
    /// A new list: its poses replace the last ones. A press, a change under way and the puppets go on when the new
    /// list still has what they belong to. The list must be validated.
    pub fn load(&mut self, list: &[u8], now: f64) {
        let keys_before = core::mem::take(&mut self.keys);
        self.poses.clear();
        let (mut rigs, mut page) = (0, None);
        // The way from the view to the scope being read, and how long it was at each `PUSH`.
        let (mut way, mut depths) = (Vec::new(), Vec::new());
        let (mut knots, mut strands) = (Vec::new(), Vec::<(StrandPose, Vec<Link>)>::new());
        let mut at = HEADER_LEN;
        while at + 4 <= list.len() {
            let size = usize::from(u16::from_le_bytes([list[at + 2], list[at + 3]])).max(4);
            let p = &list[at + 4..at + size];
            match list[at] {
                OP_FIELD => page = Some(p),
                OP_PUSH => depths.push(way.len()),
                OP_POP => way.truncate(depths.pop().unwrap_or(0)),
                OP_XFORM => way.extend(floats(p).and_then(|f| f.try_into().ok()).map(Link::Fixed)),
                OP_POSE => {
                    let Some(pose) = Pose::parse(list[at + 1], p) else { break };
                    match pose {
                        Pose::Knot(k) => knots.push((k, way.clone())),
                        Pose::Strand(s) if !strands.iter().any(|o| o.0.rope == s.rope) => strands.push((s, way.clone())),
                        _ => {}
                    }
                    way.push(Link::Pose(self.poses.len()));
                    self.poses.push(pose);
                }
                OP_RIG => {
                    if self.puppets.get(rigs).is_none_or(|q| q.bytes != p) {
                        self.puppets.truncate(rigs);
                        self.puppets.extend(Rig::parse(p).map(|r| Puppet::new(p, r, rigs, now)));
                    }
                    rigs += 1;
                }
                _ => {}
            }
            at += size;
        }
        self.puppets.truncate(rigs);
        let before = core::mem::take(&mut self.ropes);
        self.ropes.extend(strands.iter().map(|(s, home)| {
            let tied = knots.iter().filter(|(k, _): &&(KnotPose, _)| k.rope == s.rope).cloned().collect();
            Rope::new(*s, home, tied, before.iter().find(|b| b.strand.rope == s.rope), now)
        }));
        // Another page has other keys under the same numbers.
        let same = |a: &KeyPose, b: &KeyPose| a.key == b.key && a.rect == b.rect;
        self.keys.extend(self.poses.iter().filter_map(|p| if let Pose::Key(k) = p { Some(*k) } else { None }));
        let keys = &self.keys;
        self.presses.retain(|q| keys.iter().any(|k| k.key == q.key && keys_before.iter().any(|b| same(b, k))));
        let side = |at: usize| f32::from(u16::from_le_bytes([list[at], list[at + 1]])) / 8.0;
        self.live.load(page, (side(12), side(14)), now);
        if !self.poses.iter().any(|p| matches!(p, Pose::Count(_))) {
            (self.picks, self.picked) = (0, None);
        }
        if self.load_slots(now) {
            self.puppet_event(RigOn::Words, now);
        }
        let on = self.poses.iter().find_map(|p| if let Pose::Layer(l) = p { (l.driver == Driver::Typing).then_some(l.key != 0) } else { None });
        self.typing = on.map(|on| match self.typing {
            Some(t) if t.on == on => t,
            Some(t) => Typing { on, since: now, before: (now - t.since) as f32 },
            None => Typing { on, since: f64::NEG_INFINITY, before: f32::INFINITY },
        });
    }

    /// True when the words' slot is new: the bar had none.
    fn load_slots(&mut self, now: f64) -> bool {
        let had_words = self.slots.contains_key(&SLOT_WORDS);
        self.slots.values_mut().for_each(|s| s.live = false);
        for p in &self.poses {
            let Pose::Change(c) = p else { continue };
            let to = (c.centre.0, c.w);
            match self.slots.get_mut(&c.slot) {
                Some(s) => {
                    if s.hash != c.hash || s.to != to {
                        // A change that is cut short goes on from where it was seen last.
                        let u = ease_out((now - s.since) as f32 / c.ms);
                        let seen = s.from.map_or(s.to, |f| (lerp(f.0, s.to.0, u), lerp(f.1, s.to.1, u)));
                        *s = Slot { hash: c.hash, from: Some(seen), to, since: now, live: true };
                    }
                    s.live = true;
                }
                None => {
                    self.slots.insert(c.slot, Slot { hash: c.hash, from: None, to, since: now, live: true });
                }
            }
        }
        self.slots.retain(|_, s| s.live);
        !had_words && self.slots.contains_key(&SLOT_WORDS)
    }

    fn steps(&self, key: u16) -> impl Iterator<Item = &StepPose> {
        self.poses.iter().filter_map(move |p| if let Pose::Step(s) = p { Some(s).filter(|s| s.key == key) } else { None })
    }

    /// How long after the finger is gone the key's last step ends; `None` for a key without steps.
    fn steps_end(&self, key: u16) -> Option<f32> {
        self.steps(key).map(|s| if s.phase == Phase::Up && s.at.1 < StepPose::ON { s.at.1 } else { 0.0 }).reduce(f32::max)
    }

    pub fn tell(&mut self, event: SceneEvent, now: f64) {
        self.live.tell(event, now);
        match event {
            SceneEvent::Down { key, x } => {
                let struck = self.presses.iter().find(|q| q.key == key).and_then(|q| q.since_up(now));
                let again = struck.zip(self.steps_end(key)).filter(|(u, end)| u < end).map(|_| now);
                self.presses.retain(|q| q.key != key);
                self.presses.push(Press { key, down: now, up: None, x, again });
                // A key that repeats tells each time itself (`Delete`).
                if !self.keys.iter().any(|k| k.key == key && k.feel.pulse > 0.0) {
                    self.puppet_event(RigOn::Key, now);
                }
            }
            SceneEvent::Move { key, x } => {
                self.presses.iter_mut().filter(|q| q.key == key && q.up.is_none()).for_each(|q| q.x = x);
            }
            SceneEvent::Up { key } => {
                self.presses.iter_mut().filter(|q| q.key == key && q.up.is_none()).for_each(|q| q.up = Some(now));
            }
            SceneEvent::Cancel => self.presses.iter_mut().filter(|q| q.up.is_none()).for_each(|q| q.up = Some(now)),
            SceneEvent::Delete => {
                for q in &mut self.presses {
                    if self.keys.iter().any(|k| k.key == q.key && k.feel.pulse > 0.0 && q.held(&k.feel, now)) {
                        q.again = Some(now);
                    }
                }
                self.puppet_event(RigOn::Delete, now);
            }
            SceneEvent::Pick => {
                (self.picks, self.picked) = (self.picks.wrapping_add(1), Some(now));
                // A list that shows none, as in a password field, has none piled up either.
                if self.pile.len() < PILE_MAX && self.poses.iter().any(|p| matches!(p, Pose::Pile(c) if c.nth > 0)) {
                    self.pile.push(now);
                }
                self.puppet_event(RigOn::Pick, now);
            }
            SceneEvent::NewLine => self.pile.clear(),
            SceneEvent::Rest => self.slots.values_mut().for_each(|s| s.since = f64::NEG_INFINITY),
        }
    }

    /// Whether the bar offers words and something in the list goes by it: a puppet then does not count the quiet.
    fn words(&self) -> bool {
        self.typing.is_some_and(|t| t.on)
    }

    fn puppet_event(&mut self, on: RigOn, now: f64) {
        let words = self.words();
        for p in &mut self.puppets {
            p.advance(now, words);
            p.event(on);
        }
    }

    /// The poses of the list at `now`, in list order into `out`, and how long they stay as they are: 0 = draw the
    /// next frame too, `None` = until something is told.
    pub fn frame(&mut self, now: f64, out: &mut Vec<PoseOut>) -> Option<f32> {
        let words = self.words();
        self.puppets.iter_mut().for_each(|p| p.advance(now, words));
        let rigs: [Option<Moment>; RIGS_MAX] = core::array::from_fn(|i| self.puppets.get(i).map(Puppet::now));
        let keys = &self.keys;
        let feel = |key: u16| keys.iter().find(|k| k.key == key).map_or_else(KeyFeel::default, |k| k.feel);
        let longest_leave = self.poses.iter().fold(0.0f32, |m, p| match p {
            Pose::Layer(l) => m.max(l.leave),
            Pose::Step(s) if s.phase == Phase::Up && s.at.1 < StepPose::ON => m.max(s.at.1),
            _ => m,
        });
        self.presses.retain(|q| {
            let f = feel(q.key);
            q.since_up(now).is_none_or(|u| u < (f.latch + f.fall * SPRING_LIVES).max(longest_leave))
        });
        let ago = self.picked.map(|at| (now - at) as f32);
        out.clear();
        let mut wait = self.puppets.iter().map(|p| p.due(words)).fold(self.live.wait(now), f32::min);
        for q in &self.presses {
            wait = wait.min(self.press_due(q, &feel(q.key), now));
        }
        for pose in &self.poses {
            out.push(match pose {
                Pose::Key(k) => self.key(k, now),
                Pose::Layer(l) => {
                    if l.driver == Driver::Typing && self.typing.is_some_and(|t| (now - t.since) < f64::from(l.enter.max(l.leave))) {
                        wait = 0.0;
                    }
                    self.layer(l, &feel(l.key), now)
                }
                Pose::Change(c) => {
                    let s = self.slots.get(&c.slot).expect("load made every slot");
                    let t = (now - s.since) as f32 / c.ms;
                    if t < 1.0 && (s.from.is_some() || c.alpha_from < 1.0 || c.laid != (1.0, 0.0)) {
                        wait = 0.0;
                    }
                    change(c, s, t)
                }
                Pose::Pile(c) => {
                    let t = usize::from(c.nth).checked_sub(1).and_then(|i| self.pile.get(i)).map(|&at| (now - at) as f32);
                    if t.is_some_and(|t| t < c.delay + c.enter) {
                        wait = 0.0;
                    }
                    piled(c, t)
                }
                Pose::Part(p) => rigs[usize::from(p.rig)].as_ref().map_or(PoseOut::REST, |r| part(p, r)),
                Pose::Step(s) => s.out(self.presses.iter().find(|q| q.key == s.key).and_then(|q| q.phase(s.phase, now))),
                Pose::Count(c) => {
                    wait = wait.min(c.due(self.picks, ago));
                    c.out(self.picks, ago)
                }
                Pose::Knot(_) | Pose::Strand(_) => PoseOut::REST,
            });
        }
        for rope in &mut self.ropes {
            let (rig, channel) = rope.strand.pull;
            let pull = rigs.get(usize::from(rig)).copied().flatten().map_or(0.0, |r| r.at[usize::from(channel)]);
            if rope.advance(now, out, pull) {
                wait = 0.0;
            }
        }
        for (pose, out) in self.poses.iter().zip(out) {
            if let Pose::Strand(s) = pose {
                if let Some(rope) = self.ropes.iter().find(|r| r.strand.rope == s.rope) {
                    *out = rope.piece(s.piece, s.of);
                }
            }
        }
        wait.is_finite().then_some(wait)
    }

    /// What the deck shader reads at `now` besides the page: the presses, newest first (`hits`, then `hitKeys`), then
    /// `stir` (`LANGUAGE.md` §10.2). `None`: the list has no `FIELD`.
    pub fn live(&self, now: f64) -> Option<[f32; field::LIVE_FLOATS]> {
        self.live.read(now)
    }

    /// The page as the deck shader samples it: width, height, a number that changes with it, and 4 bytes a pixel (top
    /// row first, 1 px a pt). `None`: the list has no `FIELD`.
    pub fn picture(&self) -> Option<(usize, usize, u32, &[u8])> {
        self.live.picture()
    }

    /// How long the press looks the same.
    fn press_due(&self, q: &Press, f: &KeyFeel, now: f64) -> f32 {
        // A key of steps alone jumps: it is drawn when the next one comes, not in between.
        if f.jumps() && self.steps_end(q.key).is_some() {
            let step = self.steps(q.key).map(|s| s.due(q.phase(s.phase, now))).fold(f32::INFINITY, f32::min);
            let lift = self.poses.iter().filter_map(|p| if let Pose::Layer(l) = p { Some(l) } else { None });
            let lift = lift.filter(|l| l.key == q.key && l.driver == Driver::Lift).map(|l| match q.up {
                Some(up) if (now - up) as f32 <= l.leave && (up - q.down) as f32 > l.delay => 0.0,
                Some(_) => f32::INFINITY,
                None if q.age(now) <= l.delay => l.delay - q.age(now) + 1.0,
                None if q.age(now) < l.delay + l.enter => 0.0,
                None => f32::INFINITY,
            });
            let settle = if q.up.map_or(q.age(now), |u| (now - u) as f32) < SPRING_LIVES { 0.0 } else { f32::INFINITY };
            return lift.fold(step.min(settle), f32::min);
        }
        if q.up.is_some() {
            return 0.0;
        }
        let t = q.age(now);
        if t < f.attack || (q.again.is_some() && f.pulse > 0.0) {
            return 0.0;
        }
        let until = |at: f32| if t <= at { at - t + 1.0 } else { f32::INFINITY };
        let mut due = until(f.hold);
        for l in self.poses.iter().filter_map(|p| if let Pose::Layer(l) = p { Some(l) } else { None }) {
            if (l.key == q.key && l.driver == Driver::Lift) || l.driver == Driver::Near {
                due = due.min(if t > l.delay && t < l.delay + l.enter { 0.0 } else { until(l.delay) });
            }
        }
        due
    }

    fn key(&self, k: &KeyPose, now: f64) -> PoseOut {
        let [x, y, w, h] = k.rect;
        let (mut dx, mut dy, mut z, mut squash) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for q in &self.presses {
            let Some(src) = self.keys.iter().find(|s| s.key == q.key) else { continue };
            let f = &src.feel;
            let depth = q.depth(f, now);
            if q.key == k.key {
                squash += f.squash * depth.clamp(0.0, 1.0) * q.pulse(f, now);
                continue;
            }
            let [sx, sy, sw, sh] = src.rect;
            let (ax, ay) = (x + w * 0.5 - (sx + sw * 0.5), y + h * 0.5 - (sy + sh * 0.5));
            if (f.push == (0.0, 0.0) && f.swell == 0.0) || ax.abs() >= (w + sw) * 0.5 + f.margin || ay.abs() >= (h + sh) * 0.5 + f.margin {
                continue;
            }
            let ax = if f.finger > 0.0 && sw > 2.0 * f.finger { x + w * 0.5 - q.x.clamp(sx + f.finger, sx + sw - f.finger) } else { ax };
            let far = ax.hypot(ay).max(1.0);
            let force = depth * if q.held(f, now) { f.hold_gain } else { 1.0 } * (-(far - f.reach).max(0.0) / f.falloff).exp();
            dx += (ax / far * f.push.0 + f.lean) * force;
            dy += ay / far * f.push.1 * force;
            z += f.swell * force;
        }
        // A long key grows as many points as a short one, not as large a share.
        let wide = (k.feel.reach / w.max(1.0)).min(1.0);
        let grown = PoseOut::about((x + w * 0.5, y + h * 0.5), (1.0 + z * wide, 1.0 + z), 0.0, (dx, dy), 1.0);
        if squash == 0.0 {
            return grown;
        }
        let given = PoseOut::about((x, y), (1.0 - squash, 1.0), 0.0, (0.0, 0.0), 1.0);
        PoseOut { m: mul(grown.m, given.m), alpha: 1.0 }
    }

    /// How strongly the touches shine on a [`Driver::Near`] layer.
    fn near(&self, l: &LayerPose, now: f64) -> f32 {
        let shine = |q: &Press| {
            let k = self.keys.iter().find(|k| k.key == q.key).filter(|k| k.feel.pulse == 0.0)?;
            let [x, y, w, h] = k.rect;
            let far = (x + w * 0.5 - l.pivot.0).hypot(y + h * 0.5 - l.pivot.1);
            Some(q.lift(l, now) * (-far / l.finger.1.max(1.0)).exp())
        };
        self.presses.iter().filter_map(shine).fold(0.0, f32::max)
    }

    fn layer(&self, l: &LayerPose, f: &KeyFeel, now: f64) -> PoseOut {
        if l.driver == Driver::Near {
            return PoseOut { alpha: lerp(l.alpha.0, l.alpha.1, self.near(l, now)).clamp(0.0, 1.0), ..PoseOut::REST };
        }
        let typing = self.typing.filter(|_| l.driver == Driver::Typing);
        let q = self.presses.iter().find(|q| q.key == l.key && typing.is_none());
        let d = typing.map_or(0.0, |t| t.depth(l, now)) + q.map_or(0.0, |q| match l.driver {
            Driver::Lift => q.lift(l, now),
            Driver::Tap if q.held(f, now) => 0.0,
            Driver::Hold if !q.held(f, now) => 0.0,
            _ => q.depth(f, now),
        });
        let a = d.clamp(0.0, 1.0) * q.map_or(1.0, |q| if l.driver == Driver::Lift { 1.0 } else { q.pulse(f, now) });
        let past = (-d).max(0.0);
        let size = |from: f32, to: f32, over: f32| lerp(from, to, a) + over * past;
        let follow = match q {
            Some(q) if l.finger.0 <= l.finger.1 => q.x.clamp(l.finger.0, l.finger.1) - l.pivot.0,
            _ => 0.0,
        };
        let down = d.max(0.0);
        let (mut pivot, mut turn) = (l.pivot, lerp(l.turn.0, l.turn.1, a));
        if l.hinge.0 <= l.hinge.1 {
            let left = q.is_some_and(|q| q.x * 2.0 > l.hinge.0 + l.hinge.1);
            pivot.0 = if left { l.hinge.0 } else { l.hinge.1 };
            turn = if left { -turn } else { turn };
        }
        let (mut tall, mut alpha) = (size(l.from.1, l.to.1, l.over.1), lerp(l.alpha.0, l.alpha.1, a).clamp(0.0, 1.0));
        if l.flip != 0.0 {
            let facing = (core::f32::consts::PI * a).cos();
            tall *= facing.abs();
            if facing * l.flip <= 0.0 {
                alpha = 0.0;
            }
        }
        PoseOut::about(pivot, (size(l.from.0, l.to.0, l.over.0), tall), turn, (l.shift.0 * down + follow, l.shift.1 * down), alpha)
    }
}

fn change(c: &ChangePose, s: &Slot, t: f32) -> PoseOut {
    if t >= 1.0 {
        return PoseOut::REST;
    }
    let (u, alpha) = (ease_out(t), lerp(c.alpha_from, 1.0, ease_out(t)));
    let Some(from) = s.from.filter(|_| c.w > 0.0) else {
        let z = lerp(c.laid.0, 1.0, u);
        return PoseOut::about(c.centre, (z, z), c.laid.1 * (1.0 - u), (0.0, 0.0), alpha);
    };
    let way = if (from.0 - s.to.0).abs() > MOVED { (core::f32::consts::PI * t.clamp(0.0, 1.0)).sin() } else { 0.0 };
    let wide = lerp(from.1, s.to.1, u) / c.w;
    PoseOut::about(c.centre, (wide * (1.0 + c.stretch * way), 1.0 - c.squash * way), 0.0, (lerp(from.0, s.to.0, u) - s.to.0, 0.0), alpha)
}

/// `t`: ms since its word was chosen, `None` while it was not.
fn piled(c: &PilePose, t: Option<f32>) -> PoseOut {
    let u = t.map_or(0.0, |t| ((t - c.delay) / c.enter).clamp(0.0, 1.0));
    let left = 1.0 - ease_out(u);
    // It is there long before it lands.
    PoseOut::about(c.pivot, (1.0, 1.0), lerp(c.turn.1, c.turn.0, left), (c.shift.0 * left, c.shift.1 * left), (u * 4.0).min(1.0))
}

fn part(p: &PartPose, at: &Moment) -> PoseOut {
    let read = |c: u8| at.at.get(usize::from(c)).copied().unwrap_or(0.0);
    let within = p.within.0 == PartPose::NONE || (p.within.1..p.within.2).contains(&read(p.within.0));
    let shown = within && (p.state == PartPose::NONE || p.state == at.state);
    PoseOut::about(
        p.pivot,
        (1.0 + p.widen.1 * read(p.widen.0), 1.0 + p.swell_by * read(p.swell)),
        p.turn_by * read(p.turn),
        (p.slide.1 * read(p.slide.0), -p.rise_by * read(p.rise)),
        f32::from(u8::from(shown)),
    )
}

impl Puppet {
    /// `place`: which of the list's puppets it is, so that two with the same rules do not blink together.
    fn new(bytes: &[u8], rig: Rig, place: usize, now: f64) -> Self {
        let from = rig.moments[0];
        let mut p = Self {
            bytes: bytes.to_vec(),
            rig,
            moment: 0,
            from,
            since: f32::MAX,
            shift: 1.0,
            swings: [(0.0, 0.0); RIG_CHANNELS],
            playing: Vec::new(),
            quiet: 0.0,
            settled: 0,
            turns: [false; RIG_RULES_MAX],
            wait: [0.0; RIG_RULES_MAX],
            seed: 0x2545_F491 ^ (place as u32).wrapping_mul(0x9E37_79B9),
            last: now,
        };
        for i in 0..p.rig.rules.len() {
            p.wait[i] = p.pause(i);
        }
        p
    }

    /// xorshift32 in `0..1`: when a cat blinks need not be secret, and the same events give the same picture.
    fn chance(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    fn pause(&mut self, rule: usize) -> f32 {
        let r = self.rig.rules[rule];
        r.a + (r.b - r.a) * self.chance()
    }

    /// Whether it was somewhere else.
    fn go(&mut self, to: u8, ms: f32) -> bool {
        let to = usize::from(to);
        let goes = to < self.rig.moments.len() && to != self.moment;
        if goes {
            self.from = self.resting();
            self.moment = to;
            self.since = 0.0;
            self.shift = if ms > 0.0 { ms } else { self.rig.shift_ms };
        }
        goes
    }

    fn play(&mut self, clip: u8) {
        let Some(c) = self.rig.clips.get(usize::from(clip)) else { return };
        let again_at = match c.replay {
            Replay::Late => f32::from(c.ms) * REPLAY_AFTER,
            Replay::Always => -1.0,
            Replay::Never => f32::INFINITY,
        };
        if self.playing.iter().any(|p| p.0 == clip && p.1 <= again_at) {
            return;
        }
        self.playing.retain(|p| p.0 != clip);
        self.playing.push((clip, 0.0));
    }

    fn event(&mut self, on: RigOn) {
        // What it does when left alone starts over under the answer, if it is a clip that does.
        if self.rig.rules.iter().any(|r| r.on == on) {
            for i in 0..self.rig.rules.len() {
                let r = self.rig.rules[i];
                let always = self.rig.clips.get(usize::from(r.clip)).is_some_and(|c| c.replay == Replay::Always);
                if r.on == RigOn::Settle && always {
                    self.play(r.clip);
                }
            }
        }
        for i in 0..self.rig.rules.len() {
            let r = self.rig.rules[i];
            if r.on != on {
                continue;
            }
            (self.quiet, self.settled) = (0.0, 0);
            self.go(r.to, r.a);
            let alt = self.turns[i] && r.alt != PartPose::NONE;
            self.turns[i] = !self.turns[i];
            self.play(if alt { r.alt } else { r.clip });
        }
    }

    fn advance(&mut self, now: f64, words: bool) {
        let ms = (now - self.last).max(0.0) as f32;
        self.last = now;
        if !words {
            self.quiet += ms;
        }
        self.since += ms;
        self.swing(ms);
        let clips = &self.rig.clips;
        self.playing.retain_mut(|p| {
            p.1 += ms;
            p.1 < f32::from(clips[usize::from(p.0)].ms)
        });
        for i in 0..self.rig.rules.len() {
            let r = self.rig.rules[i];
            let here = usize::from(r.when) == self.moment;
            match r.on {
                RigOn::Quiet if here && self.quiet > r.a => {
                    if self.go(r.to, 0.0) {
                        self.play(r.clip);
                    }
                    self.settled = 0;
                }
                RigOn::Settle if self.settled < r.times && !self.playing.iter().any(|p| p.0 == r.clip) => {
                    self.settled += 1;
                    self.play(r.clip);
                }
                RigOn::Every => {
                    self.wait[i] -= ms;
                    if self.wait[i] < 0.0 {
                        self.wait[i] = self.pause(i);
                        // It waits while the puppet answers something.
                        let answering = self.rig.rules.iter().any(|o| {
                            matches!(o.on, RigOn::Key | RigOn::Pick | RigOn::Delete) && self.playing.iter().any(|p| p.0 == o.clip || p.0 == o.alt)
                        });
                        if here && !answering {
                            let clip = if self.chance() < r.p { r.clip } else { r.alt };
                            self.play(clip);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Moves the springs on by `ms`, with the pushes the clips give on the way.
    fn swing(&mut self, ms: f32) {
        for s in &self.rig.springs {
            let at = &mut self.swings[usize::from(s.channel)];
            for &(clip, age) in &self.playing {
                let clip = &self.rig.clips[usize::from(clip)];
                for &(_, push) in clip.tracks.iter().filter(|t| t.channel == s.channel).flat_map(|t| &t.keys).filter(|k| (age..age + ms).contains(&f32::from(k.0))) {
                    at.1 = if push < 0.0 { at.1.min(push) } else if push > 0.0 { at.1.max(push) } else { at.1 };
                }
            }
            *at = s.after(*at, ms * 1e-3);
            if s.left(*at) < SWING_OVER {
                *at = (0.0, 0.0);
            }
        }
    }

    /// Between moments, without what plays on top.
    fn resting(&self) -> Moment {
        let to = self.rig.moments[self.moment];
        let u = (self.since / self.shift).min(1.0);
        let state = if u >= 1.0 || self.from.state == to.state || u >= 0.7 {
            to.state
        } else if u < 0.25 {
            self.from.state
        } else {
            self.rig.via
        };
        Moment { state, at: core::array::from_fn(|i| lerp(self.from.at[i], to.at[i], smooth(u))) }
    }

    fn now(&self) -> Moment {
        let mut out = self.resting();
        for s in &self.rig.springs {
            out.at[usize::from(s.channel)] += self.swings[usize::from(s.channel)].0;
        }
        for &(clip, t) in &self.playing {
            for track in &self.rig.clips[usize::from(clip)].tracks {
                if self.rig.springs.iter().any(|s| s.channel == track.channel) {
                    continue;
                }
                let i = track.keys.iter().rposition(|k| f32::from(k.0) <= t).unwrap_or(0);
                let (a, x) = track.keys[i];
                if track.channel == STATE_TRACK {
                    if x >= 0.0 && out.state != self.rig.shut {
                        out.state = x as u8;
                    }
                    continue;
                }
                let (b, y) = track.keys[(i + 1).min(track.keys.len() - 1)];
                let u = if b > a { (t - f32::from(a)) / f32::from(b - a) } else { 1.0 };
                out.at[usize::from(track.channel)] += lerp(x, y, smooth(u));
            }
        }
        out
    }

    /// How long until it moves by itself: 0 while it moves.
    fn due(&self, words: bool) -> f32 {
        let plays = |clip: u8| self.playing.iter().any(|p| p.0 == clip);
        let settling = self.rig.rules.iter().any(|r| r.on == RigOn::Settle && self.settled < r.times && !plays(r.clip));
        if self.since < self.shift || settling || self.swings.iter().any(|s| *s != (0.0, 0.0)) {
            return 0.0;
        }
        let mut due = f32::INFINITY;
        for &(clip, t) in &self.playing {
            let c = &self.rig.clips[usize::from(clip)];
            if c.tracks.iter().any(|k| k.channel != STATE_TRACK) {
                return 0.0;
            }
            // A state jumps: nothing to draw before the next one.
            let next = c.tracks.iter().flat_map(|k| &k.keys).map(|k| f32::from(k.0)).chain([f32::from(c.ms)]);
            due = next.filter(|&at| at > t).map(|at| at - t).fold(due, f32::min);
        }
        for (i, r) in self.rig.rules.iter().enumerate().filter(|(_, r)| usize::from(r.when) == self.moment) {
            match r.on {
                RigOn::Quiet if !words => due = due.min(r.a - self.quiet + 1.0),
                RigOn::Every => due = due.min(self.wait[i] + 1.0),
                _ => {}
            }
        }
        due.max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{BudgetCfg, Encoder};
    use super::*;

    /// How far a touch shines is the skin's to say.
    #[test]
    fn a_near_layer_shines_as_far_as_its_reach() {
        let shine = |reach: f32| {
            let mut e = Encoder::new(400.0, 60.0, BudgetCfg::KEYBOARD_THEME);
            assert!(e.push() && e.pose(&Pose::Key(KeyPose { key: 0, rect: [0.0, 0.0, 20.0, 20.0], feel: KeyFeel::default() })) && e.pop());
            let l = LayerPose { alpha: (0.0, 1.0), finger: (0.0, reach), delay: 0.0, enter: 80.0, ..LayerPose::new(u16::MAX, Driver::Near, (110.0, 10.0)) };
            assert!(e.push() && e.pose(&Pose::Layer(l)) && e.pop());
            let (mut s, mut out) = (Scene::default(), Vec::new());
            s.load(&e.finish(), 0.0);
            s.tell(SceneEvent::Down { key: 0, x: 10.0 }, 0.0);
            s.frame(100.0, &mut out);
            out[1].alpha
        };
        assert!((shine(100.0) - (-1.0f32).exp()).abs() < 1e-3);
        assert!((shine(50.0) - (-2.0f32).exp()).abs() < 1e-3);
    }
}
