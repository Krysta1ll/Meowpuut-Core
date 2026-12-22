//! Colour functions of §11.3–§11.4: straight-alpha sRGB, channels `0..=1`.
//! Readings the specification leaves open are SPEC_NOTES 91.

use super::math::{self, total};
use super::ColorValue;

/// Every channel made total and clamped to `0..=1`.
pub(super) fn clamped(c: ColorValue) -> ColorValue {
    c.map(|x| total(x).clamp(0.0, 1.0))
}

/// Channel by channel, alpha included: `a·(1 − t) + b·t`.
pub(super) fn mix(a: ColorValue, b: ColorValue, t: f64) -> ColorValue {
    let mut out = [0.0; 4];
    for ((o, x), y) in out.iter_mut().zip(a).zip(b) {
        *o = x * (1.0 - t) + y * t;
    }
    clamped(out)
}

/// `hsl(h, s, l)`: `h` wraps into `0..1`, `s` and `l` are clamped; opaque.
pub(super) fn hsl(h: f64, s: f64, l: f64) -> ColorValue {
    let h = h - h.floor();
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h * 6.0;
    let x = c * (1.0 - ((hp - 2.0 * (hp / 2.0).floor()) - 1.0).abs());
    let (r, g, b) = match hp {
        hp if hp < 1.0 => (c, x, 0.0),
        hp if hp < 2.0 => (x, c, 0.0),
        hp if hp < 3.0 => (0.0, c, x),
        hp if hp < 4.0 => (0.0, x, c),
        hp if hp < 5.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    clamped([r + m, g + m, b + m, 1.0])
}

/// `shade(c, k)`: `k` in `-1..1`; above 0 mixes toward white, below 0
/// toward black, by `|k|`. Alpha is kept.
pub(super) fn shade(c: ColorValue, k: f64) -> ColorValue {
    let k = k.clamp(-1.0, 1.0);
    let ch = |x: f64| if k >= 0.0 { x + (1.0 - x) * k } else { x * (1.0 + k) };
    clamped([ch(c[0]), ch(c[1]), ch(c[2]), c[3]])
}

/// WCAG 2 relative luminance; alpha is ignored.
fn luminance(c: ColorValue) -> f64 {
    let lin = |x: f64| if x <= 0.040_45 { x / 12.92 } else { math::pow((x + 0.055) / 1.055, 2.4) };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// The WCAG contrast ratio, `1..=21`.
pub(super) fn contrast(a: ColorValue, b: ColorValue) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    total((la.max(lb) + 0.05) / (la.min(lb) + 0.05))
}

/// §11.4: `ratio` clamped to `1..=21`. `fg` when it already reaches it.
/// Otherwise the direction: toward the extreme on `fg`'s side of `bg`
/// (lighter goes to white) when that extreme reaches the ratio, else the
/// other one; when neither does, the extreme with the higher contrast.
/// Then exactly 8 bisections of the mixing amount; the result is the mix
/// at the smallest amount found that reaches the ratio. Alpha is `fg`'s.
pub(super) fn ensure_contrast(fg: ColorValue, bg: ColorValue, ratio: f64) -> ColorValue {
    let ratio = ratio.clamp(1.0, 21.0);
    if contrast(fg, bg) >= ratio {
        return fg;
    }
    let black = [0.0, 0.0, 0.0, fg[3]];
    let white = [1.0, 1.0, 1.0, fg[3]];
    let (first, second) = if luminance(fg) >= luminance(bg) { (white, black) } else { (black, white) };
    let target = if contrast(first, bg) >= ratio {
        first
    } else if contrast(second, bg) >= ratio {
        second
    } else if contrast(first, bg) >= contrast(second, bg) {
        return first;
    } else {
        return second;
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..8 {
        let mid = (lo + hi) / 2.0;
        if contrast(mix(fg, target, mid), bg) >= ratio {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    mix(fg, target, hi)
}
