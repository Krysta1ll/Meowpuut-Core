//! Deterministic Q32.32 fixed-point arithmetic and integer value noise.
//!
//! No floating-point type or instruction is used anywhere here, guaranteeing
//! bit-for-bit identical grids across arm64, x86_64, and wasm32.

/// Signed Q32.32 fixed-point value (`1.0 == 1 << 32`).
pub type Fx = i64;

pub const SHIFT: u32 = 32;
pub const ONE: Fx = 1i64 << SHIFT;
pub const HALF: Fx = 1i64 << (SHIFT - 1);
pub const ZERO: Fx = 0;

pub const PI: Fx = 13_493_037_705; // round(pi * 2^32)
pub const TAU: Fx = 26_986_075_409; // round(2*pi * 2^32)
pub const HALF_PI: Fx = 6_746_518_852; // round(pi/2 * 2^32)
pub const INV_HALF_PI_APPROX: Fx = 2_734_237_913; // round((1 / 1.5708) * 2^32)
pub const LN2: Fx = 2_977_044_472; // round(ln(2) * 2^32)

#[inline]
pub const fn from_i32(v: i32) -> Fx {
    (v as i64) << SHIFT
}

#[inline]
pub const fn rat(num: i64, den: i64) -> Fx {
    (((num as i128) << SHIFT) / (den as i128)) as Fx
}

#[inline]
pub const fn milli(m: i64) -> Fx {
    rat(m, 1_000)
}

#[inline]
pub const fn micro(u: i64) -> Fx {
    rat(u, 1_000_000)
}

#[inline]
pub const fn mul(a: Fx, b: Fx) -> Fx {
    let prod = (a as i128) * (b as i128);
    ((prod + if prod >= 0 { 1i128 << 31 } else { -(1i128 << 31) }) >> SHIFT) as Fx
}

#[inline]
pub const fn div(a: Fx, b: Fx) -> Fx {
    if b == 0 {
        return 0;
    }
    (((a as i128) << SHIFT) / (b as i128)) as Fx
}

#[inline]
pub const fn floor_fx(x: Fx) -> Fx {
    x & !(ONE - 1)
}

#[inline]
pub const fn ceil_fx(x: Fx) -> Fx {
    let f = floor_fx(x);
    if f == x { x } else { f.saturating_add(ONE) }
}

#[inline]
pub const fn floor_i32(x: Fx) -> i32 {
    (x >> SHIFT) as i32
}

#[inline]
pub const fn ceil_i32(x: Fx) -> i32 {
    (ceil_fx(x) >> SHIFT) as i32
}

#[inline]
pub const fn trunc_i32(x: Fx) -> i32 {
    if x >= 0 { (x >> SHIFT) as i32 } else { -((-x >> SHIFT) as i32) }
}

/// JavaScript `Math.round`: halves go toward +infinity.
#[inline]
pub const fn round_i32(x: Fx) -> i32 {
    ((x.saturating_add(HALF)) >> SHIFT) as i32
}

/// Swift `.rounded()`: halves away from zero.
#[inline]
pub const fn round_ties_away_i32(x: Fx) -> i32 {
    if x >= 0 {
        ((x.saturating_add(HALF)) >> SHIFT) as i32
    } else {
        - (((-x).saturating_add(HALF)) >> SHIFT) as i32
    }
}

#[inline]
pub const fn round_fx(x: Fx) -> Fx {
    from_i32(round_i32(x))
}

/// Snap `y` to a multiple of `step` (`round(y / step) * step`).
#[inline]
pub const fn q(y: Fx, step: Fx) -> Fx {
    if step <= 0 {
        return y;
    }
    mul(from_i32(round_i32(div(y, step))), step)
}

/// Non-negative Euclidean modulo for positive `m`.
#[inline]
pub const fn mod_fx(a: Fx, m: Fx) -> Fx {
    if m <= 0 {
        return 0;
    }
    let r = a % m;
    if r < 0 { r + m } else { r }
}

/// Exact integer square root in Q32.32 (`x >= 0`).
#[inline]
pub fn sqrt(x: Fx) -> Fx {
    if x <= 0 {
        return 0;
    }
    (((x as u64 as u128) << SHIFT).isqrt()) as Fx
}

/// Exact integer hypotenuse `sqrt(dx^2 + dy^2)` in Q32.32.
#[inline]
pub fn hypot(dx: Fx, dy: Fx) -> Fx {
    let ax = dx.unsigned_abs() as u128;
    let ay = dy.unsigned_abs() as u128;
    (ax * ax + ay * ay).isqrt().min(i64::MAX as u128) as Fx
}

/// Deterministic sine in Q32.32 (11th-degree odd polynomial on `[-pi/2, pi/2]`).
pub fn sin(x: Fx) -> Fx {
    let mut r = mod_fx(x, TAU);
    if r > PI {
        r -= TAU;
    }
    if r > HALF_PI {
        r = PI - r;
    } else if r < -HALF_PI {
        r = -PI - r;
    }
    // Evaluate in Q60 for zero intermediate precision loss.
    let z = (r as i128) << 28;
    let z2 = (z * z) >> 60;
    const C3: i128 = -192_153_584_101_141_163; // -1/6 * 2^60
    const C5: i128 = 9_607_679_205_057_058; // 1/120 * 2^60
    const C7: i128 = -228_754_266_787_073; // -1/5040 * 2^60
    const C9: i128 = 3_177_142_594_265; // 1/362880 * 2^60
    const C11: i128 = -28_883_114_493; // -1/39916800 * 2^60
    let mut poly = C11;
    poly = C9 + ((poly * z2) >> 60);
    poly = C7 + ((poly * z2) >> 60);
    poly = C5 + ((poly * z2) >> 60);
    poly = C3 + ((poly * z2) >> 60);
    let out_q60 = z + ((z * ((poly * z2) >> 60)) >> 60);
    ((out_q60 + (1i128 << 27)) >> 28).clamp(-ONE as i128, ONE as i128) as Fx
}

#[inline]
pub fn cos(x: Fx) -> Fx {
    sin(x.saturating_add(HALF_PI))
}

/// Deterministic `atan(t)` for `t >= 0` in Q32.32, using two-step range reduction.
fn atan_pos(mut t: Fx) -> Fx {
    const TAN_PI_6: Fx = 2_479_700_525; // tan(pi/6)
    const TAN_PI_12: Fx = 1_150_822_255; // tan(pi/12)
    const PI_6: Fx = 2_248_839_617; // pi/6
    let mut inv = false;
    if t > ONE {
        t = div(ONE, t);
        inv = true;
    }
    let mut shift_angle = 0i64;
    if t > TAN_PI_12 {
        t = div(t - TAN_PI_6, ONE + mul(t, TAN_PI_6));
        shift_angle = PI_6;
    }
    let z = (t as i128) << 28;
    let z2 = (z * z) >> 60;
    const A3: i128 = -384_307_168_202_282_325; // -1/3 * 2^60
    const A5: i128 = 230_584_300_921_369_395; // 1/5 * 2^60
    const A7: i128 = -164_703_072_086_692_425; // -1/7 * 2^60
    const A9: i128 = 128_102_389_400_760_775; // 1/9 * 2^60
    let mut poly = A9;
    poly = A7 + ((poly * z2) >> 60);
    poly = A5 + ((poly * z2) >> 60);
    poly = A3 + ((poly * z2) >> 60);
    let atan_z = z + ((z * ((poly * z2) >> 60)) >> 60);
    let a = shift_angle + (((atan_z + (1i128 << 27)) >> 28) as Fx);
    if inv { HALF_PI - a } else { a }
}

/// Deterministic `asin(x)` for `x in [-1, 1]` in Q32.32.
pub fn asin(x: Fx) -> Fx {
    let c = x.clamp(-ONE, ONE);
    if c == ONE {
        return HALF_PI;
    }
    if c == -ONE {
        return -HALF_PI;
    }
    let denom = sqrt(ONE - mul(c, c));
    if denom <= 0 {
        return if c >= 0 { HALF_PI } else { -HALF_PI };
    }
    let ratio = div(c.abs(), denom);
    let a = atan_pos(ratio);
    if c < 0 { -a } else { a }
}

/// Deterministic natural logarithm `ln(x)` for `x > 0` in Q32.32.
pub fn ln(x: Fx) -> Fx {
    if x <= 0 {
        return i64::MIN / 2;
    }
    let ux = x as u64;
    let lz = ux.leading_zeros() as i32;
    // Value is ux * 2^-32; MSB position relative to bit 32 gives integer exponent k.
    let mut k = 31 - lz;
    let mut m_q60 = if lz >= 3 {
        (ux as u128) << (lz - 3) // [1.0, 2.0) in Q60 (bit 60 is 1)
    } else {
        (ux as u128) >> (3 - lz)
    };
    const SQRT2_Q60: u128 = 1_629_267_041_987_594_920; // sqrt(2) * 2^60
    if m_q60 >= SQRT2_Q60 {
        m_q60 >>= 1;
        k += 1;
    }
    let one_q60 = 1i128 << 60;
    let m_s = m_q60 as i128;
    let u = ((m_s - one_q60) << 60) / (m_s + one_q60); // |u| <= (sqrt(2)-1)/(sqrt(2)+1) < 0.1716
    let u2 = (u * u) >> 60;
    let mut p = one_q60 / 11;
    p = one_q60 / 9 + ((p * u2) >> 60);
    p = one_q60 / 7 + ((p * u2) >> 60);
    p = one_q60 / 5 + ((p * u2) >> 60);
    p = one_q60 / 3 + ((p * u2) >> 60);
    p = one_q60 + ((p * u2) >> 60);
    let ln_m_q60 = 2 * ((u * p) >> 60);
    let ln_m = ((ln_m_q60 + (1i128 << 27)) >> 28) as Fx;
    (k as i64) * LN2 + ln_m
}

/// Deterministic `exp(x)` in Q32.32.
pub fn exp(x: Fx) -> Fx {
    if x <= from_i32(-24) {
        return 0;
    }
    if x >= from_i32(30) {
        return i64::MAX / 2;
    }
    let k = round_i32(div(x, LN2));
    let r = x - (k as i64) * LN2; // |r| <= ln(2)/2 < 0.3466
    let z = (r as i128) << 28; // Q60
    let one_q60 = 1i128 << 60;
    let mut term = one_q60 / 40_320; // 1/8!
    term = one_q60 / 5_040 + ((term * z) >> 60);
    term = one_q60 / 720 + ((term * z) >> 60);
    term = one_q60 / 120 + ((term * z) >> 60);
    term = one_q60 / 24 + ((term * z) >> 60);
    term = one_q60 / 6 + ((term * z) >> 60);
    term = one_q60 / 2 + ((term * z) >> 60);
    term = one_q60 + ((term * z) >> 60);
    let er_q60 = one_q60 + ((term * z) >> 60);
    let shifted = if k >= 0 {
        er_q60.checked_shl(k as u32).unwrap_or(i128::MAX >> 4)
    } else {
        er_q60 >> ((-k) as u32)
    };
    ((shifted + (1i128 << 27)) >> 28).min(i64::MAX as i128) as Fx
}

/// Deterministic `pow(base, p)` in Q32.32 for `base >= 0`.
#[inline]
pub fn pow(base: Fx, p: Fx) -> Fx {
    if p == 0 {
        return ONE;
    }
    if base <= 0 {
        return 0;
    }
    if base == ONE {
        return ONE;
    }
    exp(mul(p, ln(base)))
}

/// Exact 32-bit wrapping hash of `(x, y)` into `[0, 1)` in Q32.32 (zero error vs JS `h2`).
#[inline]
pub const fn h2(x: i32, y: i32) -> Fx {
    let mut n = x.wrapping_mul(374_761_393).wrapping_add(y.wrapping_mul(668_265_263));
    n = (n ^ (((n as u32) >> 13) as i32)).wrapping_mul(1_274_126_177);
    let u = (n ^ (((n as u32) >> 16) as i32)) as u32;
    u as Fx
}

#[inline]
pub const fn to_i32_js(x: Fx) -> i32 {
    let v = trunc_i32(x);
    v
}

#[inline]
pub const fn h2_fx(x: Fx, y: Fx) -> Fx {
    h2(to_i32_js(x), to_i32_js(y))
}

/// 1D cubic Hermite value noise.
#[inline]
pub const fn n1(x: Fx, s: i32) -> Fx {
    let fl = floor_fx(x);
    let i = floor_i32(x);
    let f = x - fl;
    let u = mul(mul(f, f), from_i32(3) - 2 * f);
    mul(h2(i, s), ONE - u) + mul(h2(i.wrapping_add(1), s), u)
}

/// Three-octave 1D fBm (`0.58 * n1(x, s) + 0.28 * n1(2.13x, s+7) + 0.14 * n1(4.7x, s+13)`).
#[inline]
pub const fn fbm1(x: Fx, s: i32) -> Fx {
    const W0: Fx = rat(58, 100);
    const W1: Fx = rat(28, 100);
    const W2: Fx = rat(14, 100);
    const F1: Fx = rat(213, 100);
    const F2: Fx = rat(47, 10);
    mul(n1(x, s), W0)
        + mul(n1(mul(x, F1), s.wrapping_add(7)), W1)
        + mul(n1(mul(x, F2), s.wrapping_add(13)), W2)
}

/// 2D cubic Hermite value noise (`s * 57` x-offset).
#[inline]
pub const fn n2(x: Fx, y: Fx, s: i32) -> Fx {
    let fx0 = floor_fx(x);
    let fy0 = floor_fx(y);
    let xi = floor_i32(x);
    let yi = floor_i32(y);
    let xf = x - fx0;
    let yf = y - fy0;
    let u = mul(mul(xf, xf), from_i32(3) - 2 * xf);
    let v = mul(mul(yf, yf), from_i32(3) - 2 * yf);
    let sx = s.wrapping_mul(57);
    let a = h2(xi.wrapping_add(sx), yi);
    let b = h2(xi.wrapping_add(1).wrapping_add(sx), yi);
    let c = h2(xi.wrapping_add(sx), yi.wrapping_add(1));
    let d = h2(xi.wrapping_add(1).wrapping_add(sx), yi.wrapping_add(1));
    let ab = mul(a, ONE - u) + mul(b, u);
    let cd = mul(c, ONE - u) + mul(d, u);
    mul(ab, ONE - v) + mul(cd, v)
}

/// Web scene integer fleck hash (`scenes.js:394`).
#[inline]
pub const fn web_noise(i: i32, salt: i32) -> Fx {
    let mut n = i.wrapping_add(salt.wrapping_mul(911)).wrapping_mul(0x045d_9f3b);
    n = (n ^ (((n as u32) >> 16) as i32)).wrapping_mul(0x045d_9f3b);
    let u = (n ^ (((n as u32) >> 16) as i32)) as u32;
    u as Fx
}

pub const BAYER_16: [Fx; 16] = {
    let order: [i64; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    let mut out = [0i64; 16];
    let mut idx = 0;
    while idx < 16 {
        out[idx] = ((order[idx] * 2 + 1) << SHIFT) / 32;
        idx += 1;
    }
    out
};

#[inline]
pub const fn bayer(x: i32, y: i32) -> Fx {
    BAYER_16[(((y & 3) * 4) + (x & 3)) as usize]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SeamGrain {
    Bayer = 0,
    Rows = 1,
    Cols = 2,
    Noise = 3,
}

#[inline]
pub const fn seam_threshold(grain: SeamGrain, x: i32, y: i32) -> Fx {
    match grain {
        SeamGrain::Bayer => bayer(x, y),
        SeamGrain::Rows => {
            mul(rat(42, 100), h2(3, y))
                + mul(rat(58, 100), h2((x.wrapping_add(y.wrapping_mul(5))) >> 2, y.wrapping_add(50)))
        }
        SeamGrain::Cols => {
            rat(8, 100) + mul(rat(67, 100), h2(x, 7)) + mul(rat(25, 100), bayer(x, y))
        }
        SeamGrain::Noise => h2(x, y.wrapping_add(900)),
    }
}
