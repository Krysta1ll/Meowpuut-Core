//! What the world does when it is excited, and for a line sent (Kotlin
//! `GlyphSpectacle`): the wind that comes on harder the faster the person types,
//! the cats that run and kick up dust, the storm of type that sweeps the sky, a
//! firework of type over the horizon (by day a flock of birds put to flight), and
//! the birds that settle on the candidates and are startled off by new ones.
//!
//! Nothing here is stored but the ticks each effect began at: every glyph is a
//! function of that and of the tick. Only the speed of typing is looked at,
//! never what was typed.

use crate::noise::h2;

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
pub const FLOCK: i32 = 18;
pub const DUST_LIFE: i32 = 6;
const DUST: [char; 5] = ['・', '˙', '､', ',', '゜'];
/// Ticks after new candidates before a bird settles, the ticks of its landing, and of the flight of one put to flight.
pub const SETTLE: i32 = 16;
pub const LAND: i32 = 5;
pub const FLY: i32 = 14;

#[derive(Clone, Copy, Debug)]
struct Bird {
    span_at: f64,
    land_at: i32,
    from_x: f64,
    flush_at: i32,
    flush_x: f64,
    flush_dir: i32,
}

const BIRD: Bird = Bird { span_at: 0.0, land_at: NEVER, from_x: 0.0, flush_at: NEVER, flush_x: 0.0, flush_dir: 1 };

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
    birds: [Bird; 2],
    signature: i32,
    spans: Vec<f64>,
    top: f64,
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
            birds: [BIRD; 2],
            signature: 0,
            spans: Vec::new(),
            top: 0.0,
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
        for b in &mut self.birds {
            b.land_at = NEVER;
            b.flush_at = NEVER;
        }
        self.signature = 0;
        self.spans.clear();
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

    /// The firework (when `night`) or the flock of birds. `ground` is the ridge's
    /// height, `width` the keyboard's. `shell` and `spark` are the glyphs a burst is made of.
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
        } else {
            // the flock goes up from the ground all at once, fanning out, and is off the top edge in a dozen ticks
            let agef = f64::from(age);
            for k in 0..FLOCK {
                let dx = (h2(k, 8) - 0.5) * 9.0;
                let rise = 9.0 + 5.0 * h2(k, 9);
                let bx = x0 + (h2(k, 10) - 0.5) * width * 0.7 + dx * agef;
                let by = ground - 4.0 - rise * agef;
                let size = if h2(k, 11) < 0.5 { 16 } else { 22 };
                out.push(FxGlyph { ch: if (age + k) & 1 == 0 { 'へ' } else { 'ー' }, x: bx, y: by, size, red: false });
            }
        }
        out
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
        self.birds.iter().any(|b| {
            (b.land_at != NEVER && since(m.tick, b.land_at) <= LAND + 1)
                || (b.flush_at != NEVER && since(m.tick, b.flush_at) <= FLY + 1)
                || (b.land_at != NEVER && m.tick >= b.land_at)
        })
    }

    /// The candidates now on the bar: `sig` says which they are, `edges` are the
    /// left and right edge of each one's type, `text_top` the line the type's top
    /// stands on. A new set startles the birds that were sitting on the old one;
    /// one or two settle on the new one a moment later.
    pub fn candidates(&mut self, m: Moment, sig: i32, edges: &[f64], text_top: f64) {
        if sig == self.signature {
            return;
        }
        self.signature = sig;
        self.spans = edges.to_vec();
        self.top = text_top;
        if !m.on {
            return;
        }
        let n = edges.len() / 2;
        for (k, b) in self.birds.iter_mut().enumerate() {
            let k = k as i32;
            if b.land_at != NEVER && m.tick >= b.land_at.wrapping_add(LAND) {
                // it was sitting: it is startled
                b.flush_at = m.tick;
                b.flush_x = b.span_at;
                b.flush_dir = if h2(sig, k + 3) < 0.5 { -1 } else { 1 };
            }
            b.land_at = NEVER;
            if n > 0 && k < (if n >= 3 { 2 } else { 1 }) {
                let pick = ((h2(sig, k + 11) * n as f64) as usize).min(n - 1);
                let l = edges[2 * pick];
                let r = edges[2 * pick + 1];
                b.span_at = l + (r - l) * (0.25 + 0.5 * h2(sig, k + 17));
                b.from_x = b.span_at + if h2(sig, k + 23) < 0.5 { -40.0 } else { 40.0 };
                b.land_at = m.tick.wrapping_add(SETTLE + k * 7);
            }
        }
    }

    /// The birds, startled and settled, as glyphs in the picture.
    #[must_use]
    pub fn perched(&self, m: Moment) -> Vec<FxGlyph> {
        if !m.on {
            return Vec::new();
        }
        let mut out = Vec::new();
        for b in &self.birds {
            let f = since(m.tick, b.flush_at);
            if b.flush_at != NEVER && (0..=FLY).contains(&f) {
                // two or three beats on the spot, then away
                let away = f64::from((f - 2).max(0));
                out.push(FxGlyph {
                    ch: if f & 1 == 0 { 'へ' } else { 'ー' },
                    x: b.flush_x + f64::from(b.flush_dir) * 7.0 * away,
                    y: self.top - 4.0 - 1.5 * f64::from(f.min(2)) - 5.0 * away,
                    size: 10,
                    red: false,
                });
            }
            let a = since(m.tick, b.land_at);
            if b.land_at != NEVER && a >= 0 {
                if a < LAND {
                    let t = (f64::from(a) + 1.0) / f64::from(LAND);
                    out.push(FxGlyph {
                        ch: if a & 1 == 0 { 'へ' } else { 'ー' },
                        x: b.from_x + (b.span_at - b.from_x) * t,
                        y: self.top - 4.0 - 26.0 * (1.0 - t) * (1.0 - t),
                        size: 10,
                        red: false,
                    });
                } else {
                    out.push(FxGlyph { ch: if (m.tick / 3) % 9 == 0 { 'ー' } else { 'へ' }, x: b.span_at, y: self.top - 4.0, size: 12, red: false });
                }
            }
        }
        out
    }
}
