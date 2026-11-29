//! The Earth, as it is from the Moon (Kotlin `GlyphEarth`): the one thing in the
//! whole picture in its own colours. It turns as the type turns.

use crate::noise::{n1, n2};

const fn rgb(hex: u32) -> u32 {
    0xFF00_0000 | hex
}

// lit side, shaded side (the shading is the Earth's own: the terminator, not the keyboard's night)
const AIR: (u32, u32) = (rgb(0x8F_CBF4), rgb(0x1A_3559));
const CLOUD: (u32, u32) = (rgb(0xFF_FFFF), rgb(0x8E_9BB0));
const DESERT: (u32, u32) = (rgb(0xC9_A766), rgb(0x6B_5A3A));
const LAND: (u32, u32) = (rgb(0x3F_9A4E), rgb(0x23_5233));
const SHALLOW: (u32, u32) = (rgb(0x3C_8BE0), rgb(0x3C_8BE0));
const DEEP: (u32, u32) = (rgb(0x1F_64B8), rgb(0x10_2F5E));

/// Every colour the Earth is painted in (the keyboard's type over it is cut out by finding these in the picture).
pub const PALETTE: [u32; 11] = [AIR.0, AIR.1, CLOUD.0, CLOUD.1, DESERT.0, DESERT.1, LAND.0, LAND.1, SHALLOW.0, DEEP.0, DEEP.1];

/// The colour at (`u`, `v`), the point on the disc in parts of its radius (-1..1), at turn `epoch`.
// The prototype divides by 1.5708, not by π/2: the Earth's continents lie where its literal puts them.
#[allow(clippy::approx_constant)]
#[must_use]
pub fn color(u: f64, v: f64, epoch: i32) -> u32 {
    let spin = f64::from(epoch) * 0.012;
    let rr = u * u + v * v;
    let lon = (u / (1.0 - v * v).max(0.02).sqrt()).clamp(-1.0, 1.0).asin() / 1.5708;
    let shaded = u * 0.75 + v * 0.55 > 0.4;
    let pick = |p: (u32, u32)| if shaded { p.1 } else { p.0 };
    if rr > 0.86 {
        return pick(AIR); // the air, seen edge on
    }
    let k = n2(lon * 1.5 + spin + 20.0, v * 2.3, 71) * 0.62 + n2(lon * 4.2 + spin * 2.6 + 9.0, v * 5.5, 72) * 0.38;
    let cloud = n2(lon * 2.4 - spin * 1.7 + 4.0, v * 6.5, 73) * 0.7 + n2(lon * 7.0 - spin * 3.0 + 1.0, v * 3.0, 74) * 0.3;
    if v.abs() > 0.8 - 0.06 * n1(lon * 4.0 + spin, 3) || cloud > 0.63 {
        return pick(CLOUD);
    }
    if k > 0.53 {
        return if n2(lon * 3.0 + spin * 2.0 + 50.0, v * 3.0, 75) > 0.58 && v.abs() < 0.5 { pick(DESERT) } else { pick(LAND) };
    }
    if shaded {
        DEEP.1
    } else if k > 0.47 {
        SHALLOW.0
    } else {
        DEEP.0
    }
}
