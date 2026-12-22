//! `exp`, `log` (fdlibm) and `pow` built on them.

// The coefficients keep fdlibm's published digits, so each can be compared
// with the source line by line; the extra digits round to the same `f64`.
// Where fdlibm's constant is exactly a `std::f64::consts` value, that is used.
#![allow(clippy::excessive_precision)]

use super::{hi, lo};

const LN2HI: f64 = 6.931_471_803_691_238_164_90e-01;
const LN2LO: f64 = 1.908_214_929_270_587_700_02e-10;
const INVLN2: f64 = std::f64::consts::LOG2_E;
const P1: f64 = 1.666_666_666_666_660_190_37e-01;
const P2: f64 = -2.777_777_777_701_559_338_42e-03;
const P3: f64 = 6.613_756_321_437_934_361_17e-05;
const P4: f64 = -1.653_390_220_546_525_153_90e-06;
const P5: f64 = 4.138_136_797_057_238_460_39e-08;

/// `x · 2^n`, exactly (musl `scalbn`).
fn scalbn(x: f64, n: i32) -> f64 {
    let two_1023 = f64::from_bits(0x7fe0_0000_0000_0000);
    let two_m969 = f64::from_bits(0x0360_0000_0000_0000);
    let (mut y, mut n) = (x, n);
    if n > 1023 {
        y *= two_1023;
        n -= 1023;
        if n > 1023 {
            y *= two_1023;
            n = (n - 1023).min(1023);
        }
    } else if n < -1022 {
        y *= two_m969;
        n += 1022 - 53;
        if n < -1022 {
            y *= two_m969;
            n = (n + 1022 - 53).max(-1022);
        }
    }
    y * f64::from_bits(((0x3ff + n) as u64) << 52)
}

pub fn exp(x: f64) -> f64 {
    if x.is_nan() {
        return 0.0;
    }
    if x > 709.782_712_893_383_973_096 {
        return f64::INFINITY;
    }
    if x < -745.133_219_101_941_108_42 {
        return 0.0;
    }
    let hx = hi(x) & 0x7fff_ffff;
    let negative = hi(x) >> 31 != 0;
    let (hi_part, lo_part, k, x) = if hx > 0x3fd6_2e42 {
        let k = if hx >= 0x3ff0_a2b2 {
            (INVLN2 * x + if negative { -0.5 } else { 0.5 }) as i32
        } else if negative {
            -1
        } else {
            1
        };
        let hi_part = x - f64::from(k) * LN2HI;
        let lo_part = f64::from(k) * LN2LO;
        (hi_part, lo_part, k, hi_part - lo_part)
    } else if hx >= 0x3e30_0000 {
        (x, 0.0, 0, x)
    } else {
        return 1.0 + x;
    };
    let xx = x * x;
    let c = x - xx * (P1 + xx * (P2 + xx * (P3 + xx * (P4 + xx * P5))));
    let y = 1.0 + (x * c / (2.0 - c) - lo_part + hi_part);
    if k == 0 {
        y
    } else {
        scalbn(y, k)
    }
}

const LG1: f64 = 6.666_666_666_666_735_130e-01;
const LG2: f64 = 3.999_999_999_940_941_908e-01;
const LG3: f64 = 2.857_142_874_366_239_149e-01;
const LG4: f64 = 2.222_219_843_214_978_396e-01;
const LG5: f64 = 1.818_357_216_161_805_012e-01;
const LG6: f64 = 1.531_383_769_920_937_332e-01;
const LG7: f64 = 1.479_819_860_511_658_591e-01;

/// Natural logarithm, a line-for-line port of FreeBSD msun `e_log.c` at
/// commit `79d5c5be…` (LANGUAGE.md §15): the same branches, the same evaluation
/// order, so every numeric result is that file's bit pattern (`tests/s4_math.rs`
/// pins goldens computed from the C source). `log(0)` is −∞ and a negative
/// argument NaN; total arithmetic turns them into −1e15 and 0 (§6.5).
pub fn log(x: f64) -> f64 {
    let mut x = x;
    // msun keeps the high word signed: `hx < 0x00100000` also catches
    // every negative argument.
    let mut hx = hi(x) as i32;
    let mut k: i32 = 0;
    if hx < 0x0010_0000 {
        if ((hx & 0x7fff_ffff) as u32 | lo(x)) == 0 {
            return f64::NEG_INFINITY;
        }
        if hx < 0 {
            return f64::NAN;
        }
        k -= 54;
        x *= f64::from_bits(0x4350_0000_0000_0000);
        hx = hi(x) as i32;
    }
    if hx >= 0x7ff0_0000 {
        return x + x;
    }
    k += (hx >> 20) - 1023;
    hx &= 0x000f_ffff;
    let i = (hx + 0x95f64) & 0x0010_0000;
    // Normalise x or x/2 into [sqrt(2)/2, sqrt(2)).
    let x = f64::from_bits((u64::from((hx | (i ^ 0x3ff0_0000)) as u32) << 32) | u64::from(lo(x)));
    k += i >> 20;
    let f = x - 1.0;
    let dk = f64::from(k);
    if (0x000f_ffff & (2 + hx)) < 3 {
        // -2^-20 <= f < 2^-20
        if f == 0.0 {
            return if k == 0 { 0.0 } else { dk * LN2HI + dk * LN2LO };
        }
        let r = f * f * (0.5 - 0.333_333_333_333_333_33 * f);
        return if k == 0 { f - r } else { dk * LN2HI - ((r - dk * LN2LO) - f) };
    }
    let s = f / (2.0 + f);
    let z = s * s;
    let w = z * z;
    let t1 = w * (LG2 + w * (LG4 + w * LG6));
    let t2 = z * (LG1 + w * (LG3 + w * (LG5 + w * LG7)));
    let r = t2 + t1;
    if ((hx - 0x6147a) | (0x6b851 - hx)) > 0 {
        let hfsq = 0.5 * f * f;
        if k == 0 {
            f - (hfsq - s * (hfsq + r))
        } else {
            dk * LN2HI - ((hfsq - (s * (hfsq + r) + dk * LN2LO)) - f)
        }
    } else if k == 0 {
        f - s * (f - r)
    } else {
        dk * LN2HI - ((s * (f - r) - dk * LN2LO) - f)
    }
}

/// `x^y`. An integer exponent up to 64 in size is exact repeated
/// multiplication; otherwise `exp(y · log|x|)` with the sign of an odd
/// integer power. A negative base with a fractional exponent is NaN (0 after
/// total arithmetic); `0^y` is 0 for `y > 0` and +∞ (1e15) for `y < 0`.
pub fn pow(x: f64, y: f64) -> f64 {
    if y == 0.0 || x == 1.0 {
        return 1.0;
    }
    if x.is_nan() || y.is_nan() {
        return 0.0;
    }
    let integral = y.fract() == 0.0;
    if integral && y.abs() <= 64.0 {
        let mut n = y.abs() as u32;
        let (mut base, mut acc) = (x, 1.0);
        while n > 0 {
            if n & 1 == 1 {
                acc *= base;
            }
            base *= base;
            n >>= 1;
        }
        return if y < 0.0 { 1.0 / acc } else { acc };
    }
    if x == 0.0 {
        return if y > 0.0 { 0.0 } else { f64::INFINITY };
    }
    if x < 0.0 {
        if !integral {
            return f64::NAN;
        }
        let odd = (y * 0.5).fract() != 0.0;
        let magnitude = exp(y * log(-x));
        return if odd { -magnitude } else { magnitude };
    }
    exp(y * log(x))
}
