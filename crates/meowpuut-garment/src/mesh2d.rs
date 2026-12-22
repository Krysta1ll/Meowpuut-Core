//! Constrained Delaunay triangulation of one panel on the 0.01 mm integer
//! grid. Every decision is an exact integer predicate (i128), so the same
//! points give the same triangles on every platform (OUTFITS §2.1 stage 3).

pub type P2 = [i64; 2];

const NONE: u32 = u32::MAX;

/// Twice the signed area of `abc`: positive when counter-clockwise.
pub fn orient(a: P2, b: P2, c: P2) -> i128 {
    (i128::from(b[0]) - i128::from(a[0])) * (i128::from(c[1]) - i128::from(a[1]))
        - (i128::from(b[1]) - i128::from(a[1])) * (i128::from(c[0]) - i128::from(a[0]))
}

/// Positive when `d` is strictly inside the circle through counter-clockwise `abc`.
fn incircle(a: P2, b: P2, c: P2, d: P2) -> i128 {
    let row = |p: P2| {
        let (x, y) = (i128::from(p[0]) - i128::from(d[0]), i128::from(p[1]) - i128::from(d[1]));
        (x, y, x * x + y * y)
    };
    let ((ax, ay, al), (bx, by, bl), (cx, cy, cl)) = (row(a), row(b), row(c));
    ax * (by * cl - bl * cy) - ay * (bx * cl - bl * cx) + al * (bx * cy - by * cx)
}

/// Closed segments `ab` and `cd` share a point.
fn touch(a: P2, b: P2, c: P2, d: P2) -> bool {
    let within = |a: P2, b: P2, p: P2| {
        p[0] >= a[0].min(b[0]) && p[0] <= a[0].max(b[0]) && p[1] >= a[1].min(b[1]) && p[1] <= a[1].max(b[1])
    };
    let (o1, o2, o3, o4) =
        (orient(a, b, c).signum(), orient(a, b, d).signum(), orient(c, d, a).signum(), orient(c, d, b).signum());
    (o1 * o2 < 0 && o3 * o4 < 0)
        || (o1 == 0 && within(a, b, c))
        || (o2 == 0 && within(a, b, d))
        || (o3 == 0 && within(c, d, a))
        || (o4 == 0 && within(c, d, b))
}

/// The ring is a simple polygon: no two edges meet except neighbours at
/// their shared corner.
pub fn is_simple(ring: &[P2]) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    for i in 0..n {
        let (a, b, c) = (ring[i], ring[(i + 1) % n], ring[(i + 2) % n]);
        if a == b || (orient(a, b, c) == 0 && (a[0] - b[0]) * (c[0] - b[0]) + (a[1] - b[1]) * (c[1] - b[1]) > 0) {
            return false;
        }
        for j in (i + 2)..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            if touch(a, b, ring[j], ring[(j + 1) % n]) {
                return false;
            }
        }
    }
    true
}

/// Even-odd test of `p` against the ring, both scaled by `k` on the ring
/// side: `p` is in ring units × `k`.
fn inside(ring: &[P2], p: P2, k: i64) -> bool {
    let mut odd = false;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let (a, b) = ([a[0] * k, a[1] * k], [b[0] * k, b[1] * k]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let side = orient(a, b, p);
            if (b[1] > a[1] && side > 0) || (b[1] < a[1] && side < 0) {
                odd = !odd;
            }
        }
    }
    odd
}

/// `p` is strictly inside the ring.
pub fn contains(ring: &[P2], p: P2) -> bool {
    inside(ring, p, 1)
}

#[derive(Clone, Copy)]
struct Tri {
    v: [u32; 3],
    /// `n[i]` is across the edge opposite `v[i]`.
    n: [u32; 3],
}

struct Mesh<'p> {
    pts: &'p [P2],
    tris: Vec<Tri>,
    /// One triangle at each vertex.
    at: Vec<u32>,
}

impl Mesh<'_> {
    fn p(&self, v: u32) -> P2 {
        self.pts[v as usize]
    }

    fn index(&self, t: u32, v: u32) -> usize {
        self.tris[t as usize].v.iter().position(|x| *x == v).expect("the triangle has the vertex")
    }

    fn relink(&mut self, t: u32, from: u32, to: u32) {
        if t != NONE {
            let n = &mut self.tris[t as usize].n;
            let i = n.iter().position(|x| *x == from).expect("neighbours point at each other");
            n[i] = to;
        }
    }

    /// The triangle holding `p`, walking from `start`.
    fn locate(&self, start: u32, p: P2) -> u32 {
        let mut t = start;
        'walk: loop {
            let tri = &self.tris[t as usize];
            for i in 0..3 {
                if orient(self.p(tri.v[(i + 1) % 3]), self.p(tri.v[(i + 2) % 3]), p) < 0 {
                    t = tri.n[i];
                    continue 'walk;
                }
            }
            return t;
        }
    }

    /// Bowyer–Watson: replaces the triangles whose circle holds `v` with a
    /// fan around it; returns one of the new triangles.
    fn insert(&mut self, v: u32, start: u32) -> u32 {
        let p = self.p(v);
        let first = self.locate(start, p);
        let mut cavity = vec![first];
        // (a, b, outer neighbour) of every edge of the cavity's rim.
        let mut rim: Vec<(u32, u32, u32)> = Vec::new();
        let mut i = 0;
        while i < cavity.len() {
            let tri = self.tris[cavity[i] as usize];
            for e in 0..3 {
                let out = tri.n[e];
                if cavity.contains(&out) {
                    continue;
                }
                let holds = out != NONE && {
                    let o = &self.tris[out as usize];
                    incircle(self.p(o.v[0]), self.p(o.v[1]), self.p(o.v[2]), p) > 0
                };
                if holds {
                    cavity.push(out);
                } else {
                    rim.push((tri.v[(e + 1) % 3], tri.v[(e + 2) % 3], out));
                }
            }
            i += 1;
        }
        // The rim has two more edges than the cavity has triangles.
        let slots: Vec<u32> = (0..rim.len())
            .map(|k| if k < cavity.len() { cavity[k] } else { (self.tris.len() + k - cavity.len()) as u32 })
            .collect();
        self.tris.resize(self.tris.len() + rim.len() - cavity.len(), Tri { v: [0; 3], n: [NONE; 3] });
        for (k, (a, b, out)) in rim.iter().enumerate() {
            let next = rim.iter().position(|r| r.0 == *b).expect("the rim is a closed loop");
            let prev = rim.iter().position(|r| r.1 == *a).expect("the rim is a closed loop");
            self.tris[slots[k] as usize] = Tri { v: [v, *a, *b], n: [*out, slots[next], slots[prev]] };
            if *out != NONE {
                let o = &mut self.tris[*out as usize];
                let e = (0..3).find(|e| o.v[(e + 1) % 3] == *b && o.v[(e + 2) % 3] == *a).expect("the outer triangle shares the rim edge");
                o.n[e] = slots[k];
            }
            self.at[*a as usize] = slots[k];
        }
        self.at[v as usize] = slots[0];
        slots[0]
    }

    /// The triangle with the directed edge `c → d` and the index of its third vertex.
    fn find_edge(&self, c: u32, d: u32) -> Option<(u32, usize)> {
        let start = self.at[c as usize];
        let mut t = start;
        loop {
            let i = self.index(t, c);
            let tri = &self.tris[t as usize];
            if tri.v[(i + 1) % 3] == d {
                return Some((t, (i + 2) % 3));
            }
            // Counter-clockwise around `c`: across the edge `c → v[i + 2]`... the edge opposite v[i + 1].
            t = tri.n[(i + 1) % 3];
            if t == start {
                return None;
            }
        }
    }

    /// Swaps the diagonal of the two triangles on the edge opposite `v[i]` of `t`.
    fn flip(&mut self, t: u32, i: usize) {
        let a = self.tris[t as usize];
        let u = a.n[i];
        let b = self.tris[u as usize];
        let j = b.n.iter().position(|x| *x == t).expect("neighbours point at each other");
        let (p, q, r, s) = (a.v[i], a.v[(i + 1) % 3], a.v[(i + 2) % 3], b.v[j]);
        let (t_pq, t_rp) = (a.n[(i + 2) % 3], a.n[(i + 1) % 3]);
        let (u_qs, u_sr) = (b.n[(j + 1) % 3], b.n[(j + 2) % 3]);
        self.tris[t as usize] = Tri { v: [p, q, s], n: [u_qs, u, t_pq] };
        self.tris[u as usize] = Tri { v: [p, s, r], n: [u_sr, t_rp, t] };
        self.relink(u_qs, u, t);
        self.relink(t_rp, t, u);
        self.at[p as usize] = t;
        self.at[q as usize] = t;
        self.at[s as usize] = t;
        self.at[r as usize] = u;
    }

    /// Makes `a b` an edge by flipping every edge it crosses (Sloan 1993).
    /// No other point lies on `a b`: the ring is simple and inner points
    /// keep their distance from it.
    fn constrain(&mut self, a: u32, b: u32) {
        if self.find_edge(a, b).is_some() {
            return;
        }
        let (pa, pb) = (self.p(a), self.p(b));
        let side = |m: &Mesh<'_>, v: u32| orient(pa, pb, m.p(v));
        // The triangle at `a` that `a b` leaves through, then every edge crossed on the way to `b`.
        let mut t = self.at[a as usize];
        let mut crossed: std::collections::VecDeque<(u32, u32)> = std::collections::VecDeque::new();
        loop {
            let i = self.index(t, a);
            let tri = &self.tris[t as usize];
            let (q, r) = (tri.v[(i + 1) % 3], tri.v[(i + 2) % 3]);
            if side(self, q) < 0 && side(self, r) > 0 {
                crossed.push_back((q, r));
                t = tri.n[i];
                break;
            }
            t = tri.n[(i + 1) % 3];
        }
        loop {
            let &(q, r) = crossed.back().expect("at least one edge is crossed");
            // `t` holds the edge `r → q`; `s` is its third vertex.
            let i = (self.index(t, r) + 2) % 3;
            let tri = &self.tris[t as usize];
            let s = tri.v[i];
            if s == b {
                break;
            }
            if side(self, s) > 0 {
                crossed.push_back((q, s));
                t = tri.n[self.index(t, r)];
            } else {
                crossed.push_back((s, r));
                t = tri.n[self.index(t, q)];
            }
        }
        while let Some((c, d)) = crossed.pop_front() {
            let (t, i) = self.find_edge(c, d).expect("a crossed edge is in the mesh");
            let p = self.tris[t as usize].v[i];
            let u = self.tris[t as usize].n[i];
            let j = self.tris[u as usize].n.iter().position(|x| *x == t).expect("neighbours point at each other");
            let s = self.tris[u as usize].v[j];
            let (pp, pc, pd, ps) = (self.p(p), self.p(c), self.p(d), self.p(s));
            if orient(pp, pc, ps) <= 0 || orient(ps, pd, pp) <= 0 {
                crossed.push_back((c, d));
                continue;
            }
            self.flip(t, i);
            let ends = |v: u32| v == a || v == b;
            if !ends(p) && !ends(s) && side(self, p).signum() * side(self, s).signum() < 0 {
                crossed.push_back((p, s));
            }
        }
    }
}

/// The triangles (counter-clockwise, indices into `ring ++ inner`) of the
/// constrained Delaunay triangulation of the simple polygon `ring` with the
/// extra points `inner` strictly inside it.
pub fn triangulate(ring: &[P2], inner: &[P2]) -> Vec<[u32; 3]> {
    let n = (ring.len() + inner.len()) as u32;
    let mut pts: Vec<P2> = ring.iter().chain(inner).copied().collect();
    let (mut lo, mut hi) = (ring[0], ring[0]);
    for p in ring {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    }
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1) * 16;
    let (cx, cy) = ((lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2);
    pts.extend([[cx - span, cy - span], [cx + span, cy - span], [cx, cy + span]]);
    let mut mesh = Mesh { pts: &pts, tris: vec![Tri { v: [n, n + 1, n + 2], n: [NONE; 3] }], at: vec![0; pts.len()] };
    let mut last = 0;
    for v in 0..n {
        last = mesh.insert(v, last);
    }
    for i in 0..ring.len() {
        mesh.constrain(i as u32, ((i + 1) % ring.len()) as u32);
    }
    mesh.tris
        .iter()
        .filter(|t| t.v.iter().all(|v| *v < n))
        .filter(|t| {
            let [a, b, c] = t.v.map(|v| pts[v as usize]);
            inside(ring, [a[0] + b[0] + c[0], a[1] + b[1] + c[1]], 3)
        })
        .map(|t| t.v)
        .collect()
}
