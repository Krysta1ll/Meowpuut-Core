//! The land, scene by scene, against the browser prototype (Kotlin `GlyphPrototypeParityTest`).
//!
//! The reference (`tests/data/glyph-parity.json`) was written by running the prototype's own samplers over a
//! grid of the keyboard in four settings (level, place along the road, appearance, turn of the type): for each
//! layer the ridge it lies on, how many blocks it answers "not here", and sums of what it answers. The same grid
//! is sampled here, with the same tolerances.

mod support;

use meowpuut_glyph::{Pools, Scape, Theme, World};
use support::{arr, b, f, i, near, prototype, reference};

fn close(what: &str, expected: f64, actual: f64) {
    near(what, expected, actual, 0.002 * expected.abs() + 0.01);
}

#[test]
fn every_layer_of_every_scene_matches() {
    let reference = reference("glyph-parity.json");
    let layout = prototype();
    let _pools = Pools::default();
    let (mut configs, mut scenes, mut layers) = (0, 0, 0);
    for config in reference.as_array().expect("a list of settings") {
        configs += 1;
        let tag = format!("level {} pos {} dark {}", i(config, "level"), i(config, "pos"), b(config, "dark"));
        let theme = Theme::flat(b(config, "dark"), i(config, "level") as i32);
        let mut world = World::new(theme);
        world.target = i(config, "pos") as i32;
        world.pos = f64::from(world.target);
        world.epoch = i(config, "epoch") as i32;
        world.tick = 100;
        for expected in arr(config, "scenes") {
            scenes += 1;
            let scene = i(expected, "sc") as usize;
            let at = format!("{tag} scene {scene}");
            let mut scape = Scape::new();
            scape.wear(&world.theme, scene, &layout);
            scape.prepare(&world);
            near(&format!("{at} groundY"), f(expected, "groundY"), scape.ground_top(), 1e-9);
            let (disc_x, disc_y) = scape.disc_place();
            if expected["discX"].is_null() {
                assert_eq!(disc_x, None, "{at} disc");
            } else {
                near(&format!("{at} discX"), f(expected, "discX"), disc_x.expect("a disc"), 1e-6);
                // The prototype lets a disc hang over the top of the picture; here it is kept inside.
                if f(expected, "discY") >= 0.0 {
                    near(&format!("{at} discY"), f(expected, "discY"), disc_y, 1e-3);
                }
            }
            let want = arr(expected, "layers");
            assert_eq!(want.len(), scape.layers().len(), "{at} layer count");
            for (k, l) in want.iter().enumerate() {
                layers += 1;
                let mine = &scape.layers()[k];
                let w = format!("{at} layer {k}");
                assert_eq!(i(l, "n") as usize, mine.n, "{w} n");
                assert_eq!(i(l, "cell") as i32, mine.cell, "{w} cell");
                assert_eq!(i(l, "offI") as i32, mine.off_i, "{w} offI");
                let (mut cnt, mut neg, mut sum, mut wsum) = (0i64, 0i64, 0.0f64, 0.0f64);
                for bi in (0..mine.n).step_by(3) {
                    for py in (6..298).step_by(12) {
                        let d = scape.sample_layer(&world, k, bi, f64::from(py));
                        cnt += 1;
                        if d < 0.0 {
                            neg += 1;
                        } else {
                            sum += d;
                            wsum += d * f64::from(((bi as i32 * 7 + py) % 13) + 1);
                        }
                    }
                }
                let rsum: f64 = mine.ridge.iter().map(|&r| f64::from(r)).sum();
                assert_eq!(i(l, "cnt"), cnt, "{w} cnt");
                near(&format!("{w} ridge"), f(l, "rsum"), rsum, 1e-6 + 1e-9 * f(l, "rsum"));
                near(&format!("{w} neg"), i(l, "neg") as f64, neg as f64, 3.0);
                close(&format!("{w} sum"), f(l, "sum"), sum);
                close(&format!("{w} wsum"), f(l, "wsum"), wsum);
            }
            let sky = &expected["sky"];
            assert_eq!(i(sky, "offI") as i32, scape.sky_offset(), "{at} sky offI");
            let (mut sum, mut wsum) = (0.0, 0.0);
            for bi in (0..scape.sky_layer().n).step_by(3) {
                for py in (6..298).step_by(12) {
                    let d = scape.sample_sky(&world, bi, f64::from(py));
                    sum += d;
                    wsum += d * f64::from(((bi as i32 * 7 + py) % 13) + 1);
                }
            }
            close(&format!("{at} sky sum"), f(sky, "sum"), sum);
            close(&format!("{at} sky wsum"), f(sky, "wsum"), wsum);
            if let Some(g) = expected.get("ground") {
                let (mut gs, mut gw) = (0.0, 0.0);
                for ux in (-300..=300).step_by(25) {
                    for row in 0..30 {
                        let d = scape
                            .sample_ground(&world, f64::from(ux), row, f64::from(row) / 30.0, f64::from(ux) + 200.0)
                            .unwrap_or_else(|| panic!("{at}: a ground"));
                        gs += d;
                        gw += d * f64::from((row * 7 + ux).rem_euclid(13) + 1);
                    }
                }
                close(&format!("{at} ground sum"), f(g, "sum"), gs);
                close(&format!("{at} ground wsum"), f(g, "wsum"), gw);
            }
        }
    }
    assert_eq!((configs, scenes, layers), (4, 24, 64), "the whole reference was compared");
}
