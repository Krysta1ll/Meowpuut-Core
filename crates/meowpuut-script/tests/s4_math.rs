//! S4: the deterministic math of LANGUAGE.md §15 (`fold::math`) against the
//! platform's correctly rounded or near-correct functions, as an oracle only,
//! and the total arithmetic of §6.5.

use meowpuut_script::fold::math;

/// Distance in units of the last place between two finite doubles.
fn ulps(a: f64, b: f64) -> u64 {
    let key = |x: f64| {
        let bits = x.to_bits() as i64;
        if bits < 0 { i64::MIN.wrapping_sub(bits) } else { bits }
    };
    key(a).abs_diff(key(b))
}

fn grid(lo: f64, hi: f64, n: u32) -> impl Iterator<Item = f64> {
    (0..=n).map(move |i| lo + (hi - lo) * f64::from(i) / f64::from(n))
}

fn close(name: &str, ours: impl Fn(f64) -> f64, oracle: impl Fn(f64) -> f64, xs: impl Iterator<Item = f64>, max: u64) {
    for x in xs {
        let (a, b) = (ours(x), oracle(x));
        assert!(ulps(a, b) <= max, "{name}({x:e}) = {a:e}, oracle {b:e} ({} ulps)", ulps(a, b));
    }
}

#[test]
fn transcendental_functions_match_the_oracle_within_a_few_ulps() {
    close("sin", math::sin, f64::sin, grid(-1000.0, 1000.0, 20_011), 2);
    close("cos", math::cos, f64::cos, grid(-1000.0, 1000.0, 20_011), 2);
    close("tan", math::tan, f64::tan, grid(-100.0, 100.0, 20_011), 4);
    close("sin small", math::sin, f64::sin, grid(-1e-6, 1e-6, 2001), 1);
    close("asin", math::asin, f64::asin, grid(-1.0, 1.0, 20_000), 2);
    close("acos", math::acos, f64::acos, grid(-1.0, 1.0, 20_000), 2);
    close("atan", math::atan, f64::atan, grid(-60.0, 60.0, 20_011), 2);
    close("atan far", math::atan, f64::atan, [1e10, -1e15, 1e-20, 3.0e5].into_iter(), 1);
    close("exp", math::exp, f64::exp, grid(-700.0, 700.0, 20_011), 2);
    close("exp small", math::exp, f64::exp, grid(-1.0, 1.0, 2001), 1);
    close("log", math::log, f64::ln, grid(1e-6, 1e6, 20_011), 2);
    close("log near 1", math::log, f64::ln, grid(0.5, 2.0, 2001), 1);
    close("log subnormal", math::log, f64::ln, [1e-310, 5e-324, 2.2e-308].into_iter(), 2);
    for y in grid(-30.0, 30.0, 601) {
        close("atan2", |x| math::atan2(y, x), |x| y.atan2(x), grid(-30.0, 30.0, 599), 4);
    }
}

/// LANGUAGE.md §15: `log` is bit-exact with FreeBSD msun `e_log.c` at commit
/// 79d5c5beab281b225e29ce6fbc6128de781ba244. Each pair (input bits, result
/// bits) was computed by compiling that C file unmodified (clang -O0
/// -ffp-contract=off, stub `math_private.h` word macros); the inputs hit
/// every branch: subnormal scaling, the |f| < 2^-20 fast path with k = 0
/// and k != 0, both sides of the `hx-0x6147a | 0x6b851-hx` split, the
/// x/2 normalisation, and the extremes. (A 2.3M-input run of the same
/// harness, random bits plus these edges, also matched bit for bit.)
#[test]
fn log_is_bit_exact_with_msun() {
    const GOLDEN: [(u64, u64); 38] = [
        (0x3ff0000000000000, 0x0000000000000000), (0x4000000000000000, 0x3fe62e42fefa39ef),
        (0x3fe0000000000000, 0xbfe62e42fefa39ef), (0x4024000000000000, 0x40026bb1bbb55516),
        (0x4005bf0a8b145769, 0x3ff0000000000000), (0x430c6bf526340000, 0x404144f69ff9ffc4),
        (0x3cd203af9ee75616, 0xc04144f69ff9ffc4), (0x3fb999999999999a, 0xc0026bb1bbb55515),
        (0x4008000000000000, 0x3ff193ea7aad030a), (0x3fe8000000000000, 0xbfd269621134db92),
        (0x3ff6666666666666, 0x3fd588c2d913348e), (0x3fe6666666666666, 0xbfd6d3c324e13f50),
        (0x3ff4000000000000, 0x3fcc8ff7c79a9a22), (0x0000000000000001, 0xc0874385446d71c3),
        (0x000012688b70e62b, 0xc0864e69394d9508), (0x0010000000000000, 0xc086232bdd7abcd2),
        (0x7fefffffffffffff, 0x40862e42fefa39ef), (0x3ff0000000400000, 0x3e0fffffffc00000),
        (0x3fefffffff800000, 0xbe10000000200000), (0x3ff0000080000000, 0x3e9fffff800002ab),
        (0x4000000008000000, 0x3fe62e430efa39eb), (0x3fdffffff0000000, 0xbfe62e430efa39f3),
        (0x3ff000010c6f7a0b, 0x3eb0c6f713f33a1d), (0x3feffffde7210be9, 0xbeb0c6f82d74d230),
        (0x3ff4cccccccccccd, 0x3fd0ca937be1b9dc), (0x3ff6b851eb851eb8, 0x3fd6712984ec8f15),
        (0x3ff6147ae147ae14, 0x3fd49d041be0ce30), (0x3ff6147a12345678, 0x3fd49d01c3a8b2b3),
        (0x4006147a12345678, 0x3ff03e61f06749a4), (0x3ff6147b12345678, 0x3fd49d04a9b028ad),
        (0x4006147b12345678, 0x3ff03e62a9e92723), (0x3ff6b85012345678, 0x3fd671244fa3d56c),
        (0x4006b85012345678, 0x3ff0b36a93661253), (0x3ff6b85112345678, 0x3fd6712720c4739e),
        (0x4006b85112345678, 0x3ff0b36b47ae39df),
        // Each of these differs by one ulp with the previous musl formula.
        (0x3ff00000c28d2ad5, 0x3ea851a4c6c5c1ec), (0x3ff6a09cb0efda25, 0x3fd62e3e295eb34d),
        (0x3fd600008e766f55, 0xbff115dfa6d72fae),
    ];
    for (x, want) in GOLDEN {
        let got = math::log(f64::from_bits(x)).to_bits();
        assert_eq!(got, want, "log({:e}) = {got:016x}, msun {want:016x}", f64::from_bits(x));
    }
    assert_eq!(math::log(0.0), f64::NEG_INFINITY);
    assert_eq!(math::log(f64::INFINITY), f64::INFINITY);
    assert!(math::log(-1.0).is_nan() && math::log(f64::NAN).is_nan());
}

/// LANGUAGE.md §15 for `__rem_pio2`: msun's one-round fast paths (|x| ≲ 9π/4) give
/// different last bits than the medium path near 3π/4 and 5π/4, so they are
/// ported. Goldens from msun `s_sin.c`/`s_cos.c` at the same commit and
/// harness as `log`; 1.47M inputs below 2^20·π/2 matched bit for bit.
#[test]
fn sin_cos_reduction_is_bit_exact_with_msun() {
    const GOLDEN: [(u64, u64, u64); 7] = [
        (0x400f6a7ad828fe84, 0xbfe6a0a054fb98aa, 0xbfe6a09c7802b4b8), // ~5π/4, fast path n = 2
        (0x4002d97c7f3321d4, 0x3fe6a09e667f3bc7, 0xbfe6a09e667f3bd2), // ~3π/4, n = 1
        (0x3fe921fb54442d11, 0x3fe6a09e667f3bc7, 0x3fe6a09e667f3bd2), // just above π/4
        (0x4012d97c7f3321d2, 0xbff0000000000000, 0xbcaa79394c9e8a0a), // 3π/2: medium path
        (0x401921fb54442d18, 0xbcb1a62633145c07, 0x3ff0000000000000), // 2π: medium path
        (0xc016000000000000, 0x3fe693c94e0ab057, 0x3fe6ad6c3c07d448), // -5.5, n = -4
        (0x401c000000000000, 0x3fe50608c26d0a08, 0x3fe81ff79ed92017), // 7.0, n = 4
    ];
    for (x, s, c) in GOLDEN {
        let v = f64::from_bits(x);
        assert_eq!(math::sin(v).to_bits(), s, "sin({v:e})");
        assert_eq!(math::cos(v).to_bits(), c, "cos({v:e})");
    }
}

#[test]
fn exp_enters_the_msun_polynomial_at_the_small_argument_threshold() {
    // The high word selects the polynomial for this entire bin on either
    // side of zero. The low word puts 1 + x near a rounding midpoint.
    for (input, expected) in [
        (0x3e30_0000_0790_0000, 0x3ff0_0000_0100_0001),
        (0xbe30_0000_0410_0000, 0x3fef_ffff_fe00_0000),
    ] {
        assert_eq!(math::exp(f64::from_bits(input)).to_bits(), expected);
    }
}

#[test]
fn pow_is_exact_for_small_integer_exponents_and_close_otherwise() {
    assert_eq!(math::pow(2.0, 10.0), 1024.0);
    assert_eq!(math::pow(-3.0, 3.0), -27.0);
    assert_eq!(math::pow(2.0, -2.0), 0.25);
    assert_eq!(math::pow(5.0, 0.0), 1.0);
    for x in grid(0.01, 50.0, 997) {
        for y in grid(-5.0, 5.0, 101) {
            let (a, b) = (math::pow(x, y), x.powf(y));
            assert!((a - b).abs() <= 1e-13 * b.abs(), "pow({x}, {y}) = {a}, oracle {b}");
        }
    }
    let (a, b) = (math::pow(-2.0, 65.0), (-2.0f64).powf(65.0));
    assert!((a - b).abs() <= 1e-13 * b.abs(), "odd integer power of a negative base keeps the sign");
    assert!(math::pow(-8.0, 0.5).is_nan(), "a negative base with a fractional exponent has no value");
    assert_eq!(math::pow(0.0, 3.5), 0.0);
}

#[test]
fn edge_values_follow_total_arithmetic() {
    assert_eq!(math::total(f64::NAN), 0.0);
    assert_eq!(math::total(f64::INFINITY), 1e15);
    assert_eq!(math::total(-1e300), -1e15);
    assert_eq!(math::total(math::log(0.0)), -1e15);
    assert_eq!(math::total(math::log(-2.0)), 0.0);
    assert_eq!(math::total(math::exp(1000.0)), 1e15);
    assert_eq!(math::total(math::asin(1.5)), 0.0);
    assert_eq!(math::acos(1.0), 0.0);
    assert_eq!(math::acos(-1.0), std::f64::consts::PI);
    assert_eq!(math::asin(-1.0), -std::f64::consts::FRAC_PI_2);
    assert_eq!(math::atan2(0.0, 0.0), 0.0);
    assert_eq!(math::atan2(1.0, 0.0), std::f64::consts::FRAC_PI_2);
    assert_eq!(math::sin(f64::NAN), 0.0);
}

#[test]
fn huge_arguments_stay_deterministic_and_in_range() {
    // Reduction past 2^20·π/2 is the three-part Cody–Waite path
    // (SPEC_NOTES 89): not exact, but a pure function of the input.
    for x in [1.7e6, 3.3e9, 1e12, 9.99e14, 1e15, -1e15] {
        let (s, c) = (math::sin(x), math::cos(x));
        assert_eq!(s.to_bits(), math::sin(x).to_bits());
        assert_eq!(c.to_bits(), math::cos(x).to_bits());
        assert!(s.abs() <= 1.0 && c.abs() <= 1.0, "sin/cos({x}) out of range");
        assert!((s * s + c * c - 1.0).abs() < 1e-12);
    }
}
