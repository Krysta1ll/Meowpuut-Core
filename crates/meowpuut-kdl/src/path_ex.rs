//! `PATH_EX` geometry for the reference raster (`LANGUAGE.md` §16.4b point 1, `CANVAS.md` §8.9):
//! curve flattening to a chord tolerance, dashes, stroke outlines (caps, joins, miter limit) as
//! closed polygons, and their area coverage. Pure functions; the raster picks the tolerance
//! (0.25 device px) and transforms.

use meowpuut_script::drawlist::{PATH_VERB_CLOSE, PATH_VERB_CUBIC, PATH_VERB_LINE, PATH_VERB_MOVE, PATH_VERB_QUAD};

pub type Pt = (f32, f32);

pub struct Polyline {
    pub pts: Vec<Pt>,
    pub closed: bool,
}

pub const CAP_ROUND: u8 = 1;
pub const CAP_SQUARE: u8 = 2;
pub const JOIN_MITER: u8 = 0;
pub const JOIN_ROUND: u8 = 1;

/// Sub-scanlines per pixel row; coverage along x is exact within each.
const SUBSCAN: usize = 16;

fn lerp(a: Pt, b: Pt, t: f32) -> Pt {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn len(a: Pt, b: Pt) -> f32 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

/// Uniform segments so a curve with second-difference bound `dd` (`|B''| ≤ dd`) stays within
/// `tol` of its chords: error ≤ dd / (8 n²).
fn segments(dd: f32, tol: f32) -> usize {
    (dd / (8.0 * tol)).sqrt().ceil().clamp(1.0, 256.0) as usize
}

/// Flattens validated `verbs`/`points` into subpaths. `Z` closes the subpath; a verb after `Z`
/// starts a new one at the closed subpath's first point (as SVG). Subpaths of one point vanish.
pub fn flatten(verbs: &[u8], points: &[Pt], tol: f32) -> Vec<Polyline> {
    fn flush(cur: &mut Vec<Pt>, closed: bool, out: &mut Vec<Polyline>) {
        if cur.len() >= 2 {
            out.push(Polyline { pts: std::mem::take(cur), closed });
        }
        cur.clear();
    }
    let mut out = Vec::new();
    let mut cur: Vec<Pt> = Vec::new();
    let mut start = (0.0, 0.0);
    let mut it = points.iter().copied();
    let mut next = || it.next().expect("validated PATH_EX point count");
    for &verb in verbs {
        if verb != PATH_VERB_MOVE && verb != PATH_VERB_CLOSE && cur.is_empty() {
            cur.push(start);
        }
        let p0 = cur.last().copied().unwrap_or(start);
        match verb {
            PATH_VERB_MOVE => {
                flush(&mut cur, false, &mut out);
                start = next();
                cur.push(start);
            }
            PATH_VERB_LINE => cur.push(next()),
            PATH_VERB_QUAD => {
                let (c, p1) = (next(), next());
                let dd = 2.0 * (p0.0 - 2.0 * c.0 + p1.0).hypot(p0.1 - 2.0 * c.1 + p1.1);
                let n = segments(dd, tol);
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    cur.push(lerp(lerp(p0, c, t), lerp(c, p1, t), t));
                }
            }
            PATH_VERB_CUBIC => {
                let (c0, c1, p1) = (next(), next(), next());
                let d0 = (p0.0 - 2.0 * c0.0 + c1.0).hypot(p0.1 - 2.0 * c0.1 + c1.1);
                let d1 = (c0.0 - 2.0 * c1.0 + p1.0).hypot(c0.1 - 2.0 * c1.1 + p1.1);
                let n = segments(6.0 * d0.max(d1), tol);
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    let (a, b, c) = (lerp(p0, c0, t), lerp(c0, c1, t), lerp(c1, p1, t));
                    cur.push(lerp(lerp(a, b, t), lerp(b, c, t), t));
                }
            }
            PATH_VERB_CLOSE => flush(&mut cur, true, &mut out),
            other => unreachable!("validated PATH_EX verb {other}"),
        }
    }
    flush(&mut cur, false, &mut out);
    out
}

/// Cuts every subpath into its "on" pieces. The pattern starts with `on` at each subpath's first
/// point and runs through a closed subpath's closing segment; every piece is open (capped).
pub fn dash(lines: Vec<Polyline>, on: f32, off: f32) -> Vec<Polyline> {
    let mut out = Vec::new();
    for line in lines {
        let mut pts = line.pts;
        if line.closed {
            pts.push(pts[0]);
        }
        let (mut is_on, mut left) = (true, on);
        let mut cur = vec![pts[0]];
        for w in pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let seg = len(a, b);
            let mut at = 0.0;
            while seg - at > left {
                at += left;
                let p = lerp(a, b, at / seg);
                if is_on {
                    cur.push(p);
                    out.push(Polyline { pts: std::mem::take(&mut cur), closed: false });
                } else {
                    cur = vec![p];
                }
                is_on = !is_on;
                left = if is_on { on } else { off };
            }
            left -= seg - at;
            if is_on {
                cur.push(b);
            }
        }
        if is_on && cur.len() >= 2 {
            out.push(Polyline { pts: cur, closed: false });
        }
    }
    out
}

pub struct Stroke {
    pub width: f32,
    pub cap: u8,
    pub join: u8,
    pub miter_limit: f32,
}

fn unit(a: Pt, b: Pt) -> Pt {
    let l = len(a, b);
    ((b.0 - a.0) / l, (b.1 - a.1) / l)
}

fn circle(c: Pt, r: f32, tol: f32) -> Vec<Pt> {
    let n = if tol >= r { 8 } else { (std::f32::consts::PI / (1.0 - tol / r).acos()).ceil().clamp(8.0, 256.0) as usize };
    (0..n)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / n as f32;
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

/// The join at `v` between directions `d0` and `d1` (unit vectors).
fn join(v: Pt, d0: Pt, d1: Pt, hw: f32, s: &Stroke, tol: f32, out: &mut Vec<Vec<Pt>>) {
    let cross = d0.0 * d1.1 - d0.1 * d1.0;
    let dot = d0.0 * d1.0 + d0.1 * d1.1;
    if cross.abs() < 1e-6 && dot > 0.0 {
        return;
    }
    if s.join == JOIN_ROUND {
        out.push(circle(v, hw, tol));
        return;
    }
    // Outer normals: the side the path turns away from.
    let side = if cross > 0.0 { -1.0 } else { 1.0 };
    let (o0, o1) = ((-d0.1 * side, d0.0 * side), (-d1.1 * side, d1.0 * side));
    let (e0, e1) = ((v.0 + o0.0 * hw, v.1 + o0.1 * hw), (v.0 + o1.0 * hw, v.1 + o1.1 * hw));
    // Miter length / stroke width = 1 / cos(turn / 2).
    let cos_half = ((1.0 + dot) * 0.5).max(0.0).sqrt();
    if s.join == JOIN_MITER && cos_half > 1e-6 && 1.0 / cos_half <= s.miter_limit {
        let (mx, my) = (o0.0 + o1.0, o0.1 + o1.1);
        let ml = mx.hypot(my);
        let tip = (v.0 + mx / ml * hw / cos_half, v.1 + my / ml * hw / cos_half);
        out.push(vec![v, e0, tip, e1]);
    } else {
        out.push(vec![v, e0, e1]);
    }
}

/// The cap at end point `p` whose outward direction is `d`.
fn cap(p: Pt, d: Pt, hw: f32, s: &Stroke, tol: f32, out: &mut Vec<Vec<Pt>>) {
    let n = (-d.1 * hw, d.0 * hw);
    match s.cap {
        CAP_ROUND => out.push(circle(p, hw, tol)),
        CAP_SQUARE => {
            let (ex, ey) = (d.0 * hw, d.1 * hw);
            out.push(vec![(p.0 + n.0, p.1 + n.1), (p.0 + n.0 + ex, p.1 + n.1 + ey), (p.0 - n.0 + ex, p.1 - n.1 + ey), (p.0 - n.0, p.1 - n.1)]);
        }
        _ => {}
    }
}

/// Stroke outline as closed polygons (one per segment, join and cap). Filled with nonzero after
/// [`orient`], their union is the stroke.
pub fn stroke(lines: &[Polyline], s: &Stroke, tol: f32) -> Vec<Vec<Pt>> {
    let hw = s.width * 0.5;
    let mut out = Vec::new();
    for line in lines {
        let mut pts: Vec<Pt> = Vec::with_capacity(line.pts.len());
        for &p in &line.pts {
            if pts.last().is_none_or(|&q| len(q, p) > 1e-6) {
                pts.push(p);
            }
        }
        if line.closed && pts.len() > 2 && len(pts[0], pts[pts.len() - 1]) <= 1e-6 {
            pts.pop();
        }
        if pts.len() < 2 {
            continue;
        }
        let mut segs: Vec<(Pt, Pt)> = pts.windows(2).map(|w| (w[0], w[1])).collect();
        if line.closed {
            segs.push((pts[pts.len() - 1], pts[0]));
        }
        for &(a, b) in &segs {
            let d = unit(a, b);
            let n = (-d.1 * hw, d.0 * hw);
            out.push(vec![(a.0 + n.0, a.1 + n.1), (b.0 + n.0, b.1 + n.1), (b.0 - n.0, b.1 - n.1), (a.0 - n.0, a.1 - n.1)]);
        }
        for w in segs.windows(2) {
            join(w[0].1, unit(w[0].0, w[0].1), unit(w[1].0, w[1].1), hw, s, tol, &mut out);
        }
        if line.closed {
            let (last, first) = (segs[segs.len() - 1], segs[0]);
            join(first.0, unit(last.0, last.1), unit(first.0, first.1), hw, s, tol, &mut out);
        } else {
            let (first, last) = (segs[0], segs[segs.len() - 1]);
            let d0 = unit(first.0, first.1);
            cap(first.0, (-d0.0, -d0.1), hw, s, tol, &mut out);
            cap(last.1, unit(last.0, last.1), hw, s, tol, &mut out);
        }
    }
    for poly in &mut out {
        orient(poly);
    }
    out
}

/// Makes the signed area non-negative, so overlapping pieces add up under nonzero.
fn orient(poly: &mut [Pt]) {
    let area: f32 = (0..poly.len()).map(|i| {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        a.0 * b.1 - b.0 * a.1
    }).sum();
    if area < 0.0 {
        poly.reverse();
    }
}

/// Per-pixel coverage of closed `contours` (device px) inside `clip` `[x0, y0, x1, y1)`:
/// [`SUBSCAN`] sub-scanlines per row, exact span length along x, winding by the fill rule.
/// Returns the covered pixel box and its row-major coverage.
pub fn coverage(contours: &[Vec<Pt>], evenodd: bool, clip: [i32; 4]) -> Option<([i32; 4], Vec<f32>)> {
    let pts = contours.iter().flatten();
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &(x, y) in pts {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    let bx = [
        (x0.floor() as i32).max(clip[0]),
        (y0.floor() as i32).max(clip[1]),
        (x1.ceil() as i32).min(clip[2]),
        (y1.ceil() as i32).min(clip[3]),
    ];
    if bx[0] >= bx[2] || bx[1] >= bx[3] {
        return None;
    }
    // (x at y_lo, dx/dy, y_lo, y_hi, winding)
    let mut edges = Vec::new();
    for c in contours {
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            if a.1 == b.1 {
                continue;
            }
            let (lo, hi, dir) = if a.1 < b.1 { (a, b, 1) } else { (b, a, -1) };
            edges.push((lo.0, (hi.0 - lo.0) / (hi.1 - lo.1), lo.1, hi.1, dir));
        }
    }
    let w = (bx[2] - bx[0]) as usize;
    let mut cov = vec![0.0f32; w * (bx[3] - bx[1]) as usize];
    let mut hits: Vec<(f32, i32)> = Vec::new();
    let weight = 1.0 / SUBSCAN as f32;
    for (row, iy) in (bx[1]..bx[3]).enumerate() {
        let line = &mut cov[row * w..(row + 1) * w];
        for s in 0..SUBSCAN {
            let y = iy as f32 + (s as f32 + 0.5) * weight;
            hits.clear();
            hits.extend(edges.iter().filter(|e| e.2 <= y && y < e.3).map(|e| (e.0 + (y - e.2) * e.1, e.4)));
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0;
            for pair in hits.windows(2) {
                winding += pair[0].1;
                let inside = if evenodd { winding % 2 != 0 } else { winding != 0 };
                if inside {
                    span(line, bx[0], pair[0].0, pair[1].0, weight);
                }
            }
        }
    }
    Some((bx, cov))
}

/// Adds `weight` × the covered length of `[xa, xb)` to each pixel of `line` (starting at `ox`).
fn span(line: &mut [f32], ox: i32, xa: f32, xb: f32, weight: f32) {
    let (xa, xb) = (xa - ox as f32, xb - ox as f32);
    let (lo, hi) = (xa.max(0.0), xb.min(line.len() as f32));
    if lo >= hi {
        return;
    }
    for (i, c) in line.iter_mut().enumerate().take(hi.ceil() as usize).skip(lo.floor() as usize) {
        let (p0, p1) = (i as f32, i as f32 + 1.0);
        *c += (hi.min(p1) - lo.max(p0)).max(0.0) * weight;
    }
}
