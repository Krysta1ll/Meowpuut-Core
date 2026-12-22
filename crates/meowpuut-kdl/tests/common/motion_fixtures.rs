//! Animated gifs a flicker analyser has to be told apart on, made with the `gif` crate when a test runs (no binary files):
//! each is a flash a whole-frame mean luminance cannot see, or one that only a transparent frame makes. Used by
//! `motion_decode.rs` and by the gate's tests (`#[path = "common/motion_fixtures.rs"] mod motion_fixtures;`).
//!
//! Every one is a loop of two frames; each documents the delay and what differs.

#![allow(dead_code)]

use std::borrow::Cow;

use gif::{DisposalMethod, Encoder, Frame};

pub const BLACK: u8 = 0;
pub const WHITE: u8 = 1;
pub const RED: u8 = 2;
pub const GREY_127: u8 = 3;
pub const GREY_128: u8 = 4;
/// The index the encoder marks transparent.
pub const CLEAR: u8 = 5;

fn palette() -> Vec<u8> {
    let mut p = vec![0, 0, 0, 255, 255, 255, 255, 0, 0, 127, 127, 127, 128, 128, 128, 0, 0, 0];
    p.resize(256 * 3, 0);
    p
}

/// A gif of `w` x `h` from `(indices, delay in 1/100 s, disposal)` frames over the palette above (index [`CLEAR`] is
/// transparent).
pub fn gif(w: u16, h: u16, frames: &[(Vec<u8>, u16, DisposalMethod)]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = Encoder::new(&mut out, w, h, &palette()).expect("encoder");
        for (indices, delay, dispose) in frames {
            let f = Frame { width: w, height: h, delay: *delay, dispose: *dispose, transparent: Some(CLEAR), buffer: Cow::Owned(indices.clone()), ..Frame::default() };
            enc.write_frame(&f).expect("frame");
        }
    }
    out
}

fn fill(w: u16, h: u16, index: u8) -> Vec<u8> {
    vec![index; usize::from(w) * usize::from(h)]
}

/// A 32 x 32 black and white 8 px checkerboard and its inverse, 30 ms each: every pixel flashes at 16 Hz, and the mean
/// luminance of both frames is the same.
pub fn checkerboard_pair() -> Vec<u8> {
    let board = |flip: bool| -> Vec<u8> {
        (0..32 * 32).map(|i| (((i % 32) / 8 + (i / 32) / 8 + usize::from(flip)) % 2) as u8).collect()
    };
    gif(32, 32, &[(board(false), 3, DisposalMethod::Keep), (board(true), 3, DisposalMethod::Keep)])
}

/// Opaque black and a fully transparent frame, 50 ms each (10 Hz): over a light deck every flash is black against it,
/// and over black there is none. The first frame is cleared to transparent after it is shown.
pub fn black_and_transparent() -> Vec<u8> {
    gif(16, 16, &[(fill(16, 16, BLACK), 5, DisposalMethod::Background), (fill(16, 16, CLEAR), 5, DisposalMethod::Keep)])
}

/// Saturated red (255, 0, 0) and mid grey (127, 127, 127), 100 ms each (10 frames a second): nearly the same relative
/// luminance, so a luminance step is under the threshold, and a red flash is one all the same.
pub fn red_and_grey() -> Vec<u8> {
    gif(16, 16, &[(fill(16, 16, RED), 10, DisposalMethod::Keep), (fill(16, 16, GREY_127), 10, DisposalMethod::Keep)])
}

/// A 480 x 480 canvas of constant mid grey where only a 48 px wide stripe in the middle flashes between black and white,
/// 50 ms each: a flash of about a tenth of the area, which a whole-frame mean (a step of about 5 %) does not see.
pub fn centre_stripe_480() -> Vec<u8> {
    let frame = |stripe: u8| -> Vec<u8> {
        (0..480 * 480).map(|i| if (216..264).contains(&(i % 480)) { stripe } else { GREY_128 }).collect()
    };
    gif(480, 480, &[(frame(BLACK), 5, DisposalMethod::Keep), (frame(WHITE), 5, DisposalMethod::Keep)])
}
