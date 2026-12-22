//! Where the keyboard meets the app: the thinning of the paper, what crosses the edge, and what the picture
//! tells the window (Kotlin `GlyphSeamTest`, with the same tolerances).

mod support;

use std::collections::HashSet;

use meowpuut_glyph::noise::q;
use meowpuut_glyph::scenes::ALL;
use meowpuut_glyph::seam::{self, grain, seam_of, Grain};
use meowpuut_glyph::{Colors, DisplayList, Engine, Key, Layout, Pools, Scape, Theme, World};
use support::{arr, b, f, i, near, reference, with_seam};

/// The set-aside way: a strip laid over the app.
const STRIP: f64 = 20.0;

#[derive(Clone, Copy)]
struct Opts {
    scene: usize,
    level: i32,
    dark: bool,
    opaque: bool,
    fog: f64,
    lift: f64,
    inset: f64,
    pos: i32,
}

const O: Opts = Opts { scene: 0, level: 2, dark: false, opaque: false, fog: 1.0, lift: 20.0, inset: 0.0, pos: 0 };

fn scape(o: Opts) -> (Scape, World) {
    let theme = Theme { dark: o.dark, level: o.level, opaque: o.opaque, still: false, deep: false };
    let mut world = World::new(theme);
    world.fog = o.fog;
    world.tick = 100;
    world.pos = f64::from(o.pos);
    world.target = o.pos;
    let mut s = Scape::new();
    s.wear(&world.theme, o.scene, &with_seam(o.lift, o.inset));
    s.prepare(&world);
    (s, world)
}

fn close(what: &str, expected: f64, actual: f64) {
    near(what, expected, actual, 0.004 * expected.abs() + 0.05 + 8.0);
}

// ---- against the prototype --------------------------------------------------------------------------------

#[test]
fn the_seam_is_the_prototypes_for_every_place() {
    let reference = reference("glyph-seam-parity.json");
    let (mut configs, mut scenes, mut layers) = (0, 0, 0);
    for config in reference.as_array().expect("a list of settings") {
        configs += 1;
        let (lift, inset) = (f(config, "lift"), f(config, "inset"));
        let tag = format!(
            "level {} pos {} dark {} fog {} lift {lift} inset {inset}",
            i(config, "level"),
            i(config, "pos"),
            b(config, "dark"),
            f(config, "fog")
        );
        let mut world = World::new(Theme::flat(b(config, "dark"), i(config, "level") as i32));
        world.target = i(config, "pos") as i32;
        world.pos = f64::from(world.target);
        world.epoch = i(config, "epoch") as i32;
        world.tick = 100;
        world.fog = f(config, "fog");
        for expected in arr(config, "scenes") {
            scenes += 1;
            let at = format!("{tag} scene {}", i(expected, "sc"));
            let mut s = Scape::new();
            s.wear(&world.theme, i(expected, "sc") as usize, &with_seam(lift, inset));
            s.prepare(&world);
            if !expected["discX"].is_null() {
                near(&format!("{at} discY"), f(expected, "discY"), s.disc_place().1, 1e-3);
            }
            for (k, l) in arr(expected, "layers").iter().enumerate() {
                layers += 1;
                let mine = &s.layers()[k];
                let w = format!("{at} layer {k}");
                let (mut neg, mut sum, mut wsum) = (0i64, 0.0, 0.0);
                for bi in (0..mine.n).step_by(3) {
                    for py in (-18..298).step_by(12) {
                        let d = s.sample_layer(&world, k, bi, f64::from(py));
                        if d < 0.0 {
                            neg += 1;
                        } else {
                            sum += d;
                            wsum += d * f64::from((bi as i32 * 7 + py).rem_euclid(13) + 1);
                        }
                    }
                }
                let rsum: f64 = mine.ridge.iter().map(|&r| f64::from(r)).sum();
                near(&format!("{w} ridge (the spire)"), f(l, "rsum"), rsum, 1e-6 + 1e-9 * f(l, "rsum"));
                near(&format!("{w} neg"), i(l, "neg") as f64, neg as f64, 3.0);
                close(&format!("{w} sum"), f(l, "sum"), sum);
                close(&format!("{w} wsum"), f(l, "wsum"), wsum);
            }
            let mut sink = DisplayList::new();
            s.draw_seam(&world, &mut sink, Colors::of(b(config, "dark")));
            let want = &expected["seam"];
            let erased: Vec<_> = sink.erases().collect();
            let rects: Vec<_> = sink.rects().collect();
            near(&format!("{at} erased"), f(want, "erased"), erased.len() as f64, 4.0 + 0.002 * f(want, "erased"));
            assert_eq!(i(want, "leaks") as usize, rects.len(), "{at} leaks");
            close(&format!("{at} erased x"), f(want, "ex"), erased.iter().map(|e| e.0).sum());
            close(&format!("{at} erased y"), f(want, "ey"), erased.iter().map(|e| e.1).sum());
            close(&format!("{at} leak positions"), f(want, "lx"), rects.iter().map(|r| r.0 * 3.0 + r.1).sum());
        }
    }
    assert_eq!((configs, scenes, layers), (6, 36, 96), "the whole reference was compared");
}

// ---- the grains and the places ------------------------------------------------------------------------------

#[test]
fn the_four_grains_are_the_prototypes_thresholds() {
    let eq = |a: f64, b: f64| assert!((a - b).abs() <= 1e-12, "{a} != {b}");
    eq(grain(Grain::Bayer, 5, -3), 0.28125);
    eq(grain(Grain::Bayer, 2, 7), 0.84375);
    eq(grain(Grain::Rows, 7, -4), 0.387_824_002_048_000_66);
    eq(grain(Grain::Rows, 31, 9), 0.617_366_020_907_647_9);
    eq(grain(Grain::Cols, 9, -2), 0.915_672_932_465_095_1);
    eq(grain(Grain::Cols, 40, 5), 0.353_403_582_624_159_8);
    eq(grain(Grain::Noise, 3, -5), 0.179_650_072_474_032_64);
    eq(grain(Grain::Noise, 100, 12), 0.527_724_623_214_453_5);
    for g in [Grain::Bayer, Grain::Rows, Grain::Cols, Grain::Noise] {
        for x in -9..=20 {
            for y in -12..=20 {
                assert!((0.0..=1.0).contains(&grain(g, x, y)));
            }
        }
    }
    // each grain is its own kind of break-up: bayer repeats every four blocks, cols run down a column, rows along a row
    for x in 0..=8 {
        for y in 0..=8 {
            assert_eq!(grain(Grain::Bayer, x, y), grain(Grain::Bayer, x + 4, y + 4));
        }
    }
    let spread = |v: Vec<f64>| v.iter().copied().fold(f64::MIN, f64::max) - v.iter().copied().fold(f64::MAX, f64::min);
    assert!(spread((0..12).map(|y| grain(Grain::Cols, 6, y)).collect()) < 0.26);
    assert!(spread((0..12).map(|x| grain(Grain::Rows, x, 4)).collect()) < 0.6);
}

#[test]
fn every_place_meets_the_app_in_its_own_way() {
    let names: HashSet<&str> = seam::SEAMS.iter().map(|(n, _)| *n).collect();
    let places: HashSet<&str> = ALL.iter().map(|s| s.name).collect();
    assert_eq!(names, places);
    assert_eq!(names.len(), 12);
    let s = |n: &str| seam_of(n).expect("a seam");
    assert_eq!((s("山野").grain, s("山野").band, s("山野").wander), (Grain::Bayer, 26.0, 8.0));
    assert_eq!((s("海").grain, s("海").band, s("海").inner), (Grain::Rows, 22.0, 8.0));
    assert_eq!((s("街").grain, s("街").leak), (Grain::Bayer, 1.0));
    let spire = s("街").spire.expect("a spire");
    assert_eq!((spire.back, spire.over, spire.gain), (0, 0.8, 3.5));
    assert_eq!((s("竹林").grain, s("竹林").inner, s("竹林").leak), (Grain::Cols, 12.0, 0.4));
    let snow = s("雪山").spire.expect("a spire");
    assert_eq!((s("雪山").grain, snow.over, snow.gain), (Grain::Noise, 0.66, 3.3));
    assert_eq!((s("月").grain, s("月").rise, s("月").leak), (Grain::Noise, 10.0, 2.0));
    let hk = s("香港").spire.expect("a spire");
    assert_eq!((hk.back, hk.gain), (1, 2.6));
    assert!(seam::SEAMS.iter().all(|(_, z)| z.inner < z.band && z.band > 0.0));
    assert!(s("海").spire.is_none(), "the sea and the hills keep their composition");
    assert!(s("山野").spire.is_none());
    assert_eq!(s("海").rise, 0.0);
}

// ---- what goes through the edge ---------------------------------------------------------------------------------

fn highest(s: &Scape) -> f64 {
    f64::from(s.layers()[0].ridge.iter().copied().fold(f32::INFINITY, f32::min))
}

#[test]
fn the_tallest_summits_and_towers_go_on_through_the_edge_only_in_the_picture_that_has_a_strip() {
    let rise = |scene: usize, lift: f64, opaque: bool| -highest(&scape(Opts { scene, lift, opaque, ..O }).0);
    for scene in [2, 4] {
        let with = rise(scene, 20.0, false);
        let without = rise(scene, 0.0, false);
        assert!(with > without + 20.0, "place {scene}: with a strip the summit is higher ({with} against {without})");
        assert_eq!(without, rise(scene, 20.0, true), "the safe drawing does not pull anything up");
    }
    // the other places are composed as they were
    for scene in [0, 1, 3, 5] {
        assert_eq!(rise(scene, 0.0, false), rise(scene, 20.0, false));
    }
}

#[test]
fn the_moon_stands_higher_by_the_seam_and_only_there() {
    let y = |o: Opts| scape(o).0.disc_place().1;
    let plain = y(Opts { scene: 5, lift: 0.0, ..O });
    let seam = y(Opts { scene: 5, ..O });
    let safe = y(Opts { scene: 5, opaque: true, ..O });
    near("seam", plain - 10.0, seam, 1e-9);
    near("safe", plain, safe, 1e-9);
    for scene in 0..5 {
        near(&format!("place {scene}"), y(Opts { scene, lift: 0.0, ..O }), y(Opts { scene, ..O }), 1e-9);
    }
}

#[test]
fn what_the_place_covers_is_not_thinned() {
    let (moon, w) = scape(Opts { scene: 5, ..O });
    let (dx, dy) = moon.disc_place();
    let dx = dx.expect("a moon");
    // the moon's whole disc is kept, a long way above the keys too
    assert!(moon.kept(&w, dx, dy));
    assert!(moon.kept(&w, dx + 40.0, dy - 40.0));
    assert!(!moon.kept(&w, dx + 400.0, dy));
    // a crescent is not the disc it is cut from: the bite out of it is not kept (the town at night)
    let (town, w) = scape(Opts { scene: 2, ..O });
    let (cx, cy) = town.disc_place();
    let r = 0.07 * 298.0;
    assert!(town.kept(&w, cx.expect("a moon") - r * 0.6, cy), "the crescent's far side");
}

#[test]
fn each_stem_of_bamboo_ends_at_its_own_height_above_the_edge() {
    let (bamboo, w) = scape(Opts { scene: 3, ..O });
    let l = &bamboo.layers()[0];
    let mut tops = HashSet::new();
    let mut stems = 0;
    let mut x = 0.0;
    while x < 393.0 {
        // a column where the stem stands at the keyboard's own edge
        let i = ((x / l.sub) as usize).min(l.n - 1);
        if bamboo.kept(&w, x, 1.0) && bamboo.sample_layer(&w, 0, i, 1.0) >= 0.0 {
            let mut top = 0;
            for y in (-20..=0).rev() {
                if bamboo.kept(&w, x, f64::from(y) - 0.5) {
                    top = y;
                }
            }
            tops.insert(top);
            stems += 1;
        }
        x += 1.0;
    }
    assert!(stems > 5, "stems found: {stems}");
    assert!(tops.len() >= 3, "stems end at different heights: {tops:?}");
    assert!(tops.iter().all(|&t| t >= -20), "and none stands higher than the strip");
}

// ---- the thinning ------------------------------------------------------------------------------------------------

fn seam_of_place(o: Opts) -> DisplayList {
    let (s, w) = scape(o);
    let mut sink = DisplayList::new();
    s.draw_seam(&w, &mut sink, Colors::LIGHT);
    sink
}

#[test]
fn the_paper_thins_from_the_strip_down_to_the_inner_line() {
    for (scene, place) in ALL.iter().enumerate().take(6) {
        let s = seam_of_place(Opts { scene, ..O });
        let erased: Vec<_> = s.erases().collect();
        assert!(erased.len() > 1300, "place {scene} erases something");
        let z = seam_of(place.name).expect("a seam");
        let inner = z.inner + z.wander;
        assert!(erased.iter().all(|e| e.1 < inner + seam::BLOCK), "nothing is erased far below the inner line");
        assert!(erased.iter().any(|e| e.1 < -10.0), "it reaches into the strip");
        assert!(erased.iter().all(|e| e.1 >= -STRIP - 0.001), "it never leaves the strip's top");
        assert!(erased.iter().all(|e| e.2 == seam::BLOCK && e.3 == seam::BLOCK));
    }
}

#[test]
fn the_fog_between_two_places_lengthens_the_thinning() {
    for scene in 0..=5 {
        let clear: Vec<_> = seam_of_place(Opts { scene, fog: 1.0, ..O }).erases().collect();
        let fog: Vec<_> = seam_of_place(Opts { scene, fog: 0.2, ..O }).erases().collect();
        assert_ne!(clear.len(), fog.len(), "place {scene}");
        // a longer band thins more slowly: nearer the keys' edge more of the paper is left in the fog
        let near_edge = |v: &[(f64, f64, f64, f64)]| v.iter().filter(|e| (-8.0..=0.0).contains(&e.1)).count();
        assert!(near_edge(&fog) < near_edge(&clear), "place {scene}: clear {}, in fog {}", near_edge(&clear), near_edge(&fog));
    }
}

#[test]
fn only_the_places_that_say_leak_let_stars_out_above_the_edge() {
    let ink = Colors::LIGHT.ink;
    let leaks: Vec<usize> = (0..=5).map(|scene| seam_of_place(Opts { scene, ..O }).rects().count()).collect();
    assert_eq!((leaks[0], leaks[1]), (0, 0));
    assert!(leaks[2] > 0 && leaks[3] > 0 && leaks[4] > 0 && leaks[5] > 0);
    assert!(leaks[5] > leaks[2], "the moon's sky has the most");
    assert!(seam_of_place(Opts { scene: 5, ..O }).rects().all(|r| r.4 == ink && r.1 < 0.0));
}

fn engine(opaque: bool, layout: &Layout, scene: usize, ticks: u32) -> Engine {
    let mut e = Engine::new(Pools::default());
    e.set_deep(false); // (the Kotlin tests' engine: the first-version picture)
    e.configure(false, 2, false, opaque, false);
    e.set_layout(layout);
    e.force(Some(scene));
    e.prime(ticks);
    e
}

#[test]
fn the_safe_drawing_has_no_seam_one_rule_and_nothing_crosses() {
    assert_eq!(seam_of_place(Opts { scene: 4, opaque: true, ..O }).erases().count(), 0);
    let mut e = engine(true, &with_seam(0.0, 0.0), 4, 2);
    let mut sink = DisplayList::new();
    assert!(e.draw_scene(&mut sink).is_none());
    assert_eq!(sink.erases().count(), 0);
    let rule = sink.rects().find(|r| r.3 == 1.0).expect("a rule");
    assert_eq!((rule.1, rule.2, rule.4), (0.0, 393.0, Colors::LIGHT.ink));
    assert!(sink.rects().all(|r| r.1 >= 0.0));
}

#[test]
fn words_rise_through_the_seam_and_snow_falls_in_from_above_it() {
    let mut e = engine(false, &with_seam(20.0, 0.0), 4, 3);
    e.scape.prepare(&e.world);
    e.committed("你好", 2, false, true, true);
    for _ in 0..30 {
        e.step();
        e.scape.prepare(&e.world);
    }
    // (the rising words have faded by now: look while they are up)
    let mut f = engine(false, &with_seam(20.0, 0.0), 4, 3);
    f.committed("你", 1, false, true, true);
    let mut highest = f64::MAX;
    for _ in 0..24 {
        f.step();
        for m in f.front().motes {
            highest = highest.min(m.y);
        }
    }
    assert!((5.0 - STRIP - 1e-9..0.0).contains(&highest), "the word reaches the strip: {highest}");
    let mut safe = engine(true, &with_seam(0.0, 0.0), 4, 3);
    safe.committed("你", 1, false, true, true);
    for _ in 0..24 {
        safe.step();
    }
    safe.committed("你", 1, false, true, true);
    assert_eq!(safe.world.motes.len(), 0, "the safe drawing shows no words at all");
    // the snow: falling things are placed from above the edge
    let mut sink = DisplayList::new();
    e.draw_scene(&mut sink);
    assert!(sink.texts().any(|t| t.2 < 0.0 && t.3 == 8), "snow in the strip");
    assert!(sink.texts().all(|t| t.2 >= -STRIP - 4.0));
}

// ---- the shipped seam: no height added -------------------------------------------------------------------------------

#[test]
fn the_decision_is_no_height_and_fourteen_points_of_sky() {
    assert_eq!(seam::LIFT, 0.0);
    assert_eq!(seam::INSET, 14.0);
    assert_eq!(seam::lift(false, false), 0.0);
    assert_eq!(seam::inset(false, false), 14.0);
    assert_eq!(seam::inset(true, false), 0.0, "the safe drawing has no seam");
    assert_eq!(seam::inset(false, true), 0.0, "nor has a floating card");
    assert_eq!(Layout::none().lift, 0.0);
    assert_eq!(Layout::none().inset, 0.0);
}

fn shipped(scene: usize, pos: i32) -> (Scape, World) {
    scape(Opts { scene, pos, lift: 0.0, inset: seam::INSET, ..O })
}

#[test]
fn with_no_height_added_the_seam_thins_inside_the_keyboard_and_nothing_crosses_the_top() {
    for (scene, place) in ALL.iter().enumerate().take(6) {
        let (s, w) = shipped(scene, 0);
        let mut sink = DisplayList::new();
        s.draw_seam(&w, &mut sink, Colors::LIGHT);
        let erased: Vec<_> = sink.erases().collect();
        assert!((500..=1100).contains(&erased.len()), "place {scene}: {}", erased.len());
        assert!(erased.iter().all(|e| e.1 >= 0.0) && sink.rects().all(|r| r.1 >= 0.0), "nothing above the keyboard");
        assert_eq!((s.lift(), s.inset()), (0.0, seam::INSET));
        // the thinning ends near the inner line, which is half of the strip's own when no height is added
        let z = seam_of(place.name).expect("a seam");
        assert!(erased.iter().all(|e| e.1 < seam::INSET + z.inner / 2.0 + z.wander + seam::BLOCK), "place {scene}");
    }
}

#[test]
fn the_new_moon_is_smaller_and_whole_and_the_full_moon_does_not_rise() {
    let (town, w) = shipped(2, 0);
    assert_eq!(town.disc_place().1, 19.0);
    let r = 0.07 * 298.0 * 0.8;
    assert!(town.disc_place().1 - r >= 0.0, "the crescent is whole inside the picture");
    assert!(town.kept(&w, town.disc_place().0.expect("a moon") - r * 0.6, town.disc_place().1));
    // the full moon is not moved up, and neither the disc of any other place
    for scene in [5, 0, 1, 3, 4] {
        near(&format!("place {scene}"), scape(Opts { scene, lift: 0.0, ..O }).0.disc_place().1, shipped(scene, 0).0.disc_place().1, 1e-9);
    }
    assert!(shipped(5, 0).0.disc_place().1 - 0.3 * 298.0 >= 0.0, "the moon's arc ends inside the picture");
}

#[test]
fn what_crosses_the_edge_ends_inside_the_strip_anywhere_along_the_journey() {
    // no summit, tower or aerial is cut flat by the top of the strip, in any place and at any distance along the road
    for scene in [2, 4] {
        for pos in (0..=4000).step_by(37) {
            for (lift, inset) in [(0.0, seam::INSET), (20.0, 0.0)] {
                let (s, _) = scape(Opts { scene, pos, lift, inset, ..O });
                let spire = &s.layers()[0];
                let floor = q(if scene == 2 { 4.0 - lift } else { 6.0 - lift }, spire.sub);
                let top = highest(&s);
                assert!(top >= floor - 1e-6, "place {scene} at {pos}: the highest point {top} is above {floor}");
                // the layer's tallest does go up into the strip, as far as the rule lets it
                if pos == 0 {
                    assert!(top < 40.0);
                }
            }
        }
    }
    // the places without a spire are unchanged by the rule
    for scene in [0, 1, 3, 5] {
        for pos in (0..=2000).step_by(111) {
            let ridges = |inset: f64| -> Vec<Vec<f32>> {
                scape(Opts { scene, pos, lift: 0.0, inset, ..O }).0.layers().iter().map(|l| l.ridge.clone()).collect()
            };
            assert_eq!(ridges(0.0), ridges(seam::INSET), "place {scene} at {pos}");
        }
    }
}

#[test]
fn the_layout_knows_its_strip() {
    assert_ne!(with_seam(20.0, 0.0), with_seam(0.0, 0.0));
    assert_ne!(with_seam(0.0, 0.0), with_seam(0.0, 14.0));
    assert_eq!(with_seam(20.0, 0.0), with_seam(20.0, 0.0));
    // (and a letter carries the picture on by a stride, seam or none)
    let mut e = engine(false, &with_seam(0.0, seam::INSET), 1, 2);
    let before = e.world.target;
    e.key(Key::Letter, 10.0, 200.0, false, "a");
    assert_eq!(e.world.target, before + 3);
}
