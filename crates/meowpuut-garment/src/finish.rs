//! After the drape: the sewn garment as one welded surface, and the checks
//! of stage 6 (OUTFITS §2.1; E-BAKE-001..003).

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use meowpuut_script::outfit::pattern::{EdgeAt, Pattern};
use meowpuut_script::outfit::tables::Slot;

use crate::collider::Collider;
use crate::math::{add, cross, dist, scale, sub, unit, V3, ZERO};
use crate::panel::Sheet;
use crate::solver::{self, Fabric};
use crate::{BakeError, Code};

/// A seam may stay open by this much (E-BAKE-001).
const SEAM_GAP: f64 = 0.001;
/// The most a triangle may stretch (E-BAKE-003).
const STRETCH: f64 = 1.15;
/// The contact layer may dip this far under the band's inner limit.
const BAND_SLACK: f64 = 0.0005;

/// The sewn garment's middle surface: stitched vertices are one point.
#[derive(Clone)]
pub struct Mid {
    pub pos: Vec<V3>,
    pub normal: Vec<V3>,
    /// Sheet vertex → point.
    pub of: Vec<u32>,
    /// Point → its lowest sheet vertex.
    pub first: Vec<u32>,
    /// The sheet's triangles over points, same order.
    pub tris: Vec<[u32; 3]>,
    /// Shell thickness at each point, m.
    pub thickness: Vec<f64>,
    /// Along the surface to the nearest free edge, m.
    pub free_dist: Vec<f64>,
    /// Points next to each point, sorted.
    pub ring: Vec<Vec<u32>>,
}

pub fn area_normals(pos: &[V3], tris: &[[u32; 3]]) -> Vec<V3> {
    let mut normal = vec![ZERO; pos.len()];
    for t in tris {
        let [a, b, c] = t.map(|v| pos[v as usize]);
        let n = cross(sub(b, a), sub(c, a));
        for v in t {
            normal[*v as usize] = add(normal[*v as usize], n);
        }
    }
    normal.into_iter().map(unit).collect()
}

/// Shortest paths along the edges of `ring` from `sources` (distance 0), by
/// Dijkstra with ties to the lower vertex.
pub fn distances(pos: &[V3], ring: &[Vec<u32>], sources: &[u32]) -> (Vec<f64>, Vec<u32>) {
    let mut best = vec![f64::INFINITY; pos.len()];
    let mut from = vec![u32::MAX; pos.len()];
    // Non-negative f64 order like their bits.
    let mut heap: BinaryHeap<Reverse<(u64, u32)>> = BinaryHeap::new();
    for s in sources {
        best[*s as usize] = 0.0;
        heap.push(Reverse((0, *s)));
    }
    while let Some(Reverse((bits, v))) = heap.pop() {
        let d = f64::from_bits(bits);
        if d > best[v as usize] {
            continue;
        }
        for o in &ring[v as usize] {
            let next = d + dist(pos[v as usize], pos[*o as usize]);
            if next < best[*o as usize] {
                best[*o as usize] = next;
                from[*o as usize] = v;
                heap.push(Reverse((next.to_bits(), *o)));
            }
        }
    }
    (best, from)
}

pub fn weld(sheet: &Sheet, pattern: &Pattern, fabrics: &[Fabric], x: &[V3]) -> Mid {
    let root = solver::welds(sheet);
    let mut index = vec![u32::MAX; x.len()];
    let mut first = Vec::new();
    for (v, r) in root.iter().enumerate() {
        if *r as usize == v {
            index[v] = first.len() as u32;
            first.push(v as u32);
        }
    }
    let of: Vec<u32> = root.iter().map(|r| index[*r as usize]).collect();
    let mut pos = vec![ZERO; first.len()];
    let mut count = vec![0.0; first.len()];
    for (v, p) in x.iter().enumerate() {
        pos[of[v] as usize] = add(pos[of[v] as usize], *p);
        count[of[v] as usize] += 1.0;
    }
    for (p, c) in pos.iter_mut().zip(&count) {
        *p = scale(*p, 1.0 / c);
    }
    let tris: Vec<[u32; 3]> = sheet.tris.iter().map(|t| t.map(|v| of[v as usize])).collect();
    let mut ring: Vec<Vec<u32>> = vec![Vec::new(); pos.len()];
    for t in &tris {
        for k in 0..3 {
            ring[t[k] as usize].extend([t[(k + 1) % 3], t[(k + 2) % 3]]);
        }
    }
    for r in &mut ring {
        r.sort_unstable();
        r.dedup();
    }
    let sewn: Vec<EdgeAt> = pattern.seams.iter().flat_map(|s| [s.a, s.b]).collect();
    let mut free: Vec<u32> = Vec::new();
    for (pi, p) in pattern.panels.iter().enumerate() {
        for e in 0..p.edges.len() {
            let at = EdgeAt { panel: pi as u8, edge: e as u8 };
            if !sewn.contains(&at) {
                free.extend(sheet.edge(at).iter().map(|v| of[*v as usize]));
            }
        }
    }
    free.sort_unstable();
    free.dedup();
    let (free_dist, _) = distances(&pos, &ring, &free);
    let thickness = first.iter().map(|v| fabrics[usize::from(pattern.panels[usize::from(sheet.panel[*v as usize])].cloth)].thickness).collect();
    Mid { normal: area_normals(&pos, &tris), pos, of, first, tris, thickness, free_dist, ring }
}

fn edge_name(pattern: &Pattern, at: EdgeAt) -> String {
    let p = &pattern.panels[usize::from(at.panel)];
    format!("{}.{}", p.name, p.edges[usize::from(at.edge)].name)
}

/// Stage 6: seams closed, inside the slot band, not overstretched.
pub fn check(sheet: &Sheet, pattern: &Pattern, coat: &Collider, x: &[V3], mid: &Mid) -> Result<(), BakeError> {
    let cat = pattern.cat;
    let mut worst = (0.0, 0usize);
    for s in &sheet.stitches {
        let gap = dist(x[s.a as usize], x[s.b as usize]);
        if gap > worst.0 {
            worst = (gap, usize::from(s.seam));
        }
    }
    if worst.0 > SEAM_GAP {
        let s = &pattern.seams[worst.1];
        let (a, b) = (edge_name(pattern, s.a), edge_name(pattern, s.b));
        return Err(BakeError {
            code: Code::Seam,
            cat,
            message: format!("seam `{a} ~ {b}` stays open by {:.1} mm after the drape", worst.0 * 1000.0),
            hint: format!("the panels cannot reach each other there: make `{a}` and `{b}` meet (wider panels, or a placement closer together)."),
        });
    }

    let (lo, hi) = pattern.slot.band_mm();
    let (lo, hi) = (lo * 0.001 - BAND_SLACK, hi * 0.001);
    let away: Vec<f64> = mid.pos.iter().map(|p| coat.closest(*p).dist).collect();
    // Cloth past the band hangs when it reaches a free edge through cloth
    // past the band too: stage 9 hangs spring chains from there (OUTFITS
    // §2.6: the cape's hem hangs > 15 mm). Anywhere else it is a bubble the
    // rig carries stiffly. `body` never hangs: `outer` sits right over it.
    let mut hangs = vec![false; away.len()];
    if pattern.slot != Slot::Body {
        let mut todo: Vec<u32> = (0..away.len() as u32).filter(|i| mid.free_dist[*i as usize] == 0.0 && away[*i as usize] > hi).collect();
        for i in &todo {
            hangs[*i as usize] = true;
        }
        while let Some(i) = todo.pop() {
            for j in &mid.ring[i as usize] {
                if !hangs[*j as usize] && away[*j as usize] > hi {
                    hangs[*j as usize] = true;
                    todo.push(*j);
                }
            }
        }
    }
    let mut worst = (0.0, 0u32, 0.0);
    for (i, d) in away.iter().enumerate() {
        let off = if *d < lo {
            lo - d
        } else if *d > hi && !hangs[i] {
            d - hi
        } else {
            0.0
        };
        if off > worst.0 {
            worst = (off, mid.first[i], *d);
        }
    }
    if worst.0 > 0.0 {
        let panel = &pattern.panels[usize::from(sheet.panel[worst.1 as usize])].name;
        return Err(BakeError {
            code: Code::Band,
            cat,
            message: format!(
                "panel `{panel}` sits {:.1} mm off the coat; slot `{}` allows {}–{} mm",
                worst.2 * 1000.0,
                pattern.slot.name(),
                pattern.slot.band_mm().0,
                pattern.slot.band_mm().1
            ),
            hint: format!("fit `{panel}` closer to the body (narrower, or sewn all round), or use a slot with a wider band."),
        });
    }

    let mut worst = (0.0, 0usize);
    for (t, tri) in sheet.tris.iter().enumerate() {
        let [u0, u1, u2] = tri.map(|v| sheet.flat[v as usize]);
        let [x0, x1, x2] = tri.map(|v| x[v as usize]);
        let (e1, e2) = ([u1[0] - u0[0], u1[1] - u0[1]], [u2[0] - u0[0], u2[1] - u0[1]]);
        let det = e1[0] * e2[1] - e2[0] * e1[1];
        let (d1, d2) = (sub(x1, x0), sub(x2, x0));
        let f0 = add(scale(d1, e2[1] / det), scale(d2, -e1[1] / det));
        let f1 = add(scale(d1, -e2[0] / det), scale(d2, e1[0] / det));
        // The larger eigenvalue of FᵀF is the square of the largest stretch.
        let (a, b, c) = (crate::math::dot(f0, f0), crate::math::dot(f0, f1), crate::math::dot(f1, f1));
        let stretch = ((a + c + ((a - c) * (a - c) + 4.0 * b * b).sqrt()) * 0.5).sqrt();
        if stretch > worst.0 {
            worst = (stretch, t);
        }
    }
    if worst.0 > STRETCH {
        let panel = &pattern.panels[usize::from(sheet.panel[sheet.tris[worst.1][0] as usize])].name;
        return Err(BakeError {
            code: Code::Stretch,
            cat,
            message: format!("panel `{panel}` is stretched {:.2}× (limit {STRETCH})", worst.0),
            hint: format!("the garment is too small there: make `{panel}` about {:.0} % larger across the pull.", (worst.0 - 1.0) * 100.0),
        });
    }
    Ok(())
}
