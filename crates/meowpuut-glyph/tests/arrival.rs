//! The keyboard is called up and the picture is typed into being: seven ticks, from loose type to the whole
//! place, the cats last (Kotlin `GlyphArrivalTest`, with the same tolerances).

mod support;

use meowpuut_glyph::world::{CatId, FORM};
use meowpuut_glyph::{Colors, DisplayList, Engine, Layout, Pools, Scape, Theme, World};
use support::{b, f, i, near, reference, shipped};

// ---- against the prototype -----------------------------------------------------------------------------

#[test]
fn the_whole_picture_at_each_moment_is_the_prototypes() {
    let reference = reference("glyph-arrival-parity.json");
    let pools = Pools::default();
    let layout = shipped();
    let mut compared = 0;
    for e in reference.as_array().expect("a list of moments") {
        let dark = b(e, "dark");
        let scene = i(e, "sc") as usize;
        let form = f(e, "f");
        let mut world = World::new(Theme::flat(dark, 2));
        world.pos = 100.0;
        world.target = 100;
        world.epoch = 0;
        world.tick = 100;
        world.form_fix = Some(form);
        let mut scape = Scape::new();
        scape.wear(&world.theme, scene, &layout);
        scape.hush(false, true, None);
        let mut sink = DisplayList::new();
        let colors = Colors::of(dark);
        scape.draw(&world, &pools, &mut sink, colors);
        let at = format!("scene {scene} at {form} dark {dark}");
        assert_eq!(scape.formed(), form, "{at}: formed");
        let texts: Vec<_> = sink.texts().collect();
        let rects: Vec<_> = sink.rects().collect();
        let erased = sink.erases().count();
        let n_t = i(e, "nT") as f64;
        near(&format!("{at}: glyphs"), n_t, texts.len() as f64, 2.0 + 0.004 * n_t);
        // (a cell that is wholly one layer's is covered by one block, not four: fewer calls, the same area)
        assert!(rects.len() as i64 <= i(e, "nR") + 3, "{at}: blocks {} of {}", rects.len(), i(e, "nR"));
        let n_e = i(e, "nE") as f64;
        near(&format!("{at}: erased"), n_e, erased as f64, 3.0 + 0.004 * n_e);
        let area: f64 = rects.iter().map(|r| r.2 * r.3).sum();
        near(&format!("{at}: area"), f(e, "aR"), area, 0.006 * f(e, "aR") + 30.0);
        let red = i(e, "red") as f64;
        let reds = rects.iter().filter(|r| r.4 == colors.red).count() as f64;
        near(&format!("{at}: vermilion"), red, reds, 2.0 + 0.01 * red);
        let choice: f64 = texts.iter().map(|t| f64::from(u32::from(t.0) % 1009)).sum();
        near(&format!("{at}: glyph choice"), f(e, "sCP"), choice, 0.01 * f(e, "sCP") + 40.0);
        let sx: f64 = texts.iter().map(|t| (java_round(t.1 * 10.0) % 997) as f64).sum();
        near(&format!("{at}: glyph x"), f(e, "sX"), sx, 0.01 * f(e, "sX") + 60.0);
        let sy: f64 = texts.iter().map(|t| (java_round(t.2 * 10.0) % 991) as f64).sum();
        near(&format!("{at}: glyph y"), f(e, "sY"), sy, 0.01 * f(e, "sY") + 60.0);
        compared += 1;
    }
    assert_eq!(compared, 120, "twelve places, light and dark, five moments each");
}

/// Java's `Math.round`.
fn java_round(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

// ---- the arrival ------------------------------------------------------------------------------------------

fn engine(level: i32, still: bool, scene: usize) -> Engine {
    let mut e = Engine::new(Pools::default());
    e.set_deep(false); // (the Kotlin tests' engine: the first-version picture)
    e.configure(false, level, still, false, false);
    e.set_layout(&shipped());
    e.force(Some(scene));
    e.prime(3);
    e.scape.prepare(&e.world);
    e
}

fn run_down(e: &mut Engine) {
    let mut n = 0;
    while e.busy() && n < 600 {
        e.step();
        e.scape.prepare(&e.world);
        n += 1;
    }
}

#[test]
fn it_takes_seven_ticks_and_then_is_whole() {
    let mut e = engine(2, false, 1);
    assert_eq!(e.world.formed(), 1.0, "a keyboard that has been up is whole");
    e.arrive();
    let mut seen = Vec::new();
    for _ in 0..9 {
        e.step();
        seen.push(e.world.formed());
    }
    let want: Vec<f64> = (1..=7).map(|k| f64::from(k) / 7.0).chain([1.0, 1.0]).collect();
    assert_eq!(seen, want);
    assert!(seen.windows(2).all(|w| w[1] >= w[0]));
    assert_eq!(FORM, 7);
    // asked again while arriving it is the same arrival; after it, a new one
    let mut g = engine(2, false, 1);
    g.arrive();
    for _ in 0..3 {
        g.step();
    }
    let born = g.world.born;
    g.arrive();
    assert_eq!(born, g.world.born);
    for _ in 0..8 {
        g.step();
    }
    g.arrive();
    assert_ne!(born, g.world.born);
}

#[test]
fn the_clock_keeps_running_through_the_arrival_and_no_longer_than_needed() {
    let mut e = engine(2, false, 1);
    run_down(&mut e); // rest first
    assert!(!e.busy());
    e.arrive();
    assert!(e.busy());
    let mut steps = 0;
    while e.busy() && steps < 400 {
        e.step();
        steps += 1;
    }
    assert!((8..=10).contains(&steps), "took {steps}"); // a keyboard at rest is only kept going for the arrival itself
    // each of the arrival's own ticks wants drawing
    let mut f = engine(2, false, 1);
    run_down(&mut f);
    f.arrive();
    assert!((0..8).all(|_| f.step()));
}

#[test]
fn not_at_the_lowest_level_nor_with_a_still_picture() {
    for mut e in [engine(0, false, 1), engine(2, true, 1)] {
        e.arrive();
        for _ in 0..3 {
            e.step();
        }
        assert_eq!(e.world.formed(), 1.0);
    }
    let mut held = engine(2, false, 1);
    held.world.form_fix = Some(0.3);
    assert_eq!(held.world.formed(), 0.3);
}

#[test]
fn the_cats_come_last_eyes_first() {
    let mut e = engine(2, false, 1);
    let mut cats = |f: f64| -> Vec<(CatId, bool)> {
        e.world.form_fix = Some(f);
        e.scape.prepare(&e.world);
        e.front().cats.iter().map(|c| (c.cat, c.night)).collect()
    };
    assert_eq!(cats(0.0), vec![], "none at first");
    assert_eq!(cats(0.44), vec![]);
    assert_eq!(cats(0.45), vec![(CatId::Momo, true), (CatId::Mimi, true)], "then only their eyes");
    assert_eq!(cats(0.79), vec![(CatId::Momo, true), (CatId::Mimi, true)]);
    assert_eq!(cats(0.8), vec![(CatId::Momo, false), (CatId::Mimi, false)], "then the whole of them");
    assert_eq!(cats(1.0), vec![(CatId::Momo, false), (CatId::Mimi, false)]);
}

fn drawn(f: f64, scene: usize, layout: &Layout) -> DisplayList {
    let mut world = World::new(Theme::flat(false, 2));
    world.pos = 100.0;
    world.target = 100;
    world.tick = 100;
    world.form_fix = Some(f);
    let mut s = Scape::new();
    s.wear(&world.theme, scene, layout);
    s.hush(false, true, None);
    let mut sink = DisplayList::new();
    s.draw(&world, &Pools::default(), &mut sink, Colors::LIGHT);
    sink
}

#[test]
fn the_place_is_typed_first_and_forms_after() {
    let layout = shipped();
    let ink = Colors::LIGHT.ink;
    let solid = |f: f64| drawn(f, 2, &layout).rects().filter(|r| r.4 == ink).count();
    let glyphs = |f: f64| drawn(f, 2, &layout).texts().count();
    assert_eq!(glyphs(0.0), 0, "at the start nothing is typed yet");
    assert!(glyphs(0.3) > 0 && glyphs(0.5) > glyphs(0.3), "more is typed as it goes: {} {} {}", glyphs(0.3), glyphs(0.5), glyphs(1.0));
    // the heavy tones are still glyphs until the middle of the arrival, and close into blocks after
    assert_eq!(solid(0.0), solid(0.5), "no solid ground before the middle");
    assert!(solid(0.5) < solid(0.75) && solid(0.75) < solid(1.0), "blocks {} {} {}", solid(0.5), solid(0.75), solid(1.0));
    // the sun fills in from scattered dots (the red of the sea's sun, in blocks of three points)
    let red = Colors::LIGHT.red;
    let sun = |f: f64| drawn(f, 1, &layout).rects().filter(|r| r.4 == red && r.2 == 3.0).count();
    assert_eq!(sun(0.25), 0);
    assert!((1..sun(0.6)).contains(&sun(0.3)) && sun(0.6) < sun(1.0), "{} {} {}", sun(0.3), sun(0.6), sun(1.0));
}

#[test]
fn the_edge_above_starts_loose_and_draws_in() {
    // a strip of twenty points over the app has room for the loose edge to show
    let strip = Layout { lift: 20.0, ..support::prototype() };
    let erased = |f: f64| -> Vec<(f64, f64, f64, f64)> {
        let mut world = World::new(Theme::flat(false, 2));
        world.pos = 100.0;
        world.target = 100;
        world.tick = 100;
        world.form_fix = Some(f);
        let mut s = Scape::new();
        s.wear(&world.theme, 0, &strip);
        s.prepare(&world);
        let mut sink = DisplayList::new();
        s.draw_seam(&world, &mut sink, Colors::LIGHT);
        sink.erases().collect()
    };
    let loose = erased(0.0);
    let whole = erased(1.0);
    assert_ne!(loose.len(), whole.len());
    let below = |v: &[(f64, f64, f64, f64)]| v.iter().filter(|e| e.1 > 0.0).count();
    assert_ne!(below(&loose), below(&whole), "the loose edge reaches further down");
    // and it has drawn in by the end
    let steps: Vec<usize> = [0.0, 0.3, 0.6, 1.0].iter().map(|&f| erased(f).iter().filter(|e| e.1 > 4.0).count()).collect();
    assert!(steps[0] != steps[3] && steps[3] == erased(1.0).iter().filter(|e| e.1 > 4.0).count(), "{steps:?}");
}

#[test]
fn the_black_cats_night_stays_a_matter_of_the_dark_and_the_arrival_only_adds_to_it() {
    let mut e = Engine::new(Pools::default());
    e.set_deep(false);
    e.configure(true, 2, false, false, false);
    e.set_layout(&shipped());
    e.force(Some(1));
    e.prime(3);
    e.world.form_fix = Some(1.0);
    assert_eq!(e.front().cats.iter().map(|c| c.night).collect::<Vec<_>>(), vec![false, true]);
}
