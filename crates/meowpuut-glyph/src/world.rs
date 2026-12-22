//! Everything that changes while the keyboard is up (Kotlin `GlyphWorld`): where
//! the world is, the ripples from the keys, the cats' moods, the journey. It never
//! touches the screen: it answers [`World::step`] with whether the picture changed.
//!
//! The clock is the caller's: one [`World::step`] is one tick, twelve a second.
//! Wall-clock inputs (the minute of the day for 04:04, the milliseconds the
//! secret words forget by) are handed in by the caller ([`World::clock_hm`],
//! [`World::now_ms`]); the model itself reads no clock and draws no random number.

use crate::journey::{self, Journey};
use crate::noise::{h2, round};
use crate::scenes::ALL;
use crate::secrets::{Secrets, Trigger};
use crate::spectacle::{DustDraw, Moment, Spectacle};
use crate::theme::{Layout, Theme};

/// Ticks a second.
pub const FPS: i32 = 12;
/// Units of the journey to a step of the cats (a typing key's worth).
pub const STEP_UNITS: f64 = 3.0;
/// Ticks a new place takes to come out of the fog, whatever the typing does.
pub const ARRIVE_TICKS: i32 = 8;
/// Where the cats sit, as a part of the keyboard's width (94 and 172 points on the prototype's 393).
pub const MOMO_AT: f64 = 94.0 / 393.0;
pub const MIMI_AT: f64 = 172.0 / 393.0;
/// Past this width the cats do not drift further apart: a tablet keeps them together.
pub const CAT_SPACE: f64 = 480.0;
/// The most words that rise from one commit.
pub const MAX_MOTES: usize = 8;
/// How often the picture tears by itself, per turn of the type.
pub const GLITCH_CHANCE: f64 = 0.0005;
/// The part of the borders a tear comes at.
pub const BORDER_GLITCH: f64 = 0.06;
/// Backspaces within fourteen ticks that make 米米莫 cross.
pub const BACKSPACE_RUN: usize = 8;
/// Ticks after a tear in which none comes by chance: five minutes of the keyboard's clock.
pub const GLITCH_REST: i32 = FPS * 60 * 5;
/// Ticks the arrival takes: a little over half a second at twelve a second.
pub const FORM: i32 = 7;
/// Long ago, before anything.
pub const LONG_AGO: i32 = -1_000_000_000;

/// A ring that runs out through the land from a key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ripple {
    pub x: f64,
    pub y: f64,
    pub t: i32,
}

/// A committed character rising through the sky.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mote {
    pub ch: char,
    pub x: f64,
    pub y: f64,
    pub top: f64,
    pub rise: f64,
    pub life: i32,
    pub t: i32,
    pub sky: i32,
}

/// Where a cat stands: the ridge (lane 0), or a lane lower down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LaneState {
    pub y: Option<f64>,
    pub from: f64,
    pub to: f64,
    pub lane: i32,
}

/// The two cats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CatId {
    Momo,
    Mimi,
}

impl CatId {
    /// Both cats, in the order they are drawn.
    pub const ALL: [CatId; 2] = [CatId::Momo, CatId::Mimi];

    /// The cat's key in the art tables.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            CatId::Momo => "momo",
            CatId::Mimi => "mimi",
        }
    }

    fn index(self) -> usize {
        match self {
            CatId::Momo => 0,
            CatId::Mimi => 1,
        }
    }
}

/// What a cat is doing: its pose and face (the names the art tables know), dozing, hopping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatState {
    pub pose: &'static str,
    pub face: &'static str,
    pub z: bool,
    pub hop: bool,
    pub bob: i32,
}

fn cat(pose: &'static str, face: &'static str) -> CatState {
    CatState { pose, face, z: false, hop: false, bob: 0 }
}

/// How a cat is drawn this frame: the front layer reads this and nothing else.
#[derive(Clone, Debug, PartialEq)]
pub struct CatDraw {
    pub cat: CatId,
    pub pose: &'static str,
    pub face: &'static str,
    pub x: i32,
    pub feet_y: i32,
    pub hop_y: i32,
    pub night: bool,
    pub platform: bool,
    pub after_image_dx: Option<i32>,
    pub zzz: bool,
    pub z_phase: i32,
    pub suit: bool,
}

/// A rising word as drawn this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct MoteDraw {
    pub ch: char,
    pub x: f64,
    pub y: f64,
    pub alpha: f32,
}

/// Everything that is drawn on top of the keys, resolved: the cats, rising words, a guest, the name of the place.
#[derive(Clone, Debug, PartialEq)]
pub struct FrontFrame {
    pub cats: Vec<CatDraw>,
    pub motes: Vec<MoteDraw>,
    pub crab_frame: i32,
    pub crab_x: i32,
    pub crab_feet_y: i32,
    pub fish: Option<(i32, i32)>,
    /// The name of the place, 0..1: how much of it is still to show; 0 when it is not shown.
    pub banner_alpha: f32,
    pub banner_text: &'static str,
    /// The grains the running cats kick up.
    pub dust: Vec<DustDraw>,
}

/// The last key that typed something, which the type echoes for a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Echo {
    pub ch: Option<char>,
    pub t: i32,
    pub n: i32,
}

/// The world.
#[derive(Clone, Debug)]
pub struct World {
    pub theme: Theme,
    /// Where the picture has got to, in units of the journey: a fraction while it walks.
    pub pos: f64,
    pub target: i32,
    /// The distance by which the place is chosen, taken at a key.
    pub place_at: i64,
    pub tick: i32,
    pub ripples: Vec<Ripple>,
    pub motes: Vec<Mote>,
    pub last_key: i32,
    pub last_move: i32,
    pub rate: f64,
    /// The last key was a step (it took the picture on): the cats run only on steps, never on a run of backspaces.
    pub stepped: bool,
    /// Each cat's face while a mood lasts (Momo, Mimi).
    pub mood: Option<[&'static str; 2]>,
    pub mood_until: i32,
    pub hop: bool,
    pub hop_at: i32,
    /// Only this cat hops (set by [`World::cheer`]); `None`: whichever cats `hop` says.
    pub hop_only: Option<CatId>,
    /// The turn of the type.
    pub epoch: i32,
    pub echo: Option<Echo>,
    /// How much of the land is there: 1 clear, toward 0 in the fog of a border.
    pub fog: f64,
    fog_target: f64,
    /// The tick the place last changed under the person's hands.
    pub arrive: i32,
    pub guest: i32,
    pub goodnight: i32,
    pub fish: i32,
    /// The picture is torn until this tick.
    pub glitch: i32,
    torn: i32,
    backs: Vec<i32>,
    pub dirty: bool,
    pub lanes: Option<[LaneState; 2]>,
    pub journey: Journey,
    pub spectacle: Spectacle,
    pub secrets: Secrets,
    /// The place the picture shows, set by [`World::travel`].
    pub scene: usize,
    /// How far the journey has got, in units (committed characters x 8).
    pub distance: i64,
    /// The guest crab is allowed: off unless the build and the setting both say so.
    pub crab_allowed: bool,
    /// The tick at which the keyboard was called up: the picture is typed into being over [`FORM`] ticks from then.
    pub born: i32,
    /// Debug and tests: hold one moment of the arrival (0..1).
    pub form_fix: Option<f64>,
    /// The width the cats' places are a part of: the keyboard's, up to [`CAT_SPACE`].
    pub cat_space: f64,
    /// True until the picture has been rebuilt for the place that [`World::travel`] chose.
    pub scene_changed: bool,
    /// With depth, how many cells of each layer a unit of the journey is worth (set with the place: [`crate::scape::Scape::walk_gain`]).
    pub gain: f64,
    /// What passes in front has been left to roll out of the picture by itself this far (units).
    pub coast: f64,
    /// The picture moved on in this step without anything else changing: drawn again only if a layer, a row of the ground or a step has crossed a cell.
    pub pos_moved: bool,
    /// The wall clock's hour and minute as `hh * 100 + mm` (404 is 04:04), or -1: the caller's.
    pub clock_hm: i32,
    /// The wall clock in milliseconds, for the secret words' pause: the caller's.
    pub now_ms: i64,
}

impl World {
    #[must_use]
    pub fn new(theme: Theme) -> Self {
        Self {
            theme,
            pos: 0.0,
            target: 0,
            place_at: 0,
            tick: 0,
            ripples: Vec::new(),
            motes: Vec::new(),
            last_key: LONG_AGO,
            last_move: 0,
            rate: 0.0,
            stepped: false,
            mood: None,
            mood_until: 0,
            hop: false,
            hop_at: 0,
            hop_only: None,
            epoch: 0,
            echo: None,
            fog: 1.0,
            fog_target: 1.0,
            arrive: LONG_AGO,
            guest: 0,
            goodnight: 0,
            fish: LONG_AGO,
            glitch: 0,
            torn: LONG_AGO,
            backs: Vec::new(),
            dirty: true,
            lanes: None,
            journey: Journey::new(),
            spectacle: Spectacle::default(),
            secrets: Secrets::default(),
            scene: 0,
            distance: 0,
            crab_allowed: false,
            born: LONG_AGO,
            form_fix: None,
            cat_space: 393.0,
            scene_changed: true,
            gain: 0.5,
            coast: 0.0,
            pos_moved: false,
            clock_hm: -1,
            now_ms: 0,
        }
    }

    /// How far the land goes by: with depth the picture goes [`World::gain`] of the way (every layer then by whole cells of that).
    #[must_use]
    pub fn run(&self) -> f64 {
        if self.theme.deep {
            self.pos * self.gain
        } else {
            self.pos
        }
    }

    /// [`World::run`] for what passes in front: it keeps rolling by `coast` units when the typing has stopped.
    #[must_use]
    pub fn fore_run(&self) -> f64 {
        if self.theme.deep {
            (self.pos + self.coast) * self.gain
        } else {
            self.pos + self.coast
        }
    }

    /// Where a cat sits, in points from the left.
    #[must_use]
    pub fn cat_x(&self, cat: CatId) -> f64 {
        self.cat_space * if cat == CatId::Momo { MOMO_AT } else { MIMI_AT }
    }

    fn calm(&self) -> bool {
        self.theme.still || self.theme.level <= 0
    }

    /// The spectacle's view of this moment.
    #[must_use]
    pub fn moment(&self) -> Moment {
        Moment { on: !self.theme.still && self.theme.level >= 1 && !self.theme.opaque, tick: self.tick }
    }

    /// How far the picture has come, 0..1: the keys and the candidates are there at
    /// once, the picture is set from left to right, first as type alone, then the
    /// heavy tones close into blocks, the sun or moon fills in, the cats open their
    /// eyes. Not at the lowest effects level, and not with a still picture.
    #[must_use]
    pub fn formed(&self) -> f64 {
        if self.calm() {
            return 1.0;
        }
        if let Some(f) = self.form_fix {
            return f;
        }
        (f64::from(self.tick.wrapping_sub(self.born)) / f64::from(FORM)).clamp(0.0, 1.0)
    }

    /// The keyboard was called up: the place begins to be typed.
    pub fn arrive(&mut self) {
        if self.tick.wrapping_sub(self.born) <= FORM {
            return; // already arriving: being asked twice (attached, then shown) is one arrival
        }
        self.born = self.tick;
        self.dirty = true;
    }

    /// Seconds since anything moved.
    #[must_use]
    pub fn idle_seconds(&self) -> f64 {
        f64::from(self.tick.wrapping_sub(self.last_move)) / f64::from(FPS)
    }

    // ---- what the person does -----------------------------------------------------------------

    /// The keys moved the world by `amount`; `at` is where a ring runs out from. A key and a step: the cats wake to
    /// their stride.
    pub fn moved(&mut self, amount: i32, at: Option<(f64, f64)>) {
        let rested = self.tick.wrapping_sub(self.last_move) > FPS; // the cats were not at their stride: a key wakes them (one picture)
        self.pressed(at);
        self.stepped = amount > 0;
        self.last_move = self.tick;
        self.target = self.target.wrapping_add(amount);
        if self.calm() {
            self.pos = f64::from(self.target);
        }
        if rested {
            self.dirty = true;
        }
    }

    /// The key itself, without a step: the pace of the typing, the ring, the place the journey is reckoned from. The
    /// cats are not woken: a key that does not walk (backspace) leaves them as they are.
    fn pressed(&mut self, at: Option<(f64, f64)>) {
        self.place_at = self.distance;
        let now = self.tick;
        self.rate = self.rate * 0.6 + (f64::from(FPS) / f64::from(now.wrapping_sub(self.last_key).max(1))) * 0.4;
        self.last_key = now;
        self.stepped = false;
        if let Some((x, y)) = at.filter(|_| !self.calm()) {
            // with depth the ring is drawn by the screen where the finger was, not into the land
            if self.theme.level >= 2 && !self.theme.deep {
                self.ripples.push(Ripple { x, y, t: now });
            }
        }
        if !self.theme.deep {
            self.dirty = true; // with depth a key does not draw the picture again: the walk does, if a cell has gone
        }
    }

    /// A key's worth of the journey with depth: every key is one step, whatever the picture is behind or ahead by.
    fn step_units(&self, flat: i32) -> i32 {
        if self.theme.deep {
            STEP_UNITS as i32
        } else {
            flat
        }
    }

    /// The step in hand comes down: the picture is where the keys have taken it. True when that moved anything.
    pub fn land(&mut self) -> bool {
        if self.pos >= f64::from(self.target) {
            return false;
        }
        self.pos = f64::from(self.target);
        self.last_move = self.tick;
        self.travel();
        true
    }

    /// Each cat's face for a while; `jump`: they hop. Not with a still picture: its clock does not run, so a mood would never end.
    pub fn feel(&mut self, faces: [&'static str; 2], ticks: i32, jump: bool) {
        if self.calm() {
            return;
        }
        self.mood = Some(faces);
        self.mood_until = self.tick.wrapping_add(ticks);
        self.hop = jump;
        self.hop_at = self.tick;
        self.hop_only = None;
        self.dirty = true;
    }

    /// The language key's strip changed the way of typing (米米) or the script (莫莫): that cat hops, glad.
    pub fn cheer(&mut self, cat: CatId) {
        let mut faces = ["neutral", "neutral"];
        faces[cat.index()] = "happy";
        self.feel(faces, 12, true);
        self.hop_only = Some(cat);
    }

    /// How far a key that types something takes the picture: three, but the
    /// picture and the committed journey are kept together (1 when 48 or more
    /// ahead, 2, 3 within 24, 4, 5 when 48 or more behind).
    #[must_use]
    pub fn stride(&self) -> i32 {
        let d = i64::from(self.target) - self.distance;
        if d >= 48 {
            1
        } else if d >= 24 {
            2
        } else if d > -24 {
            3
        } else if d > -48 {
            4
        } else {
            5
        }
    }

    /// A key that types a letter, a sign, a kana: the picture goes on by a stride.
    pub fn letter(&mut self, ch: &str, at: Option<(f64, f64)>) {
        // with depth the type turns by the clock only, never by a key (that is a flicker the eye reads as noise)
        if !self.theme.still && self.theme.level >= 1 && !self.theme.deep {
            self.epoch = self.epoch.wrapping_add(1);
            self.echo = Some(Echo { ch: ch.chars().next(), t: self.tick, n: self.epoch });
        }
        let amount = self.step_units(self.stride());
        self.moved(amount, at);
    }

    /// Backspace: 米米莫 glances aside, and nothing else of the cats changes (it is not a step: they neither walk, run
    /// nor wake). A run of them makes her cross; the picture tears with it only now and then.
    pub fn backspace(&mut self, at: Option<(f64, f64)>) {
        self.feel(["neutral", "left"], 6, false);
        self.pressed(at);
        let tick = self.tick;
        self.backs.retain(|&b| tick.wrapping_sub(b) < 14);
        self.backs.push(tick);
        if self.backs.len() >= BACKSPACE_RUN {
            self.backs.clear();
            self.feel(["neutral", "angry"], 16, false);
            self.chance_glitch(4);
        }
    }

    /// Space or return with nothing being composed.
    pub fn plain(&mut self, at: Option<(f64, f64)>, enter: bool) {
        if enter {
            self.feel(["meow", "meow"], 8, false);
            let m = self.moment();
            self.spectacle.sent(m, self.cat_space);
        }
        let amount = self.step_units(1);
        self.moved(amount, at);
    }

    /// Any other key: delete, a switch, the symbols' page: the picture stays.
    pub fn other(&mut self, at: Option<(f64, f64)>) {
        self.moved(0, at);
    }

    /// A space or a return that chooses (it is composing): the picture goes on by one.
    pub fn chosen(&mut self, at: Option<(f64, f64)>) {
        let amount = self.step_units(1);
        self.moved(amount, at);
    }

    /// Text was committed. `graphemes` carry the journey on; `readable` says whether
    /// the text may be read for the secret words or shown (never in a field that asked
    /// not to be learned from); `chosen`: a candidate was picked, so the word rises off
    /// the bar (iOS `GlyphWorld.committed`). `sky_offset` anchors the rising words to
    /// the drifting sky; `bar_y` is where they rise from, `top` how high they go.
    #[allow(clippy::too_many_arguments)]
    pub fn committed(&mut self, text: &str, graphemes: i32, japanese: bool, readable: bool, chosen: bool, sky_offset: i32, bar_y: f64, top: f64) {
        self.distance = self.distance.saturating_add(i64::from(graphemes.max(0)) * journey::UNITS_PER_CHARACTER);
        // Only a picked candidate makes them glad (iOS): a space or a sign committed on its own is just a step.
        if chosen {
            self.feel(if japanese { ["love", "sparkle"] } else { ["happy", "happy"] }, 12, true);
        }
        if readable {
            for t in self.secrets.feed(text, self.now_ms, japanese) {
                match t {
                    Trigger::Guest => {
                        if self.crab_allowed {
                            self.guest = self.tick.wrapping_add(30 * FPS);
                        }
                    }
                    Trigger::Glitch => self.glitch(22),
                    Trigger::Goodnight => self.goodnight = self.tick.wrapping_add(40 * FPS),
                    Trigger::Meow => self.feel(["meow", "meow"], 14, true),
                    Trigger::Fish => self.fish = self.tick.wrapping_add(2),
                }
            }
        }
        if readable && chosen && !self.theme.still && self.theme.level >= 1 {
            for (n, c) in text.chars().take(MAX_MOTES).enumerate() {
                if !java_whitespace(c) && !prefers_system(c) {
                    let n = n as i32;
                    self.motes.push(Mote {
                        ch: c,
                        x: 44.0 + f64::from(n) * 22.0,
                        y: bar_y + 12.0,
                        top,
                        rise: 2.4,
                        life: 26,
                        t: self.tick.wrapping_add(n),
                        sky: sky_offset,
                    });
                }
            }
        }
        self.last_move = self.tick;
        self.dirty = true; // the cats are awake; the picture does not move for a commit
    }

    /// The picture tears for `ticks`: what the words ask for, and the minute at 04:04. Only at the two higher levels.
    pub fn glitch(&mut self, ticks: i32) {
        if self.theme.still || self.theme.level < 2 {
            return;
        }
        self.glitch = self.glitch.max(self.tick.wrapping_add(ticks));
        self.torn = self.tick;
        self.dirty = true;
    }

    /// A tear nobody asked for: never within [`GLITCH_REST`] of the tear before.
    fn chance_glitch(&mut self, ticks: i32) {
        if self.tick.wrapping_sub(self.torn) < GLITCH_REST {
            return;
        }
        self.glitch(ticks);
    }

    /// The keyboard went away: nothing typed is remembered.
    pub fn forget(&mut self) {
        self.secrets.clear();
        self.ripples.clear();
        self.motes.clear();
        self.spectacle.reset();
    }

    // ---- the journey ---------------------------------------------------------------------------

    /// Sets the journey's place from the distance it has gone, and the fog from how near a border it is.
    pub fn travel(&mut self) {
        if let Some(forced) = self.journey.forced {
            let forced = forced.min(ALL.len() - 1);
            if self.scene != forced {
                self.scene = forced;
                self.scene_changed = true;
                self.dirty = true;
            }
            self.fog_target = 1.0;
            self.fog = 1.0;
            return;
        }
        let (n, _) = self.journey.at(self.place_at);
        if n as i64 != self.journey.step {
            let arrived = self.journey.step >= 0;
            self.journey.step = n as i64;
            self.scene = self.journey.place_at(n).scene;
            self.scene_changed = true;
            self.dirty = true;
            // The name of the place shows only when the places change under the person's hands.
            if arrived {
                self.arrive = self.tick;
                if h2(n as i32, 5) < BORDER_GLITCH {
                    self.chance_glitch(8);
                }
            }
        }
        // No fog before a border; a new place comes out of it by the clock, whatever the typing does.
        let since = self.tick.wrapping_sub(self.arrive);
        let into = if since < ARRIVE_TICKS { f64::from(since + 1) / f64::from(ARRIVE_TICKS) } else { 1.0 };
        self.fog_target = into;
        if self.fog != self.fog_target {
            self.fog = self.fog_target;
            self.dirty = true;
        }
    }

    // ---- lanes ----------------------------------------------------------------------------------

    fn lane_want(&self, cat: CatId, layout: &Layout) -> i32 {
        let idle = self.idle_seconds();
        let fast = if idle < 1.5 { self.rate } else { 0.0 };
        if self.calm() {
            return 0;
        }
        let lanes = (layout.row_centers.len() as i32 - 2).max(0);
        let want = match (self.theme.deep, cat) {
            // With depth the cats walk in place on their own row while typing; Mimi goes down to look at another row only after it has stopped.
            (true, CatId::Momo) => 0,
            (true, CatId::Mimi) => {
                if idle > 5.0 {
                    0
                } else if idle >= 1.5 {
                    [0, 1, 0, 2][((self.pos / 180.0) as i32 & 3) as usize]
                } else {
                    // typing: she stays on the row she is on, whichever it is
                    self.lanes.map_or(0, |l| l[CatId::Mimi.index()].lane)
                }
            }
            (false, CatId::Momo) => i32::from(fast > 8.0),
            (false, CatId::Mimi) => {
                if idle > 5.0 {
                    0
                } else if fast > 6.0 {
                    2
                } else {
                    [0, 1, 0, 2][((self.pos / 45.0) as i32 & 3) as usize]
                }
            }
        };
        want.min(lanes)
    }

    /// Where each cat stands: the ridge, or a lane lower down. A change of lane is a small jump.
    pub fn update_lanes(&mut self, layout: &Layout, rows: bool, ready: bool, ridge_y: &dyn Fn(f64) -> f64) {
        if !rows || !ready {
            self.lanes = None;
            return;
        }
        let calm = self.calm();
        let mut map = self.lanes.unwrap_or_default();
        for c in CatId::ALL {
            let want = self.lane_want(c, layout);
            let lower = if want > 0 { layout.lane_feet(want) } else { None };
            let l = &mut map[c.index()];
            l.lane = if lower.is_some() { want } else { 0 };
            let target = lower.unwrap_or_else(|| ridge_y(self.cat_x(c) + 20.0) + 2.0);
            let Some(y) = l.y.filter(|_| !calm) else {
                l.y = Some(target);
                l.from = target;
                l.to = target;
                continue;
            };
            if l.to != target {
                if (l.to - target).abs() > 12.0 {
                    l.from = y;
                }
                l.to = target;
            }
            if (y - target).abs() > 0.5 {
                let mut next = y + (target - y) * 0.45;
                if (next - target).abs() <= 0.5 {
                    next = target;
                }
                l.y = Some(next);
                self.dirty = true;
            }
        }
        self.lanes = Some(map);
    }

    // ---- the clock ------------------------------------------------------------------------------

    /// One step of the world, twelve a second. Returns whether the picture needs drawing again.
    pub fn step(&mut self, layout: &Layout, rows: bool, ready: bool, ridge_y: &dyn Fn(f64) -> f64) -> bool {
        self.tick = self.tick.wrapping_add(1);
        if self.pos < f64::from(self.target) {
            if self.theme.deep {
                // With depth the foot comes down on its own timer ([`World::land`]); this is only the net for a timer that did not come.
                if self.tick.wrapping_sub(self.last_key) > 6 {
                    self.pos = f64::from(self.target);
                    self.pos_moved = true;
                }
            } else {
                self.pos += f64::from(round((f64::from(self.target) - self.pos) * 0.42).clamp(1, 6));
                self.dirty = true;
            }
            self.last_move = self.tick;
        }
        self.travel();
        self.update_lanes(layout, rows, ready, ridge_y);
        let m = self.moment();
        // The wind follows the keys, every key (iOS `stir`), whether or not it was a step.
        let keyed = f64::from(self.tick.wrapping_sub(self.last_key)) / f64::from(FPS);
        let (rate, space) = (self.rate, self.cat_space);
        if self.spectacle.step(m, keyed, rate, space) {
            self.dirty = true;
        }
        let tick = self.tick;
        self.ripples.retain(|r| tick.wrapping_sub(r.t) < 7);
        if !self.ripples.is_empty() {
            self.dirty = true;
        }
        self.motes.retain(|m| tick.wrapping_sub(m.t) < m.life);
        if !self.motes.is_empty() {
            self.dirty = true;
        }
        if self.mood.is_some() && tick <= self.mood_until.wrapping_add(1) {
            self.dirty = true;
        }
        if tick.wrapping_sub(self.born) <= FORM + 1 {
            self.dirty = true;
        }
        if tick.wrapping_sub(self.arrive) <= 31 || tick.wrapping_sub(self.fish) <= 19 || tick == self.guest || tick == self.goodnight {
            self.dirty = true;
        }
        let idle = self.idle_seconds();
        let beat = tick % 46;
        // with depth the type turns twice a second from the standard level, four times at the highest
        let turn = if self.theme.deep { [0, 6, 6, 3] } else { [0, 0, 6, 3] }[self.theme.lv()];
        if !self.theme.still && turn != 0 && idle < 20.0 && tick % turn == 0 {
            self.epoch = self.epoch.wrapping_add(1);
            self.dirty = true;
            if self.clock_hm == 404 && self.epoch % 9 == 0 {
                self.glitch(5);
            } else if h2(self.epoch, 909) < GLITCH_CHANCE {
                self.chance_glitch(5);
            }
        }
        if tick <= self.glitch {
            self.dirty = true;
        }
        if !self.theme.still
            && ([1.2, 4.0, 5.5, 9.0, 11.0, 12.0, 15.0, 16.0].iter().any(|&s| (idle - s).abs() < 0.05)
                || (idle < 5.6 && (beat == 10 || beat == 14))
                || (idle < 12.0 && matches!(beat, 0 | 2 | 17 | 19))
                || ((12.0..20.0).contains(&idle) && tick % 8 == 0))
        {
            self.dirty = true;
        }
        let was = self.dirty;
        self.dirty = false;
        was
    }

    /// Whether more steps are worth taking: something moves, or the cats are still going through their idle changes.
    #[must_use]
    pub fn busy(&self) -> bool {
        let tick = self.tick;
        if self.pos < f64::from(self.target) || (self.mood.is_some() && tick <= self.mood_until.wrapping_add(1)) || !self.ripples.is_empty() || !self.motes.is_empty() {
            return true;
        }
        if tick.wrapping_sub(self.born) <= FORM + 1 {
            return true;
        }
        if self.spectacle.busy(self.moment()) {
            return true;
        }
        if tick <= self.glitch.wrapping_add(1)
            || tick.wrapping_sub(self.arrive) <= 32
            || tick.wrapping_sub(self.fish) <= 20
            || tick <= self.guest.wrapping_add(1)
            || tick <= self.goodnight.wrapping_add(1)
        {
            return true;
        }
        if (self.fog - self.fog_target).abs() > 0.004 {
            return true;
        }
        if let Some(lanes) = &self.lanes {
            if lanes.iter().any(|l| l.y.is_some_and(|y| (y - l.to).abs() > 0.5)) {
                return true;
            }
        }
        // The cats' own small changes (sit, blink, doze) go on for twenty seconds after the last key.
        !self.theme.still && self.idle_seconds() < 20.8
    }

    // ---- the cats -------------------------------------------------------------------------------

    /// What a cat is doing now. A tear or a mood changes only the face (and a hop): the pose is the one the cat
    /// would have anyway, so a glance aside never makes a walking cat sit down. With a still picture they just sit.
    #[must_use]
    pub fn cat_state(&self, c: CatId) -> CatState {
        if self.calm() {
            return cat("sit", "neutral");
        }
        let base = self.pose_of(c);
        let tick = self.tick;
        if tick < self.glitch {
            return CatState { face: if faceless(base.pose) { base.face } else { "dizzy" }, ..base }; // when the picture tears, so do they
        }
        if let Some(m) = self.mood {
            if tick < self.mood_until {
                let hop = self.hop && self.hop_only.is_none_or(|o| o == c);
                // a glad hop is seen: a cat that had turned its back or dozed off sits up for it
                let pose = if hop && faceless(base.pose) { "sit" } else { base.pose };
                return CatState { pose, face: m[c.index()], z: base.z && pose == base.pose, hop, bob: base.bob };
            }
        }
        base
    }

    /// The cat's pose and face with no mood or tear over them.
    fn pose_of(&self, c: CatId) -> CatState {
        let idle = self.idle_seconds();
        let tick = self.tick;
        let moving = self.pos < f64::from(self.target) && !self.theme.still;
        let mimi = c == CatId::Mimi;
        // With depth the foot changes with the ground (every three units, a key's worth), the other cat half a step behind.
        let foot = if self.theme.deep {
            let step = (f64::from(self.target) / STEP_UNITS + 0.5).floor() as i64 + i64::from(!mimi);
            Some(if step & 1 != 0 { "walkA" } else { "walkB" })
        } else {
            None
        };
        if tick < self.goodnight && !moving {
            return CatState { z: mimi, ..cat("sleep", "neutral") };
        }
        if moving {
            let pose = foot.unwrap_or(if tick.wrapping_add(if mimi { 0 } else { 1 }) & 1 != 0 { "walkA" } else { "walkB" });
            let face = if self.rate > 7.0 {
                "wide"
            } else if mimi {
                "focus"
            } else {
                "neutral"
            };
            return cat(pose, face);
        }
        if idle < 1.2 {
            return cat(foot.unwrap_or("walkA"), "neutral");
        }
        if tick.wrapping_sub(self.arrive) < 26 {
            return cat("sit", "up"); // somewhere new: they look up at it
        }
        // Left alone they have an evening of their own: she turns to watch the view, he follows; then the loaf, a yawn, sleep.
        if idle > if mimi { 12.0 } else { 16.0 } {
            return CatState { z: mimi, ..cat("sleep", "neutral") };
        }
        if idle > if mimi { 9.0 } else { 11.0 } {
            let face = if idle > if mimi { 11.0 } else { 15.0 } {
                "yawn"
            } else if mimi {
                "smug"
            } else {
                "blink"
            };
            return cat("loaf", face);
        }
        if idle > if mimi { 5.5 } else { 4.0 } && !(mimi && self.theme.dark && !ALL[self.scene.min(ALL.len() - 1)].suit) {
            return cat("back", "neutral");
        }
        let beat = tick.wrapping_add(if mimi { 0 } else { 17 }) % 46;
        let turn = tick / 46;
        let face = if beat < 2 {
            "blink"
        } else if mimi && h2(turn, 31) < 0.18 && beat < 14 {
            "blep"
        } else if !mimi && h2(turn, 32) < 0.12 && beat < 10 {
            "wink"
        } else {
            "neutral"
        };
        cat("sit", face)
    }

    /// The picture of the front layer for this frame. `ridge_y` answers where the
    /// walking ridge is at x; `sky_offset` anchors the words; `form` is how far the
    /// arrival has come (the cats come last, eyes first).
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn front(&self, rows: bool, ridge_y: &dyn Fn(f64) -> f64, sky_offset: i32, scene_name: &'static str, show_cats: bool, form: f64) -> FrontFrame {
        let tick = self.tick;
        let m = self.moment();
        let mut cats = Vec::with_capacity(2);
        let mut dust = Vec::new();
        if show_cats && form >= 0.45 {
            for c in CatId::ALL {
                let st = self.cat_state(c);
                let x = self.cat_x(c);
                let lane = self.lanes.as_ref().map(|l| l[c.index()]);
                let mut moving = false;
                let mut platform = false;
                let feet = match lane {
                    Some(LaneState { y: Some(y), from, to, lane }) if rows => {
                        let span = (to - from).abs();
                        let left = (to - y).abs();
                        let jump = if span > 12.0 && left > 0.5 { (std::f64::consts::PI * (1.0 - left / span)).sin() * 7.0 } else { 0.0 };
                        moving = left > 0.5;
                        platform = left <= 0.5 && lane > 0;
                        y - jump
                    }
                    _ => ridge_y(x + 20.0) + 2.0,
                };
                // Running: the cats bound along, a little forward on every other step. Only on steps: a held backspace is fast, but goes nowhere.
                let run = self.spectacle.hurrying(m) && self.stepped && st.pose != "sleep";
                let hop_y = (if run {
                    -(tick & 1) * 3
                } else if st.hop {
                    [0, -3, -5, -3, 0][tick.wrapping_sub(self.hop_at).clamp(0, 4) as usize]
                } else {
                    0
                }) - st.bob;
                let mut pose = st.pose;
                if moving && pose != "sleep" {
                    pose = if tick & 1 != 0 { "walkA" } else { "walkB" };
                }
                let night = (self.theme.dark && c == CatId::Mimi && !(self.mood.is_some() && tick < self.mood_until)) || form < 0.8;
                let after = if tick < self.glitch { Some(-(6 + (10.0 * h2(tick, round(x))) as i32)) } else { None };
                cats.push(CatDraw {
                    cat: c,
                    pose,
                    face: st.face,
                    x: round(x).wrapping_add(if run { (tick & 1) * 2 } else { 0 }),
                    feet_y: round(feet),
                    hop_y,
                    night,
                    platform,
                    after_image_dx: after,
                    zzz: st.z,
                    z_phase: (tick / 8) & 0xFFFF,
                    suit: ALL[self.scene.min(ALL.len() - 1)].suit,
                });
                if run {
                    dust.extend(self.spectacle.dust(m, x, feet, if c == CatId::Momo { 0 } else { 1 }));
                }
            }
        }
        let mut motes = Vec::with_capacity(self.motes.len());
        for mo in &self.motes {
            let age = tick.wrapping_sub(mo.t);
            if age < 0 {
                continue;
            }
            let agef = f64::from(age);
            let x = mo.x - f64::from(sky_offset.wrapping_sub(mo.sky)) * 3.0 - agef * 0.6;
            let y = mo.top.max(mo.y - agef * mo.rise);
            motes.push(MoteDraw { ch: mo.ch, x, y, alpha: (1.4 - 1.4 * agef / f64::from(mo.life)).clamp(0.0, 1.0) as f32 });
        }
        let crab_on = tick < self.guest && self.crab_allowed;
        let crab_x = 62;
        let crab_feet = round(ridge_y(f64::from(crab_x) + 10.0) + 2.0);
        let age = tick.wrapping_sub(self.fish);
        let fish = if (0..=17).contains(&age) {
            let fx = crab_x - 40 + age * 9;
            let fy = f64::from(crab_feet - 8) - (f64::from(age) / 18.0 * std::f64::consts::PI).sin() * 46.0;
            Some((fx, round(fy)))
        } else {
            None
        };
        let since = tick.wrapping_sub(self.arrive);
        let banner_alpha = if (0..=29).contains(&since) && !scene_name.is_empty() { (f64::from(30 - since) / 8.0).min(1.0) as f32 * 0.9 } else { 0.0 };
        let crab_frame = if crab_on {
            if self.pos < f64::from(self.target) {
                tick & 1
            } else {
                0
            }
        } else {
            -1
        };
        FrontFrame { cats, motes, crab_frame, crab_x, crab_feet_y: crab_feet, fish, banner_alpha, banner_text: scene_name, dust }
    }
}

/// Java's `Character.isWhitespace`, which the other platforms skip rising words by.
/// Emoji keep their colours in the bar; one bit a pixel would lose them, so they do not rise (iOS
/// `GlyphPixelType.prefersSystem`: emoji presentation, or emoji above U+2FFF outside the kana blocks).
fn prefers_system(c: char) -> bool {
    matches!(c as u32, 0x1F000..=0x1FAFF | 0x3297 | 0x3299)
        || matches!(
            c,
            '⌚' | '⌛' | '⏩'..='⏬' | '⏰' | '⏳' | '◽' | '◾' | '☔' | '☕' | '♈'..='♓' | '♿' | '⚓' | '⚡' | '⚪' | '⚫' | '⚽' | '⚾'
                | '⛄' | '⛅' | '⛎' | '⛔' | '⛪' | '⛲' | '⛳' | '⛵' | '⛺' | '⛽' | '✅' | '✊' | '✋' | '✨' | '❌' | '❎' | '❓'..='❕'
                | '❗' | '➕'..='➗' | '➰' | '➿' | '⬛' | '⬜' | '⭐' | '⭕'
        )
}

/// The poses that show no face (asleep, or the back turned).
fn faceless(pose: &str) -> bool {
    matches!(pose, "sleep" | "back")
}

fn java_whitespace(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{000B}' | '\u{000C}' | '\r' | '\u{001C}'..='\u{001F}')
        || (c.is_whitespace() && !matches!(c, '\u{00A0}' | '\u{2007}' | '\u{202F}' | '\u{0085}'))
}
