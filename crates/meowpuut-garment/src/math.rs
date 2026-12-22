//! f64 vector maths with only `+ - * /` and `sqrt` (OUTFITS §2.3 rule 1):
//! IEEE 754 rounds those exactly, so every platform gets the same bits.

pub type V3 = [f64; 3];
/// Rows.
pub type M3 = [[f64; 3]; 3];

pub const ZERO: V3 = [0.0; 3];
pub const M3_ZERO: M3 = [[0.0; 3]; 3];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

/// `a + b * s`.
pub fn madd(a: V3, b: V3, s: f64) -> V3 {
    [a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s]
}

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn len2(a: V3) -> f64 {
    dot(a, a)
}

pub fn len(a: V3) -> f64 {
    len2(a).sqrt()
}

pub fn dist(a: V3, b: V3) -> f64 {
    len(sub(a, b))
}

/// The unit vector along `a`; zero stays zero (a degenerate normal has no
/// direction to give).
pub fn unit(a: V3) -> V3 {
    let l = len(a);
    if l == 0.0 {
        ZERO
    } else {
        scale(a, 1.0 / l)
    }
}

pub fn lerp(a: V3, b: V3, t: f64) -> V3 {
    madd(a, sub(b, a), t)
}

/// `s * a aᵀ` added to `m`.
pub fn add_outer(m: &mut M3, a: V3, s: f64) {
    for r in 0..3 {
        for c in 0..3 {
            m[r][c] += s * a[r] * a[c];
        }
    }
}

pub fn add_diag(m: &mut M3, s: f64) {
    m[0][0] += s;
    m[1][1] += s;
    m[2][2] += s;
}

/// `h⁻¹ f` for a symmetric positive definite `h` (every VBD block has the
/// inertia term on its diagonal), by the adjugate.
pub fn solve3(h: &M3, f: V3) -> V3 {
    let c0 = cross(h[1], h[2]);
    let c1 = cross(h[2], h[0]);
    let c2 = cross(h[0], h[1]);
    let det = dot(h[0], c0);
    let inv = 1.0 / det;
    [
        (c0[0] * f[0] + c1[0] * f[1] + c2[0] * f[2]) * inv,
        (c0[1] * f[0] + c1[1] * f[1] + c2[1] * f[2]) * inv,
        (c0[2] * f[0] + c1[2] * f[1] + c2[2] * f[2]) * inv,
    ]
}

/// An affine transform: three rows of `[r r r t]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M34(pub [[f64; 4]; 3]);

impl M34 {
    pub const IDENTITY: M34 = M34([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);

    pub fn translation(t: V3) -> M34 {
        M34([[1.0, 0.0, 0.0, t[0]], [0.0, 1.0, 0.0, t[1]], [0.0, 0.0, 1.0, t[2]]])
    }

    pub fn origin(&self) -> V3 {
        [self.0[0][3], self.0[1][3], self.0[2][3]]
    }

    pub fn point(&self, p: V3) -> V3 {
        let m = &self.0;
        [
            m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2] + m[0][3],
            m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2] + m[1][3],
            m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2] + m[2][3],
        ]
    }

    pub fn vector(&self, p: V3) -> V3 {
        let m = &self.0;
        [
            m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2],
            m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2],
            m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2],
        ]
    }

    /// `self ∘ o`: `o` first.
    pub fn mul(&self, o: &M34) -> M34 {
        let (a, b) = (&self.0, &o.0);
        let mut out = [[0.0; 4]; 3];
        for r in 0..3 {
            for c in 0..4 {
                out[r][c] = a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c];
            }
            out[r][3] += a[r][3];
        }
        M34(out)
    }

    pub fn inverse(&self) -> M34 {
        let m = &self.0;
        let r = [[m[0][0], m[0][1], m[0][2]], [m[1][0], m[1][1], m[1][2]], [m[2][0], m[2][1], m[2][2]]];
        let c0 = cross(r[1], r[2]);
        let c1 = cross(r[2], r[0]);
        let c2 = cross(r[0], r[1]);
        let inv = 1.0 / dot(r[0], c0);
        let i = [
            [c0[0] * inv, c1[0] * inv, c2[0] * inv],
            [c0[1] * inv, c1[1] * inv, c2[1] * inv],
            [c0[2] * inv, c1[2] * inv, c2[2] * inv],
        ];
        let t = self.origin();
        M34([
            [i[0][0], i[0][1], i[0][2], -dot(i[0], t)],
            [i[1][0], i[1][1], i[1][2], -dot(i[1], t)],
            [i[2][0], i[2][1], i[2][2], -dot(i[2], t)],
        ])
    }

    /// `a + (b - a) t`, entry by entry: between two sampled poses.
    pub fn blend(a: &M34, b: &M34, t: f64) -> M34 {
        let mut out = a.0;
        for r in 0..3 {
            for c in 0..4 {
                out[r][c] += (b.0[r][c] - a.0[r][c]) * t;
            }
        }
        M34(out)
    }
}

const HALF_PI: f64 = std::f64::consts::FRAC_PI_2;

/// `(sin x, cos x)` by a fixed polynomial (OUTFITS §2.3 rule 1): libm's
/// differ between platforms, this one does not. Good to about 1e-13 for the
/// angles placement uses.
pub fn sin_cos(x: f64) -> (f64, f64) {
    let k = (x / HALF_PI).round();
    let r = x - k * HALF_PI;
    let r2 = r * r;
    let s = r
        * (1.0
            + r2 * (-1.0 / 6.0
                + r2 * (1.0 / 120.0
                    + r2 * (-1.0 / 5040.0
                        + r2 * (1.0 / 362_880.0 + r2 * (-1.0 / 39_916_800.0 + r2 * (1.0 / 6_227_020_800.0)))))));
    let c = 1.0
        + r2 * (-0.5
            + r2 * (1.0 / 24.0
                + r2 * (-1.0 / 720.0
                    + r2 * (1.0 / 40_320.0
                        + r2 * (-1.0 / 3_628_800.0 + r2 * (1.0 / 479_001_600.0 + r2 * (-1.0 / 87_178_291_200.0)))))));
    match (k as i64).rem_euclid(4) {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

/// The rotation taking unit `a` onto unit `b` (Rodrigues without
/// trigonometry); `a = -b` has no single answer and gets the identity.
pub fn rotation_between(a: V3, b: V3) -> M3 {
    let v = cross(a, b);
    let c = dot(a, b);
    if c <= -0.999_999 {
        return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    }
    let k = 1.0 / (1.0 + c);
    [
        [c + k * v[0] * v[0], k * v[0] * v[1] - v[2], k * v[0] * v[2] + v[1]],
        [k * v[1] * v[0] + v[2], c + k * v[1] * v[1], k * v[1] * v[2] - v[0]],
        [k * v[2] * v[0] - v[1], k * v[2] * v[1] + v[0], c + k * v[2] * v[2]],
    ]
}

/// The closest point of triangle `abc` to `p` as barycentric weights
/// (Ericson, Real-Time Collision Detection §5.1.5).
pub fn closest_on_triangle(p: V3, a: V3, b: V3, c: V3) -> [f64; 3] {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return [0.0, 1.0, 0.0];
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return [1.0 - v, v, 0.0];
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return [0.0, 0.0, 1.0];
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return [1.0 - w, 0.0, w];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return [0.0, 1.0 - w, w];
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    [1.0 - v - w, v, w]
}

pub fn bary(a: V3, b: V3, c: V3, w: [f64; 3]) -> V3 {
    [
        a[0] * w[0] + b[0] * w[1] + c[0] * w[2],
        a[1] * w[0] + b[1] * w[1] + c[1] * w[2],
        a[2] * w[0] + b[2] * w[1] + c[2] * w[2],
    ]
}

/// The closest points of segments `p1 q1` and `p2 q2` as `(s, t)` along each
/// (Ericson §5.1.9).
pub fn closest_segments(p1: V3, q1: V3, p2: V3, q2: V3) -> (f64, f64) {
    let (d1, d2, r) = (sub(q1, p1), sub(q2, p2), sub(p1, p2));
    let (a, e, f) = (len2(d1), len2(d2), dot(d2, r));
    if a == 0.0 && e == 0.0 {
        return (0.0, 0.0);
    }
    if a == 0.0 {
        return (0.0, (f / e).clamp(0.0, 1.0));
    }
    let c = dot(d1, r);
    if e == 0.0 {
        return ((-c / a).clamp(0.0, 1.0), 0.0);
    }
    let b = dot(d1, d2);
    let denom = a * e - b * b;
    let mut s = if denom > 0.0 { ((b * f - c * e) / denom).clamp(0.0, 1.0) } else { 0.0 };
    let mut t = (b * s + f) / e;
    if t < 0.0 {
        t = 0.0;
        s = (-c / a).clamp(0.0, 1.0);
    } else if t > 1.0 {
        t = 1.0;
        s = ((b - c) / a).clamp(0.0, 1.0);
    }
    (s, t)
}
