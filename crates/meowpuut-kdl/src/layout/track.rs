//! The candidate bar's track (LAYOUT.md §3.3, §7): up to 16 cubic segments in bar coordinates with the arc length at
//! each one's end (64 chords a segment, so every reader gets the same numbers), and position and tangent by length.

pub const MAX_SEGMENTS: usize = 16;
const CHORDS: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// `p0x p0y p1x p1y p2x p2y p3x p3y`.
    pub segs: Vec<[f32; 8]>,
    /// Arc length at each segment's end.
    pub s_end: Vec<f32>,
}

fn point(p: &[f32; 8], t: f32) -> [f32; 2] {
    let u = 1.0 - t;
    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    [a * p[0] + b * p[2] + c * p[4] + d * p[6], a * p[1] + b * p[3] + c * p[5] + d * p[7]]
}

fn length(p: &[f32; 8]) -> f32 {
    let mut prev = point(p, 0.0);
    let mut sum = 0.0;
    for i in 1..=CHORDS {
        let q = point(p, i as f32 / CHORDS as f32);
        sum += ((q[0] - prev[0]).powi(2) + (q[1] - prev[1]).powi(2)).sqrt();
        prev = q;
    }
    sum
}

/// The parameter at arc length `local` into the segment, walking its chords and interpolating inside the one it ends in.
fn chord_t(p: &[f32; 8], local: f32) -> f32 {
    let mut prev = point(p, 0.0);
    let mut run = 0.0;
    for i in 1..=CHORDS {
        let q = point(p, i as f32 / CHORDS as f32);
        let chord = ((q[0] - prev[0]).powi(2) + (q[1] - prev[1]).powi(2)).sqrt();
        if run + chord >= local {
            let f = if chord > 0.0 { (local - run) / chord } else { 0.0 };
            return ((i - 1) as f32 + f) / CHORDS as f32;
        }
        run += chord;
        prev = q;
    }
    1.0
}

/// The shortest track a candidate bar may have (E-LAY-006, LAYOUT.md §7).
pub const MIN_LEN: f32 = 120.0;

impl Track {
    /// From segments (at most 16, all coordinates finite).
    pub fn new(segs: Vec<[f32; 8]>) -> Option<Self> {
        if segs.is_empty() || segs.len() > MAX_SEGMENTS || !segs.iter().flatten().all(|v| v.is_finite()) {
            return None;
        }
        let mut s = 0.0;
        let s_end = segs
            .iter()
            .map(|p| {
                s += length(p);
                s
            })
            .collect();
        Some(Self { segs, s_end })
    }

    pub fn line(from: [f32; 2], to: [f32; 2]) -> Self {
        let lerp = |t: f32| [from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t];
        let (a, b) = (lerp(1.0 / 3.0), lerp(2.0 / 3.0));
        Self::new(vec![[from[0], from[1], a[0], a[1], b[0], b[1], to[0], to[1]]]).expect("one finite segment")
    }

    /// A circular arc about `centre` from angle `a0` to `a1` (radians, screen y down, 0 = +x), as cubics of at most
    /// 90° each.
    pub fn arc(centre: [f32; 2], radius: f32, a0: f32, a1: f32) -> Option<Self> {
        let n = ((a1 - a0).abs() / std::f32::consts::FRAC_PI_2).ceil().max(1.0) as usize;
        let step = (a1 - a0) / n as f32;
        // The standard cubic for an arc of `step`: handles 4/3·tan(step/4)·r long.
        let k = 4.0 / 3.0 * (step / 4.0).tan() * radius;
        let at = |a: f32| [centre[0] + radius * a.cos(), centre[1] + radius * a.sin()];
        let segs = (0..n)
            .map(|i| {
                let (s, e) = (a0 + step * i as f32, a0 + step * (i + 1) as f32);
                let (p0, p3) = (at(s), at(e));
                [p0[0], p0[1], p0[0] - k * s.sin(), p0[1] + k * s.cos(), p3[0] + k * e.sin(), p3[1] - k * e.cos(), p3[0], p3[1]]
            })
            .collect();
        Self::new(segs)
    }

    pub fn len(&self) -> f32 {
        self.s_end.last().copied().unwrap_or(0.0)
    }

    /// Whether `s` lies on the track (not before its start or past its end).
    pub fn contains(&self, s: f32) -> bool {
        (0.0..=self.len()).contains(&s)
    }

    /// Position and tangent angle (radians, clockwise from +x) at arc length `s`, clamped to the track.
    ///
    /// `s` is arc length: inside a segment the parameter `t` is found on the same 64 chords [`length`] sums, so a
    /// segment whose speed is not constant (a cubic with bunched handles) still puts equal `s` steps equal distances
    /// apart.
    pub fn at(&self, s: f32) -> ([f32; 2], f32) {
        let s = s.clamp(0.0, self.len());
        let i = self.s_end.iter().position(|&e| s <= e).unwrap_or(self.segs.len() - 1);
        let (start, end) = (if i == 0 { 0.0 } else { self.s_end[i - 1] }, self.s_end[i]);
        let t = if end > start { chord_t(&self.segs[i], s - start) } else { 0.0 };
        let p = &self.segs[i];
        let (a, b) = (point(p, (t - 0.001).max(0.0)), point(p, (t + 0.001).min(1.0)));
        (point(p, t), (b[1] - a[1]).atan2(b[0] - a[0]))
    }
}
