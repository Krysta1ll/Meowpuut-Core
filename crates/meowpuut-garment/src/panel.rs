//! Stages 3 and 4 (OUTFITS §2.1): the panels of a pattern as one triangle
//! sheet with its stitches and pins, and its start position on the cat.

use std::ops::Range;

use meowpuut_script::outfit::geom::Seg;
use meowpuut_script::outfit::pattern::{EdgeAt, Panel, Pattern};

use crate::body::{Body, BONES};
use crate::math::{add, cross, dot, madd, scale, sin_cos, unit, V3};
use crate::mesh2d::{self, P2};

/// Grid units per metre: 0.01 mm (PET_OUTFIT §3.7).
const GRID: f64 = 100_000.0;
/// A corner sharper than 30° is kept as a mesh vertex: cos² 30°.
const CORNER_COS2: f64 = 0.75;
/// Inner points keep this part of the edge length from the outline.
const CLEARANCE: f64 = 0.6;
/// Panels start this far off the coat (OUTFITS §2.1 stage 4), each one
/// `LAYER` further out than the one declared before it so two panels on the
/// same cylinder never start in the same surface.
const START_OFFSET: f64 = 0.020;
pub const LAYER: f64 = 0.003;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stitch {
    pub a: u32,
    pub b: u32,
    /// Index into `Pattern::seams`.
    pub seam: u16,
}

/// Every panel meshed, in declaration order.
#[derive(Clone, Debug)]
pub struct Sheet {
    /// Panel coordinates in metres.
    pub flat: Vec<[f64; 2]>,
    pub panel: Vec<u8>,
    /// Facing away from the cat once placed.
    pub tris: Vec<[u32; 3]>,
    pub stitches: Vec<Stitch>,
    /// Vertex and `rig24` bone.
    pub pins: Vec<(u32, u8)>,
    /// The vertices of each panel.
    pub ranges: Vec<Range<u32>>,
    /// Per panel: min x, min y, width, height in metres.
    pub bbox: Vec<[f64; 4]>,
    /// Per panel and edge (declaration order): its vertices, first to last.
    pub edge_verts: Vec<Vec<Vec<u32>>>,
}

impl Sheet {
    pub fn edge(&self, at: EdgeAt) -> &[u32] {
        &self.edge_verts[usize::from(at.panel)][usize::from(at.edge)]
    }
}

fn seg_from(s: &Seg) -> [f64; 2] {
    match *s {
        Seg::Line { from, .. } | Seg::Quad { from, .. } | Seg::Cubic { from, .. } => from,
    }
}

/// The panel's edges in drawing order (the pattern keeps declaration order).
fn drawing_order(p: &Panel) -> Vec<usize> {
    let mut at = p.start;
    let mut order = Vec::with_capacity(p.edges.len());
    while order.len() < p.edges.len() {
        let next = (0..p.edges.len())
            .find(|i| !order.contains(i) && seg_from(&p.edges[*i].segs[0]) == at)
            .expect("the edges of a checked panel chain into one outline");
        at = p.edges[next].segs.last().expect("an edge has segments").to();
        order.push(next);
    }
    order
}

/// The edge's flattened polyline in metres, from its first point.
fn polyline(p: &Panel, edge: usize) -> Vec<[f64; 2]> {
    let segs = &p.edges[edge].segs;
    let mut pts = vec![seg_from(&segs[0])];
    for s in segs {
        s.flatten(&mut pts);
    }
    pts.dedup();
    pts.iter().map(|q| [q[0] * 0.01, q[1] * 0.01]).collect()
}

fn gap(a: [f64; 2], b: [f64; 2]) -> f64 {
    let (x, y) = (b[0] - a[0], b[1] - a[1]);
    (x * x + y * y).sqrt()
}

/// The polyline cut at its sharp corners.
fn runs(line: &[[f64; 2]]) -> Vec<&[[f64; 2]]> {
    let mut out = Vec::new();
    let mut from = 0;
    for i in 1..line.len() - 1 {
        let (a, b) = ([line[i][0] - line[i - 1][0], line[i][1] - line[i - 1][1]], [line[i + 1][0] - line[i][0], line[i + 1][1] - line[i][1]]);
        let d = a[0] * b[0] + a[1] * b[1];
        if d <= 0.0 || d * d < CORNER_COS2 * (a[0] * a[0] + a[1] * a[1]) * (b[0] * b[0] + b[1] * b[1]) {
            out.push(&line[from..=i]);
            from = i;
        }
    }
    out.push(&line[from..]);
    out
}

fn length(line: &[[f64; 2]]) -> f64 {
    let mut total = 0.0;
    for w in line.windows(2) {
        total += gap(w[0], w[1]);
    }
    total
}

/// `n` points along the polyline after its first, the last one its end:
/// every run between sharp corners gets a share of `n` by its length and is
/// cut into equal arcs.
fn resample(line: &[[f64; 2]], n: usize) -> Vec<[f64; 2]> {
    let runs = runs(line);
    let lens: Vec<f64> = runs.iter().map(|r| length(r)).collect();
    let total = length(line);
    let mut counts: Vec<usize> = lens.iter().map(|l| ((n as f64 * l / total) as usize).max(1)).collect();
    // Largest arc first gets the spare points; ties to the earlier run.
    while counts.iter().sum::<usize>() < n {
        let mut best = 0;
        for i in 1..runs.len() {
            if lens[i] / counts[i] as f64 > lens[best] / counts[best] as f64 {
                best = i;
            }
        }
        counts[best] += 1;
    }
    // A run cannot go below one point; the shortest arcs give back the excess.
    while counts.iter().sum::<usize>() > n {
        let mut best = None::<usize>;
        for i in 0..runs.len() {
            if counts[i] > 1 && best.is_none_or(|b| lens[i] / (counts[i] as f64) < lens[b] / counts[b] as f64) {
                best = Some(i);
            }
        }
        counts[best.expect("an edge has at least as many points as runs")] -= 1;
    }
    let mut out = Vec::with_capacity(n);
    for (run, (len, count)) in runs.iter().zip(lens.iter().zip(&counts)) {
        let (mut seg, mut walked) = (0, 0.0);
        for k in 1..*count {
            let target = len * k as f64 / *count as f64;
            while walked + gap(run[seg], run[seg + 1]) < target {
                walked += gap(run[seg], run[seg + 1]);
                seg += 1;
            }
            let t = (target - walked) / gap(run[seg], run[seg + 1]);
            out.push([run[seg][0] + (run[seg + 1][0] - run[seg][0]) * t, run[seg][1] + (run[seg + 1][1] - run[seg][1]) * t]);
        }
        out.push(run[run.len() - 1]);
    }
    out
}

fn snap(p: [f64; 2]) -> P2 {
    [(p[0] * GRID).round() as i64, (p[1] * GRID).round() as i64]
}

fn clear_of(ring: &[P2], p: P2, least: f64) -> bool {
    let (px, py) = (p[0] as f64, p[1] as f64);
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let (ax, ay, bx, by) = (a[0] as f64, a[1] as f64, b[0] as f64, b[1] as f64);
        let (dx, dy) = (bx - ax, by - ay);
        let t = (((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        let (ex, ey) = (px - (ax + dx * t), py - (ay + dy * t));
        if ex * ex + ey * ey < least * least {
            return false;
        }
    }
    true
}

/// The points of a triangular lattice of pitch `h` (grid units) inside the ring.
fn lattice(ring: &[P2], h: f64) -> Vec<P2> {
    let (mut lo, mut hi) = (ring[0], ring[0]);
    for p in ring {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    }
    let row = h * 0.866_025_403_784_438_6;
    let mut out = Vec::new();
    let mut j = 0u32;
    loop {
        let y = lo[1] as f64 + row * f64::from(j);
        if y > hi[1] as f64 {
            break;
        }
        let mut i = 0u32;
        loop {
            let x = lo[0] as f64 + h * f64::from(i) + if j % 2 == 1 { h * 0.5 } else { 0.0 };
            if x > hi[0] as f64 {
                break;
            }
            let p = [x.round() as i64, y.round() as i64];
            if mesh2d::contains(ring, p) && clear_of(ring, p, CLEARANCE * h) {
                out.push(p);
            }
            i += 1;
        }
        j += 1;
    }
    out
}

/// A panel whose outline cannot be meshed at this edge length: its details
/// are finer than the mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooFine {
    pub panel: usize,
}

/// Meshes every panel at target edge `h` metres (stage 3). Both edges of a
/// seam get the same number of vertices, spaced in proportion (gather).
pub fn mesh(pattern: &Pattern, h: f64) -> Result<Sheet, TooFine> {
    // Segments per (panel, edge): a seam's two edges share the count of its
    // second, ungathered edge.
    let lines: Vec<Vec<Vec<[f64; 2]>>> =
        pattern.panels.iter().map(|p| (0..p.edges.len()).map(|e| polyline(p, e)).collect()).collect();
    let line = |at: EdgeAt| &lines[usize::from(at.panel)][usize::from(at.edge)];
    let own = |l: &Vec<[f64; 2]>| ((length(l) / h).round() as usize).max(runs(l).len());
    let mut counts: Vec<Vec<usize>> = lines.iter().map(|p| p.iter().map(own).collect()).collect();
    for s in &pattern.seams {
        let n = own(line(s.b)).max(runs(line(s.a)).len());
        counts[usize::from(s.a.panel)][usize::from(s.a.edge)] = n;
        counts[usize::from(s.b.panel)][usize::from(s.b.edge)] = n;
    }

    let mut sheet = Sheet { flat: Vec::new(), panel: Vec::new(), tris: Vec::new(), stitches: Vec::new(), pins: Vec::new(), ranges: Vec::new(), bbox: Vec::new(), edge_verts: Vec::new() };
    let mut clockwise: Vec<bool> = Vec::new();
    for (pi, p) in pattern.panels.iter().enumerate() {
        let base = sheet.flat.len() as u32;
        let mut ring: Vec<P2> = vec![snap([p.start[0] * 0.01, p.start[1] * 0.01])];
        let mut verts = vec![Vec::new(); p.edges.len()];
        for e in drawing_order(p) {
            let first = ring.len() as u32 - 1;
            ring.extend(resample(&lines[pi][e], counts[pi][e]).into_iter().map(snap));
            verts[e] = (first..ring.len() as u32).map(|i| base + i).collect();
        }
        // The outline ends where it began.
        ring.pop();
        let n = ring.len() as u32;
        for list in &mut verts {
            for v in list {
                if *v == base + n {
                    *v = base;
                }
            }
        }
        if !mesh2d::is_simple(&ring) {
            return Err(TooFine { panel: pi });
        }
        let mut twice: i128 = 0;
        for i in 0..ring.len() {
            twice += mesh2d::orient([0, 0], ring[i], ring[(i + 1) % ring.len()]);
        }
        clockwise.push(twice < 0);
        let inner = lattice(&ring, h * GRID);
        for t in mesh2d::triangulate(&ring, &inner) {
            sheet.tris.push([base + t[0], base + t[2], base + t[1]]);
        }
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for q in ring.iter().chain(&inner) {
            let f = [q[0] as f64 / GRID, q[1] as f64 / GRID];
            lo = [lo[0].min(f[0]), lo[1].min(f[1])];
            hi = [hi[0].max(f[0]), hi[1].max(f[1])];
            sheet.flat.push(f);
            sheet.panel.push(pi as u8);
        }
        sheet.bbox.push([lo[0], lo[1], hi[0] - lo[0], hi[1] - lo[1]]);
        sheet.ranges.push(base..sheet.flat.len() as u32);
        sheet.edge_verts.push(verts);
    }
    for (si, s) in pattern.seams.iter().enumerate() {
        let (a, b) = (sheet.edge(s.a).to_vec(), sheet.edge(s.b).to_vec());
        // Right sides out: two outlines drawn the same way round meet head
        // to tail, a mirrored pair head to head. `flip` turns the second
        // edge against that.
        let same = clockwise[usize::from(s.a.panel)] == clockwise[usize::from(s.b.panel)];
        for (i, va) in a.iter().enumerate() {
            let vb = if same == s.flip { b[i] } else { b[b.len() - 1 - i] };
            sheet.stitches.push(Stitch { a: *va, b: vb, seam: si as u16 });
        }
    }
    for pin in &pattern.pins {
        let bone = BONES.iter().position(|b| *b == pin.bone).expect("a checked pin names a rig24 bone") as u8;
        let verts = sheet.edge(pin.at).to_vec();
        sheet.pins.extend(verts.into_iter().map(|v| (v, bone)));
    }
    Ok(sheet)
}

/// Where each vertex starts: its panel wrapped on its placement cylinder,
/// off the coat (stage 4). Seen from outside with the axis pointing down,
/// `+x` runs to the right.
pub fn place(sheet: &Sheet, pattern: &Pattern, body: &Body) -> Vec<V3> {
    const TAU: f64 = std::f64::consts::TAU;
    let mut out = Vec::with_capacity(sheet.flat.len());
    for (pi, p) in pattern.panels.iter().enumerate() {
        let m = &body.mounts[usize::from(p.place.mount)];
        let len = dot(m.axis, m.axis).sqrt();
        let axis = scale(m.axis, 1.0 / len);
        let reference = unit(madd(m.reference, axis, -dot(m.reference, axis)));
        let third = cross(axis, reference);
        let rho = m.radius + START_OFFSET + LAYER * pi as f64;
        let (ts, tc) = sin_cos(p.place.turn_deg * (TAU / 360.0));
        let theta0 = -(p.place.u - 0.5) * m.turns * TAU;
        for v in sheet.ranges[pi].clone() {
            let [x, y] = sheet.flat[v as usize];
            let (x, y) = (x * tc - y * ts, x * ts + y * tc);
            let (s, c) = sin_cos(theta0 - x / rho);
            let on_axis = madd(m.origin, axis, p.place.v * len + y);
            out.push(add(on_axis, add(scale(reference, rho * c), scale(third, rho * s))));
        }
    }
    out
}
