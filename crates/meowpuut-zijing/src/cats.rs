//! Pixel sprites: 米米莫 & 莫莫 (6 poses, 16 faces, spacesuit, rain-window box),
//! 28 road/harbour stamps, flyers, perched birds, fish, and debug crab.
//!
//! The tables live in `meowpuut_script::zj::art` (the Mew canvas draws the same cats);
//! this module re-exports them and adds the palette-dependent colours.

use crate::atlas::Palette;

pub use meowpuut_script::zj::art::*;

/// The colour of a cat pixel character: the fixed ones from [`fixed_rgb`], `R` the palette's
/// red, and `h` (and anything else) its ink.
#[inline]
pub const fn cat_palette_rgb(ch: u8, pal: Palette) -> u32 {
    match fixed_rgb(ch) {
        Some(rgb) => rgb,
        None => match ch {
            b'R' => pal.red,
            _ => pal.ink,
        },
    }
}
