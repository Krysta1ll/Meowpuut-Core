//! `sin`, `cos`, `tan`: fdlibm kernels on `[-π/4, π/4]` and the medium
//! path of `__rem_pio2`.

// The coefficients keep fdlibm's published digits, so each can be compared
// with the source line by line; the extra digits round to the same `f64`.
// Where fdlibm's constant is exactly a `std::f64::consts` value, that is used.
#![allow(clippy::excessive_precision)]

use super::{exponent, hi};

const S1: f64 = -1.666_666_666_666_663_243_48e-01;
const S2: f64 = 8.333_333_333_322_489_461_24e-03;
const S3: f64 = -1.984_126_982_985_794_931_34e-04;
const S4: f64 = 2.755_731_370_707_006_767_89e-06;
const S5: f64 = -2.505_076_025_340_686_341_95e-08;
const S6: f64 = 1.589_690_995_211_550_102_21e-10;

/// fdlibm `__sin`: `sin(x + y)` for `|x| ≤ π/4`, `y` the tail of `x`.
fn k_sin(x: f64, y: f64, has_tail: bool) -> f64 {
    let z = x * x;
    let w = z * z;
    let r = S2 + z * (S3 + z * S4) + z * w * (S5 + z * S6);
    let v = z * x;
    if has_tail {
        x - ((z * (0.5 * y - v * r) - y) - v * S1)
    } else {
        x + v * (S1 + z * r)
    }
}

const C1: f64 = 4.166_666_666_666_660_190_37e-02;
const C2: f64 = -1.388_888_888_887_410_957_49e-03;
const C3: f64 = 2.480_158_728_947_672_941_78e-05;
const C4: f64 = -2.755_731_435_139_066_330_35e-07;
const C5: f64 = 2.087_572_321_298_174_827_90e-09;
const C6: f64 = -1.135_964_755_778_819_482_65e-11;

/// fdlibm `__cos`: `cos(x + y)` for `|x| ≤ π/4`.
fn k_cos(x: f64, y: f64) -> f64 {
    let z = x * x;
    let w = z * z;
    let r = z * (C1 + z * (C2 + z * C3)) + w * w * (C4 + z * (C5 + z * C6));
    let hz = 0.5 * z;
    let w = 1.0 - hz;
    w + (((1.0 - w) - hz) + (z * r - x * y))
}

const TOINT: f64 = 1.5 / f64::EPSILON;
const INVPIO2: f64 = std::f64::consts::FRAC_2_PI;
const PIO2_1: f64 = 1.570_796_326_734_125_614_17e+00;
const PIO2_1T: f64 = 6.077_100_506_506_192_249_32e-11;
const PIO2_2: f64 = 6.077_100_506_303_965_976_60e-11;
const PIO2_2T: f64 = 2.022_266_248_795_950_631_54e-21;
const PIO2_3: f64 = 2.022_266_248_711_166_455_80e-21;
const PIO2_3T: f64 = 8.478_427_660_368_899_569_97e-32;

/// `x = n·π/2 + (y0 + y1)` with `|y0 + y1| ≤ π/4` (FreeBSD msun
/// `__ieee754_rem_pio2`): the one-round fast paths for `|x| ≲ 9π/4`, then
/// the medium path for everything else. `x` is finite and at most 1e15, so
/// `n` fits. The fast paths are kept because they change results by an ulp
/// near `3π/4`, `5π/4`, … (LANGUAGE.md §15: bit-exact with msun).
fn rem_pio2(x: f64) -> (i64, f64, f64) {
    let hx = hi(x) as i32;
    let ix = hx & 0x7fff_ffff;
    // msun returns early for these n; the multiples near π/2, 3π/2, 2π
    // (cancellation) fall through to the medium path as in the C `goto`.
    let fast = if ix <= 0x400f_6a7a {
        match ix {
            _ if ix & 0xfffff == 0x921fb => None,
            _ if ix <= 0x4002_d97c => Some(1),
            _ => Some(2),
        }
    } else if ix <= 0x401c_463b {
        match ix {
            0x4012_d97c | 0x4019_21fb => None,
            _ if ix <= 0x4015_fdbc => Some(3),
            _ => Some(4),
        }
    } else {
        None
    };
    if let Some(n) = fast {
        let (m, mt) = (f64::from(n) * PIO2_1, f64::from(n) * PIO2_1T);
        return if hx > 0 {
            let z = x - m;
            let y0 = z - mt;
            (i64::from(n), y0, (z - y0) - mt)
        } else {
            let z = x + m;
            let y0 = z + mt;
            (-i64::from(n), y0, (z - y0) + mt)
        };
    }
    medium(x)
}

fn medium(x: f64) -> (i64, f64, f64) {
    let f = x * INVPIO2 + TOINT - TOINT;
    let n = f as i64;
    let mut r = x - f * PIO2_1;
    let mut w = f * PIO2_1T;
    let mut y0 = r - w;
    let ex = exponent(x);
    if ex - exponent(y0) > 16 {
        let t = r;
        w = f * PIO2_2;
        r = t - w;
        w = f * PIO2_2T - ((t - r) - w);
        y0 = r - w;
        if ex - exponent(y0) > 49 {
            let t = r;
            w = f * PIO2_3;
            r = t - w;
            w = f * PIO2_3T - ((t - r) - w);
            y0 = r - w;
        }
    }
    (n, y0, (r - y0) - w)
}

/// `|x| ≤ π/4` (high word `0x3fe921fb`).
fn within_pio4(x: f64) -> bool {
    hi(x) & 0x7fff_ffff <= 0x3fe9_21fb
}

pub fn sin(x: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    if within_pio4(x) {
        return if hi(x) & 0x7fff_ffff < 0x3e50_0000 { x } else { k_sin(x, 0.0, false) };
    }
    let (n, y0, y1) = rem_pio2(x);
    match n & 3 {
        0 => k_sin(y0, y1, true),
        1 => k_cos(y0, y1),
        2 => -k_sin(y0, y1, true),
        _ => -k_cos(y0, y1),
    }
}

pub fn cos(x: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    if within_pio4(x) {
        return if hi(x) & 0x7fff_ffff < 0x3e46_a09e { 1.0 } else { k_cos(x, 0.0) };
    }
    let (n, y0, y1) = rem_pio2(x);
    match n & 3 {
        0 => k_cos(y0, y1),
        1 => -k_sin(y0, y1, true),
        2 => -k_cos(y0, y1),
        _ => k_sin(y0, y1, true),
    }
}

/// `sin / cos` of one reduction; an odd quadrant is `-cos / sin`.
pub fn tan(x: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    if within_pio4(x) {
        return if hi(x) & 0x7fff_ffff < 0x3e40_0000 { x } else { k_sin(x, 0.0, false) / k_cos(x, 0.0) };
    }
    let (n, y0, y1) = rem_pio2(x);
    let (s, c) = (k_sin(y0, y1, true), k_cos(y0, y1));
    if n & 1 == 0 {
        s / c
    } else {
        -c / s
    }
}
