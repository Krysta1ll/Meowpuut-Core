//! Panel geometry (PET_OUTFIT §3.2, §3.7). Curves are flattened with fixed
//! steps; lengths use only `+ - * /` and `sqrt`, which IEEE 754 rounds
//! exactly, so every platform measures the same. The simple-polygon test and
//! the area run on integers: points rounded to a 0.01 mm grid.

/// A point in cm, `y` down along the grain.
pub type P = [f64; 2];

/// Segments of a flattened `path.quad`; the baker flattens the same way.
pub const QUAD_STEPS: u32 = 8;
/// Segments of a flattened `path.cubic`.
pub const CUBIC_STEPS: u32 = 16;
/// Grid units per cm: 0.01 mm.
const GRID: f64 = 1000.0;

/// One drawn segment of an edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Line { from: P, to: P },
    Quad { from: P, c: P, to: P },
    Cubic { from: P, c1: P, c2: P, to: P },
}

impl Seg {
    pub fn to(&self) -> P {
        match *self {
            Seg::Line { to, .. } | Seg::Quad { to, .. } | Seg::Cubic { to, .. } => to,
        }
    }

    /// The flattened points after `from`, ending at `to`.
    pub fn flatten(&self, out: &mut Vec<P>) {
        match *self {
            Seg::Line { to, .. } => out.push(to),
            Seg::Quad { from, c, to } => {
                for i in 1..=QUAD_STEPS {
                    let t = f64::from(i) / f64::from(QUAD_STEPS);
                    let u = 1.0 - t;
                    let (a, b, d) = (u * u, 2.0 * u * t, t * t);
                    out.push([a * from[0] + b * c[0] + d * to[0], a * from[1] + b * c[1] + d * to[1]]);
                }
            }
            Seg::Cubic { from, c1, c2, to } => {
                for i in 1..=CUBIC_STEPS {
                    let t = f64::from(i) / f64::from(CUBIC_STEPS);
                    let u = 1.0 - t;
                    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    out.push([
                        a * from[0] + b * c1[0] + c * c2[0] + d * to[0],
                        a * from[1] + b * c1[1] + c * c2[1] + d * to[1],
                    ]);
                }
            }
        }
    }

    fn from(&self) -> P {
        match *self {
            Seg::Line { from, .. } | Seg::Quad { from, .. } | Seg::Cubic { from, .. } => from,
        }
    }
}

/// The length of a run of segments in cm, along the flattened curve.
pub fn length(segs: &[Seg]) -> f64 {
    let mut total = 0.0;
    let mut pts = Vec::new();
    for s in segs {
        pts.clear();
        s.flatten(&mut pts);
        let mut at = s.from();
        for p in &pts {
            let (dx, dy) = (p[0] - at[0], p[1] - at[1]);
            total += (dx * dx + dy * dy).sqrt();
            at = *p;
        }
    }
    total
}

/// What the integer test found in a closed outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outline {
    /// Simple, with its area in cm².
    Simple(f64),
    /// Fewer than three distinct grid points: no area.
    Degenerate,
    /// Two segments meet away from their shared corner, near this point (cm).
    Crosses(P),
}

/// The closed outline through `start` and every segment's flattened points.
pub fn outline(start: P, segs: &[Seg]) -> Outline {
    let mut pts = vec![start];
    for s in segs {
        s.flatten(&mut pts);
    }
    let mut ring: Vec<[i64; 2]> = Vec::with_capacity(pts.len());
    for p in &pts {
        let q = [grid(p[0]), grid(p[1])];
        if ring.last() != Some(&q) {
            ring.push(q);
        }
    }
    while ring.len() > 1 && ring.first() == ring.last() {
        ring.pop();
    }
    if ring.len() < 3 {
        return Outline::Degenerate;
    }
    if let Some(at) = crossing(&ring) {
        return Outline::Crosses([at[0] as f64 / GRID, at[1] as f64 / GRID]);
    }
    let twice: i128 = (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            i128::from(a[0]) * i128::from(b[1]) - i128::from(b[0]) * i128::from(a[1])
        })
        .sum();
    if twice == 0 {
        return Outline::Degenerate;
    }
    // 1 grid unit² = 1e-6 cm².
    Outline::Simple(twice.unsigned_abs() as f64 / 2.0 / (GRID * GRID))
}

/// Rounded to the grid; `as` saturates the absurdly far.
fn grid(x: f64) -> i64 {
    (x * GRID).round() as i64
}

/// The first point where two edges of the ring meet other than at the
/// corner two neighbours share, by exact orientation tests.
fn crossing(ring: &[[i64; 2]]) -> Option<[i64; 2]> {
    let n = ring.len();
    let seg = |i: usize| (ring[i], ring[(i + 1) % n]);
    for i in 0..n {
        let (a, b) = seg(i);
        // Neighbours share one corner; they overlap only when the next one
        // turns straight back.
        let (_, c) = seg((i + 1) % n);
        if orient(a, b, c) == 0 && dot(a, b, c) < 0 {
            return Some(b);
        }
        for j in (i + 2)..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (c, d) = seg(j);
            if intersects(a, b, c, d) {
                return Some(c);
            }
        }
    }
    None
}

fn orient(a: [i64; 2], b: [i64; 2], c: [i64; 2]) -> i32 {
    let v = (i128::from(b[0]) - i128::from(a[0])) * (i128::from(c[1]) - i128::from(a[1]))
        - (i128::from(b[1]) - i128::from(a[1])) * (i128::from(c[0]) - i128::from(a[0]));
    v.signum() as i32
}

/// `(a - b) · (c - b)`: negative when `b → c` turns back along `a → b`.
fn dot(a: [i64; 2], b: [i64; 2], c: [i64; 2]) -> i128 {
    (i128::from(a[0]) - i128::from(b[0])) * (i128::from(c[0]) - i128::from(b[0]))
        + (i128::from(a[1]) - i128::from(b[1])) * (i128::from(c[1]) - i128::from(b[1]))
}

fn on_segment(a: [i64; 2], b: [i64; 2], p: [i64; 2]) -> bool {
    p[0] >= a[0].min(b[0]) && p[0] <= a[0].max(b[0]) && p[1] >= a[1].min(b[1]) && p[1] <= a[1].max(b[1])
}

/// Closed segments `ab` and `cd` share a point.
fn intersects(a: [i64; 2], b: [i64; 2], c: [i64; 2], d: [i64; 2]) -> bool {
    let (o1, o2, o3, o4) = (orient(a, b, c), orient(a, b, d), orient(c, d, a), orient(c, d, b));
    if o1 * o2 < 0 && o3 * o4 < 0 {
        return true;
    }
    (o1 == 0 && on_segment(a, b, c))
        || (o2 == 0 && on_segment(a, b, d))
        || (o3 == 0 && on_segment(c, d, a))
        || (o4 == 0 && on_segment(c, d, b))
}
