//! The companion's pages ([`meowpuut_glyph::scroll`], [`meowpuut_glyph::board`], [`meowpuut_glyph::guide`],
//! [`meowpuut_glyph::lead`]): the scroll's layout at each distance, tiles that meet pixel for pixel, the days whose
//! place is not known, and inputs that are empty, too many, not numbers or far too large.

use meowpuut_glyph::board::{Board, Ime, Os};
use meowpuut_glyph::guide::{self, Step};
use meowpuut_glyph::lead;
use meowpuut_glyph::noise::h2;
use meowpuut_glyph::page::Tokens;
use meowpuut_glyph::raster::Canvas;
use meowpuut_glyph::scroll::{Day, Lens, Scroll, Side, Skin, View, DAY_LEN, FOLD_W, MAX_DAYS, PLATE_INSET, ROLL_W};

const TODAY: u32 = 20_780;

/// `n` days ending today, a day or a few apart, sizes, parts and places spread as a ledger's are.
fn ledger(n: usize) -> Vec<Day> {
    let mut day = TODAY;
    let mut out: Vec<Day> = (0..n as i32)
        .map(|i| {
            let d = Day { day, size: (h2(i, 3) * 5.0) as u8, who: 1 + (h2(i, 4) * 3.0) as u8, part: 1 << (h2(i, 5) * 5.0) as u8, place: Some((i / 9 % 12) as u8), fest: (i % 37 == 5).then_some((i % 12) as u8) };
            day -= 1 + (h2(i, 1) * 3.0) as u32;
            d
        })
        .collect();
    out.reverse();
    out
}

fn view(lens: Lens, w: f64) -> View {
    View::new(lens, w, 684.0)
}

/// The same stretch drawn as one tile and as tiles of `parts` widths side by side.
fn assert_tiles_meet(s: &mut Scroll, x: i32, parts: &[u32], k: u32) {
    let w: u32 = parts.iter().sum();
    let whole = s.tile(x, w, k);
    let mut at = 0;
    for &p in parts {
        let t = s.tile(x + at as i32, p, k);
        for y in 0..t.height {
            let row = &t.pixels[(y * t.width) as usize..((y + 1) * t.width) as usize];
            let start = (y * whole.width + at * k) as usize;
            let want = &whole.pixels[start..start + row.len()];
            if row != want {
                let col = row.iter().zip(want).position(|(a, b)| a != b).unwrap_or(0);
                panic!("{:?} k={k}: tile at {} differs from the whole at device ({}, {y})", s.view().lens, x + at as i32, at * k + col as u32);
            }
        }
        at += p;
    }
}

#[test]
fn the_year_puts_a_day_a_column_and_a_year_fits_an_ultrawide_screen() {
    let days = ledger(214);
    let s = Scroll::new(&days, TODAY, view(Lens::Year, 1280.0));
    let g = s.geometry();
    assert!((4.0..=12.0).contains(&g.col));
    assert_eq!(g.days.1, 214.0 * g.col + 72.0);
    for i in 1..days.len() {
        let (a, b) = (s.day_span(i - 1).expect("drawn"), s.day_span(i).expect("drawn"));
        assert_eq!(b.0, a.1, "one day after the other, a column each");
    }
    assert_eq!(s.day_at(s.day_span(100).map_or(0.0, |d| d.0 + 1.0)), Some(100));
    assert_eq!(g.lead, (0.0, 560.0));
    assert_eq!(g.total, g.tail.0 + g.tail.1);
    // a whole year at 3440 points: the head block, every day and the blank paper in one window
    let year = ledger(365);
    let wide = Scroll::new(&year, TODAY, view(Lens::Year, 3440.0));
    assert!(wide.geometry().total <= 3440.0, "{:?}", wide.geometry());
    assert_eq!(wide.geometry().lead.1, 640.0);
}

#[test]
fn the_months_are_parted_and_the_road_is_as_long_as_its_days() {
    let days = ledger(120);
    let m = Scroll::new(&days, TODAY, view(Lens::Month, 1280.0));
    let mut prev_end: Option<f64> = None;
    let mut parted = 0;
    for i in 0..days.len() {
        let (a, b) = m.day_span(i).expect("drawn");
        assert_eq!(b - a, 44.0);
        if let Some(p) = prev_end.filter(|&p| a > p) {
            assert_eq!(a - p, 40.0, "the silk between months");
            parted += 1;
        }
        prev_end = Some(b);
    }
    assert!(parted >= 3, "four months of days, parted {parted} times");

    let d = Scroll::new(&days, TODAY, view(Lens::Day, 1280.0));
    let g = d.geometry();
    let mut x = g.days.0;
    for (i, day) in days.iter().enumerate() {
        let (a, b) = d.day_span(i).expect("drawn");
        assert_eq!(a, x);
        assert_eq!(b - a, DAY_LEN[usize::from(day.size)]);
        x = b;
    }
    assert!(g.days.0 + g.days.1 > x + 400.0, "today's place goes on, with the cats in it, before the blank paper");
    assert_eq!(g.col, 0.0);
}

#[test]
fn paper_skins_inset_the_plate_and_leave_the_paper_round_it() {
    let days = ledger(30);
    let mut v = view(Lens::Year, 1280.0);
    v.skin = Skin::Paper(Tokens::current(false));
    let mut s = Scroll::new(&days, TODAY, v);
    let g = s.geometry();
    assert_eq!((g.top, g.height), (PLATE_INSET, 684.0 - 2.0 * PLATE_INSET));
    assert!(g.tail.0 > g.painting.0 + g.painting.1, "the blank paper is outside the plate");
    let t = s.tile(g.tail.0 as i32, 64, 1);
    assert!(t.pixels.iter().all(|&p| p == 0), "round the plate the page shows through");
    let lead = s.tile(0, 64, 1);
    assert!(lead.pixels.iter().all(|&p| p == 0), "the head block is the page's own");
    let plate = s.tile(g.days.0 as i32, 64, 1);
    assert!(plate.pixels.iter().all(|&p| p >> 24 == 255), "the plate is opaque");
}

#[test]
fn tiles_meet_pixel_for_pixel() {
    let mut days = ledger(60);
    days[20].place = None; // a fold on the road
    for (lens, skin) in [(Lens::Year, Skin::Glyph), (Lens::Month, Skin::Paper(Tokens::current(true))), (Lens::Day, Skin::Glyph), (Lens::Day, Skin::Paper(Tokens::current(true)))] {
        let mut v = view(lens, 1280.0);
        v.skin = skin;
        v.dark = matches!(skin, Skin::Paper(_));
        let mut s = Scroll::new(&days, TODAY, v);
        let g = s.geometry();
        for k in [1, 2] {
            // across the days, across a seam between places, and over the end
            assert_tiles_meet(&mut s, (g.days.0 + 37.0) as i32, &[101, 256, 3], k);
            if let Some((a, _)) = s.day_span(25) {
                assert_tiles_meet(&mut s, a as i32 - 300, &[311, 289], k);
            }
            // where one place gives way to the next under the cloud (day 27 begins a new place)
            if let Some((a, _)) = s.day_span(27) {
                assert_tiles_meet(&mut s, a as i32 - 250, &[123, 377], k);
            }
            assert_tiles_meet(&mut s, (g.total - 500.0) as i32, &[250, 250], k);
        }
    }
}

#[test]
fn days_whose_place_is_not_known_are_rolled_up() {
    let mut days = ledger(50);
    for d in &mut days[..12] {
        d.place = None;
    }
    days[30].place = None;
    days[31].place = None;
    for lens in [Lens::Year, Lens::Month, Lens::Day] {
        let mut s = Scroll::new(&days, TODAY, view(lens, 1280.0));
        let g = s.geometry();
        assert_eq!(s.rolled_days(), 12);
        assert_eq!(g.rolled, Some((g.painting.0, ROLL_W)));
        assert!((0..12).all(|i| s.day_span(i).is_none()), "the earlier road is rolled up, not drawn");
        assert!(s.day_span(30).is_some(), "a later day without a place keeps its date");
        let t = s.tile(g.painting.0 as i32, ROLL_W as u32, 1);
        assert!(t.pixels.iter().any(|&p| p >> 24 == 255));
        if lens == Lens::Day {
            let (a, b) = (s.day_span(30).expect("folded"), s.day_span(31).expect("folded"));
            assert_eq!(b.1 - a.0, FOLD_W, "two days in one fold");
        }
    }
    // nothing known at all: only the rolled axis and the blank paper
    let unknown: Vec<Day> = ledger(10).into_iter().map(|d| Day { place: None, ..d }).collect();
    let mut s = Scroll::new(&unknown, TODAY, view(Lens::Day, 1280.0));
    assert_eq!(s.rolled_days(), 10);
    assert_eq!(s.geometry().days.1, 0.0);
    assert!(s.day_at(1e6).is_none());
    let _ = s.tile(0, 2000, 1);
}

#[test]
fn nothing_given_and_everything_wrong_draws_and_does_not_panic() {
    // an empty ledger
    for lens in [Lens::Year, Lens::Month, Lens::Day] {
        let mut s = Scroll::new(&[], TODAY, view(lens, 1280.0));
        let g = s.geometry();
        assert!(g.total > 0.0 && g.days.1 >= 0.0);
        let _ = s.tile(0, 1280, 2);
        let share = s.share(0, 0, 1);
        assert_eq!(share.canvas.width, 1400);
        assert!(s.roller(Side::Left, 100.0, 1).is_some());
    }
    // more than the ledger keeps, and days in any order, some twice
    let mut many = ledger(900);
    many.reverse();
    many.extend(ledger(50));
    let mut s = Scroll::new(&many, TODAY, view(Lens::Day, 1280.0));
    assert_eq!(s.days().len(), MAX_DAYS);
    assert!(s.days().windows(2).all(|w| w[0].day < w[1].day));
    // sizes that are not numbers or far too large, tiles anywhere
    for (w, h) in [(f64::NAN, f64::NAN), (f64::INFINITY, -1.0), (1e12, 1e12), (0.0, 0.0)] {
        let mut v = view(Lens::Year, w);
        v.height = h;
        v.level = i32::MAX;
        s.set_view(v);
        let g = s.geometry();
        assert!(g.total.is_finite() && g.height.is_finite() && g.height > 0.0, "{w} {h}: {g:?}");
        for (x, tw, k) in [(i32::MIN, 64, 1), (i32::MAX, 64, 1), (0, 0, 0), (100, u32::MAX, 16)] {
            let t = s.tile(x, tw, k);
            assert!(t.width > 0 && t.width <= 16_384);
        }
    }
    s.set_view(view(Lens::Day, 1280.0));
    let n = s.days().len();
    let share = s.share(n + 10, 3, 2);
    assert_eq!((share.canvas.width, share.canvas.height), (2800, 760));
    assert!(s.roller(Side::Right, f64::NAN, 1).is_none());
    assert!(s.roller(Side::Right, 2.0, 1).is_none(), "nothing wound yet");
    // the board and the guide with nonsense
    let mut b = Board::new(Os::Windows, Ime::Zhuyin, f64::NAN);
    assert!(!b.key_down("\u{0}"));
    b.set_pitch(1e9);
    b.set_place(usize::MAX);
    b.set_theme(true, i32::MIN, true, false);
    b.key_down("Space");
    b.step();
    let mut cv = b.canvas(3);
    b.draw(&mut cv);
    let c = lead::cats(lead::CatStat { level: 0, pets: 0 }, lead::CatStat { level: 7, pets: 129 }, 0, true, 1);
    assert!(c.width >= 1);
    let p = guide::render_with(Step::Paths, guide::Os::Windows, true, &guide::Copy::default(), &guide::Options { pressed: vec!["Bogus"], zhuyin: true }, 1);
    assert_eq!(p.boards.len(), 2, "the two paths are buttons even without words");
}

#[test]
fn the_words_on_every_page_are_in_the_table_and_on_whole_pixels() {
    let days = ledger(80);
    let mut checked = 0;
    for lens in [Lens::Year, Lens::Month, Lens::Day] {
        for k in [1, 2] {
            let mut s = Scroll::new(&days, TODAY, view(lens, 1280.0));
            let g = s.geometry();
            let t: Canvas = s.tile(g.days.0 as i32, 1280, k);
            assert_eq!(t.stats.missing_glyphs, 0, "{lens:?} at k={k}");
            assert_eq!(t.stats.not_numbers, 0, "{lens:?} at k={k}");
            checked += t.stats.texts;
        }
    }
    let n = days.len();
    let share = Scroll::new(&days, TODAY, view(Lens::Day, 1280.0)).share(n - 30, n - 1, 1);
    assert_eq!(share.canvas.stats.missing_glyphs, 0);
    // the words a page sets are whole multiples of the font's 12 pixels at every k (the land's own small type is drawn
    // at the largest multiple that fits its cell, or as its tone, the raster's rule)
    for k in 1..=3 {
        let mut cv = Canvas::new(400, 40, k);
        meowpuut_glyph::page::say(&mut cv, "今天 · 十一月 23 日 更早的路已經捲起來了", 2.0, 20.0, meowpuut_glyph::page::Type::ink(0xFF00_0000).halo(0xFFFF_FFFF));
        assert_eq!((cv.stats.size_violations, cv.stats.missing_glyphs), (0, 0));
    }
    for step in Step::ALL {
        assert_eq!(guide::render(step, guide::Os::Windows, false, 2).canvas.stats.missing_glyphs, 0);
    }
    assert!(checked > 1000);
}

#[test]
fn every_kind_of_key_reaches_the_board_and_every_view_of_it_draws() {
    for (os, ime) in [(Os::Mac, Ime::Pinyin), (Os::Windows, Ime::Zhuyin)] {
        let mut b = Board::new(os, ime, 44.0);
        let mut cv = b.canvas(2);
        for code in ["KeyA", "Digit3", "Comma", "Backspace", "Tab", "Space", "Enter", "ArrowUp", "ShiftLeft", "MetaLeft", "Fn", "Equal"] {
            assert!(b.key_down(code), "{code}");
            b.draw(&mut cv);
            b.key_up(code);
            b.step();
        }
        b.set_composing(true);
        let before = b.world().target;
        b.key_down("Space");
        b.key_down("Enter");
        b.step();
        assert!(b.world().target > before, "choosing a word is a step too");
        b.set_composing(false);
        b.set_out(true);
        b.draw(&mut cv);
        b.set_out(false);
        b.set_hold(true);
        b.key_down("Digit4");
        b.draw(&mut cv);
        b.set_hold(false);
        b.release_all();
        // still, or without depth: no ring, and the picture still draws
        b.set_theme(true, 1, true, false);
        b.key_down("KeyJ");
        assert!(!b.ring_on(), "reduced motion sends no ring");
        b.draw(&mut cv);
        b.set_layout(if os == Os::Mac { Os::Windows } else { Os::Mac }, Ime::Zhuyin);
        b.set_layout(if os == Os::Mac { Os::Windows } else { Os::Mac }, Ime::Zhuyin);
        b.set_place(11);
        b.draw(&mut cv);
        assert!(cv.pixels.iter().all(|&p| p >> 24 == 255));
    }
}

#[test]
fn the_first_version_picture_and_the_paper_cut_draw_too() {
    let days = ledger(40);
    let mut v = view(Lens::Day, 1280.0);
    v.deep = false;
    v.dark = true;
    let mut s = Scroll::new(&days, TODAY, v);
    let g = s.geometry();
    assert_tiles_meet(&mut s, (g.days.0 + 200.0) as i32, &[300, 300], 1);
    let mut p = view(Lens::Day, 1280.0);
    p.skin = Skin::Paper(Tokens::current(false));
    let s = Scroll::new(&days, TODAY, p);
    let share = s.share(10, 39, 1);
    let (cats, title) = (share.cats.expect("the clay cats' place"), share.title.expect("the title's place"));
    assert!(cats.0 > 1000.0 && title.0 > 1000.0);
    let c = &share.canvas;
    assert_eq!(c.pixel(40, 60) >> 24, 255);
    assert_ne!(c.pixel(40, 60), c.pixel(200, 200), "the plate's corner is rounded off onto the page's paper");
    let glyph = Scroll::new(&days, TODAY, view(Lens::Day, 1280.0)).share(0, 39, 1);
    assert!(glyph.cats.is_none() && glyph.title.is_none(), "under 字景 the cats are in the picture");
}
