//! The deep foreground (Kotlin `GlyphDepthFore` and `GlyphNear`, the prototype's
//! `FRAMES` / `FORES` and `drawFrame` / `drawFore`): what is always in the
//! nearest corner ([`draw_frame`]: reeds, a bank, snow, rock, a kerb and its
//! lamp, embers) and what passes in front of everything, faster than the land
//! ([`draw_fore`]: a trunk and its bough, bamboo, a mast or a pole, a cactus,
//! plumes, an antenna). Pixel for pixel the prototype's arithmetic and rounding.
//!
//! On Android this is drawn by its own view, between the land and the cats; here
//! it is its own list ([`crate::Engine::draw_near`]).

use crate::noise::{h2, modf, n1, round};
use crate::scenes;
use crate::sink::Sink;
use crate::theme::Colors;

/// What the drawing reads besides the place: the picture's size, the light,
/// the motion's clock and the last key's (milliseconds, same clock), and
/// `gust`: the motion is live, so the reeds bend and the bough sways.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub scene: &'static str,
    pub width: f64,
    pub height: f64,
    pub lift: f64,
    pub dark: bool,
    pub still: bool,
    pub clock_ms: f64,
    pub key_at_ms: f64,
    pub gust: bool,
}

/// What passes: points of world per pass, points per unit of mileage, where it starts.
const PASS_SPAN: f64 = 9000.0;
const PASS_SPEED: f64 = 18.0;
const PASS_LEAD: f64 = 2400.0;
/// The pixel of the picture, in points (the prototype's FINE).
const FINE: f64 = 2.0;
/// The coarse pixel of the foreground, in points.
const U: f64 = 4.0;
const NIGHT_BODY: u32 = 0xFF0B_0A0A;

#[derive(Clone, Copy)]
struct Fore {
    bloom: Option<&'static str>,
    snow: bool,
    thin: bool,
    bare: bool,
    bamboo: bool,
    mast: bool,
    pole: bool,
    cactus: bool,
    plumes: bool,
    antenna: bool,
}

const F: Fore = Fore { bloom: None, snow: false, thin: false, bare: false, bamboo: false, mast: false, pole: false, cactus: false, plumes: false, antenna: false };

#[derive(Clone, Copy)]
struct Frame {
    reeds: usize,
    tip: Option<&'static str>,
    rock: bool,
    snow: bool,
    wall: bool,
    lamp: Option<&'static str>,
    ember: Option<&'static str>,
}

const R: Frame = Frame { reeds: 0, tip: None, rock: false, snow: false, wall: false, lamp: None, ember: None };

const FORES: &[(&str, Fore)] = &[
    ("富士", Fore { bloom: Some("pink"), ..F }),
    ("山野", Fore { bloom: Some("green"), ..F }),
    ("紅葉", Fore { bloom: Some("orange"), ..F }),
    ("雪山", Fore { snow: true, ..F }),
    ("竹林", Fore { bamboo: true, ..F }),
    ("海", Fore { mast: true, ..F }),
    ("街", Fore { pole: true, ..F }),
    ("香港", Fore { pole: true, ..F }),
    ("火山", Fore { thin: true, bare: true, ..F }),
    ("沙漠", Fore { cactus: true, ..F }),
    ("月", Fore { plumes: true, ..F }),
    ("月球", Fore { antenna: true, ..F }),
];

const FRAMES: &[(&str, Frame)] = &[
    ("山野", Frame { reeds: 5, tip: Some("green"), ..R }),
    ("海", Frame { rock: true, ..R }),
    ("街", Frame { wall: true, lamp: Some("gold"), ..R }),
    ("竹林", Frame { reeds: 4, tip: Some("green"), ..R }),
    ("雪山", Frame { snow: true, reeds: 2, ..R }),
    ("月", Frame { reeds: 5, ..R }),
    ("富士", Frame { reeds: 5, tip: Some("green"), ..R }),
    ("香港", Frame { wall: true, lamp: Some("magenta"), ..R }),
    ("火山", Frame { rock: true, ember: Some("orange"), ..R }),
    ("沙漠", Frame { rock: true, reeds: 3, tip: Some("ochre"), ..R }),
    ("紅葉", Frame { reeds: 4, tip: Some("orange"), ..R }),
    ("月球", Frame { rock: true, ..R }),
];

/// The reeds: x, height, lean.
const REEDS: [(i32, i32, f64); 5] = [(6, 58, 0.22), (18, 44, 0.3), (30, 50, -0.12), (46, 30, 0.4), (60, 22, 0.1)];
/// Plumes: dx, lean, height.
const PLUMES: [(i32, f64, i32); 4] = [(0, 0.1, 150), (18, -0.06, 190), (34, 0.16, 130), (-16, 0.02, 170)];

fn frame_of(scene: &str) -> Option<Frame> {
    FRAMES.iter().find(|(n, _)| *n == scene).map(|&(_, f)| f)
}

fn fore_of(scene: &str) -> Option<Fore> {
    FORES.iter().find(|(n, _)| *n == scene).map(|&(_, f)| f)
}

/// Whether the place has a corner.
#[must_use]
pub fn has_frame(scene: &str) -> bool {
    frame_of(scene).is_some()
}

/// Whether something passes in front of the place.
#[must_use]
pub fn has_fore(scene: &str) -> bool {
    fore_of(scene).is_some()
}

/// Where what passes is, in points from the left edge: `pos` is the world's
/// mileage and `coast` what it has rolled on by itself. It wraps every 9000
/// points at 18 a unit and is only ever in the picture for a part of that.
#[must_use]
pub fn passes_at(pos: f64, coast: f64) -> f64 {
    modf(PASS_LEAD - (pos + coast) * PASS_SPEED, PASS_SPAN) - 120.0
}

/// Whether what passes, with its left edge at `at`, stands in a picture `width` wide.
#[must_use]
pub fn visible(at: f64, width: f64) -> bool {
    at > -110.0 && at < width + 40.0
}

/// The bough's sway: it answers the typing and settles in four seconds; 0 when the motion is still or not live.
#[must_use]
pub fn sway(s: &State) -> f64 {
    if !s.gust || s.still {
        0.0
    } else {
        2.5 * (s.clock_ms / 700.0).sin() * (1.0 - (s.clock_ms - s.key_at_ms) / 4000.0).max(0.0)
    }
}

/// One of the place's inks, by day or by night.
fn hue(name: Option<&str>, dark: bool) -> Option<u32> {
    scenes::hue(name?, dark)
}

fn snap(v: f64, step: f64) -> f64 {
    f64::from(round(v / step)) * step
}

/// The corner that is always there, bottom left. Draws nothing for a place without one.
pub fn draw_frame(g: &mut dyn Sink, c: Colors, s: &State) {
    let Some(fr) = frame_of(s.scene) else { return };
    let u = U;
    let body = if s.dark { NIGHT_BODY } else { c.ink };
    let base = s.height;
    let tip = hue(fr.tip, s.dark);
    let lit = |g: &mut dyn Sink, x: f64, y: f64, w: f64| {
        if s.dark {
            g.rect(x, y, w, 1.0, c.ink);
        }
    };
    if fr.wall {
        // a town: the kerb, a post, its lamp
        g.rect(0.0, base - 12.0, 72.0, 12.0, body);
        lit(g, 0.0, base - 12.0, 72.0);
        g.rect(36.0, base - 44.0, 8.0, 32.0, body);
        lit(g, 36.0, base - 44.0, 8.0);
        let lamp = hue(fr.lamp, s.dark).unwrap_or(c.red);
        g.rect(34.0, base - 52.0, 12.0, 8.0, lamp);
        g.rect(32.0, base - 50.0, 16.0, 4.0, lamp);
        return;
    }
    let f = FINE;
    for x in (0..84).step_by(FINE as usize) {
        let xd = f64::from(x);
        let smooth = 30.0 * (1.0 - xd / 84.0).powf(1.3) + 5.0 * n1(xd * 0.07, 71);
        let h = snap(
            if fr.rock {
                36.0 * (1.0 - xd / 84.0).powf(0.9) * (0.45 + 0.7 * h2((xd / 10.0).floor() as i32, 73)) + 3.0 * n1(xd * 0.3, 79)
            } else {
                smooth
            },
            f,
        );
        if h > 0.0 {
            if fr.snow {
                g.rect(xd, base - h, f, h, c.paper);
                g.rect(xd, base - h, f, 2.0, c.ink);
                if h2(x, 75) < 0.25 {
                    g.rect(xd, base - h + 8.0 + f64::from((h2(x, 77) * 3.0) as i32 * 4), 2.0, 2.0, c.ink);
                }
            } else {
                g.rect(xd, base - h, f, h, body);
                lit(g, xd, base - h, f);
            }
        }
    }
    if let Some(ember) = fr.ember {
        let col = hue(Some(ember), s.dark).unwrap_or(c.red);
        for (n, &(ex, ey)) in [(14, 44), (30, 34), (8, 58)].iter().enumerate() {
            if s.still || ((s.clock_ms / 500.0 + n as f64) as i32) % 3 != 0 {
                g.rect(f64::from(ex), base - f64::from(ey), u, u, col);
            }
        }
    }
    // The reeds bend to the typing, and come back.
    let gust = if !s.gust || s.still { 0.0 } else { (1.0 - (s.clock_ms - s.key_at_ms) / 3000.0).max(0.0) };
    for (n, &(rx, tall, lean0)) in REEDS.iter().take(fr.reeds).enumerate() {
        let lean = lean0 + gust * 0.22 * (s.clock_ms / 260.0 + n as f64 * 1.7).sin();
        for k in (0..tall).step_by(FINE as usize) {
            let col = match tip {
                Some(t) if k > tall - 12 => t,
                _ => body,
            };
            let kf = f64::from(k);
            g.rect(snap(f64::from(rx) + lean * kf, f), base - 8.0 - kf - f, if kf > f64::from(tall) * 0.6 { 2.0 } else { 4.0 }, f, col);
        }
    }
}

/// What passes in front, with its left edge at `at` and its upper edge at `top`
/// (the prototype's -lift). Nothing when `at` is out of the picture. The bough
/// and its blossoms reach about 20 points above `top`, the plumes about 194
/// points up from the floor: the caller clips.
pub fn draw_fore(g: &mut dyn Sink, c: Colors, s: &State, at: f64, top: f64) {
    let Some(fo) = fore_of(s.scene) else { return };
    let dark = s.dark;
    let u = U;
    let h = s.height;
    if !(-90.0..=s.width + 60.0).contains(&at) {
        return;
    }
    let q4 = |v: f64| snap(v, u);
    let bar = |g: &mut dyn Sink, x: f64, y: f64, w: f64, hh: f64, col: u32| g.rect(q4(x), q4(y), w, hh, col);
    let body = if dark { NIGHT_BODY } else { c.ink };
    if fo.bamboo {
        // three stalks, each with its joints
        let green = hue(Some("green"), dark).unwrap_or(c.ink);
        for (n, &(dx, w, col)) in [(0.0, 14.0, body), (34.0, 10.0, green), (-22.0, 6.0, body)].iter().enumerate() {
            let n = n as f64;
            let mut y = q4(top);
            while y < h {
                let joint = ((y + n * 17.0) % 52.0) < u;
                let x = at + dx + (h - y) * 0.03 * (n - 1.0);
                bar(g, x, y, w, u, if joint { c.paper } else { col });
                if joint {
                    bar(g, x - 2.0, y + u, w + 4.0, u, col);
                } else if dark && col == body {
                    bar(g, x, y, 2.0, u, c.ink); // at night the dark stalks are darkness with one lit edge
                }
                y += u;
            }
        }
        return;
    }
    if fo.mast || fo.pole {
        // a post, and what hangs from it
        let mut y = q4(top);
        while y < h {
            bar(g, at, y, 8.0, u, body);
            if dark {
                bar(g, at, y, 2.0, u, c.ink);
            }
            y += u;
        }
        let hang = if dark { c.ink } else { body };
        if fo.mast {
            for k in 0..30 {
                let kf = f64::from(k);
                g.rect(f64::from(round(at + 8.0 + kf * 2.0)), f64::from(round((top + 30.0 + kf * 2.8) / 2.0)) * 2.0, 2.0, 2.0, hang);
            }
            g.rect(f64::from(round(at - 24.0)), f64::from(round(top + 26.0)), 56.0, 2.0, hang);
        } else {
            bar(g, at - 28.0, top + 22.0, 64.0, u, hang);
            let gold = hue(Some("gold"), dark).unwrap_or(c.red);
            for k in 0..3 {
                let kf = f64::from(k);
                bar(g, at - 28.0 + kf * 28.0, top + 26.0, 4.0, 8.0, hang);
                let lx = q4(at - 30.0 + kf * 28.0);
                let ly = q4(top + 34.0);
                g.rect(lx + 2.0, ly, 4.0, 8.0, gold);
                g.rect(lx, ly + 2.0, 8.0, 4.0, gold);
            }
        }
        return;
    }
    if fo.cactus {
        // a saguaro: one column and its two arms
        let mut y = q4(top + 24.0);
        while y < h {
            bar(g, at, y, 20.0, u, body);
            y += u;
        }
        bar(g, at + 4.0, top + 16.0, 12.0, 8.0, body);
        bar(g, at + 2.0, top + 20.0, 16.0, 4.0, body);
        g.rect(q4(at - 28.0) + 2.0, q4(h * 0.52 - 44.0) - 2.0, 8.0, 2.0, body); // rounded tops
        g.rect(q4(at + 36.0) + 2.0, q4(h * 0.36 - 32.0) - 2.0, 8.0, 2.0, body);
        for k in 0..6 {
            bar(g, at - 4.0 - f64::from(k) * 4.0, h * 0.52, u, 8.0, body);
        }
        y = h * 0.52 - 44.0;
        while y < h * 0.52 {
            bar(g, at - 28.0, y, 12.0, u, body);
            y += u;
        }
        for k in 0..5 {
            bar(g, at + 20.0 + f64::from(k) * 4.0, h * 0.36, u, 8.0, body);
        }
        y = h * 0.36 - 32.0;
        while y < h * 0.36 {
            bar(g, at + 36.0, y, 12.0, u, body);
            y += u;
        }
        if dark {
            y = q4(top + 24.0);
            while y < h {
                bar(g, at, y, 2.0, u, c.ink);
                y += u;
            }
        }
        return;
    }
    if fo.plumes {
        // tall grass gone to seed, the heads catching the light
        for (n, &(dx, lean, tall)) in PLUMES.iter().enumerate() {
            for k in (0..tall).step_by(U as usize) {
                let kf = f64::from(k);
                let x = at + f64::from(dx) + lean * kf;
                let y = h - kf - u;
                let head = k > tall - 44;
                bar(g, x, y, u, u, body);
                if head && h2(n as i32, k) < 0.7 {
                    bar(g, x + if (k & 4) != 0 { u } else { -u }, y, u, u, if dark { c.ink } else { body });
                    if dark {
                        bar(g, x, y, u, u, c.ink);
                    }
                }
            }
        }
        return;
    }
    if fo.antenna {
        // a mast, its dish, the light on top of it
        let mut y = q4(top + 20.0);
        while y < h {
            bar(g, at, y, u, u, c.ink);
            y += u;
        }
        for f in [0.3, 0.5, 0.7] {
            bar(g, at - 8.0, top + (h - top) * f, 20.0, u, c.ink);
        }
        for k in 0..6 {
            let kf = f64::from(k);
            bar(g, at - 12.0 + kf * 4.0, top + 36.0 + (kf - 2.5).abs() * 4.0, u, u, c.ink);
        }
        if s.still || ((s.clock_ms / 600.0) as i32) % 2 != 0 {
            bar(g, at, top + 14.0, u, u, c.red);
        }
        return;
    }
    let fine = FINE;
    let mut y = snap(top, fine);
    while y < h {
        // the trunk: wider toward the ground, never quite straight
        let r = y / 4.0;
        let f = (y - top) / (h - top);
        let w = snap((10.0 + 12.0 * f * f + 4.0 * n1(r * 0.2, 51)) * if fo.thin { 0.6 } else { 1.0 }, fine);
        let x = snap(at + (1.0 - f) * 14.0 + 8.0 * (n1(r * 0.09, 53) - 0.5), fine);
        g.rect(x, y, w, fine, body);
        if dark {
            g.rect(x, y, 2.0, fine, c.ink); // at night: darkness, with the edge the moon is on lit
        }
        y += fine;
    }
    let tint = fo.bloom.map(|b| hue(Some(b), dark).unwrap_or(c.red));
    for k in 0..46 {
        // a bough near the top: it thins as it goes
        let kf = f64::from(k);
        let thick = if k < 14 {
            8.0
        } else if k < 30 {
            6.0
        } else if k < 40 {
            4.0
        } else {
            2.0
        };
        g.rect(snap(at + 20.0 + kf * 2.0, fine), snap(top + 42.0 - kf * 0.75 + 5.0 * n1(kf * 0.16, 59), fine), 2.0, thick, body);
    }
    for k in 0..11 {
        // ... and what is on it
        let kf = f64::from(k);
        let bx = at + 22.0 + kf * 8.0;
        let by = top + 40.0 - kf * 3.0 + 5.0 * n1(kf * 8.0 * 0.08, 59);
        if fo.snow && k % 2 != 0 {
            bar(g, bx, by - u, 12.0, u, c.paper);
        }
        if fo.bare && k > 2 && k % 3 == 0 {
            for j in 1..5 {
                let jf = f64::from(j);
                bar(g, bx + jf * 3.0, by - jf * 6.0, u, 8.0, body); // bare twigs
            }
        }
        if let Some(tint) = tint.filter(|_| k > 1) {
            for j in 0..7 {
                // small, and many: each a cross of five pixels, the middle one the paper's
                let fx = snap(bx + (h2(k, j + 61) - 0.3) * 30.0, fine);
                let fy = snap(by - 6.0 - h2(k, j + 63) * 22.0, fine);
                g.rect(fx - 2.0, fy, 6.0, 2.0, tint);
                g.rect(fx, fy - 2.0, 2.0, 6.0, tint);
                if j % 3 == 0 {
                    g.rect(fx, fy, 2.0, 2.0, c.paper);
                }
            }
        }
    }
}

/// What is nearest, as a view that draws it needs it (Kotlin `GlyphNear`): the
/// place, the picture's size, the light, how much of the motion is on, where
/// what passes stands now, and the world's clock and the last key's.
#[derive(Clone, Debug, PartialEq)]
pub struct Near {
    pub scene: &'static str,
    pub width: f64,
    pub height: f64,
    pub lift: f64,
    pub dark: bool,
    pub still: bool,
    pub level: i32,
    /// How much of the land is there: at a border the corner thins with it and nothing passes while it is not whole.
    pub fog: f64,
    /// Where the light comes from (-1 the left, 1 the right) and how low it is (0..1).
    pub sun_side: i32,
    pub low_light: f64,
    /// Where what passes stands now (its left edge, points).
    pub fore_at: f64,
    pub clock_ms: f64,
    pub key_at_ms: f64,
    /// Debug and shots: what passes is held in place, and drawn whatever the motion says.
    pub held: bool,
}

/// The fog in which what passes in front shows (the land is whole).
pub const FOG_CLEAR: f64 = 0.95;

impl Near {
    /// What passes in front shows only when the land is whole.
    #[must_use]
    pub fn clear(&self) -> bool {
        self.fog >= FOG_CLEAR
    }

    /// Something passes in front at all: not with the lightest setting, and not with reduced motion.
    #[must_use]
    pub fn passes(&self) -> bool {
        self.level >= 1 && !self.still && self.clear() && has_fore(self.scene)
    }

    /// The drawing's state.
    #[must_use]
    pub fn state(&self) -> State {
        State {
            scene: self.scene,
            width: self.width,
            height: self.height,
            lift: self.lift,
            dark: self.dark,
            still: self.still,
            clock_ms: self.clock_ms,
            key_at_ms: self.key_at_ms,
            gust: !self.still,
        }
    }

    /// The corner (unless `front`, the second drawing in front of the cats) and
    /// what passes, when it is in the picture. Nothing above the keyboard's top.
    pub fn draw(&self, g: &mut dyn Sink, c: Colors, front: bool) {
        let st = self.state();
        if !front {
            if self.fog < 1.0 {
                draw_frame(&mut TopClip { g: &mut Fade { g: &mut *g, alpha: self.fog }, min_y: 0.0 }, c, &st);
            } else {
                draw_frame(&mut TopClip { g: &mut *g, min_y: 0.0 }, c, &st);
            }
        }
        self.draw_passing(g, c);
    }

    /// What passes, alone, when it is in the picture: for the drawing in front of the cats, which the caller clips
    /// to where they stand (Android `GlyphController.drawForeLive`).
    pub fn draw_passing(&self, g: &mut dyn Sink, c: Colors) {
        if self.passes() || self.held {
            draw_fore(&mut TopClip { g, min_y: 0.0 }, c, &self.state(), self.fore_at, 0.0);
        }
    }
}

/// Nothing above `min_y`: the strip above the keyboard is not for what is near.
pub struct TopClip<'a> {
    pub g: &'a mut dyn Sink,
    pub min_y: f64,
}

impl Sink for TopClip<'_> {
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: u32) {
        if y + h <= self.min_y {
            return;
        }
        if y < self.min_y {
            self.g.rect(x, self.min_y, w, y + h - self.min_y, color);
        } else {
            self.g.rect(x, y, w, h, color);
        }
    }

    fn text(&mut self, ch: char, cx: f64, cy: f64, size: i32, mono: bool, color: u32, weight: u16) {
        self.g.text(ch, cx, cy, size, mono, color, weight);
    }
}

/// Everything drawn through it is thinner by `alpha` (0..1): the corner's bank dissolves with the fog at a border.
pub struct Fade<'a> {
    pub g: &'a mut dyn Sink,
    pub alpha: f64,
}

impl Fade<'_> {
    fn fade(&self, color: u32) -> u32 {
        let a = ((f64::from(color >> 24) * self.alpha) as i32).clamp(0, 255) as u32;
        (a << 24) | (color & 0x00FF_FFFF)
    }
}

impl Sink for Fade<'_> {
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: u32) {
        let c = self.fade(color);
        self.g.rect(x, y, w, h, c);
    }

    fn text(&mut self, ch: char, cx: f64, cy: f64, size: i32, mono: bool, color: u32, weight: u16) {
        let c = self.fade(color);
        self.g.text(ch, cx, cy, size, mono, c, weight);
    }
}
