//! The host's platter above the keyboard (`LayoutState::platter_fade`): the deck's top corners go square and its top
//! fades into the platter, while the bar, the keys and the cats keep their full strength. One test: 字景's worlds are
//! one store per process.

use meowpuut_kdl::builder::{build_keyboard, LayoutState, ThemeSource};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::raster::rasterize_rgba;
use meowpuut_script::drawlist::FrameState;

const SCALE: f32 = 3.0;
const FADE: f32 = 14.0;

fn shot(skin: &str, fade: f32) -> (usize, Vec<u8>) {
    let mut l: LayoutState = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle capture"), false);
    idle_bar(&mut l);
    l.clock_ms = 4000.0;
    l.effects_tier = 2;
    l.platter_fade = fade;
    if skin == "glyph" {
        // 海, framed on the skyline, its horizon raised until the cats stand in the fade.
        l.glyph_scene = 2;
        l.glyph_horizon = 24.0;
    }
    let list = build_keyboard(ThemeSource::Builtin(skin), &l).expect("build");
    let (w, _, rgba) = rasterize_rgba(&list, &FrameState { clock_ms: 4000.0, ..FrameState::default() }, SCALE).expect("raster");
    (w as usize, rgba)
}

#[test]
fn the_deck_runs_into_the_platter_and_nothing_over_it_fades() {
    for skin in ["current", "classic", "centenary", "pixel", "glyph"] {
        let (w, plain) = shot(skin, 0.0);
        let (_, faded) = shot(skin, FADE);
        let h = plain.len() / 4 / w;
        let px = |img: &[u8], x: f32, y: f32| {
            let i = ((y * SCALE) as usize * w + (x * SCALE) as usize) * 4;
            [img[i], img[i + 1], img[i + 2], img[i + 3]]
        };
        let alpha = |img: &[u8], x: f32, y: f32| px(img, x, y)[3];

        // Square corners: just inside the left edge, under where a 27 pt corner turns.
        assert_eq!(alpha(&faded, 0.5, 16.0), 255, "{skin}: the deck's corner is square");
        // The top edge is all but gone, and the deck comes back whole by the fade's foot.
        let edge = 0.4 * w as f32 / SCALE;
        assert!(alpha(&faded, edge, 0.4) < 26, "{skin}: the top edge shows the platter ({})", alpha(&faded, edge, 0.4));
        assert!(alpha(&faded, edge, 4.0) < alpha(&faded, edge, 10.0), "{skin}: the fade grows down");
        assert_eq!(alpha(&faded, edge, FADE + 0.5), alpha(&plain, edge, FADE + 0.5), "{skin}: whole under the fade");

        // Under the fade, only the corners differ (the bar, the keys, what is in front: all as before).
        let foot = ((FADE + 0.5) * SCALE) as usize;
        let corner = (27.0 * SCALE) as usize;
        for y in foot..h {
            for x in 0..w {
                let in_corner = y < corner && (x < corner || x >= w - corner);
                let i = (y * w + x) * 4;
                assert!(in_corner || plain[i..i + 4] == faded[i..i + 4], "{skin}: ({x}, {y}) px changed under the fade");
            }
        }
        // Over the fade, a pixel is as before or thinner: nothing is added, and what stands in front is not thinned.
        let mut whole = 0;
        for y in 0..foot {
            for x in corner..w - corner {
                let i = (y * w + x) * 4;
                assert!(faded[i + 3] <= plain[i + 3], "{skin}: ({x}, {y}) px grew in the fade");
                if y < foot / 2 && plain[i + 3] == 255 && faded[i..i + 4] == plain[i..i + 4] {
                    whole += 1;
                }
            }
        }
        if skin == "glyph" || skin == "current" {
            assert!(whole > 50, "{skin}: the cats over the fade keep their full strength ({whole} px)");
        }
    }
}

/// Each built-in skin with and without the fade, over the iOS platter's grey, to `$MEOWPUUT_PLATTER_SHOTS`.
#[cfg(feature = "png-export")]
#[test]
#[ignore = "writes PNGs for review"]
fn shots() {
    use meowpuut_kdl::raster::encode_rgba_png;
    let dir = std::path::PathBuf::from(std::env::var("MEOWPUUT_PLATTER_SHOTS").expect("MEOWPUUT_PLATTER_SHOTS=<dir>"));
    std::fs::create_dir_all(&dir).expect("shot dir");
    // iOS's light keyboard platter (`HOST_PLATTER_LIGHT`), a 17 pt band of it above, as the host shows it.
    let (grey, band) = ([0xE3u8, 0xE4, 0xE8], (17.0 * SCALE) as usize);
    for skin in ["current", "classic", "centenary", "pixel", "glyph"] {
        for fade in [0.0, FADE] {
            let (w, rgba) = shot(skin, fade);
            let mut out = Vec::with_capacity(rgba.len() + band * w * 4);
            for _ in 0..band * w {
                out.extend_from_slice(&[grey[0], grey[1], grey[2], 255]);
            }
            for p in rgba.chunks_exact(4) {
                let a = u32::from(p[3]);
                // The raster is straight alpha.
                for c in 0..3 {
                    out.push(((u32::from(p[c]) * a + u32::from(grey[c]) * (255 - a)) / 255) as u8);
                }
                out.push(255);
            }
            let h = out.len() / 4 / w;
            std::fs::write(dir.join(format!("{skin}-{}.png", fade as u32)), encode_rgba_png(w as u32, h as u32, &out).expect("png")).expect("write");
        }
    }
}
