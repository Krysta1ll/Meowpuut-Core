//! The journey (Kotlin `GlyphJourney`, and `JourneyStats.places`): the place is
//! wherever the two cats have walked to. How far they have gone is the count of
//! what was committed (a single number, kept), and how long each place lasts is
//! decided by the journey itself and shown to nobody. Near a border the land
//! thins into fog; on the far side of the fog is somewhere else.
//!
//! The rule, the same on every platform and in the prototype: eight units a
//! character; the first place is always the sea; a place lasts
//! `MIN_LEN + floor(h2(k, 777) * SPAN)` units; the others come by the same
//! hashes; a common place never follows itself, and the rare ones come only from
//! the third place on and never twice running.

use crate::noise::h2;
use crate::scenes::{self, ALL};

/// One place of the road: which scene, and how many units it lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub scene: usize,
    pub len: i32,
}

/// Units of the journey a committed character is worth (a Chinese character's worth of keys).
pub const UNITS_PER_CHARACTER: i64 = 8;
/// The shortest a place lasts, in units.
pub const MIN_LEN: i32 = 2400;
/// How much longer than [`MIN_LEN`] a place may last.
pub const SPAN: i32 = 1600;
/// Units before the end of a place in which the land is in fog.
pub const FOG: i32 = 6;
/// The furthest the road is walked, in units (2^34: over two thousand million
/// characters). A distance past it is read as this, so a hostile number cannot
/// make the road be worked out for ever.
pub const MAX_DISTANCE: i64 = 1 << 34;

/// The place every journey begins in: the sea (found by its name, so a reordering of the scenes does not move it).
#[must_use]
pub fn start() -> Option<usize> {
    scenes::index_of("海")
}

/// How far the cats have walked for this many committed characters (saturating).
#[must_use]
pub fn distance_of(characters: i64) -> i64 {
    if characters <= 0 {
        0
    } else {
        characters.saturating_mul(UNITS_PER_CHARACTER)
    }
}

/// The road, worked out as far as it has been asked about.
#[derive(Clone, Debug)]
pub struct Journey {
    /// The place the picture shows (its number on the road), -1 before the first.
    pub step: i64,
    /// The road so far, packed: the scene and the length of each place.
    places: Vec<(u8, u16)>,
    /// Debug and tests: stay in one place.
    pub forced: Option<usize>,
    cursor_n: usize,
    cursor_from: i64,
}

impl Default for Journey {
    fn default() -> Self {
        Self::new()
    }
}

impl Journey {
    #[must_use]
    pub fn new() -> Self {
        Self { step: -1, places: Vec::new(), forced: None, cursor_n: 0, cursor_from: 0 }
    }

    /// The `n`th place of the road (0 is the first). Works the road out up to it.
    pub fn place_at(&mut self, n: usize) -> Place {
        let common = scenes::common();
        let rares: Vec<(usize, f64)> = scenes::rares().iter().enumerate().map(|(r, &i)| (i, scenes::rare_from(r))).collect();
        let start = start();
        for k in self.places.len()..=n {
            let before = if k > 0 { Some(usize::from(self.places[k - 1].0)) } else { None };
            // the common places but the one before, in order (picked without gathering them)
            let picks = common.len() - usize::from(before.is_some_and(|b| common.contains(&b)));
            let kk = k as i32;
            // The rare places, one after the other along a single draw.
            let mut rare = None;
            if k > 1 && !before.is_some_and(|b| rares.iter().any(|&(i, _)| i == b)) {
                let u = h2(kk, 4242);
                for &(i, lo) in &rares {
                    if u >= lo && u < lo + ALL[i].rare {
                        rare = Some(i);
                        break;
                    }
                }
            }
            // The first place is always the sea; the others are each not the one before.
            let scene = match (k, start, rare) {
                (0, Some(sea), _) => sea,
                (_, _, Some(r)) => r,
                _ if picks == 0 => 0,
                _ => {
                    let j = ((h2(kk, 99) * picks as f64) as usize).min(picks - 1);
                    common.iter().copied().filter(|&i| Some(i) != before).nth(j).unwrap_or(0)
                }
            };
            let len = MIN_LEN + (h2(kk, 777) * f64::from(SPAN)) as i32;
            self.places.push((scene as u8, len as u16));
        }
        let (scene, len) = self.places[n];
        Place { scene: usize::from(scene), len: i32::from(len) }
    }

    /// The place that a total distance falls in (its number, and the distance at which it begins). Walks on from the last answer.
    pub fn at(&mut self, distance: i64) -> (usize, i64) {
        let distance = distance.min(MAX_DISTANCE);
        if distance < self.cursor_from {
            self.cursor_n = 0;
            self.cursor_from = 0;
        }
        loop {
            let len = i64::from(self.place_at(self.cursor_n).len);
            if distance < self.cursor_from.saturating_add(len) {
                break;
            }
            self.cursor_from += len;
            self.cursor_n += 1;
        }
        (self.cursor_n, self.cursor_from)
    }

    /// The fog (0 thick .. 1 clear) that `distance` stands in: it thickens over the last [`FOG`] units of a place.
    pub fn fog_at(&mut self, distance: i64) -> f64 {
        let (n, from) = self.at(distance);
        let len = i64::from(self.place_at(n).len);
        let out = (from + len - distance) as f64 / f64::from(FOG);
        out.clamp(0.0, 1.0)
    }
}

/// Where a distance has got to on the journey: the number of places come to
/// (the one it is in included: the "stop"), the scene it is in, and how often
/// each scene has been reached. Zero distance is the first place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    pub stop: usize,
    pub here: usize,
    pub visits: [u32; 12],
}

/// The places a distance has come through (Kotlin `JourneyStats.places`).
pub fn places(distance: i64, journey: &mut Journey) -> Places {
    let distance = distance.min(MAX_DISTANCE);
    let mut visits = [0u32; 12];
    let mut sum = 0i64;
    let mut n = 0usize;
    loop {
        let p = journey.place_at(n);
        visits[p.scene] = visits[p.scene].saturating_add(1);
        sum += i64::from(p.len);
        if sum > distance {
            return Places { stop: n + 1, here: p.scene, visits };
        }
        n += 1;
    }
}
