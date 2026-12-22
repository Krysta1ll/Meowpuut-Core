//! Stage 11 (OUTFITS §2.1): level-of-detail meshes by quadric error
//! simplification (Garland & Heckbert 1997, in the manner of
//! meshoptimizer: a collapse moves one vertex onto its neighbour, so no new
//! positions or attributes are invented). Seams between panels collapse
//! only along themselves; hems and ridges only along their rails. The order
//! of collapses is the order of (error, vertex, vertex): deterministic.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::detail::{Detail, Face};
use crate::math::{cross, dot, len, sub, unit, V3};

/// A collapse may not turn a face by more than this (cosine).
const FLIP_COS: f64 = 0.2;

/// A symmetric 4×4 quadric: xx xy xz xw yy yz yw zz zw ww.
type Quadric = [f64; 10];

fn plane(q: &mut Quadric, n: V3, d: f64, w: f64) {
    let p = [n[0], n[1], n[2], d];
    let mut k = 0;
    for i in 0..4 {
        for j in i..4 {
            q[k] += w * p[i] * p[j];
            k += 1;
        }
    }
}

fn error(q: &Quadric, p: V3) -> f64 {
    let (x, y, z) = (p[0], p[1], p[2]);
    q[0] * x * x + 2.0 * q[1] * x * y + 2.0 * q[2] * x * z + 2.0 * q[3] * x + q[4] * y * y + 2.0 * q[5] * y * z + 2.0 * q[6] * y + q[7] * z * z + 2.0 * q[8] * z + q[9]
}

struct Mesh<'d> {
    detail: &'d Detail,
    faces: Vec<Face>,
    alive: Vec<bool>,
    /// Faces at each point.
    at: Vec<Vec<u32>>,
    quadric: Vec<Quadric>,
    version: Vec<u32>,
    count: usize,
}

impl Mesh<'_> {
    fn corner(&self, f: u32, point: u32) -> usize {
        self.faces[f as usize].p.iter().position(|p| *p == point).expect("the face is at the point")
    }

    fn neighbours(&self, u: u32) -> Vec<u32> {
        let mut out: Vec<u32> = self.at[u as usize].iter().flat_map(|f| self.faces[*f as usize].p).filter(|p| *p != u).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    fn cost(&self, u: u32, v: u32) -> f64 {
        let p = self.detail.pos[v as usize];
        (error(&self.quadric[u as usize], p) + error(&self.quadric[v as usize], p)).max(0.0)
    }

    /// The wedge each face at `u` would take at `v`, when `u` may move onto `v`.
    fn plan(&self, u: u32, v: u32) -> Option<Vec<(u32, u32)>> {
        let d = self.detail;
        if d.rail[u as usize] != 0 && d.rail[u as usize] != d.rail[v as usize] {
            return None;
        }
        let shared: Vec<u32> = self.at[u as usize].iter().copied().filter(|f| self.faces[*f as usize].p.contains(&v)).collect();
        // The edge's two faces and nothing else join `u` and `v`.
        let mut thirds: Vec<u32> = shared.iter().flat_map(|f| self.faces[*f as usize].p).filter(|p| *p != u && *p != v).collect();
        thirds.sort_unstable();
        let (nu, nv) = (self.neighbours(u), self.neighbours(v));
        let common: Vec<u32> = nu.iter().copied().filter(|p| nv.binary_search(p).is_ok()).collect();
        if shared.len() > 2 || common != thirds {
            return None;
        }
        // A point where panels meet moves only along the seam.
        let mut wedges_u: Vec<u32> = self.at[u as usize].iter().map(|f| self.faces[*f as usize].w[self.corner(*f, u)]).collect();
        wedges_u.sort_unstable();
        wedges_u.dedup();
        if wedges_u.len() > 1 {
            let mut on_edge: Vec<u32> = shared.iter().map(|f| self.faces[*f as usize].w[self.corner(*f, u)]).collect();
            on_edge.sort_unstable();
            on_edge.dedup();
            if on_edge.len() < 2 {
                return None;
            }
        }
        let mut moves = Vec::new();
        for f in &self.at[u as usize] {
            let face = &self.faces[*f as usize];
            if face.p.contains(&v) {
                continue;
            }
            let k = self.corner(*f, u);
            let panel = d.wedges[face.w[k] as usize].panel;
            // `v`'s own wedge on the same panel, from its lowest face.
            let wedge = self.at[v as usize].iter().map(|g| self.faces[*g as usize].w[self.corner(*g, v)]).find(|w| d.wedges[*w as usize].panel == panel)?;
            let mut moved = face.p.map(|p| d.pos[p as usize]);
            let old = cross(sub(moved[1], moved[0]), sub(moved[2], moved[0]));
            moved[k] = d.pos[v as usize];
            let new = cross(sub(moved[1], moved[0]), sub(moved[2], moved[0]));
            if dot(old, new) <= FLIP_COS * len(old) * len(new) {
                return None;
            }
            moves.push((*f, wedge));
        }
        Some(moves)
    }

    fn collapse(&mut self, u: u32, v: u32, moves: &[(u32, u32)]) {
        let gone: Vec<u32> = self.at[u as usize].iter().copied().filter(|f| self.faces[*f as usize].p.contains(&v)).collect();
        for f in &gone {
            self.alive[*f as usize] = false;
            self.count -= 1;
            for p in self.faces[*f as usize].p {
                self.at[p as usize].retain(|g| g != f);
            }
        }
        for (f, wedge) in moves {
            let k = self.corner(*f, u);
            self.faces[*f as usize].p[k] = v;
            self.faces[*f as usize].w[k] = *wedge;
            self.at[v as usize].push(*f);
        }
        self.at[v as usize].sort_unstable();
        self.at[u as usize].clear();
        let add = self.quadric[u as usize];
        for (a, b) in self.quadric[v as usize].iter_mut().zip(add) {
            *a += b;
        }
        self.version[u as usize] += 1;
        self.version[v as usize] += 1;
    }
}

/// `faces` (a subset of the detail's, or an earlier result) simplified to at
/// most `target` triangles, or as far as the rules allow.
pub fn simplify(detail: &Detail, faces: &[Face], target: usize) -> Vec<Face> {
    let n = detail.pos.len();
    let mut mesh = Mesh {
        detail,
        faces: faces.to_vec(),
        alive: vec![true; faces.len()],
        at: vec![Vec::new(); n],
        quadric: vec![[0.0; 10]; n],
        version: vec![0; n],
        count: faces.len(),
    };
    for (f, face) in faces.iter().enumerate() {
        let [a, b, c] = face.p.map(|p| detail.pos[p as usize]);
        let normal = cross(sub(b, a), sub(c, a));
        let area = 0.5 * len(normal);
        let unit_n = unit(normal);
        for p in face.p {
            mesh.at[p as usize].push(f as u32);
            plane(&mut mesh.quadric[p as usize], unit_n, -dot(unit_n, a), area);
        }
    }
    type Entry = Reverse<(u64, u32, u32, u32, u32)>;
    let mut heap: BinaryHeap<Entry> = BinaryHeap::new();
    let push = |mesh: &Mesh<'_>, heap: &mut BinaryHeap<Entry>, u: u32, v: u32| {
        heap.push(Reverse((mesh.cost(u, v).to_bits(), u, v, mesh.version[u as usize], mesh.version[v as usize])));
    };
    for u in 0..n as u32 {
        for v in mesh.neighbours(u) {
            push(&mesh, &mut heap, u, v);
        }
    }
    while mesh.count > target {
        let Some(Reverse((_, u, v, vu, vv))) = heap.pop() else { break };
        if mesh.version[u as usize] != vu || mesh.version[v as usize] != vv {
            continue;
        }
        let Some(moves) = mesh.plan(u, v) else { continue };
        mesh.collapse(u, v, &moves);
        for o in mesh.neighbours(v) {
            push(&mesh, &mut heap, o, v);
            push(&mesh, &mut heap, v, o);
        }
    }
    mesh.faces.iter().zip(&mesh.alive).filter(|(_, alive)| **alive).map(|(f, _)| *f).collect()
}
