//! The candidate strip (`meowpuut_glyph::strip`): its layout and selection, the `k` rule, which layer a moment
//! changes, the bird, and that no input makes it panic.

use meowpuut_glyph::raster::{premultiply, Canvas, MAX_K};
use meowpuut_glyph::strip::{self, k_for, CellIn, Strip, ALL_LAYERS, CATS, HEIGHT, LAND, MIN_WIDTH, OVER, ROW};
use meowpuut_glyph::{Colors, Key, Pools};

const WORD: CellIn = CellIn { number: 6.0, text: 26.0, paw: 0.0 };

fn strip(n: usize) -> Strip {
    let mut s = Strip::new(Pools::default());
    s.set_place(Some(1));
    s.set_distance(2100);
    s.set_cells(&vec![WORD; n]);
    s
}

fn layer(s: &mut Strip, layers: u32) -> Canvas<'static> {
    let mut c = s.canvas();
    s.draw(layers, &mut c);
    c
}

#[test]
fn k_is_the_whole_number_nearest_the_systems_text() {
    for (scale, k) in [(1.0, 1), (1.25, 2), (1.5, 2), (1.75, 2), (2.0, 2), (2.5, 3), (3.0, 4)] {
        assert_eq!(k_for(scale), k, "{scale}");
    }
    for bad in [0.0, -2.0, f64::NAN, f64::NEG_INFINITY, f64::INFINITY] {
        assert_eq!(k_for(bad), 1);
    }
    assert_eq!(k_for(1e6), MAX_K);
    let mut s = strip(3);
    assert_eq!(s.set_scale(1.5), 2);
    assert_eq!(s.pixel_size(), (MIN_WIDTH as u32 * 2, HEIGHT as u32 * 2));
    // every cell's baseline is on a whole device pixel
    for k in 1..=4 {
        s.set_scale(f64::from(k) * 1.2);
        for c in s.cells() {
            assert_eq!((c.baseline * f64::from(s.k())).fract(), 0.0);
        }
    }
}

#[test]
fn the_words_are_laid_out_as_the_prototype_lays_them() {
    let mut s = strip(7);
    let cells = s.cells().to_vec();
    assert_eq!(cells.len(), 7);
    for (i, c) in cells.iter().enumerate() {
        assert_eq!((c.x, c.y, c.w), (14.0 + i as f64 * 48.0, ROW, 36.0));
        assert_eq!((c.number_x, c.text_x, c.paw_x), (c.x, c.x + 10.0, None));
        assert_eq!(c.selected, i == 0);
    }
    assert_eq!(s.size(), (14.0 + 7.0 * 48.0 - 12.0 + 30.0 + 8.0, HEIGHT));
    // the selected word is paper on the sun; the others ink and the mute numbers on a paper halo
    let paper = Colors::LIGHT.paper;
    assert_eq!((cells[0].text_color, cells[0].number_color, cells[0].halo), (paper, paper, None));
    assert_eq!((cells[1].text_color, cells[1].halo), (Colors::LIGHT.ink, Some(paper)));
    // fractions round up, nonsense is nothing, a paw takes its room after the word
    s.set_cells(&[CellIn { number: 5.2, text: f64::NAN, paw: strip::PAW_W }, CellIn { number: -3.0, text: f64::INFINITY, paw: -1.0 }]);
    let c = s.cells();
    assert_eq!((c[0].w, c[0].paw_x), (6.0 + 4.0 + 13.0, Some(c[0].text_x + 3.0)));
    assert_eq!((c[1].w, c[1].paw_x), (4.0, None));
    // expanded: four to a line, the strip grows down
    let mut s = strip(9);
    s.expand(true);
    assert_eq!(s.cells()[5].y, ROW + strip::ROW_H);
    assert_eq!(s.size().1, HEIGHT + 2.0 * strip::ROW_H + 6.0);
    // the game's one line
    s.set_game(true);
    assert_eq!(s.size().1, strip::GAME_H);
    assert!(!s.busy(), "nothing moves in a game");
}

#[test]
fn selecting_moves_the_sun_and_clamps() {
    let mut s = strip(4);
    s.select(2);
    assert_eq!(s.selected(), 2);
    assert!(s.cells()[2].selected && !s.cells()[0].selected);
    s.select(usize::MAX);
    assert_eq!(s.selected(), 3);
    s.set_cells(&[WORD]);
    assert_eq!(s.selected(), 0, "fewer words: the last");
    let land_at = |s: &mut Strip, i: usize| {
        let mut c = s.canvas();
        s.draw_land_frame(i, &mut c);
        c.pixels
    };
    let mut s = strip(4);
    let mut now = s.canvas();
    s.draw(LAND, &mut now);
    assert_eq!(land_at(&mut s, 0), now.pixels, "frame 0 is the land as selected");
    assert_ne!(land_at(&mut s, 3), now.pixels, "frame 3 has the sun elsewhere");
    assert_eq!(s.dirty(), OVER | CATS, "drawing a frame leaves the land as drawn");
}

#[test]
fn the_reflection_is_vermilion_by_day_the_moon_by_night_ink_when_safe() {
    let at = |c: &Canvas, x: f64, y: f64| c.pixel((x * f64::from(c.k)) as i64, (y * f64::from(c.k)) as i64);
    for (dark, safe, want) in [(false, false, Colors::LIGHT.red), (true, false, Colors::DARK.ink), (false, true, Colors::LIGHT.ink)] {
        let mut s = strip(3);
        s.set_theme(dark, 1, false, safe);
        s.set_scale(2.0);
        let c = layer(&mut s, OVER);
        let cell = s.cells()[0];
        assert_eq!(at(&c, cell.x + 1.0, cell.y), premultiply(want), "dark {dark} safe {safe}");
        assert_eq!(at(&c, 0.0, 0.0), 0, "the corner is cut");
        assert_eq!(at(&c, 1.0, 30.0), premultiply(if dark { Colors::DARK.ink } else { Colors::LIGHT.ink }), "the frame");
        assert_eq!(at(&c, s.size().0 / 2.0, 20.0), 0, "the over layer is clear elsewhere");
        let land = layer(&mut s, LAND);
        assert_eq!(land.pixel(40, 40) >> 24, 255, "the land is opaque");
        if safe {
            assert_eq!(at(&land, 100.0, 60.0), premultiply(Colors::LIGHT.paper), "the words are on plain paper");
            assert_eq!(at(&land, 100.0, strip::RIDGE + 2.0), premultiply(Colors::LIGHT.ink), "ruled off");
        }
    }
}

#[test]
fn a_key_changes_the_cats_and_the_foot_the_land() {
    let mut s = strip(5);
    for _ in 0..3 {
        s.key(Key::Letter);
        s.land();
        s.step();
    }
    let _ = layer(&mut s, ALL_LAYERS);
    assert_eq!(s.dirty(), 0);
    s.key(Key::Letter);
    assert_eq!(s.dirty(), CATS, "the cats step with the key; the land waits");
    let _ = layer(&mut s, CATS);
    assert!(s.land());
    assert!(s.dirty() & CATS != 0, "the foot comes down");
    let _ = layer(&mut s, ALL_LAYERS);
    s.select(3);
    assert_eq!(s.dirty(), ALL_LAYERS, "the sun, the reflection and the cats move together");
    let _ = layer(&mut s, ALL_LAYERS);
    s.set_cells(&[WORD, CellIn { text: 60.0, ..WORD }]);
    assert!(s.dirty() & (LAND | OVER) == LAND | OVER, "new words: their room and the reflection");
    // the clock runs down and stops; at rest nothing changes
    let mut ticks = 0;
    while s.busy() && ticks < 1000 {
        s.step();
        ticks += 1;
    }
    assert!(ticks < 300, "{ticks}");
    let _ = layer(&mut s, ALL_LAYERS);
    for _ in 0..50 {
        assert_eq!(s.step(), 0);
    }
}

#[test]
fn the_bird_lands_after_three_seconds_and_not_in_the_safe_drawing() {
    for safe in [false, true] {
        let mut s = strip(3);
        s.set_theme(false, 1, true, safe); // with reduced motion the clock still runs for the bird
        s.key(Key::Other);
        let before = layer(&mut s, CATS).pixels;
        let mut ticks = 0;
        while s.busy() && ticks < 100 {
            s.step();
            ticks += 1;
        }
        let after = layer(&mut s, CATS).pixels;
        assert!(s.world().idle_seconds() >= strip::BIRD_AFTER || safe);
        // the bird sits on the selected word: something in its rows that was not there
        let k = s.k() as usize;
        let w = s.pixel_size().0 as usize;
        let cell = s.cells()[0];
        let rows = ((cell.y - 18.0) as usize * k)..((cell.y - 6.0) as usize * k);
        let changed = rows.flat_map(|y| (0..w).map(move |x| y * w + x)).any(|i| before[i] != after[i]);
        assert_eq!(changed, !safe, "safe {safe}");
    }
}

#[test]
fn every_place_level_and_theme_draws() {
    for place in 0..12 {
        for (level, dark, safe) in [(0, false, false), (1, true, false), (2, false, true), (3, true, true)] {
            let mut s = strip(4);
            s.set_place(Some(place));
            s.set_theme(dark, level, false, safe);
            s.expand(place % 2 == 1);
            s.select(place % 4);
            let c = layer(&mut s, ALL_LAYERS);
            assert!(c.pixels.iter().filter(|&&p| p >> 24 == 255).count() > c.pixels.len() / 2, "place {place}");
            assert_eq!(c.stats.not_numbers, 0);
        }
    }
}

#[test]
fn nothing_makes_it_panic() {
    let mut s = Strip::new(Pools::default());
    // no words: the place's name, the sun in the middle, no cats
    let c = layer(&mut s, ALL_LAYERS);
    assert!(s.cells().is_empty() && c.width > 0);
    assert_eq!(s.size(), (MIN_WIDTH, HEIGHT));
    s.select(5);
    s.key(Key::Space);
    s.key(Key::Return);
    s.key(Key::Delete);
    s.expand(true);
    let _ = layer(&mut s, ALL_LAYERS);
    // too many, too wide, not numbers
    let huge = vec![CellIn { number: 1e300, text: f64::MAX, paw: f64::INFINITY }; 500];
    s.set_cells(&huge);
    assert_eq!(s.cells().len(), strip::MAX_CELLS);
    s.set_scale(3.0);
    s.set_min_width(f64::NAN);
    s.set_min_width(1e12);
    s.set_place(Some(usize::MAX));
    s.set_distance(i64::MAX);
    s.set_distance(i64::MIN);
    s.set_clock(i32::MIN, i64::MIN);
    s.set_theme(true, i32::MAX, true, true);
    s.set_zhuyin(true);
    s.select(usize::MAX);
    let (w, h) = s.size();
    assert!(w <= meowpuut_glyph::theme::MAX_EXTENT && h <= meowpuut_glyph::theme::MAX_EXTENT);
    let c = layer(&mut s, ALL_LAYERS);
    assert!(c.width <= meowpuut_glyph::raster::MAX_SIDE);
    s.expand(false);
    s.set_game(true);
    let _ = layer(&mut s, ALL_LAYERS);
    for _ in 0..30 {
        s.key(Key::Letter);
        s.step();
    }
    s.set_cells(&[]);
    // a canvas of another size, and a frame past the last word
    let mut small = Canvas::new(3, 2, 1);
    s.draw(ALL_LAYERS, &mut small);
    s.draw_land_frame(usize::MAX, &mut small);
}

#[test]
fn the_marks_the_paw_and_the_suns_path_are_drawn() {
    let mut s = strip(0);
    s.set_zhuyin(true);
    s.set_cells(&[WORD, CellIn { paw: strip::PAW_W, ..WORD }, WORD, WORD, WORD, WORD, WORD]);
    s.expand(true);
    s.select(5); // on the second line: the sun's path runs down to it
    s.key(Key::Space); // the choice is a step too
    assert_eq!(s.dirty() & CATS, CATS);
    let c = layer(&mut s, OVER);
    let k = f64::from(c.k);
    let count = |x0: f64, x1: f64, y0: f64, y1: f64, want: u32| {
        let mut n = 0;
        for y in (y0 * k) as i64..(y1 * k) as i64 {
            for x in (x0 * k) as i64..(x1 * k) as i64 {
                n += usize::from(c.pixel(x, y) == premultiply(want));
            }
        }
        n
    };
    let (ink, red) = (Colors::LIGHT.ink, Colors::LIGHT.red);
    let paw = s.cells()[1].paw_x.expect("a paw");
    assert!(count(paw, paw + 10.0, ROW - 4.0, ROW + 4.0, ink) > 0, "the paw");
    let first = s.cells()[0];
    assert!(count(first.x, first.number_x, ROW - 3.0, ROW + 3.0, Colors::LIGHT.ink) == 0, "the selected word is elsewhere");
    let mute = 0xFF7D_766B;
    assert!(count(first.x, first.number_x, ROW - 3.0, ROW + 3.0, mute) > 0, "the ⇧ mark in the number's colour");
    let sel = s.cells()[5];
    assert!(count(0.0, s.size().0, strip::RIDGE + 8.0, sel.y - 10.0, red) > 0, "the sun's path");
    assert_eq!(s.place(), 1);
}

#[test]
fn a_glitch_tears_the_land_and_leaves_an_after_image() {
    let mut s = strip(3);
    s.set_theme(false, 2, false, false);
    s.set_clock(404, 0); // 04:04: the picture tears now and then
    s.key(Key::Letter);
    s.land();
    let mut ticks = 0;
    while s.world().tick >= s.world().glitch && ticks < 200 {
        s.step();
        ticks += 1;
    }
    assert!(s.world().tick < s.world().glitch, "no glitch in {ticks} ticks");
    let before = s.dirty();
    assert!(before & LAND != 0);
    let c = layer(&mut s, CATS);
    assert!(c.pixels.iter().any(|&p| p >> 24 == 102), "a 0.4 after-image of the cats");
    s.step();
    assert!(s.dirty() & LAND != 0, "the tear changes with the tick");
}

#[test]
fn asking_for_the_same_place_again_does_not_keep_the_clock_running() {
    let mut s = strip(2);
    for _ in 0..300 {
        s.step();
    }
    assert!(!s.busy());
    s.set_place(Some(1));
    s.set_distance(2100);
    s.step();
    assert!(!s.busy(), "nothing changed");
    s.set_place(Some(4));
    assert!(s.dirty() & LAND != 0, "another place");
    assert_eq!(s.place(), 4);
}
