//! The first run's pictures, one for each step of the guide (FINAL.md §5; the prototype `design-preview/pc/c-porch`
//! `?v=setup`, `frameScene`, `nar`, `postStack`, `tagBoard`, `grove`): the guide wears 字景 as the phone's does, and
//! every step is a place framed as a still with what that step needs in it. A blank sheet with a red caret and the
//! outline of a key (1); the land under the keys you pressed, before there is any sky (2); before dawn, the signpost
//! through the system's settings (3, Mac) or the one lock Windows asks to open (3, Windows); a line to type on, and in
//! the dark under the trees a pair of eyes (4); the road parting for 注音 or 全鍵拼音 (5); two doors (6: 「門只開一條縫」
//! and Steam 雲端, FINAL.md's change against the prototype, both drawn as plain doors); arrived, the cats sitting in
//! front of the sun (7).
//!
//! The words are drawn too, in the pixel face, from [`Copy`] (the prototype's by default; the companion may give its
//! own, from the characters the crate's table has: [`crate::glyphs::repertoire`]), and the boards that are buttons are
//! returned with where they are ([`Picture::boards`]). Every picture is the prototype's frame, [`WIDTH`] × [`HEIGHT`]
//! points, at a whole `k`.

use crate::cats::{self, CatSprite};
use crate::noise::{h2, round};
use crate::page::{self, Tokens, Type};
use crate::pools::{PixelHanzi, Pools};
use crate::raster::Canvas;
use crate::scape::Scape;
use crate::scenes::ALL;
use crate::sink::Sink;
use crate::theme::{Colors, Layout, Poster, Theme};
use crate::world::{CatId, World};

/// The frame every step is drawn in, in points.
pub const WIDTH: u32 = 572;
pub const HEIGHT: u32 = 300;

/// The steps (FINAL.md §5's seven).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    /// 1 · 這裡還什麼都沒有。 Press any key.
    Blank,
    /// 2 · 字落下來，就有了地。 The keys you pressed are the first land.
    Ground,
    /// 3 · Mac: the way through Settings (when adding it by itself did not work); Windows: the one lock.
    Install,
    /// 4 · 游標交給你。 Switch to 喵撲 and type; a pair of eyes in the dark.
    Switch,
    /// 5 · 路在這裡分成兩條。 注音 or 全鍵拼音.
    Paths,
    /// 6 · Two doors: the door open a crack, and Steam 雲端.
    Doors,
    /// 7 · 到了。
    Arrive,
}

impl Step {
    pub const ALL: [Step; 7] = [Step::Blank, Step::Ground, Step::Install, Step::Switch, Step::Paths, Step::Doors, Step::Arrive];
}

/// Which system the step speaks of (steps 3 and 4 differ).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Os {
    #[default]
    Mac,
    Windows,
}

/// The words of a step: the narration (in 24 px), the boards that are buttons (the first in vermilion when `go`), the
/// signpost's boards (step 3), the quiet notes (in 12 px, muted).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Copy {
    pub lines: Vec<String>,
    pub boards: Vec<(String, bool)>,
    pub posts: Vec<String>,
    pub notes: Vec<String>,
}

impl Copy {
    /// The prototype's words for a step (c-porch `?v=setup`; step 6 with FINAL.md's two doors).
    #[must_use]
    pub fn of(step: Step, os: Os) -> Self {
        let s = |v: &[&str]| v.iter().map(|t| (*t).to_string()).collect::<Vec<_>>();
        let b = |v: &[(&str, bool)]| v.iter().map(|(t, go)| ((*t).to_string(), *go)).collect::<Vec<_>>();
        let mac = os == Os::Mac;
        match step {
            Step::Blank => Self { lines: s(&["這裡還什麼都沒有。"]), notes: s(&["按任何一個鍵"]), ..Self::default() },
            Step::Ground => Self { lines: s(&["字落下來，就有了地。"]), ..Self::default() },
            Step::Install if mac => Self {
                lines: s(&["天還沒亮。", "把喵撲加進輸入方式，太陽就會出來。"]),
                boards: b(&[("帶我去設定", false), ("我加好了", true)]),
                posts: s(&["系統設定", "鍵盤", "輸入方式", "＋", "繁體中文", "喵撲"]),
                notes: s(&["沒看到喵撲？登出再登入一次就會出現。"]),
            },
            Step::Install => Self {
                lines: s(&["門廊要開一次鎖。", "Windows 會問你一次，之後就不問了。"]),
                boards: b(&[("開鎖", true)]),
                posts: s(&["Windows 問一次", "是", "登記喵撲", "加進中文（台灣）"]),
                notes: s(&["只有這一次。更新不會再問。"]),
            },
            Step::Switch => Self {
                lines: s(&["游標交給你。", "在這條線上打幾個字。"]),
                boards: b(&[(if mac { "按 ⌃ 空白鍵" } else { "按 ⊞＋空白鍵" }, false), ("選喵撲", false)]),
                notes: if mac { Vec::new() } else { s(&["已經開著的程式，重開一次才看得到喵撲。"]) },
                ..Self::default()
            },
            Step::Paths => Self { lines: s(&["路在這裡分成兩條。", "你平常怎麼打字，就走哪一條。"]), boards: b(&[("注音（大千）", false), ("全鍵拼音", true)]), ..Self::default() },
            Step::Doors => Self {
                lines: s(&["路邊有兩扇門。", "這扇只開一條縫：只有數字出去。", "那扇是 Steam 雲端，開了數字跟著你。"]),
                boards: b(&[("開 Steam 雲端", false), ("走過去", true)]),
                notes: s(&["門只開一條縫", "Steam 雲端"]),
                ..Self::default()
            },
            Step::Arrive => Self {
                lines: s(&["到了。", "這一片，是你打出來的。"]),
                boards: b(&[("鍵盤就穿字景", true), ("用預設：日常玻璃", false)]),
                notes: s(&["皮膚不選也可以，鍵盤衣櫥隨時能換。"]),
                ..Self::default()
            },
        }
    }
}

/// A step's picture, and where its buttons are (x, y, width, height in points), in the order of [`Copy::boards`]
/// (step 5: the two paths).
#[derive(Clone, Debug)]
pub struct Picture {
    pub canvas: Canvas<'static>,
    pub boards: Vec<(f64, f64, f64, f64)>,
}

/// The step's picture with the prototype's words: [`render_with`] and [`Copy::of`]. The keys pressed in step 2 are
/// the prototype's m, e, o, w; step 5 marks 全鍵拼音 as the way chosen.
#[must_use]
pub fn render(step: Step, os: Os, dark: bool, k: u32) -> Picture {
    render_with(step, os, dark, &Copy::of(step, os), &Options::default(), k)
}

/// What a step shows besides its words: the keys pressed so far (step 2, web key codes) and whether 注音 is the way
/// chosen (step 5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub pressed: Vec<&'static str>,
    pub zhuyin: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { pressed: vec!["KeyM", "KeyE", "KeyO", "KeyW"], zhuyin: false }
    }
}

/// The step's picture with these words and options, [`WIDTH`] × [`HEIGHT`] points at `k`.
#[must_use]
pub fn render_with(step: Step, os: Os, dark: bool, copy: &Copy, o: &Options, k: u32) -> Picture {
    let c = Colors::of(dark);
    let t = Tokens::porch(dark);
    let (w, h) = (f64::from(WIDTH), f64::from(HEIGHT));
    let mut cv = Canvas::new(WIDTH, HEIGHT, k);
    cv.clear(c.paper);
    let mut boards = Vec::new();
    let line = |i: usize| copy.lines.get(i).map_or("", String::as_str);
    let note = |i: usize| copy.notes.get(i).map_or("", String::as_str);
    let board = |i: usize| copy.boards.get(i).map_or(("", false), |(s, g)| (s.as_str(), *g));
    if step == Step::Blank {
        narrate(&mut cv, c, &copy.lines, 28.0, 44.0);
        let tw = page::text_width(cv.glyphs(), line(0), 2);
        cv.rect(28.0 + tw + 4.0, 32.0, 4.0, 24.0, c.red);
        page::say(&mut cv, note(0), w / 2.0, h - 60.0, Type::ink(t.mute).centre());
        page::stepped_ring(&mut cv, w / 2.0 - 22.0, h - 128.0, 44.0, 44.0, 2.0, c.ink);
        return Picture { canvas: cv, boards };
    }
    let (place, ridge, fs, disc, sun): (usize, f64, f64, f64, Option<f64>) = match step {
        Step::Ground => (1, 120.0, 0.5, 1.2, None),
        Step::Install => (1, 236.0, 0.6, 1.2, None),
        Step::Switch => (1, 236.0, 0.62, 1.2, Some(0.62)),
        Step::Paths => (1, 236.0, 0.62, 1.2, Some(0.8)),
        Step::Doors => (1, 236.0, 0.62, 1.2, Some(0.85)),
        _ => (1, 150.0, 0.62, 1.4, Some(0.3)),
    };
    let (scape, world) = frame_scene(&mut cv, c, place, ridge, fs, disc, sun.map(|s| s * w));
    let feet = |x: f64| scape.ridge_at(x + 20.0) + 2.0;
    match step {
        Step::Ground => {
            narrate(&mut cv, c, &copy.lines, 28.0, 44.0);
            // the Mac keyboard 520 points wide (keys of 34, rows of 54 from 79), at 0.62 of its size
            let b = crate::board::Board::new(crate::board::Os::Mac, crate::board::Ime::Pinyin, 34.0);
            let sc = 0.62;
            let (dx, dy) = (40.0, 104.0 - 79.0 * sc);
            let corner = page::mix(c.ink, c.paper, 0.55);
            for kc in b.keys() {
                let (x, y, kw, kh) = (dx + (5.0 + kc.x) * sc, dy + (79.0 + kc.row as f64 * 54.0) * sc, kc.w * sc, 54.0 * sc);
                if o.pressed.contains(&kc.code) {
                    page::stepped(&mut cv, x + 1.0, y + 1.0, kw - 2.0, kh - 2.0, 2.0, c.paper);
                    page::stepped(&mut cv, x + 2.0, y + 2.0, kw - 4.0, kh - 4.0, 2.0, c.ink);
                    if let Some(rows) = kc.code.strip_prefix("Key").and_then(|l| page::f5(&l.to_ascii_lowercase())) {
                        page::bits(&mut cv, rows, x + kw / 2.0, y + kh / 2.0, 2.0, c.paper, None);
                    }
                } else {
                    cv.rect(x + 2.0, y + 2.0, 4.0, 2.0, corner);
                    cv.rect(x + 2.0, y + 2.0, 2.0, 4.0, corner);
                    cv.rect(x + kw - 6.0, y + kh - 4.0, 4.0, 2.0, corner);
                    cv.rect(x + kw - 4.0, y + kh - 6.0, 2.0, 4.0, corner);
                }
            }
        }
        Step::Install => {
            narrate(&mut cv, c, &copy.lines, 28.0, 40.0);
            if os == Os::Mac {
                post_stack(&mut cv, c, 46.0, 104.0, &copy.posts, true);
                let (a, go) = board(0);
                let bw = tag(&mut cv, c, 250.0, 256.0, a, go, &mut boards);
                let (b2, go2) = board(1);
                tag(&mut cv, c, 260.0 + bw, 256.0, b2, go2, &mut boards);
                page::say(&mut cv, note(0), 250.0, 214.0, Type::ink(t.mute).halo(c.paper));
            } else {
                post_stack(&mut cv, c, 46.0, 110.0, &copy.posts, true);
                if let Some(key) = page::pattern("key") {
                    page::stamp(&mut cv, key, 236.0, 128.0, 3.0, Some(c.paper), c, dark, None);
                }
                page::say(&mut cv, note(0), 270.0, 150.0, Type::ink(t.mute).halo(c.paper));
                let (a, go) = board(0);
                tag(&mut cv, c, 250.0, 256.0, a, go, &mut boards);
            }
        }
        Step::Switch => {
            narrate(&mut cv, c, &copy.lines, 28.0, 40.0);
            cv.rect(28.0, 132.0, 360.0, 2.0, c.ink);
            page::say(&mut cv, "n", 30.0, 116.0, Type::ink(c.ink).big());
            cv.rect(48.0, 104.0, 4.0, 24.0, c.red);
            let (a, go) = board(0);
            tag(&mut cv, c, 400.0, 120.0, a, go, &mut boards);
            let (b2, go2) = board(1);
            tag(&mut cv, c, 400.0, 148.0, b2, go2, &mut boards);
            if os == Os::Windows {
                page::say(&mut cv, note(0), 240.0, 200.0, Type::ink(t.mute).halo(c.paper));
            }
            grove(&mut cv, c, dark, 40.0, 236.0);
        }
        Step::Paths => {
            narrate(&mut cv, c, &copy.lines, 28.0, 40.0);
            for (i, (icon, cx)) in [("ㄅㄆㄇ", 150.0), ("abc", 380.0)].into_iter().enumerate() {
                let mine = (i == 0) == o.zhuyin;
                let (bw, bh, top) = (130.0, 60.0, 122.0);
                cv.rect(cx - 2.0, top + bh, 4.0, ridge - top - bh, c.ink);
                page::stepped(&mut cv, cx - bw / 2.0 - 2.0, top - 2.0, bw + 4.0, bh + 4.0, 2.0, c.ink);
                page::stepped(&mut cv, cx - bw / 2.0, top, bw, bh, 2.0, if mine { c.red } else { c.paper });
                let ink = if mine { c.paper } else { c.ink };
                page::say(&mut cv, icon, cx, top + 18.0, Type::ink(ink).big().centre());
                page::say(&mut cv, board(i).0, cx, top + 44.0, Type::ink(ink).centre());
                boards.push((cx - bw / 2.0, top, bw, bh));
            }
            cat_at(&mut cv, c, &world, CatId::Momo, 236.0, feet(236.0), ALL[place].suit);
            cat_at(&mut cv, c, &world, CatId::Mimi, 282.0, feet(282.0), ALL[place].suit);
        }
        Step::Doors => {
            narrate(&mut cv, c, &copy.lines, 28.0, 40.0);
            // two plain doors by the road: the first open a crack (only numbers go out), the second Steam's, shut
            if let Some(door) = page::pattern("door") {
                let u = 6.0;
                let (dw, dh) = (door[0].len() as f64 * u, door.len() as f64 * u);
                for (i, x) in [330.0, 450.0].into_iter().enumerate() {
                    let y = f64::from(round(ridge - dh));
                    page::stamp(&mut cv, door, x, y, u, Some(c.paper), c, dark, None);
                    if i == 0 {
                        // ajar: a line of light down the middle, wider at the foot
                        cv.rect(x + 4.0 * u, y + u, u, dh - 2.0 * u, if dark { page::hue_or("gold", true, c.ink) } else { c.paper });
                        cv.rect(x + 4.0 * u - 2.0, y + dh - 2.0 * u, u + 4.0, u, if dark { page::hue_or("gold", true, c.ink) } else { c.paper });
                    }
                    page::say(&mut cv, note(i), x + dw / 2.0, y - 14.0, Type::ink(t.mute).halo(c.paper).centre());
                }
            }
            let (a, go) = board(0);
            let bw = tag(&mut cv, c, 40.0, 200.0, a, go, &mut boards);
            let (b2, go2) = board(1);
            tag(&mut cv, c, 50.0 + bw, 200.0, b2, go2, &mut boards);
            cat_at(&mut cv, c, &world, CatId::Momo, 200.0, feet(200.0), ALL[place].suit);
        }
        _ => {
            narrate(&mut cv, c, &copy.lines, 28.0, 36.0);
            let x = w * 0.3;
            cat_at(&mut cv, c, &world, CatId::Momo, x - 46.0, feet(x - 46.0), ALL[place].suit);
            cat_at(&mut cv, c, &world, CatId::Mimi, x + 4.0, feet(x + 4.0), ALL[place].suit);
            let (a, go) = board(0);
            let bw = tag(&mut cv, c, 40.0, 236.0, a, go, &mut boards);
            let (b2, go2) = board(1);
            tag(&mut cv, c, 50.0 + bw, 236.0, b2, go2, &mut boards);
            page::say(&mut cv, note(0), 40.0, 276.0, Type::ink(t.mute).halo(c.paper));
        }
    }
    Picture { canvas: cv, boards }
}

/// The place, framed as a still for the step (`frameScene`): the ridge at `ridge`, the sun at `sun` (`None`: before
/// dawn, no sun), not faded at the foot.
fn frame_scene(cv: &mut Canvas, c: Colors, place: usize, ridge: f64, fs: f64, disc: f64, sun: Option<f64>) -> (Scape, World) {
    let mut world = World::new(Theme::new(c == Colors::DARK, 2));
    world.form_fix = Some(1.0);
    world.scene = place;
    let mut layout = Layout::new(f64::from(WIDTH), f64::from(HEIGHT), &[], 30.0, 0.0, 0.0, 0.0);
    layout.poster = Some(Poster { ridge, fs, disc });
    let mut scape = Scape::new();
    scape.calm = false;
    scape.wear(&world.theme, place, &layout);
    scape.set_disc_x(sun);
    world.gain = scape.walk_gain();
    scape.draw(&world, &Pools::new(PixelHanzi::Removed), cv, c);
    (scape, world)
}

/// The narration: 24 px type with a halo of paper, a line every 30 points (`nar`).
fn narrate(cv: &mut Canvas, c: Colors, lines: &[String], x: f64, y: f64) {
    for (i, l) in lines.iter().enumerate() {
        say_marked(cv, l, x, y + i as f64 * 30.0, Type::ink(c.ink).halo(c.paper).big());
    }
}

/// [`page::say`], where ⌃ and ⊞ (which neither pixel face has) are the keyboard's hand-cut marks.
fn say_marked(cv: &mut Canvas, text: &str, x: f64, mid: f64, t: Type) -> f64 {
    if !text.contains(['⌃', '⊞']) {
        return page::say(cv, text, x, mid, t);
    }
    let s = f64::from(t.scale.max(1));
    let mut pen = x;
    for (i, part) in text.split(['⌃', '⊞']).enumerate() {
        if i > 0 {
            let mark = text.char_indices().filter(|(_, ch)| matches!(ch, '⌃' | '⊞')).nth(i - 1).map(|(_, ch)| ch);
            let rows: &[&str] = if mark == Some('⌃') { &["..X..", ".X.X.", "X...X"] } else { &["XXX.XXX", "XXX.XXX", "XXX.XXX", ".......", "XXX.XXX", "XXX.XXX", "XXX.XXX"] };
            page::bits(cv, rows, pen + 6.0 * s, mid, s, t.ink, t.halo);
            pen += 12.0 * s;
        }
        if !part.is_empty() {
            pen += page::say(cv, part, pen - s, mid, t) - 2.0 * s;
        }
    }
    pen - x
}

/// The width a board's words take ([`say_marked`]).
fn marked_width(cv: &Canvas, text: &str) -> f64 {
    text.chars().map(|ch| if matches!(ch, '⌃' | '⊞') { 12.0 } else { page::advance(cv.glyphs(), ch) }).sum()
}

/// A board that is a button (`tagBoard`): vermilion when it goes on. Returns its width.
fn tag(cv: &mut Canvas, c: Colors, x: f64, y: f64, text: &str, go: bool, out: &mut Vec<(f64, f64, f64, f64)>) -> f64 {
    if text.is_empty() {
        return 0.0;
    }
    let w = marked_width(cv, text) + 30.0;
    page::plank(cv, x, y, w, 24.0, if go { c.red } else { c.paper }, if go { c.red } else { c.ink });
    say_marked(cv, text, x + 10.0, y + 12.0, Type::ink(if go { c.paper } else { c.ink }));
    out.push((x, y, w, 24.0));
    w
}

/// The signpost: one board for each step of the way (`postStack`), the last one in vermilion when `last`.
fn post_stack(cv: &mut Canvas, c: Colors, x: f64, y: f64, steps: &[String], last: bool) {
    let n = steps.len() as f64;
    cv.rect(x - 4.0, y - 12.0, 10.0, n * 30.0 + 20.0, c.paper);
    cv.rect(x - 2.0, y - 10.0, 6.0, n * 30.0 + 16.0, c.ink);
    cv.rect(x - 6.0, y - 12.0, 14.0, 2.0, c.ink);
    for (i, s) in steps.iter().enumerate() {
        let w = page::text_width(cv.glyphs(), s, 1) + 28.0;
        let bx = x - 10.0 + (i % 2) as f64 * 6.0;
        let by = y + i as f64 * 30.0;
        let red = i + 1 == steps.len() && last;
        page::plank(cv, bx, by, w, 24.0, if red { c.red } else { c.paper }, c.ink);
        page::say(cv, s, bx + 9.0, by + 12.0, Type::ink(if red { c.paper } else { c.ink }));
    }
}

/// The dark place the eyes are first seen in (`grove`): round crowns of six-point blocks, ragged at their rim.
fn grove(sink: &mut dyn Sink, c: Colors, dark: bool, x0: f64, base: f64) {
    const BL: [(f64, f64, f64); 7] = [(14.0, 22.0, 26.0), (44.0, 40.0, 36.0), (80.0, 34.0, 34.0), (104.0, 18.0, 22.0), (30.0, 66.0, 22.0), (58.0, 80.0, 20.0), (82.0, 64.0, 20.0)];
    let u = 6.0;
    let inside = |ix: i32, iy: i32| {
        if iy < 0 {
            return false;
        }
        let (px, py) = (f64::from(ix) * u + 3.0, f64::from(iy) * u + 3.0);
        BL.iter().any(|&(bx, by, r)| (px - bx).powi(2) + (py - by).powi(2) <= r * r)
    };
    for iy in 0..18 {
        for ix in -2..23 {
            if !inside(ix, iy) {
                continue;
            }
            let rim = !(inside(ix - 1, iy) && inside(ix + 1, iy) && inside(ix, iy + 1) && (iy == 0 || inside(ix, iy - 1)));
            if rim && h2(ix, iy + 70) > 0.74 {
                continue;
            }
            let (x, y) = (x0 + f64::from(ix) * u, base - f64::from(iy + 1) * u);
            sink.rect(x, y, u, u, if dark { c.paper } else { c.ink });
            if dark && !inside(ix, iy + 1) {
                sink.rect(x, y, u, 2.0, c.ink);
            }
        }
    }
    sink.rect(x0 + 50.0, base - 34.0, 4.0, 4.0, 0xFFF3_CF4B);
    sink.rect(x0 + 62.0, base - 34.0, 4.0, 4.0, 0xFFF3_CF4B);
}

/// A cat standing at `x` with its feet at `feet`, as the world has it now.
fn cat_at(sink: &mut dyn Sink, c: Colors, world: &World, cat: CatId, x: f64, feet: f64, suit: bool) {
    let st = world.cat_state(cat);
    let dark = world.theme.dark;
    let s = CatSprite { cat, pose: st.pose, face: st.face, x: f64::from(round(x)), y: f64::from(round(feet - cats::tall(cat) as f64 * 2.0)), px: 2.0, eyes_only: dark && cat == CatId::Mimi && !suit, suit, alpha: 1.0 };
    cats::draw(sink, &s, c, dark);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_draws_and_its_buttons_are_inside() {
        for step in Step::ALL {
            for os in [Os::Mac, Os::Windows] {
                for dark in [false, true] {
                    let p = render(step, os, dark, 1);
                    assert_eq!((p.canvas.width, p.canvas.height), (WIDTH, HEIGHT));
                    assert_eq!(p.canvas.stats.missing_glyphs, 0, "{step:?} {os:?}: every word is in the table");
                    for b in &p.boards {
                        assert!(b.0 >= 0.0 && b.0 + b.2 <= f64::from(WIDTH) && b.1 + b.3 <= f64::from(HEIGHT), "{step:?} {b:?}");
                    }
                }
            }
        }
        let empty = render_with(Step::Arrive, Os::Mac, false, &Copy::default(), &Options { pressed: Vec::new(), zhuyin: true }, 2);
        assert!(empty.boards.is_empty());
    }
}
