//! Stage 7 (OUTFITS §2.1): the welded middle surface becomes a garment with
//! construction detail as geometry — a shell of the cloth's thickness, a
//! rolled hem round every free edge, a raised ridge along every seam — and
//! the UV layout fabrics expect (PET_OUTFIT §3.8).

use meowpuut_script::outfit::pattern::Pattern;

use crate::collider;
use crate::finish::Mid;
use crate::math::{add, cross, dot, madd, scale, sub, unit, V3, ZERO};
use crate::panel::Sheet;

/// A hem's roll stands this far proud of the shell.
const HEM_LIP: f64 = 0.0004;
/// A seam ridge: half width, height over the shell, how far its feet sink in.
const RIDGE_HALF: f64 = 0.0008;
const RIDGE_HEIGHT: f64 = 0.0005;
const RIDGE_SINK: f64 = 0.0001;
const SQRT_HALF: f64 = std::f64::consts::FRAC_1_SQRT_2;

/// Rails: a point on one may only slide along it when the mesh is
/// simplified, so hems and ridges thin out lengthwise and keep their section.
pub const RAIL_HEM: u8 = 1;
pub const RAIL_RIDGE: u8 = 6;

/// What a triangle corner carries besides its position: one per sheet vertex.
#[derive(Clone, Copy, Debug)]
pub struct Wedge {
    /// Panel coordinates in cm (`TEXCOORD_0`).
    pub uv0: [f64; 2],
    /// 0..1 across the panel's box (`TEXCOORD_1`).
    pub uv1: [f64; 2],
    pub panel: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Face {
    pub p: [u32; 3],
    pub w: [u32; 3],
    pub region: u8,
}

pub struct Detail {
    pub pos: Vec<V3>,
    /// The middle-surface point each position came from: its skin weights.
    pub source: Vec<u32>,
    pub rail: Vec<u8>,
    pub wedges: Vec<Wedge>,
    pub faces: Vec<Face>,
}

pub fn build(sheet: &Sheet, pattern: &Pattern, mid: &Mid) -> Detail {
    let m = mid.pos.len() as u32;
    let wedges: Vec<Wedge> = (0..sheet.flat.len())
        .map(|v| {
            let (f, panel) = (sheet.flat[v], sheet.panel[v]);
            let b = sheet.bbox[usize::from(panel)];
            Wedge { uv0: [f[0] * 100.0, f[1] * 100.0], uv1: [(f[0] - b[0]) / b[2], (f[1] - b[1]) / b[3]], panel }
        })
        .collect();
    let half = |i: u32| 0.5 * mid.thickness[i as usize];
    // Outer face points, then inner face points.
    let mut pos: Vec<V3> = (0..m).map(|i| madd(mid.pos[i as usize], mid.normal[i as usize], half(i))).collect();
    pos.extend((0..m).map(|i| madd(mid.pos[i as usize], mid.normal[i as usize], -half(i))));
    let mut source: Vec<u32> = (0..m).chain(0..m).collect();
    let mut rail = vec![0u8; pos.len()];
    let mut faces = Vec::new();
    for (t, tri) in mid.tris.iter().enumerate() {
        // A triangle whose corners were sewn into one point has no area.
        if tri[0] == tri[1] || tri[1] == tri[2] || tri[0] == tri[2] {
            continue;
        }
        let w = sheet.tris[t];
        let panel = &pattern.panels[usize::from(sheet.panel[w[0] as usize])];
        faces.push(Face { p: *tri, w, region: panel.region });
        faces.push(Face { p: [m + tri[0], m + tri[2], m + tri[1]], w: [w[0], w[2], w[1]], region: panel.inside });
    }

    // Rolled hems: every edge of the sewn surface with one triangle is free.
    let edges = collider::edges(&mid.tris);
    let mut out_dir = vec![ZERO; m as usize];
    let mut free: Vec<(u32, u8)> = Vec::new();
    for faces_on in &edges.faces {
        if let [(t, k)] = faces_on[..] {
            let tri = mid.tris[t as usize];
            if tri[0] == tri[1] || tri[1] == tri[2] || tri[0] == tri[2] {
                continue;
            }
            let (a, b) = (tri[(usize::from(k) + 1) % 3], tri[(usize::from(k) + 2) % 3]);
            let [p0, p1, p2] = tri.map(|v| mid.pos[v as usize]);
            let away = cross(sub(mid.pos[b as usize], mid.pos[a as usize]), cross(sub(p1, p0), sub(p2, p0)));
            out_dir[a as usize] = add(out_dir[a as usize], unit(away));
            out_dir[b as usize] = add(out_dir[b as usize], unit(away));
            free.push((t, k));
        }
    }
    // Per free point: the first of its three roll points.
    let mut roll = vec![u32::MAX; m as usize];
    let mut ring_of = |i: u32, pos: &mut Vec<V3>, source: &mut Vec<u32>, rail: &mut Vec<u8>| -> [u32; 5] {
        if roll[i as usize] == u32::MAX {
            roll[i as usize] = pos.len() as u32;
            let n = mid.normal[i as usize];
            let d = unit(madd(out_dir[i as usize], n, -dot(out_dir[i as usize], n)));
            let r = half(i) + HEM_LIP;
            for (up, out) in [(SQRT_HALF, SQRT_HALF), (0.0, 1.0), (-SQRT_HALF, SQRT_HALF)] {
                pos.push(add(mid.pos[i as usize], add(scale(n, r * up), scale(d, r * out))));
                source.push(i);
                rail.push(RAIL_HEM + 1 + (pos.len() as u32 - 1 - roll[i as usize]) as u8);
            }
            rail[i as usize] = RAIL_HEM;
            rail[(m + i) as usize] = RAIL_HEM + 4;
        }
        let at = roll[i as usize];
        [i, at, at + 1, at + 2, m + i]
    };
    for (t, k) in free {
        let k = usize::from(k);
        let (tri, w) = (mid.tris[t as usize], sheet.tris[t as usize]);
        let (a, b) = (tri[(k + 1) % 3], tri[(k + 2) % 3]);
        let (wa, wb) = (w[(k + 1) % 3], w[(k + 2) % 3]);
        let region = pattern.panels[usize::from(sheet.panel[wa as usize])].region;
        let u = ring_of(a, &mut pos, &mut source, &mut rail);
        let v = ring_of(b, &mut pos, &mut source, &mut rail);
        for j in 0..4 {
            faces.push(Face { p: [u[j], u[j + 1], v[j]], w: [wa, wa, wb], region });
            faces.push(Face { p: [v[j], u[j + 1], v[j + 1]], w: [wb, wa, wb], region });
        }
    }

    // Seam ridges: a small roof along each seam, on the outer face.
    for (si, seam) in pattern.seams.iter().enumerate() {
        let mut line: Vec<(u32, u32)> = Vec::new();
        for s in sheet.stitches.iter().filter(|s| usize::from(s.seam) == si) {
            let point = mid.of[s.a as usize];
            if line.last().is_none_or(|l| l.0 != point) {
                line.push((point, s.a));
            }
        }
        if line.len() < 2 {
            continue;
        }
        let region = pattern.panels[usize::from(seam.a.panel)].region;
        let first = pos.len() as u32;
        for (i, (point, _)) in line.iter().enumerate() {
            let (before, after) = (line[i.saturating_sub(1)].0, line[(i + 1).min(line.len() - 1)].0);
            let n = mid.normal[*point as usize];
            let side = unit(cross(n, sub(mid.pos[after as usize], mid.pos[before as usize])));
            let top = madd(mid.pos[*point as usize], n, half(*point));
            let foot = madd(top, n, -RIDGE_SINK);
            pos.extend([madd(foot, side, RIDGE_HALF), madd(top, n, RIDGE_HEIGHT), madd(foot, side, -RIDGE_HALF)]);
            source.extend([*point; 3]);
            rail.extend([RAIL_RIDGE, RAIL_RIDGE + 1, RAIL_RIDGE + 2]);
        }
        for i in 0..line.len() as u32 - 1 {
            let (l0, a0, r0) = (first + 3 * i, first + 3 * i + 1, first + 3 * i + 2);
            let (l1, a1, r1) = (l0 + 3, a0 + 3, r0 + 3);
            let (w0, w1) = (line[i as usize].1, line[i as usize + 1].1);
            for (p, w) in [([l0, a0, l1], [w0, w0, w1]), ([a0, a1, l1], [w0, w1, w1]), ([a0, r0, a1], [w0, w0, w1]), ([r0, r1, a1], [w0, w1, w1])] {
                faces.push(Face { p, w, region });
            }
        }
    }
    Detail { pos, source, rail, wedges, faces }
}
