//! The 2D spring and physics helpers of LANGUAGE.md §11.2: the
//! canonical formulas, with the shared clamps. Pure, stateless, and the
//! formulas the shader emitters (L2) must reproduce.

use super::math::total;
use super::value::Fault;

const K_MAX: f64 = 2000.0;
const D_MAX: f64 = 200.0;
const DT_MAX: f64 = 1.0 / 12.0;

fn dt(x: f64) -> f64 {
    x.clamp(0.0, DT_MAX)
}

/// One damped-spring step of one coordinate: `(x', v')`.
fn spring_step(x: f64, v: f64, target: f64, k: f64, d: f64, dt: f64) -> (f64, f64) {
    let a = total(k * (target - x) - d * v);
    let v1 = total(v + a * dt);
    (total(x + v1 * dt), v1)
}

pub(super) fn spring(a: &[f64; 6]) -> Vec<f64> {
    let [x, v, target, k, d, t] = *a;
    let (x1, v1) = spring_step(x, v, target, k.clamp(0.0, K_MAX), d.clamp(0.0, D_MAX), dt(t));
    vec![x1, v1]
}

pub(super) fn spring2(p: [f64; 2], v: [f64; 2], target: [f64; 2], k: f64, d: f64, t: f64) -> Vec<f64> {
    let (k, d, t) = (k.clamp(0.0, K_MAX), d.clamp(0.0, D_MAX), dt(t));
    let (x0, v0) = spring_step(p[0], v[0], target[0], k, d, t);
    let (x1, v1) = spring_step(p[1], v[1], target[1], k, d, t);
    vec![x0, x1, v0, v1]
}

pub(super) fn integrate(p: [f64; 2], v: [f64; 2], a: [f64; 2], t: f64) -> Vec<f64> {
    let t = dt(t);
    let vx = total(v[0] + a[0] * t);
    let vy = total(v[1] + a[1] * t);
    vec![total(p[0] + vx * t), total(p[1] + vy * t), vx, vy]
}

fn length(x: f64, y: f64) -> f64 {
    total((x * x + y * y).sqrt())
}

pub(super) fn collide_circle(p: [f64; 2], r: f64, q: [f64; 2], s: f64) -> Vec<f64> {
    let (dx, dy) = (total(p[0] - q[0]), total(p[1] - q[1]));
    let l = length(dx, dy);
    let depth = total(r.max(0.0) + s.max(0.0) - l);
    if depth <= 0.0 {
        return vec![0.0; 3];
    }
    if l == 0.0 {
        return vec![0.0, -1.0, depth];
    }
    vec![total(dx / l), total(dy / l), depth]
}

pub(super) fn collide_box(p: [f64; 2], r: f64, b: [f64; 4]) -> Vec<f64> {
    let r = r.max(0.0);
    let [bx, by, bw, bh] = b;
    let (right, bottom) = (total(bx + bw), total(by + bh));
    let (cx, cy) = (p[0].max(bx).min(right), p[1].max(by).min(bottom));
    let (dx, dy) = (total(p[0] - cx), total(p[1] - cy));
    let l = length(dx, dy);
    if l > 0.0 {
        let depth = total(r - l);
        if depth <= 0.0 {
            return vec![0.0; 3];
        }
        return vec![total(dx / l), total(dy / l), depth];
    }
    // The centre is inside: the nearest edge wins, first of left, right,
    // top, bottom on a tie (strict `<` keeps the earlier edge).
    let edges = [
        ([-1.0, 0.0], total(p[0] - bx)),
        ([1.0, 0.0], total(right - p[0])),
        ([0.0, -1.0], total(p[1] - by)),
        ([0.0, 1.0], total(bottom - p[1])),
    ];
    let (n, dist) = edges.into_iter().fold(edges[0], |best, e| if e.1 < best.1 { e } else { best });
    vec![n[0], n[1], total(r + dist)]
}

pub(super) fn bounce(v: [f64; 2], n: [f64; 2], e: f64) -> Vec<f64> {
    let vn = total(v[0] * n[0] + v[1] * n[1]);
    if vn >= 0.0 {
        return v.to_vec();
    }
    let k = (1.0 + e.clamp(0.0, 1.0)) * vn;
    vec![total(v[0] - k * n[0]), total(v[1] - k * n[1])]
}

/// A two-component argument of a physics helper.
pub(super) fn pair(parts: &[f64]) -> Result<[f64; 2], Fault> {
    parts.try_into().map_err(|_| Fault::Shape)
}
