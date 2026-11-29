//! 字景 at night, with depth (Kotlin `GlyphNight`, the prototype's `NIGHT()`).
//!
//! By day the paper is the light: what is empty is bright and the type is the
//! shade. At night the paper is black, so a place drawn the same way would be a
//! few light marks in a void. The night has its own design instead of swapped
//! colours: the sky glows toward the horizon and round the moon and every place
//! has stars; each plane of land has a body (a screen of the night's air, close
//! for what is far and thin for what is near); the ground lies in the moon's
//! light; the type is moonlit, bluer and dimmer far off; and each place has
//! something of its own (fireflies, the aurora, the Milky Way, the crater's
//! glow, the city's glow).

use crate::scenes::GroundKind;

/// The night's colours (the paper and the ink are unchanged): air, pale, moonlight, warm.
pub const AIR: u32 = 0xFF2B_3554;
pub const PALE: u32 = 0xFF4A_5C8C;
pub const MOON: u32 = 0xFF8F_A0C8;
pub const WARM: u32 = 0xFF3B_3850;
pub const FIREFLY: u32 = 0xFFE4_F58A;
pub const CRATER: u32 = 0xFF8A_3A22;

/// What a place has at night: its stars (`None`: as the place has them, or 0.8),
/// a glow of its own colour (`no_glow`: none, space has no air), and its lights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub stars: Option<f64>,
    pub glow: Option<u32>,
    pub no_glow: bool,
    pub fireflies: i32,
    pub aurora: bool,
    pub crater: bool,
    pub milky: bool,
}

const NONE: Place = Place { stars: None, glow: None, no_glow: false, fireflies: 0, aurora: false, crater: false, milky: false };

const PLACES: &[(&str, Place)] = &[
    ("山野", Place { fireflies: 9, ..NONE }),
    ("海", NONE),
    ("街", Place { glow: Some(0xFF3D_2A4C), stars: Some(0.3), ..NONE }),
    ("竹林", Place { fireflies: 12, stars: Some(0.5), ..NONE }),
    ("雪山", Place { aurora: true, stars: Some(1.0), ..NONE }),
    ("月", Place { stars: Some(1.6), ..NONE }),
    ("富士", Place { stars: Some(0.9), ..NONE }),
    ("香港", Place { glow: Some(0xFF43_294A), stars: Some(0.2), ..NONE }),
    ("火山", Place { crater: true, stars: Some(0.7), ..NONE }),
    ("沙漠", Place { milky: true, stars: Some(1.1), ..NONE }),
    ("紅葉", Place { fireflies: 7, stars: Some(0.6), ..NONE }),
    ("月球", Place { no_glow: true, stars: Some(1.6), milky: true, ..NONE }),
];

/// What the place of this name has at night.
#[must_use]
pub fn of(scene: &str) -> Place {
    PLACES.iter().find(|(n, _)| *n == scene).map_or(NONE, |&(_, p)| p)
}

/// How much of the ground is a screen of dots in the moon's light, and of which colour.
#[must_use]
pub fn ground(kind: GroundKind) -> (f64, u32) {
    match kind {
        GroundKind::Snow => (0.62, PALE),
        GroundKind::Regolith => (0.5, PALE),
        GroundKind::Sand => (0.44, WARM),
        GroundKind::Sea => (0.28, AIR),
        GroundKind::Plain => (0.26, AIR),
        GroundKind::Street => (0.14, AIR),
        GroundKind::Floor => (0.2, AIR),
    }
}

/// `a` a part `t` of the way to `b` (both taken as opaque ARGB).
#[must_use]
pub fn mix(a: u32, b: u32, t: f64) -> u32 {
    let ch = |s: u32| -> u32 {
        let (x, y) = (f64::from((a >> s) & 255), f64::from((b >> s) & 255));
        ((x + (y - x) * t + 0.5).floor().clamp(0.0, 255.0)) as u32
    };
    0xFF00_0000 | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

/// The type's colour by its dimness (0 near .. 1 far): from the ink toward the moonlight, then toward the air.
#[must_use]
pub fn ink(ink: u32, dim: f64) -> u32 {
    if dim <= 0.5 {
        mix(ink, MOON, (dim * 20.0 + 0.5).floor() / 10.0)
    } else {
        mix(MOON, AIR, ((dim - 0.5) * 12.0 + 0.5).floor() / 10.0)
    }
}

/// The same, for an accent (a place's own ink): only the far ones go toward the air.
#[must_use]
pub fn accent(color: u32, dim: f64, firm: bool) -> u32 {
    if dim > 0.3 && !firm {
        mix(color, AIR, (dim * 5.0 + 0.5).floor() / 10.0)
    } else {
        color
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenes::ALL;

    #[test]
    fn every_place_has_a_night_and_the_moonlight_dims_far_off() {
        for s in &ALL {
            assert!(PLACES.iter().any(|(n, _)| *n == s.name), "{}", s.name);
        }
        assert_eq!(of("nowhere"), NONE);
        let ink0 = 0xFFE9_E4D6;
        assert_eq!(ink(ink0, 0.0), ink0, "near type is the ink");
        assert_eq!(ink(ink0, 0.5), MOON, "half way it is the moonlight");
        assert_eq!(ink(ink0, 1.0), mix(MOON, AIR, 0.6));
        assert_eq!(accent(0xFF11_2233, 0.2, false), 0xFF11_2233);
        assert_eq!(accent(0xFF11_2233, 0.68, true), 0xFF11_2233, "a firm outline keeps its ink");
        assert_ne!(accent(0xFF11_2233, 0.68, false), 0xFF11_2233);
        assert_eq!(mix(0xFF00_0000, 0xFFFF_FFFF, 0.5), 0xFF80_8080);
    }
}
