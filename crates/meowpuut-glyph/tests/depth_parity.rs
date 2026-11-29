//! 縱深 (depth) against the Android engine itself. The reference (`tests/data/glyph-depth-parity.json`) was written by
//! `tests/kotlin/DepthHarness.kt`, compiled with the Android glyph model files alone (no Gradle, no Android SDK) by the
//! Kotlin compiler in the local Gradle cache:
//!
//! ```text
//! java -cp <kotlin-compiler-embeddable 2.2.10 and its jars> org.jetbrains.kotlin.cli.jvm.K2JVMCompiler -no-stdlib \
//!     -classpath kotlin-stdlib-2.2.10.jar -jvm-target 21 -d out <the 19 Android-free ime/glyph/*.kt> DepthHarness.kt
//! java -cp out:kotlin-stdlib-2.2.10.jar com.krysta1ll.meowpuut.android.ime.glyph.DepthHarnessKt glyph-depth-parity.json
//! ```
//!
//! It holds, for the twelve places in light and dark at levels 1 to 3 and two places along the road: every layer pass of
//! the whole deep picture (and, at levels 1 and 2, the picture with the land laid in strips the way Android lays it, and
//! once more with what passes in front held in view), summed between `LayerEnd`s; the samplers with depth (per layer, the sky, the ground, the fine ground's rows); and a deep
//! engine driven through keys, feet coming down and ticks. Tolerances are the first parity files' own.

mod support;

use meowpuut_glyph::engine::Key;
use meowpuut_glyph::sink::DrawOp;
use meowpuut_glyph::{Colors, DisplayList, Engine, Pools, Scape, Theme, World};
use serde_json::Value;
use support::{arr, b, f, i, near, reference, shipped};

fn world(dark: bool, level: i32, pos: i32) -> World {
    let mut w = World::new(Theme { deep: true, ..Theme::new(dark, level) });
    w.target = pos;
    w.pos = f64::from(pos);
    w.epoch = 4 + pos % 13;
    w.tick = 100;
    w
}

/// Java's `Math.round`.
fn jround(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

/// The same sums as the harness, one array per layer pass.
fn segments(ops: &[DrawOp]) -> Vec<[f64; 16]> {
    let mut out = Vec::new();
    let mut s = [0.0f64; 16];
    for op in ops {
        match *op {
            DrawOp::Rect { x, y, w, h, color } => {
                s[0] += 1.0;
                s[3] += w * h;
                s[4] += (i64::from(color) % 1_000_003) as f64;
                s[5] += (jround(x * 10.0) % 997) as f64;
                s[6] += (jround(y * 10.0) % 991) as f64;
            }
            DrawOp::Text { ch, cx, cy, size, mono, color, weight } => {
                s[1] += 1.0;
                s[7] += f64::from(u32::from(ch) % 1009);
                s[8] += (jround(cx * 10.0) % 997) as f64;
                s[9] += (jround(cy * 10.0) % 991) as f64;
                s[10] += (i64::from(color) % 1_000_003) as f64;
                s[11] += f64::from(size);
                s[12] += f64::from(weight);
                s[13] += f64::from(u8::from(mono));
            }
            DrawOp::Erase { x, y, .. } => {
                s[2] += 1.0;
                s[14] += x;
                s[15] += y;
            }
            DrawOp::LayerEnd => {
                out.push(s);
                s = [0.0; 16];
            }
        }
    }
    out.push(s);
    out
}

const NAMES: [&str; 16] = ["blocks", "glyphs", "erased", "area", "block colours", "block x", "block y", "glyph choice", "glyph x", "glyph y", "glyph colours", "glyph sizes", "glyph weights", "mono", "erased x", "erased y"];

/// The first parity files' tolerances for each sum (glyphs as the arrival's; positions and choices 1% plus a little).
fn tolerance(k: usize, v: f64) -> f64 {
    match k {
        0 | 1 => 2.0 + 0.004 * v,
        2 => 3.0 + 0.004 * v,
        3 => 0.006 * v + 30.0,
        4..=10 | 14 | 15 => 0.01 * v.abs() + 60.0,
        _ => 0.01 * v + 2.0,
    }
}

#[test]
fn every_layer_pass_of_the_deep_picture_is_androids() {
    let r = reference("glyph-depth-parity.json");
    let pools = Pools::default();
    let (mut frames, mut passes, mut exact) = (0, 0, 0);
    let mut worst = (0.0f64, String::new());
    for e in arr(&r, "frames") {
        let (scene, dark, level, pos, strips) = (i(e, "sc") as usize, b(e, "dark"), i(e, "level") as i32, i(e, "pos") as i32, b(e, "strips"));
        let at = format!("place {scene} dark {dark} level {level} pos {pos} strips {strips}");
        let mut w = world(dark, level, pos);
        let mut s = Scape::new();
        s.strips = strips;
        s.live_near = false; // (the harness draws the near corner into the picture, as GlyphScape does by itself)
        s.fore_fix = e.get("fore").and_then(Value::as_f64); // what passes, held in view
        s.wear(&w.theme, scene, &shipped());
        w.gain = s.walk_gain();
        s.hush(false, true, None);
        let mut list = DisplayList::new();
        s.draw(&w, &pools, &mut list, Colors::of(dark));
        let mine = segments(&list.ops);
        let want: Vec<Vec<f64>> = arr(e, "segs").iter().map(|g| g.as_array().expect("a pass").iter().map(|v| v.as_f64().expect("a number")).collect()).collect();
        assert_eq!(want.len(), mine.len(), "{at}: layer passes");
        for (p, (a, m)) in want.iter().zip(&mine).enumerate() {
            passes += 1;
            if a.iter().zip(m.iter()).all(|(x, y)| x == y) {
                exact += 1;
            }
            for k in 0..16 {
                let tol = tolerance(k, a[k]);
                let d = (a[k] - m[k]).abs();
                if d / tol > worst.0 {
                    worst = (d / tol, format!("{at} pass {p} {}: android {} rust {}", NAMES[k], a[k], m[k]));
                }
                near(&format!("{at} pass {p} {}", NAMES[k]), a[k], m[k], tol);
            }
        }
        frames += 1;
    }
    eprintln!("depth parity: {frames} frames, {passes} layer passes, {exact} exactly equal; worst {:.4} of tolerance ({})", worst.0, worst.1);
    assert_eq!(frames, 264);
}

#[test]
fn the_samplers_with_depth_are_androids() {
    let r = reference("glyph-depth-parity.json");
    let mut layers = 0;
    let mut largest = 0.0f64;
    let mut near = |what: &str, a: f64, b: f64, tol: f64| {
        largest = largest.max((a - b).abs());
        near(what, a, b, tol);
    };
    for e in arr(&r, "samplers") {
        let (scene, dark, level, pos) = (i(e, "sc") as usize, b(e, "dark"), i(e, "level") as i32, i(e, "pos") as i32);
        let at = format!("place {scene} dark {dark} level {level} pos {pos}");
        let want = &e["s"];
        let mut w = world(dark, level, pos);
        let mut s = Scape::new();
        s.wear(&w.theme, scene, &shipped());
        w.gain = s.walk_gain();
        s.prepare(&w);
        near(&format!("{at} gain"), f(want, "gain"), w.gain, 1e-12);
        assert_eq!(want["motionKey"].as_i64(), Some(s.motion_key(&w)), "{at} motion key");
        near(&format!("{at} groundY"), f(want, "groundY"), s.ground_top(), 1e-9);
        let ls = arr(want, "layers");
        assert_eq!(ls.len(), s.layers().len(), "{at} layers");
        for (k, l) in ls.iter().enumerate() {
            layers += 1;
            let mine = &s.layers()[k];
            let wh = format!("{at} layer {k}");
            assert_eq!(i(l, "n") as usize, mine.n, "{wh} n");
            assert_eq!(i(l, "cell") as i32, mine.cell, "{wh} cell");
            assert_eq!(i(l, "m") as i32, mine.m, "{wh} m");
            assert_eq!(f(l, "sub"), mine.sub, "{wh} sub");
            assert_eq!(f(l, "air"), mine.air, "{wh} air");
            assert_eq!(i(l, "offI") as i32, mine.off_i, "{wh} offI");
            near(&format!("{wh} minY"), f(l, "minY"), mine.min_y, 1e-6);
            let (mut cnt, mut neg, mut sum, mut wsum) = (0i64, 0i64, 0.0, 0.0);
            for bi in (0..mine.n).step_by(3) {
                for py in (-18..298).step_by(12) {
                    let d = s.sample_layer(&w, k, bi, f64::from(py));
                    cnt += 1;
                    if d < 0.0 {
                        neg += 1;
                    } else {
                        sum += d;
                        wsum += d * f64::from((bi as i32 * 7 + py).rem_euclid(13) + 1);
                    }
                }
            }
            let rsum: f64 = mine.ridge.iter().map(|&x| f64::from(x)).sum();
            assert_eq!(i(l, "cnt"), cnt, "{wh} cnt");
            near(&format!("{wh} ridge"), f(l, "rsum"), rsum, 1e-6 + 1e-9 * f(l, "rsum").abs());
            near(&format!("{wh} neg"), i(l, "neg") as f64, neg as f64, 3.0);
            near(&format!("{wh} sum"), f(l, "sum"), sum, 0.002 * f(l, "sum").abs() + 0.01);
            near(&format!("{wh} wsum"), f(l, "wsum"), wsum, 0.002 * f(l, "wsum").abs() + 0.01);
        }
        let sky = &want["sky"];
        assert_eq!(i(sky, "n") as usize, s.sky_layer().n, "{at} sky n");
        assert_eq!(i(sky, "offI") as i32, s.sky_offset(), "{at} sky offI");
        let (mut sum, mut wsum) = (0.0, 0.0);
        for bi in (0..s.sky_layer().n).step_by(3) {
            for py in (-18..298).step_by(12) {
                let d = s.sample_sky(&w, bi, f64::from(py));
                sum += d;
                wsum += d * f64::from((bi as i32 * 7 + py).rem_euclid(13) + 1);
            }
        }
        near(&format!("{at} sky sum"), f(sky, "sum"), sum, 0.002 * f(sky, "sum").abs() + 0.01);
        near(&format!("{at} sky wsum"), f(sky, "wsum"), wsum, 0.002 * f(sky, "wsum").abs() + 0.01);
        if let Some(g) = want.get("ground") {
            let (mut gs, mut gw) = (0.0, 0.0);
            for ux in (-300..=300).step_by(25) {
                for row in 0..30 {
                    let d = s.sample_ground(&w, f64::from(ux), row, f64::from(row) / 30.0, f64::from(ux) + 200.0).expect("a ground");
                    gs += d;
                    gw += d * f64::from((row * 7 + ux).rem_euclid(13) + 1);
                }
            }
            near(&format!("{at} ground sum"), f(g, "sum"), gs, 0.002 * f(g, "sum").abs() + 0.01);
            near(&format!("{at} ground wsum"), f(g, "wsum"), gw, 0.002 * f(g, "wsum").abs() + 0.01);
        }
        match (want.get("geo"), s.ground_geometry(&w.theme)) {
            (Some(g), Some(geo)) => {
                assert_eq!((i(g, "cell") as i32, i(g, "m") as i32, i(g, "rows") as i32, i(g, "cols") as i32), (geo.cell, geo.m, geo.rows, geo.cols), "{at} ground rows");
                assert_eq!(i(g, "rowAt"), geo.row_at.iter().map(|&x| i64::from(x)).sum::<i64>(), "{at} ground pattern rows");
                assert_eq!(i(g, "rowAtN") as usize, geo.row_at.len(), "{at} ground pattern rows");
            }
            (None, None) => {}
            (g, mine) => panic!("{at}: ground geometry {g:?} against {mine:?}"),
        }
    }
    eprintln!("depth samplers: {layers} layers; largest difference from Android {largest:e}");
    assert_eq!(layers, 444);
}

#[test]
fn a_deep_engine_answers_as_androids_tick_for_tick() {
    let r = reference("glyph-depth-parity.json");
    let mut ticks = 0;
    for tr in arr(&r, "traces") {
        let (scene, level) = (i(tr, "sc") as usize, i(tr, "level") as i32);
        let mut e = Engine::new(Pools::default());
        e.configure(false, level, false, false, false);
        e.set_layout(&shipped());
        e.force(Some(scene));
        e.prime(3);
        for (t, want) in arr(tr, "ticks").iter().enumerate() {
            let at = format!("place {scene} level {level} tick {t}");
            if t % 5 == 0 && t < 60 {
                e.key(Key::Letter, 100.0, 200.0, false, "a");
            }
            let landed = if t % 5 == 2 && t < 60 { i64::from(e.land()) } else { -1 };
            let stepped = e.step();
            let front = e.front();
            assert_eq!(i(want, "land"), landed, "{at} land");
            assert_eq!(want["step"].as_bool(), Some(stepped), "{at} step");
            assert_eq!(want["busy"].as_bool(), Some(e.busy()), "{at} busy");
            assert_eq!(f(want, "pos"), e.world.pos, "{at} pos");
            assert_eq!(i(want, "target") as i32, e.world.target, "{at} target");
            assert_eq!(i(want, "epoch") as i32, e.world.epoch, "{at} epoch");
            assert_eq!(f(want, "coast"), e.world.coast, "{at} coast");
            assert_eq!(want["key"].as_i64(), Some(e.scape.motion_key(&e.world)), "{at} motion key");
            let cats: Vec<String> = front.cats.iter().map(|c| format!("{}/{}/{}/{}/{}/{}", c.pose, c.face, c.x, c.feet_y, c.hop_y, c.night)).collect();
            let want_cats: Vec<String> = arr(want, "cats").iter().map(|v| v.as_str().unwrap_or("").to_owned()).collect();
            assert_eq!(want_cats, cats, "{at} cats");
            ticks += 1;
        }
    }
    assert_eq!(ticks, 8 * 120);
}
