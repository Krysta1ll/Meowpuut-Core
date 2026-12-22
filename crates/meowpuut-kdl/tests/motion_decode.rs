#![cfg(feature = "motion-decode")]
//! `motionBg` read at compile time (feature `motion-decode`): the frames' own delays and luminance reach the flicker gate,
//! the rest frame becomes a still image, and a stranger's bytes are refused, never trusted and never a panic.

use std::ops::ControlFlow;

use meowpuut_kdl::builder::motion_decode::{decode_motion, decode_motion_frames, still_asset, MotionDecodeError, MAX_FRAMES, MIN_DELAY_MS};
use meowpuut_kdl::builder::{build_keyboard_thm, compile_thm, LayoutState, ThmCompileError, ThmCompileOptions};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::thm;
use meowpuut_script::fold::ParamOverrides;
use meowpuut_script::drawlist::{OpIter, OP_IMAGE_DEF};
use sha2::{Digest, Sha256};

#[path = "common/motion_fixtures.rs"]
mod motion_fixtures;

fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn hex(b: &[u8; 32]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A gif of `w` x `h` whose frames are each one grey level (0..=255) shown for `delay_cs` hundredths of a second.
fn gif(w: u16, h: u16, frames: &[(u8, u16)]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let palette: Vec<u8> = (0..=255u8).flat_map(|g| [g, g, g]).collect();
        let mut enc = gif::Encoder::new(&mut out, w, h, &palette).expect("encoder");
        for &(grey, delay) in frames {
            let f = gif::Frame { width: w, height: h, delay, buffer: std::borrow::Cow::Owned(vec![grey; usize::from(w) * usize::from(h)]), ..gif::Frame::default() };
            enc.write_frame(&f).expect("frame");
        }
    }
    out
}

/// An animated webp of lossless frames, put together from the static lossless webps the encoder writes.
fn webp(w: u32, h: u32, frames: &[(u8, u32)]) -> Vec<u8> {
    webp_rgba(w, h, true, &frames.iter().map(|&(grey, delay)| ([grey, grey, grey, 255], delay)).collect::<Vec<_>>())
}

/// The same, from `(pixel, delay)` frames and with the `VP8X` alpha flag as given: frames are written over the canvas (no
/// blending), so a transparent frame is transparent.
fn webp_rgba(w: u32, h: u32, alpha_flag: bool, frames: &[([u8; 4], u32)]) -> Vec<u8> {
    let mut anmf = Vec::new();
    for &(pixel, delay) in frames {
        let rgba = pixel.repeat((w * h) as usize);
        let mut still = Vec::new();
        image_webp::WebPEncoder::new(&mut still).encode(&rgba, w, h, image_webp::ColorType::Rgba8).expect("static webp");
        // the `VP8L` chunk of the file: RIFF header (12) then chunks
        let (mut at, mut vp8l) = (12, None);
        while at + 8 <= still.len() {
            let size = u32::from_le_bytes(still[at + 4..at + 8].try_into().unwrap()) as usize;
            if &still[at..at + 4] == b"VP8L" {
                vp8l = Some(still[at..at + 8 + size + (size & 1)].to_vec());
            }
            at += 8 + size + (size & 1);
        }
        let mut body = Vec::new();
        body.extend_from_slice(&[0, 0, 0, 0, 0, 0]); // x, y (24 bit, in units of 2)
        body.extend_from_slice(&(w - 1).to_le_bytes()[..3]);
        body.extend_from_slice(&(h - 1).to_le_bytes()[..3]);
        body.extend_from_slice(&delay.to_le_bytes()[..3]);
        body.push(0b10); // do not blend
        body.extend_from_slice(&vp8l.expect("a VP8L chunk"));
        anmf.extend_from_slice(b"ANMF");
        anmf.extend_from_slice(&(body.len() as u32).to_le_bytes());
        anmf.extend_from_slice(&body);
    }
    let mut vp8x = vec![if alpha_flag { 0x12 } else { 0x02 }, 0, 0, 0];
    vp8x.extend_from_slice(&(w - 1).to_le_bytes()[..3]);
    vp8x.extend_from_slice(&(h - 1).to_le_bytes()[..3]);
    let mut chunks = Vec::new();
    chunks.extend_from_slice(b"VP8X");
    chunks.extend_from_slice(&10u32.to_le_bytes());
    chunks.extend_from_slice(&vp8x);
    chunks.extend_from_slice(b"ANIM");
    chunks.extend_from_slice(&6u32.to_le_bytes());
    chunks.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
    chunks.extend_from_slice(&anmf);
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(4 + chunks.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(&chunks);
    out
}

#[test]
fn a_gif_gives_its_frames_and_its_rest_still() {
    let bytes = gif(16, 10, &[(0, 10), (255, 10), (0, 10)]);
    let d = decode_motion(&bytes, sha(&bytes), (16, 10), 1).expect("decodes");
    assert_eq!(d.measure.frames.len(), 3);
    assert_eq!(d.measure.frames[0].delay_ms, 100.0);
    assert!(d.measure.frames[1].luminance > 0.99 && d.measure.frames[0].luminance < 0.01);
    assert!(d.rest_rgba.chunks_exact(4).all(|p| p == [255, 255, 255, 255]), "the rest frame is the white one");
    let (id, png) = still_asset(d.width, d.height, &d.rest_rgba).expect("png");
    assert_eq!(id, meowpuut_script::host::pixel_id(16, 10, &d.rest_rgba));
    assert_eq!(&png[1..4], b"PNG");
}

#[test]
fn an_animated_webp_gives_the_same() {
    let bytes = webp(16, 10, &[(0, 80), (255, 80)]);
    let d = decode_motion(&bytes, sha(&bytes), (16, 10), 1).expect("decodes");
    assert_eq!(d.measure.frames.len(), 2);
    assert_eq!(d.measure.frames[1].delay_ms, 80.0);
    assert!(d.measure.frames[1].luminance > 0.99);
    assert!(d.rest_rgba.chunks_exact(4).all(|p| p[0] == 255));
}

#[test]
fn a_strangers_bytes_are_refused_not_trusted() {
    let good = gif(16, 10, &[(0, 10), (255, 10)]);
    let ok = |bytes: &[u8], declared, rest| decode_motion(bytes, sha(bytes), declared, rest);
    assert!(matches!(decode_motion(&good, [0; 32], (16, 10), 0), Err(MotionDecodeError::HashMismatch)));
    assert!(matches!(ok(b"not an animation at all", (16, 10), 0), Err(MotionDecodeError::NotAnAnimation)));
    assert!(matches!(ok(&good, (16, 11), 0), Err(MotionDecodeError::Size { .. })), "the file is not the px the theme declares");
    assert!(matches!(ok(&good, (16, 10), 5), Err(MotionDecodeError::RestFrame { wanted: 5, frames: 2 })));
    let big = gif(481, 10, &[(0, 10)]);
    assert!(matches!(ok(&big, (481, 10), 0), Err(MotionDecodeError::Size { .. })), "past 480 px");
    assert!(matches!(ok(&vec![0u8; 9 * 1024 * 1024], (16, 10), 0), Err(MotionDecodeError::TooLarge(_))));
    let many = gif(2, 2, &vec![(0, 10); MAX_FRAMES + 1]);
    assert!(matches!(ok(&many, (2, 2), 0), Err(MotionDecodeError::TooManyFrames)));
    // truncated, and every byte of the header and the first frame changed: an error or a decode, never a panic
    for cut in [0, 3, 6, 10, 20, good.len() - 1] {
        let _ = ok(&good[..cut], (16, 10), 0);
    }
    for at in 0..good.len().min(80) {
        for v in [0u8, 0xFF, 0x80] {
            let mut b = good.clone();
            b[at] = v;
            let _ = ok(&b, (16, 10), 0);
        }
    }
    let w = webp(16, 10, &[(0, 80), (255, 80)]);
    for at in 0..w.len().min(120) {
        let mut b = w.clone();
        b[at] ^= 0xFF;
        let _ = ok(&b, (16, 10), 0);
    }
}

const BASE: &str = "@meow 8.0 for keyboard.theme

palette light {
  deck: #EFE6DE -> #E3D9D0 @ 180deg
  bar: #F4EEE8 ink #2B2520 / #7A7068
  pill: #3E6B68 -> #2E5250 text #FFFFFF
  keys: #F6F1EC util #E4DCD4 text #2B2520 border #CFC5BB accent #3E6B68
}
";

fn theme(file: &[u8]) -> String {
    // the theme says "2 fps, 0 %" whatever the file does
    format!("{BASE}surface {{\n  motionBg: img:{} gif scrim 30% rest 1 fps 2 delta 0% px 16 10\n}}\n", hex(&sha(file)))
}

fn phone(reduce_motion: bool) -> LayoutState {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle capture"), false);
    idle_bar(&mut l);
    l.reduce_motion = reduce_motion;
    l.effects_tier = 2;
    l
}

fn compile(file: &[u8]) -> Result<meowpuut_kdl::builder::CompiledThm, ThmCompileError> {
    let opts = ThmCompileOptions { motion_bg_files: vec![(sha(file), file.to_vec())], ..ThmCompileOptions::default() };
    compile_thm(&theme(file), &ParamOverrides::default(), opts)
}

#[test]
fn the_gate_reads_the_file_and_the_rest_frame_becomes_the_still_a_held_theme_draws() {
    // a 10 Hz black/white strobe that the theme declares as "2 fps, 0 %": refused
    let strobe = gif(16, 10, &[(0, 5), (255, 5)]);
    assert!(matches!(compile(&strobe), Err(ThmCompileError::Gate(_))));
    // a gentle one: compiles, and the compile made the rest frame (frame 1, light grey) a still of its own
    let gentle = gif(16, 10, &[(40, 50), (200, 50)]);
    let c = compile(&gentle).expect("compiles");
    assert_eq!(c.stills.len(), 1);
    let t = thm::open(&c.bytes).expect("opens");
    let kinds = |l: &LayoutState| {
        let mdl = build_keyboard_thm(&t, l).expect("builds").mdl;
        let (_, it) = OpIter::new_checked(&mdl, 1 << 20, u16::MAX).expect("valid");
        it.filter(|o| o.opcode == OP_IMAGE_DEF).map(|o| (u16::from_le_bytes([o.payload[6], o.payload[7]]), o.payload[8..40].to_vec())).collect::<Vec<_>>()
    };
    let playing = kinds(&phone(false));
    assert_eq!(playing.len(), 1);
    assert_eq!(playing[0].0, 1, "the stream, kind 1");
    assert_eq!(playing[0].1, sha(&gentle), "named by the asset's own hash");
    let held = kinds(&phone(true));
    assert_eq!(held.len(), 1);
    assert_eq!((held[0].0, held[0].1.as_slice()), (0, &c.stills[0].0[..]), "a plain still image of the rest frame");
    // a file that is not the one the id names, and a source without the file, never compile
    let other = gif(16, 10, &[(1, 50), (2, 50)]);
    let opts = ThmCompileOptions { motion_bg_files: vec![(sha(&gentle), other)], ..ThmCompileOptions::default() };
    assert!(matches!(compile_thm(&theme(&gentle), &ParamOverrides::default(), opts), Err(ThmCompileError::MotionBg(_))));
    assert!(matches!(compile_thm(&theme(&gentle), &ParamOverrides::default(), ThmCompileOptions::default()), Err(ThmCompileError::Gate(_))));
}

// --- batch 10: the frames a flicker analyser is given ---

fn frames_of(bytes: &[u8], declared: (u16, u16)) -> (Vec<(f32, f32, Vec<u8>)>, meowpuut_kdl::builder::motion_decode::MotionInfo) {
    let mut frames = Vec::new();
    let info = decode_motion_frames(bytes, sha(bytes), declared, |f| {
        assert_eq!((f.width, f.height), declared, "the whole canvas, at the file's own size");
        assert_eq!(f.rgba.len(), usize::from(f.width) * usize::from(f.height) * 4);
        frames.push((f.start_ms, f.delay_ms, f.rgba.to_vec()));
        ControlFlow::Continue(())
    })
    .expect("decodes");
    (frames, info)
}

fn px(rgba: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    rgba[(y * w + x) * 4..(y * w + x) * 4 + 4].try_into().unwrap()
}

#[test]
fn the_checkerboard_pair_is_two_inverse_boards_at_30_ms() {
    let (frames, info) = frames_of(&motion_fixtures::checkerboard_pair(), (32, 32));
    assert_eq!((info.frames, info.duration_ms), (2, 60.0));
    assert_eq!((frames[0].0, frames[0].1, frames[1].0), (0.0, 30.0, 30.0));
    for (x, y) in [(0, 0), (8, 0), (0, 8), (9, 9), (31, 31)] {
        let (a, b) = (px(&frames[0].2, 32, x, y), px(&frames[1].2, 32, x, y));
        assert_ne!(a, b, "({x}, {y}) flips");
        assert_eq!(a[3], 255);
    }
    assert_eq!(px(&frames[0].2, 32, 0, 0), [0, 0, 0, 255]);
    assert_eq!(px(&frames[1].2, 32, 0, 0), [255, 255, 255, 255]);
}

#[test]
fn black_and_transparent_keep_their_alpha() {
    let (frames, _) = frames_of(&motion_fixtures::black_and_transparent(), (16, 16));
    assert_eq!(frames[0].1, 50.0);
    assert!(frames[0].2.chunks_exact(4).all(|p| p == [0, 0, 0, 255]), "opaque black");
    assert!(frames[1].2.chunks_exact(4).all(|p| p[3] == 0), "then nothing at all: the first frame was cleared after it was shown");
}

#[test]
fn red_and_grey_are_what_they_say_at_ten_frames_a_second() {
    let (frames, info) = frames_of(&motion_fixtures::red_and_grey(), (16, 16));
    assert_eq!((info.frames, info.duration_ms), (2, 200.0));
    assert_eq!(px(&frames[0].2, 16, 3, 3), [255, 0, 0, 255]);
    assert_eq!(px(&frames[1].2, 16, 3, 3), [127, 127, 127, 255]);
}

#[test]
fn only_the_centre_stripe_of_480_by_480_flashes() {
    let (frames, info) = frames_of(&motion_fixtures::centre_stripe_480(), (480, 480));
    assert_eq!((info.width, info.height), (480, 480));
    let differ = |x: usize, y: usize| px(&frames[0].2, 480, x, y) != px(&frames[1].2, 480, x, y);
    assert!(differ(240, 0) && differ(216, 479) && differ(263, 240));
    assert!(!differ(215, 240) && !differ(264, 240) && !differ(0, 0) && !differ(479, 479), "everything else holds still");
}

#[test]
fn the_visitor_can_stop_the_read_and_a_zero_delay_is_not_free() {
    let bytes = motion_fixtures::gif(8, 8, &[(vec![0; 64], 0, gif::DisposalMethod::Keep), (vec![1; 64], 0, gif::DisposalMethod::Keep), (vec![0; 64], 7, gif::DisposalMethod::Keep)]);
    let mut seen = Vec::new();
    let info = decode_motion_frames(&bytes, sha(&bytes), (8, 8), |f| {
        seen.push((f.index, f.start_ms, f.delay_ms));
        if f.index == 1 { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
    })
    .expect("decodes");
    assert_eq!(info.frames, 2, "stopped after the second");
    assert_eq!(seen, [(0, 0.0, MIN_DELAY_MS), (1, MIN_DELAY_MS, MIN_DELAY_MS)], "a frame that says 0 is counted for the shortest a frame can be");
}

/// The limits are the same number of pixels on every platform: frames, and decoded bytes (two canvases never more).
#[test]
fn the_decode_limits_are_fixed_counts() {
    // 73 canvases of 480 x 480 x 4 B pass 64 MiB: refused on the 73rd, at whatever speed the machine has
    let frame = (vec![motion_fixtures::GREY_128; 480 * 480], 5u16, gif::DisposalMethod::Keep);
    let heavy = motion_fixtures::gif(480, 480, &vec![frame.clone(); 73]);
    let r = decode_motion_frames(&heavy, sha(&heavy), (480, 480), |_| ControlFlow::Continue(()));
    assert!(matches!(r, Err(MotionDecodeError::TooMuchPixels)), "{r:?}");
    assert_eq!(MotionDecodeError::TooMuchPixels.code(), "E-MOTION-PIXELS");
    let ok = motion_fixtures::gif(480, 480, &vec![frame; 72]);
    assert!(decode_motion_frames(&ok, sha(&ok), (480, 480), |_| ControlFlow::Continue(())).is_ok());
    let many = motion_fixtures::gif(2, 2, &vec![(vec![0; 4], 5u16, gif::DisposalMethod::Keep); MAX_FRAMES + 1]);
    assert!(matches!(decode_motion_frames(&many, sha(&many), (2, 2), |_| ControlFlow::Continue(())), Err(MotionDecodeError::TooManyFrames)));
    assert_eq!(MotionDecodeError::TooManyFrames.code(), "E-MOTION-FRAMES");
    for (e, code) in [
        (MotionDecodeError::HashMismatch, "E-MOTION-HASH"),
        (MotionDecodeError::TooLarge(1), "E-MOTION-FILE-SIZE"),
        (MotionDecodeError::NotAnAnimation, "E-MOTION-FORMAT"),
        (MotionDecodeError::Size { width: 1, height: 1 }, "E-MOTION-FRAME-SIZE"),
        (MotionDecodeError::RestFrame { wanted: 1, frames: 1 }, "E-MOTION-REST"),
    ] {
        assert_eq!(e.code(), code);
    }
}

/// batch 10 asked: a webp whose `VP8X` has no alpha flag but whose lossless frames carry alpha used to be read as RGB,
/// every pixel opaque. The decode sets the flag in a copy first, so what is measured is what a host shows.
#[test]
fn a_webp_frame_with_alpha_but_no_alpha_flag_is_read_with_its_alpha() {
    let frames = [([0, 0, 0, 255], 50), ([0, 0, 0, 0], 50)];
    for flag in [true, false] {
        let bytes = webp_rgba(16, 10, flag, &frames);
        let (got, _) = frames_of(&bytes, (16, 10));
        assert!(got[0].2.chunks_exact(4).all(|p| p[3] == 255), "flag {flag}: opaque black");
        assert!(got[1].2.chunks_exact(4).all(|p| p[3] == 0), "flag {flag}: then transparent");
    }
}
