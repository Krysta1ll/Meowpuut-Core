//! Exact analytic SDFs, stepped/wave/cloud silhouettes, `erfc` drop shadows, and Bezier flattening.
//!
//! Matches `SPEC.md` §4 and fixed iOS `GlassShapes.swift` / `MobileSkinViews.swift`.

use meowpuut_script::drawlist::{ShapeKind, SHADOW_CUTOUT, SHADOW_INSIDE};

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0).max(1.0e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    if k <= 1.0e-5 {
        return a.min(b);
    }
    let h = ((k - (a - b).abs()).max(0.0)) / k;
    a.min(b) - h * h * k * 0.25
}

/// Complementary error function `erfc(x)` (Abramowitz & Stegun 7.1.26, max err 1.5e-7).
pub fn erfc_approx(x: f32) -> f32 {
    let z = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * z);
    let poly = (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t;
    let y = poly * (-z * z).exp();
    if x >= 0.0 { y } else { 2.0 - y }
}

/// Signed distance (< 0 inside, > 0 outside) from point `(px, py)` to `shape` in `(x, y, w, h)`.
/// Continuous-corner superellipse exponent and extent (in corner radii).
pub const SQUIRCLE_P: f32 = 2.2;
pub const SQUIRCLE_EXTENT: f32 = 1.14;

pub fn shape_sdf(shape: ShapeKind, x: f32, y: f32, w: f32, h: f32, param: f32, px: f32, py: f32) -> f32 {
    let hw = (w * 0.5).max(0.001);
    let hh = (h * 0.5).max(0.001);
    let cx = x + hw;
    let cy = y + hh;
    let dx = (px - cx).abs();
    let dy = (py - cy).abs();

    match shape {
        ShapeKind::Rect => {
            let qx = dx - hw;
            let qy = dy - hh;
            qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0)
        }
        ShapeKind::RRect => {
            let r = param.clamp(0.0, hw.min(hh));
            let qx = dx - (hw - r);
            let qy = dy - (hh - r);
            qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
        }
        ShapeKind::Squircle => {
            let r = param.clamp(0.0, hw.min(hh));
            if r <= 0.05 {
                let qx = dx - hw;
                let qy = dy - hh;
                return qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0);
            }
            // iOS `.continuous` corners measured on the fixed-iOS captures: a p = 2.2 superellipse
            // spanning 1.14 r (r5; the r4 p = 4 / 1 r corner was visibly squarer than iOS).
            let e = (r * SQUIRCLE_EXTENT).min(hw.min(hh));
            let qx = dx - (hw - e);
            let qy = dy - (hh - e);
            if qx > 0.0 && qy > 0.0 {
                ((qx / e).powf(SQUIRCLE_P) + (qy / e).powf(SQUIRCLE_P)).powf(1.0 / SQUIRCLE_P) * e - e
            } else {
                qx.max(qy) - e
            }
        }
        ShapeKind::TopRounded => {
            if py >= cy {
                let qx = dx - hw;
                let qy = (py - cy) - hh;
                qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0)
            } else {
                let r = param.clamp(0.0, hw.min(h));
                let qx = dx - (hw - r);
                let qy = (cy - py) - (hh - r);
                if qx > 0.0 && qy > 0.0 {
                    let qx2 = qx * qx;
                    let qy2 = qy * qy;
                    (qx2 * qx2 + qy2 * qy2).sqrt().sqrt() - r
                } else {
                    qx.max(qy) - r
                }
            }
        }
        ShapeKind::Stepped => stepped_sdf(x, y, w, h, param, px, py),
        ShapeKind::Chamfer => {
            let c = (w.min(h) * 0.28).min((param * 0.85).max(4.0));
            let box_d = (dx - hw).max(dy - hh);
            let oct_d = (dx + dy - (hw + hh - c)) * core::f32::consts::FRAC_1_SQRT_2;
            box_d.max(oct_d)
        }
        ShapeKind::Wave => wave_sdf(x, y, w, h, px, py),
        ShapeKind::Cloud => cloud_sdf(x, y, w, h, px, py),
    }
}

fn stepped_sdf(x: f32, y: f32, w: f32, h: f32, step: f32, px: f32, py: f32) -> f32 {
    let d = step.max(0.5).min(w.min(h) * 0.2);
    let r = x + w;
    let b = y + h;
    let pts = [
        (x + 2.0 * d, y), (r - 2.0 * d, y),
        (r - 2.0 * d, y + d), (r - d, y + d),
        (r - d, y + 2.0 * d), (r, y + 2.0 * d),
        (r, b - 2.0 * d), (r - d, b - 2.0 * d),
        (r - d, b - d), (r - 2.0 * d, b - d),
        (r - 2.0 * d, b), (x + 2.0 * d, b),
        (x + 2.0 * d, b - d), (x + d, b - d),
        (x + d, b - 2.0 * d), (x, b - 2.0 * d),
        (x, y + 2.0 * d), (x + d, y + 2.0 * d),
        (x + d, y + d), (x + 2.0 * d, y + d),
    ];
    polygon_sdf(&pts, px, py)
}

fn wave_sdf(x: f32, y: f32, w: f32, h: f32, px: f32, py: f32) -> f32 {
    let amp = 0.065 * h;
    let rad = (h * 0.5 - amp).max(1.0);
    let straight = (w - 2.0 * rad).max(1.0);
    let waves = (w / 170.0).round().max(2.0);
    let lx = px - x;
    let ly = py - y;
    if lx <= rad {
        return (lx - rad).hypot(ly - h * 0.5) - rad;
    }
    if lx >= w - rad {
        return (lx - (w - rad)).hypot(ly - h * 0.5) - rad;
    }
    let u = ((lx - rad) / straight).clamp(0.0, 1.0);
    let env = smoothstep(0.0, 0.12, u) * smoothstep(0.0, 0.12, 1.0 - u);
    let off = -amp * (core::f32::consts::TAU * waves * u).sin() * env;
    let top = amp + off;
    let bot = h - amp + off;
    (top - ly).max(ly - bot)
}

fn cloud_sdf(x: f32, y: f32, w: f32, h: f32, px: f32, py: f32) -> f32 {
    let base = 0.16 * h;
    let rad = (h - base) * 0.5;
    let cy_cap = base + rad;
    let smoothing = 0.10 * h;
    let lx = px - x;
    let ly = py - y;
    let cap_d = if lx < rad {
        (lx - rad).hypot(ly - cy_cap) - rad
    } else if lx > w - rad {
        (lx - (w - rad)).hypot(ly - cy_cap) - rad
    } else {
        (base - ly).max(ly - h)
    };
    let bumps = [(0.15f32, 0.58f32, 0.0f32), (0.47, 0.75, 0.05), (0.77, 0.56, 0.07)];
    let mut d = cap_d;
    for (bx, br, bp) in bumps {
        let r = br * h;
        let cy = bp * h + r;
        let reach = (r * r - (cy - base) * (cy - base)).max(0.0).sqrt() + smoothing + 2.0;
        let lo = rad + reach;
        let hi = w - rad - reach;
        let cx = if hi > lo { (bx * w).clamp(lo, hi) } else { w * 0.5 };
        let bd = ((lx - cx).hypot(ly - cy) - r).max(ly - h);
        d = smooth_min(d, bd, smoothing);
    }
    d
}

pub fn polygon_sdf(pts: &[(f32, f32)], px: f32, py: f32) -> f32 {
    let n = pts.len();
    if n < 3 {
        return 1.0e5;
    }
    let mut d2 = f32::INFINITY;
    let mut sign = 1.0f32;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = pts[i];
        let (xj, yj) = pts[j];
        let ex = xj - xi;
        let ey = yj - yi;
        let wx = px - xi;
        let wy = py - yi;
        let denom = (ex * ex + ey * ey).max(1.0e-6);
        let t = ((wx * ex + wy * ey) / denom).clamp(0.0, 1.0);
        let bx = wx - ex * t;
        let by = wy - ey * t;
        d2 = d2.min(bx * bx + by * by);
        let c1 = py >= yi;
        let c2 = py < yj;
        let c3 = ex * wy > ey * wx;
        if (c1 && c2 && c3) || (!c1 && !c2 && !c3) {
            sign = -sign;
        }
        j = i;
    }
    sign * d2.sqrt()
}

/// Coverage `[0..=1]` of `SHADOW_DROP (0x43)`.
#[allow(clippy::too_many_arguments)]
pub fn shadow_coverage(
    shape: ShapeKind,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    param: f32,
    dx: f32,
    dy: f32,
    blur_radius: f32,
    part: u8,
    scale: f32,
    px: f32,
    py: f32,
) -> f32 {
    let d = shape_sdf(shape, x + dx, y + dy, w, h, param, px, py);
    let mut cov = if blur_radius <= 0.05 {
        (0.5 - d * scale).clamp(0.0, 1.0)
    } else {
        let sigma = (0.5 * blur_radius).max(0.25);
        (0.5 * erfc_approx(d / (sigma * core::f32::consts::SQRT_2))).clamp(0.0, 1.0)
    };
    let body = || shape_sdf(shape, x, y, w, h, param, px, py) * scale;
    match part {
        SHADOW_CUTOUT if cov > 0.0 => cov *= (0.5 + body()).clamp(0.0, 1.0),
        SHADOW_INSIDE => cov = (1.0 - cov) * (0.5 - body()).clamp(0.0, 1.0),
        _ => {}
    }
    cov
}

/// Flattens `PATH_BEZIER (0x4A)` verbs/points into closed/open polylines.
pub fn flatten_bezier(verbs: &[u8], points: &[(f32, f32)]) -> Vec<(Vec<(f32, f32)>, bool)> {
    let mut subpaths = Vec::new();
    let mut cur: Vec<(f32, f32)> = Vec::new();
    let mut p_idx = 0usize;
    for &v in verbs {
        match v {
            0 if p_idx < points.len() => {
                if cur.len() >= 2 {
                    subpaths.push((core::mem::take(&mut cur), false));
                } else {
                    cur.clear();
                }
                cur.push(points[p_idx]);
                p_idx += 1;
            }
            1 if p_idx < points.len() => {
                cur.push(points[p_idx]);
                p_idx += 1;
            }
            2 if p_idx + 1 < points.len() => {
                let p0 = cur.last().copied().unwrap_or(points[p_idx]);
                let c = points[p_idx];
                let p1 = points[p_idx + 1];
                p_idx += 2;
                for s in 1..=12 {
                    let t = s as f32 / 12.0;
                    let u = 1.0 - t;
                    cur.push((u * u * p0.0 + 2.0 * u * t * c.0 + t * t * p1.0, u * u * p0.1 + 2.0 * u * t * c.1 + t * t * p1.1));
                }
            }
            3 if p_idx + 2 < points.len() => {
                let p0 = cur.last().copied().unwrap_or(points[p_idx]);
                let (c1, c2, p1) = (points[p_idx], points[p_idx + 1], points[p_idx + 2]);
                p_idx += 3;
                for s in 1..=16 {
                    let t = s as f32 / 16.0;
                    let u = 1.0 - t;
                    cur.push((
                        u * u * u * p0.0 + 3.0 * u * u * t * c1.0 + 3.0 * u * t * t * c2.0 + t * t * t * p1.0,
                        u * u * u * p0.1 + 3.0 * u * u * t * c1.1 + 3.0 * u * t * t * c2.1 + t * t * t * p1.1,
                    ));
                }
            }
            4 => {
                if cur.len() >= 3 {
                    subpaths.push((core::mem::take(&mut cur), true));
                } else {
                    cur.clear();
                }
            }
            _ => break,
        }
    }
    if cur.len() >= 2 {
        subpaths.push((cur, false));
    }
    subpaths
}
