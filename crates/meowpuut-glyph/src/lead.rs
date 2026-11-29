//! 引首: the head of the scroll (FINAL.md §2.2: the phone's 行旅 blocks, c-porch's `?v=journey` moved in): the places
//! met, the parts of the day, how high the days' mountains are, the two cats. The page lays the block out itself (its
//! headings, notes and the count of characters are the page's own type); these are its pictures, each one canvas of
//! its own as in the prototype (`places`, `drawParts`, `drawBands`, `drawCats2`), and the 字景 lead's sheet of seals
//! (`scroll.js` `lead`). They are the same under every skin: 行旅's pictures are always 字景's.

use crate::cats::{self, CatSprite};
use crate::noise::{h2, n1, q, round};
use crate::page::{self, Tokens, Type};
use crate::pools::{PixelHanzi, Pools};
use crate::raster::Canvas;
use crate::scape::{paint_loose_cell, Scape};
use crate::scenes::ALL;
use crate::scroll::{Day, LOOK};
use crate::sink::Sink;
use crate::theme::{Colors, Layout, Theme};
use crate::world::{CatId, World};

/// The parts of the day, early to late.
pub const PARTS: [&str; 5] = ["清晨", "白天", "傍晚", "晚上", "深夜"];
/// The five sizes of a day's mountain, and what each holds.
pub const BANDS: [&str; 5] = ["小丘", "山坡", "山", "高山", "雪峰"];
pub const BAND_NOTES: [&str; 5] = ["百字內", "百字起", "五百起", "千五起", "四千起"];

/// How well a cat knows you: its level (the height of its mountain) and how many times it was petted (the tally).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CatStat {
    pub level: u32,
    pub pets: u64,
}

fn world(dark: bool) -> World {
    let mut w = World::new(Theme::new(dark, 2));
    w.form_fix = Some(1.0);
    w
}

fn canvas(w: u32, h: u32, k: u32, c: Colors) -> Canvas<'static> {
    let mut cv = Canvas::new(w.clamp(1, 4096), h.clamp(1, 4096), k);
    cv.clear(c.paper);
    cv
}

/// A place met (c-porch's 去過的地方, one tile of twelve): the place as a picture of its own, `w` × `h` points, its
/// landmarks small; a place not met yet is under a veil of paper.
#[must_use]
pub fn place(index: usize, seen: bool, w: u32, h: u32, dark: bool, k: u32) -> Canvas<'static> {
    let c = Colors::of(dark);
    let mut cv = canvas(w, h, k, c);
    let world = world(dark);
    let mut layout = Layout::new(f64::from(w.clamp(1, 4096)), f64::from(h.clamp(1, 4096)), &[], 30.0, 0.0, 0.0, 0.0);
    layout.wide = true;
    let mut scape = Scape::new();
    scape.calm = false;
    scape.wear(&world.theme, index.min(ALL.len() - 1), &layout);
    scape.set_landmark_size(1);
    let mut world = world;
    world.gain = scape.walk_gain();
    let pools = Pools::new(PixelHanzi::Removed);
    scape.draw(&world, &pools, &mut cv, c);
    if !seen {
        cv.rect(0.0, 0.0, f64::from(w), f64::from(h), Colors::with_alpha(c.paper, 0.86));
    }
    cv
}

/// 一天裡的時刻 (`drawParts`): for each part of the day, how many days had typing in it, as a patch of sky that fills
/// with it, its sun or moon, and the count; `w` points wide, 118 tall.
#[must_use]
pub fn parts(days: &[Day], w: u32, dark: bool, k: u32) -> Canvas<'static> {
    let counts: Vec<u32> = (0..5).map(|p| days.iter().filter(|d| d.part >> p & 1 == 1).count() as u32).collect();
    parts_of(&counts, w, dark, k)
}

fn parts_of(counts: &[u32], w: u32, dark: bool, k: u32) -> Canvas<'static> {
    let c = Colors::of(dark);
    let t = Tokens::porch(dark);
    let h = 118;
    let mut cv = canvas(w, h, k, c);
    let world = world(dark);
    let pools = Pools::new(PixelHanzi::Removed);
    let wf = f64::from(w.clamp(1, 4096));
    let seg = wf / 5.0;
    let most = f64::from(counts.iter().copied().max().unwrap_or(0).max(1));
    let pool = ["cloud", "dust", "cloud", "star", "star"];
    let sky = 74.0;
    let gold = page::hue_or("gold", dark, c.ink);
    for p in 0..5usize {
        let pi = p as i32;
        let fill = f64::from(counts.get(p).copied().unwrap_or(0)) / most;
        let x0 = f64::from(round(p as f64 * seg));
        let mut r = 0;
        while f64::from(r) < sky / 6.0 {
            let mut cl = 0;
            while f64::from(cl) < seg / 6.0 - 1.0 {
                let tone = if h2(cl + pi * 40, r + 300) < 0.22 + 0.7 * fill { 0.14 + 0.5 * fill * h2(cl, r + pi) } else { 0.0 };
                if tone != 0.0 {
                    paint_loose_cell(&world, &pools, &mut cv, c, (x0 + f64::from(cl) * 6.0, f64::from(r) * 6.0), 6, &[tone; 4], pool[p], (cl + pi * 40, r, 5 + pi), None);
                }
                cl += 1;
            }
            r += 1;
        }
        let rr: f64 = 9.0;
        let cx = x0 + seg / 2.0 + [-14.0, 0.0, 14.0, -6.0, 8.0][p];
        let cy = [58.0, 20.0, 56.0, 24.0, 30.0][p];
        let ink = if p < 3 { c.red } else { gold };
        let mut y = -rr;
        while y < rr {
            let mut x = -rr;
            while x < rr {
                let (dx, dy) = (x + 1.5, y + 1.5);
                if dx * dx + dy * dy <= rr * rr && !(p == 3 && (dx - 4.0).powi(2) + (dy + 1.0).powi(2) < rr * rr * 0.8) {
                    cv.rect(q(cx + x, 3.0), q(cy + y, 3.0), 3.0, 3.0, ink);
                }
                x += 3.0;
            }
            y += 3.0;
        }
        cv.rect(x0, sky, f64::from(round(seg)) - 4.0, 2.0, c.ink);
        page::say(&mut cv, PARTS[p], x0 + (seg - 4.0) / 2.0, sky + 16.0, Type::ink(t.ink).centre());
        page::say(&mut cv, &counts.get(p).copied().unwrap_or(0).to_string(), x0 + (seg - 4.0) / 2.0, sky + 34.0, Type::ink(t.ink).centre());
    }
    cv
}

/// 山有多高 (`drawBands`): the five sizes of a day as five mountains, the highest with snow, how many days of each
/// over it and what each holds under it; `w` points wide, 222 tall.
#[must_use]
pub fn bands(days: &[Day], w: u32, dark: bool, k: u32) -> Canvas<'static> {
    let c = Colors::of(dark);
    let t = Tokens::porch(dark);
    let counts: Vec<usize> = (0..5u8).map(|b| days.iter().filter(|d| d.size.min(4) == b).count()).collect();
    let (h, base) = (222, 176.0);
    let mut cv = canvas(w, h, k, c);
    let world = world(dark);
    let pools = Pools::new(PixelHanzi::Removed);
    let wf = f64::from(w.clamp(1, 4096));
    let seg = wf / 5.0;
    let ht = [18.0, 38.0, 64.0, 96.0, 132.0];
    let n = (wf / 3.0).ceil() as usize + 2;
    let mut top = vec![base as f32; n];
    let mut cap = vec![0.0f32; n];
    for (b, &hb) in ht.iter().enumerate() {
        let cx = seg * (b as f64 + 0.5);
        let half = seg * 0.62;
        for kk in 0..n {
            let y = base - hb * (1.0 - ((kk * 3) as f64 + 1.5 - cx).abs() / half).max(0.0).powf(1.3) - 2.0 * n1(kk as f64 * 0.6, 13);
            if (y as f32) < top[kk] {
                top[kk] = y as f32;
                cap[kk] = if b == 4 { (16.0 * (0.6 + 0.8 * n1(kk as f64 * 0.5, 8))) as f32 } else { 0.0 };
            }
        }
    }
    page::range(&mut cv, &world, &pools, c, 0.0, wf, (0, i32::MAX), &page::Range { base, top: &top, cap: Some(&cap), tone: 0.95, seed: 44, span: 120.0, part: "hira", ink: None, hue_at: None, part_at: None });
    cv.rect(0.0, base, wf, 2.0, c.ink);
    for b in 0..5 {
        let cx = f64::from(round(seg * (b as f64 + 0.5)));
        page::say(&mut cv, BANDS[b], cx, base + 16.0, Type::ink(t.ink).centre());
        page::say(&mut cv, BAND_NOTES[b], cx, base + 32.0, Type::ink(t.ink).centre());
        page::say(&mut cv, &counts[b].to_string(), cx, base - ht[b] - 16.0, Type::ink(t.ink).halo(c.paper).big().centre());
    }
    cv
}

/// 兩隻貓 (`drawCats2`): each cat sitting on a mountain as high as it knows you, its name, and a tally of 正 for every
/// five times it was petted (at most 26 strokes of five); `w` points wide, 200 tall.
#[must_use]
pub fn cats(mimi: CatStat, momo: CatStat, w: u32, dark: bool, k: u32) -> Canvas<'static> {
    let c = Colors::of(dark);
    let t = Tokens::porch(dark);
    let (h, base) = (200, 120.0);
    let mut cv = canvas(w, h, k, c);
    let world = world(dark);
    let pools = Pools::new(PixelHanzi::Removed);
    let half = f64::from(w.clamp(1, 4096)) / 2.0;
    const STROKES: [(f64, f64, f64, f64); 5] = [(0.0, 0.0, 11.0, 2.0), (5.0, 0.0, 2.0, 11.0), (5.0, 5.0, 6.0, 2.0), (1.0, 4.0, 2.0, 7.0), (0.0, 9.0, 11.0, 2.0)];
    for (n, (cat, name, s)) in [(CatId::Mimi, "米米莫", mimi), (CatId::Momo, "莫莫", momo)].into_iter().enumerate() {
        let ox = n as f64 * half;
        let m = (half / 3.0).ceil() as usize + 1;
        let hh = 20.0 + f64::from(s.level.min(1000)) * 0.6;
        let cx = half / 2.0;
        let top: Vec<f32> = (0..m)
            .map(|kk| {
                let x = (kk * 3) as f64 + 1.5;
                (base - hh * (1.0 - ((x - cx).abs() / (half * 0.52)).powf(1.6)).max(0.0) - 3.0 * n1(kk as f64 * 0.4, 5 + n as i32)) as f32
            })
            .collect();
        page::range(&mut cv, &world, &pools, c, ox, half - 6.0, (0, i32::MAX), &page::Range { base, top: &top, cap: None, tone: 0.7, seed: 21 + n as i32, span: 120.0, part: if n == 1 { "bopo" } else { "hira" }, ink: None, hue_at: None, part_at: None });
        let ty = q(f64::from(top[((cx / 3.0).floor() as usize).min(m - 1)]), 2.0);
        let rows = cats::rows(cat, "sit", "neutral");
        let cw = rows.first().map_or(0, Vec::len) as f64;
        let sprite = CatSprite { cat, pose: "sit", face: "neutral", x: ox + f64::from(round(cx - cw * 1.5)), y: f64::from(round(ty - rows.len() as f64 * 3.0)), px: 3.0, eyes_only: false, suit: false, alpha: 1.0 };
        cats::draw(&mut cv, &sprite, c, dark);
        cv.rect(ox, base, half - 6.0, 2.0, c.ink);
        page::say(&mut cv, name, ox + 2.0, base + 18.0, Type::ink(t.ink).big());
        let marks = s.pets / 5;
        let rest = s.pets % 5;
        for i in 0..=marks.min(25) {
            if i == marks && rest == 0 {
                break;
            }
            let st = if i < marks { 5 } else { rest as usize };
            let x = ox + 2.0 + (i % 13) as f64 * 13.0;
            let y = base + 40.0 + (i / 13) as f64 * 15.0;
            for &(a, b, sw, sh) in &STROKES[..st] {
                cv.rect(x + a, y + b, sw, sh, c.ink);
            }
        }
    }
    cv
}

/// The places as a sheet of seals (the 字景 lead of `scroll.js`): four to a row, each place met its seal, its name and
/// how many times; a place not met a dashed square, 「？」 and 「還沒遇見」. `visits` is how many times each place of
/// [`crate::scenes::ALL`] was reached (the journey's `places(...).visits`); `w` points wide.
#[must_use]
pub fn seals(visits: &[u32], w: u32, dark: bool, k: u32) -> Canvas<'static> {
    let c = Colors::of(dark);
    let t = Tokens::glyph(dark);
    let cols = 4.0;
    let cw = (f64::from(w.clamp(4, 4096)) / cols).floor();
    let s = 44.0;
    let mut cv = Canvas::new((cw * cols) as u32, (3.0 * (s + 30.0)) as u32, k);
    cv.clear(t.paper);
    for (i, p) in ALL.iter().enumerate() {
        let x = (i % 4) as f64 * cw + 2.0;
        let y = (i / 4) as f64 * (s + 30.0) + 2.0;
        let n = visits.get(i).copied().unwrap_or(0);
        if n > 0 {
            page::seal(&mut cv, c, x, y, s, page::pattern(LOOK[i].mark), true, None);
            page::say(&mut cv, p.name, x + s + 8.0, y + 12.0, Type::ink(t.ink));
            page::say(&mut cv, &format!("{n} 次"), x + s + 8.0, y + 30.0, Type::ink(t.mute));
        } else {
            page::blank_seal(&mut cv, c, x, y, s);
            page::say(&mut cv, "？", x + s + 8.0, y + 12.0, Type::ink(t.ink));
            page::say(&mut cv, "還沒遇見", x + s + 8.0, y + 30.0, Type::ink(t.mute));
        }
    }
    cv
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lead_pictures_are_their_sizes_and_survive_nothing() {
        assert_eq!((parts(&[], 440, false, 1).width, parts(&[], 440, false, 1).height), (440, 118));
        assert_eq!(bands(&[], 440, true, 2).height, 444);
        let c = cats(CatStat { level: u32::MAX, pets: u64::MAX }, CatStat::default(), 440, false, 1);
        assert_eq!(c.height, 200);
        let p = place(99, false, 150, 94, true, 1);
        assert_eq!(p.width, 150);
        let s = seals(&[1; 3], 472, false, 1);
        assert_eq!(s.width, 472);
    }
}
