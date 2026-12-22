#![forbid(unsafe_code)]
//! Where the 26 letter keys really are (plan C4c, `LAYOUT.md` §9 "糾錯").
//!
//! The typo search (`fallback`, `spatial`) asks which keys a stray touch could have meant. On the standard layout
//! that is the staggered QWERTY table; once the host sends the keys' real centres, sizes and turns
//! ([`KeyPlane::from_centres`]) the neighbours follow the actual geometry: a key turned 30° scatters touches along
//! its own turned axes, so the offset to a candidate is measured in that key's frame (`u` along its width, `v`
//! along its height) in units of its own width and height, which makes a covariance of the touch scatter without
//! a matrix. Distances are in key pitches (the median key width), so a bigger keyboard or a smaller one reads alike.
//!
//! [`KeyPlane::standard`] reproduces the old tables exactly, so a host that never sends centres decodes as before.

use crate::{fallback, spatial};

const LETTERS: usize = 26;
const MAX_NEAR: usize = 8;
/// Fewer keys than this and the layout is not a letter keyboard: the standard plane stays.
const MIN_KEYS: usize = 10;
/// A neighbour of the typo search lies within `sqrt(EDIT_Z2)` key sizes of the key; the covered-typo search is tighter.
const EDIT_Z2: f64 = 2.25;
const TIGHT_Z2: f64 = 1.7;
const EDIT_MAX: usize = 6;
const TIGHT_MAX: usize = 4;

/// One letter key as the host laid it out: centre and size in points, turn in radians (clockwise).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyCentre {
    /// `b'a'..=b'z'`.
    pub letter: u8,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub rot: f32,
}

#[derive(Clone, Copy, Debug)]
struct Placed {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    cos: f64,
    sin: f64,
}

#[derive(Clone, Debug)]
pub struct KeyPlane {
    /// `Some` once the host sent centres; `None` = standard QWERTY.
    keys: Option<[Option<Placed>; LETTERS]>,
    edit: [[u8; MAX_NEAR]; LETTERS],
    edit_len: [u8; LETTERS],
    tight: [[u8; MAX_NEAR]; LETTERS],
    tight_len: [u8; LETTERS],
}

fn fill(table: impl Fn(u8) -> &'static [u8]) -> ([[u8; MAX_NEAR]; LETTERS], [u8; LETTERS]) {
    let (mut near, mut len) = ([[0u8; MAX_NEAR]; LETTERS], [0u8; LETTERS]);
    for (i, letter) in (b'a'..=b'z').enumerate() {
        let list = table(letter);
        near[i][..list.len()].copy_from_slice(list);
        len[i] = list.len() as u8;
    }
    (near, len)
}

impl KeyPlane {
    /// Staggered QWERTY, the tables the decoder had before keys could be placed.
    pub fn standard() -> Self {
        let (edit, edit_len) = fill(fallback::qwerty_neighbors);
        let (tight, tight_len) = fill(spatial::tight_neighbors);
        Self { keys: None, edit, edit_len, tight, tight_len }
    }

    pub fn is_standard(&self) -> bool {
        self.keys.is_none()
    }

    /// The plane of the keys the host drew; `None` when too few letters are named to be a letter keyboard (the
    /// caller keeps the standard plane). Later entries for a letter replace earlier ones; non-letters and
    /// degenerate sizes are ignored.
    pub fn from_centres(centres: &[KeyCentre]) -> Option<Self> {
        let mut keys: [Option<Placed>; LETTERS] = [None; LETTERS];
        for c in centres {
            let finite = [c.x, c.y, c.w, c.h, c.rot].iter().all(|v| v.is_finite());
            if c.letter.is_ascii_lowercase() && finite && c.w > 0.0 && c.h > 0.0 {
                let (sin, cos) = f64::from(c.rot).sin_cos();
                keys[usize::from(c.letter - b'a')] = Some(Placed { x: f64::from(c.x), y: f64::from(c.y), w: f64::from(c.w), h: f64::from(c.h), cos, sin });
            }
        }
        if keys.iter().flatten().count() < MIN_KEYS {
            return None;
        }
        // Distances in key pitches: the median key width.
        let mut widths: Vec<f64> = keys.iter().flatten().map(|k| k.w).collect();
        widths.sort_by(f64::total_cmp);
        let unit = widths[widths.len() / 2];
        for k in keys.iter_mut().flatten() {
            (k.x, k.y, k.w, k.h) = (k.x / unit, k.y / unit, k.w / unit, k.h / unit);
        }
        let mut plane = Self::standard();
        plane.keys = Some(keys);
        for (i, from) in keys.iter().enumerate() {
            let (mut edit, mut tight) = ([0u8; MAX_NEAR], [0u8; MAX_NEAR]);
            let (mut edit_len, mut tight_len) = (0, 0);
            if from.is_some() {
                let mut ranked: Vec<(f64, u8)> = (0..LETTERS)
                    .filter(|&j| j != i)
                    .filter_map(|j| Some((plane.z2(b'a' + i as u8, b'a' + j as u8)?, b'a' + j as u8)))
                    .collect();
                // Ties (equal up to rounding) go to the earlier letter, so the same shape reads the same at any size.
                ranked.sort_by_key(|&(z2, letter)| ((z2 * 1.0e4).round() as i64, letter));
                for &(z2, letter) in &ranked {
                    if z2 <= EDIT_Z2 && edit_len < EDIT_MAX {
                        edit[edit_len] = letter;
                        edit_len += 1;
                    }
                    if z2 <= TIGHT_Z2 && tight_len < TIGHT_MAX {
                        tight[tight_len] = letter;
                        tight_len += 1;
                    }
                }
            }
            (plane.edit[i], plane.edit_len[i], plane.tight[i], plane.tight_len[i]) = (edit, edit_len as u8, tight, tight_len as u8);
        }
        Some(plane)
    }

    /// Keys a stray touch on `typed` may have meant, nearest first (typo search).
    pub fn edit_neighbors(&self, typed: u8) -> &[u8] {
        match typed.checked_sub(b'a').map(usize::from).filter(|&i| i < LETTERS) {
            Some(i) => &self.edit[i][..usize::from(self.edit_len[i])],
            None => &[],
        }
    }

    /// The tighter list of the covered-typo search.
    pub fn tight_neighbors(&self, typed: u8) -> &[u8] {
        match typed.checked_sub(b'a').map(usize::from).filter(|&i| i < LETTERS) {
            Some(i) => &self.tight[i][..usize::from(self.tight_len[i])],
            None => &[],
        }
    }

    /// Squared distance, in key pitches and measured in `typed`'s own frame, to the key `intended`. On the standard
    /// plane the staggered QWERTY distance; `None` when either key is not on a custom plane.
    pub fn z2(&self, typed: u8, intended: u8) -> Option<f64> {
        let Some(keys) = &self.keys else { return Some(spatial::qwerty_dist_sq(typed, intended)) };
        let at = |l: u8| usize::from(l.checked_sub(b'a')?).lt(&LETTERS).then(|| keys[usize::from(l - b'a')]).flatten();
        let (a, b) = (at(typed)?, at(intended)?);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let (u, v) = (dx * a.cos + dy * a.sin, -dx * a.sin + dy * a.cos);
        Some((u / a.w).powi(2) + (v / a.h).powi(2))
    }

    /// Spatial cost adjustment (nats) for reading `typed` as `intended`: `spatial::key_sub_adjustment` on this plane.
    pub fn sub_adjustment(&self, typed: u8, intended: u8) -> f64 {
        spatial::sub_adjustment_for(self.z2(typed, intended).unwrap_or(f64::INFINITY))
    }
}

impl Default for KeyPlane {
    fn default() -> Self {
        Self::standard()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standard_layout(rot: f32, scale: f32) -> Vec<KeyCentre> {
        let rows = [("qwertyuiop", 0.0f32), ("asdfghjkl", 0.25), ("zxcvbnm", 0.75)];
        let mut out = Vec::new();
        for (r, (row, off)) in rows.iter().enumerate() {
            for (c, letter) in row.bytes().enumerate() {
                out.push(KeyCentre { letter, x: (c as f32 + off) * 40.0 * scale, y: r as f32 * 48.0 * scale, w: 40.0 * scale, h: 48.0 * scale, rot });
            }
        }
        out
    }

    #[test]
    fn the_standard_plane_is_the_old_tables() {
        let p = KeyPlane::standard();
        assert!(p.is_standard());
        for l in b'a'..=b'z' {
            assert_eq!(p.edit_neighbors(l), fallback::qwerty_neighbors(l));
            assert_eq!(p.tight_neighbors(l), spatial::tight_neighbors(l));
        }
        assert_eq!(p.sub_adjustment(b'e', b'r'), spatial::key_sub_adjustment(b'e', b'r'));
        assert_eq!(KeyPlane::default().edit_neighbors(b'g'), p.edit_neighbors(b'g'));
        assert!(p.edit_neighbors(b'1').is_empty());
    }

    #[test]
    fn centres_laid_out_like_qwerty_find_the_qwerty_neighbours() {
        let p = KeyPlane::from_centres(&standard_layout(0.0, 1.0)).expect("a letter keyboard");
        assert!(!p.is_standard());
        for l in b'a'..=b'z' {
            // Everything the standard tight list names is a neighbour here too, and nothing far is added.
            let near = p.edit_neighbors(l);
            let std_tight = spatial::tight_neighbors(l);
            let missing: Vec<u8> = std_tight.iter().copied().filter(|n| !near.contains(n)).collect();
            assert!(missing.len() <= 1, "{}: {missing:?} missing from {near:?}", l as char);
            assert!(near.iter().all(|&n| spatial::qwerty_dist_sq(l, n) <= 2.6), "{}: {near:?}", l as char);
        }
        assert!(matches!(p.edit_neighbors(b'g').first(), Some(b'f' | b'h')), "the nearest to g is a side neighbour");
    }

    #[test]
    fn the_size_of_the_keyboard_does_not_matter_only_its_shape() {
        let (small, big) = (KeyPlane::from_centres(&standard_layout(0.0, 0.6)), KeyPlane::from_centres(&standard_layout(0.0, 1.8)));
        let (small, big) = (small.expect("plane"), big.expect("plane"));
        for l in b'a'..=b'z' {
            assert_eq!(small.edit_neighbors(l), big.edit_neighbors(l));
        }
    }

    #[test]
    fn a_turned_key_scatters_along_its_own_axes() {
        // `g` turned a quarter: its taller side now runs across the screen, so touches on it spread sideways: the
        // key beside it (`f`) is nearer than before and the one below it (`b`) farther.
        let mut keys = standard_layout(0.0, 1.0);
        let upright = KeyPlane::from_centres(&keys).expect("plane");
        for k in &mut keys {
            if k.letter == b'g' {
                k.rot = core::f32::consts::FRAC_PI_2;
            }
        }
        let turned = KeyPlane::from_centres(&keys).expect("plane");
        let (up_f, up_b) = (upright.z2(b'g', b'f').expect("keys"), upright.z2(b'g', b'b').expect("keys"));
        let (t_f, t_b) = (turned.z2(b'g', b'f').expect("keys"), turned.z2(b'g', b'b').expect("keys"));
        assert!(up_f < up_b, "upright: f is nearer than b");
        assert!(t_f < up_f && t_b > up_b, "turned: f {t_f} < {up_f}, b {t_b} > {up_b}");
    }

    #[test]
    fn too_few_keys_or_bad_numbers_keep_the_standard_plane() {
        assert!(KeyPlane::from_centres(&standard_layout(0.0, 1.0)[..9]).is_none());
        let mut keys = standard_layout(0.0, 1.0);
        keys[3].w = f32::NAN;
        keys[4].letter = b'1';
        assert!(KeyPlane::from_centres(&keys).is_some_and(|p| p.edit_neighbors(b'r').is_empty()));
    }
}
