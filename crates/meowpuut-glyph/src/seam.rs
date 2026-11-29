//! Where the keyboard meets what is above it (Kotlin `GlyphSeam`): the paper is
//! not ended in a line but thinned out in the picture's own blocks, each place
//! in its own grain.

use crate::noise::{bayer, h2};

/// How the paper breaks up: a threshold for each 2 point block (the prototype's `GRAINS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grain {
    Bayer,
    Rows,
    Cols,
    Noise,
}

/// Which far layer sends its tallest summits (or towers) through the edge, from
/// what height (a part of the layer's range) and how much taller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpireSpec {
    pub back: usize,
    pub over: f64,
    pub gain: f64,
}

/// One place's way of meeting what is above it. `band` is how long the thinning
/// is, in points; `inner` how far below the top of the keys it ends; `wander` how
/// much its lower edge billows; `leak` how many stars have got out above the edge;
/// `rise` how much higher the disc stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeamSpec {
    pub grain: Grain,
    pub band: f64,
    pub inner: f64,
    pub wander: f64,
    pub leak: f64,
    pub spire: Option<SpireSpec>,
    pub rise: f64,
}

const S: SeamSpec = SeamSpec { grain: Grain::Bayer, band: 0.0, inner: 0.0, wander: 0.0, leak: 0.0, spire: None, rise: 0.0 };

/// The strip the picture paints above the keyboard's keys, over the app, in
/// points. The decision is none: no height is added. It stays a parameter
/// ([`crate::Layout::lift`]) for the way that was set aside (a strip of 20).
pub const LIFT: f64 = 0.0;

/// The sky the keyboard already has above its candidate bar, which the seam thins into, in points.
pub const INSET: f64 = 14.0;

/// Blocks of the seam are this many points square.
pub const BLOCK: f64 = 2.0;

/// The threshold of grain `g` at block `(x, y)`, in [0, 1].
#[must_use]
pub fn grain(g: Grain, x: i32, y: i32) -> f64 {
    match g {
        Grain::Bayer => bayer(x, y),
        // mist lies level, in short broken strokes
        Grain::Rows => 0.42 * h2(3, y) + 0.58 * h2((x.wrapping_add(y.wrapping_mul(5))) >> 2, y.wrapping_add(50)),
        // rain down the stems
        Grain::Cols => 0.08 + 0.67 * h2(x, 7) + 0.25 * bayer(x, y),
        // snow, dust
        Grain::Noise => h2(x, y.wrapping_add(900)),
    }
}

/// Every place's seam, by the place's name.
pub const SEAMS: &[(&str, SeamSpec)] = &[
    ("山野", SeamSpec { grain: Grain::Bayer, band: 26.0, inner: 12.0, wander: 8.0, ..S }),
    ("海", SeamSpec { grain: Grain::Rows, band: 22.0, inner: 8.0, ..S }),
    ("街", SeamSpec { grain: Grain::Bayer, band: 16.0, inner: 6.0, leak: 1.0, spire: Some(SpireSpec { back: 0, over: 0.8, gain: 3.5 }), ..S }),
    ("竹林", SeamSpec { grain: Grain::Cols, band: 26.0, inner: 12.0, leak: 0.4, ..S }),
    ("雪山", SeamSpec { grain: Grain::Noise, band: 24.0, inner: 10.0, wander: 3.0, leak: 0.6, spire: Some(SpireSpec { back: 0, over: 0.66, gain: 3.3 }), ..S }),
    ("月", SeamSpec { grain: Grain::Noise, band: 30.0, inner: 14.0, leak: 2.0, rise: 10.0, ..S }),
    ("富士", SeamSpec { grain: Grain::Bayer, band: 24.0, inner: 10.0, wander: 6.0, ..S }),
    ("香港", SeamSpec { grain: Grain::Bayer, band: 16.0, inner: 6.0, leak: 0.6, spire: Some(SpireSpec { back: 1, over: 0.8, gain: 2.6 }), ..S }),
    ("火山", SeamSpec { grain: Grain::Noise, band: 26.0, inner: 12.0, ..S }),
    ("沙漠", SeamSpec { grain: Grain::Rows, band: 20.0, inner: 8.0, ..S }),
    ("紅葉", SeamSpec { grain: Grain::Cols, band: 24.0, inner: 12.0, ..S }),
    ("月球", SeamSpec { grain: Grain::Noise, band: 30.0, inner: 14.0, leak: 2.0, ..S }),
];

/// The seam of the place of this name.
#[must_use]
pub fn seam_of(name: &str) -> Option<SeamSpec> {
    SEAMS.iter().find(|(n, _)| *n == name).map(|&(_, s)| s)
}

/// The strip above the keys the picture paints: none in the safe drawing or on a floating card.
#[must_use]
pub fn lift(opaque: bool, floating: bool) -> f64 {
    if opaque || floating {
        0.0
    } else {
        LIFT
    }
}

/// The sky inside the keyboard the seam thins into.
#[must_use]
pub fn inset(opaque: bool, floating: bool) -> f64 {
    if opaque || floating {
        0.0
    } else {
        INSET
    }
}
