//! 行旅長卷: the companion app's journey as one long handscroll (FINAL.md §2.2; the prototype
//! `design-preview/pc/b-scroll/scroll.js`, `geometry`, `buildScroll`, `rangeCanvas`, `afterVisit`, `todayPiece`).
//! The first day is at the left and today at the right; after today a little blank paper. Three distances, a semantic
//! zoom and not a magnifier ([`Lens`]):
//!
//! * **年** (year): every typed day a mountain, as high as the day's size band, the place reached that day along its
//!   ridge in the place's own ink and type; the months far behind, pale; stars over days that ran into the night; the
//!   festivals by the road; a flag on the highest; the two cats on today's.
//! * **月** (month): the same range wider, every day with its date and its seal (one paw, or two when both cats were
//!   petted), the months parted by a band of mounting silk with the month written down it (隔水).
//! * **日** (day): the road itself. Each run of days in one place is one picture of that place, as long as its days'
//!   size bands say ([`DAY_LEN`]); place meets place under bands of cloud (霞); the days are ticked along the top with
//!   their dates; the last place is today's, with the two cats standing in it, and the paper takes the picture back
//!   toward the right.
//!
//! Days whose place is not known (recorded before the ledger kept places, or by a phone) are not guessed at: the ones
//! before the first known day are rolled up on the left axis, 「更早的路已經捲起來了」; a run of them later on is a short
//! fold of the scroll in the day lens (and a mountain in plain ink at the year and month distances).
//!
//! FINAL.md §2.2's changes against the prototype: no 「此刻」 and no 「題跋」 (the right end is today, then blank paper);
//! every past day draws the place really reached ([`Day::place`]); 1× type on whole pixels (all of it goes through
//! [`Canvas`]); the 截一段 frame is only the picture, the dates, the places' names and one seal ([`Scroll::share`]); the
//! pixel pools without 「口日田回目円」 ([`crate::pools::PixelHanzi::Removed`]).
//!
//! # Tiles
//!
//! The scroll is laid out in points along one axis ([`Geometry`]), and drawn a tile at a time: [`Scroll::tile`] draws
//! any stretch of it at a whole `k`, and two tiles side by side meet pixel for pixel (every mark is placed in the
//! scroll's own coordinates, every place picture in its own, and a tile only draws the cells it touches). A year at
//! 3440 points is many tiles, never one bitmap. The 引首 (the head block, [`Geometry::lead`]) is the companion's own
//! page at the left; its pictures are in [`crate::lead`]. Tiles leave it transparent.
//!
//! # Skins
//!
//! The painting is 字景 under every skin (the phone's rule). Under 字景 it is the whole page: the blank paper after
//! today is part of it. Under a paper skin it is a plate laid on the skin's paper (rounded, with a hairline and a
//! shadow, all left to the page: [`Geometry::top`] and [`Geometry::painting`] say where it goes), the seals are the
//! paper skins' 朱印 and the rollers round rods, as the prototype draws them; the labels stay in the pixel face.
//!
//! Like the rest of the crate: no clock (today is the caller's), no randomness, no file, no `unsafe`, and no input
//! panics: days are sorted, deduplicated, clamped and kept to the last [`MAX_DAYS`]; sizes are clamped.

use crate::cats::{self, CatSprite};
use crate::noise::{bayer, h2, n1, round};
use crate::page::{self, Kasumi, Roll, Tokens, Type};
use crate::pools::{PixelHanzi, Pools};
use crate::raster::{over_premultiplied, Canvas, MAX_K, MAX_SIDE};
use crate::scape::Scape;
use crate::scenes::{self, ALL};
use crate::sink::Sink;
use crate::theme::{Colors, Layout, Poster, Theme, MAX_EXTENT};
use crate::world::{CatId, World};

/// The ruler along the top of the painting, where the years and the days are written.
pub const RULER: f64 = 24.0;
/// How far a place lies over the one before it, thinning out (`OVER`).
pub const OVER: f64 = 72.0;
/// The most days the scroll holds (the ledger keeps the last 400 local days).
pub const MAX_DAYS: usize = 400;
/// How long a day is at the day distance, in points, by its size band (FINAL.md §10 (b): the band stands for the length).
pub const DAY_LEN: [f64; 5] = [120.0, 180.0, 260.0, 360.0, 480.0];
/// The rolled-up earlier road at the left of the painting.
pub const ROLL_W: f64 = 72.0;
/// A fold of the scroll where a run of days has no known place, at the day distance.
pub const FOLD_W: f64 = 32.0;
/// What the left axis says of the days before the ledger kept places.
pub const ROLLED: &str = "更早的路已經捲起來了";
/// The most device pixels one tile holds (64 MB): a wider tile is cut to it.
pub const MAX_TILE: u64 = 1 << 24;
/// The paper skins' plate stands this far in from the top and the bottom of the scroll's height.
pub const PLATE_INSET: f64 = 14.0;

const MONTHS: [&str; 12] = ["一月", "二月", "三月", "四月", "五月", "六月", "七月", "八月", "九月", "十月", "十一月", "十二月"];

/// How each place looks on the scroll (`LOOK`): the ink along its ridge, the pool of its days' type, its seal's picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub hue: &'static str,
    pub pool: &'static str,
    pub mark: &'static str,
}

/// The places' looks, in the order of [`crate::scenes::ALL`].
pub const LOOK: [Look; 12] = [
    Look { hue: "green", pool: "grass", mark: "hut" },
    Look { hue: "blue", pool: "wave", mark: "light" },
    Look { hue: "gold", pool: "window", mark: "lamp" },
    Look { hue: "green", pool: "stem", mark: "lantern" },
    Look { hue: "ice", pool: "snow", mark: "pine" },
    Look { hue: "gold", pool: "star", mark: "moon" },
    Look { hue: "pink", pool: "rock", mark: "pagoda" },
    Look { hue: "magenta", pool: "window", mark: "tram" },
    Look { hue: "orange", pool: "rock", mark: "volcano" },
    Look { hue: "ochre", pool: "dust", mark: "saguaro" },
    Look { hue: "orange", pool: "leaf", mark: "deer" },
    Look { hue: "ice", pool: "dust", mark: "lander" },
];

/// One day of the ledger, as plain data (the pets' `Mark`, the companion's `MarkView`): the local day index (days since
/// 1970-01-01), the size band 0–4, who was petted (1 米米莫, 2 莫莫, 3 both), the parts of the day with typing
/// (`1 << part`, 清晨 白天 傍晚 晚上 深夜), the place the cats had walked to (an index of [`crate::scenes::ALL`]; `None`
/// when not known), and a festival that day (an index of [`page::FESTIVALS`]; the ledger has none yet).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Day {
    pub day: u32,
    pub size: u8,
    pub who: u8,
    pub part: u8,
    pub place: Option<u8>,
    pub fest: Option<u8>,
}

/// The three distances.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Lens {
    /// 年 · 行旅: every day a mountain.
    #[default]
    Year,
    /// 月 · 爪印本: every day a mountain with its date and its seal, the months parted.
    Month,
    /// 日 · 那段路: the road itself.
    Day,
}

/// What the page wears: 字景 (the painting is the page), or a paper skin with its tokens (the painting is a plate).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skin {
    Glyph,
    Paper(Tokens),
}

/// How the scroll is shown: the distance, the window's width (the year distance fits what it can into it) and the
/// scroll's height in points (the prototype's `rh`: the window less its title bar, 天頭 and 地腳), light or dark, the
/// skin, the effects level (2 as the prototype) and depth (縱深: on, as shipped and as the prototype's pages, which
/// ask for `&deep`; off is the first-version picture).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub lens: Lens,
    pub width: f64,
    pub height: f64,
    pub dark: bool,
    pub skin: Skin,
    pub level: i32,
    pub deep: bool,
}

impl View {
    /// 字景, light, at level 2, with depth.
    #[must_use]
    pub fn new(lens: Lens, width: f64, height: f64) -> Self {
        Self { lens, width, height, dark: false, skin: Skin::Glyph, level: 2, deep: true }
    }
}

/// Where everything is along the scroll, in points from its left. Tiles are [`Geometry::height`] tall and start at
/// [`Geometry::top`] in the scroll's height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub lens: Lens,
    /// The whole scroll's width.
    pub total: f64,
    /// 引首, the head block the companion lays out itself: (x, width).
    pub lead: (f64, f64),
    /// The painting (under a paper skin, the plate): (x, width).
    pub painting: (f64, f64),
    /// The rolled-up earlier road at the painting's left, when there is one: (x, width).
    pub rolled: Option<(f64, f64)>,
    /// Where the days are: (x, width).
    pub days: (f64, f64),
    /// The blank paper after today: (x, width).
    pub tail: (f64, f64),
    /// The painting's top in the scroll's height, and its height.
    pub top: f64,
    pub height: f64,
    /// Points a day at the year distance (4–12); 44 at the month distance; 0 at the day distance.
    pub col: f64,
}

/// A run of days in one place, at the day distance (in points from the days' left).
#[derive(Clone, Debug, PartialEq)]
struct Visit {
    scene: usize,
    x0: f64,
    /// Where its last day ends (today's place: where its picture ends).
    x1: f64,
    /// Its picture's width: on to `x1`, and [`OVER`] under the next place.
    w: f64,
    /// Thins out at its left over the place before.
    mist: bool,
    first: usize,
    last: usize,
    seed: i32,
    /// Today's place: where the stretch with the two cats begins.
    now: Option<f64>,
}

/// The year and month ranges, worked out once for a view.
#[derive(Clone, Debug, Default)]
struct Ranges {
    base: f64,
    top: Vec<f32>,
    cap: Vec<f32>,
    far: Vec<f32>,
    owner: Vec<i32>,
    /// Each drawn day's summit (x, y).
    peaks: Vec<(f64, f64)>,
    peak: Option<usize>,
}

/// 截一段: the picture a stretch of days is saved as, and where the page puts the clay cats on its edge (paper skins;
/// the pixel cats of 字景 are in the picture).
#[derive(Clone, Debug)]
pub struct Share {
    pub canvas: Canvas<'static>,
    /// Paper skins: where the clay cats lean on the plate, as the prototype's `clayOnEdge` puts them: the left of the
    /// first cat, the plate's top edge, and the cats' height. Each picture is that tall with 0.84 of it above the edge
    /// (its top at `edge − 0.84 × height`; the paws over the edge, the rest hidden behind it), the second cat
    /// `0.82 × height` to the right of the first. The paper cut is [`SHARE_LIFT`] points taller than 字景's so that
    /// the cats are wholly inside it. `None` under 字景, whose pixel cats are in the picture.
    pub cats: Option<(f64, f64, f64)>,
    /// Paper skins: where the brand title 「喵撲 Meowpuut」 goes (left, baseline), its seal already drawn after it.
    pub title: Option<(f64, f64)>,
}

/// How much taller the paper skins' 截一段 is than 字景's 1400 × 380: room above the plate for the clay cats' heads
/// ([`Share::cats`]).
pub const SHARE_LIFT: f64 = 24.0;

/// Which roller ([`Scroll::roller`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// The journey as a long scroll: the days, how they are shown, and the pictures of the places it has drawn lately.
pub struct Scroll {
    days: Vec<Day>,
    today: u32,
    /// How many days at the start have no known place (rolled up).
    rolled: usize,
    view: View,
    geo: Geometry,
    /// Each day's stretch, from the days' left; `None` for a rolled-up day.
    spans: Vec<Option<(f64, f64)>>,
    /// Month distance: where the silk before a day's month begins, on the month's first day.
    seps: Vec<Option<f64>>,
    ranges: Ranges,
    visits: Vec<Visit>,
    folds: Vec<(f64, f64)>,
    pools: Pools,
    /// Pictures of places lately drawn: (visit, view key, the picture, its world).
    pictures: Vec<(usize, u64, Scape, World)>,
}

/// The days kept in order: one a day (the later of two copies wins), the values in range, the last [`MAX_DAYS`].
fn clean(days: &[Day]) -> Vec<Day> {
    let mut out: Vec<Day> = days
        .iter()
        .filter(|d| d.day != 0)
        .map(|d| Day {
            day: d.day,
            size: d.size.min(4),
            who: d.who & 3,
            part: d.part & 0b1_1111,
            place: d.place.filter(|&p| usize::from(p) < ALL.len()),
            fest: d.fest.filter(|&f| usize::from(f) < page::FESTIVALS.len()),
        })
        .collect();
    out.sort_by_key(|d| d.day);
    out.dedup_by(|later, earlier| {
        if later.day == earlier.day {
            *earlier = *later;
            true
        } else {
            false
        }
    });
    let cut = out.len().saturating_sub(MAX_DAYS);
    out.drain(..cut);
    out
}

/// The civil date of a local day index (days since 1970-01-01): year, month 0–11, day 1–31.
#[must_use]
pub fn civil(day: u32) -> (i64, usize, u32) {
    let z = i64::from(day) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, (m - 1) as usize, d)
}

/// 「十一月 23 日」.
#[must_use]
pub fn date_text(day: u32) -> String {
    let (_, m, d) = civil(day);
    format!("{} {d} 日", MONTHS[m])
}

/// 「2026 年 十一月 23 日」.
#[must_use]
pub fn date_long(day: u32) -> String {
    let (y, m, d) = civil(day);
    format!("{y} 年 {} {d} 日", MONTHS[m])
}

/// The month's name, 「一月」… 「十二月」.
#[must_use]
pub fn month_name(m: usize) -> &'static str {
    MONTHS[m.min(11)]
}

/// Every place on the scroll is framed alike (`frameOf`): the line the cats walk near the foot, the land about as tall
/// as the phone's wide picture, the rest sky (a tall window gets more sky, not taller mountains).
#[must_use]
pub fn frame_of(ph: f64) -> Poster {
    Poster { ridge: f64::from(round(ph - (ph * 0.14).max(64.0))), fs: (400.0 / ph).clamp(0.3, 0.72), disc: (400.0 / ph).clamp(0.3, 1.0) }
}

/// The theme the scroll's pictures are drawn in.
fn theme_of(v: &View) -> Theme {
    if v.deep {
        Theme::new(v.dark, v.level)
    } else {
        Theme::flat(v.dark, v.level)
    }
}

/// A place framed as the scroll frames it, `w` × `h`, at a point of the journey (`pos`, `epoch`): the picture and its
/// world, ready to draw (the prototype's `sceneImage` with `skyDisc`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn place_picture(theme: Theme, scene: usize, w: f64, h: f64, poster: Poster, pos: i32, epoch: i32, sky_disc: bool) -> (Scape, World) {
    let mut world = World::new(theme);
    world.form_fix = Some(1.0);
    world.pos = f64::from(pos);
    world.target = pos;
    world.epoch = epoch;
    world.scene = scene.min(ALL.len() - 1);
    let mut layout = Layout::new(w.clamp(1.0, MAX_EXTENT), h.clamp(1.0, MAX_EXTENT), &[], 30.0, 0.0, 0.0, 0.0);
    layout.poster = Some(poster);
    let mut scape = Scape::new();
    scape.calm = false;
    scape.wear(&world.theme, world.scene, &layout);
    world.gain = scape.walk_gain();
    if sky_disc {
        if let Some(d) = scenes::scene(world.scene).sky.disc.filter(|d| d.y < 0.4 && !d.earth) {
            scape.set_disc_y(f64::from(round(RULER + 50.0 + d.y * (scape.height() * 0.55))));
        }
    }
    (scape, world)
}

/// Lays `src` (the same size and origin) over `dst`.
pub(crate) fn lay_over(dst: &mut Canvas, src: &Canvas) {
    for (d, &s) in dst.pixels.iter_mut().zip(&src.pixels) {
        if s != 0 {
            *d = over_premultiplied(s, *d);
        }
    }
}

/// The two pixel cats standing with their feet at `feet(x)` (米米莫 at `x`, 莫莫 a cat's length behind her).
pub(crate) fn two_cats(sink: &mut dyn Sink, c: Colors, dark: bool, x: f64, feet: &dyn Fn(f64) -> f64, pose: &str, suit: bool) {
    for (cat, cx) in [(CatId::Momo, x - 62.0), (CatId::Mimi, x)] {
        let top = f64::from(round(feet(cx + 20.0) - cats::tall(cat) as f64 * 2.0));
        let s = CatSprite { cat, pose, face: "neutral", x: f64::from(round(cx)), y: top, px: 2.0, eyes_only: dark && cat == CatId::Mimi && !suit, suit, alpha: 1.0 };
        cats::draw(sink, &s, c, dark);
    }
}

impl Scroll {
    /// The scroll of these days (in any order; see [`Day`]), with `today` the local day index now, shown as `view`.
    #[must_use]
    pub fn new(days: &[Day], today: u32, view: View) -> Self {
        let days = clean(days);
        let rolled = days.iter().take_while(|d| d.place.is_none()).count();
        let mut s = Self {
            days,
            today,
            rolled,
            view,
            geo: Geometry { lens: view.lens, total: 0.0, lead: (0.0, 0.0), painting: (0.0, 0.0), rolled: None, days: (0.0, 0.0), tail: (0.0, 0.0), top: 0.0, height: 0.0, col: 0.0 },
            spans: Vec::new(),
            seps: Vec::new(),
            ranges: Ranges::default(),
            visits: Vec::new(),
            folds: Vec::new(),
            pools: Pools::new(PixelHanzi::Removed),
            pictures: Vec::new(),
        };
        s.set_view(view);
        s
    }

    /// Shows the scroll another way (another distance, size, appearance or skin): lays it out again.
    pub fn set_view(&mut self, view: View) {
        let fin = |v: f64, lo: f64, hi: f64, def: f64| if v.is_finite() { v.clamp(lo, hi) } else { def };
        self.view = View { width: fin(view.width, 320.0, MAX_EXTENT, 1280.0), height: fin(view.height, 120.0, 4096.0, 684.0), level: view.level.clamp(0, 3), ..view };
        self.pictures.clear();
        self.lay_out();
    }

    /// How the scroll is shown.
    #[must_use]
    pub fn view(&self) -> View {
        self.view
    }

    /// Where everything is.
    #[must_use]
    pub fn geometry(&self) -> Geometry {
        self.geo
    }

    /// The days held, oldest first (sorted, one a day, at most [`MAX_DAYS`]).
    #[must_use]
    pub fn days(&self) -> &[Day] {
        &self.days
    }

    /// How many of the first days are rolled up (no known place).
    #[must_use]
    pub fn rolled_days(&self) -> usize {
        self.rolled
    }

    /// Where day `i` (of [`Scroll::days`]) is along the scroll: (left, right) in points. `None` for a rolled-up day.
    #[must_use]
    pub fn day_span(&self, i: usize) -> Option<(f64, f64)> {
        let (a, b) = (*self.spans.get(i)?)?;
        Some((self.geo.days.0 + a, self.geo.days.0 + b))
    }

    /// The day under point `x` of the scroll, or the nearest drawn one; `None` when no day is drawn.
    #[must_use]
    pub fn day_at(&self, x: f64) -> Option<usize> {
        let x = x - self.geo.days.0;
        let mut best = None;
        let mut gap = f64::INFINITY;
        for (i, s) in self.spans.iter().enumerate() {
            let Some((a, b)) = *s else { continue };
            if x >= a && x < b {
                return Some(i);
            }
            let g = ((a + b) / 2.0 - x).abs();
            if g < gap {
                gap = g;
                best = Some(i);
            }
        }
        best
    }

    fn paper(&self) -> bool {
        matches!(self.view.skin, Skin::Paper(_))
    }

    fn tokens(&self) -> Tokens {
        match self.view.skin {
            Skin::Paper(t) => t,
            Skin::Glyph => Tokens::glyph(self.view.dark),
        }
    }

    fn colors(&self) -> Colors {
        Colors::of(self.view.dark)
    }

    // ---- layout ---------------------------------------------------------------------------------------------------

    fn lay_out(&mut self) {
        let v = self.view;
        let paper = self.paper();
        let n = self.days.len();
        let lead_w = if v.width >= 2000.0 { 640.0 } else { 560.0 };
        let top = if paper { PLATE_INSET } else { 0.0 };
        let ph = (v.height - 2.0 * top).round();
        let mut x = lead_w + if paper { 10.0 } else { 0.0 };
        let painting_x = x;
        let rolled = (self.rolled > 0).then_some((x, ROLL_W));
        if rolled.is_some() {
            x += ROLL_W;
        }
        let days_x = x;
        let tail_w = (v.width * 0.06).round().max(120.0);
        self.spans = vec![None; n];
        self.seps = vec![None; n];
        self.visits.clear();
        self.folds.clear();
        self.ranges = Ranges::default();
        let drawn: Vec<usize> = (self.rolled..n).collect();
        let mut col = 0.0;
        let days_w = match v.lens {
            Lens::Year => {
                let pad = 36.0;
                let room = v.width - lead_w - tail_w - 2.0 * pad - if rolled.is_some() { ROLL_W } else { 0.0 } - if paper { 28.0 } else { 0.0 };
                col = (room / drawn.len().max(1) as f64).floor().clamp(4.0, 12.0);
                for (j, &i) in drawn.iter().enumerate() {
                    let x0 = pad + j as f64 * col;
                    self.spans[i] = Some((x0, x0 + col));
                }
                drawn.len() as f64 * col + 2.0 * pad
            }
            Lens::Month => {
                col = 44.0;
                let mut px = 0.0;
                for (j, &i) in drawn.iter().enumerate() {
                    if j == 0 || self.month_of(i) != self.month_of(drawn[j - 1]) {
                        self.seps[i] = Some(px);
                        px += 40.0;
                    }
                    self.spans[i] = Some((px + 6.0, px + 6.0 + col));
                    px += col;
                }
                px + 30.0
            }
            Lens::Day => self.lay_out_road(&drawn, v.width),
        };
        x += days_w;
        let days = (days_x, days_w);
        let (painting, tail) = if paper {
            ((painting_x, x - painting_x), (x + 18.0, tail_w))
        } else {
            ((painting_x, x + tail_w - painting_x), (x, tail_w))
        };
        self.geo = Geometry { lens: v.lens, total: tail.0 + tail.1, lead: (0.0, lead_w), painting, rolled, days, tail, top, height: ph, col };
        if v.lens != Lens::Day {
            self.work_out_ranges(&drawn);
        }
    }

    fn month_of(&self, i: usize) -> (i64, usize) {
        let (y, m, _) = civil(self.days[i].day);
        (y, m)
    }

    /// The day distance: runs of days in one place, folds where the place is not known, today's place at the end.
    fn lay_out_road(&mut self, drawn: &[usize], vw: f64) -> f64 {
        let now_w = (vw * 0.36).round().clamp(420.0, 900.0);
        let mut pos = 0.0;
        let mut j = 0;
        let mut after_fold = true;
        while j < drawn.len() {
            let i = drawn[j];
            match self.days[i].place {
                Some(p) => {
                    let scene = usize::from(p);
                    let x0 = pos;
                    let mut last = i;
                    while j < drawn.len() && self.days[drawn[j]].place == Some(p) {
                        let d = drawn[j];
                        let len = DAY_LEN[usize::from(self.days[d].size)];
                        self.spans[d] = Some((pos, pos + len));
                        pos += len;
                        last = d;
                        j += 1;
                    }
                    if let Some(prev) = self.visits.last_mut().filter(|_| !after_fold) {
                        prev.w = prev.x1 - prev.x0 + OVER;
                    }
                    let seed = self.days[i].day as i32;
                    self.visits.push(Visit { scene, x0, x1: pos, w: pos - x0, mist: !after_fold, first: i, last, seed, now: None });
                    after_fold = false;
                }
                None => {
                    let from = j;
                    while j < drawn.len() && self.days[drawn[j]].place.is_none() {
                        j += 1;
                    }
                    let each = FOLD_W / (j - from) as f64;
                    for (k, &d) in drawn[from..j].iter().enumerate() {
                        self.spans[d] = Some((pos + k as f64 * each, pos + (k + 1) as f64 * each));
                    }
                    self.folds.push((pos, pos + FOLD_W));
                    pos += FOLD_W;
                    after_fold = true;
                }
            }
        }
        if let Some(last) = self.visits.last_mut().filter(|_| !after_fold) {
            last.now = Some(pos);
            pos += now_w;
            last.x1 = pos;
            last.w = pos - last.x0;
        }
        pos
    }

    /// The year and month ranges (`rangeCanvas`'s first half): the tops of every day's mountain, the months behind.
    fn work_out_ranges(&mut self, drawn: &[usize]) {
        let month = self.view.lens == Lens::Month;
        let w = self.geo.days.1;
        let ph = self.geo.height;
        let base = ph - if month { 92.0 } else { 46.0 };
        let room = base - RULER - if month { 150.0 } else { 120.0 };
        let tallest = (room * if month { 0.72 } else { 0.62 }).min((ph * 0.45).max(if month { 420.0 } else { 380.0 }));
        let ht: Vec<f64> = [0.1, 0.22, 0.4, 0.66, 1.0].iter().map(|f| f * tallest).collect();
        let n = (w / 3.0).ceil().max(0.0) as usize + 2;
        let mut r = Ranges { base, top: vec![base as f32; n], cap: vec![0.0; n], far: vec![base as f32; n], owner: vec![-1; n], peaks: Vec::new(), peak: None };
        let col = self.geo.col;
        for &i in drawn {
            let d = self.days[i];
            let Some((a, b)) = self.spans[i] else { continue };
            let band = usize::from(d.size);
            let x0 = (a + b) / 2.0;
            let hh = ht[band] * (0.86 + 0.26 * h2(d.day as i32, 41));
            r.peaks.push((x0, base - hh));
            let half = if month { col * 0.62 + 10.0 + band as f64 * 10.0 } else { (col * (1.5 + band as f64 * 0.9) + 6.0).max(18.0 + band as f64 * 18.0 + hh * 0.35) };
            page::lift(&mut r.top, base, x0, hh, half, 1.2, 2.0, Some((&mut r.cap, if band == 4 { 15.0 } else { 0.0 })), Some((&mut r.owner, i as i32)));
        }
        // the months, far behind, pale
        let mut from = 0;
        for j in 1..=drawn.len() {
            if j == drawn.len() || self.month_of(drawn[j]) != self.month_of(drawn[j - 1]) {
                let most = drawn[from..j].iter().map(|&i| usize::from(self.days[i].size)).max().unwrap_or(0);
                let (a, b) = (r.peaks[from].0, r.peaks[j - 1].0);
                page::lift(&mut r.far, base, (a + b) / 2.0, ht[most] * 1.2 + 16.0, (b - a) / 2.0 + 60.0, 1.6, 4.0, None, None);
                from = j;
            }
        }
        r.peak = r.peaks.iter().enumerate().fold(None, |best: Option<(usize, f64)>, (i, p)| match best {
            Some((_, y)) if y <= p.1 => best,
            _ => Some((i, p.1)),
        })
        .map(|(i, _)| i);
        self.ranges = r;
    }

    // ---- drawing --------------------------------------------------------------------------------------------------

    /// Draws the stretch of the scroll from `x` (points from its left) `w` points wide, [`Geometry::height`] tall, at
    /// `k` device pixels a point (1..=16): the painting where there is one, transparent elsewhere (the 引首, and under a
    /// paper skin round the plate). Tiles that meet meet pixel for pixel. A tile is at most [`MAX_SIDE`] device pixels
    /// a side and [`MAX_TILE`] in all: a `k` or a width past that is cut to it.
    pub fn tile(&mut self, x: i32, w: u32, k: u32) -> Canvas<'static> {
        let ph = self.geo.height.max(1.0) as u32;
        let k = k.clamp(1, MAX_K).min((MAX_SIDE / ph).max(1));
        let w = w.clamp(1, MAX_SIDE / k).min(((MAX_TILE / (u64::from(ph) * u64::from(k * k))) as u32).max(1));
        let mut cv = Canvas::new(w, ph, k).with_origin(x, 0);
        let (tx0, tx1) = (f64::from(x), f64::from(x) + f64::from(w));
        let c = self.colors();
        let (px0, pw) = self.geo.painting;
        let (a, b) = (tx0.max(px0), tx1.min(px0 + pw));
        if a >= b {
            return cv;
        }
        cv.rect(a, 0.0, b - a, f64::from(ph), c.paper);
        if let Some((rx, rw)) = self.geo.rolled.filter(|&(rx, rw)| rx < tx1 && rx + rw > tx0) {
            self.draw_rolled(&mut cv, rx, rw);
        }
        match self.view.lens {
            Lens::Year | Lens::Month => self.draw_ranges(&mut cv, tx0, tx1),
            Lens::Day => self.draw_road(&mut cv, tx0, tx1),
        }
        cv
    }

    /// [`Scroll::tile`] as straight RGBA bytes, row by row (for a `<canvas>`'s `ImageData`).
    pub fn tile_rgba(&mut self, x: i32, w: u32, k: u32) -> (u32, u32, Vec<u8>) {
        let cv = self.tile(x, w, k);
        (cv.width, cv.height, cv.to_rgba8())
    }

    /// The rolled-up earlier road: the left axis, and what it says.
    fn draw_rolled(&self, cv: &mut Canvas, x: f64, _w: f64) {
        let c = self.colors();
        let t = self.tokens();
        let ph = self.geo.height;
        let share = (self.rolled as f64 / self.days.len().max(1) as f64).min(1.0);
        let thick = 10.0 + (16.0 * share.sqrt()).round();
        let (y, h) = (RULER + 12.0, ph - RULER - 36.0);
        let tw = match self.view.skin {
            Skin::Glyph => page::roller(cv, c, self.view.dark, x + 14.0, y, h, thick, Roll { cap: 8.0, light: true, fill: None }),
            Skin::Paper(tok) => page::paper_roller(cv, &tok, x + 14.0, y, h, thick, 8.0),
        };
        page::say_down(cv, ROLLED, x + 14.0 + tw + 18.0, y + 18.0, 15.0, Type::ink(t.mute).halo(c.paper));
    }

    /// The world the ranges' type is set with.
    fn range_world(&self) -> World {
        let mut w = World::new(theme_of(&self.view));
        w.form_fix = Some(1.0);
        w
    }

    /// 年 and 月 (`rangeCanvas`'s second half), for the stretch `tx0..tx1` of the scroll.
    fn draw_ranges(&self, cv: &mut Canvas, tx0: f64, tx1: f64) {
        let month = self.view.lens == Lens::Month;
        let dark = self.view.dark;
        let c = self.colors();
        let t = self.tokens();
        let ox = self.geo.days.0;
        let w = self.geo.days.1;
        let ph = self.geo.height;
        let r = &self.ranges;
        let base = r.base;
        let world = self.range_world();
        let (lx0, lx1) = (tx0 - ox, tx1 - ox);
        let cols = ((lx0 / 6.0).floor() as i32, (lx1 / 6.0).ceil() as i32);
        let days = &self.days;
        let ice = page::hue_or("ice", dark, c.ink);
        page::range(cv, &world, &self.pools, c, ox, w, cols, &page::Range { base, top: &r.far, cap: None, tone: 0.34, seed: 23, span: 140.0, part: "pinyin", ink: Some(ice), hue_at: None, part_at: None });
        let owner = &r.owner;
        let place_of = |i: usize| owner.get(i).and_then(|&o| usize::try_from(o).ok()).and_then(|o| days.get(o)).and_then(|d| d.place).map(usize::from);
        let hue_at = |i: usize| place_of(i).and_then(|p| scenes::hue(LOOK[p].hue, dark));
        let part_at = |i: usize, depth: f64| if depth < 16.0 { place_of(i).map_or("hira", |p| LOOK[p].pool) } else { "hira" };
        page::range(cv, &world, &self.pools, c, ox, w, cols, &page::Range { base, top: &r.top, cap: Some(&r.cap), tone: 1.0, seed: 11, span: 130.0, part: "hira", ink: None, hue_at: Some(&hue_at), part_at: Some(&part_at) });
        cv.rect(ox, base, w, 2.0, c.ink);
        let near = |x: f64| x > lx0 - 120.0 && x < lx1 + 120.0;
        let gold = page::hue_or("gold", dark, c.ink);
        let last_drawn = self.spans.iter().rposition(Option::is_some);
        let mut j = 0;
        for (i, d) in days.iter().enumerate() {
            if self.spans[i].is_none() {
                continue;
            }
            let (x, y) = r.peaks[j];
            j += 1;
            if !near(x) {
                continue;
            }
            let di = d.day as i32;
            if d.part & 0b1_1000 != 0 {
                // stars over days that ran into the night
                cv.rect(ox + crate::noise::q(x + 4.0, 2.0), crate::noise::q(y - 14.0 - 8.0 * h2(di, 9), 2.0), 2.0, 2.0, gold);
                if d.part & 0b1_0000 != 0 && (month || h2(di, 19) < 0.5) {
                    cv.rect(ox + crate::noise::q(x - 8.0, 2.0), crate::noise::q(y - 24.0, 2.0), 6.0, 2.0, gold);
                    cv.rect(ox + crate::noise::q(x - 6.0, 2.0), crate::noise::q(y - 26.0, 2.0), 2.0, 6.0, gold);
                }
            }
            if let Some(f) = d.fest.and_then(|f| page::FESTIVALS.get(usize::from(f))) {
                // the festival's own thing by the road, and its name written downward beside it
                let u = if month { 3.0 } else { 2.0 };
                let (pw, fh) = (f.rows[0].len() as f64 * u, f.rows.len() as f64 * u);
                let sx = f64::from(round(x - pw / 2.0));
                let sy = f64::from(round(y - fh - if month { 16.0 } else { 10.0 }));
                page::stamp(cv, f.rows, ox + sx, sy, u, Some(c.paper), c, dark, None);
                page::say_down(cv, f.name, ox + sx + pw + 10.0, sy + 6.0, 15.0, Type::ink(t.red).halo(c.paper));
            }
            if month {
                // 爪印本: the day's number, and its seal under it (one paw, or two: who was petted)
                let cx = f64::from(round(x));
                let sy = base + 10.0;
                let s = [22.0, 24.0, 26.0, 28.0, 30.0][usize::from(d.size)];
                let (_, _, dd) = civil(d.day);
                page::say(cv, &dd.to_string(), ox + cx, base + 54.0, Type::ink(c.ink).centre());
                match self.view.skin {
                    Skin::Glyph => {
                        let both = d.who == 3;
                        page::seal(cv, c, ox + cx - s / 2.0, sy, s, if both { None } else { page::pattern("paw") }, false, None);
                        if both {
                            if let Some(p) = page::pattern("paw") {
                                for (dx, dy) in [(-9.0, -6.0), (1.0, 2.0)] {
                                    for (rr, row) in p.iter().enumerate() {
                                        for (kk, b) in row.bytes().enumerate() {
                                            if b != b'.' {
                                                cv.rect(ox + cx + dx + kk as f64, sy + s / 2.0 + dy - 5.0 + rr as f64, 1.0, 1.0, c.paper);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Skin::Paper(tok) => page::paper_seal(cv, ox + cx - s / 2.0, sy, s, d.who == 3, tok.red, if dark { tok.paper } else { 0xFFFF_FFFF }),
                }
                if d.day == self.today {
                    page::say(cv, "今天", ox + cx, base + 74.0, Type::ink(t.red).centre());
                }
            }
            if Some(i) == last_drawn {
                // the two of them on today's mountain: where the road has got to
                let suit = d.place.is_some_and(|p| ALL[usize::from(p)].suit);
                for (cat, dx) in [(CatId::Momo, -44.0), (CatId::Mimi, 4.0)] {
                    let top = f64::from(round(y - cats::tall(cat) as f64 * 2.0));
                    let s = CatSprite { cat, pose: "sit", face: "neutral", x: ox + f64::from(round(x + dx)), y: top, px: 2.0, eyes_only: dark && cat == CatId::Mimi && !suit, suit, alpha: 1.0 };
                    cats::draw(cv, &s, c, dark);
                }
            }
        }
        if let (Some(p), Some(flag)) = (r.peak, page::pattern("flag")) {
            let (x, y) = r.peaks[p];
            if near(x) {
                page::stamp(cv, flag, ox + f64::from(round(x - 1.0)), f64::from(round(y - 18.0)), 2.0, Some(c.paper), c, dark, None);
            }
        }
        let mut prev: Option<(i64, usize)> = None;
        let mut first = true;
        // a month's name is left out where the one before it would be under it (a month of a day or two); the year
        // then goes with the next
        let mut last_label = f64::NEG_INFINITY;
        let mut owed_year = false;
        for (i, d) in days.iter().enumerate() {
            let Some((a, _)) = self.spans[i] else { continue };
            let (yy, m, _) = civil(d.day);
            if prev == Some((yy, m)) {
                continue;
            }
            prev = Some((yy, m));
            let new_year = first || m == 0 || owed_year;
            first = false;
            if month {
                // a band of mounting silk between the months (隔水), the month written down it
                let x = self.seps[i].unwrap_or(a - 6.0) + 4.0;
                if !near(x) {
                    continue;
                }
                cv.rect(ox + x, 0.0, 32.0, ph, t.paper2);
                match self.view.skin {
                    Skin::Glyph => {
                        cv.rect(ox + x, 0.0, 2.0, ph, c.ink);
                        cv.rect(ox + x + 30.0, 0.0, 2.0, ph, c.ink);
                        let dots = page::mix(c.ink, t.paper2, 0.82);
                        let mut y = 0.0;
                        while y < ph {
                            if (y as i64 >> 2) % 2 == 1 {
                                cv.rect(ox + x + 8.0, y, 2.0, 2.0, dots);
                                cv.rect(ox + x + 22.0, y + 2.0, 2.0, 2.0, dots);
                            }
                            y += 4.0;
                        }
                    }
                    Skin::Paper(tok) => {
                        let hair = page::mix(tok.ink, tok.paper2, 0.82);
                        cv.rect(ox + x, 0.0, 1.0, ph, hair);
                        cv.rect(ox + x + 31.0, 0.0, 1.0, ph, hair);
                    }
                }
                let name = month_name(m);
                page::say_down(cv, name, ox + x + 16.0, RULER + 30.0, 30.0, Type::ink(t.ink).halo(t.paper2).big());
                if new_year {
                    page::say_down(cv, &yy.to_string(), ox + x + 16.0, RULER + 30.0 + name.chars().count() as f64 * 30.0 + 14.0, 15.0, Type::ink(t.mute).halo(t.paper2));
                }
            } else {
                let x = f64::from(round(a));
                let text = if new_year { format!("{yy} {}", month_name(m)) } else { month_name(m).to_string() };
                let crowded = x < last_label;
                owed_year = crowded && new_year;
                if !crowded {
                    last_label = x + 6.0 + page::text_width(cv.glyphs(), &text, 1) + 8.0;
                }
                if !near(x) {
                    continue;
                }
                cv.rect(ox + x, base + 2.0, 2.0, 10.0, c.ink);
                if !crowded {
                    page::say(cv, &text, ox + x + 6.0, base + 22.0, Type::ink(c.ink));
                }
            }
        }
        if !month {
            let mut x = (lx0 / 8.0).floor().max(0.0) * 8.0;
            while x < w.min(lx1 + 8.0) {
                if h2(x as i32, 77) > 0.5 {
                    cv.rect(ox + x, base + 34.0 + if h2(x as i32, 78) > 0.5 { 2.0 } else { 0.0 }, 4.0, 1.0, c.ink);
                }
                x += 8.0;
            }
        }
        cv.rect(ox, 0.0, w, RULER, c.paper);
        for (x, text) in self.year_labels(cv.glyphs()) {
            if near(x) {
                page::say(cv, &text, ox + x, 13.0, Type::ink(t.mute));
            }
        }
    }

    /// The years along the ruler at the year and month distances: each at its first day, moved on past the one
    /// before it where that one is still being read (a year of a day or two at the start), so none covers another.
    /// Left edges from the days' left, and the words.
    pub(crate) fn year_labels(&self, glyphs: &crate::glyphs::GlyphTable) -> Vec<(f64, String)> {
        let mut out = Vec::new();
        let mut prev_year = None;
        let mut end = f64::NEG_INFINITY;
        for (i, d) in self.days.iter().enumerate() {
            let Some((a, _)) = self.spans[i] else { continue };
            let (yy, _, _) = civil(d.day);
            if prev_year == Some(yy) {
                continue;
            }
            prev_year = Some(yy);
            let text = format!("{yy} 年");
            let x = (f64::from(round(a)) + 6.0).max(end + 12.0);
            end = x + page::text_width(glyphs, &text, 1) + 2.0;
            out.push((x, text));
        }
        out
    }

    /// 日 for the stretch `tx0..tx1`: the places, the folds, the cloud between places.
    fn draw_road(&mut self, cv: &mut Canvas, tx0: f64, tx1: f64) {
        let c = self.colors();
        let dark = self.view.dark;
        let ox = self.geo.days.0;
        for vi in 0..self.visits.len() {
            let (x0, w) = (self.visits[vi].x0, self.visits[vi].w);
            if ox + x0 >= tx1 || ox + x0 + w <= tx0 {
                continue;
            }
            self.draw_visit(cv, vi, tx0, tx1);
        }
        let t = self.tokens();
        for &(a, b) in &self.folds {
            if ox + a >= tx1 || ox + b <= tx0 {
                continue;
            }
            // a fold: the scroll wound up here, where the place was not known
            cv.rect(ox + a, 0.0, b - a, self.geo.height, c.paper);
            let h = self.geo.height - RULER - 24.0;
            match self.view.skin {
                Skin::Glyph => {
                    page::roller(cv, c, dark, ox + a + 6.0, RULER + 12.0, h, 20.0, Roll { cap: 6.0, light: true, fill: None });
                }
                Skin::Paper(tok) => {
                    page::paper_roller(cv, &tok, ox + a + 6.0, RULER + 12.0, h, 20.0, 6.0);
                }
            }
            let _ = t;
        }
        let ph = self.geo.height;
        for v in &self.visits {
            if !v.mist {
                continue;
            }
            let cx = ox + v.x0 + OVER / 2.0;
            if cx + 500.0 < tx0 || cx - 500.0 > tx1 {
                continue;
            }
            // the cloud lies over the seam in the seam's own grid (a sheet a thousand points wide centred on it)
            let mut off = page::Offset { inner: cv, dx: ox + v.x0 - 500.0, dy: 0.0 };
            page::kasumi(&mut off, c, dark, 500.0 + OVER / 2.0, RULER, ph - RULER, v.seed.wrapping_mul(13).wrapping_add(5), Kasumi::default());
        }
    }

    /// One place on the road: its picture, then what the prototype's `afterVisit` (and for today's place `nowPanel`)
    /// lays on it, laid over the tile.
    fn draw_visit(&mut self, cv: &mut Canvas, vi: usize, tx0: f64, tx1: f64) {
        let v = self.visits[vi].clone();
        let c = self.colors();
        let t = self.tokens();
        let dark = self.view.dark;
        let ox = self.geo.days.0 + v.x0;
        let ph = self.geo.height;
        let key = self.view_key();
        let pos = self.pictures.iter().position(|p| p.0 == vi && p.1 == key);
        let (mut scape, world) = match pos {
            Some(p) => {
                let (_, _, s, w) = self.pictures.remove(p);
                (s, w)
            }
            None => {
                let pos = (i64::from(v.seed) * 977).rem_euclid(6000) as i32;
                let (s, w) = place_picture(theme_of(&self.view), v.scene, v.w, ph, frame_of(ph), pos, v.seed.wrapping_mul(3), true);
                (s, w)
            }
        };
        let w_pts = (tx1 - tx0) as u32;
        let mut pic = Canvas::new(w_pts, ph as u32, cv.k).with_origin(cv.origin.0 - ox as i32, 0);
        scape.window = Some((tx0 - ox, tx1 - ox));
        scape.draw(&world, &self.pools, &mut pic, c);
        scape.window = None;
        clip_to(&mut pic, v.w, ph);
        let ridge = |x: f64| scape.ridge_at(x);
        // the cats went this way: their prints along the line they walk
        let prints = page::mix(c.ink, c.paper, 0.5);
        let mut x = 20.0 + f64::from(v.seed.wrapping_mul(7).rem_euclid(30));
        while x < v.w - 10.0 {
            if x > tx0 - ox - 20.0 && x < tx1 - ox + 20.0 {
                let y = f64::from(round(ridge(x) + 4.0));
                for (dx, dy) in [(0.0, 0.0), (10.0, 3.0)] {
                    pic.rect(x + dx, y + dy, 2.0, 2.0, prints);
                    pic.rect(x + dx + 3.0, y + dy - 1.0, 2.0, 2.0, prints);
                    pic.rect(x + dx + 6.0, y + dy, 2.0, 2.0, prints);
                    pic.rect(x + dx + 2.0, y + dy + 3.0, 4.0, 2.0, prints);
                }
            }
            x += 34.0;
        }
        if let Some(now) = v.now {
            // today's place: the two of them standing in it, and the paper taking the picture back toward the right
            let nx = now - v.x0;
            let nw = v.x1 - now;
            let suit = ALL[v.scene].suit;
            two_cats(&mut pic, c, dark, nx + (nw * 0.44).round(), &|x| ridge(x) + 2.0, "sit", suit);
            let from = nx + nw * 0.6;
            let span = nw * 0.36;
            let mut x = (from / 2.0).floor() * 2.0;
            let x_end = (v.w).min(tx1 - ox + 2.0);
            if x < tx0 - ox - 2.0 {
                x = ((tx0 - ox - 2.0) / 2.0).floor() * 2.0;
            }
            while x < x_end {
                let xs = x - nx;
                let t0 = (x - from) / span;
                let mut y = 0.0;
                while y < ph {
                    let t = t0 + (n1(y * 0.03, 41) - 0.5) * 0.35 + (n1(xs * 0.05 + y * 0.01, 9) - 0.5) * 0.12;
                    if t > bayer((xs as i32) >> 1, (y as i32) >> 1) {
                        pic.rect(x, y, 2.0, 2.0, c.paper);
                    }
                    y += 2.0;
                }
                x += 2.0;
            }
        }
        pic.rect(0.0, 0.0, v.w, RULER, c.paper);
        if v.mist {
            page::edge_mist(&mut pic, v.w, ph, -1, OVER);
        }
        let mut last_label = -1e9;
        for i in v.first..=v.last {
            let d = self.days[i];
            let Some((a, _)) = self.spans[i] else { continue };
            let x = f64::from(round(a - v.x0));
            let today = d.day == self.today && i == v.last;
            let tick = t.red;
            pic.rect(x, RULER - 8.0, 2.0, 8.0, tick);
            if x - last_label > 96.0 || today {
                let (text, ink) = if today { (format!("今天 · {}", date_text(d.day)), t.red) } else { (date_text(d.day), t.mute) };
                page::say(&mut pic, &text, x + 6.0, 12.0, Type::ink(ink));
                last_label = x;
            }
            if let Some(f) = d.fest.and_then(|f| page::FESTIVALS.get(usize::from(f))) {
                let u = 2.0;
                let ry = ridge(x + 12.0);
                let fh = f.rows.len() as f64 * u;
                page::stamp(&mut pic, f.rows, x + 12.0, f64::from(round(ry - fh - 2.0)), u, Some(c.paper), c, dark, None);
                let n = f.name.chars().count() as f64;
                page::say_down(&mut pic, f.name, x + 12.0 + f.rows[0].len() as f64 * u + 10.0, f64::from(round(ry - fh - 2.0 - 15.0 * n + 6.0)), 15.0, Type::ink(t.red).halo(c.paper));
            }
        }
        lay_over(cv, &pic);
        self.pictures.insert(0, (vi, key, scape, world));
        self.pictures.truncate(12);
    }

    fn view_key(&self) -> u64 {
        let v = &self.view;
        (v.width.to_bits() ^ v.height.to_bits().rotate_left(17)) ^ (u64::from(v.dark) | u64::from(v.deep) << 1 | (v.level as u64) << 2)
    }

    // ---- the rollers and 截一段 ------------------------------------------------------------------------------------

    /// The roller at one edge of the window (`rollers`): thicker the more of the scroll is wound on it (`wound`
    /// points of [`Geometry::total`]); `None` when less than six points are. The picture is the roller's own width
    /// (its thickness and six points) by the scroll's height and 36 points, drawn from the top of the 天頭's lower
    /// half: the prototype places it ten points above the scroll's top edge.
    #[must_use]
    pub fn roller(&self, side: Side, wound: f64, k: u32) -> Option<Canvas<'static>> {
        if !(wound.is_finite() && wound >= 6.0) {
            return None;
        }
        let share = (wound / self.geo.total.max(1.0)).min(1.0);
        let t = 10.0 + (16.0 * share.sqrt()).round();
        let hh = self.view.height + 20.0;
        let mut cv = Canvas::new((t + 6.0) as u32, (hh + 16.0) as u32, k);
        let x = if side == Side::Left { 2.0 } else { 4.0 };
        match self.view.skin {
            Skin::Glyph => {
                let tok = Tokens::glyph(self.view.dark);
                let c = Colors { paper: tok.paper2, ink: tok.ink, ..self.colors() };
                page::roller(&mut cv, c, self.view.dark, x, 18.0, hh - 20.0, t, Roll { cap: 16.0, light: true, fill: None });
            }
            Skin::Paper(tok) => {
                page::paper_roller(&mut cv, &tok, x, 18.0, hh - 20.0, t, 16.0);
            }
        }
        Some(cv)
    }

    /// 截一段 (`v=share`): days `from..=to` (indices of [`Scroll::days`]) as one long picture 1400 × 380 points at
    /// `k`: the places they passed through (the last six) side by side, joined by cloud, the two cats in the last;
    /// under the picture the dates and the places' names, and one seal. Nothing typed, no numbers but the dates. Under
    /// 字景 a pixel roller at each end; under a paper skin the picture is a plate on the paper, and the page adds the
    /// clay cats and the brand title where [`Share`] says. A range with no known place is one picture of the sea.
    #[must_use]
    pub fn share(&self, from: usize, to: usize, k: u32) -> Share {
        let (w, h) = (1400.0, 380.0);
        let c = self.colors();
        let t = self.tokens();
        let dark = self.view.dark;
        let n = self.days.len();
        let (a, b) = (from.min(to).min(n.saturating_sub(1)), to.max(from).min(n.saturating_sub(1)));
        let mut runs: Vec<(usize, i32)> = Vec::new();
        for d in self.days.get(a..=b).unwrap_or(&[]) {
            if let Some(p) = d.place {
                if runs.last().map(|r| r.0) != Some(usize::from(p)) {
                    runs.push((usize::from(p), d.day as i32));
                }
            }
        }
        if runs.is_empty() {
            runs.push((scenes::index_of("海").unwrap_or(0), self.days.get(b).map_or(0, |d| d.day as i32)));
        }
        let runs: Vec<(usize, i32)> = runs[runs.len().saturating_sub(6)..].to_vec();
        let mut names: Vec<&str> = Vec::new();
        for &(s, _) in &runs {
            if !names.contains(&ALL[s].name) {
                names.push(ALL[s].name);
            }
        }
        let caption = match (self.days.get(a), self.days.get(b)) {
            (Some(x), Some(y)) => format!("{} — {}　{}", date_long(x.day), date_text(y.day), names.join(" · ")),
            _ => names.join(" · "),
        };
        let k = k.clamp(1, MAX_SIDE / w as u32);
        let mut cv = Canvas::new(w as u32, h as u32, k);
        let theme = theme_of(&self.view);
        match self.view.skin {
            Skin::Glyph => {
                cv.rect(0.0, 0.0, w, h, c.paper);
                let last = stretch(&mut cv, &self.pools, theme, (20.0, 0.0, w - 40.0, h - 40.0), &runs, Poster { ridge: ((h - 40.0) * 0.7).round(), fs: 0.66, disc: 1.1 }, 23);
                if let Some((x, sw, scape)) = last {
                    let feet = |cx: f64| scape.ridge_at(cx - x) + 2.0;
                    two_cats(&mut cv, c, dark, x + (sw * 0.5).round(), &feet, "sit", ALL[runs[runs.len() - 1].0].suit);
                }
                page::roller(&mut cv, c, dark, 0.0, 0.0, h - 40.0, 18.0, Roll { cap: 0.0, light: true, fill: None });
                page::roller(&mut cv, c, dark, w - 20.0, 0.0, h - 40.0, 18.0, Roll { cap: 0.0, light: false, fill: None });
                cv.rect(0.0, h - 40.0, w, 40.0, t.paper2);
                cv.rect(0.0, h - 40.0, w, 2.0, c.ink);
                page::say(&mut cv, &caption, 28.0, h - 20.0, Type::ink(c.ink));
                slip_mark(&mut cv, c, &t, w - 200.0, h - 36.0, 2.0);
                Share { canvas: cv, cats: None, title: None }
            }
            Skin::Paper(tok) => {
                // the cut grows upward to hold the clay cats' heads; everything else keeps its place from the foot
                let h = h + SHARE_LIFT;
                let mut cv = Canvas::new(w as u32, h as u32, k);
                cv.rect(0.0, 0.0, w, h, tok.paper);
                let (px, py, pw, pph, r) = (40.0, 60.0 + SHARE_LIFT, w - 80.0, h - SHARE_LIFT - 120.0, 14.0);
                // a little lifted: the plate's shadow
                let shadow = if dark { 0x8000_0000 } else { 0x294A_2E22 };
                page::shade(&mut cv, (px - 16.0, py - 8.0, px + pw + 16.0, py + pph + 24.0), &|x, y| {
                    let d = round_rect_distance(x, y - 5.0, px, py, pw, pph, r);
                    (d < 14.0).then(|| Colors::with_alpha(shadow, f64::from(shadow >> 24) / 255.0 * (1.0 - (d.max(0.0) / 14.0)).powi(2)))
                });
                let mut plate = Canvas::new(w as u32, h as u32, k);
                plate.rect(px, py, pw, pph, c.paper);
                stretch(&mut plate, &self.pools, theme, (px, py, pw, pph), &runs, Poster { ridge: (pph * 0.7).round(), fs: 0.66, disc: 1.1 }, 23);
                // round the plate's corners: what lies outside them goes
                let kk = f64::from(k);
                for dy in 0..plate.height {
                    for dx in 0..plate.width {
                        let mut hit = 0;
                        for s in 0..16 {
                            let x = (f64::from(dx) + (f64::from(s % 4) + 0.5) / 4.0) / kk;
                            let y = (f64::from(dy) + (f64::from(s / 4) + 0.5) / 4.0) / kk;
                            if page::in_round_rect(x, y, px, py, pw, pph, r) {
                                hit += 1;
                            }
                        }
                        if hit < 16 {
                            let p = &mut plate.pixels[(dy * plate.width + dx) as usize];
                            *p = scale_alpha(*p, f64::from(hit) / 16.0);
                        }
                    }
                }
                lay_over(&mut cv, &plate);
                let hair = page::mix(tok.ink, tok.paper, 0.8);
                page::shade(&mut cv, (px, py, px + pw, py + pph), &|x, y| {
                    (page::in_round_rect(x, y, px, py, pw, pph, r) && !page::in_round_rect(x, y, px + 1.0, py + 1.0, pw - 2.0, pph - 2.0, r - 1.0)).then_some(hair)
                });
                page::say(&mut cv, &caption, 42.0, h - 34.0, Type::ink(tok.mute));
                page::paper_seal(&mut cv, w - 66.0, h - 46.0, 26.0, false, tok.red, if dark { tok.paper } else { 0xFFFF_FFFF });
                Share { canvas: cv, cats: Some((w - 260.0, py + 1.0, 78.0)), title: Some((w - 300.0, h - 22.0)) }
            }
        }
    }
}

/// Keeps only what a picture `w` × `h` points drew inside itself (with depth its planes are laid out past its right edge).
fn clip_to(pic: &mut Canvas, w: f64, h: f64) {
    let far = 4.0 * MAX_EXTENT;
    pic.erase(-far, -far, far, 3.0 * far);
    pic.erase(w, -far, far, 3.0 * far);
    pic.erase(-far, -far, 3.0 * far, far);
    pic.erase(-far, h, 3.0 * far, far);
}

/// How far (`x`, `y`) lies outside a round-cornered rectangle (negative inside).
fn round_rect_distance(x: f64, y: f64, rx: f64, ry: f64, w: f64, h: f64, r: f64) -> f64 {
    let (cx, cy) = (rx + w / 2.0, ry + h / 2.0);
    let qx = (x - cx).abs() - (w / 2.0 - r);
    let qy = (y - cy).abs() - (h / 2.0 - r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

/// A premultiplied pixel `alpha` as opaque.
fn scale_alpha(p: u32, alpha: f64) -> u32 {
    let ch = |s: u32| ((f64::from((p >> s) & 255) * alpha).round() as u32).min(255);
    (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

/// A stretch of the scroll (`stretch`): places side by side across `(x, y, w, h)`, each thinning out over the one
/// before and joined to it by cloud. Returns the last place's left, width and picture (for the cats).
fn stretch(cv: &mut Canvas, pools: &Pools, theme: Theme, (x, y, w, h): (f64, f64, f64, f64), runs: &[(usize, i32)], poster: Poster, seed: i32) -> Option<(f64, f64, Scape)> {
    let c = Colors::of(theme.dark);
    let n = runs.len().max(1);
    let seg = (w / n as f64).round();
    let mut out = Vec::new();
    let mut at = x;
    for (i, &(scene, day)) in runs.iter().enumerate() {
        let last = i == runs.len() - 1;
        let sw = if last { x + w - at } else { seg };
        let ov = if last { 0.0 } else { 56.0 };
        let pos = (i64::from(day) * 977).rem_euclid(6000) as i32;
        let (mut scape, world) = place_picture(theme, scene, sw + ov, h, poster, pos, day, false);
        let mut pic = Canvas::new(cv.width / cv.k, cv.height / cv.k, cv.k).with_origin(cv.origin.0 - at as i32, cv.origin.1 - y as i32);
        scape.draw(&world, pools, &mut pic, c);
        clip_to(&mut pic, sw + ov, h);
        if i > 0 {
            page::edge_mist(&mut pic, sw + ov, h, -1, 56.0);
        }
        lay_over(cv, &pic);
        out.push((at, sw, scape));
        at += sw;
    }
    for (i, (sx, _, _)) in out.iter().enumerate().skip(1) {
        page::kasumi(cv, c, theme.dark, sx + 28.0, y, h, i as i32 * 31 + seed, Kasumi { bands: 2, len: None, from: 0.06, reach: 0.55 });
    }
    out.pop()
}

/// 字景's title slip (`slipMark`, 籤條): the name on a strip of paper, and the seal.
fn slip_mark(cv: &mut Canvas, c: Colors, t: &Tokens, x: f64, y: f64, u: f64) -> f64 {
    let mw = 8.0 * 6.0 * u - u;
    let w = mw + 6.0 * u + 10.0 * u;
    let hh = 15.0 * u;
    cv.rect(x, y, w, hh, t.paper2);
    cv.rect(x, y, w, u, c.ink);
    cv.rect(x, y + hh - u, w, u, c.ink);
    cv.rect(x, y, u, hh, c.ink);
    cv.rect(x + w - u, y, u, hh, c.ink);
    page::wordmark(cv, x + 3.0 * u, y + 3.0 * u, u, c.ink);
    let s = 7.0 * u;
    page::seal(cv, c, x + w - s - 2.0 * u, y + (hh - s) / 2.0, s, page::pattern("paw"), false, None);
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(n: u32, size: u8, place: Option<u8>) -> Day {
        Day { day: n, size, who: 1, part: 2, place, fest: None }
    }

    #[test]
    fn dates_are_civil_dates() {
        assert_eq!(civil(0), (1970, 0, 1));
        assert_eq!(civil(20_415), (2025, 10, 23));
        assert_eq!(date_text(20_780), "十一月 23 日");
        assert_eq!(date_long(20_780), "2026 年 十一月 23 日");
        assert_eq!(civil(11_016), (2000, 1, 29), "a leap day");
    }

    #[test]
    fn the_years_on_the_ruler_never_cover_each_other() {
        // two days at the end of 2025, then 2026, at the narrowest columns
        let days: Vec<Day> = [20_451, 20_452, 20_454, 20_455, 20_460].iter().map(|&n| day(n, 2, Some(1))).collect();
        for lens in [Lens::Year, Lens::Month] {
            let s = Scroll::new(&days, 20_460, View::new(lens, 1280.0, 684.0));
            let t = crate::glyphs::GlyphTable::builtin();
            let labels = s.year_labels(&t);
            assert_eq!(labels.iter().map(|l| l.1.as_str()).collect::<Vec<_>>(), ["2025 年", "2026 年"]);
            let first_end = labels[0].0 + page::text_width(&t, &labels[0].1, 1);
            assert!(labels[1].0 >= first_end + 8.0, "{lens:?}: {labels:?}");
        }
    }

    #[test]
    fn the_clay_cats_of_the_paper_cut_are_inside_it() {
        let days: Vec<Day> = (0..20).map(|i| day(20_700 + i, 2, Some((i % 12) as u8))).collect();
        let mut v = View::new(Lens::Day, 1280.0, 684.0);
        v.skin = Skin::Paper(Tokens::current(false));
        let share = Scroll::new(&days, 20_719, v).share(0, 19, 1);
        let (x, edge, h) = share.cats.expect("paper");
        assert!(edge - 0.84 * h - 4.0 >= 0.0, "the heads (and the prototype's clip, 4 points above) are inside");
        assert!(x + 0.82 * h + h <= 1400.0);
        assert_eq!(share.canvas.height, (380.0 + SHARE_LIFT) as u32);
        let title = share.title.expect("paper");
        assert!(title.1 < f64::from(share.canvas.height));
    }

    #[test]
    fn the_ledger_is_cleaned() {
        let days = [day(5, 9, Some(99)), day(3, 1, Some(1)), day(5, 2, Some(2)), day(0, 1, None)];
        let s = Scroll::new(&days, 5, View::new(Lens::Year, 1280.0, 684.0));
        assert_eq!(s.days().len(), 2);
        assert_eq!(s.days()[1], day(5, 2, Some(2)), "the later copy of a day wins, clamped");
        let many: Vec<Day> = (1..=600).map(|n| day(n, 1, Some(1))).collect();
        let s = Scroll::new(&many, 600, View::new(Lens::Day, 1280.0, 684.0));
        assert_eq!(s.days().len(), MAX_DAYS);
        assert_eq!(s.days()[0].day, 201);
    }
}
