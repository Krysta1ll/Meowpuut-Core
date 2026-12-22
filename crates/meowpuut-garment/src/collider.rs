//! The cat's coat as a static collider (OUTFITS §2.1 stage 5), and the
//! edge tables both the coat and the cloth need.

use crate::bvh::{Aabb, Bvh};
use crate::math::{bary, closest_on_triangle, cross, dist, sub, unit, V3};

/// The unique edges of a triangle list.
pub struct Edges {
    /// `[low vertex, high vertex]`, sorted.
    pub ends: Vec<[u32; 2]>,
    /// Per triangle, the edge opposite each corner.
    pub of_tri: Vec<[u32; 3]>,
    /// Per edge, the triangles on it and the corner of each that faces it.
    pub faces: Vec<Vec<(u32, u8)>>,
}

pub fn edges(tris: &[[u32; 3]]) -> Edges {
    let mut all: Vec<([u32; 2], u32, u8)> = Vec::with_capacity(tris.len() * 3);
    for (t, tri) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (tri[(k + 1) % 3], tri[(k + 2) % 3]);
            all.push(([a.min(b), a.max(b)], t as u32, k as u8));
        }
    }
    all.sort();
    let mut out = Edges { ends: Vec::new(), of_tri: vec![[0; 3]; tris.len()], faces: Vec::new() };
    for (ends, t, k) in all {
        if out.ends.last() != Some(&ends) {
            out.ends.push(ends);
            out.faces.push(Vec::new());
        }
        let e = out.ends.len() - 1;
        out.faces[e].push((t, k));
        out.of_tri[t as usize][usize::from(k)] = e as u32;
    }
    out
}

/// The closest point of a surface.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub tri: u32,
    pub w: [f64; 3],
    pub point: V3,
    pub dist: f64,
    /// The triangle's unit normal.
    pub normal: V3,
}

/// A triangle surface that answers closest-point questions.
pub struct Surface {
    pub verts: Vec<V3>,
    pub tris: Vec<[u32; 3]>,
    pub tri_bvh: Bvh,
}

impl Surface {
    pub fn new(verts: Vec<V3>, tris: Vec<[u32; 3]>) -> Surface {
        let boxes: Vec<Aabb> = tris.iter().map(|t| Aabb::of(&t.map(|v| verts[v as usize]))).collect();
        Surface { tri_bvh: Bvh::build(&boxes), verts, tris }
    }

    pub fn corners(&self, t: u32) -> [V3; 3] {
        self.tris[t as usize].map(|v| self.verts[v as usize])
    }

    /// The closest point of the surface to `p`, however far.
    pub fn closest(&self, p: V3) -> Hit {
        let mut best = [0.0; 3];
        let mut best_d = f64::INFINITY;
        let (tri, _) = self.tri_bvh.nearest(p, &mut |t| {
            let [a, b, c] = self.corners(t);
            let w = closest_on_triangle(p, a, b, c);
            let q = sub(p, bary(a, b, c, w));
            let d = q[0] * q[0] + q[1] * q[1] + q[2] * q[2];
            if d < best_d {
                best_d = d;
                best = w;
            }
            d
        });
        let [a, b, c] = self.corners(tri);
        let point = bary(a, b, c, best);
        Hit { tri, w: best, point, dist: dist(p, point), normal: unit(cross(sub(b, a), sub(c, a))) }
    }

    /// The distance from the surface to `p`, negative when `p` is behind
    /// the closest triangle.
    pub fn signed(&self, p: V3) -> (f64, Hit) {
        let hit = self.closest(p);
        let side = crate::math::dot(sub(p, hit.point), hit.normal);
        (if side < 0.0 { -hit.dist } else { hit.dist }, hit)
    }
}

/// The coat with the edge and vertex tables contact needs.
pub struct Collider {
    pub surface: Surface,
    pub edges: Edges,
    /// Triangles at each vertex.
    pub valence: Vec<u32>,
    pub vert_bvh: Bvh,
    pub edge_bvh: Bvh,
}

impl std::ops::Deref for Collider {
    type Target = Surface;

    fn deref(&self) -> &Surface {
        &self.surface
    }
}

impl Collider {
    pub fn new(verts: Vec<V3>, tris: Vec<[u32; 3]>) -> Collider {
        let edges = edges(&tris);
        let mut valence = vec![0u32; verts.len()];
        for t in &tris {
            for v in t {
                valence[*v as usize] += 1;
            }
        }
        let vert_boxes: Vec<Aabb> = verts.iter().map(|v| Aabb { lo: *v, hi: *v }).collect();
        let edge_boxes: Vec<Aabb> = edges.ends.iter().map(|e| Aabb::of(&e.map(|v| verts[v as usize]))).collect();
        Collider {
            vert_bvh: Bvh::build(&vert_boxes),
            edge_bvh: Bvh::build(&edge_boxes),
            surface: Surface::new(verts, tris),
            edges,
            valence,
        }
    }
}
