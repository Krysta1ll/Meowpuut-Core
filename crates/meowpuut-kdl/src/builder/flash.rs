//! The flash meter: WCAG 2.3.1 measured on pixels, not modelled. The main app's compile replays the list the keyboard will
//! draw (and the frames of a `motionBg`), frame by frame, under typing at several paces, and feeds the pictures here; the
//! gate refuses a theme whose picture flashes more than three times in a second over a general flash's area.
//!
//! Per pixel, one small state (no frame is kept):
//! - **general flash**: an opposing pair of changes in relative luminance of at least 10 %, the darker side under 0.80
//!   (hysteresis from the last extremum, so a ramp with small notches still counts);
//! - **red flash**: the same pair for saturated red (`R/(R+G+B) >= 0.8`, a change of `(R-G-B)·320` over 20).
//!
//! The area condition is taken over the pixels that change together: an event is a moment when [`AREA_SHARE`] of the
//! picture has made a counted change (within a couple of frames), and two events in a second are a flash. Layers that add (an
//! overlay on an overlay, a blend, a gradient end) are in the picture the meter is given, so nothing is assumed about
//! how a flash was made.
//!
//! # What is watched, when, and what it costs (batch 12)
//!
//! The batch 11 review found three holes of one kind: something that reaches the screen was not in the picture the meter
//! watches, or was watched at instants that can miss it. The rule: **the meter watches the lists the host will draw, and
//! every time-varying input is either enumerated exactly, proven too slow to flash, or the compile refuses.**
//!
//! ## 1. Sources: one picture, one timeline
//!
//! A *variant* is one combination the host can draw: box (the smallest and the largest of `VIEW_BOXES`, and the first two
//! the main app was told of) × tone, and, in the smallest box, each env pick alone (the palette groups of the env axes
//! are disjoint, `FEEL-ENV.md` §3, so single picks reach every corner; a pick changes colours, not geometry). For each the
//! gate emits the *final* list with the baked `view` backdrop and overlay in it. Keys, effects, views, scrim, shaders and
//! overlays are replayed by the one `Rasterizer` into one picture per backdrop (black and white), so flashes of different
//! sources add as they do on screen. A `motionBg` is watched by [`MotionWatch`] (the file's own frames over the deck
//! decomposed into what lies under and over the picture, at the file's resolution); its flashes and the keyboard
//! variants' worst are *added* ("in one second, whatever their phase"), as WCAG counts the whole picture.
//!
//! ## 2. Time
//!
//! - **Event-driven sources** (timelines, emitters, tap ages, sine ambients) are analytic in time. A replay is at the
//!   union of a 30 Hz grid and the *critical instants*: every tap and one ms after it, each timeline's duration, half and
//!   quarters after each tap, and the extrema and zeros of each sine ambient (`pi/2k` apart, for the `k` of its kind). A
//!   flash has its extrema at those instants, so it is seen whatever the grid does; the grid only places changes in
//!   time. A spinning ambient (kind 4) has no such instants and is replayed at the display's own 120 Hz.
//! - **Shaders** (the time is the host GPU's clock) are *proven slow or refused*, never sampled
//!   ([`crate::shader_proof`]): total variation of the output luminance over a second under `TV_LIMIT = 0.5` (more than
//!   3 flashes a second needs 7 opposing changes of 0.1, so total variation 0.7; the 0.2 under it is the headroom for
//!   overlap with other sources); discontinuities on the clock are admitted only when it goes through an affine
//!   `fract`/`mod`/`floor` sweep, booked at its sweeps a second; anything else is `E-FLK-002` with what to write
//!   instead. A proven shader that drifts lowers the meter's step to 0.08. The replay still draws the shader (its tap
//!   response is measured; the interpreter's steps are charged to the budget).
//! - **Views that read the clock** (30 Hz, rebuilt by Core from `clock mod 12 000 ms`, the `view` contract) are watched
//!   at every one of the 360 ticks of that period with nothing pressed; under typing the first 1.5 s of the period.
//!
//! ## 3. What is counted
//!
//! A pixel's luminance (or saturated-red) steps are counted with hysteresis from its last extremum (a change of at
//! least the step, the darker side under 0.8). An *event* is a moment when at least [`AREA_SHARE`] of the picture made a
//! counted change **in one direction** within [`TOGETHER_MS`] (33 ms, a 30 Hz frame); events alternate; a second's `n`
//! events are `n / 2` flashes. A rise and the fall after it are two events at any spacing; a band sweeping across the
//! picture never has the share together and is not counted.
//!
//! ## 4. Resolution
//!
//! Per scenario a *dry* replay of every instant at a quarter scale finds the **window** (the union of the bounds of what
//! is drawn after a frame-reading op shaped its scope: `Rasterizer::dirty`), the picture outside it cannot change, and the
//! real replays draw only the window. The scale is the finest of 1, 0.5, 0.25 and 0.125 raster pixels a point whose
//! estimated work leaves a margin (4x, 2x, 1x, 1x) inside the scenario's share of the budget; the share is by the
//! replays the scenario asks for, and the coarsest may use all the budget has left. A feature under two points (four,
//! eight) wide is not resolved at the coarser ones; what scale was used is in the [`Verdict`]. The first variant is
//! watched at two typing paces (100 and 250 ms between taps: effects of 300-500 ms overlap four times and twice; a pace
//! slower than the longest effect is a lone tap), the others at the fastest.
//!
//! ## 5. Cost
//!
//! Work is counted in *units* (`Rasterizer::work`: the pixels the drawing ops looped over, plus a custom shader's
//! interpreter steps for every pixel of its box, plus a fixed part per replay, plus the meter's pass), the same on every
//! platform, spent from [`Budget`]; a `motionBg`'s pixels watched are spent from the same budget, set aside before the
//! keyboard is replayed (the file's cost is known, and the replays choose their scale by what is left). Over [`WORK_CAP`] the
//! compile is refused (`E-BUD-001`). [`Budget`] also polls the caller's cancel check between replays (`E-BUD-002`: not
//! judged, never passed); a native caller passes its cancel token (and a deadline only for an interactive preview),
//! wasm the page's `performance.now` test. The calibration and the device factors are at [`WORK_CAP`].
//!
//! ## 6. Residual limits (stated, not hidden)
//!
//! A theme over the budget is refused though it may be safe. Features narrower than the chosen scale's pixel are not
//! resolved (the scale is reported). The shader proof refuses what it cannot bound, safe or not (a narrow `smoothstep`
//! band scrolled by `fract`, whose rise is one change per sweep, is refused for its slope). A clock-driven view's
//! behaviour at the tenth second *under typing* is not replayed. Other variants than the first are watched at the fastest
//! pace only. `idleAge`, `pressAge` and `transitionAge` are constants in the reference raster, so a shader's
//! dependence on them is proven (clock-like) but not replayed.

use meowpuut_script::drawlist::{
    FrameState, HitEvent, OpIter, TouchSlot, ValidateError, MAX_RECENT_HITS, MAX_TOUCHES, OP_ANIM_AMBIENT, OP_ANIM_KEY, OP_ANIM_TELEMETRY, OP_EMITTER, OP_IMAGE_DEF, OP_SHADE, OP_SHADER_DEF, OP_SHADE_RECT,
    OP_TIMELINE,
};

use meowpuut_script::drawlist::ParticleShape;

use crate::raster::{ParticleTexture, Rasterizer};
use crate::ref_scene::SceneFrame;

/// WCAG 2.3.1: a general flash covers a quarter of a 10° field, 341 × 256 px of a 1024 × 768 screen: 0.111 of it. The
/// keyboard is a part of the screen, so the share of the keyboard's own picture is the conservative reading.
pub const AREA_SHARE: f32 = 0.111;
/// Most pixels one meter watches: the animated window of a picture, at the finest scale that fits the budget. The state
/// is 28 bytes a pixel in the meter and about 12 in its buffers, so 40 B/px: 12 MB at the cap, per meter pair, one pair
/// alive at a time. A 402 x 297 pt keyboard is 119 k px at one pixel a point, the 1376 x 440 pad 605 k (watched at 0.7
/// of that: 297 k px).
pub const PIXEL_CAP: usize = 300_000;
/// A `motionBg` is watched at the file's own resolution (at most 480 a side, `STREAM_IMAGE_MAX_SIDE`).
pub const MOTION_PIXEL_CAP: usize = 480 * 480;
/// What one compile may spend, in work units: pixels the raster looped over while replaying (`Rasterizer::work`, the
/// same count on every platform), and a `motionBg`'s pixels watched × meters. Calibration (`examples/flash_time.rs`,
/// release build, Apple-silicon Mac): a built-in keyboard replayed at one pixel a point is 0.43–0.62 M units in 7–17 ms,
/// i.e. 35–75 M units a second (a flat fill list: 177 M/s). The cap assumes the *slowest* of those, 35 M/s, times a
/// device factor: wasm32 in a browser tab 0.35 (not yet measured here: no wasm runtime on this machine; the factor
/// is the usual 2–3x of native), the slowest supported phone 0.15 (an assumption, to be corrected on devices). At
/// 35 x 0.15 = 5 M units a second a phone would take 40 s to spend 200 M: the cap is a ceiling for the worst accepted
/// theme, not what a theme with a few timelines spends (about 18 M a variant at the coarsest scale, measured: `mew_c7b`'s burst),
/// and a host's cancel check ([`Budget`]) is what stops a compile it no longer wants (an install build has no wall-clock
/// limit: being slow on a slow device is no refusal). At the Mac's rate it is 2-4 s.
/// **Pending on-device calibration.**
pub const WORK_CAP: u64 = 320_000_000;
/// A `motionBg`'s share of the budget is taken from the same pool (see `WORK_CAP`).
const WORK_PER_MOTION_PIXEL: u64 = 1;
/// A `motionBg` is played until this much time has been watched (laps of the file, at least two when it is shorter), so the
/// seam of the loop is seen too.
const MOTION_WATCH_MS: f32 = 2000.0;
const MOTION_MAX_LAPS: u32 = 32;
/// The window flashes are counted in (WCAG: "in any one-second period").
const WINDOW_MS: u32 = 1000;
/// Pixels that change within this long of each other change *together*: one 30 Hz frame.
const TOGETHER_MS: u32 = 33;
const STEP_LUMINANCE: f32 = 0.1;
/// The step when a proven-slow shader is in the picture: what its drift can add inside a flash's own span (`B x 0.1 s`).
const STEP_LUMINANCE_WITH_SHADER: f32 = 0.08;
const DARK_LIMIT: f32 = 0.8;
const STEP_RED: f32 = 20.0;

#[derive(Clone, Debug, PartialEq)]
pub enum MeterError {
    /// The picture is larger than [`PIXEL_CAP`] or empty.
    Size { width: u32, height: u32 },
    /// A frame whose pixel count is not the meter's, or whose time goes back.
    Frame,
    /// The list could not be read or drawn.
    Replay(ValidateError),
    /// The raster could not draw part of an animated list (an author's emitter kernel, a shader, an unknown op): a gate
    /// that cannot see a flash cannot rule it out.
    Undrawn(String),
    /// More work than the compile's budget allows.
    Budget,
    /// The caller cancelled (or its deadline passed): the theme was not judged.
    Cancelled,
    /// A shader whose changes with the clock cannot be proven slow (what to change is in the text).
    Shader(String),
}

impl std::fmt::Display for MeterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Size { width, height } => write!(f, "a {width} x {height} picture is not one the flash meter can watch"),
            Self::Frame => f.write_str("a frame out of order or of the wrong size"),
            Self::Replay(e) => write!(f, "the list could not be replayed to check it for flashing: {e:?}"),
            Self::Undrawn(what) => write!(f, "{what} cannot be drawn here, so the theme cannot be shown to stay within 3 flashes a second"),
            Self::Budget => f.write_str("the theme asks for more checking than a compile may spend"),
            Self::Cancelled => f.write_str("the check was cancelled before it finished, so the theme was not judged"),
            Self::Shader(why) => f.write_str(why),
        }
    }
}

/// The verdict of one meter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlashReport {
    /// The most general flashes in one second over [`AREA_SHARE`] of the picture.
    pub general_per_s: f32,
    /// The same for saturated red.
    pub red_per_s: f32,
}

impl FlashReport {
    #[must_use]
    pub fn worst(&self) -> f32 {
        self.general_per_s.max(self.red_per_s)
    }

    /// Two sources of flashing in one second, each at its worst whatever their phase: the rates add.
    #[must_use]
    pub fn plus(self, other: FlashReport) -> FlashReport {
        FlashReport { general_per_s: self.general_per_s + other.general_per_s, red_per_s: self.red_per_s + other.red_per_s }
    }

    /// The larger of each of two reports (the worst of several watchings).
    pub fn merge_max(&mut self, other: FlashReport) {
        self.merge(other);
    }

    fn merge(&mut self, other: FlashReport) {
        self.general_per_s = self.general_per_s.max(other.general_per_s);
        self.red_per_s = self.red_per_s.max(other.red_per_s);
    }
}

/// Hysteresis from the last extremum, and when the pixel last made a counted change.
#[derive(Clone, Copy)]
struct Track {
    ext: f32,
    ext_sat: bool,
    dir: i8,
    last: u32,
}

const NEVER: u32 = u32::MAX;

impl Track {
    const fn new() -> Self {
        Self { ext: 0.0, ext_sat: false, dir: 0, last: NEVER }
    }

    /// Moves to `v` at `t`; `qualifies(ext, v, ext_sat, sat)` says whether a change of `step` counts (the darker side, the
    /// red state). Returns whether the pixel made a counted change now.
    fn step(&mut self, t: u32, v: f32, sat: bool, step: f32, qualifies: impl Fn(f32, f32, bool, bool) -> bool) -> bool {
        let q = |ext: f32, ext_sat: bool| qualifies(ext, v, ext_sat, sat);
        let (counts, from_ext) = match self.dir {
            0 => ((v - self.ext).abs() >= step && q(self.ext, self.ext_sat), false),
            1 => (self.ext - v >= step && q(self.ext, self.ext_sat), v > self.ext),
            _ => (v - self.ext >= step && q(self.ext, self.ext_sat), v < self.ext),
        };
        if counts {
            self.dir = if self.dir == 0 { if v > self.ext { 1 } else { -1 } } else { -self.dir };
            self.last = t;
            self.ext = v;
            self.ext_sat = sat;
        } else if from_ext {
            // Still going the same way: the extremum moves with it.
            self.ext = v;
            self.ext_sat = sat;
        }
        counts
    }
}

#[derive(Clone, Copy)]
struct Pixel {
    lum: Track,
    red: Track,
}

/// The counted changes that happen together, over the area WCAG asks for. An *event* is a moment when at least
/// [`AREA_SHARE`] of the picture has made a counted change **in one direction** within [`TOGETHER_MS`]; events alternate
/// (a second rise before any fall is the same event), and the changes of a second are `n` alternating events, which are
/// `n / 2` flashes: seven opposing changes, 3.5 flashes, are over the limit. A rise and the fall after it are two events
/// however close they come. A band sweeping over the picture never has the share together, so it is not counted; a
/// whole-picture strobe, a checkerboard and its inverse, a gradient end that swings, are.
struct Events {
    at: Vec<(u32, i8)>,
    best: usize,
}

impl Events {
    fn new() -> Self {
        Self { at: Vec::new(), best: 0 }
    }

    fn see(&mut self, t: u32, up: usize, down: usize, need: usize) {
        for (n, dir) in [(up, 1i8), (down, -1i8)] {
            if n >= need && self.at.last().is_none_or(|&(_, d)| d != dir) {
                self.at.push((t, dir));
            }
        }
        // The window's count is taken over what is left in it, the newest change closing the second.
        let cut = self.at.iter().position(|&(e, _)| t.saturating_sub(e) < WINDOW_MS).unwrap_or(self.at.len());
        self.best = self.best.max(self.at.len() - cut);
        if cut > 0 && self.at.len() - cut >= 1 {
            // keep the older ones for alternation, the count above is already taken
            let keep_from = cut.saturating_sub(1);
            self.at.drain(..keep_from);
        }
    }

    fn flashes(&self) -> f32 {
        self.best as f32 / 2.0
    }
}

/// Streams a picture's frames and reports the flashes. State is a few tens of bytes a pixel, whatever the number of frames.
pub struct FlashMeter {
    px: Vec<Pixel>,
    /// The pixels of the whole picture the area is a share of (the window watched can be a part of it).
    total: usize,
    step: f32,
    lut: [f32; 256],
    started: bool,
    last_t: u32,
    general: Events,
    red: Events,
}

impl FlashMeter {
    pub fn new(width: u32, height: u32) -> Result<Self, MeterError> {
        Self::with_cap(width, height, PIXEL_CAP)
    }

    /// A meter that may watch up to `cap` pixels (the keyboard's own picture is held to [`PIXEL_CAP`]; a `motionBg` is
    /// watched at the file's resolution, up to [`MOTION_PIXEL_CAP`]).
    pub fn with_cap(width: u32, height: u32, cap: usize) -> Result<Self, MeterError> {
        let n = (width as usize).saturating_mul(height as usize);
        if n == 0 || n > cap {
            return Err(MeterError::Size { width, height });
        }
        let mut lut = [0.0f32; 256];
        for (i, v) in lut.iter_mut().enumerate() {
            let c = i as f32 / 255.0;
            *v = if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        }
        Ok(Self { px: vec![Pixel { lum: Track::new(), red: Track::new() }; n], total: n, step: STEP_LUMINANCE, lut, started: false, last_t: 0, general: Events::new(), red: Events::new() })
    }

    /// The meter watches a window of a picture of `total` pixels: pixels outside it never change, so the share of the
    /// picture a flash covers is taken over `total`.
    #[must_use]
    pub fn of_total(mut self, total: usize) -> Self {
        self.total = total.max(self.px.len());
        self
    }

    /// The smallest change of relative luminance that counts (0.1, or a little less when a shader that drifts with the
    /// clock is in the picture).
    #[must_use]
    pub fn with_step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    /// The next frame, shown from `t_ms` on: sRGB, row by row. Times do not go back.
    pub fn push(&mut self, t_ms: u32, rgb: &[[u8; 3]]) -> Result<(), MeterError> {
        if rgb.len() != self.px.len() || (self.started && t_ms < self.last_t) {
            return Err(MeterError::Frame);
        }
        let first = !self.started;
        self.started = true;
        self.last_t = t_ms;
        let (mut up_l, mut down_l, mut up_r, mut down_r) = (0usize, 0usize, 0usize, 0usize);
        for (p, c) in self.px.iter_mut().zip(rgb) {
            let [r, g, b] = [f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0];
            let lum = 0.2126 * self.lut[usize::from(c[0])] + 0.7152 * self.lut[usize::from(c[1])] + 0.0722 * self.lut[usize::from(c[2])];
            let m = (r - g - b) * 320.0;
            let sum = r + g + b;
            let sat = sum > 0.0 && r / sum >= 0.8;
            if first {
                p.lum.ext = lum;
                p.red.ext = m;
                p.red.ext_sat = sat;
            } else {
                // WCAG: a general flash needs the darker of the two states under 0.80; a red flash needs a saturated red
                // on one side of the change.
                p.lum.step(t_ms, lum, false, self.step, |e, v, _, _| e.min(v) < DARK_LIMIT);
                p.red.step(t_ms, m, sat, STEP_RED, |_, _, e_sat, now_sat| e_sat || now_sat);
            }
            let recent = |t: &Track| t.last != NEVER && t_ms.saturating_sub(t.last) < TOGETHER_MS;
            let (l, r) = (recent(&p.lum), recent(&p.red));
            up_l += usize::from(l && p.lum.dir > 0);
            down_l += usize::from(l && p.lum.dir < 0);
            up_r += usize::from(r && p.red.dir > 0);
            down_r += usize::from(r && p.red.dir < 0);
        }
        let need = (AREA_SHARE * self.total as f32).ceil() as usize;
        self.general.see(t_ms, up_l, down_l, need);
        self.red.see(t_ms, up_r, down_r, need);
        Ok(())
    }

    #[must_use]
    pub fn finish(self) -> FlashReport {
        FlashReport { general_per_s: self.general.flashes(), red_per_s: self.red.flashes() }
    }
}

/// One tap of a typing pace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Letter,
    Space,
    Return,
    Delete,
    Pick,
    Mode,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Letter => "letters",
            Kind::Space => "the space key",
            Kind::Return => "the return key",
            Kind::Delete => "the delete key",
            Kind::Pick => "candidate picks",
            Kind::Mode => "mode changes",
        }
    }
}

/// What a list moves with: the triggers its timelines and emitters wait for, whether it has any motion at all.
#[derive(Clone, Debug, Default)]
pub struct Activity {
    pub moves: bool,
    /// Something moves with the clock alone (a looping timeline, an ambient, telemetry, the appear play).
    pub live: bool,
    triggers: u16,
    pub keys: Vec<u16>,
    key_areas: Vec<(u16, f32)>,
    pub view: (f32, f32),
    /// The lists differ from one tick to the next (a view that reads the clock): the idle scenario is watched.
    distinct: bool,
    /// Custom or built-in shader reads tap uniforms (`hitAge`, `pressAge`, `energy`, ...).
    taps_read: bool,
    /// Custom shader reads `mew_pressAge` (adds a simultaneous 4-key hold scenario).
    reads_press_age: bool,
    /// Non-clocked motion triggers or tap readers require tap/hold replay scenarios.
    reacts_to_taps: bool,
    /// A spinning ambient: no analytic instants, so the replay follows the display's 120 Hz.
    spin: bool,
    /// Durations (ms) of the list's timelines.
    durations: Vec<f32>,
    /// `(kind, speed, phase)` of the sine-driven ambients.
    ambients: Vec<(u8, f32, f32)>,
}

impl Activity {
    fn merge(&mut self, o: &Activity) {
        self.moves |= o.moves;
        self.live |= o.live;
        self.triggers |= o.triggers;
        self.reacts_to_taps |= o.reacts_to_taps;
        self.spin |= o.spin;
        for k in &o.keys {
            if !self.keys.contains(k) {
                self.keys.push(*k);
            }
        }
        for &(k, area) in &o.key_areas {
            if let Some(entry) = self.key_areas.iter_mut().find(|(id, _)| *id == k) {
                entry.1 = entry.1.max(area);
            } else {
                self.key_areas.push((k, area));
            }
        }
        self.durations.extend(&o.durations);
        self.ambients.extend(&o.ambients);
    }

    fn largest_keys(&self) -> Vec<u16> {
        if self.key_areas.is_empty() {
            return self.keys.iter().copied().take(MAX_TOUCHES).collect();
        }
        let mut sorted = self.key_areas.clone();
        sorted.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        sorted.into_iter().map(|(k, _)| k).take(MAX_TOUCHES).collect()
    }
}

/// Reads what the list animates (and the keys that press), or why it cannot be read.
pub fn activity(list: &[u8]) -> Result<Activity, MeterError> {
    let (header, ops) = OpIter::new_checked_max(list, usize::MAX >> 2, u16::MAX, 4).map_err(MeterError::Replay)?;
    let mut a = Activity { view: (f32::from(header.view_w_q) / 8.0, f32::from(header.view_h_q) / 8.0), ..Activity::default() };
    for op in ops {
        match op.opcode {
            OP_TIMELINE | OP_EMITTER if op.payload.len() > 1 => {
                if op.opcode == OP_TIMELINE && op.payload.len() >= 8 {
                    a.durations.push(f32::from_le_bytes([op.payload[4], op.payload[5], op.payload[6], op.payload[7]]).clamp(1.0, 60_000.0));
                }
                a.moves = true;
                a.triggers |= 1 << u16::from(op.payload[1]).min(15);
                a.live |= op.payload[1] <= 1;
            }
            OP_ANIM_AMBIENT | OP_ANIM_TELEMETRY => {
                a.moves = true;
                a.live = true;
                if op.opcode == OP_ANIM_AMBIENT && op.payload.len() == 28 {
                    let f = |at: usize| f32::from_le_bytes([op.payload[at], op.payload[at + 1], op.payload[at + 2], op.payload[at + 3]]);
                    a.spin |= op.payload[0] == 4;
                    a.ambients.push((op.payload[0], f(12), f(20)));
                }
            }
            // A shader is proven slow against the clock ([`shader_step`]) and so needs no replay for that; one that reads
            // the taps is replayed ([`measure_lists`]).
            OP_SHADE | OP_SHADE_RECT | OP_SHADER_DEF => {}
            OP_ANIM_KEY if op.payload.len() >= 2 => {
                let k = u16::from_le_bytes([op.payload[0], op.payload[1]]);
                if !a.keys.contains(&k) {
                    a.keys.push(k);
                }
                if op.payload.len() >= 20 {
                    let w = f32::from_le_bytes([op.payload[12], op.payload[13], op.payload[14], op.payload[15]]);
                    let h = f32::from_le_bytes([op.payload[16], op.payload[17], op.payload[18], op.payload[19]]);
                    let area = if w.is_finite() && h.is_finite() { (w * h).abs() } else { 0.0 };
                    if let Some(entry) = a.key_areas.iter_mut().find(|(id, _)| *id == k) {
                        entry.1 = entry.1.max(area);
                    } else {
                        a.key_areas.push((k, area));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(a)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TapMode {
    Idle,
    Tap(u32),
    Hold,
}

/// The typing paces a list is watched under, as (what is tapped, mode): `idle` always, then the keys its triggers
/// wait for, at each interval, every kind in turn when more than one is waited for, and a 4-key hold when `pressAge` is read.
fn scenarios(a: &Activity, thorough: bool) -> Vec<(Vec<Kind>, TapMode)> {
    let has = |t: u16| a.triggers & (1 << t) != 0;
    let mut kinds: Vec<Kind> = Vec::new();
    let mut add = |k: Kind| {
        if !kinds.contains(&k) {
            kinds.push(k);
        }
    };
    // `any key` (2) and `react` (10) answer to every key alike: one kind of tap stands for them.
    if has(2) || has(3) || has(10) {
        add(Kind::Letter);
    }
    if has(4) {
        add(Kind::Space);
    }
    if has(5) {
        add(Kind::Return);
    }
    if has(6) {
        add(Kind::Delete);
    }
    if has(7) {
        add(Kind::Pick);
    }
    if has(8) {
        add(Kind::Mode);
    }
    let mut out = Vec::new();
    if a.live || a.distinct || has(1) {
        out.push((Vec::new(), TapMode::Idle));
    }
    if a.distinct && !a.reacts_to_taps {
        return out;
    }
    // The motion that answers to typing without a trigger of its own (an `aim`, a lift) is watched under letters.
    if kinds.is_empty() {
        kinds.push(Kind::Letter);
    }
    // Watch the fastest pace (`INTERVALS[0]`) across all triggered kinds before slower paces so a flashing secondary trigger fails fast.
    for &k in &kinds {
        out.push((vec![k], TapMode::Tap(INTERVALS[0])));
    }
    if thorough {
        for (idx, &k) in kinds.iter().enumerate() {
            let extra: &[u32] = if kinds.len() > 1 && idx > 0 { &INTERVALS[1..2] } else { &INTERVALS[1..] };
            for &interval in extra {
                out.push((vec![k], TapMode::Tap(interval)));
            }
        }
    }
    if kinds.len() > 1 {
        for &interval in if thorough { &MIXED_INTERVALS[..] } else { &MIXED_INTERVALS[..1] } {
            out.push((kinds.clone(), TapMode::Tap(interval)));
        }
    }
    if a.reads_press_age {
        out.push((vec![Kind::Letter], TapMode::Hold));
    }
    out
}

/// Tap intervals tried, ms: 10 taps a second down to 3.3 and a 1.05 s interval crossing the 1000 ms shader cutoff.
const INTERVALS: [u32; 3] = [100, 300, 1050];
/// The paces a mix of several kinds of tap is watched at.
const MIXED_INTERVALS: [u32; 1] = [100];
/// The scenario runs this long: 1.5 s by default, extended to 1.8 s when tap shaders run to observe the 1000 ms expiry + re-hit.
const SCENARIO_MS: u32 = 1500;
const SCENARIO_TAP_MS: u32 = 1800;
const HOLD_END_MS: f32 = 600.0;
/// Base grids: 30 Hz default, non-harmonic 97 Hz when a tap shader runs, 120 Hz for spinning ambients.
const GRID_MS: f32 = 1000.0 / 30.0;
const GRID_TAP_SHADER_MS: f32 = 1000.0 / 97.0;
const GRID_SPIN_MS: f32 = 1000.0 / 120.0;
/// Scales tried, finest first: one raster pixel per point, then two and four points. A feature under two (four) points
/// wide is not resolved at the coarser ones; the share of the work cap each scenario has is what chooses, and what was
/// chosen is in the verdict.
const SCALES: [f32; 4] = [1.0, 0.5, 0.25, 0.125];

struct Taps {
    taps: Vec<(f32, Kind)>,
}

impl Taps {
    fn new(kinds: &[Kind], interval: Option<u32>, length: f32) -> Self {
        let mut taps = Vec::new();
        if let Some(i) = interval {
            let mut t = 0.0f32;
            let mut n = 0usize;
            while t <= length {
                taps.push((t, kinds[n % kinds.len()]));
                t += i as f32;
                n += 1;
            }
        }
        Self { taps }
    }

    /// The frame state at `t`: ages of what has been tapped (`< 0` = not yet), the key down now, the newest hit.
    fn at(&self, t: f32, keys: &[u16], held_keys: &[u16], mode: TapMode, length: f32) -> (FrameState, SceneFrame) {
        if mode == TapMode::Hold {
            let mut frame = FrameState { clock_ms: t, ..FrameState::default() };
            frame.tap_count = 1;
            frame.combo = 1;
            frame.energy = (-t / 300.0).exp();
            let active = t <= HOLD_END_MS;
            let up_ms = if active { -1.0 } else { HOLD_END_MS };
            for (slot, &ki) in frame.touches.iter_mut().zip(held_keys) {
                *slot = TouchSlot { key_index: ki, active, down_ms: 0.0, up_ms };
            }
            frame.recent_hits[0] = HitEvent { norm_x: 0.5, norm_y: 0.6, age_ms: t, key_index: held_keys.first().copied().unwrap_or(0) };
            let scene = SceneFrame {
                appear_age_ms: -1.0,
                key_age_ms: t,
                letter_age_ms: t,
                space_age_ms: -1.0,
                return_age_ms: -1.0,
                delete_age_ms: -1.0,
                pick_age_ms: -1.0,
                mode_age_ms: -1.0,
                dismiss_age_ms: -1.0,
            };
            return (frame, scene);
        }
        let idle = mode == TapMode::Idle;
        let last = |pred: &dyn Fn(Kind) -> bool| self.taps.iter().rev().find(|(tt, k)| *tt <= t && pred(*k)).map(|(tt, _)| t - tt);
        let age = |a: Option<f32>| a.unwrap_or(-1.0);
        let any = last(&|_| true);
        let count = self.taps.iter().filter(|(tt, _)| *tt <= t).count();
        let mut frame = FrameState { clock_ms: t, ..FrameState::default() };
        frame.tap_count = count as u32;
        frame.combo = count as u32;
        frame.energy = any.map_or(0.0, |a| (-a / 300.0).exp());
        frame.wpm = if count > 1 { (60_000.0 / (length / count as f32) / 5.0).min(200.0) } else { 0.0 };
        frame.return_age_ms = age(last(&|k| k == Kind::Return));
        frame.space_age_ms = age(last(&|k| k == Kind::Space));
        if let Some(a) = any {
            let i = count.saturating_sub(1);
            if !keys.is_empty() {
                let mut slot = TouchSlot { key_index: keys[i % keys.len()], active: a < 80.0, down_ms: t - a, up_ms: if a < 80.0 { -1.0 } else { t - a + 80.0 } };
                if slot.up_ms >= 0.0 && slot.up_ms > t {
                    slot.up_ms = -1.0;
                }
                frame.touches[0] = slot;
            }
            let at = [(0.5f32, 0.6f32), (0.25, 0.7), (0.78, 0.5)][i % 3];
            frame.recent_hits[0] = HitEvent { norm_x: at.0, norm_y: at.1, age_ms: a, key_index: keys.get(i % keys.len().max(1)).copied().unwrap_or(0) };
        }
        debug_assert!(MAX_TOUCHES >= 1 && MAX_RECENT_HITS >= 1);
        let scene = SceneFrame {
            appear_age_ms: if idle { t } else { -1.0 },
            key_age_ms: age(any),
            letter_age_ms: age(last(&|k| k == Kind::Letter)),
            space_age_ms: age(last(&|k| k == Kind::Space)),
            return_age_ms: age(last(&|k| k == Kind::Return)),
            delete_age_ms: age(last(&|k| k == Kind::Delete)),
            pick_age_ms: age(last(&|k| k == Kind::Pick)),
            mode_age_ms: age(last(&|k| k == Kind::Mode)),
            dismiss_age_ms: -1.0,
        };
        (frame, scene)
    }
}

/// The work a compile may still spend, and the way out: a count of units (the same on every platform) and the caller's
/// cancel check, polled between replays (a native caller passes a monotonic deadline, the wasm build the page's
/// `performance.now` test; `Instant` does not exist there).
pub struct Budget<'c> {
    work: u64,
    cancel: Option<&'c dyn Fn() -> bool>,
}

impl<'c> Budget<'c> {
    #[must_use]
    pub fn new(work: u64, cancel: Option<&'c dyn Fn() -> bool>) -> Self {
        Self { work, cancel }
    }

    /// Spends `n` units, or says why not.
    pub fn spend(&mut self, n: u64) -> Result<(), MeterError> {
        self.poll()?;
        if n > self.work {
            self.work = 0;
            return Err(MeterError::Budget);
        }
        self.work -= n;
        Ok(())
    }

    pub fn poll(&self) -> Result<(), MeterError> {
        if self.cancel.is_some_and(|c| c()) { Err(MeterError::Cancelled) } else { Ok(()) }
    }

    #[must_use]
    pub fn left(&self) -> u64 {
        self.work
    }
}

/// What the watching found of one list, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    pub report: FlashReport,
    /// The pace the worst flash came at (empty: nothing flashed).
    pub when: String,
    /// Work units spent.
    pub work: u64,
    /// The scale the replay was done at (0: nothing moved).
    pub scale: f32,
}


/// The instants a scenario is replayed at (ms, ascending): the grid, every tap and what follows it at the analytic
/// instants of the list's timelines (their durations, halves and quarters), and the extrema and zeros of each ambient's
/// sines.
fn instants(a: &Activity, taps: &Taps, mode: TapMode, length: f32) -> Vec<f32> {
    let step = if a.spin {
        GRID_SPIN_MS
    } else if a.taps_read && mode != TapMode::Idle {
        GRID_TAP_SHADER_MS
    } else {
        GRID_MS
    };
    let mut t: Vec<f32> = (0..=(length / step).ceil() as u32).map(|i| i as f32 * step).collect();
    for (at, _) in &taps.taps {
        t.push(*at);
        t.push(*at + 1.0);
        for d in &a.durations {
            t.extend([at + d, at + d * 0.5, at + d * 0.25, at + d * 0.75]);
        }
    }
    if mode == TapMode::Hold {
        t.extend([0.0, 1.0, HOLD_END_MS, HOLD_END_MS + 1.0]);
        for d in &a.durations {
            t.extend([*d, d * 0.5, d * 0.25, d * 0.75]);
        }
    }
    for &(kind, speed, phase) in &a.ambients {
        // sin(k t) with t = clock x speed + phase: extrema and zeros every pi / 2k of t.
        let ks: &[f32] = match kind {
            1 => &[2.0],
            2 => &[0.9, 0.7],
            3 => &[3.0],
            5 => &[2.2],
            6 => &[3.0],
            _ => &[],
        };
        if speed.abs() < 1.0e-6 {
            continue;
        }
        for k in ks {
            let quarter = std::f32::consts::FRAC_PI_2 / (k * speed.abs()) * 1000.0;
            let n = (length / quarter).ceil().min(4096.0) as u32;
            t.extend((0..=n).map(|i| (i as f32 * quarter - phase / speed.abs() * 1000.0).rem_euclid(length.max(1.0))));
        }
    }
    t.retain(|x| (0.0..=length).contains(x));
    t.sort_by(f32::total_cmp);
    t.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    t
}

/// Composites premultiplied sRGB over a flat backdrop (`0` black, `1` white), the window `[x0, y0, x1, y1)` only.
fn over_window(pixels: &[[f32; 4]], width: u32, win: [i32; 4], backdrop: f32, out: &mut Vec<[u8; 3]>) {
    out.clear();
    for y in win[1]..win[3] {
        for x in win[0]..win[2] {
            let [r, g, b, a] = pixels[y as usize * width as usize + x as usize];
            let q = |c: f32| ((c + backdrop * (1.0 - a)).clamp(0.0, 1.0) * 255.0).round() as u8;
            out.push([q(r), q(g), q(b)]);
        }
    }
}

/// Which list is on screen at `t`: a view that reads the clock is rebuilt at 30 Hz from `clock mod VIEW_CLOCK_PERIOD_MS`
/// (the contract of `view`), so the lists of a theme are one per tick and the clock of the theme goes round with them.
fn list_at<'l>(lists: &[&'l [u8]], t: f32) -> &'l [u8] {
    lists[(t / GRID_MS).floor() as usize % lists.len()]
}

/// Replays the lists of one variant (the whole keyboard as the host will draw it, one tone, one box; more than one list
/// only when a view reads the clock) under every typing pace its triggers wait for, on a black and on a white backdrop,
/// and reports the worst flashing. Everything that reaches the screen is in the one picture: keys, effects, views,
/// scrim, shaders. A list that moves with nothing is not replayed at all.
///
/// Per scenario a *dry* replay of the instants finds the window of the picture that can change (what is drawn after a
/// frame-reading op shaped its scope), the scale is the finest of [`SCALES`] whose estimated work fits its part of `cap`
/// (the coarsest only has to fit `budget`), and the replay draws only the window; the rest of the picture cannot change
/// and is not watched.
pub fn measure_lists(lists: &[&[u8]], budget: &mut Budget<'_>, cap: u64, thorough: bool) -> Result<Verdict, MeterError> {
    measure_lists_tone(lists, budget, cap, thorough, false)
}

/// [`measure_lists`] with the host tone (`dark`), setting `Rasterizer::dark` (`mew_dark` in custom shaders).
pub fn measure_lists_tone(lists: &[&[u8]], budget: &mut Budget<'_>, cap: u64, thorough: bool, dark: bool) -> Result<Verdict, MeterError> {
    let start = budget.left();
    let mut a = activity(lists[0])?;
    for l in &lists[1..] {
        let b = activity(l)?;
        a.merge(&b);
    }
    let mut worst = Verdict { report: FlashReport::default(), when: String::new(), work: 0, scale: 0.0 };
    let distinct = lists.iter().any(|l| *l != lists[0]);
    // Every shader is proven slow against the clock (or the compile refuses) whether or not the list moves otherwise; one
    // that answers the taps is replayed under them.
    let (step, taps_read, reads_press_age, any_shader) = shader_step(lists)?;
    // Shaders proven slow that answer no tap are drawn once, frozen, and the picture they gave is kept for every replay.
    let freeze = any_shader && !taps_read;
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::raster::ShaderCache::default()));
    if !(a.moves || distinct || taps_read) {
        return Ok(worst);
    }
    let reacts_to_taps = a.moves || taps_read;
    a.moves = true;
    a.distinct = distinct;
    a.taps_read = taps_read;
    a.reads_press_age = reads_press_age;
    a.reacts_to_taps = reacts_to_taps;
    let plan = scenarios(&a, thorough);
    // A scenario's share of what is left (and of this list's cap) is by the replays it asks for (its instants).
    let weight = |k: &[Kind], mode: TapMode| {
        let len = scenario_length(&a, lists.len(), mode);
        let iv = match mode {
            TapMode::Tap(ms) => Some(ms),
            TapMode::Idle | TapMode::Hold => None,
        };
        instants(&a, &Taps::new(k, iv, len), mode, len).len() as u64
    };
    let mut cap_left = cap;
    let mut remaining: u64 = plan.iter().map(|(k, mode)| weight(k, *mode)).sum();
    for (kinds, mode) in plan {
        let mine = weight(&kinds, mode);
        let share = (u128::from(cap_left.min(budget.left())) * u128::from(mine) / u128::from(remaining.max(1))) as u64;
        remaining -= mine;
        let before_left = budget.left();
        let rep = run_scenario(lists, &a, &kinds, mode, Frozen { step, on: freeze, dark, cache: &cache }, budget, share);
        cap_left = cap_left.saturating_sub(before_left.saturating_sub(budget.left()));
        let Some(rep) = rep? else {
            if worst.report.worst() > 3.0 {
                break;
            }
            return Err(MeterError::Budget);
        };
        worst.scale = worst.scale.max(rep.1);
        if rep.0.worst() > worst.report.worst() {
            worst.when = match mode {
                TapMode::Idle => "with nothing pressed".to_string(),
                TapMode::Hold => "while holding 4 keys".to_string(),
                TapMode::Tap(ms) => format!("with {} pressed every {ms} ms", kinds.iter().map(|k| k.name()).collect::<Vec<_>>().join(", ")),
            };
        }
        worst.report.merge(rep.0);
    }
    worst.work = start - budget.left();
    Ok(worst)
}

/// Verdicts [`measure_lists_tone`] already reached in this process, by [`verdict_key`]. The studio recompiles the same
/// scene on every edit that leaves what the gate replays alone (a key's place, a name), and the replay is nearly the
/// whole cost of such a compile: seconds, tens of seconds for a clock-driven view. A refusal is kept like a pass; a
/// cancelled measuring judged nothing and is never kept.
static VERDICTS: std::sync::Mutex<super::Lru<[u8; 32], Result<Verdict, MeterError>>> = std::sync::Mutex::new(super::Lru::new(VERDICT_CAP));
/// A dozen or so compiles of a heavy theme (one verdict per box, tone and env pick it measures); a few kilobytes.
const VERDICT_CAP: usize = 64;

fn verdicts() -> std::sync::MutexGuard<'static, super::Lru<[u8; 32], Result<Verdict, MeterError>>> {
    // A poisoned lock only means another compile panicked; an entry is put whole under the lock.
    VERDICTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Everything [`measure_lists_tone`] reads, hashed (SHA-256): each list's bytes and which lists are the same list
/// (`run_scenario` skips an instant whose list is the one before it by address), the budget left and the cap (the scale
/// and each scenario's share follow from them), `thorough` and the tone. The meter reads nothing else: its raster has
/// no font, image or clock state outside the list. The crate version keeps one build's key from answering for another's
/// meter.
fn verdict_key(lists: &[&[u8]], left: u64, cap: u64, thorough: bool, dark: bool) -> [u8; 32] {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    h.update(b"meowpuut-kdl flash verdict\0");
    h.update(env!("CARGO_PKG_VERSION").as_bytes());
    h.update([0, u8::from(thorough), u8::from(dark)]);
    h.update(left.to_le_bytes());
    h.update(cap.to_le_bytes());
    h.update((lists.len() as u64).to_le_bytes());
    for (i, list) in lists.iter().enumerate() {
        let same_address = lists[..i].iter().position(|l| l.as_ptr() == list.as_ptr()).unwrap_or(i);
        h.update((same_address as u64).to_le_bytes());
        match lists[..i].iter().position(|l| l.as_ptr() == list.as_ptr() && l.len() == list.len()) {
            Some(j) => {
                h.update([1]);
                h.update((j as u64).to_le_bytes());
            }
            None => {
                h.update([0]);
                h.update((list.len() as u64).to_le_bytes());
                h.update(list);
            }
        }
    }
    h.finalize().into()
}

/// [`measure_lists_tone`] through [`VERDICTS`]: a scene measured before is answered with its verdict, and its work is
/// spent again so the variants after it get the same share they got when it was replayed.
pub(crate) fn measure_lists_tone_cached(lists: &[&[u8]], budget: &mut Budget<'_>, cap: u64, thorough: bool, dark: bool) -> Result<Verdict, MeterError> {
    let key = verdict_key(lists, budget.left(), cap, thorough, dark);
    let known = verdicts().get(&key).cloned();
    if let Some(known) = known {
        let v = known?;
        // Also asks the caller's cancel check, as a replay would.
        budget.spend(v.work)?;
        return Ok(v);
    }
    let measured = measure_lists_tone(lists, budget, cap, thorough, dark);
    if !matches!(measured, Err(MeterError::Cancelled)) {
        verdicts().put(key, measured.clone());
    }
    measured
}

/// [`measure_lists`] for a list that does not change with the view clock.
pub fn measure_list(list: &[u8], budget: &mut Budget<'_>) -> Result<Verdict, MeterError> {
    measure_lists(&[list], budget, budget.left(), true)
}

/// How long a scenario runs: the whole period of a clock-driven view with nothing pressed, else the scenario's own length.
fn scenario_length(a: &Activity, lists: usize, mode: TapMode) -> f32 {
    let base = if a.taps_read && mode != TapMode::Hold { SCENARIO_TAP_MS as f32 } else { SCENARIO_MS as f32 };
    if lists > 1 && mode == TapMode::Idle { (lists as f32 * GRID_MS).max(base) + 1000.0 } else { base }
}

/// The meter's step and the shader freezing of one measuring.
struct Frozen<'c> {
    step: f32,
    on: bool,
    dark: bool,
    cache: &'c std::rc::Rc<std::cell::RefCell<crate::raster::ShaderCache>>,
}

impl Frozen<'_> {
    fn rasterizer(&self, view: (f32, f32), scale: f32) -> Rasterizer<'static> {
        let mut r = Rasterizer::new(view.0, view.1, scale, None);
        r.freeze_shaders = self.on;
        r.block_shaders = true;
        r.dark = self.dark;
        r.shader_cache = std::rc::Rc::clone(self.cache);
        r
    }
}

fn run_scenario(lists: &[&[u8]], a: &Activity, kinds: &[Kind], mode: TapMode, fz: Frozen<'_>, budget: &mut Budget<'_>, share: u64) -> Result<Option<(FlashReport, f32)>, MeterError> {
    let idle = mode == TapMode::Idle;
    let iv = match mode {
        TapMode::Tap(ms) => Some(ms),
        TapMode::Idle | TapMode::Hold => None,
    };
    let length = scenario_length(a, lists.len(), mode);
    let taps = Taps::new(kinds, iv, length);
    let all = instants(a, &taps, mode, length);
    let held_keys = if mode == TapMode::Hold { a.largest_keys() } else { Vec::new() };
    let frame_at = |t: f32| taps.at(t, &a.keys, &held_keys, mode, length);
    // A picture that cannot differ from the last one is not drawn again: no tap in play, nothing on the clock, the same
    // list (a clock-driven view between two of its sampled ticks).
    let mut times = Vec::with_capacity(all.len());
    let mut prev_key: Option<(usize, Vec<u8>)> = None;
    for &t in &all {
        let (frame, scene) = frame_at(t);
        // The appear age runs on its own clock: it is part of the picture only for a list with an appear play (trigger 1).
        let scene_key = if a.triggers & 2 != 0 || !idle { format!("{scene:?}") } else { String::new() };
        let key = (list_at(lists, t).as_ptr() as usize, format!("{:?}{scene_key}", (frame.tap_count, frame.touches[0].active)).into_bytes());
        if !a.live && idle && prev_key.as_ref() == Some(&key) {
            continue;
        }
        prev_key = Some(key);
        times.push(t);
    }
    // One dry replay per instant, at the cheapest scale, finds the window (what is drawn after a frame-reading op shaped
    // its scope, over every instant) and the busiest instant.
    let mut win: Option<[i32; 4]> = None;
    let (mut busiest, mut busiest_px) = (times[0], 0i64);
    for &t in &times {
        let (frame, scene) = frame_at(t);
        let mut r = fz.rasterizer(a.view, DRY_SCALE);
        r.dry = true;
        r.scene = scene;
        r.replay(list_at(lists, t), &frame).map_err(MeterError::Replay)?;
        budget.spend(DRY_FIXED_UNITS + r.dry_steps())?;
        check_drawn(&r)?;
        if let Some(d) = r.dirty() {
            let area = i64::from(d[2] - d[0]) * i64::from(d[3] - d[1]);
            if area > busiest_px {
                (busiest, busiest_px) = (t, area);
            }
            win = Some(win.map_or(d, |w| [w[0].min(d[0]), w[1].min(d[1]), w[2].max(d[2]), w[3].max(d[3])]));
        }
    }
    let Some(dry_win) = win else { return Ok(Some((FlashReport::default(), 0.0))) };
    let mut chosen = None;
    for scale in SCALES {
        // The window at this scale, in its pixels, a couple of pixels wider than what was drawn.
        let k = scale / DRY_SCALE;
        let probe = fz.rasterizer(a.view, scale);
        let w = [
            ((dry_win[0] as f32 * k).floor() as i32 - 2).max(0),
            ((dry_win[1] as f32 * k).floor() as i32 - 2).max(0),
            (((dry_win[2] as f32 * k).ceil() as i32) + 2).min(probe.width_px as i32),
            (((dry_win[3] as f32 * k).ceil() as i32) + 2).min(probe.height_px as i32),
        ];
        // What a replay costs varies with the taps in play (a burst's particles, a ripple's rings): the mean of dry replays
        // at a dozen instants and the busiest one, with a quarter over, stands for them all.
        let mut probes: Vec<f32> = (0..12).map(|i| times[i * times.len() / 12]).collect();
        probes.push(busiest);
        let mut work_sum = 0u64;
        for &t in &probes {
            let mut probe = fz.rasterizer(a.view, scale);
            probe.set_window(w);
            probe.dry = true;
            let (frame, scene) = frame_at(t);
            probe.scene = scene;
            probe.replay(list_at(lists, t), &frame).map_err(MeterError::Replay)?;
            budget.spend(DRY_FIXED_UNITS + probe.dry_steps())?;
            work_sum += probe.work();
        }
        let probe_work = work_sum / probes.len() as u64 * 5 / 4;
        let px = ((w[2] - w[0]).max(0) * (w[3] - w[1]).max(0)) as usize;
        // One sample costs its raster loops, the meter's pass over the window and the replay's fixed part.
        let per_sample = probe_work + px as u64 * WORK_PER_METER_PIXEL_HALVES + REPLAY_FIXED_UNITS;
        let est = per_sample.saturating_mul(times.len() as u64);
        // Finer is only taken while it stays cheap: a share is never spent down to its last unit on resolution (the
        // estimate is of the busiest instant, but a tap's burst costs more at others), so the margin is 4x at one pixel
        // a point, 2x at two points, none at four and under.
        let margin = if scale >= 1.0 { 4 } else if scale >= 0.5 { 2 } else { 1 };
        // A share only rations resolution. The coarsest scale is the last chance to judge at all, so it may use whatever
        // the compile still has: over a share the theme would be refused unwatched with budget left over.
        let ceiling = if scale <= SCALES[SCALES.len() - 1] { budget.left() } else { share };
        if px <= PIXEL_CAP && est.saturating_mul(margin) <= ceiling.min(budget.left()) {
            chosen = Some((scale, w, px));
            break;
        }
    }
    // Nothing fits this scenario's budget at any scale: nothing was spent, and the caller decides.
    let Some((scale, win, px)) = chosen else { return Ok(None) };
    let (ww, wh) = ((win[2] - win[0]) as u32, (win[3] - win[1]) as u32);
    let total = {
        let r = Rasterizer::new(a.view.0, a.view.1, scale, None);
        (r.width_px * r.height_px) as usize
    };
    debug_assert!(px <= total);
    let mut meters = [FlashMeter::new(ww, wh)?.of_total(total).with_step(fz.step), FlashMeter::new(ww, wh)?.of_total(total).with_step(fz.step)];
    let (mut black, mut white) = (Vec::new(), Vec::new());
    for &t in &times {
        let (frame, scene) = frame_at(t);
        let list = list_at(lists, t);
        let mut r = fz.rasterizer(a.view, scale);
        r.set_window(win);
        r.scene = scene;
        r.replay(list, &frame).map_err(MeterError::Replay)?;
        budget.spend(r.work() + px as u64 * WORK_PER_METER_PIXEL_HALVES + REPLAY_FIXED_UNITS)?;
        over_window(r.pixels(), r.width_px, win, 0.0, &mut black);
        over_window(r.pixels(), r.width_px, win, 1.0, &mut white);
        meters[0].push(t as u32, &black)?;
        meters[1].push(t as u32, &white)?;
    }
    let [mb, mw] = meters;
    let mut rep = mb.finish();
    rep.merge(mw.finish());
    Ok(Some((rep, scale)))
}

/// The luminance step the meter counts for these lists: every shader the lists carry is proven slow against the clock
/// ([`crate::shader_proof`]) or the compile refuses (`E-FLK-002`, with what to change); a proven shader that drifts
/// with the clock lowers the step from 0.1 to 0.08, which absorbs what its drift adds inside one flash's own span.
fn shader_step(lists: &[&[u8]]) -> Result<(f32, bool, bool, bool), MeterError> {
    use crate::shader_proof::{builtin_proof, builtin_refusal, prove};
    let (mut step, mut taps_read, mut reads_press_age, mut any) = (STEP_LUMINANCE, false, false, false);
    let mut seen = std::collections::HashSet::new();
    for list in lists {
        let (_, ops) = OpIter::new_checked_max(list, usize::MAX >> 2, u16::MAX, 4).map_err(MeterError::Replay)?;
        for op in ops.filter(|o| o.opcode == OP_SHADER_DEF && o.payload.len() >= 16) {
            if !seen.insert((op.flags, op.payload)) {
                continue;
            }
            let p = op.payload;
            let kind = p[2];
            let q8 = |at: usize| f32::from(u16::from_le_bytes([p[at], p[at + 1]])) / 256.0;
            let proof = if kind == 16 {
                // The text travels once per target; the one the raster runs is the GLSL (`flags & 3 == 2`).
                if op.flags & 3 != 2 {
                    continue;
                }
                let len = usize::from(u16::from_le_bytes([p[14], p[15]]));
                let text = p.get(16..16 + len).and_then(|b| core::str::from_utf8(b).ok()).ok_or_else(|| MeterError::Shader("a shader that is not UTF-8".into()))?;
                let program = crate::ref_shader::Program::parse(text).map_err(|e| MeterError::Shader(format!("a shader the gate cannot read ({e}), so it cannot be shown to stay within 3 flashes a second")))?;
                prove(&program).map_err(|r| r.to_string())
            } else {
                let (speed, intensity) = (q8(8), q8(10));
                builtin_proof(kind, f32::from(p[3]) / 255.0, speed, intensity, q8(12)).map_err(|r| builtin_refusal(kind, speed, intensity, &r))
            };
            let proof = proof.map_err(MeterError::Shader)?;
            any = true;
            taps_read |= proof.reads_taps;
            reads_press_age |= proof.reads_press_age;
            if proof.uses_clock {
                step = STEP_LUMINANCE_WITH_SHADER;
            }
        }
    }
    Ok((step, taps_read, reads_press_age, any))
}

/// What the meter's pass over the window costs, in units per pixel *per backdrop* in halves: a pixel is a compare and a
/// few flops against a raster pixel's blend and sdf (measured ~0.4 of a unit), so the two backdrops together cost one.
const WORK_PER_METER_PIXEL_HALVES: u64 = 1;
/// What a replay costs before it fills a pixel (the op walk, the buffer, the prescan: measured 1.2-1.4 ms at 0.25 scale,
/// about 20 000 units at the 15-30 M units a second those lists run at), and a dry one without the buffer.
const REPLAY_FIXED_UNITS: u64 = 4_000;
const DRY_FIXED_UNITS: u64 = 1_500;
/// The scale the window is found at: the cheapest that draws a point at all.
const DRY_SCALE: f32 = 0.25;

fn check_drawn(r: &Rasterizer<'_>) -> Result<(), MeterError> {
    if r.undrawn_shaders.is_empty() && r.undrawn_emitters == 0 && r.undrawn_ops.is_empty() {
        return Ok(());
    }
    Err(MeterError::Undrawn(format!(
        "an animated part of the theme (shader {:?}, author particles {}, ops {:?})",
        r.undrawn_shaders, r.undrawn_emitters, r.undrawn_ops
    )))
}

/// One keyboard box in one tone, watched under a `motionBg`. The list is replayed three times with the file's picture
/// replaced by nothing, by opaque black and by opaque white: what lies under the picture (the deck's own fill) and what
/// lies over it (the scrim, the keys, whatever is translucent) follow from the three, and each frame of the file is then
/// put between them at the file's own resolution, cropped into the box as the host's `Cover` fit does.
struct MotionTarget {
    label: String,
    w: u32,
    h: u32,
    /// With the picture opaque black: the layers above it, premultiplied sRGB.
    over: Vec<[f32; 4]>,
    /// The share of the picture that shows through the layers above it (white minus black).
    through: Vec<f32>,
    /// With no picture: `final - over` per colour, and for alpha `final_a - (1 - through)`: what the picture's own
    /// transparency lets of the deck's fill show.
    base: Vec<[f32; 4]>,
    /// The file's pixel under each of the target's.
    source: Vec<u32>,
    meters: [FlashMeter; 2],
    out: [Vec<[u8; 3]>; 2],
}

/// Watches a `motionBg` file as it will look under the keyboard: every frame goes to every box and tone the compile
/// checks, over the real deck, and no frame is kept.
pub struct MotionWatch {
    targets: Vec<MotionTarget>,
    frame: (u16, u16),
    t_ms: f32,
}

/// The slot the list streams its `motionBg` into (`IMAGE_DEF` kind 1), if it has one.
fn stream_slot(list: &[u8]) -> Result<Option<u16>, MeterError> {
    let (_, ops) = OpIter::new_checked_max(list, usize::MAX >> 2, u16::MAX, 4).map_err(MeterError::Replay)?;
    Ok(ops.filter(|o| o.opcode == OP_IMAGE_DEF && o.payload.len() >= 8 && u16::from_le_bytes([o.payload[6], o.payload[7]]) == 1).map(|o| u16::from_le_bytes([o.payload[0], o.payload[1]])).next())
}

fn replay_with(list: &[u8], view: (f32, f32), scale: f32, slot: Option<u16>, frame: (u16, u16), rgba: [u8; 4]) -> Result<Rasterizer<'static>, MeterError> {
    let mut r = Rasterizer::new(view.0, view.1, scale, None);
    if let Some(slot) = slot {
        let n = usize::from(frame.0) * usize::from(frame.1);
        r.set_particle_texture(ParticleShape::Image, slot, ParticleTexture { width: u32::from(frame.0), height: u32::from(frame.1), rgba: rgba.repeat(n) });
    }
    r.replay(list, &FrameState::default()).map_err(MeterError::Replay)?;
    if !r.undrawn_shaders.is_empty() || r.undrawn_emitters > 0 {
        return Err(MeterError::Undrawn(format!("an animated part of the theme (shader {:?}, author particles {}) under its motionBg", r.undrawn_shaders, r.undrawn_emitters)));
    }
    Ok(r)
}

/// Points a source pixel covers when the picture fills `view`.
fn motion_cover(view: (f32, f32), frame: (u16, u16)) -> f32 {
    (view.0 / f32::from(frame.0)).max(view.1 / f32::from(frame.1))
}

/// One source pixel per raster pixel where the picture is shown.
fn motion_scale(cover: f32) -> f32 {
    (1.0 / cover).clamp(0.05, 8.0)
}

/// What [`MotionWatch::frame`] spends on one frame of a target of `w` x `h` raster pixels: both backdrops' meters.
fn motion_target_work(w: u32, h: u32) -> u64 {
    2 * u64::from(w) * u64::from(h) * WORK_PER_MOTION_PIXEL
}

/// What [`MotionWatch::frame`] will spend on one frame of a `frame`-sized file for one deck drawn into `view`.
#[cfg(feature = "motion-decode")]
pub(crate) fn motion_frame_work(view: (f32, f32), frame: (u16, u16)) -> u64 {
    let (w, h) = Rasterizer::size_px(view.0, view.1, motion_scale(motion_cover(view, frame)));
    motion_target_work(w, h)
}

impl MotionWatch {
    /// `decks`: the keyboard list of each (box, tone) with its label and view box. `frame` is the file's size.
    pub fn new(decks: &[(String, &[u8], (f32, f32))], frame: (u16, u16)) -> Result<Self, MeterError> {
        let (fw, fh) = (f32::from(frame.0), f32::from(frame.1));
        let mut targets = Vec::new();
        for (label, list, (vw, vh)) in decks {
            let cover = motion_cover((*vw, *vh), frame);
            let scale = motion_scale(cover);
            let slot = stream_slot(list)?;
            let none = replay_with(list, (*vw, *vh), scale, slot, frame, [0; 4])?;
            let black = replay_with(list, (*vw, *vh), scale, slot, frame, [0, 0, 0, 255])?;
            let white = replay_with(list, (*vw, *vh), scale, slot, frame, [255; 4])?;
            let (w, h) = (none.width_px, none.height_px);
            let over = black.pixels().to_vec();
            let through: Vec<f32> = white.pixels().iter().zip(&over).map(|(a, b)| ((a[0] - b[0] + a[1] - b[1] + a[2] - b[2]) / 3.0).clamp(0.0, 1.0)).collect();
            let base = none.pixels().iter().zip(&over).zip(&through).map(|((f, o), k)| [f[0] - o[0], f[1] - o[1], f[2] - o[2], f[3] - (1.0 - k)]).collect();
            let (x0, y0) = ((fw - vw / cover) / 2.0, (fh - vh / cover) / 2.0);
            let source = (0..h)
                .flat_map(|y| (0..w).map(move |x| (x, y)))
                .map(|(x, y)| {
                    let sx = (((x as f32 + 0.5) * vw / w as f32) / cover + x0).clamp(0.0, fw - 1.0) as u32;
                    let sy = (((y as f32 + 0.5) * vh / h as f32) / cover + y0).clamp(0.0, fh - 1.0) as u32;
                    sy * u32::from(frame.0) + sx
                })
                .collect();
            targets.push(MotionTarget {
                label: label.clone(),
                w,
                h,
                over,
                through,
                base,
                source,
                meters: [FlashMeter::with_cap(w, h, MOTION_PIXEL_CAP)?, FlashMeter::with_cap(w, h, MOTION_PIXEL_CAP)?],
                out: [Vec::new(), Vec::new()],
            });
        }
        Ok(Self { targets, frame, t_ms: 0.0 })
    }

    /// The next frame of the file: `rgba` straight alpha, shown for `delay_ms`; the pixels watched are spent from `budget`.
    pub fn frame(&mut self, delay_ms: f32, w: u16, h: u16, rgba: &[u8], budget: &mut Budget<'_>) -> Result<(), MeterError> {
        if (w, h) != self.frame || rgba.len() != usize::from(w) * usize::from(h) * 4 {
            return Err(MeterError::Frame);
        }
        let cost: u64 = self.targets.iter().map(|t| motion_target_work(t.w, t.h)).sum();
        budget.spend(cost)?;
        let t = self.t_ms as u32;
        for target in &mut self.targets {
            for (m, backdrop) in [0.0f32, 1.0].into_iter().enumerate() {
                let out = &mut target.out[m];
                out.clear();
                for i in 0..target.source.len() {
                    let s = target.source[i] as usize * 4;
                    let ia = f32::from(rgba[s + 3]) / 255.0;
                    let (o, k, b) = (&target.over[i], target.through[i], &target.base[i]);
                    // The picture over the deck's fill, seen through what lies above it.
                    let alpha = 1.0 - k + k * ia + b[3] * (1.0 - ia);
                    let q = |c: usize| {
                        let pic = f32::from(rgba[s + c]) / 255.0 * ia;
                        ((o[c] + k * pic + b[c] * (1.0 - ia) + backdrop * (1.0 - alpha)).clamp(0.0, 1.0) * 255.0).round() as u8
                    };
                    out.push([q(0), q(1), q(2)]);
                }
                target.meters[m].push(t, out)?;
            }
        }
        self.t_ms += delay_ms.max(MOTION_MIN_DELAY_MS);
        Ok(())
    }

    /// Time watched so far.
    #[must_use]
    pub fn watched_ms(&self) -> f32 {
        self.t_ms
    }

    /// The worst report and the box and tone it was seen in.
    #[must_use]
    pub fn finish(self) -> (FlashReport, String) {
        let (mut worst, mut label) = (FlashReport::default(), String::new());
        for t in self.targets {
            let [a, b] = t.meters;
            let mut rep = a.finish();
            rep.merge(b.finish());
            if rep.worst() > worst.worst() {
                label = t.label;
            }
            worst.merge(rep);
        }
        (worst, label)
    }
}

/// A frame shown for less than this is watched as if shown for this long (a host reads a 0 delay as slow; 10 ms is the
/// fastest a gif can say).
const MOTION_MIN_DELAY_MS: f32 = 10.0;

/// How many times the file is played to cover [`MOTION_WATCH_MS`], given one lap's length.
#[must_use]
pub fn motion_laps(lap_ms: f32) -> u32 {
    let lap = lap_ms.max(MOTION_MIN_DELAY_MS);
    if lap >= MOTION_WATCH_MS { 1 } else { ((MOTION_WATCH_MS / lap).ceil() as u32).clamp(2, MOTION_MAX_LAPS) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(n: usize, v: u8) -> Vec<[u8; 3]> {
        vec![[v, v, v]; n]
    }

    fn run(frames: &[(u32, Vec<[u8; 3]>)], w: u32, h: u32) -> FlashReport {
        let mut m = FlashMeter::new(w, h).unwrap();
        for (t, f) in frames {
            m.push(*t, f).unwrap();
        }
        m.finish()
    }

    #[test]
    fn a_whole_picture_strobing_is_counted_and_a_corner_is_not() {
        let n = 100usize;
        // 10 Hz black/white over everything: 10 flashes a second.
        let strobe: Vec<(u32, Vec<[u8; 3]>)> = (0..30).map(|i| (i * 50, flat(n, if i % 2 == 0 { 0 } else { 255 }))).collect();
        assert!(run(&strobe, 10, 10).general_per_s > 3.0);
        // The same strobe in a 5 % corner is under the area.
        let corner: Vec<(u32, Vec<[u8; 3]>)> = (0..30)
            .map(|i| {
                let mut f = flat(n, 128);
                for px in f.iter_mut().take(5) {
                    *px = if i % 2 == 0 { [0; 3] } else { [255; 3] };
                }
                (i * 50, f)
            })
            .collect();
        assert_eq!(run(&corner, 10, 10).general_per_s, 0.0);
    }

    #[test]
    fn the_darker_side_must_be_under_point_eight() {
        // 0.87 <-> 1.0 relative luminance: a change over 10 %, both sides bright: not a general flash.
        let n = 64usize;
        let bright: Vec<(u32, Vec<[u8; 3]>)> = (0..30).map(|i| (i * 50, flat(n, if i % 2 == 0 { 240 } else { 255 }))).collect();
        assert_eq!(run(&bright, 8, 8).general_per_s, 0.0);
        let dim: Vec<(u32, Vec<[u8; 3]>)> = (0..30).map(|i| (i * 50, flat(n, if i % 2 == 0 { 120 } else { 200 }))).collect();
        assert!(run(&dim, 8, 8).general_per_s > 3.0);
    }

    #[test]
    fn a_ramp_with_small_notches_still_counts() {
        // Luminance climbs in 8 % steps with a 1 % step back each time, and falls again: a flash every 150 ms.
        let n = 64usize;
        let v = [0u8, 60, 58, 120, 118, 60, 58, 0];
        let frames: Vec<(u32, Vec<[u8; 3]>)> = (0..64).map(|i| (i * 20, flat(n, v[(i % 8) as usize]))).collect();
        assert!(run(&frames, 8, 8).general_per_s > 3.0);
    }

    #[test]
    fn red_flashes_are_counted_apart_from_luminance() {
        let n = 64usize;
        // Saturated red and a grey of the same luminance: no luminance flash, a red one.
        let red = [200u8, 0, 0];
        let grey_v = (255.0 * ((0.2126 * (200.0f32 / 255.0).powf(2.2)) / 1.0).powf(1.0 / 2.2)).round() as u8;
        let frames: Vec<(u32, Vec<[u8; 3]>)> = (0..30).map(|i| (i * 50, vec![if i % 2 == 0 { red } else { [grey_v; 3] }; n])).collect();
        let r = run(&frames, 8, 8);
        assert!(r.red_per_s > 3.0, "{r:?}");
        assert!(r.general_per_s <= 3.0, "{r:?}");
    }

    #[test]
    fn a_checkerboard_and_its_inverse_flash_every_pixel_though_the_mean_does_not_move() {
        let n = 64usize;
        let board = |inv: bool| -> Vec<[u8; 3]> { (0..n).map(|i| { let on = ((i % 8) + (i / 8)) % 2 == 0; let v = if on != inv { 255 } else { 0 }; [v; 3] }).collect() };
        let frames: Vec<(u32, Vec<[u8; 3]>)> = (0..30).map(|i| (i * 50, board(i % 2 == 1))).collect();
        assert!(run(&frames, 8, 8).general_per_s > 3.0);
    }

    #[test]
    fn flashes_of_two_sources_in_one_second_add() {
        let a = FlashReport { general_per_s: 2.0, red_per_s: 0.0 };
        let b = FlashReport { general_per_s: 2.0, red_per_s: 1.0 };
        // each is under 3 a second alone, and 4 together is over
        assert!(a.worst() <= 3.0 && b.worst() <= 3.0 && a.plus(b).worst() > 3.0);
    }

    #[test]
    fn the_meter_refuses_a_picture_it_cannot_afford_and_a_frame_out_of_order() {
        assert!(matches!(FlashMeter::new(600, 600), Err(MeterError::Size { .. })));
        let mut m = FlashMeter::new(4, 4).unwrap();
        m.push(100, &flat(16, 0)).unwrap();
        assert_eq!(m.push(50, &flat(16, 0)), Err(MeterError::Frame));
        assert_eq!(m.push(200, &flat(15, 0)), Err(MeterError::Frame));
    }
}
