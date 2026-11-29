//! Noise anchored to whole numbers, so the world never shimmers: the same cell
//! of the world always gets the same answer. Pure functions, no state (the
//! prototype's "noise"; Kotlin `GlyphNoise`).
//!
//! Integer arithmetic wraps exactly as the JVM's and JavaScript's 32-bit
//! arithmetic does, so the hashes are bit-for-bit the prototype's.

/// A hash of two whole numbers into [0, 1).
#[must_use]
pub fn h2(x: i32, y: i32) -> f64 {
    let mut n = x.wrapping_mul(374_761_393).wrapping_add(y.wrapping_mul(668_265_263));
    n = (n ^ ((n as u32) >> 13) as i32).wrapping_mul(1_274_126_177);
    f64::from((n ^ ((n as u32) >> 16) as i32) as u32) / 4_294_967_296.0
}

/// One-dimensional value noise.
#[must_use]
pub fn n1(x: f64, s: i32) -> f64 {
    let fl = x.floor();
    let i = fl as i32;
    let f = x - fl;
    let u = f * f * (3.0 - 2.0 * f);
    h2(i, s) * (1.0 - u) + h2(i.wrapping_add(1), s) * u
}

/// Three octaves of [`n1`].
#[must_use]
pub fn fbm1(x: f64, s: i32) -> f64 {
    n1(x, s) * 0.58 + n1(x * 2.13, s.wrapping_add(7)) * 0.28 + n1(x * 4.7, s.wrapping_add(13)) * 0.14
}

/// Two-dimensional value noise; `s` picks one of many independent fields.
#[must_use]
pub fn n2(x: f64, y: f64, s: i32) -> f64 {
    let fx = x.floor();
    let fy = y.floor();
    let xi = fx as i32;
    let yi = fy as i32;
    let xf = x - fx;
    let yf = y - fy;
    let u = xf * xf * (3.0 - 2.0 * xf);
    let v = yf * yf * (3.0 - 2.0 * yf);
    let sx = s.wrapping_mul(57);
    let a = h2(xi.wrapping_add(sx), yi);
    let b = h2(xi.wrapping_add(1).wrapping_add(sx), yi);
    let c = h2(xi.wrapping_add(sx), yi.wrapping_add(1));
    let d = h2(xi.wrapping_add(1).wrapping_add(sx), yi.wrapping_add(1));
    (a * (1.0 - u) + b * u) * (1.0 - v) + (c * (1.0 - u) + d * u) * v
}

/// `y` snapped to a multiple of `step`.
#[must_use]
pub fn q(y: f64, step: f64) -> f64 {
    (y / step + 0.5).floor() * step
}

/// JavaScript's `Math.round`: halves go up. Saturates like the JVM's `toInt`.
#[must_use]
pub fn round(x: f64) -> i32 {
    (x + 0.5).floor() as i32
}

/// A true modulo of doubles: never negative for a positive `m`.
#[must_use]
pub fn modf(a: f64, m: f64) -> f64 {
    ((a % m) + m) % m
}

/// A true modulo of integers: never negative; 0 for a modulus that is not positive.
#[must_use]
pub fn modi(a: i32, m: i32) -> i32 {
    if m <= 0 {
        0
    } else {
        a.rem_euclid(m)
    }
}

/// `Math.floorDiv` for a positive divisor; 0 for a divisor that is not positive.
#[must_use]
pub fn floor_div(a: i32, b: i32) -> i32 {
    if b <= 0 {
        0
    } else {
        a.div_euclid(b)
    }
}

/// The 4x4 ordered-dither thresholds (the prototype's `BAYER`).
pub const BAYER: [f64; 16] = {
    let order = [0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0];
    let mut out = [0.0; 16];
    let mut i = 0;
    while i < 16 {
        out[i] = (order[i] + 0.5) / 16.0;
        i += 1;
    }
    out
};

/// The Bayer threshold at whole-number block `(x, y)`.
#[must_use]
pub fn bayer(x: i32, y: i32) -> f64 {
    BAYER[((y & 3) * 4 + (x & 3)) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= 1e-12, "{a} != {b}");
    }

    /// The values below were read from the browser prototype (Kotlin `GlyphNoiseTest`).
    #[test]
    fn matches_the_prototype() {
        close(h2(3, 5), 0.094_906_086_800_619_96);
        close(h2(-7, 12), 0.405_482_702_190_056_44);
        close(h2(123_456, -98_765), 0.766_005_582_176_148_9);
        close(n1(2.3, 4), 0.076_229_720_231_145_6);
        close(n1(-5.75, 9), 0.789_548_425_644_170_5);
        close(fbm1(7.9, 9), 0.347_250_534_722_624_2);
        close(n2(1.5, 2.5, 3), 0.611_711_585_603_188_7);
        close(n2(-3.2, 40.7, 31), 0.264_882_354_071_211_97);
        assert_eq!(q(13.4, 4.0), 12.0);
        assert_eq!(q(-3.0, 2.0), -2.0);
    }

    #[test]
    fn hash_stays_in_the_unit_interval() {
        for x in -50..=50 {
            for y in -50..=50 {
                let v = h2(x, y);
                assert!((0.0..1.0).contains(&v));
            }
        }
        for v in [h2(i32::MAX, i32::MIN), h2(i32::MIN, -1), n1(f64::NAN, 3), n2(1e300, -1e300, i32::MAX)] {
            assert!(v.is_nan() || (0.0..=1.0).contains(&v));
        }
    }

    #[test]
    fn rounding_and_modulo_follow_javascript_and_math_not_the_operator() {
        assert_eq!(round(2.5), 3);
        assert_eq!(round(-2.5), -2);
        assert_eq!(modf(-1.0, 3.0), 2.0);
        assert_eq!(modi(-1, 3), 2);
        assert_eq!(modi(7, 3), 1);
        assert_eq!(modi(5, 0), 0);
        assert_eq!(floor_div(-1, 4), -1);
        assert_eq!(floor_div(i32::MIN, 1), i32::MIN);
    }
}
