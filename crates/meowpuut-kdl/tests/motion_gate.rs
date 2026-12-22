#![cfg(feature = "motion-decode")]
//! The flicker gate watches the pictures of a `motionBg` (batch 10): what a mean over the frame hides, the pixels show.
//! The four fixtures are the decoder's (`common/motion_fixtures.rs`); the crop and the worst-case file are built here.

use meowpuut_kdl::builder::{compile_thm, ThmCompileError, ThmCompileOptions};
use meowpuut_script::fold::ParamOverrides;
use sha2::{Digest, Sha256};

#[path = "common/motion_fixtures.rs"]
mod motion_fixtures;

fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn hex(b: &[u8; 32]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

const BASE: &str = "@meow 8.0 for keyboard.theme

palette light {
  deck: #EFE6DE -> #E3D9D0 @ 180deg
  bar: #F4EEE8 ink #2B2520 / #7A7068
  pill: #3E6B68 -> #2E5250 text #FFFFFF
  keys: #F6F1EC util #E4DCD4 text #2B2520 border #CFC5BB accent #3E6B68
}
";

/// A gif whose frames are given pixel by pixel (`[r, g, b, a]`, only alpha 0 or 255), each shown `delay` hundredths of a
/// second; a frame replaces the one before it.
fn gif_px(w: u16, h: u16, frames: &[(Vec<[u8; 4]>, u16)]) -> Vec<u8> {
    let mut colours: Vec<[u8; 3]> = Vec::new();
    let mut index = |c: [u8; 4]| -> u8 {
        if c[3] == 0 {
            return 255;
        }
        let rgb = [c[0], c[1], c[2]];
        colours.iter().position(|&x| x == rgb).unwrap_or_else(|| {
            colours.push(rgb);
            colours.len() - 1
        }) as u8
    };
    let indexed: Vec<(Vec<u8>, u16)> = frames.iter().map(|(px, d)| (px.iter().map(|&c| index(c)).collect(), *d)).collect();
    let mut palette: Vec<u8> = colours.iter().flatten().copied().collect();
    palette.resize(256 * 3, 0);
    let mut out = Vec::new();
    {
        let mut enc = gif::Encoder::new(&mut out, w, h, &palette).expect("encoder");
        for (buffer, delay) in indexed {
            let f = gif::Frame { width: w, height: h, delay, transparent: Some(255), dispose: gif::DisposalMethod::Background, buffer: std::borrow::Cow::Owned(buffer), ..gif::Frame::default() };
            enc.write_frame(&f).expect("frame");
        }
    }
    out
}


fn theme_px(file: &[u8], w: u16, h: u16) -> String {
    format!("{BASE}surface {{\n  motionBg: img:{} gif scrim 0% rest 0 fps 2 delta 0% px {w} {h}\n}}\n", hex(&sha(file)))
}

fn compile_px(file: &[u8], w: u16, h: u16) -> Result<meowpuut_kdl::builder::CompiledThm, ThmCompileError> {
    let opts = ThmCompileOptions { motion_bg_files: vec![(sha(file), file.to_vec())], ..ThmCompileOptions::default() };
    compile_thm(&theme_px(file, w, h), &ParamOverrides::default(), opts)
}

fn flicker(r: Result<meowpuut_kdl::builder::CompiledThm, ThmCompileError>) -> bool {
    matches!(&r, Err(ThmCompileError::Gate(g)) if g.code == meowpuut_script::Code::EFlk001)
}

#[test]
fn a_checkerboard_and_its_inverse_strobe_though_the_mean_never_moves() {
    assert!(flicker(compile_px(&motion_fixtures::checkerboard_pair(), 32, 32)), "16 Hz over the whole picture");
}

#[test]
fn a_frame_that_is_black_one_beat_and_transparent_the_next_flashes_over_a_light_deck() {
    assert!(flicker(compile_px(&motion_fixtures::black_and_transparent(), 16, 16)));
}

#[test]
fn red_and_a_grey_of_the_same_brightness_flash_red() {
    assert!(flicker(compile_px(&motion_fixtures::red_and_grey(), 16, 16)));
}

#[test]
fn a_tenth_of_the_picture_is_under_the_area_of_a_general_flash() {
    // the fixture's 48 px stripe is 10 % of the file; the box crops the file's height, not the stripe's width
    assert!(!flicker(compile_px(&motion_fixtures::centre_stripe_480(), 480, 480)));
}

#[test]
fn a_stripe_in_the_middle_of_a_wide_file_is_judged_after_the_crop_into_the_box() {
    // 8 % of the file's picture, but a phone box shows only the middle third of a file this wide: the stripe is about a quarter of it
    let (w, h) = (480u16, 120u16);
    let frame = |on: bool| -> Vec<[u8; 4]> { (0..usize::from(w) * usize::from(h)).map(|i| if (220..260).contains(&(i % usize::from(w))) && on { [255; 4] } else { [0, 0, 0, 255] }).collect() };
    let file = gif_px(w, h, &[(frame(false), 10), (frame(true), 10)]);
    assert!(flicker(compile_px(&file, w, h)));
    // the same stripe thin enough to stay under the share after the crop is let through
    let thin = |on: bool| -> Vec<[u8; 4]> { (0..usize::from(w) * usize::from(h)).map(|i| if (238..242).contains(&(i % usize::from(w))) && on { [255; 4] } else { [0, 0, 0, 255] }).collect() };
    let file = gif_px(w, h, &[(thin(false), 10), (thin(true), 10)]);
    let r = compile_px(&file, w, h);
    assert!(!flicker(r), "a thin stripe is not a flash over a general flash's area");
}

/// The worst a stranger's file can ask: the most frames the decoder lets 480 x 300 have (110), every pixel different from frame to frame. The compile
/// either judges it or refuses it with the budget code, and does not take long about it.
#[test]
fn the_longest_biggest_file_is_judged_or_refused_within_a_bounded_time() {
    let (w, h) = (480u16, 300u16);
    let frames: Vec<(Vec<[u8; 4]>, u16)> = (0..70usize)
        .map(|f| ((0..usize::from(w) * usize::from(h)).map(|i| { let v = ((i * 7 + f * 31) % 200) as u8; [v, v, v, 255] }).collect(), 50))
        .collect();
    let file = gif_px(w, h, &frames);
    let t = std::time::Instant::now();
    let r = compile_px(&file, w, h);
    eprintln!("WORST CASE {:?}: {:?}", t.elapsed(), r.as_ref().map(|c| c.bytes.len()).map_err(|e| format!("{e:?}")));
    assert!(t.elapsed().as_secs() < 120, "{:?}", t.elapsed());
}

/// What the keyboard spends on its own replays never costs the file its watching. 白日夢核 with a 480 x 300, 36-frame
/// background was refused (`E-BUD-001`): its scene took 300 M of the 320 M units for a finer picture, and the file needs 41 M.
#[test]
fn a_large_file_over_a_busy_theme_is_judged() {
    let (w, h) = (480u16, 300u16);
    let file = gif_px(w, h, &(0..36u8).map(|f| (vec![[120 + f / 2, 140, 160, 255]; usize::from(w) * usize::from(h)], 10)).collect::<Vec<_>>());
    let pool = include_str!("../../meowpuut-theme-import/tests/rebind_corpus/daydream_pool.ios.meow");
    let source = pool.replacen("surface {\n", &format!("surface {{\n  motionBg: img:{} gif scrim 25% px {w} {h}\n", hex(&sha(&file))), 1);
    assert_ne!(source, pool);
    let opts = ThmCompileOptions { motion_bg_files: vec![(sha(&file), file)], ..ThmCompileOptions::default() };
    compile_thm(&source, &ParamOverrides::default(), opts).expect("the theme and its background fit one budget");
}
