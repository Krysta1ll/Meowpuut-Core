//! What the world does when it is excited, and for a line sent (Kotlin
//! `GlyphSpectacle`): the wind that comes on harder the faster the person types,
//! the cats that run and kick up dust, the storm of type that sweeps the sky, a
//! firework of type over the horizon (by day a flock of birds put to flight), and
//! the birds that settle on the candidates and are startled off by new ones (iOS
//! 1.3.0's pixel birds: a margin of paper round each, the eye in paper).
//!
//! Nothing here is stored but the ticks each effect began at: every glyph is a
//! function of that and of the tick. Only the speed of typing is looked at,
//! never what was typed.

use crate::noise::{h2, q};

/// A grain of dust a running cat kicks up, in points on the front layer.
#[derive(Clone, Debug, PartialEq)]
pub struct DustDraw {
    pub ch: char,
    pub x: f64,
    pub y: f64,
    pub alpha: f32,
    pub size: i32,
}

/// A glyph the world throws into the air: where it stands, how large its type is, and whether it is the red one.
#[derive(Clone, Debug, PartialEq)]
pub struct FxGlyph {
    pub ch: char,
    pub x: f64,
    pub y: f64,
    pub size: i32,
    pub red: bool,
}

/// The world's moment, as the spectacle needs it: whether any of it may happen
/// (a moving picture, not the lightest level, not the safe drawing), and the tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub on: bool,
    pub tick: i32,
}

pub const NEVER: i32 = -1_000_000_000;
/// Keys per second at which the wind begins to rise, and at which it is as hard as it gets.
pub const CALM: f64 = 4.0;
pub const FRANTIC: f64 = 12.0;
/// Keys per second at which the cats run.
pub const HURRY: f64 = 7.0;
/// Ticks of running (three seconds) before the storm, ticks it lasts, and the pause before another.
pub const STORM_AFTER: i32 = 36;
pub const STORM: i32 = 15;
pub const STORM_GAP: i32 = 12 * 30;
pub const STORM_COUNT: i32 = 110;
/// Ticks the rocket climbs, and the whole of a firework or flock.
pub const ROCKET: i32 = 3;
pub const BURST: i32 = 13;
pub const DUST_LIFE: i32 = 6;
const DUST: [char; 5] = ['・', '˙', '､', ',', '゜'];
/// Ticks a bird glides down onto a word, and the ticks after new candidates before it sits (the glide starts after two).
pub const LAND: i32 = 8;
pub const SETTLE: i32 = LAND + 2;
/// Ticks of the flight of a bird put to flight: two or three beats on the spot, then away.
pub const FLY: i32 = 14;
/// Birds in the day's flock (iOS `paintFlock`).
pub const FLOCK: i32 = 14;
/// From this much stir on (0..1, as iOS `gust`) the wind's lines race across the sky.
pub const WIND_FROM: f64 = 0.25;

/// A bird sitting, 9 × 6, two points a pixel: `X` ink, `o` the eye in paper (iOS `paintPerched`). Facing right.
pub const PERCHED_BIRD: [&str; 6] = [".....XXX.", "....XXoXX", "X..XXXXX.", "XXXXXXXX.", ".XXXXXX..", "...X.X..."];
/// A bird flying, 7 × 4, its wings up and down by turns (iOS `Flyers`).
pub const FLYER_UP: [&str; 4] = ["X.....X", ".X...X.", "..XXX..", "...XX.."];
pub const FLYER_DOWN: [&str; 4] = ["...XX..", "..XXX..", ".X...X.", "X.....X"];

/// How a bird is drawn this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BirdPose {
    /// On a word: its feet on `y`, centred on `x`.
    Sitting,
    /// In the air, centred on (`x`, `y`).
    WingsUp,
    WingsDown,
}

/// A bird in the picture: where, how, which way it faces (1 right, -1 left), and how many points a pixel of it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BirdDraw {
    pub x: f64,
    pub y: f64,
    pub pose: BirdPose,
    pub facing: i32,
    pub unit: f64,
}

/// What a cell of a bird is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BirdCell {
    Ink,
    Paper,
}

impl BirdDraw {
    fn rows(&self) -> &'static [&'static str] {
        match self.pose {
            BirdPose::Sitting => &PERCHED_BIRD,
            BirdPose::WingsUp => &FLYER_UP,
            BirdPose::WingsDown => &FLYER_DOWN,
        }
    }

    /// The bird's top-left corner, on its own grid of `unit` points so the pixels pack (iOS keeps the flyers on it; the
    /// one sitting is put on it too, and rounded up, so its feet never come down into the word).
    #[must_use]
    pub fn origin(&self) -> (f64, f64) {
        let rows = self.rows();
        let (w, h, u) = (rows[0].len() as f64, rows.len() as f64, self.unit);
        match self.pose {
            BirdPose::Sitting => (q(self.x - w * u / 2.0, u), ((self.y - h * u) / u).floor() * u),
            _ => (q(self.x - w * u / 2.0, u), q(self.y - h * u / 2.0, u)),
        }
    }

    /// Every cell of the bird that is drawn, as (x, y, side, what): its ink, its eye, and the margin of paper round it.
    pub fn cells(&self, mut f: impl FnMut(f64, f64, f64, BirdCell)) {
        let rows = self.rows();
        let (w, h) = (rows[0].len() as i32, rows.len() as i32);
        let at = |c: i32, r: i32| -> u8 {
            if !(0..h).contains(&r) || !(0..w).contains(&c) {
                return b'.';
            }
            let line = rows[r as usize].as_bytes();
            line[if self.facing > 0 { c } else { w - 1 - c } as usize]
        };
        let on = |c: i32, r: i32| at(c, r) != b'.';
        let (x0, y0) = self.origin();
        let u = self.unit;
        for r in -1..=h {
            for c in -1..=w {
                let (x, y) = (x0 + f64::from(c) * u, y0 + f64::from(r) * u);
                match at(c, r) {
                    b'X' => f(x, y, u, BirdCell::Ink),
                    b'.' if on(c - 1, r) || on(c + 1, r) || on(c, r - 1) || on(c, r + 1) => f(x, y, u, BirdCell::Paper),
                    b'.' => {}
                    _ => f(x, y, u, BirdCell::Paper),
                }
            }
        }
    }
}

/// The birds on the candidates: where each sits (x, the top of the words' type), as iOS `GlyphWorld.perches` left them.
#[derive(Clone, Copy, Debug, Default)]
struct Perch {
    at: [Option<f64>; 2],
    y: f64,
}

impl Perch {
    fn any(&self) -> bool {
        self.at.iter().any(Option::is_some)
    }
}

/// The effects' state.
#[derive(Clone, Debug)]
pub struct Spectacle {
    excite: f64,
    fast_ticks: i32,
    storm_at: i32,
    burst_at: i32,
    burst_x: f64,
    hurry_from: i32,
    hurry_last: i32,
    held: Option<String>,
    /// The birds sitting, or gliding down to sit at `land_at`.
    perched: Perch,
    land_at: i32,
    /// The birds put to flight at `flush_at`, from where they sat.
    flushed: Perch,
    flush_at: i32,
    signature: i32,
}

impl Default for Spectacle {
    fn default() -> Self {
        Self {
            excite: 0.0,
            fast_ticks: 0,
            storm_at: NEVER,
            burst_at: NEVER,
            burst_x: 0.0,
            hurry_from: NEVER,
            hurry_last: NEVER,
            held: None,
            perched: Perch::default(),
            land_at: NEVER,
            flushed: Perch::default(),
            flush_at: NEVER,
            signature: 0,
        }
    }
}

fn since(tick: i32, at: i32) -> i32 {
    tick.wrapping_sub(at)
}

impl Spectacle {
    /// How worked up the world is, 0..1, following the typing speed.
    #[must_use]
    pub fn excite(&self) -> f64 {
        self.excite
    }

    /// The tick the storm began at.
    #[must_use]
    pub fn storm_at(&self) -> i32 {
        self.storm_at
    }

    /// The tick the firework or flock began at.
    #[must_use]
    pub fn burst_at(&self) -> i32 {
        self.burst_at
    }

    /// The cats are running: the keys are coming fast.
    #[must_use]
    pub fn hurrying(&self, m: Moment) -> bool {
        m.on && since(m.tick, self.hurry_last) <= 1
    }

    /// Debug: one effect held at one moment, as "storm:6", "burst:5" or "run".
    pub fn hold(&mut self, what: Option<&str>) {
        self.held = what.filter(|w| !w.is_empty() && *w != "none").map(str::to_owned);
    }

    fn apply_hold(&mut self, m: Moment, cat_space: f64) {
        let Some(h) = self.held.as_deref() else { return };
        let (what, age) = match h.split_once(':') {
            Some((w, a)) => (w, a.parse::<i32>().unwrap_or(0)),
            None => (h, 0),
        };
        match what {
            "storm" => self.storm_at = m.tick.wrapping_sub(age),
            "burst" => {
                if since(m.tick, self.burst_at) != age {
                    self.burst_x = cat_space * 0.5;
                }
                self.burst_at = m.tick.wrapping_sub(age);
            }
            "run" => {
                self.excite = 1.0;
                self.hurry_from = m.tick.wrapping_sub(DUST_LIFE);
                self.hurry_last = m.tick;
            }
            _ => {}
        }
    }

    /// One tick. True while something is on the move, so the picture is drawn again.
    pub fn step(&mut self, m: Moment, idle: f64, rate: f64, cat_space: f64) -> bool {
        if !m.on {
            self.reset();
            return false;
        }
        self.apply_hold(m, cat_space);
        if self.held.is_some() {
            return true;
        }
        let want = if idle < 1.5 { ((rate - CALM) / (FRANTIC - CALM)).clamp(0.0, 1.0) } else { 0.0 };
        let want = if want.is_nan() { 0.0 } else { want };
        self.excite += (want - self.excite) * 0.3;
        if (self.excite - want).abs() < 0.01 || !self.excite.is_finite() {
            self.excite = want;
        }
        if idle < 1.0 && rate > HURRY {
            if self.hurry_from == NEVER || since(m.tick, self.hurry_last) > DUST_LIFE {
                self.hurry_from = m.tick;
            }
            self.hurry_last = m.tick;
            self.fast_ticks = self.fast_ticks.saturating_add(1);
        } else {
            self.fast_ticks = (self.fast_ticks - 2).max(0);
        }
        if self.fast_ticks >= STORM_AFTER && since(m.tick, self.storm_at) > STORM_GAP {
            self.storm_at = m.tick;
            self.fast_ticks = 0;
        }
        self.busy(m)
    }

    /// Whether any effect is still going.
    #[must_use]
    pub fn busy(&self, m: Moment) -> bool {
        m.on && (self.held.is_some()
            || self.excite > 0.0
            || since(m.tick, self.storm_at) <= STORM + 1
            || since(m.tick, self.burst_at) <= BURST + 1
            || since(m.tick, self.hurry_last) <= DUST_LIFE + 1
            || self.birds_busy(m))
    }

    /// Everything stops.
    pub fn reset(&mut self) {
        self.excite = 0.0;
        self.fast_ticks = 0;
        self.storm_at = NEVER;
        self.burst_at = NEVER;
        self.hurry_from = NEVER;
        self.hurry_last = NEVER;
        self.perched = Perch::default();
        self.land_at = NEVER;
        self.flushed = Perch::default();
        self.flush_at = NEVER;
        self.signature = 0;
    }

    /// A line was sent (Return with nothing being composed): at night a firework of type, by day a flock put to flight. One at a time.
    pub fn sent(&mut self, m: Moment, cat_space: f64) {
        if !m.on || since(m.tick, self.burst_at) <= BURST + 4 {
            return;
        }
        self.burst_at = m.tick;
        self.burst_x = cat_space * (0.22 + 0.56 * h2(m.tick, 31));
    }

    /// The type that sweeps the sky left to right in [`STORM`] ticks, as glyphs of
    /// `glyph_of` (a different one for each): big and small, now and then a red
    /// one, each trailing a streak of dashes behind it.
    pub fn storm(&self, m: Moment, width: f64, sky_bottom: f64, mut glyph_of: impl FnMut(i32) -> char) -> Vec<FxGlyph> {
        let age = since(m.tick, self.storm_at);
        if !m.on || !(0..=STORM).contains(&age) {
            return Vec::new();
        }
        let age = f64::from(age);
        let mut out = Vec::new();
        for k in 0..STORM_COUNT {
            let kf = f64::from(k);
            let speed = 26.0 + 30.0 * h2(k, 1);
            let x = -70.0 - 230.0 * h2(k, 2) + age * speed;
            if x < -30.0 || x > width + 40.0 {
                continue;
            }
            let lane = 2.0 + (sky_bottom - 4.0) * h2(k, 3);
            let y = lane + (age * 0.9 + kf).sin() * (3.0 + 5.0 * h2(k, 4));
            let big = h2(k, 5);
            let size = if big < 0.5 {
                12
            } else if big < 0.85 {
                16
            } else {
                22
            };
            let red = h2(k, 6) < 0.12;
            out.push(FxGlyph { ch: glyph_of(k), x, y, size, red });
            if size >= 16 {
                let s = f64::from(size);
                out.push(FxGlyph { ch: 'ー', x: x - s * 0.9, y, size: 8, red });
                out.push(FxGlyph { ch: 'ー', x: x - s * 1.8, y, size: 8, red: false });
            }
        }
        out
    }

    /// The firework, at night (by day the line sent puts up a [`Spectacle::flock`] instead, and this is empty).
    /// `ground` is the ridge's height, `width` the keyboard's. `shell` and `spark` are the glyphs a burst is made of.
    #[must_use]
    pub fn burst(&self, m: Moment, night: bool, width: f64, ground: f64, shell: char, spark: &[char]) -> Vec<FxGlyph> {
        let age = since(m.tick, self.burst_at);
        if !m.on || !(0..=BURST).contains(&age) || spark.is_empty() {
            return Vec::new();
        }
        let x0 = (width - 40.0).min(self.burst_x.max(40.0));
        let mut out = Vec::new();
        if night {
            let cy = (ground - 36.0).max(42.0);
            if age < ROCKET {
                let run = (ground - cy) * f64::from(age + 1) / f64::from(ROCKET);
                out.push(FxGlyph { ch: shell, x: x0, y: ground - run, size: 14, red: false });
                if age > 0 {
                    out.push(FxGlyph { ch: '・', x: x0 + (h2(age, 6) - 0.5) * 3.0, y: ground - run + 12.0, size: 10, red: false });
                    out.push(FxGlyph { ch: '゜', x: x0, y: ground - run + 22.0, size: 8, red: false });
                }
            } else {
                let t = age - ROCKET;
                if t < 2 {
                    // the flash
                    out.push(FxGlyph { ch: spark[0], x: x0, y: cy, size: 30, red: true });
                    for d in 0..8 {
                        let a = f64::from(d) * std::f64::consts::PI / 4.0;
                        let reach = 12.0 + 10.0 * f64::from(t);
                        out.push(FxGlyph { ch: 'ー', x: x0 + a.cos() * reach, y: cy + a.sin() * reach, size: 12, red: false });
                    }
                }
                // two shells, one inside the other: the big ring of red and ink, the small one that follows it
                for ring in 0..2 {
                    let n = if ring == 0 { 34 } else { 16 };
                    let tt = t - ring * 2;
                    if tt < 0 {
                        continue;
                    }
                    let ttf = f64::from(tt);
                    for k in 0..n {
                        let a = 2.0 * std::f64::consts::PI * f64::from(k) / f64::from(n) + h2(self.burst_at, k + ring * 50) * 0.25;
                        let reach = (if ring == 0 { 7.0 } else { 4.0 }) + ttf * (if ring == 0 { 8.5 } else { 6.0 }) * (0.8 + 0.4 * h2(k, 7));
                        let fall = 0.42 * ttf * ttf;
                        let px = x0 + a.cos() * reach;
                        let py = cy + a.sin() * reach * 0.9 + fall;
                        if tt > 5 && h2(k, age + ring) > 0.62 {
                            continue; // the sparks gutter out
                        }
                        let red = (k + ring) % 3 == 0;
                        let ch = spark[((k + tt) as usize) % spark.len()];
                        out.push(FxGlyph { ch, x: px, y: py, size: if tt > 5 { 12 } else { 16 }, red });
                        if (1..=6).contains(&tt) {
                            // its trail
                            out.push(FxGlyph { ch: '・', x: x0 + a.cos() * (reach - 8.0), y: cy + a.sin() * (reach - 8.0) * 0.9 + fall * 0.7, size: 8, red });
                        }
                    }
                }
            }
        }
        out
    }

    /// By day, the sent line's flock ([`Spectacle::burst`] draws the night's firework): pixel birds go up from the
    /// ground in three waves, fanning out, their wings beating, and are off the top edge in a dozen ticks (iOS `paintFlock`).
    pub fn flock(&self, m: Moment, width: f64, ground: f64, mut f: impl FnMut(BirdDraw)) {
        let age = since(m.tick, self.burst_at);
        if !m.on || !(0..=BURST).contains(&age) {
            return;
        }
        let x0 = (width - 40.0).min(self.burst_x.max(40.0));
        for k in 0..FLOCK {
            let vx = (h2(k, 901) - 0.35) * 10.0;
            let vy = 9.0 + h2(k, 902) * 8.0;
            let t = f64::from(age) - f64::from(k % 3) * 0.5;
            if t < 0.0 {
                continue;
            }
            let x = x0 + (h2(k, 903) - 0.5) * 120.0 + vx * t;
            let y = ground - 2.0 - vy * t + t * t * 0.15;
            if y <= -12.0 {
                continue;
            }
            let pose = if (age + k) & 1 == 0 { BirdPose::WingsUp } else { BirdPose::WingsDown };
            f(BirdDraw { x, y, pose, facing: if vx >= 0.0 { 1 } else { -1 }, unit: if k % 3 == 0 { 3.0 } else { 2.0 } });
        }
    }

    /// The wind's lines when the typing is fast (iOS `paintShowpieces`): from a quarter of the stir, more of them and
    /// faster the faster the typing, each two or three dashes, now and then led by a wave. Glyph, x, y in points.
    pub fn wind(&self, m: Moment, width: f64, sky_foot: f64, mut f: impl FnMut(char, f64, f64)) {
        let g = (self.excite * (FRANTIC - CALM) / 5.0).min(1.0); // iOS stirs over five keys a second, this over eight
        if !m.on || g <= WIND_FROM {
            return;
        }
        let span = width + 80.0;
        for k in 0..(g * 20.0) as i32 {
            let speed = (16.0 + 14.0 * h2(k, 811)) * g;
            let x = (h2(k, 812) * span + f64::from(m.tick) * speed).rem_euclid(span) - 40.0;
            let y = 4.0 + h2(k, 813) * sky_foot;
            for n in 0..if k % 3 == 0 { 3 } else { 2 } {
                f(if n == 0 && k % 4 == 1 { '〜' } else { 'ー' }, q(x - f64::from(n) * 9.0, 2.0), q(y, 2.0));
            }
        }
    }

    /// The dust behind a cat whose left edge is at `x` and whose feet are at `feet`.
    #[must_use]
    pub fn dust(&self, m: Moment, x: f64, feet: f64, who: i32) -> Vec<DustDraw> {
        if !m.on || self.hurry_from == NEVER {
            return Vec::new();
        }
        let mut out = Vec::new();
        for age in 0..DUST_LIFE {
            let born = m.tick.wrapping_sub(age);
            if born < self.hurry_from || born > self.hurry_last {
                continue;
            }
            let agef = f64::from(age);
            for k in 0..3 {
                let j = h2(born, who.wrapping_mul(5).wrapping_add(k).wrapping_add(40));
                let at = (born.wrapping_mul(3).wrapping_add(k).wrapping_add(who) & 0xFF) as usize % DUST.len();
                out.push(DustDraw {
                    ch: DUST[at],
                    x: x + 8.0 - agef * (3.5 + 2.5 * j) - f64::from(k) * 6.0,
                    y: feet - 4.0 - agef * (1.2 + 1.2 * j) - f64::from(k) * 4.0,
                    alpha: 1.0 - age as f32 / DUST_LIFE as f32,
                    size: 12 - 2 * k,
                });
            }
            if age < 4 {
                // and the streak of the speed
                out.push(DustDraw { ch: 'ー', x: x - 10.0 - agef * 9.0, y: feet - 12.0 - f64::from(who) * 3.0, alpha: 1.0 - age as f32 / 4.0, size: 12 });
            }
        }
        out
    }

    fn birds_busy(&self, m: Moment) -> bool {
        (self.flushed.any() && since(m.tick, self.flush_at) <= FLY + 1) || (self.perched.any() && m.tick <= self.land_at)
    }

    /// The candidates now on the bar: `sig` says which they are, `edges` are the left and right edge of each one's type
    /// (the selected one left out), `text_top` the line the type's top stands on. A bird comes to the first and the
    /// third (the first two when there are only two), somewhere in the middle of the word; a new set startles the birds
    /// that sat on the old one (iOS `GlyphWorld.perches`).
    pub fn candidates(&mut self, m: Moment, sig: i32, edges: &[f64], text_top: f64) {
        if sig == self.signature {
            return;
        }
        self.signature = sig;
        if !m.on {
            self.perched = Perch::default();
            return;
        }
        let n = edges.len() / 2;
        let picks: [Option<usize>; 2] = if n > 2 { [Some(0), Some(2)] } else { [(n > 0).then_some(0), (n > 1).then_some(1)] };
        let mut next = Perch { at: [None; 2], y: q(text_top, 1.0) };
        for (k, pick) in picks.iter().enumerate() {
            if let Some(p) = *pick {
                let (l, r) = (edges[2 * p], edges[2 * p + 1]);
                if l.is_finite() && r.is_finite() {
                    next.at[k] = Some(q(l + (r - l) * (0.25 + 0.4 * h2(l as i32, k as i32 + 61)), 2.0));
                }
            }
        }
        if self.perched.any() && m.tick >= self.land_at {
            self.flushed = self.perched; // they were sitting: they are startled
            self.flush_at = m.tick;
        }
        self.perched = next;
        self.land_at = m.tick.wrapping_add(SETTLE);
    }

    /// The birds on the candidates this frame: those put to flight, beating their wings where they sat and then away up
    /// and out (the first to the left, the second to the right); those gliding down onto the words, and those sitting
    /// (the first facing right, the second left).
    pub fn birds(&self, m: Moment, mut f: impl FnMut(BirdDraw)) {
        if !m.on {
            return;
        }
        let flap = |up: bool| if up { BirdPose::WingsUp } else { BirdPose::WingsDown };
        let fl = since(m.tick, self.flush_at);
        if (0..=FLY).contains(&fl) {
            for (n, x) in self.flushed.at.iter().enumerate() {
                let Some(x) = *x else { continue };
                let away = f64::from((fl - 2).max(0));
                let dir = if n == 0 { -1 } else { 1 };
                let y = self.flushed.y - 6.0 - if fl < 3 { f64::from(fl & 1) * 2.0 } else { away * 6.0 + away * away * 0.4 };
                if y > -12.0 {
                    f(BirdDraw { x: x + f64::from(dir) * away * 5.0, y, pose: flap(fl & 1 == 0), facing: dir, unit: 2.0 });
                }
            }
        }
        let land = self.land_at.wrapping_sub(m.tick);
        for (n, x) in self.perched.at.iter().enumerate() {
            let Some(x) = *x else { continue };
            let dir = if n == 0 { 1 } else { -1 };
            if (1..=LAND).contains(&land) {
                let lf = f64::from(land);
                f(BirdDraw { x: x - f64::from(dir) * lf * 6.0, y: self.perched.y - 6.0 - lf * 5.0, pose: flap(land & 1 == 0), facing: dir, unit: 2.0 });
            } else if land <= 0 {
                f(BirdDraw { x, y: self.perched.y, pose: BirdPose::Sitting, facing: dir, unit: 2.0 });
            }
        }
    }
}
