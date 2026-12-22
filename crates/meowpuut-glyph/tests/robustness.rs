//! No input makes the model panic: sizes that are not numbers or too large, positions and clocks at the ends
//! of their range, levels out of range, text of any kind. And decision 11's switch, seen in drawn frames.

mod support;

use meowpuut_glyph::pools::SETTLED_HANZI;
use meowpuut_glyph::scenes::ALL;
use meowpuut_glyph::{Colors, DisplayList, DrawOp, Engine, Key, Layout, PixelHanzi, Pools, Poster, Scape, Theme, World};

fn hostile_layouts() -> Vec<Layout> {
    let base = support::prototype();
    vec![
        Layout { width: f64::NAN, height: f64::NAN, ..base.clone() },
        Layout { width: -50.0, height: -1.0, ..base.clone() },
        Layout { width: 0.0, height: 0.0, ..base.clone() },
        Layout { width: 1e12, height: 12.0, ..base.clone() },
        Layout { width: 30.0, height: f64::INFINITY, ..base.clone() },
        Layout { row_centers: vec![], ..base.clone() },
        Layout { row_centers: vec![f64::NAN, f64::INFINITY, -1e300], chip_height: f64::NAN, bar_mid: f64::NAN, ..base.clone() },
        Layout { lift: 1e9, inset: f64::INFINITY, tail: f64::NAN, width: 200.0, height: 60.0, ..base.clone() },
        Layout { horizon: f64::NAN, skyline_floor: f64::INFINITY, row_centers: vec![40.0], ..base.clone() },
        Layout { poster: Some(Poster { ridge: f64::NAN, fs: f64::INFINITY, disc: -1.0 }), ..base.clone() },
        Layout { poster: Some(Poster { ridge: 1e300, fs: 0.0, disc: 1e9 }), width: 240.0, height: 72.0, ..base.clone() },
        Layout { wide: true, ..base },
    ]
}

fn hostile_world(theme: Theme, k: usize) -> World {
    let mut w = World::new(theme);
    match k % 6 {
        0 => {
            w.pos = 1e300;
            w.target = i32::MAX;
            w.tick = i32::MAX - 3;
            w.epoch = i32::MAX;
        }
        1 => {
            w.pos = f64::NAN;
            w.target = i32::MIN;
            w.tick = i32::MIN;
            w.epoch = i32::MIN;
            w.fog = f64::NAN;
        }
        2 => {
            w.pos = -1e300;
            w.form_fix = Some(f64::NAN);
            w.glitch = i32::MAX;
        }
        3 => {
            w.form_fix = Some(-5.0);
            w.fog = 7.0;
            w.ripples.push(meowpuut_glyph::world::Ripple { x: f64::NAN, y: f64::INFINITY, t: i32::MIN });
        }
        4 => {
            w.pos = 123_456.789;
            w.target = 123_460;
            w.glitch = w.tick + 5;
            w.echo = Some(meowpuut_glyph::world::Echo { ch: None, t: 0, n: i32::MAX });
        }
        _ => {
            w.form_fix = Some(0.5);
            w.tick = 1;
        }
    }
    w
}

#[test]
fn no_layout_world_or_level_makes_it_panic() {
    let pools = Pools::default();
    for (li, layout) in hostile_layouts().iter().enumerate() {
        // every place in light and dark, with and without depth, on every layout; the level turns through all six
        // (out of range included) across them rather than multiplying them
        let levels = [-7, 0, 1, 2, 3, 99];
        for (ci, (dark, deep)) in [(false, false), (true, false), (false, true), (true, true)].into_iter().enumerate() {
            for scene in [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 999] {
                let level = levels[(scene + ci + li) % levels.len()];
                let theme = Theme { dark, level, still: level == 1, opaque: false, deep };
                let world = hostile_world(theme, li + scene);
                let mut s = Scape::new();
                s.cull = scene % 2 == 0;
                s.live_near = scene % 3 != 0;
                s.wear(&world.theme, scene, layout);
                s.hush(true, true, Some((f64::NAN, 1e300)));
                let mut sink = DisplayList::new();
                s.draw(&world, &pools, &mut sink, Colors::of(dark));
                s.draw_near(&world, &mut sink, Colors::of(dark), scene % 2 == 1);
                let _ = s.kept(&world, f64::NAN, -1e300);
                let _ = s.sample_layer(&world, 99, 99_999, 0.0);
                let _ = s.sample_sky(&world, usize::MAX, f64::NAN);
                let _ = s.sample_ground(&world, f64::INFINITY, i32::MIN, f64::NAN, -1.0);
                let _ = s.ridge_at(f64::NAN);
                let _ = s.tear(&world);
                let _ = s.disc(dark);
                let _ = s.motion_key(&world);
                let _ = s.strip_band(meowpuut_glyph::scape::Which::Sky);
                let _ = s.ground_geometry(&world.theme);
                assert!(sink.ops.len() < 5_000_000);
            }
        }
    }
}

#[test]
fn an_engine_driven_with_nonsense_keeps_going() {
    for (n, layout) in hostile_layouts().iter().enumerate() {
        let mut e = Engine::new(Pools::default());
        e.configure(true, 42, false, false, true);
        e.set_layout(layout);
        e.set_clock(404, i64::MIN);
        // a kept distance no one could type (once: the road is then walked to its furthest, a second's work)
        e.restore(if n == 0 { i64::MAX } else { 1 << 20 }, false);
        e.arrive();
        e.set_candidates(true);
        e.set_bar_label(Some((f64::NAN, -3.0)));
        e.candidates(7, &[1.0, f64::NAN, 3.0], f64::INFINITY);
        e.candidates(8, &[1.0], 0.0);
        for k in 0..40 {
            e.key([Key::Letter, Key::Delete, Key::Space, Key::Return, Key::Other][k % 5], f64::NAN, 1e300, k % 2 == 0, if k % 3 == 0 { "" } else { "喵" });
            e.committed(["claude", "404 bug", "晚安", "寿司", "\u{0}\u{FFFF}😺 \u{2028}", ""][k % 6], if n == 0 { i32::MAX } else { 3 }, k % 2 == 1, true, true);
            e.step();
        }
        e.hold_fx(Some("storm:6"));
        e.step();
        e.hold_fx(Some("burst:not a number"));
        e.step();
        e.hold_fx(Some("run"));
        e.step();
        let _ = e.front();
        let mut sink = DisplayList::new();
        let _ = e.draw_scene(&mut sink);
        e.draw_near(&mut sink, false);
        e.fore_hold = Some(f64::NAN);
        e.draw_near(&mut sink, true);
        let _ = e.land();
        e.configure(false, -3, true, true, false);
        let _ = e.draw_scene(&mut sink);
        e.restore(-9, true);
        e.force(Some(usize::MAX));
        e.prime(3);
        let _ = e.front();
        let _ = e.busy();
        e.forget();
    }
}

#[test]
fn the_clock_runs_through_the_end_of_its_range() {
    let mut e = Engine::new(Pools::default());
    e.configure(false, 3, false, false, false);
    e.set_layout(&support::shipped());
    e.world.tick = i32::MAX - 20;
    e.world.epoch = i32::MAX - 5;
    e.world.target = i32::MAX - 2;
    for _ in 0..60 {
        e.key(Key::Letter, 100.0, 200.0, false, "a");
        e.step();
        let mut sink = DisplayList::new();
        e.draw_scene(&mut sink);
        let _ = e.front();
    }
}

/// Decision 11 (FINAL.md §10): with the switch, no drawn glyph of any place at any level is one of `口日田回目円`;
/// without it (the parity default) the town's windows and the pixel type do draw some.
#[test]
fn the_settled_switch_takes_the_hanzi_out_of_every_drawn_frame() {
    let count = |hanzi: PixelHanzi| -> usize {
        let pools = Pools::new(hanzi);
        let mut found = 0;
        for scene in 0..ALL.len() {
            for level in 0..=3 {
                for (dark, deep) in [(false, false), (true, false), (false, true), (true, true)] {
                    let mut world = World::new(Theme { deep, ..Theme::new(dark, level) });
                    for pos in [0, 500, 4321] {
                        world.pos = f64::from(pos);
                        world.target = pos;
                        world.epoch = pos / 7;
                        let mut s = Scape::new();
                        s.wear(&world.theme, scene, &support::shipped());
                        let mut sink = DisplayList::new();
                        s.draw(&world, &pools, &mut sink, Colors::of(dark));
                        found += sink.ops.iter().filter(|op| matches!(op, DrawOp::Text { ch, .. } if SETTLED_HANZI.contains(ch))).count();
                    }
                }
            }
        }
        found
    };
    assert!(count(PixelHanzi::Kept) > 0, "the prototype's pools do draw them");
    assert_eq!(count(PixelHanzi::Removed), 0);
}

/// Leaving out what land drawn later hides only leaves instructions out: what remains is the full list's, in its order.
#[test]
fn culling_only_leaves_out() {
    let pools = Pools::default();
    for scene in 0..ALL.len() {
        for (level, dark, deep) in [(1, false, false), (2, true, false), (3, false, false), (2, false, true), (3, true, true)] {
            let mut world = World::new(Theme { deep, ..Theme::new(dark, level) });
            world.pos = 777.0;
            world.target = 777;
            let draw = |cull: bool| {
                let mut s = Scape::new();
                s.cull = cull;
                s.wear(&world.theme, scene, &support::shipped());
                s.hush(false, true, None);
                let mut sink = DisplayList::new();
                s.draw(&world, &pools, &mut sink, Colors::of(dark));
                sink.ops
            };
            let (full, culled) = (draw(false), draw(true));
            assert!(culled.len() <= full.len(), "place {scene}");
            let mut rest = full.iter();
            assert!(culled.iter().all(|op| rest.any(|o| o == op)), "place {scene} level {level}: culled is a subsequence of the full list");
        }
    }
}
