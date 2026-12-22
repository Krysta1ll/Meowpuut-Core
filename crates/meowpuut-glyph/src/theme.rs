//! The settings the picture is drawn with: light or dark, the effects level, and
//! the keyboard it is drawn behind (Kotlin `GlyphTheme`, `GlyphLayout`, `GlyphColors`).

use crate::noise::round;

/// How the effects setting reads here. Higher means smaller, denser type, more
/// trees and landmarks, and more that moves:
///
/// | level | name | adds |
/// |---|---|---|
/// | 0 | 輕量 | large type, one redraw a key, nothing moves by itself |
/// | 1 | 標準 | the land scrolls, the cats walk, words rise |
/// | 2 | 完整 | rings from the keys, type that turns by itself |
/// | 3 | 極致 | finer type, drifting sky, moving water, stars that flicker |
///
/// `still` is the system's reduced motion; `opaque` is the safe drawing (more
/// contrast, less transparency): a plain sheet and nothing crosses the edge.
///
/// `deep` is 縱深 (Kotlin `GlyphTheme.deep`): the picture in pixels of one small
/// size (2 points) apart from the size of the type, planes paler the farther
/// they are with mist between them, a ground whose type is set closer where it
/// is near, light and shade, the night's own design, and a near corner with
/// something passing in front. It is on by default, as Android ships it. Off is
/// the first-version picture, the one the prototype's parity numbers hold
/// ([`Theme::flat`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub dark: bool,
    pub still: bool,
    /// 0..=3; anything else reads as the nearest of those.
    pub level: i32,
    pub opaque: bool,
    pub deep: bool,
}

impl Default for Theme {
    fn default() -> Self {
        Self { dark: false, still: false, level: 1, opaque: false, deep: true }
    }
}

impl Theme {
    /// A theme of this appearance and level, with depth (as shipped).
    #[must_use]
    pub fn new(dark: bool, level: i32) -> Self {
        Self { dark, level, ..Self::default() }
    }

    /// The first-version picture (no depth): the one the prototype's parity vectors hold.
    #[must_use]
    pub fn flat(dark: bool, level: i32) -> Self {
        Self { deep: false, ..Self::new(dark, level) }
    }

    /// At night with depth: the night's own design (see [`crate::night`]).
    #[must_use]
    pub fn night(&self) -> bool {
        self.deep && self.dark && !self.opaque
    }

    /// Light and shade with depth.
    #[must_use]
    pub fn light(&self) -> bool {
        self.deep && !self.opaque
    }

    /// The level as an index, 0..=3.
    #[must_use]
    pub fn lv(&self) -> usize {
        self.level.clamp(0, 3) as usize
    }

    /// Good pictures in type keep to one small size and let weight and spacing do the shading.
    #[must_use]
    pub fn sized(&self, cell: i32) -> i32 {
        [cell.saturating_add(4), cell.saturating_add(2), cell.min(6), 4][self.lv()]
    }
}

/// The largest width or height of a picture, in points: past it, a layout is read as this.
pub const MAX_EXTENT: f64 = 8192.0;
/// The largest strip above (`lift`), sky inside (`inset`) or run below (`tail`), in points.
pub const MAX_MARGIN: f64 = 1024.0;

/// What the picture is told about the keyboard it is drawn behind: sizes and
/// rows, in points from the keyboard's top-left.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub width: f64,
    pub height: f64,
    /// The vertical middle of each row of keys.
    pub row_centers: Vec<f64>,
    /// How tall the visible legend of a key is: the cats are as tall as the gap that leaves between two rows.
    pub chip_height: f64,
    /// The middle of the candidate bar, and its top and height.
    pub bar_mid: f64,
    pub bar_top: f64,
    pub bar_height: f64,
    /// The skyline framing's ridge is never higher than this. The prototype has none (0).
    pub skyline_floor: f64,
    /// The strip above the keyboard that the picture also paints (the seam), in points; 0 for none.
    pub lift: f64,
    /// Sky the keyboard already has above its keys (no height added): the seam thins into that instead of a strip.
    pub inset: f64,
    /// Where the skyline places put their ridge (the cats' feet). 0 keeps the old high ridge.
    pub horizon: f64,
    /// Where the rows places put their ridge. 0 keeps the prototype's ([`Layout::lane_feet`] of the first gap, 2 up);
    /// the keyboard draw list sets iOS `GlyphLayout.lanes[0]` so its 字景 is the iOS keyboard's.
    pub rows_ridge: f64,
    /// How far below the keys the picture runs on, faintly. 0 when the keyboard ends there.
    pub tail: f64,
    /// How many points one pixel of a cat is.
    pub cat_unit: f64,
    /// The app pages' pictures (home, 行旅): the place framed as a picture of its own (see [`crate::scenes::Framing::Wide`]).
    pub wide: bool,
    /// A still with its ridge where it is asked for (the candidate strip): see [`Poster`]. Wins over `wide` and the rows.
    pub poster: Option<Poster>,
}

/// The prototype's `poster` framing (`makeScene(…, { poster: { ridge, fs, disc } })`): the ridge the cats walk on at
/// `ridge` points, heights scaled by `fs` of the picture, the sun or moon `disc` times its size. Nothing below is faded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Poster {
    pub ridge: f64,
    pub fs: f64,
    pub disc: f64,
}

impl Poster {
    /// The same framing held to numbers a picture can use (a ridge within a few pictures, a positive scale).
    #[must_use]
    pub fn sanitized(self) -> Self {
        let finite = |v: f64, lo: f64, hi: f64, fallback: f64| if v.is_finite() { v.clamp(lo, hi) } else { fallback };
        Self { ridge: finite(self.ridge, -4.0 * MAX_EXTENT, 4.0 * MAX_EXTENT, 0.0), fs: finite(self.fs, 0.01, 64.0, 1.0), disc: finite(self.disc, 0.0, 64.0, 1.0) }
    }
}

impl Layout {
    /// A layout with the defaults the Kotlin `GlyphLayout` has for everything after the bar.
    #[must_use]
    pub fn new(width: f64, height: f64, row_centers: &[f64], chip_height: f64, bar_mid: f64, bar_top: f64, bar_height: f64) -> Self {
        Self {
            width,
            height,
            row_centers: row_centers.to_vec(),
            chip_height,
            bar_mid,
            bar_top,
            bar_height,
            skyline_floor: crate::scape::MIN_SKYLINE_RIDGE,
            lift: 0.0,
            inset: 0.0,
            horizon: 0.0,
            rows_ridge: 0.0,
            tail: 0.0,
            cat_unit: 2.0,
            wide: false,
            poster: None,
        }
    }

    /// The layout before one is known: the prototype's keyboard.
    #[must_use]
    pub fn none() -> Self {
        Self::new(393.0, 298.0, &[109.0, 163.0, 217.0, 271.0], 30.0, 57.0, 34.0, 46.0)
    }

    /// Where the cats' feet are in the gap under key row `n` (0 = between the first two rows). `None` when there is no such gap.
    #[must_use]
    pub fn lane_feet(&self, n: i32) -> Option<f64> {
        let n = usize::try_from(n).ok()?;
        let below = *self.row_centers.get(n.checked_add(1)?)?;
        Some((self.row_centers[n] + below) / 2.0 + self.chip_height / 2.0)
    }

    /// Whether the keys leave gaps for the rows framing.
    #[must_use]
    pub fn rows(&self) -> bool {
        self.row_centers.len() >= 3
    }

    /// The same layout with its sizes held to what a picture can be: no
    /// negative, infinite or not-a-number extent, nothing past [`MAX_EXTENT`],
    /// and every position a finite number within a few pictures of it.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let extent = |v: f64, fallback: f64| if v.is_nan() { fallback } else { v.clamp(0.0, MAX_EXTENT) };
        let margin = |v: f64| if v.is_nan() { 0.0 } else { v.clamp(0.0, MAX_MARGIN) };
        let place = |v: f64| if v.is_nan() { 0.0 } else { v.clamp(-4.0 * MAX_EXTENT, 4.0 * MAX_EXTENT) };
        Self {
            width: extent(self.width, 0.0),
            height: extent(self.height, 0.0),
            row_centers: self.row_centers.iter().map(|&c| place(c)).collect(),
            chip_height: place(self.chip_height),
            bar_mid: place(self.bar_mid),
            bar_top: place(self.bar_top),
            bar_height: place(self.bar_height),
            skyline_floor: place(self.skyline_floor),
            lift: margin(self.lift),
            inset: margin(self.inset),
            horizon: place(self.horizon),
            rows_ridge: place(self.rows_ridge),
            tail: margin(self.tail),
            cat_unit: place(self.cat_unit),
            wide: self.wide,
            poster: self.poster.map(Poster::sanitized),
        }
    }
}

/// The paper, the ink and the vermilion, as ARGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub paper: u32,
    pub ink: u32,
    pub red: u32,
}

impl Colors {
    pub const LIGHT: Colors = Colors { paper: 0xFFEC_E8DC, ink: 0xFF1E_1C1A, red: 0xFFC4_402A };
    pub const DARK: Colors = Colors { paper: 0xFF15_1413, ink: 0xFFE9_E4D6, red: 0xFFE2_573A };

    /// The colours of this appearance.
    #[must_use]
    pub fn of(dark: bool) -> Colors {
        if dark {
            Self::DARK
        } else {
            Self::LIGHT
        }
    }

    /// `color` with its alpha set to `alpha` (0..1).
    #[must_use]
    pub fn with_alpha(color: u32, alpha: f64) -> u32 {
        let a = round(alpha.clamp(0.0, 1.0) * 255.0).clamp(0, 255) as u32;
        (a << 24) | (color & 0x00FF_FFFF)
    }
}
