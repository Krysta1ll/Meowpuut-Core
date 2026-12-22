//! The places as the desktop shows them: a strip of land over the words of the candidate window, as wide as they are, and
//! small views in the companion's rooms. One pixel is one point.
//!
//! The land has its own size: a wider picture shows more of it, never the same view stretched. It lies in depths - far
//! ridge, near ridge, what stands by the road, what grows at the front - and each goes by at its own pace as the cats
//! walk (`walked`). The disc follows the hour. The picture never shows which key was typed, only that one was.

use crate::cats::{self, art};
use crate::world::CatId;

/// What the cats are doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Act {
    #[default]
    Rest,
    /// A key typed.
    Step,
    /// A word chosen.
    Pick,
    /// A key deleted.
    Delete,
    Sleep,
}

/// Which picture to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vignette {
    /// 0 to 11, in the order of [`crate::scenes::ALL`].
    pub place: usize,
    pub dark: bool,
    /// Hour of the day, 0 to 24.
    pub hour: f32,
    /// Seconds on the window's clock: everything that drifts reads it.
    pub time: f32,
    pub act: Act,
    /// Seconds since the act began.
    pub age: f32,
    /// Points the cats have walked.
    pub walked: f32,
}

/// The far ridge.
#[derive(Clone, Copy, PartialEq)]
enum Far {
    Hills(u32),
    Peaks { snow: bool },
    Islands,
    City,
    /// One mountain that stays where it is, however far they walk.
    Fuji,
    Volcano,
    Dunes,
    Craters,
}

/// The near ridge.
#[derive(Clone, Copy, PartialEq)]
enum Near {
    Hills(u32),
    Pines,
    City,
    Bamboo,
    Dunes,
    None,
}

#[derive(Clone, Copy, PartialEq)]
enum Ground {
    Grass(u32),
    Sand,
    Stone,
    Snow,
    Moon,
}

/// What stands by the road.
#[derive(Clone, Copy, PartialEq)]
enum Thing {
    Tree,
    Pine,
    Sakura,
    Maple,
    House,
    Lamp,
    Torii,
    Palm,
    Parasol,
    Lantern,
    Cactus,
    Rock,
    Lander,
}

/// What falls or floats in the air.
#[derive(Clone, Copy, PartialEq)]
enum Air {
    Clear,
    Flakes,
    Petals,
    Leaves,
    Embers,
    Fireflies,
}

struct Place {
    sky: u32,
    far: Far,
    near: Near,
    water: bool,
    ground: Ground,
    /// One of these every so many points.
    things: (&'static [Thing], f32),
    air: Air,
}

struct Hues {
    paper: u32,
    ink: u32,
    red: u32,
    blue: u32,
    gold: u32,
    green: u32,
    orange: u32,
    pink: u32,
    disc: u32,
}

const LIGHT: Hues = Hues { paper: 0xFF_FCF4, ink: 0x1E_1C1A, red: 0xC4_402A, blue: 0x2F_6DA8, gold: 0xD9_9A1E, green: 0x4E_8B57, orange: 0xDD_7A2B, pink: 0xDE_7C95, disc: 0xD2_553C };
const DARK: Hues = Hues { paper: 0x1B_1917, ink: 0xF0_EBDD, red: 0xE2_573A, blue: 0x5F_97D2, gold: 0xF3_C64E, green: 0x6F_B27D, orange: 0xF3_9A4A, pink: 0xF2_9DB3, disc: 0xF4_EBCF };

/// The columns the two cats take, from the middle of the picture.
const CATS: (i32, i32) = (-25, 29);

const WHITE: u32 = 0xFF_FFFF;
const CREAM: u32 = 0xF4_EBCF;

fn hash(x: i32, y: i32, s: i32) -> f32 {
    let h = x.wrapping_mul(374_761_393).wrapping_add(y.wrapping_mul(668_265_263)).wrapping_add(s.wrapping_mul(1_274_126_177));
    let h = (h ^ (h as u32 >> 13) as i32).wrapping_mul(1_274_126_177);
    ((h ^ (h as u32 >> 16) as i32) as u32) as f32 / 4_294_967_296.0
}

fn noise(x: f32, s: i32) -> f32 {
    let (i, f) = (x.floor(), x - x.floor());
    let u = f * f * (3.0 - 2.0 * f);
    hash(i as i32, 7, s) * (1.0 - u) + hash(i as i32 + 1, 7, s) * u
}

fn mix(a: u32, b: u32, k: f32) -> u32 {
    [16, 8, 0].iter().fold(0, |out, &shift| {
        let (a, b) = ((a >> shift & 255) as f32, (b >> shift & 255) as f32);
        out | ((a + (b - a) * k).round() as u32) << shift
    })
}

/// The ordered-dither threshold at a pixel.
fn dither(x: i32, y: i32) -> f32 {
    const B: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    (f32::from(B[((y & 3) * 4 + (x & 3)) as usize]) + 0.5) / 16.0
}

fn places(c: &Hues) -> [Place; 12] {
    use Thing::*;
    let place = |sky, far, near, water, ground, things: &'static [Thing], every, air| Place { sky, far, near, water, ground, things: (things, every), air };
    [
        place(c.blue, Far::Peaks { snow: false }, Near::Hills(c.green), false, Ground::Grass(c.green), &[Tree, Tree, House, Pine, Tree], 46.0, Air::Clear),
        place(c.blue, Far::Islands, Near::None, true, Ground::Sand, &[Palm, Parasol, Rock, Palm], 92.0, Air::Clear),
        place(c.orange, Far::City, Near::City, false, Ground::Stone, &[Lamp, Tree], 58.0, Air::Clear),
        place(c.green, Far::Hills(c.green), Near::Bamboo, false, Ground::Grass(c.green), &[Lantern], 130.0, Air::Fireflies),
        place(c.blue, Far::Peaks { snow: true }, Near::Pines, false, Ground::Snow, &[Pine, Pine, House], 74.0, Air::Flakes),
        place(c.blue, Far::Hills(c.blue), Near::None, true, Ground::Grass(c.green), &[Pine, Rock], 150.0, Air::Fireflies),
        place(c.pink, Far::Fuji, Near::Hills(c.green), false, Ground::Grass(c.green), &[Sakura, Sakura, Torii, Sakura, Lantern], 62.0, Air::Petals),
        place(c.pink, Far::Peaks { snow: false }, Near::City, true, Ground::Stone, &[Lamp], 88.0, Air::Clear),
        place(c.orange, Far::Volcano, Near::Hills(c.red), false, Ground::Stone, &[Rock, Rock, Pine], 70.0, Air::Embers),
        place(c.gold, Far::Dunes, Near::Dunes, false, Ground::Sand, &[Cactus, Rock, Cactus], 84.0, Air::Clear),
        place(c.orange, Far::Hills(c.blue), Near::Hills(c.red), false, Ground::Grass(c.orange), &[Maple, Maple, Lantern, Maple, House], 54.0, Air::Leaves),
        place(c.ink, Far::Craters, Near::None, false, Ground::Moon, &[Rock, Lander, Rock], 120.0, Air::Clear),
    ]
}

struct Pen<'a> {
    out: &'a mut [u32],
    w: i32,
    h: i32,
}

impl Pen<'_> {
    fn dot(&mut self, x: i32, y: i32, c: u32) {
        if x >= 0 && x < self.w && y >= 0 && y < self.h {
            self.out[(y * self.w + x) as usize] = 0xFF00_0000 | c;
        }
    }
    fn at(&self, x: i32, y: i32) -> u32 {
        if x >= 0 && x < self.w && y >= 0 && y < self.h { self.out[(y * self.w + x) as usize] & WHITE } else { 0 }
    }
    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.dot(xx, yy, c);
            }
        }
    }
    /// Some of a colour over what is there.
    fn wash(&mut self, x: i32, y: i32, c: u32, k: f32) {
        let under = self.at(x, y);
        self.dot(x, y, mix(under, c, k));
    }
    /// A ball of leaves or fur: lit from the upper left, its edge broken.
    fn ball(&mut self, cx: i32, cy: i32, rx: i32, ry: i32, c: [u32; 3], seed: i32) {
        for y in -ry..=ry {
            for x in -rx..=rx {
                let d = (x as f32 / (rx as f32 + 0.4)).powi(2) + (y as f32 / (ry as f32 + 0.4)).powi(2);
                if d > 1.0 - 0.3 * hash(x, y, seed) * f32::from(u8::from(d > 0.6)) {
                    continue;
                }
                let lit = (x as f32 / rx as f32 + y as f32 / ry as f32 * 1.4) / 2.4 + (hash(x >> 1, y, seed + 1) - 0.5) * 0.7;
                self.dot(cx + x, cy + y, if lit < -0.28 { c[0] } else if lit < 0.3 { c[1] } else { c[2] });
            }
        }
    }
    /// How much of what spans `from..to` is seen: none of it behind the cats, where a mast or a trunk would grow out of a
    /// head, and all of it a few steps away.
    fn clear_of_cats(&self, from: i32, to: i32) -> f32 {
        let gap = (from - (self.w / 2 + CATS.1)).max(self.w / 2 + CATS.0 - to);
        (gap as f32 / 12.0).clamp(0.0, 1.0)
    }
    /// Draws what spans the columns `from..to`, as faint as it has to be there ([`Self::clear_of_cats`]).
    fn aside(&mut self, from: i32, to: i32, draw: impl FnOnce(&mut Self)) {
        let k = self.clear_of_cats(from, to);
        if k <= 0.0 {
            return;
        }
        // Its light reaches further than itself.
        let (from, to) = ((from - 12).clamp(0, self.w), (to + 12).clamp(0, self.w));
        let under: Vec<u32> = if k < 1.0 { (0..self.h).flat_map(|y| (from..to).map(move |x| (x, y))).map(|(x, y)| self.at(x, y)).collect() } else { Vec::new() };
        draw(self);
        for (i, c) in under.into_iter().enumerate() {
            let (x, y) = (from + i as i32 % (to - from), i as i32 / (to - from));
            self.wash(x, y, c, 1.0 - k);
        }
    }
    fn glow(&mut self, cx: i32, cy: i32, r: i32, c: u32, k: f32) {
        for y in -r..=r {
            for x in -r..=r {
                let d = ((x * x + y * y) as f32).sqrt() / r as f32;
                if d < 1.0 && dither(cx + x, cy + y) < 1.0 - d {
                    self.wash(cx + x, cy + y, c, k);
                }
            }
        }
    }
}

/// The light of the moment, and where the land lies.
struct Scene<'a> {
    v: &'a Vignette,
    c: &'a Hues,
    p: &'a Place,
    air: u32,
    /// The first line of the ground.
    gy: i32,
    /// How high the far ridge may stand.
    reach: f32,
    space: bool,
}

impl Scene<'_> {
    /// The land's own place at a column, for a depth that goes by at this share of the cats' pace.
    fn land(&self, pen: &Pen, x: i32, pace: f32) -> f32 {
        (x - pen.w / 2) as f32 + (self.v.walked * pace).floor()
    }
    fn night(&self) -> bool {
        self.v.dark || self.space
    }
    /// Where the disc stands: a landmark of the sky, near the right end of a narrow picture and not far off in a wide one.
    fn disc_x(&self, w: i32) -> i32 {
        w / 2 + (w as f32 * 0.36).min(150.0) as i32
    }
    /// Far things take the colour of the air.
    fn haze(&self, c: u32, k: f32) -> u32 {
        mix(self.air, c, k)
    }
}

/// Draws into `out`, `w` × `h` opaque ARGB pixels.
pub fn draw(v: &Vignette, out: &mut [u32], w: usize, h: usize) {
    if w == 0 || out.len() < w * h || h < 16 {
        return;
    }
    let c = if v.dark { &DARK } else { &LIGHT };
    let places = places(c);
    let p = &places[v.place.min(places.len() - 1)];
    let space = p.ground == Ground::Moon;
    let air = match (space, v.dark) {
        (false, false) => c.paper,
        (false, true) => 0x14_1620,
        (true, true) => 0x0F_0E0D,
        (true, false) => 0x2A_2C38,
    };
    let gy = h as i32 - (h as i32 * 27 / 100).max(11);
    let s = Scene { v, c, p, air, gy, reach: (gy as f32 * 0.74).min(64.0), space };
    let mut pen = Pen { out, w: w as i32, h: h as i32 };
    sky(&mut pen, &s);
    far(&mut pen, &s);
    let shore = if p.water { gy - (gy / 4).max(7) } else { gy };
    near(&mut pen, &s, shore);
    if p.water {
        water(&mut pen, &s, shore);
    }
    let ground = match p.ground {
        Ground::Snow => if v.dark { 0x8F_A3BC } else { 0xE4_EDF5 },
        Ground::Moon => 0xB9_B6AE,
        Ground::Stone => mix(air, c.ink, 0.4),
        Ground::Sand => mix(air, c.gold, if v.dark { 0.5 } else { 0.52 }),
        Ground::Grass(hue) => mix(air, hue, if v.dark { 0.46 } else { 0.52 }),
    };
    let shade = if v.dark { 0 } else { c.ink };
    floor(&mut pen, &s, ground, shade);
    things(&mut pen, &s);
    drift(&mut pen, &s, false);
    cats(&mut pen, v, c, p, &Stage { air, ground, shade, foot: gy + (h as i32 - gy) / 2 });
    front(&mut pen, &s, ground, shade);
    drift(&mut pen, &s, true);
}

fn sky(pen: &mut Pen, s: &Scene) {
    let (c, t, gy) = (s.c, s.v.time, s.gy);
    let high = s.haze(if s.space { 0x5B_6378 } else { s.p.sky }, if s.night() { 0.36 } else { 0.42 });
    // Morning and evening lie warm along the horizon.
    let warm = [6.5, 17.5].iter().map(|&at: &f32| 1.0 - ((s.v.hour - at).abs() / 2.2).min(1.0)).fold(0.0, f32::max);
    let low = s.haze(c.orange, if s.v.dark { 0.22 } else { 0.34 });
    for y in 0..gy {
        let down = y as f32 / gy as f32;
        for x in 0..pen.w {
            let d = dither(x, y);
            let col = if d < (1.0 - down * 1.25) * 0.62 {
                high
            } else if !s.space && d < (down - 0.35) * 1.1 * warm {
                low
            } else {
                s.air
            };
            pen.dot(x, y, col);
        }
    }
    if s.night() {
        let sky = (gy as f32 * 0.78) as i32;
        for i in 0..(pen.w / 24 + 1) * 5 {
            // By columns of 24 from the middle, so that a wider sky adds stars at its ends.
            let cell = i / 5 - pen.w / 48;
            let x = pen.w / 2 + cell * 24 + (hash(cell, i % 5, 31) * 24.0) as i32;
            let y = (hash(cell, i % 5, 32) * sky as f32) as i32;
            let on = 0.5 + 0.5 * (t * (1.0 + hash(cell, i % 5, 33)) + i as f32 * 2.0).sin();
            pen.dot(x, y, s.haze(CREAM, 0.25 + 0.6 * on));
            if hash(cell, i % 5, 34) > 0.94 {
                for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    pen.wash(x + a, y + b, CREAM, 0.3 * on);
                }
            }
        }
        // Now and then one falls.
        let (n, k) = ((t / 9.0).floor() as i32, (t % 9.0) / 0.7);
        if k < 1.0 {
            let x = (hash(n, 41, 0) * pen.w as f32 * 0.8) as i32 + (k * 34.0) as i32;
            for i in 0..9 {
                pen.wash(x - i, 4 + ((k * 34.0) as i32 - i) / 3, WHITE, 0.8 * (1.0 - i as f32 / 9.0));
            }
        }
    }

    // The disc: low at six, highest at noon; the moon does the same twelve hours later.
    let turn = (s.v.hour - if s.v.dark { 18.0 } else { 6.0 }).rem_euclid(24.0) / 12.0;
    let day = (std::f32::consts::PI * turn.min(1.0)).sin();
    let moon = s.v.place == 5;
    let r = if moon { (gy as f32 * 0.34) as i32 } else { (gy / 6).clamp(5, 11) };
    let (dx, dy) = (s.disc_x(pen.w), if moon { r + 3 } else { r + 2 + ((1.0 - day) * gy as f32 * 0.3) as i32 });
    let disc = if s.space { 0x5F_97D2 } else if moon && !s.v.dark { 0xE9_B94E } else if moon { CREAM } else { c.disc };
    pen.glow(dx, dy, r * 2 + 3, disc, if s.night() { 0.22 } else { 0.3 });
    for y in -r..=r {
        for x in -r..=r {
            if ((x * x + y * y) as f32).sqrt() > r as f32 + 0.3 {
                continue;
            }
            let lean = (x + y) as f32 / r as f32;
            pen.dot(dx + x, dy + y, if s.space {
                let land = hash((x + 60) >> 2, (y + 60) >> 1, 4) < 0.4;
                let col = if land { 0x7C_C08A } else { disc };
                if lean > 0.7 { mix(col, 0x14_294A, 0.5) } else { col }
            } else if (moon || s.v.dark) && hash((x + 60) >> 2, (y + 60) >> 2, 9) < 0.2 {
                mix(disc, s.air, 0.2)
            } else if lean < -0.7 {
                mix(disc, WHITE, 0.3)
            } else {
                disc
            });
        }
    }

    if s.space {
        return;
    }
    // Clouds, in heaps of puffs with a flat foot; the near ones are larger and go faster.
    for i in 0..(pen.w / 110 + 2) * 2 {
        let close = i % 2 == 0;
        let lap = (pen.w + 120) as f32;
        let x = ((hash(i, 6, 1) * lap) - t * if close { 2.4 } else { 1.1 } - s.v.walked * 0.06).rem_euclid(lap) as i32 - 60;
        let y = 5 + (hash(i, 8, 1) * gy as f32 * 0.42) as i32;
        let n = if close { 18 + (hash(i, 7, 1) * 16.0) as i32 } else { 9 + (hash(i, 7, 1) * 9.0) as i32 };
        let body = if s.v.dark { s.haze(0xA9_B8CC, if close { 0.3 } else { 0.2 }) } else { WHITE };
        let under = if s.v.dark { s.haze(0xA9_B8CC, 0.14) } else { s.haze(s.p.sky, 0.3) };
        for a in 0..n {
            let edge = a.min(n - 1 - a) as f32 / n as f32 * 2.0;
            let tall = 1 + (edge.sqrt() * (0.45 + 0.55 * noise(a as f32 / 5.0, 60 + i)) * if close { 7.0 } else { 3.6 }) as i32;
            for b in 0..tall {
                pen.dot(x + a, y - b, if b == 0 || (b == 1 && dither(a, i) < 0.5) { under } else { body });
            }
        }
    }
    if !s.v.dark {
        // A flight of birds crosses the wide sky.
        let lap = (pen.w + 160) as f32;
        for i in 0..5 {
            let x = ((t * 7.0) % lap) as i32 - 20 - i * 7 - (i % 2) * 2;
            let y = gy / 3 + (i - 2).abs() * 3 + ((t * 0.7 + i as f32 * 0.4).sin() * 1.5) as i32;
            let up = i32::from((t * 6.0 + (i * 2) as f32).sin() > 0.0);
            let k = pen.clear_of_cats(x - 2, x + 3);
            for (a, b) in [(0, 0), (-1, -up), (1, -up), (-2, -2 * up + 1 - up), (2, -2 * up + 1 - up)] {
                pen.wash(x + a, y + b, s.haze(c.ink, 0.7), k);
            }
        }
    }
}

/// How high the mountains stand at a place: one every `every` points, each with its own height, slope and broken edge.
fn peaks(x: f32, seed: i32, every: f32, tall: f32) -> f32 {
    let cell = (x / every).floor() as i32;
    let high = (cell - 1..=cell + 1)
        .map(|i| {
            let at = (i as f32 + 0.5 + (hash(i, 1, seed) - 0.5) * 0.7) * every;
            let top = tall * (0.5 + 0.5 * hash(i, 2, seed));
            // About one down for every two across.
            top - (x - at).abs() * (0.42 + 0.3 * hash(i, 3, seed))
        })
        .fold(0.0, f32::max);
    if high > 1.0 { high + (noise(x / 4.0, seed + 1) - 0.5) * (high * 0.28).min(5.0) } else { high.max(0.0) }
}

fn hills(x: f32, seed: i32, wide: f32, tall: f32) -> f32 {
    tall * (0.25 + 0.6 * noise(x / wide, seed) + 0.15 * noise(x / wide * 3.7, seed + 1))
}

/// Long backs and short faces.
fn dunes(x: f32, seed: i32, every: f32, tall: f32) -> f32 {
    let cell = (x / every).floor() as i32;
    (cell - 1..=cell + 1)
        .map(|i| {
            let d = x - (i as f32 + 0.6 + 0.3 * hash(i, 1, seed)) * every;
            let top = tall * (0.55 + 0.45 * hash(i, 2, seed));
            if d < 0.0 { top * (1.0 + d / every).max(0.0).powf(1.4) } else { top - d * 0.75 }
        })
        .fold(1.0, f32::max)
}

/// A ridge whose foot is `base`. `snow`: how far down its snow comes.
fn ridge(pen: &mut Pen, s: &Scene, base: i32, hue: u32, k: f32, snow: f32, pace: f32, at: impl Fn(f32) -> f32) {
    let light = s.haze(if s.v.dark { CREAM } else { WHITE }, if s.v.dark { 0.5 } else { 0.0 });
    for x in 0..pen.w {
        let here = s.land(pen, x, pace);
        let (tall, slope) = (at(here), at(here + 2.0) - at(here - 2.0));
        let top = base - tall.round() as i32;
        // The disc is on the right: that side of a ridge is lit.
        let lit = slope < 0.0;
        for y in top.max(0)..base {
            let down = (y - top) as f32;
            let foot = (base - y) as f32 / tall.max(1.0);
            let white = snow > 0.0 && tall > snow * 0.9 && down < (tall - snow * 0.55) * 0.5 + (noise(here / 3.0, 77) - 0.4) * 7.0;
            let col = if white {
                if lit { if s.v.dark { 0xE8_EDF2 } else { WHITE } } else { mix(if s.v.dark { 0xC9_D6E6 } else { WHITE }, hue, 0.26) }
            } else if down < 1.0 {
                mix(s.haze(hue, k + 0.22), light, if lit { 0.25 } else { 0.0 })
            } else {
                // Mist gathers at its foot.
                let body = k * (0.5 + 0.5 * foot) + if lit { 0.0 } else { 0.13 } + (noise(here / 6.0 + down / 5.0, 78) - 0.5) * 0.12;
                s.haze(hue, if dither(x, y) < 0.5 { body } else { body * 0.86 })
            };
            pen.dot(x, y, col);
        }
    }
}

/// One mountain at a fixed place in the picture.
fn lone(pen: &mut Pen, s: &Scene, hue: u32, half: f32, crater: f32, snow: f32) -> (i32, i32) {
    let at = pen.w / 2 - (pen.w as f32 * 0.25).min(96.0) as i32;
    let tall = s.reach * 1.08;
    let shape = move |x: f32| {
        let d = ((x.abs() - crater).max(0.0) / half).min(1.0);
        tall * (1.0 - d).powf(1.75) + if x.abs() < crater { -1.2 } else { 0.0 }
    };
    let middle = (at - pen.w / 2) as f32;
    ridge(pen, s, s.gy, hue, if s.v.dark { 0.42 } else { 0.5 }, snow, 0.0, |x| shape(x - middle));
    (at, s.gy - tall as i32)
}

fn far(pen: &mut Pen, s: &Scene) {
    let (c, gy, reach, t) = (s.c, s.gy, s.reach, s.v.time);
    let k = if s.v.dark { 0.34 } else { 0.4 };
    match s.p.far {
        Far::Hills(hue) => {
            ridge(pen, s, gy, hue, k * 0.6, 0.0, 0.06, |x| hills(x, 3, 70.0, reach * 0.86));
            ridge(pen, s, gy, hue, k, 0.0, 0.12, |x| hills(x + 300.0, 4, 46.0, reach * 0.6));
        }
        Far::Peaks { snow } => {
            let cap = if snow { reach * 0.8 } else { 0.0 };
            ridge(pen, s, gy, c.blue, k * 0.62, cap * 0.8, 0.05, |x| peaks(x + 40.0, 3, 74.0, reach * 1.05));
            ridge(pen, s, gy, c.blue, k * 1.15, cap, 0.12, |x| peaks(x, 13, 96.0, reach * if snow { 1.0 } else { 0.7 }));
        }
        Far::Islands => ridge(pen, s, gy - 2, c.blue, k, 0.0, 0.05, |x| (peaks(x, 23, 170.0, reach * 0.66) - 3.0).max(0.0)),
        Far::City => skyline(pen, s, gy, 11.0, 5, reach, 0.1, s.haze(c.blue, k * 0.9), 0.16),
        Far::Dunes => ridge(pen, s, gy, c.orange, k, 0.0, 0.08, |x| dunes(x, 33, 120.0, reach * 0.72)),
        Far::Craters => ridge(pen, s, gy, 0xB9_B6AE, 0.34, 0.0, 0.08, |x| {
            let i = (x / 90.0).floor();
            let d = (x - (i + 0.5) * 90.0).abs();
            let lip = (1.0 - (d - 22.0).abs() / 12.0).max(0.0) * reach * (0.2 + 0.3 * hash(i as i32, 1, 43));
            2.0 + lip + 2.5 * noise(x / 13.0, 44)
        }),
        Far::Fuji => {
            ridge(pen, s, gy, c.blue, k * 0.5, 0.0, 0.05, |x| hills(x, 53, 60.0, reach * 0.4));
            lone(pen, s, c.blue, 118.0, 5.0, reach * 0.72);
        }
        Far::Volcano => {
            let (x, y) = lone(pen, s, mix(c.ink, c.red, 0.2), 104.0, 8.0, 0.0);
            for i in 0..26 {
                // It runs down the lit side, wandering.
                let at = x + 2 + i / 3 + ((i as f32 * 0.7).sin() * 1.6) as i32;
                let hot = (t * 3.0 - i as f32 * 0.5).sin() > 0.2;
                if y + i < gy - 2 {
                    pen.fill(at, y + i, if i < 8 { 3 } else { 2 }, 1, if hot { c.gold } else { c.red });
                }
            }
            pen.glow(x, y, 13, c.red, 0.4);
            for i in 0..12 {
                let k = (t * 0.07 + i as f32 / 12.0).fract();
                let r = 2 + (k * 5.0) as i32;
                let (sx, sy) = (x + (k * 46.0 + (k * 9.0 + i as f32).sin() * 3.0) as i32, y - 2 - (k * y as f32 * 0.8) as i32);
                let col = s.haze(c.ink, 0.36 * (1.0 - k));
                pen.ball(sx, sy, r + 1, r, [mix(col, s.air, 0.4), col, mix(col, c.ink, 0.12)], i);
            }
        }
    }
}

/// Towers `wide` across, each with its own height, top and lights.
fn skyline(pen: &mut Pen, s: &Scene, base: i32, wide: f32, seed: i32, tall: f32, pace: f32, wall: u32, lamps: f32) {
    let (c, t) = (s.c, s.v.time);
    for x in 0..pen.w {
        let here = s.land(pen, x, pace);
        let i = (here / wide).floor();
        let (n, inside) = (i as i32, (here - i * wide) as i32);
        let q = hash(n, 1, seed);
        let room = wide as i32 - i32::from(hash(n, 2, seed) < 0.4);
        if inside >= room {
            continue;
        }
        let high = (tall * (0.3 + 0.7 * q * q)) as i32;
        // A flat roof, a step, a spire or a tank.
        let edge = inside.min(room - 1 - inside);
        let extra = match (hash(n, 3, seed) * 5.0) as i32 {
            0 => if edge >= 2 { 3 } else { 0 },
            1 => if edge == (room - 1) / 2 { 7 } else if edge >= 3 { 2 } else { 0 },
            2 => if (2..5).contains(&inside) { 2 } else { 0 },
            _ => 0,
        };
        let top = base - high - extra;
        for y in top.max(0)..base {
            let mut col = if inside == 0 { mix(wall, WHITE, if s.v.dark { 0.1 } else { 0.22 }) } else if inside == room - 1 { mix(wall, c.ink, if s.v.dark { 0.0 } else { 0.14 }) } else { wall };
            let (row, column) = (y - (base - high), inside - 1);
            if row > 1 && row % 3 != 0 && column % 3 != 2 && inside < room - 1 && base - y > 2 {
                let key = (n * 31 + column / 3, row / 3);
                let q = hash(key.0, key.1, seed + 6);
                let off = q < lamps * 0.2 && (t * 0.6 + q * 400.0).sin() < 0.0;
                if q < lamps && !off {
                    col = if s.v.dark { mix(c.gold, WHITE, hash(key.0, key.1, 8) * 0.4) } else { mix(c.gold, WHITE, 0.4) };
                } else if row % 3 == 1 {
                    col = mix(wall, c.ink, if s.v.dark { 0.1 } else { 0.16 });
                }
            }
            pen.dot(x, y, col);
        }
        if extra == 7 && s.v.dark && (t * 1.4 + q * 9.0).sin() > 0.0 {
            pen.dot(x, top - 1, c.red);
        }
    }
}

fn near(pen: &mut Pen, s: &Scene, base: i32) {
    let (c, reach, t) = (s.c, s.reach, s.v.time);
    let k = if s.v.dark { 0.46 } else { 0.56 };
    match s.p.near {
        Near::Hills(hue) => {
            ridge(pen, s, base, hue, k, 0.0, 0.3, |x| hills(x, 9, 38.0, reach * 0.46));
            // Trees on its back, as tufts.
            let dark = mix(s.haze(hue, k + 0.2), c.ink, if s.v.dark { 0.0 } else { 0.2 });
            for x in 0..pen.w {
                let here = s.land(pen, x, 0.3);
                if hash(here as i32, 5, 9) < 0.2 {
                    let y = base - hills(here, 9, 38.0, reach * 0.46).round() as i32;
                    let n = 2 + (hash(here as i32, 6, 9) * 3.0) as i32;
                    pen.fill(x, y - n, 1, n, dark);
                    pen.fill(x - 1, y - n + 1, 3, (n - 1).max(1), dark);
                }
            }
        }
        Near::Pines => {
            ridge(pen, s, base, c.blue, k * 0.7, 0.0, 0.3, |x| hills(x, 9, 44.0, reach * 0.34));
            for x in -6..pen.w + 6 {
                let here = s.land(pen, x, 0.3) as i32;
                if here.rem_euclid(5) == 0 && hash(here, 5, 9) < 0.62 {
                    let y = base - hills(here as f32, 9, 44.0, reach * 0.34).round() as i32 + 1;
                    pine(pen, x, y, 6 + (hash(here, 6, 9) * 5.0) as i32, s.haze(mix(c.blue, c.green, 0.4), k + 0.1), Some(if s.v.dark { 0xC9_D6E6 } else { WHITE }));
                }
            }
        }
        Near::City => skyline(pen, s, base, 13.0, 15, reach * 0.72, 0.3, if s.v.dark { 0x23_2734 } else { mix(s.air, c.ink, 0.42) }, if s.v.dark { 0.6 } else { 0.22 }),
        Near::Dunes => ridge(pen, s, base, c.gold, k, 0.0, 0.3, |x| dunes(x + 70.0, 37, 84.0, reach * 0.4)),
        Near::Bamboo => {
            for (depth, every, pace) in [(0, 7, 0.18), (1, 13, 0.4), (2, 31, 0.75)] {
                let col = s.haze(c.green, [0.3, 0.55, 0.86][depth as usize]);
                let joint = mix(col, if depth == 2 { c.ink } else { s.air }, 0.35);
                for x in -8..pen.w + 8 {
                    let here = s.land(pen, x, pace) as i32;
                    if here.rem_euclid(every) != 0 {
                        continue;
                    }
                    let n = here.div_euclid(every);
                    let root = x + (hash(n, 1, 70 + depth) * every as f32 * 0.6) as i32;
                    let sway = (t * 0.8 + n as f32).sin() * (0.6 + depth as f32 * 0.5);
                    for y in 0..base {
                        let q = root + (sway * (1.0 - y as f32 / base as f32)).round() as i32;
                        let at = (y + n * 5).rem_euclid(10 + depth);
                        for a in 0..=depth {
                            pen.dot(q + a, y, if at == 0 { joint } else if a == 0 && depth > 0 { mix(col, WHITE, 0.18) } else { col });
                        }
                        if at == 1 && y < base * 3 / 4 && hash(n, y, 71) < 0.7 {
                            let side = if hash(n, y, 72) < 0.5 { -1 } else { 1 };
                            for (a, b) in [(1, 0), (2, 0), (3, 1), (4, 1), (5, 2)].into_iter().take(3 + depth as usize) {
                                pen.dot(q + side * a + i32::from(side > 0) * depth, y + b, col);
                            }
                        }
                    }
                }
            }
        }
        Near::None => {}
    }
}

/// From the shore they walk on to the horizon, with the lights of the other side in it.
fn water(pen: &mut Pen, s: &Scene, top: i32) {
    let (c, t) = (s.c, s.v.time);
    let deep = s.haze(c.blue, if s.v.dark { 0.34 } else { 0.46 });
    let dx = s.disc_x(pen.w);
    for y in top..s.gy {
        let near = (y - top) as f32 / (s.gy - top) as f32;
        for x in 0..pen.w {
            // What stands over the horizon hangs in the water, broken by the waves.
            let sway = ((y as f32 * 1.7 + t * 1.8).sin() * (0.6 + near * 1.6)).round() as i32;
            let mirror = pen.at((x + sway).clamp(0, pen.w - 1), top - 1 - (y - top) * 2);
            let wave = ((x as f32 * 0.31 + (y * 5) as f32 + t * 1.3).sin() + (x as f32 * 0.13 - t * 0.9 + (y * 3) as f32).sin()) * 0.5;
            let mut col = mix(deep, mirror, 0.42 - 0.18 * near);
            if wave > 0.62 {
                col = mix(col, if s.v.dark { CREAM } else { WHITE }, 0.16 + 0.3 * near);
            }
            let path = (x - dx).abs() as f32 - 2.0 - near * 5.0;
            if path < 0.0 && wave > -0.2 {
                col = mix(col, if s.v.place == 5 || s.v.dark { CREAM } else { c.disc }, 0.62);
            }
            pen.dot(x, y, col);
        }
    }
    let lap = (pen.w + 60) as f32;
    let sail = if s.v.dark { 0xE8_EDF2 } else { WHITE };
    let hull = if s.v.dark { 0x3A_3230 } else { c.ink };
    for (i, pace, down) in [(0, 2.0, 2), (1, -1.3, 5)] {
        let x = (t * pace + hash(i, 1, 88) * lap - s.v.walked * 0.2).rem_euclid(lap) as i32 - 24;
        let y = top + down;
        pen.aside(x, x + 18, |pen| {
            if s.v.place == 7 {
                // A junk with red battened sails.
                pen.fill(x, y - 2, 18, 2, hull);
                pen.fill(x + 2, y, 14, 1, hull);
                pen.fill(x + 15, y - 4, 3, 2, hull);
                for (a, n) in [(2, 8), (8, 11), (14, 6)] {
                    pen.fill(x + a, y - 3 - n, 1, n, hull);
                    for b in 0..n - 1 {
                        pen.fill(x + a - 1 - i32::from(b > 2), y - 2 - n + b, 5 + i32::from(b > 2) - b / 5, 1, if b % 3 == 2 { mix(c.red, hull, 0.35) } else { c.red });
                    }
                }
            } else {
                pen.fill(x, y - 1, 11, 1, hull);
                pen.fill(x + 1, y, 9, 1, mix(hull, c.red, 0.5));
                pen.fill(x + 5, y - 12, 1, 11, hull);
                for b in 0..10 {
                    pen.fill(x + 6, y - 12 + b, 1 + b / 2, 1, sail);
                    if b > 2 {
                        pen.fill(x + 5 - (b - 1) / 2, y - 12 + b, (b - 1) / 2, 1, mix(sail, c.blue, 0.22));
                    }
                }
            }
            pen.fill(x + 1, y + 1, 12, 1, mix(deep, WHITE, 0.3));
        });
    }
}

fn floor(pen: &mut Pen, s: &Scene, ground: u32, shade: u32) {
    let depth = (pen.h - s.gy) as f32;
    for y in s.gy..pen.h {
        let down = (y - s.gy) as f32 / depth;
        // What lies nearer goes by faster.
        let pace = 0.8 + 0.4 * down;
        // Where they walk the ground is worn lighter.
        let road = (0.3..0.66).contains(&down) && s.p.ground != Ground::Snow;
        for x in 0..pen.w {
            let here = s.land(pen, x, pace) as i32;
            let mut col = if road { mix(ground, if s.v.dark { CREAM } else { WHITE }, 0.16) } else { ground };
            if y == s.gy {
                col = mix(ground, WHITE, 0.3);
            } else if dither(x, y) < (down - 0.5) * 0.9 {
                col = mix(col, shade, 0.2);
            }
            let q = hash(here >> 1, y, 90 + s.v.place as i32);
            if q < 0.05 {
                col = mix(col, shade, 0.22);
            } else if q > 0.965 {
                col = mix(col, WHITE, 0.24);
            }
            // Paving goes by its joints.
            if s.p.ground == Ground::Stone && s.v.place != 8 {
                let row = y - s.gy;
                if row % 4 == 3 || (here + row / 4 * 6).rem_euclid(13) == 0 {
                    col = mix(col, shade, 0.22);
                }
            }
            // Ripples in the sand.
            if s.p.ground == Ground::Sand && ((here as f32 * 0.16 + noise(here as f32 / 20.0, y) * 4.0).sin() > 0.86) && y % 2 == 0 {
                col = mix(col, shade, 0.14);
            }
            pen.dot(x, y, col);
        }
    }
}

fn pine(pen: &mut Pen, x: i32, foot: i32, tall: i32, hue: u32, snow: Option<u32>) {
    pen.fill(x, foot - 2, 1, 2, mix(hue, 0x3A_2A20, 0.5));
    for i in 0..tall {
        // Tiers: each starts narrow again.
        let n = (i / 2 + i % 4 / 2 + i32::from(i % 4 == 3)).min(tall / 2);
        for a in -n..=n {
            let edge = i % 4 == 0 || a == -n;
            pen.dot(x + a, foot - 2 - tall + i + 1, match snow {
                Some(white) if edge && i % 4 != 3 => white,
                _ if a > 0 => mix(hue, 0x10_1418, 0.2),
                _ => hue,
            });
        }
    }
}

/// What stands by the road, a pace behind the cats.
fn things(pen: &mut Pen, s: &Scene) {
    let (c, gy, t) = (s.c, s.gy, s.v.time);
    let (set, every) = s.p.things;
    let first = (s.land(pen, 0, 0.8) / every).floor() as i32 - 1;
    let wood = if s.v.dark { 0x5A_463A } else { 0x6B_5142 };
    let tones = |hue: u32| [mix(hue, WHITE, 0.3), s.haze(hue, 0.92), mix(hue, if s.v.dark { 0x14_1620 } else { c.ink }, 0.3)];
    for i in first..=first + (pen.w as f32 / every) as i32 + 2 {
        let q = |n: i32| hash(i, n, 100 + s.v.place as i32);
        let x = ((i as f32 + 0.15 + 0.7 * q(1)) * every - s.land(pen, 0, 0.8)) as i32;
        let foot = gy + 2;
        let size = (q(2) * 4.0) as i32;
        let lamp = if s.v.dark { c.gold } else { mix(c.gold, WHITE, 0.3) };
        let thing = set[(i.rem_euclid(set.len() as i32)) as usize];
        let (left, right) = match thing {
            Thing::Tree | Thing::Maple | Thing::Pine => (-9, 10),
            Thing::Sakura => (-12, 14),
            Thing::House => (-2, 19),
            Thing::Lamp => (-1, 7),
            Thing::Torii => (-4, 23),
            Thing::Palm => (-8, 16),
            Thing::Parasol => (-10, 18),
            Thing::Lantern | Thing::Cactus => (-4, 7),
            Thing::Rock => (-7, 11),
            Thing::Lander => (-4, 30),
        };
        pen.aside(x + left, x + right, |pen| match thing {
            Thing::Tree | Thing::Maple => {
                let hue = if set.contains(&Thing::Maple) { [c.red, c.orange, c.gold][(q(3) * 2.99) as usize] } else { c.green };
                pen.fill(x, foot - 8, 2, 8, wood);
                pen.ball(x + 1, foot - 12 - size / 2, 7 + size / 2, 6 + size / 2, tones(hue), i);
                pen.ball(x - 4, foot - 9 - size / 2, 4, 3, tones(hue), i + 9);
            }
            Thing::Sakura => {
                // A leaning trunk under a wide crown.
                for k in 0..10 {
                    pen.fill(x + (10 - k) / 4, foot - k - 1, 2, 1, wood);
                }
                pen.fill(x - 3, foot - 11, 4, 1, wood);
                for (a, b, rx, ry) in [(-6, -13, 6, 4), (7, -14, 7, 4), (0, -17 - size / 2, 8, 5)] {
                    pen.ball(x + a, foot + b, rx, ry, [mix(c.pink, WHITE, 0.62), mix(c.pink, WHITE, 0.24), c.pink], i + a);
                }
            }
            Thing::Pine => pine(pen, x, foot, 14 + size, s.haze(mix(c.green, c.blue, 0.25), if s.v.dark { 0.6 } else { 0.9 }), (s.p.ground == Ground::Snow).then_some(if s.v.dark { 0xC9_D6E6 } else { WHITE })),
            Thing::House => {
                let wall = if s.v.dark { 0x4A_4238 } else { 0xF6_E8CF };
                let roof = if s.p.ground == Ground::Snow { if s.v.dark { 0xC9_D6E6 } else { WHITE } } else { mix(c.red, c.ink, 0.2) };
                pen.fill(x, foot - 8, 17, 8, wall);
                pen.fill(x + 16, foot - 8, 1, 8, mix(wall, c.ink, 0.25));
                for k in 0..6 {
                    pen.fill(x - 2 + k, foot - 9 - k, 21 - 2 * k, 1, if k == 0 { mix(roof, c.ink, 0.25) } else { roof });
                }
                pen.fill(x + 12, foot - 17, 2, 4, mix(wall, c.ink, 0.3));
                for k in 0..4 {
                    let up = (t * 0.25 + k as f32 / 4.0).fract();
                    pen.wash(x + 13 + (up * 5.0) as i32, foot - 18 - (up * 9.0) as i32, if s.v.dark { CREAM } else { c.ink }, 0.3 * (1.0 - up));
                    pen.wash(x + 14 + (up * 5.0) as i32, foot - 18 - (up * 9.0) as i32, if s.v.dark { CREAM } else { c.ink }, 0.2 * (1.0 - up));
                }
                pen.fill(x + 3, foot - 6, 4, 3, lamp);
                pen.fill(x + 5, foot - 6, 1, 3, wood);
                pen.fill(x + 10, foot - 6, 3, 6, wood);
                if s.v.dark {
                    pen.glow(x + 5, foot - 5, 8, c.gold, 0.3);
                }
            }
            Thing::Lamp => {
                let post = if s.v.dark { 0x8A_8478 } else { mix(c.ink, WHITE, 0.15) };
                pen.fill(x, foot - 22, 1, 22, post);
                pen.fill(x - 1, foot - 2, 3, 2, post);
                pen.fill(x, foot - 23, 5, 1, post);
                pen.fill(x + 3, foot - 22, 3, 1, post);
                pen.fill(x + 3, foot - 21, 3, 2, lamp);
                if s.v.dark {
                    pen.glow(x + 4, foot - 20, 11, c.gold, 0.42);
                    for y in 0..18 {
                        for a in -y / 3 - 1..=y / 3 + 1 {
                            if dither(x + 4 + a, foot - 18 + y) < 0.4 {
                                pen.wash(x + 4 + a, foot - 18 + y, c.gold, 0.16);
                            }
                        }
                    }
                }
            }
            Thing::Torii => {
                let dark = mix(c.red, c.ink, 0.35);
                pen.fill(x - 3, foot - 20, 25, 2, dark);
                pen.fill(x - 4, foot - 21, 27, 1, c.ink);
                pen.fill(x, foot - 15, 19, 2, c.red);
                pen.fill(x + 9, foot - 18, 2, 3, c.gold);
                for a in [2, 15] {
                    pen.fill(x + a, foot - 18, 2, 18, c.red);
                    pen.fill(x + a + 1, foot - 18, 1, 18, dark);
                    pen.fill(x + a - 1, foot - 2, 4, 2, c.ink);
                }
            }
            Thing::Palm => {
                let top = foot - 19 - size / 2;
                for k in 0..foot - top {
                    pen.fill(x + (k * k) / 110, foot - k - 1, 2, 1, if k % 3 == 0 { mix(wood, c.ink, 0.3) } else { wood });
                }
                let (hx, sway) = (x + (foot - top) * (foot - top) / 110, (t * 1.1 + i as f32).sin());
                for (dir, len, drop) in [(-1, 10, 0.07), (1, 11, 0.06), (-1, 8, 0.02), (1, 8, 0.015), (-1, 6, 0.2), (1, 7, 0.18)] {
                    for a in 0..len {
                        let y = top - 3 + ((a * a) as f32 * drop - a as f32 * 0.25 + sway * a as f32 * 0.06) as i32;
                        pen.fill(hx + dir * a, y, 1, 2, if drop < 0.05 { mix(c.green, WHITE, 0.2) } else { c.green });
                        if a % 2 == 1 {
                            pen.dot(hx + dir * a, y + 2, mix(c.green, c.ink, 0.25));
                        }
                    }
                }
                pen.fill(hx - 1, top - 1, 2, 2, mix(c.orange, c.ink, 0.4));
            }
            Thing::Parasol => {
                pen.fill(x, foot - 15, 1, 16, if s.v.dark { 0xC9_C2B4 } else { WHITE });
                for y in 0..5_i32 {
                    let n = [3, 6, 8, 9, 10][y as usize];
                    for a in -n..=n {
                        let stripe = a * 5 / (n + 1) % 2 == 0;
                        pen.dot(x + a, foot - 19 + y, if stripe { c.red } else { WHITE });
                    }
                }
                pen.fill(x + 5, foot - 1, 13, 2, c.blue);
                pen.fill(x + 8, foot - 1, 3, 2, WHITE);
            }
            Thing::Lantern => {
                let stone = s.haze(if s.v.dark { 0xA8_A294 } else { 0x8C_877C }, 0.9);
                let dark = mix(stone, c.ink, if s.v.dark { 0.0 } else { 0.3 });
                pen.fill(x - 3, foot - 2, 7, 2, dark);
                pen.fill(x - 1, foot - 7, 3, 5, stone);
                pen.fill(x - 3, foot - 8, 7, 1, dark);
                pen.fill(x - 2, foot - 12, 5, 4, stone);
                pen.fill(x - 1, foot - 11, 3, 3, lamp);
                pen.fill(x - 4, foot - 13, 9, 1, dark);
                pen.fill(x - 2, foot - 14, 5, 1, stone);
                pen.dot(x, foot - 15, stone);
                if s.v.dark {
                    pen.glow(x, foot - 10, 9, c.gold, 0.4);
                }
            }
            Thing::Cactus => {
                let hue = tones(c.green);
                let tall = 11 + size;
                for (a, y, n) in [(0, foot - tall, tall), (-4, foot - 10, 5), (5, foot - 12, 6)] {
                    pen.fill(x + a, y, 3, n, hue[1]);
                    pen.fill(x + a, y, 1, n, hue[0]);
                    pen.fill(x + a + 2, y + 1, 1, n - 1, hue[2]);
                }
                pen.fill(x - 4, foot - 6, 5, 2, hue[1]);
                pen.fill(x + 2, foot - 7, 5, 2, hue[2]);
                pen.fill(x, foot - tall - 1, 2, 1, c.pink);
            }
            Thing::Rock => {
                let stone = if s.space { 0x9A_978F } else { s.haze(if s.v.dark { 0x8A_8478 } else { 0x77_7168 }, 0.85) };
                let n = 4 + size;
                pen.ball(x, foot - n / 2, n, n / 2 + 1, [mix(stone, WHITE, 0.3), stone, mix(stone, 0, 0.35)], i);
                pen.ball(x + n, foot - 1, 3, 2, [mix(stone, WHITE, 0.3), stone, mix(stone, 0, 0.35)], i + 3);
                if s.p.air == Air::Embers && (t + i as f32).sin() > 0.0 {
                    pen.fill(x - 1, foot - 1, 4, 1, c.red);
                }
            }
            Thing::Lander => {
                let foil = c.gold;
                pen.fill(x, foot - 13, 11, 5, 0xE4_E2DA);
                pen.fill(x + 8, foot - 13, 3, 5, 0xA8_A69E);
                pen.fill(x + 2, foot - 15, 7, 2, 0xD0_CEC6);
                pen.fill(x + 3, foot - 11, 2, 2, 0x2A_3A58);
                pen.fill(x - 1, foot - 8, 13, 3, foil);
                pen.fill(x + 4, foot - 5, 3, 2, 0x6A_675F);
                for (a, dir) in [(-1, -1), (11, 1)] {
                    for k in 0..5 {
                        pen.dot(x + a + dir * k / 2, foot - 5 + k, 0xD0_CEC6);
                    }
                    pen.fill(x + a + dir * 2 - 1, foot, 3, 1, 0xD0_CEC6);
                }
                // A flag with a paw.
                pen.fill(x + 20, foot - 14, 1, 14, 0xE4_E2DA);
                pen.fill(x + 21, foot - 14, 9, 6, c.pink);
                pen.fill(x + 24, foot - 11, 3, 2, WHITE);
                for a in [23, 25, 27] {
                    pen.dot(x + a, foot - 13, WHITE);
                }
            }
        });
    }
}

/// What falls or floats: `close` is in front of the cats.
fn drift(pen: &mut Pen, s: &Scene, close: bool) {
    let (c, t) = (s.c, s.v.time);
    if s.p.air == Air::Clear || (s.p.air == Air::Fireflies && !s.v.dark) {
        return;
    }
    let (wide, tall) = ((pen.w + 20) as f32, pen.h as f32);
    let count = pen.w / if close { 60 } else { 14 } + 2;
    for i in 0..count {
        let q = |n: i32| hash(i, n, 120 + i32::from(close));
        let pace = if close { 1.5 } else { 0.7 + 0.5 * q(4) };
        let x0 = q(1) * wide - s.v.walked * pace;
        let place = |x: f32| x.rem_euclid(wide) as i32 - 10;
        match s.p.air {
            Air::Flakes => {
                let y = (q(2) * tall + t * (5.0 + 5.0 * q(3)) * pace).rem_euclid(tall) as i32;
                let n = if close { 2 } else { 1 };
                pen.fill(place(x0 + (t * 0.9 + i as f32).sin() * 3.0), y, n, n, if s.v.dark { WHITE } else { mix(WHITE, c.blue, if close { 0.12 } else { 0.34 }) });
            }
            Air::Petals | Air::Leaves => {
                let y = (q(2) * tall + t * (4.0 + 4.0 * q(3)) * pace).rem_euclid(tall) as i32;
                let x = place(x0 + t * 5.0 * pace + (t * 1.3 + i as f32).sin() * 4.0);
                let flat = (t * 3.0 + i as f32).sin() > 0.0;
                let col = if s.p.air == Air::Petals { mix(c.pink, WHITE, 0.4 * q(5)) } else { [c.red, c.orange, c.gold][(q(5) * 2.99) as usize] };
                if flat { pen.fill(x, y, 2, 1, col) } else { pen.fill(x, y, 1, 2, col) }
            }
            Air::Embers => {
                let up = (q(2) + t * (0.08 + 0.1 * q(3))).fract();
                pen.wash(place(x0 + (t + i as f32).sin() * 5.0), (tall * (1.0 - up)) as i32, if q(5) < 0.5 { c.gold } else { c.red }, 1.0 - up);
            }
            Air::Fireflies => {
                let on = (t * (0.8 + q(3)) + i as f32 * 1.7).sin();
                if i % 3 == 0 && on > 0.0 {
                    let (x, y) = (place(x0 + (t * 0.5 + i as f32).sin() * 9.0), s.gy - 2 - (q(2) * 16.0 + (t * 0.7 + i as f32).cos() * 3.0) as i32);
                    pen.glow(x, y, 4, 0xE8_F08A, 0.5 * on);
                    pen.dot(x, y, mix(s.air, 0xF6_F7B0, on));
                }
            }
            Air::Clear => {}
        }
    }
}

/// What grows or lies at the very front; it stays under the cats.
fn front(pen: &mut Pen, s: &Scene, ground: u32, shade: u32) {
    let (c, t, h) = (s.c, s.v.time, pen.h);
    let most = ((h - s.gy) / 2 - 1).max(2);
    for x in -4..pen.w + 4 {
        let here = s.land(pen, x, 1.35) as i32;
        let q = |n: i32| hash(here, n, 140 + s.v.place as i32);
        let lean = i32::from((t * 1.1 + here as f32 * 0.4).sin() > 0.5);
        match s.p.ground {
            Ground::Grass(hue) => {
                if q(1) < 0.5 {
                    let n = 1 + (q(2) * most as f32) as i32;
                    pen.fill(x, h - n, 1, n, mix(ground, shade, 0.2 + 0.3 * q(3)));
                    pen.dot(x + lean, h - n - 1, mix(hue, WHITE, 0.25));
                }
                if q(4) < 0.06 {
                    let petal = [c.red, c.gold, c.pink, WHITE][(q(5) * 3.99) as usize];
                    let y = h - most + 1;
                    pen.fill(x, y, 1, most, mix(hue, c.ink, 0.2));
                    for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        pen.dot(x + lean + a, y + b - 1, petal);
                    }
                    pen.dot(x + lean, y - 1, c.gold);
                }
            }
            Ground::Sand => {
                if q(1) < 0.025 {
                    if s.p.water {
                        // A shell.
                        pen.fill(x, h - 3, 4, 2, mix(WHITE, c.pink, 0.5));
                        pen.fill(x + 1, h - 4, 2, 1, mix(WHITE, c.pink, 0.2));
                        pen.dot(x + 1, h - 2, c.pink);
                    } else {
                        for a in 0..3 {
                            pen.fill(x + a * 2, h - 2 - a % 2 * 2, 1, 2 + a % 2 * 2, mix(c.gold, c.ink, 0.35));
                        }
                    }
                }
            }
            Ground::Snow => {
                let n = (noise(here as f32 / 11.0, 141) * most as f32 * 0.9) as i32;
                pen.fill(x, h - n, 1, n, if s.v.dark { 0xC9_D6E6 } else { WHITE });
            }
            Ground::Stone | Ground::Moon => {
                if s.v.place == 8 || s.space {
                    if q(1) < 0.05 {
                        pen.fill(x, h - 3, 4, 3, mix(ground, shade, 0.4));
                        pen.fill(x, h - 3, 3, 1, mix(ground, WHITE, 0.35));
                    }
                } else if q(1) < 0.012 {
                    // A leaf on the pavement.
                    pen.fill(x, h - 2, 2, 1, [c.red, c.gold, c.green][(q(2) * 2.99) as usize]);
                }
            }
        }
    }
}

struct Stage {
    air: u32,
    ground: u32,
    shade: u32,
    foot: i32,
}

fn cats(pen: &mut Pen, v: &Vignette, c: &Hues, p: &Place, s: &Stage) {
    let t = v.time;
    let hop = if v.act == Act::Pick { [0, 2, 3, 2, 0][((v.age * 12.0) as usize).min(4)] } else { 0 };
    let left = pen.w / 2 - 23;
    for (cat, x0, k) in [(CatId::Momo, left, 0), (CatId::Mimi, left + 25, 1)] {
        let pose = match v.act {
            Act::Sleep => "sleep",
            Act::Step if ((t * 8.0) as i32 & 1) ^ k == 1 => "walkA",
            Act::Step => "walkB",
            _ => "sit",
        };
        let blink = v.act == Act::Rest && (t * 6.0 + (k * 13) as f32) as i32 % 27 == 0;
        let face = match v.act {
            Act::Pick => "happy",
            Act::Delete => "wide",
            _ if blink => "blink",
            _ => "neutral",
        };
        let rows = cats::rows(cat, pose, face);
        let Some(last) = rows.last() else { continue };
        let tall = rows.len() as i32;
        let top = s.foot - tall - hop;
        let on = |y: i32, x: i32| usize::try_from(y).ok().zip(usize::try_from(x).ok()).and_then(|(y, x)| rows.get(y)?.get(x)).is_some_and(|&b| b != b'.');
        let first = last.iter().position(|&b| b != b'.').unwrap_or(0) as i32;
        let end = last.iter().rposition(|&b| b != b'.').unwrap_or(0) as i32;
        // The shadow falls away from the disc.
        for x in first - 5..=end + 1 {
            for y in 0..2 {
                if dither(x + x0, y) < 0.8 - hop as f32 * 0.15 - if x < first { 0.3 } else { 0.0 } {
                    pen.dot(x0 + x, s.foot + y, mix(s.ground, s.shade, 0.55));
                }
            }
        }
        // In the dark 米米莫 has a rim of light, brighter on the disc's side; 莫莫 has a dark one by day.
        let rim = match cat {
            CatId::Mimi => (v.dark || p.ground == Ground::Moon || p.near == Near::Bamboo).then_some(CREAM),
            CatId::Momo => (!v.dark).then_some(0x5C_3D2E),
        };
        for y in -1..=tall {
            for x in -1..=rows[0].len() as i32 {
                let edge = on(y, x - 1) || on(y, x + 1) || on(y + 1, x) || on(y - 1, x);
                if edge && !on(y, x) && top + y < s.foot {
                    let k = if cat == CatId::Momo { 1.0 } else if on(y, x - 1) || on(y + 1, x) { 0.82 } else { 0.46 };
                    pen.dot(x0 + x, top + y, rim.map_or(s.air, |r| mix(s.air, r, k)));
                }
            }
        }
        for (y, row) in rows.iter().enumerate() {
            for (x, &b) in row.iter().enumerate() {
                if let Some((_, col)) = art::PALETTE.iter().find(|(name, _)| *name == b) {
                    pen.dot(x0 + x as i32, top + y as i32, *col & WHITE);
                }
            }
        }
        if v.act == Act::Sleep && k == 1 {
            let q = (t * 0.5).fract();
            for (x, y) in [(0, 0), (1, 0), (2, 0), (3, 0), (2, 1), (1, 2), (0, 3), (1, 3), (2, 3), (3, 3)] {
                pen.dot(x0 + 19 + x + (q * 3.0) as i32, top - 1 + y - (q * 5.0) as i32, mix(s.air, c.ink, 0.6));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// However far they walk, what stands by the road leaves the columns of the cats free.
    #[test]
    fn nothing_by_the_road_stands_behind_the_cats() {
        let (w, h) = (470, 50);
        let free = |walked| {
            let mut out = vec![0; w * h];
            let (c, v) = (&LIGHT, Vignette { place: 1, dark: false, hour: 12.0, time: 0.0, act: Act::Rest, age: 0.0, walked });
            let places = places(c);
            let s = Scene { v: &v, c, p: &places[1], air: c.paper, gy: 37, reach: 27.0, space: false };
            let mut pen = Pen { out: &mut out, w: w as i32, h: h as i32 };
            pen.fill(0, 0, w as i32, h as i32, c.paper);
            things(&mut pen, &s);
            (CATS.0..CATS.1).flat_map(|x| (0..h as i32).map(move |y| (x + w as i32 / 2, y))).all(|(x, y)| pen.at(x, y) == c.paper)
        };
        assert!((0..400).all(|i| free(i as f32 * 3.0)));
    }

    #[test]
    fn every_place_fills_its_picture() {
        for place in 0..12 {
            for (w, h) in [(90, 50), (720, 50), (168, 84), (500, 206)] {
                for act in [Act::Rest, Act::Step, Act::Pick, Act::Delete, Act::Sleep] {
                    for dark in [false, true] {
                        let mut out = vec![0; w * h];
                        draw(&Vignette { place, dark, hour: 23.9, time: 1234.5, act, age: 0.2, walked: 9_876.5 }, &mut out, w, h);
                        assert!(out.iter().all(|p| p >> 24 == 255), "place {place}");
                    }
                }
            }
        }
    }
}
