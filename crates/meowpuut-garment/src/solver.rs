//! Stage 5 (OUTFITS §2.1, §2.2): sew and drape.
//!
//! Vertex Block Descent (Chen, Liu, Yang, Yuksel, SIGGRAPH 2024): each
//! vertex minimises its share of the variational implicit-Euler energy with
//! one 3×3 Newton step, Gauss–Seidel over a vertex colouring. Contact is
//! Offset Geometric Contact (Chen, Hsu, Liu, Macklin, Yang, Yuksel, SIGGRAPH
//! 2025): a contact acts along the offset direction of the closest feature
//! (face, edge or vertex, each counted once), and every vertex may move at
//! most a fixed part of its distance to the nearest non-adjacent primitive
//! between two detections, so nothing can pass through anything without any
//! continuous collision test.
//!
//! Determinism (OUTFITS §2.3): fixed step and iteration counts; a colour's
//! vertices are solved from one shared snapshot and written back in order,
//! so the thread count never reaches the bits; contacts are sorted.

use std::sync::atomic::{AtomicBool, Ordering};

use meowpuut_script::outfit::pattern::{Cloth, Pattern};

use crate::body::Body;
use crate::bvh::{Aabb, Bvh};
use crate::collider::{self, Collider, Edges};
use crate::math::{
    add, add_diag, add_outer, bary, cross, closest_on_triangle, closest_segments, dist, dot, len, lerp, madd, scale,
    solve3, sub, M3, M3_ZERO, V3, ZERO,
};
use crate::panel::{self, Sheet};
use crate::par;

pub const STEPS: usize = 360;
pub const ITERATIONS: usize = 8;
const DT: f64 = 1.0 / 120.0;
/// A stitch's rest length shrinks from the placed gap to zero over these
/// steps: the seam closes at a set pace instead of a stiff spring yanking
/// cm-wide gaps shut and crushing the cloth between them.
const RAMP: usize = 150;
const GRAVITY: V3 = [0.0, -9.8, 0.0];
/// N/m.
const K_STITCH: f64 = 2.0e4;
/// N. A stitch pulls no harder than this: one held back by cloth in between
/// otherwise grew with its gap until it crushed the contact under it.
const STITCH_PULL: f64 = 20.0;
const K_PIN: f64 = 2.0e2;
const K_CONTACT: f64 = 1.0e4;
/// The part of its free distance a vertex may travel between detections
/// (OGC's conservative bound: two primitives each under half cannot meet).
const BOUND: f64 = 0.45;
/// The coat is searched this far past its contact radius.
const REACH: f64 = 0.006;
/// Contacts within this many contact radii act in the coming step; the
/// farther ones found only shape the displacement bounds.
const KEEP: f64 = 1.5;
/// Cloth is searched this far past its own contact radius. Every vertex's
/// bound is at most `BOUND` of it, which caps the speed per step.
const SELF_REACH: f64 = 0.004;
/// Velocity kept per step; the last steps settle harder.
const DAMPING: f64 = 0.985;
/// Along the flat panel, m.
const NEIGHBOURHOOD: f64 = 0.010;
const SETTLE_FROM: usize = 240;
const SETTLE_DAMPING: f64 = 0.9;

/// What a cloth is to the solver (PET_OUTFIT §3.4).
#[derive(Clone, Copy, Debug)]
pub struct Fabric {
    /// kg/m².
    pub density: f64,
    /// Lamé parameters of the membrane, N/m.
    pub mu: f64,
    pub lambda: f64,
    /// N·m.
    pub bend: f64,
    /// m.
    pub thickness: f64,
}

/// mm, by preset: the table of PET_OUTFIT §3.4 has no thickness column, so
/// the preset's own lives here.
const PRESET_THICKNESS_MM: [f64; 8] = [0.5, 1.5, 0.9, 2.0, 0.3, 0.4, 1.4, 0.3];

pub fn fabric(c: &Cloth) -> Fabric {
    let row = c.preset.row();
    // An unwritten `stretch` / `bend` is the middle of the preset's range.
    let stretch = c.stretch.unwrap_or((row.stretch.0 + row.stretch.1) * 0.5);
    let bend = c.bend.unwrap_or((row.bend.0 + row.bend.1) * 0.5);
    // `stretch` is the strain under 50 N/m of pull.
    let young = 50.0 / stretch;
    let nu = 0.3;
    Fabric {
        density: c.weight_gsm * 0.001,
        mu: young / (2.0 * (1.0 + nu)),
        lambda: young * nu / (1.0 - nu * nu),
        // KES bending rigidity runs from ~1e-7 N·m (tulle, silk) through
        // ~3e-6 (cotton shirting) and ~3e-5 (denim) to ~1e-4 (leather):
        // the cube of the 0..1 scale follows it with `*` only (OUTFITS §2.3).
        bend: 1.0e-7 + bend * bend * bend * 1.0e-4,
        thickness: c.thickness_mm.unwrap_or(PRESET_THICKNESS_MM[c.preset as usize]) * 0.001,
    }
}

struct Hinge {
    v: [u32; 4],
    /// Bergou et al. 2006: the constant Hessian of the hinge, stiffness included.
    q: [[f64; 4]; 4],
}

struct Pin {
    a: V3,
    b: V3,
    radius: f64,
}

/// One contact between two features; every cloth vertex on it lists it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Contact {
    /// Cloth vertex, coat triangle.
    BodyTri(u32, u32),
    /// Cloth vertex, coat edge.
    BodyEdge(u32, u32),
    /// Cloth vertex, coat vertex.
    BodyVert(u32, u32),
    /// Cloth triangle, coat vertex.
    TriBodyVert(u32, u32),
    /// Cloth edge (two vertices), coat vertex.
    EdgeBodyVert(u32, u32, u32),
    /// Cloth edge (two vertices), coat edge.
    EdgeBodyEdge(u32, u32, u32),
    /// Cloth vertex, cloth triangle.
    SelfTri(u32, u32),
    /// Cloth vertex, cloth edge (two vertices).
    SelfEdge(u32, u32, u32),
    SelfVert(u32, u32),
    /// Two cloth edges.
    SelfEdges(u32, u32, u32, u32),
}

/// A contact at the current positions: the gap vector from the far side to
/// the near side and each cloth vertex's share of it.
struct Gap {
    delta: V3,
    share: [(u32, f64); 4],
    n: usize,
    is_self: bool,
}

struct Detected {
    /// Per vertex, its contacts: `lists[starts[i]..starts[i + 1]]`.
    starts: Vec<u32>,
    lists: Vec<Contact>,
    /// How far each vertex may move from `anchor`.
    bound: Vec<f64>,
    anchor: Vec<V3>,
}

struct Solver<'a> {
    sheet: &'a Sheet,
    coat: &'a Collider,
    edges: Edges,
    mass: Vec<f64>,
    /// Per triangle: the inverse rest matrix (rows), area, Lamé parameters.
    rest: Vec<([[f64; 2]; 2], f64, f64, f64)>,
    hinges: Vec<Hinge>,
    /// Per vertex: (triangle, corner), (hinge, corner), stitched vertices, pin.
    v_tris: Vec<Vec<(u32, u8)>>,
    v_hinges: Vec<Vec<(u32, u8)>>,
    /// Stitched vertex, the gap the placement left between them, and
    /// whether this vertex is the one that moves while the seam closes.
    v_stitch: Vec<Vec<(u32, f64, bool)>>,
    v_pin: Vec<Option<Pin>>,
    /// Vertices sewn together share an id: they are one point of the garment.
    weld: Vec<u32>,
    /// Per vertex, the sorted ids of the points within [`NEIGHBOURHOOD`] of
    /// it in its panel: cloth that close along the surface cannot meet
    /// itself without a fold tighter than the mesh can show, so those pairs
    /// are not contacts.
    nearby: Vec<Vec<u32>>,
    colours: Vec<Vec<u32>>,
    panels: usize,
    r_body: f64,
    r_self: f64,
    longest: f64,
}

fn find(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        parent[i as usize] = parent[parent[i as usize] as usize];
        i = parent[i as usize];
    }
    i
}

/// Vertices sewn together, as the lowest vertex of each group.
pub fn welds(sheet: &Sheet) -> Vec<u32> {
    let mut parent: Vec<u32> = (0..sheet.flat.len() as u32).collect();
    for s in &sheet.stitches {
        let (a, b) = (find(&mut parent, s.a), find(&mut parent, s.b));
        // The lower id is the root, whatever the order of the stitches.
        parent[a.max(b) as usize] = a.min(b);
    }
    (0..parent.len() as u32).map(|i| find(&mut parent, i)).collect()
}

fn hessian(stiff: f64, k: [f64; 4]) -> [[f64; 4]; 4] {
    k.map(|a| k.map(|b| stiff * a * b))
}

fn cot(at: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (u, v) = ([a[0] - at[0], a[1] - at[1]], [b[0] - at[0], b[1] - at[1]]);
    (u[0] * v[0] + u[1] * v[1]) / (u[0] * v[1] - u[1] * v[0]).abs()
}

impl<'a> Solver<'a> {
    fn new(sheet: &'a Sheet, pattern: &Pattern, body: &Body, coat: &'a Collider, start: &[V3], r_body: f64) -> Solver<'a> {
        let n = sheet.flat.len();
        let fabrics: Vec<Fabric> = pattern.cloths.iter().map(fabric).collect();
        let of_panel = |p: u8| fabrics[usize::from(pattern.panels[usize::from(p)].cloth)];
        let mut mass = vec![0.0; n];
        let mut v_tris = vec![Vec::new(); n];
        let mut rest = Vec::with_capacity(sheet.tris.len());
        let mut longest: f64 = 0.0;
        for (t, tri) in sheet.tris.iter().enumerate() {
            let [u0, u1, u2] = tri.map(|v| sheet.flat[v as usize]);
            let (e1, e2) = ([u1[0] - u0[0], u1[1] - u0[1]], [u2[0] - u0[0], u2[1] - u0[1]]);
            let det = e1[0] * e2[1] - e2[0] * e1[1];
            let area = det.abs() * 0.5;
            let f = of_panel(sheet.panel[tri[0] as usize]);
            rest.push(([[e2[1] / det, -e2[0] / det], [-e1[1] / det, e1[0] / det]], area, f.mu, f.lambda));
            for (k, v) in tri.iter().enumerate() {
                mass[*v as usize] += f.density * area / 3.0;
                v_tris[*v as usize].push((t as u32, k as u8));
                let w = sheet.flat[tri[(k + 1) % 3] as usize];
                let here = sheet.flat[*v as usize];
                longest = longest.max(((w[0] - here[0]) * (w[0] - here[0]) + (w[1] - here[1]) * (w[1] - here[1])).sqrt());
            }
        }
        let edges = collider::edges(&sheet.tris);
        let mut hinges = Vec::new();
        let mut v_hinges = vec![Vec::new(); n];
        for (e, faces) in edges.faces.iter().enumerate() {
            let [(t0, k0), (t1, k1)] = faces[..] else { continue };
            let [x0, x1] = edges.ends[e];
            let (x2, x3) = (sheet.tris[t0 as usize][usize::from(k0)], sheet.tris[t1 as usize][usize::from(k1)]);
            let p = [x0, x1, x2, x3].map(|v| sheet.flat[v as usize]);
            // Cotangents at x0 and x1 in each triangle.
            let (c01, c02) = (cot(p[0], p[1], p[2]), cot(p[0], p[1], p[3]));
            let (c03, c04) = (cot(p[1], p[0], p[2]), cot(p[1], p[0], p[3]));
            let k = [c03 + c04, c01 + c02, -c01 - c03, -c02 - c04];
            let stiff = of_panel(sheet.panel[x0 as usize]).bend * 3.0 / (rest[t0 as usize].1 + rest[t1 as usize].1);
            hinges.push(Hinge { v: [x0, x1, x2, x3], q: hessian(stiff, k) });
        }
        for (h, hinge) in hinges.iter().enumerate() {
            for (i, v) in hinge.v.iter().enumerate() {
                v_hinges[*v as usize].push((h as u32, i as u8));
            }
        }
        let mut v_stitch = vec![Vec::new(); n];
        for s in &sheet.stitches {
            if s.a != s.b {
                let gap = dist(start[s.a as usize], start[s.b as usize]);
                let (pa, pb) = (sheet.panel[s.a as usize], sheet.panel[s.b as usize]);
                v_stitch[s.a as usize].push((s.b, gap, pa >= pb));
                v_stitch[s.b as usize].push((s.a, gap, pb >= pa));
            }
        }

        // A pin keeps its vertices within the coat's own distance of the bone,
        // both in the dress pose (`coat` is the coat there).
        let dress = body.dress_pose();
        let mut v_pin: Vec<Option<Pin>> = (0..n).map(|_| None).collect();
        for (v, bone) in &sheet.pins {
            let b = usize::from(*bone);
            let head = dress[b].origin();
            let tail = (0..body.bones.len()).find(|c| body.bones[*c].parent == Some(*bone)).map_or(head, |c| dress[c].origin());
            let (mut total, mut count) = (0.0, 0.0);
            for (i, p) in coat.surface.verts.iter().enumerate() {
                if body.dominant(i) == *bone {
                    total += dist(*p, on_segment(*p, head, tail));
                    count += 1.0;
                }
            }
            let radius = if count > 0.0 { total / count } else { 0.02 } + r_body;
            v_pin[*v as usize] = Some(Pin { a: head, b: tail, radius });
        }

        // Greedy colouring by vertex id over everything that couples two vertices.
        let mut near: Vec<Vec<u32>> = vec![Vec::new(); n];
        for tri in &sheet.tris {
            for k in 0..3 {
                near[tri[k] as usize].extend([tri[(k + 1) % 3], tri[(k + 2) % 3]]);
            }
        }
        for h in &hinges {
            near[h.v[2] as usize].push(h.v[3]);
            near[h.v[3] as usize].push(h.v[2]);
        }
        for (v, others) in v_stitch.iter().enumerate() {
            near[v].extend(others.iter().map(|(o, _, _)| *o));
        }
        let mut colour = vec![u32::MAX; n];
        let mut colours: Vec<Vec<u32>> = Vec::new();
        for v in 0..n {
            let mut c = 0;
            while near[v].iter().any(|o| colour[*o as usize] == c) {
                c += 1;
            }
            colour[v] = c;
            if colours.len() <= c as usize {
                colours.push(Vec::new());
            }
            colours[c as usize].push(v as u32);
        }

        let weld = welds(sheet);
        let ids: Vec<usize> = (0..n).collect();
        // Along the sewn surface, across seams: the cloth just over a seam
        // lies within the contact radius of the seam's own side, and counting
        // it as a contact froze every seam (OGC bounds of zero).
        let mut links: Vec<Vec<(u32, f64)>> = vec![Vec::new(); n];
        for &[a, b] in &edges.ends {
            let (pa, pb) = (sheet.flat[a as usize], sheet.flat[b as usize]);
            let d = ((pa[0] - pb[0]) * (pa[0] - pb[0]) + (pa[1] - pb[1]) * (pa[1] - pb[1])).sqrt();
            let (wa, wb) = (weld[a as usize], weld[b as usize]);
            links[wa as usize].push((wb, d));
            links[wb as usize].push((wa, d));
        }
        let nearby = par::map(&ids, |i| {
            // Dijkstra from the vertex's point; distances are non-negative,
            // so their bits order like the values and ties fall to the id.
            let mut best: Vec<(u32, f64)> = Vec::new();
            let mut heap = std::collections::BinaryHeap::new();
            heap.push(std::cmp::Reverse((0u64, weld[*i])));
            while let Some(std::cmp::Reverse((bits, w))) = heap.pop() {
                if best.iter().any(|(o, _)| *o == w) {
                    continue;
                }
                let d = f64::from_bits(bits);
                best.push((w, d));
                for (o, l) in &links[w as usize] {
                    let to = d + l;
                    if to < NEIGHBOURHOOD && !best.iter().any(|(b, _)| b == o) {
                        heap.push(std::cmp::Reverse((to.to_bits(), *o)));
                    }
                }
            }
            let mut out: Vec<u32> = best.into_iter().map(|(w, _)| w).collect();
            out.sort_unstable();
            out
        });
        let thickest = fabrics.iter().fold(0.0f64, |a, f| a.max(f.thickness));
        Solver {
            sheet,
            coat,
            edges,
            mass,
            rest,
            hinges,
            v_tris,
            v_hinges,
            v_stitch,
            v_pin,
            weld,
            nearby,
            colours,
            panels: pattern.panels.len(),
            r_body,
            r_self: thickest.max(0.001),
            longest,
        }
    }
}

/// Segment `ab` passes through triangle `t` (Möller–Trumbore).
fn crosses(a: V3, b: V3, t: [V3; 3]) -> bool {
    let (e1, e2, d) = (sub(t[1], t[0]), sub(t[2], t[0]), sub(b, a));
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det == 0.0 {
        return false;
    }
    let s = sub(a, t[0]);
    let u = dot(s, p) / det;
    let q = cross(s, e1);
    let v = dot(d, q) / det;
    let w = dot(e2, q) / det;
    u >= 0.0 && v >= 0.0 && u + v <= 1.0 && (0.0..=1.0).contains(&w)
}

fn on_segment(p: V3, a: V3, b: V3) -> V3 {
    let ab = sub(b, a);
    let l = dot(ab, ab);
    if l == 0.0 {
        return a;
    }
    madd(a, ab, (dot(sub(p, a), ab) / l).clamp(0.0, 1.0))
}

/// 0, 1 or 2 of the weights are exactly zero: the closest point is inside
/// the triangle, on the edge opposite that corner, or at the remaining corner.
fn feature(w: [f64; 3]) -> (usize, usize) {
    let zeros = w.iter().filter(|x| **x == 0.0).count();
    let at = match zeros {
        1 => w.iter().position(|x| *x == 0.0),
        _ => w.iter().position(|x| *x != 0.0),
    };
    (zeros, at.expect("barycentric weights sum to one"))
}

type Found = (Vec<(u32, f64)>, Vec<(u32, Contact)>);

impl Solver<'_> {
    fn tri(&self, x: &[V3], t: u32) -> [V3; 3] {
        self.sheet.tris[t as usize].map(|v| x[v as usize])
    }

    /// Every pair of primitives within reach: the contacts each vertex is
    /// on, and how far each vertex may move until the next detection.
    /// `apart[a * panels + b]`: panels `a` and `b` meet (see the tangle test).
    fn detect(&self, x: &[V3], apart: &mut [bool]) -> Detected {
        let n = x.len();
        let reach = self.r_body + REACH;
        let reach_s = self.r_self + SELF_REACH;
        let (keep, keep_s) = (KEEP * self.r_body, KEEP * self.r_self);
        let coat = self.coat;

        // Cloth vertex against the coat's faces, edges and vertices. An edge
        // or vertex of the coat counts only when every face on it agrees that
        // it is the closest feature: the vertex is in that feature's offset
        // region, and the contact is counted once.
        let pass_a: Vec<(Found, Vec<bool>)> = par::chunks(n, 256, |range| {
            let (mut dists, mut contacts) = (Vec::new(), Vec::new());
            let mut close = Vec::with_capacity(range.len());
            let mut seen: Vec<(u8, u32)> = Vec::new();
            for i in range {
                let p = x[i];
                let mut is_close = false;
                seen.clear();
                coat.tri_bvh.overlapping(&Aabb { lo: p, hi: p }.grown(reach + self.longest), &mut |t| {
                    let [a, b, c] = coat.corners(t);
                    let w = closest_on_triangle(p, a, b, c);
                    let d = dist(p, bary(a, b, c, w));
                    is_close |= d <= reach + self.longest;
                    if d > reach {
                        return;
                    }
                    dists.push((i as u32, d));
                    if d >= keep {
                        return;
                    }
                    match feature(w) {
                        (0, _) => contacts.push((i as u32, Contact::BodyTri(i as u32, t))),
                        (1, k) => seen.push((1, coat.edges.of_tri[t as usize][k])),
                        (_, k) => seen.push((2, coat.tris[t as usize][k])),
                    }
                });
                seen.sort_unstable();
                let mut k = 0;
                while k < seen.len() {
                    let same = seen[k..].iter().take_while(|s| **s == seen[k]).count();
                    match seen[k] {
                        (1, e) if same == coat.edges.faces[e as usize].len() => contacts.push((i as u32, Contact::BodyEdge(i as u32, e))),
                        (2, v) if same == coat.valence[v as usize] as usize => contacts.push((i as u32, Contact::BodyVert(i as u32, v))),
                        _ => {}
                    }
                    k += same;
                }
                close.push(is_close);
            }
            ((dists, contacts), close)
        });
        let close: Vec<bool> = pass_a.iter().flat_map(|(_, c)| c.iter().copied()).collect();
        let mut found: Vec<Found> = pass_a.into_iter().map(|(f, _)| f).collect();

        // Cloth triangle (inside or on an edge) against a coat vertex.
        found.extend(par::chunks(self.sheet.tris.len(), 256, |range| {
            let (mut dists, mut contacts) = (Vec::new(), Vec::new());
            for t in range {
                let tri = self.sheet.tris[t];
                if !tri.iter().any(|v| close[*v as usize]) {
                    continue;
                }
                let [a, b, c] = self.tri(x, t as u32);
                coat.vert_bvh.overlapping(&Aabb::of(&[a, b, c]).grown(reach), &mut |pv| {
                    if coat.valence[pv as usize] == 0 {
                        return;
                    }
                    let p = coat.verts[pv as usize];
                    let w = closest_on_triangle(p, a, b, c);
                    let d = dist(p, bary(a, b, c, w));
                    if d > reach {
                        return;
                    }
                    match feature(w) {
                        (0, _) => {
                            for v in tri {
                                dists.push((v, d));
                                if d < keep {
                                    contacts.push((v, Contact::TriBodyVert(t as u32, pv)));
                                }
                            }
                        }
                        (1, k) => {
                            let (e0, e1) = (tri[(k + 1) % 3], tri[(k + 2) % 3]);
                            for v in [e0, e1] {
                                dists.push((v, d));
                                if d < keep {
                                    contacts.push((v, Contact::EdgeBodyVert(e0.min(e1), e0.max(e1), pv)));
                                }
                            }
                        }
                        _ => {}
                    }
                });
            }
            (dists, contacts)
        }));

        // Cloth edge against coat edge, both strictly inside.
        found.extend(par::chunks(self.edges.ends.len(), 256, |range| {
            let (mut dists, mut contacts) = (Vec::new(), Vec::new());
            for e in range {
                let [va, vb] = self.edges.ends[e];
                if !close[va as usize] && !close[vb as usize] {
                    continue;
                }
                let (a, b) = (x[va as usize], x[vb as usize]);
                coat.edge_bvh.overlapping(&Aabb::of(&[a, b]).grown(reach), &mut |ce| {
                    let [c, d] = coat.edges.ends[ce as usize].map(|v| coat.verts[v as usize]);
                    let (s, t) = closest_segments(a, b, c, d);
                    if s <= 0.0 || s >= 1.0 || t <= 0.0 || t >= 1.0 {
                        return;
                    }
                    let gap = dist(lerp(a, b, s), lerp(c, d, t));
                    if gap <= reach {
                        for v in [va, vb] {
                            dists.push((v, gap));
                            if gap < keep {
                                contacts.push((v, Contact::EdgeBodyEdge(va, vb, ce)));
                            }
                        }
                    }
                });
            }
            (dists, contacts)
        }));

        let boxes: Vec<Aabb> = (0..self.sheet.tris.len()).map(|t| Aabb::of(&self.tri(x, t as u32))).collect();
        let bvh = Bvh::build(&boxes);
        let welded = |t: u32| self.sheet.tris[t as usize].map(|v| self.weld[v as usize]);
        let pv = |v: u32| usize::from(self.sheet.panel[v as usize]);
        let pt = |t: u32| pv(self.sheet.tris[t as usize][0]);
        let panels = self.panels;
        // Two panels meet only once no edge of one passes through the other:
        // OGC keeps a state free of intersections but cannot undo one, and
        // panels placed on different mounts may start through each other.
        if apart.iter().any(|a| !a) {
            let tangled: Vec<Vec<usize>> = par::chunks(self.edges.ends.len(), 256, |range| {
                let mut out = Vec::new();
                for e in range {
                    let [va, vb] = self.edges.ends[e];
                    let (a, b) = (x[va as usize], x[vb as usize]);
                    let (na, nb) = (&self.nearby[va as usize], &self.nearby[vb as usize]);
                    bvh.overlapping(&Aabb::of(&[a, b]), &mut |t| {
                        let pair = pv(va) * panels + pt(t);
                        if apart[pair] || welded(t).iter().any(|w| na.binary_search(w).is_ok() || nb.binary_search(w).is_ok()) {
                            return;
                        }
                        if crosses(a, b, self.tri(x, t)) {
                            out.push(pair);
                        }
                    });
                }
                out
            });
            let mut stuck = vec![false; apart.len()];
            for pair in tangled.into_iter().flatten() {
                stuck[pair] = true;
                stuck[(pair % panels) * panels + pair / panels] = true;
            }
            for (a, s) in apart.iter_mut().zip(stuck) {
                *a = *a || !s;
            }
        }
        // Cloth vertex against cloth triangle, edge or vertex.
        found.extend(par::chunks(n, 256, |range| {
            let (mut dists, mut contacts) = (Vec::new(), Vec::new());
            for i in range {
                let p = x[i];
                let me = i as u32;
                bvh.overlapping(&Aabb { lo: p, hi: p }.grown(reach_s), &mut |t| {
                    if !apart[pv(me) * panels + pt(t)] || welded(t).iter().any(|w| self.nearby[i].binary_search(w).is_ok()) {
                        return;
                    }
                    let tri = self.sheet.tris[t as usize];
                    let [a, b, c] = self.tri(x, t);
                    let w = closest_on_triangle(p, a, b, c);
                    let d = dist(p, bary(a, b, c, w));
                    if d > reach_s {
                        return;
                    }
                    let (contact, others, count): (Contact, [u32; 3], usize) = match feature(w) {
                        (0, _) => (Contact::SelfTri(me, t), tri, 3),
                        (1, k) => {
                            let (e0, e1) = (tri[(k + 1) % 3], tri[(k + 2) % 3]);
                            (Contact::SelfEdge(me, e0.min(e1), e0.max(e1)), [e0, e1, 0], 2)
                        }
                        (_, k) => (Contact::SelfVert(me.min(tri[k]), me.max(tri[k])), [tri[k], 0, 0], 1),
                    };
                    for v in others[..count].iter().chain(std::iter::once(&me)) {
                        dists.push((*v, d));
                        if d < keep_s {
                            contacts.push((*v, contact));
                        }
                    }
                });
            }
            (dists, contacts)
        }));
        // Cloth edge against cloth edge, both strictly inside; each pair from its lower edge.
        found.extend(par::chunks(self.edges.ends.len(), 256, |range| {
            let (mut dists, mut contacts) = (Vec::new(), Vec::new());
            for e in range {
                let [va, vb] = self.edges.ends[e];
                let (a, b) = (x[va as usize], x[vb as usize]);
                let (na, nb) = (&self.nearby[va as usize], &self.nearby[vb as usize]);
                bvh.overlapping(&Aabb::of(&[a, b]).grown(reach_s), &mut |t| {
                    for other in self.edges.of_tri[t as usize] {
                        // An edge is tested from the first triangle on it.
                        if other as usize <= e || self.edges.faces[other as usize][0].0 != t {
                            continue;
                        }
                        let [vc, vd] = self.edges.ends[other as usize];
                        let (wc, wd) = (self.weld[vc as usize], self.weld[vd as usize]);
                        if !apart[pv(va) * panels + pv(vc)] || [wc, wd].iter().any(|w| na.binary_search(w).is_ok() || nb.binary_search(w).is_ok()) {
                            continue;
                        }
                        let (c, d) = (x[vc as usize], x[vd as usize]);
                        let (s, u) = closest_segments(a, b, c, d);
                        if s <= 0.0 || s >= 1.0 || u <= 0.0 || u >= 1.0 {
                            continue;
                        }
                        let gap = dist(lerp(a, b, s), lerp(c, d, u));
                        if gap <= reach_s {
                            for v in [va, vb, vc, vd] {
                                dists.push((v, gap));
                                if gap < keep_s {
                                    contacts.push((v, Contact::SelfEdges(va, vb, vc, vd)));
                                }
                            }
                        }
                    }
                });
            }
            (dists, contacts)
        }));

        let mut bound = vec![BOUND * reach_s; n];
        let mut all: Vec<(u32, Contact)> = Vec::new();
        for (dists, contacts) in found {
            for (v, d) in dists {
                bound[v as usize] = bound[v as usize].min(BOUND * d);
            }
            all.extend(contacts);
        }
        all.sort_unstable();
        all.dedup();
        let mut starts = vec![0u32; n + 1];
        for (v, _) in &all {
            starts[*v as usize + 1] += 1;
        }
        for i in 0..n {
            starts[i + 1] += starts[i];
        }
        Detected { starts, lists: all.into_iter().map(|(_, c)| c).collect(), bound, anchor: x.to_vec() }
    }

    /// The contact at the current positions.
    fn gap(&self, c: Contact, x: &[V3]) -> Gap {
        let coat = self.coat;
        let p = |v: u32| x[v as usize];
        let fixed = |v: u32, at: V3| Gap { delta: sub(p(v), at), share: [(v, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)], n: 1, is_self: false };
        match c {
            Contact::BodyTri(v, t) => {
                let [a, b, c] = coat.corners(t);
                fixed(v, bary(a, b, c, closest_on_triangle(p(v), a, b, c)))
            }
            Contact::BodyEdge(v, e) => {
                let [a, b] = coat.edges.ends[e as usize].map(|i| coat.verts[i as usize]);
                fixed(v, on_segment(p(v), a, b))
            }
            Contact::BodyVert(v, o) => fixed(v, coat.verts[o as usize]),
            Contact::TriBodyVert(t, o) => {
                let tri = self.sheet.tris[t as usize];
                let [a, b, c] = self.tri(x, t);
                let at = coat.verts[o as usize];
                let w = closest_on_triangle(at, a, b, c);
                Gap { delta: sub(bary(a, b, c, w), at), share: [(tri[0], w[0]), (tri[1], w[1]), (tri[2], w[2]), (0, 0.0)], n: 3, is_self: false }
            }
            Contact::EdgeBodyVert(a, b, o) => {
                let at = coat.verts[o as usize];
                let ab = sub(p(b), p(a));
                let s = (dot(sub(at, p(a)), ab) / dot(ab, ab)).clamp(0.0, 1.0);
                Gap { delta: sub(madd(p(a), ab, s), at), share: [(a, 1.0 - s), (b, s), (0, 0.0), (0, 0.0)], n: 2, is_self: false }
            }
            Contact::EdgeBodyEdge(a, b, e) => {
                let [c, d] = coat.edges.ends[e as usize].map(|i| coat.verts[i as usize]);
                let (s, t) = closest_segments(p(a), p(b), c, d);
                Gap { delta: sub(lerp(p(a), p(b), s), lerp(c, d, t)), share: [(a, 1.0 - s), (b, s), (0, 0.0), (0, 0.0)], n: 2, is_self: false }
            }
            Contact::SelfTri(v, t) => {
                let tri = self.sheet.tris[t as usize];
                let [a, b, c] = self.tri(x, t);
                let w = closest_on_triangle(p(v), a, b, c);
                Gap { delta: sub(p(v), bary(a, b, c, w)), share: [(v, 1.0), (tri[0], -w[0]), (tri[1], -w[1]), (tri[2], -w[2])], n: 4, is_self: true }
            }
            Contact::SelfEdge(v, a, b) => {
                let ab = sub(p(b), p(a));
                let s = (dot(sub(p(v), p(a)), ab) / dot(ab, ab)).clamp(0.0, 1.0);
                Gap { delta: sub(p(v), madd(p(a), ab, s)), share: [(v, 1.0), (a, s - 1.0), (b, -s), (0, 0.0)], n: 3, is_self: true }
            }
            Contact::SelfVert(v, o) => Gap { delta: sub(p(v), p(o)), share: [(v, 1.0), (o, -1.0), (0, 0.0), (0, 0.0)], n: 2, is_self: true },
            Contact::SelfEdges(a, b, c, d) => {
                let (s, t) = closest_segments(p(a), p(b), p(c), p(d));
                Gap {
                    delta: sub(lerp(p(a), p(b), s), lerp(p(c), p(d), t)),
                    share: [(a, 1.0 - s), (b, s), (c, t - 1.0), (d, -t)],
                    n: 4,
                    is_self: true,
                }
            }
        }
    }

    /// One VBD block: vertex `i` moved to the minimum of its local energy,
    /// then held inside its displacement bound; `true` when the bound held it.
    /// `shrink` is the part of each placed seam gap the stitches still allow.
    fn solve(&self, i: usize, x: &[V3], target: &[V3], found: &Detected, shrink: f64) -> V3 {
        let me = x[i];
        let inertia = self.mass[i] / (DT * DT);
        let mut f = scale(sub(target[i], me), inertia);
        let mut h: M3 = M3_ZERO;
        add_diag(&mut h, inertia);

        // StVK membrane.
        for (t, k) in &self.v_tris[i] {
            let (inv, area, mu, lambda) = self.rest[*t as usize];
            let [x0, x1, x2] = self.tri(x, *t);
            let (d1, d2) = (sub(x1, x0), sub(x2, x0));
            let f0 = add(scale(d1, inv[0][0]), scale(d2, inv[1][0]));
            let f1 = add(scale(d1, inv[0][1]), scale(d2, inv[1][1]));
            let g = match k {
                0 => [-inv[0][0] - inv[1][0], -inv[0][1] - inv[1][1]],
                1 => inv[0],
                _ => inv[1],
            };
            let (e00, e11, e01) = (0.5 * (dot(f0, f0) - 1.0), 0.5 * (dot(f1, f1) - 1.0), 0.5 * dot(f0, f1));
            let trace = e00 + e11;
            let (s00, s11, s01) = (2.0 * mu * e00 + lambda * trace, 2.0 * mu * e11 + lambda * trace, 2.0 * mu * e01);
            let (sg0, sg1) = (s00 * g[0] + s01 * g[1], s01 * g[0] + s11 * g[1]);
            f = madd(madd(f, f0, -area * sg0), f1, -area * sg1);
            // A compressed triangle's geometric term is not positive; it is left out.
            add_diag(&mut h, area * (g[0] * sg0 + g[1] * sg1).max(0.0));
            add_outer(&mut h, add(scale(f0, g[0]), scale(f1, g[1])), area * (mu + lambda));
            let gg = area * mu * (g[0] * g[0] + g[1] * g[1]);
            add_outer(&mut h, f0, gg);
            add_outer(&mut h, f1, gg);
        }
        // Quadratic bending.
        for (hinge, k) in &self.v_hinges[i] {
            let hg = &self.hinges[*hinge as usize];
            let q = &hg.q[usize::from(*k)];
            for j in 0..4 {
                f = madd(f, x[hg.v[j] as usize], -q[j]);
            }
            add_diag(&mut h, q[usize::from(*k)]);
        }
        for (other, placed, moves) in &self.v_stitch[i] {
            // While a seam closes, the later panel is sewn onto the earlier
            // one, which holds still: pulled from both sides, a panel's edge
            // rolled over its own cloth toward a partner placed above it, and
            // the seam closed on a fold between its two sides.
            if shrink > 0.0 && !moves {
                continue;
            }
            let rest = placed * shrink;
            let away = sub(me, x[*other as usize]);
            let d = len(away);
            if d > rest {
                let dir = scale(away, 1.0 / d);
                let pull = (K_STITCH * (d - rest)).min(STITCH_PULL);
                f = madd(f, dir, -pull);
                // Along n: k, or nothing once the pull is capped; across: pull / d.
                let along = if pull < STITCH_PULL { K_STITCH } else { 0.0 };
                let across = pull / d;
                add_diag(&mut h, across);
                add_outer(&mut h, dir, along - across);
            }
        }
        if let Some(pin) = &self.v_pin[i] {
            let away = sub(me, on_segment(me, pin.a, pin.b));
            let d = len(away);
            if d > pin.radius {
                let dir = scale(away, 1.0 / d);
                f = madd(f, dir, -K_PIN * (d - pin.radius));
                add_outer(&mut h, dir, K_PIN);
            }
        }
        for c in &found.lists[found.starts[i] as usize..found.starts[i + 1] as usize] {
            let gap = self.gap(*c, x);
            let r = if gap.is_self { self.r_self } else { self.r_body };
            let d = len(gap.delta);
            if d >= r || d == 0.0 {
                continue;
            }
            let mine = gap.share[..gap.n].iter().find(|(v, _)| *v as usize == i).expect("a vertex lists only its own contacts").1;
            // Quadratic inside the contact radius, a log barrier inside half of it.
            let half = r * 0.5;
            let (slope, curve) = if d >= half {
                (-K_CONTACT * (r - d), K_CONTACT)
            } else {
                let k = K_CONTACT * half * (r - half);
                (-k / d, k / (d * d))
            };
            let dir = scale(gap.delta, 1.0 / d);
            f = madd(f, dir, -slope * mine);
            add_outer(&mut h, dir, curve * mine * mine);
        }

        let moved = add(me, solve3(&h, f));
        let from = sub(moved, found.anchor[i]);
        let far = len(from);
        if far > found.bound[i] {
            madd(found.anchor[i], from, found.bound[i] / far)
        } else {
            moved
        }
    }
}

/// Sews and drapes the placed sheet on the coat: the vertices after the
/// fixed [`STEPS`] × [`ITERATIONS`]; `None` when `cancel` was raised.
pub fn drape(
    sheet: &Sheet,
    pattern: &Pattern,
    body: &Body,
    coat: &Collider,
    start: Vec<V3>,
    r_body: f64,
    progress: &mut dyn FnMut(f32),
    cancel: &AtomicBool,
) -> Option<Vec<V3>> {
    let mut x = start;
    // A vertex that starts inside the contact layer (a placement cylinder is
    // only an estimate of the coat) is lifted onto it once, each panel to its
    // own layer: lifting two panels onto one surface made them coincide, and
    // OGC's bounds froze every vertex there for good.
    for (i, p) in x.iter_mut().enumerate() {
        let lift = r_body * 1.05 + panel::LAYER * f64::from(sheet.panel[i]);
        let (d, hit) = coat.signed(*p);
        if d < lift {
            *p = madd(hit.point, hit.normal, lift);
        }
    }
    let solver = Solver::new(sheet, pattern, body, coat, &x, r_body);
    let n = x.len();
    let mut v = vec![ZERO; n];
    let mut v_last = vec![ZERO; n];
    let g_len2 = dot(GRAVITY, GRAVITY);
    let panels = solver.panels;
    // A panel always meets itself: flat on its cylinder, it starts untangled.
    let mut apart: Vec<bool> = (0..panels * panels).map(|k| k % (panels + 1) == 0).collect();
    for step in 0..STEPS {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        // OGC: one detection per step gives every vertex its anchor and bound.
        let found = solver.detect(&x, &mut apart);
        let shrink = 1.0 - ((step + 1).min(RAMP) as f64 / RAMP as f64);
        let before = x.clone();
        let target: Vec<V3> = (0..n).map(|i| madd(madd(x[i], v[i], DT), GRAVITY, DT * DT)).collect();
        // VBD §3.5 adaptive initialisation: start from inertia plus the part
        // of gravity the vertex actually followed last step. Starting from the
        // old positions left Gauss–Seidel unable to carry the whole cloth down
        // through a membrane 10⁴× stiffer than its inertia: it hung in the air.
        for i in 0..n {
            let a = scale(sub(v[i], v_last[i]), 1.0 / DT);
            let follow = (dot(a, GRAVITY) / g_len2).clamp(0.0, 1.0);
            let guess = madd(madd(x[i], v[i], DT), GRAVITY, DT * DT * follow);
            let from = sub(guess, found.anchor[i]);
            let far = len(from);
            x[i] = if far > found.bound[i] { madd(found.anchor[i], from, found.bound[i] / far) } else { guess };
        }
        for _ in 0..ITERATIONS {
            for colour in &solver.colours {
                let moved = par::map(colour, |i| solver.solve(*i as usize, &x, &target, &found, shrink));
                for (i, p) in colour.iter().zip(moved) {
                    x[*i as usize] = p;
                }
            }
        }
        let keep = if step >= SETTLE_FROM { SETTLE_DAMPING } else { DAMPING };
        v_last.clone_from(&v);
        for i in 0..n {
            v[i] = scale(sub(x[i], before[i]), keep / DT);
        }
        progress((step + 1) as f32 / STEPS as f32);
    }
    Some(x)
}
