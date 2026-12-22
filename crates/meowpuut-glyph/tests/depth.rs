//! 縱深 (depth): Kotlin's own depth tests (`GlyphDepthForeTest`, `GlyphMotionTest`), and the owner's rules for this
//! skin held as tests: each plane moves in its own way but only in whole cells on the twelve-a-second tick (no gliding);
//! one small pixel size across the picture; near is denser, darker small type, never bigger pixels; and the night is
//! its own design, not swapped colours.

mod support;

use meowpuut_glyph::fore::{self, State};
use meowpuut_glyph::journey::UNITS_PER_CHARACTER;
use meowpuut_glyph::motion::{self, Motion};
use meowpuut_glyph::scape::{Which, FINE};
use meowpuut_glyph::scenes::ALL;
use meowpuut_glyph::sink::DrawOp;
use meowpuut_glyph::{night, Colors, DisplayList, Engine, Key, Layout, Pools, Scape, Theme, World};

// ---- GlyphDepthForeTest -------------------------------------------------------------------------------------

const WIDTH: f64 = 360.0;
const HEIGHT: f64 = 300.0;
const NAMES: [&str; 12] = ["富士", "山野", "紅葉", "雪山", "竹林", "海", "街", "香港", "火山", "沙漠", "月", "月球"];

fn state(name: &'static str, dark: bool, still: bool, clock: f64, key_at: f64, gust: bool) -> State {
    State { scene: name, width: WIDTH, height: HEIGHT, lift: 0.0, dark, still, clock_ms: clock, key_at_ms: key_at, gust }
}

fn st(name: &'static str) -> State {
    state(name, false, false, 1000.0, 900.0, true)
}

type R = (f64, f64, f64, f64, u32);

fn frame(s: &State) -> Vec<R> {
    let mut d = DisplayList::new();
    fore::draw_frame(&mut d, Colors::of(s.dark), s);
    d.rects().collect()
}

fn fore_at(s: &State, at: f64) -> Vec<R> {
    let mut d = DisplayList::new();
    fore::draw_fore(&mut d, Colors::of(s.dark), s, at, 0.0);
    d.rects().collect()
}

#[test]
fn every_place_has_a_frame_and_a_fore() {
    for n in NAMES {
        assert!(fore::has_frame(n), "frame for {n}");
        assert!(fore::has_fore(n), "fore for {n}");
    }
    for s in &ALL {
        assert!(fore::has_frame(s.name) || fore::has_fore(s.name), "no frame or fore for {}", s.name);
    }
}

#[test]
fn an_unknown_name_draws_nothing() {
    let s = st("nowhere");
    assert!(frame(&s).is_empty());
    assert!(fore_at(&s, 100.0).is_empty());
}

#[test]
fn the_frame_stays_in_its_corner_and_inside_the_keyboard() {
    for n in NAMES {
        for dark in [false, true] {
            let rects = frame(&state(n, dark, false, 1000.0, 900.0, true));
            assert!(!rects.is_empty(), "{n} draws a frame");
            for r in rects {
                assert!(r.0 >= -0.001 && r.0 + r.2 <= 90.0, "{n} x {}", r.0);
                // the prototype: a snow bank's grain may stand a few points past the foot (the picture is clipped there)
                assert!(r.1 >= -0.001 && r.1 <= HEIGHT + 12.0, "{n} y {}", r.1);
            }
        }
    }
}

#[test]
fn the_fore_stays_inside_the_horizontal_margins_and_not_above_the_top() {
    // The trunk's bough and its blossoms reach up to about 20 points above `top` in the prototype itself; the caller clips those.
    let trunks = ["富士", "山野", "紅葉", "雪山", "火山"];
    for n in NAMES {
        for dark in [false, true] {
            let s = state(n, dark, false, 1000.0, 900.0, true);
            let mut at = -90.0;
            while at <= WIDTH + 60.0 {
                let rects = fore_at(&s, at);
                assert!(!rects.is_empty(), "{n} draws at {at}");
                let ceiling = if trunks.contains(&n) { -24.0 } else { -0.001 };
                for r in rects {
                    assert!(r.0 >= -135.0 && r.0 + r.2 <= WIDTH + 200.0, "{n} x {} at {at}", r.0);
                    assert!(r.1 >= ceiling, "{n} y {} at {at}", r.1);
                }
                at += 7.0;
            }
        }
    }
}

#[test]
fn the_fore_out_of_the_picture_draws_nothing() {
    for n in NAMES {
        let s = st(n);
        assert!(fore_at(&s, -91.0).is_empty());
        assert!(fore_at(&s, WIDTH + 61.0).is_empty());
    }
}

#[test]
fn still_motion_does_not_flicker() {
    for n in NAMES {
        for dark in [false, true] {
            let a = state(n, dark, true, 1000.0, 990.0, true);
            let b = state(n, dark, true, 123_456.0, 123_000.0, true);
            assert_eq!(frame(&a), frame(&b), "{n} frame");
            assert_eq!(fore_at(&a, 120.0), fore_at(&b, 120.0), "{n} fore");
            assert_eq!(fore::sway(&b), 0.0);
        }
    }
}

#[test]
fn the_sway_is_zero_when_not_live_and_settles() {
    assert_eq!(fore::sway(&state("山野", false, false, 1000.0, 900.0, false)), 0.0);
    assert_eq!(fore::sway(&state("山野", false, false, 10_000.0, 1000.0, true)), 0.0);
    assert!(fore::sway(&state("山野", false, false, 1100.0, 1000.0, true)).abs() > 0.0);
}

#[test]
fn passes_at_wraps_like_the_prototype() {
    // lead 2400, speed 18, span 9000: at mileage 0 it sits at 2400 - 120; a full span of mileage later it is back.
    assert!((fore::passes_at(0.0, 0.0) - 2280.0).abs() < 1e-9);
    assert!((fore::passes_at(9000.0 / 18.0, 0.0) - 2280.0).abs() < 1e-9);
    assert!((fore::passes_at(1.0, 0.0) - (2280.0 - 18.0)).abs() < 1e-9);
    for p in [-1234.5, 0.0, 77.0, 100_000.0] {
        let v = fore::passes_at(p, 3.0);
        assert!((-120.0..9000.0 - 120.0).contains(&v));
    }
}

// ---- GlyphMotionTest ----------------------------------------------------------------------------------------

const TAU: [f64; 4] = [motion::TAU_NEAR, motion::TAU_MID, motion::TAU_FAR, motion::TAU_SKY];
const DT: f64 = 1.0 / 60.0;

fn step(m: &mut Motion, target: f64, epoch: i32, still: bool, free: bool, width: f64) -> bool {
    m.advance(DT, target, epoch, still, &TAU, free, |at| fore::visible(at, width))
}

fn go(m: &mut Motion, target: f64) -> bool {
    step(m, target, 0, false, true, 393.0)
}

#[test]
fn every_plane_follows_the_typing_with_its_own_weight() {
    let mut m = Motion::default();
    go(&mut m, 0.0); // the first step puts every plane where the world is
    m.keyed();
    for _ in 0..60 {
        go(&mut m, 30.0); // one second after a key that moved the world by 30
    }
    // after a second a plane with time constant t has covered 1 - e^(-1/t) of the way
    for (i, t) in TAU.iter().enumerate() {
        assert!((m.run[i] - 30.0 * (1.0 - (-1.0 / t).exp())).abs() <= 0.6, "plane {i}");
    }
    assert!(m.run[0] > m.run[1] && m.run[1] > m.run[2] && m.run[2] > m.run[3], "near leads, sky trails");
    assert!(m.near > m.far, "the ground at the feet goes ahead of the horizon");
}

#[test]
fn a_key_is_never_followed_backward() {
    let mut m = Motion::default();
    go(&mut m, 0.0);
    let mut target = 0.0;
    let mut last = [0.0; 4];
    for n in 0..600 {
        if n % 17 == 0 {
            m.keyed();
            target += 3.0; // the world only goes on
        }
        go(&mut m, target);
        for (l, &r) in last.iter_mut().zip(&m.run) {
            assert!(r >= *l - 1e-9);
            *l = r;
        }
    }
}

#[test]
fn what_passes_in_front_runs_past_and_comes_back() {
    let mut m = Motion::default();
    go(&mut m, 0.0);
    m.keyed();
    let mut peak = 0.0f64;
    for _ in 0..120 {
        step(&mut m, 20.0, 0, false, false, 393.0);
        peak = peak.max(m.fore);
    }
    assert!(peak > 20.0, "it overshoots: {peak}");
    for _ in 0..240 {
        step(&mut m, 20.0, 0, false, false, 393.0);
    }
    assert!((m.fore - 20.0).abs() <= 0.01);
    assert_eq!(m.fore_v, 0.0);
}

#[test]
fn it_never_stops_in_the_picture_once_the_typing_stops() {
    for width in [360.0, 393.0, 430.0] {
        let mut m = Motion::default();
        go(&mut m, 0.0);
        let mut pos = 0.0;
        while !fore::visible(fore::passes_at(pos, 0.0), width) {
            pos += 0.5; // a mileage at which it stands in view
        }
        step(&mut m, pos, 0, false, true, width);
        m.keyed();
        for _ in 0..30 {
            step(&mut m, pos, 0, false, true, width);
        }
        let mut seconds = 0.0;
        while fore::visible(fore::passes_at(m.fore, m.coast), width) && seconds < 30.0 {
            step(&mut m, pos, 0, false, true, width);
            seconds += DT;
        }
        assert!(seconds < 5.0, "width {width}: out after {seconds} s");
        let mut back = false; // once out it does not come round again in a minute
        for _ in 0..60 * 60 {
            step(&mut m, pos, 0, false, true, width);
            if fore::visible(fore::passes_at(m.fore, m.coast), width) {
                back = true;
            }
        }
        assert!(!back);
    }
}

#[test]
fn with_reduced_motion_nothing_moves_and_everything_is_where_the_typing_put_it() {
    let mut m = Motion::default();
    step(&mut m, 0.0, 0, true, true, 393.0);
    m.keyed();
    step(&mut m, 50.0, 9, true, true, 393.0); // one picture is wanted, where the typing has put things
    assert!(!step(&mut m, 50.0, 9, true, true, 393.0), "and then nothing is moving");
    assert!(m.run.iter().all(|&r| r == 50.0));
    assert_eq!((m.near, m.far, m.fore), (50.0, 50.0, 50.0));
    assert_eq!(m.epoch_f, 9.0);
    assert_eq!(m.coast, 0.0, "nothing passes by itself");
}

#[test]
fn the_turn_of_the_type_is_followed_smoothly_not_by_whole_numbers() {
    let mut m = Motion::default();
    step(&mut m, 0.0, 0, false, true, 393.0);
    let mut last = m.epoch_f;
    let mut biggest = 0.0f64;
    for n in 0..120 {
        step(&mut m, 0.0, if n >= 10 { 6 } else { 0 }, false, true, 393.0);
        biggest = biggest.max((m.epoch_f - last).abs());
        last = m.epoch_f;
    }
    assert!(biggest < 0.7, "no frame jumps a turn: {biggest}");
    assert!((m.epoch_f - 6.0).abs() <= 0.05);
}

#[test]
fn it_comes_to_rest_and_says_so() {
    let mut m = Motion::default();
    go(&mut m, 0.0);
    m.keyed();
    let settled = (0..60 * 30).find(|_| !step(&mut m, 6.0, 0, false, false, 393.0));
    assert!(settled.is_some_and(|n| (1..=60 * 15).contains(&n)), "rests some seconds after the last key, took {settled:?} frames");
}

#[test]
fn the_journey_counts_only_what_was_committed_whatever_the_keys_do_to_the_picture() {
    let mut world = World::new(Theme::flat(false, 2));
    let before = world.distance;
    for _ in 0..40 {
        world.letter("a", None); // reading typed, not yet a word
    }
    world.backspace(None);
    world.plain(None, false);
    world.plain(None, true);
    world.other(None);
    assert_eq!(before, world.distance, "the journey did not move");
    assert!(world.target > 0, "the picture did");
    world.committed("你好", 2, false, false, false, 0, 0.0, 10.0);
    assert_eq!(before + 2 * UNITS_PER_CHARACTER, world.distance);
    let target = world.target;
    for _ in 0..10 {
        world.step(&Layout::none(), true, true, &|_| 150.0);
    }
    assert!(world.target >= target, "the picture never goes back");
    assert!(world.pos <= f64::from(world.target));
}

// ---- the owner's rules: whole cells, on the tick ------------------------------------------------------------

fn deep_world(scene_level: i32, dark: bool, pos: i32) -> World {
    let mut w = World::new(Theme::new(dark, scene_level));
    w.pos = f64::from(pos);
    w.target = pos;
    w.tick = 100;
    w.epoch = 4;
    w
}

fn deep_frame(scene: usize, world: &mut World, strips: bool) -> (Scape, Vec<DrawOp>) {
    let mut s = Scape::new();
    s.strips = strips;
    s.wear(&world.theme, scene, &support::shipped());
    world.gain = s.walk_gain();
    s.hush(false, true, None);
    let mut d = DisplayList::new();
    s.draw(world, &Pools::default(), &mut d, Colors::of(world.theme.dark));
    (s, d.ops)
}

/// The picture depends on where the world is only through whole cells: two positions at which every plane, every row of
/// the ground and what passes stand on the same cells give the same picture, instruction for instruction (no gliding).
#[test]
fn every_plane_moves_only_in_whole_cells() {
    let (mut same, mut moved) = (0, 0);
    for scene in [0, 1, 4, 6, 7, 9] {
        for level in [1, 2, 3] {
            let mut prev: Option<(Vec<i64>, Vec<DrawOp>)> = None;
            for n in 0..64 {
                // the world part of the way through a step: the target stays, the position goes on by a 32nd of a unit
                let mut w = deep_world(level, false, 330);
                w.pos = 318.0 + f64::from(n) / 32.0;
                let (s, ops) = deep_frame(scene, &mut w, true);
                // the cells every plane, the sky and every row of the ground stand on (what passes in front is its own list)
                let mut key: Vec<i64> = s.layers().iter().chain([s.sky_layer()]).map(|l| i64::from(l.off_i)).collect();
                if let Some(geo) = s.ground_geometry(&w.theme) {
                    key.extend((0..geo.rows).map(|r| (w.run() * geo.speed(r) * 8.0 / f64::from(geo.cell) + 0.5).floor() as i64));
                }
                if let Some((k, p)) = &prev {
                    if *k == key {
                        assert_eq!(p, &ops, "place {scene} level {level} at {}: same cells, same picture", w.pos);
                        same += 1;
                    } else {
                        moved += 1;
                    }
                }
                prev = Some((key, ops));
            }
        }
    }
    // (each plane and each row of the ground goes its own cells, so most small moves move something somewhere)
    assert!(same > 20 && moved > 20, "{same} unchanged, {moved} moved");
}

/// Each plane goes by in its own way: over the same distance the near land goes more cells than the middle, the middle
/// more than the far, and each always a whole number of its own cells.
#[test]
fn each_plane_moves_in_its_own_way() {
    for (scene, place) in ALL.iter().enumerate() {
        let w0 = deep_world(1, false, 0);
        let w1 = deep_world(1, false, 3000);
        let mut s = Scape::new();
        s.wear(&w0.theme, scene, &support::shipped());
        let mut cells = Vec::new();
        for (k, l) in s.layers().iter().enumerate() {
            assert_eq!(l.sub, FINE, "{}: one small pixel", place.name);
            let speed = l.spec.speed;
            let mut w = w0.clone();
            w.gain = s.walk_gain();
            let mut a = Scape::new();
            a.wear(&w.theme, scene, &support::shipped());
            a.prepare(&w);
            let mut wb = w1.clone();
            wb.gain = s.walk_gain();
            let mut b = Scape::new();
            b.wear(&wb.theme, scene, &support::shipped());
            b.prepare(&wb);
            let (oa, ob) = (a.layers()[k].off_i, b.layers()[k].off_i);
            assert_eq!(oa % l.m, 0, "{}: whole cells", place.name);
            assert_eq!(ob % l.m, 0);
            cells.push((speed, f64::from(ob - oa) / f64::from(l.m) * f64::from(l.cell)));
        }
        // in points, a faster plane goes further
        cells.sort_by(|a, b| a.0.total_cmp(&b.0));
        for pair in cells.windows(2) {
            if pair[1].0 > pair[0].0 {
                assert!(pair[1].1 >= pair[0].1, "{}: {pair:?}", place.name);
            }
        }
    }
}

/// A key with depth is a step: the picture does not glide toward it, nor redraw for the key itself; when the foot comes
/// down ([`Engine::land`]) everything is where the key put it, a whole cell on (a step of three units is one cell of the
/// layer the cats walk on). A foot that never comes down is brought down by the tick after six ticks. The type turns by
/// the clock, never by a key, and the ring of a key is the screen's, not the land's.
#[test]
fn a_key_is_a_step_and_the_picture_moves_when_the_foot_comes_down() {
    let mut e = Engine::new(Pools::default());
    e.configure(false, 1, false, false, false);
    e.set_layout(&support::shipped());
    e.force(Some(0));
    e.prime(40);
    let (epoch, target) = (e.world.epoch, e.world.target);
    let before = e.scape.motion_key(&e.world);
    e.key(Key::Letter, 100.0, 200.0, false, "a");
    assert_eq!(e.world.epoch, epoch, "with depth a key never turns the type");
    assert_eq!(e.world.target, target + 3, "every key is one step of three units");
    assert!(e.world.ripples.is_empty(), "the ring is the screen's, not the land's");
    for _ in 0..3 {
        e.step();
        assert_eq!(e.world.pos, f64::from(target), "no gliding toward the key");
    }
    assert!(e.land(), "the foot comes down and the picture is a cell on");
    assert_eq!(e.world.pos, f64::from(e.world.target));
    assert_ne!(e.scape.motion_key(&e.world), before);
    assert!(!e.land(), "a foot that is down does not come down again");
    e.key(Key::Letter, 100.0, 200.0, false, "a");
    for _ in 0..7 {
        e.step();
    }
    assert_eq!(e.world.pos, f64::from(e.world.target), "the net: six ticks without the foot coming down");
}

#[test]
fn the_type_turns_twice_a_second_from_the_standard_level() {
    for (level, every) in [(1, 6), (2, 6), (3, 3)] {
        let mut w = World::new(Theme::new(false, level));
        let before = w.epoch;
        for _ in 0..12 {
            w.step(&Layout::none(), true, true, &|_| 150.0);
        }
        assert_eq!(w.epoch - before, 12 / every, "level {level}");
    }
    let mut flat = World::new(Theme::flat(false, 1));
    for _ in 0..12 {
        flat.step(&Layout::none(), true, true, &|_| 150.0);
    }
    assert_eq!(flat.epoch, 0, "without depth the standard level's type turns only with the keys");
}

// ---- one small pixel; near is denser, darker small type -------------------------------------------------------

#[test]
fn one_small_pixel_across_the_picture() {
    for (scene, place) in ALL.iter().enumerate() {
        for level in 0..=3 {
            let mut w = deep_world(level, scene % 2 == 1, 1234);
            let (s, ops) = deep_frame(scene, &mut w, true);
            // every plane and the sky are set on the one fine pixel, whatever the size of their type
            assert!(s.layers().iter().chain([s.sky_layer()]).all(|l| l.sub == FINE), "{} level {level}", place.name);
            if let Some(geo) = s.ground_geometry(&w.theme) {
                assert_eq!(f64::from(geo.cell), f64::from(geo.m) * FINE, "{} level {level}: the ground too", place.name);
            }
            // and every block of the picture lies on the whole-point grid (the land's on the two-point one; the finer
            // screens, mist, the sun's air and the seam, are single points, as Android draws them)
            for op in &ops {
                if let DrawOp::Rect { x, y, w, h, .. } = *op {
                    let whole = |v: f64| (v - v.round()).abs() < 1e-9;
                    assert!(whole(x) && whole(y) && whole(w) && whole(h), "{} level {level}: {x},{y} {w}x{h}", place.name);
                }
            }
        }
    }
}

#[test]
fn near_ground_type_is_denser_and_darker_never_bigger() {
    // 山野's field at level 2: the rows toward the viewer carry more glyphs per row, heavier, in the same size of type
    let mut w = deep_world(2, false, 500);
    let (s, ops) = deep_frame(0, &mut w, true);
    let top = s.ground_top();
    let h = s.height();
    let texts: Vec<(f64, i32, u16)> = ops
        .iter()
        .filter_map(|op| match *op {
            DrawOp::Text { cy, size, weight, .. } if cy > top => Some((cy, size, weight)),
            _ => None,
        })
        .collect();
    let band = |a: f64, b: f64| texts.iter().filter(|t| t.0 >= top + (h - top) * a && t.0 < top + (h - top) * b).count();
    let (far, near) = (band(0.0, 0.3), band(0.7, 1.0));
    assert!(near > far, "near rows are set closer: far {far}, near {near}");
    let size = |a: f64, b: f64| texts.iter().filter(|t| t.0 >= top + (h - top) * a && t.0 < top + (h - top) * b).map(|t| t.1).max();
    assert_eq!(size(0.0, 0.3), size(0.7, 1.0), "one size of type, near and far");
    let weight = |a: f64, b: f64| texts.iter().filter(|t| t.0 >= top + (h - top) * a && t.0 < top + (h - top) * b).map(|t| t.2).max();
    assert!(weight(0.7, 1.0) > weight(0.0, 0.3), "near type is heavier");
}

// ---- the night is its own design ----------------------------------------------------------------------------------

#[test]
fn the_night_is_its_own_design_not_swapped_colours() {
    for (scene, place) in ALL.iter().enumerate() {
        let mut day = deep_world(2, false, 800);
        let mut nite = deep_world(2, true, 800);
        let (_, d) = deep_frame(scene, &mut day, true);
        let (_, n) = deep_frame(scene, &mut nite, true);
        let colours = |ops: &[DrawOp]| -> Vec<u32> {
            ops.iter()
                .filter_map(|op| match *op {
                    DrawOp::Rect { color, .. } | DrawOp::Text { color, .. } => Some(color),
                    _ => None,
                })
                .collect()
        };
        let (dc, nc) = (colours(&d), colours(&n));
        let glow = night::of(place.name);
        // the sky glows (unless it is space), the planes have a body of the night's air, the type is moonlit
        if !glow.no_glow {
            let own = glow.glow.unwrap_or(night::AIR);
            assert!(nc.contains(&own), "{}: the night's glow", place.name);
        }
        assert!(nc.contains(&night::AIR) || glow.no_glow, "{}: the night's air", place.name);
        let moonlit = nc.iter().any(|&c| c != Colors::DARK.ink && c != Colors::DARK.paper && c != Colors::DARK.red);
        assert!(moonlit, "{}: moonlit colours", place.name);
        assert!(!dc.contains(&night::AIR), "{}: by day there is no night air", place.name);
        // not the day's list in other colours: the night has its own shapes (glow, stars, bodies)
        assert_ne!(d.len(), n.len(), "{}", place.name);
    }
}

// ---- strips, as Android lays the land -------------------------------------------------------------------------------

#[test]
fn the_land_is_laid_in_strips_at_the_standard_and_full_levels_only() {
    let s = {
        let mut s = Scape::new();
        s.wear(&Theme::new(false, 1), 0, &support::shipped());
        s
    };
    assert!(!s.strippable(&Theme::new(false, 1)).is_empty());
    assert!(!s.strippable(&Theme::new(false, 2)).is_empty());
    assert!(s.strippable(&Theme::new(false, 0)).is_empty());
    assert!(s.strippable(&Theme::new(false, 3)).is_empty());
    assert!(s.strippable(&Theme::flat(false, 1)).is_empty());
    assert!(s.strippable(&Theme { still: true, ..Theme::new(false, 1) }).is_empty());
    // the sky with the sun in it is not a strip: the sun stands still while the sky goes by
    assert!(!s.strippable(&Theme::new(false, 1)).contains(&Which::Sky));
}

/// Laying the land in strips (as Android does at the standard and full levels) changes nothing that is seen: a strip
/// lays out a few cells past the right edge and stops a little under its band, where the next plane or the ground paints
/// over every block. Compared as pixels (the lists differ only in what is covered or off the picture).
#[test]
fn strips_change_nothing_that_is_seen() {
    for (scene, place) in ALL.iter().enumerate() {
        for (level, dark) in [(1, false), (2, true), (1, true), (2, false)] {
            let mut w = deep_world(level, dark, 640 + scene as i32 * 37);
            let (s, strips) = deep_frame(scene, &mut w, true);
            let (_, whole) = deep_frame(scene, &mut w, false);
            let (width, top, bottom) = (s.width(), -s.lift(), s.height());
            let (a, b) = (support::pixels(&strips, width, top, bottom), support::pixels(&whole, width, top, bottom));
            let differ = a.iter().zip(&b).filter(|(x, y)| x != y).count();
            assert_eq!(differ, 0, "{} level {level} dark {dark}: {differ} points differ", place.name);
        }
    }
}

// ---- what is nearest ----------------------------------------------------------------------------------------------

#[test]
fn what_is_nearest_is_its_own_list_and_never_above_the_keys() {
    for scene in 0..ALL.len() {
        let mut e = Engine::new(Pools::default());
        e.configure(scene % 2 == 1, 1, false, false, false);
        e.set_layout(&support::shipped());
        e.force(Some(scene));
        e.prime(3);
        let mut scene_list = DisplayList::new();
        e.draw_scene(&mut scene_list);
        let mut near = DisplayList::new();
        e.draw_near(&mut near, false);
        assert!(!near.ops.is_empty(), "place {scene}: the corner");
        assert!(near.rects().all(|r| r.1 >= 0.0), "place {scene}: nothing above the keys");
        assert_eq!(near.texts().count(), 0, "the corner is pixels, not type");
        // held in view, what passes is drawn too, and only in the second drawing when asked for it
        e.fore_hold = Some(0.4);
        let mut held = DisplayList::new();
        e.draw_near(&mut held, true);
        assert!(!held.ops.is_empty(), "place {scene}: what passes");
        // without depth there is nothing near
        e.set_deep(false);
        let mut none = DisplayList::new();
        e.draw_near(&mut none, false);
        assert!(none.ops.is_empty());
    }
}

#[test]
fn the_corner_thins_with_the_fog() {
    let mut e = Engine::new(Pools::default());
    e.set_layout(&support::shipped());
    e.force(Some(0));
    e.prime(3);
    let near = e.near().expect("depth is on");
    let clear = {
        let mut d = DisplayList::new();
        near.draw(&mut d, Colors::LIGHT, false);
        d
    };
    let foggy = {
        let mut d = DisplayList::new();
        meowpuut_glyph::fore::Near { fog: 0.5, ..near.clone() }.draw(&mut d, Colors::LIGHT, false);
        d
    };
    assert!(clear.rects().all(|r| r.4 >> 24 == 0xFF));
    assert!(foggy.rects().all(|r| r.4 >> 24 < 0xFF), "the bank dissolves with the fog");
    assert!(!(meowpuut_glyph::fore::Near { fog: 0.5, ..near }).passes(), "nothing passes while the land is not whole");
}
