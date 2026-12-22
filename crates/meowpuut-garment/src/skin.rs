//! Stages 8–10 (OUTFITS §2.1): skin weights carried over from the coat
//! (Abdrashitov et al., "Robust Skin Weights Transfer via Weight
//! Inpainting", SIGGRAPH Asia 2023: copy where the match is sure, solve for
//! the rest), spring chains for the hanging hems, and the pose check.

use crate::body::{Body, BONES};
use crate::collider::{Collider, Surface};
use crate::finish::{area_normals, distances, Mid};
use crate::math::{cross, dist, dot, len, madd, rotation_between, scale, sub, unit, M34, V3, ZERO};
use crate::par;
use crate::solver::Fabric;

/// A match with the coat is sure within this distance and normal agreement.
const SURE_DIST: f64 = 0.02;
const SURE_COS: f64 = 0.5;
/// Conjugate-gradient iterations of the inpainting solve, fixed.
const CG_ITERATIONS: usize = 120;
/// A free edge this far off the coat hangs (stage 9).
const HANG: f64 = 0.015;
/// Chains: at most this many, tips at least this far apart, one joint per this length.
const CHAINS: usize = 4;
const CHAIN_APART: f64 = 0.04;
const JOINT_EVERY: f64 = 0.025;
const JOINTS: usize = 4;
/// A point this deep in the hanging part follows its chain only.
const SPRING_BLEND: f64 = 0.02;
/// The garment may enter the coat by this much in a pose (E-BAKE-004).
const POSE_DEPTH: f64 = 0.003;
/// One automatic fix: the failing region moves out by this much.
const INFLATE: f64 = 0.001;

#[derive(Clone, Debug)]
pub struct Chain {
    /// The `rig24` bone the chain hangs from.
    pub parent: u8,
    /// Rest positions from the root; the last is the tip, not a joint.
    pub points: Vec<V3>,
    pub stiffness: f64,
    pub drag: f64,
    pub radius: f64,
}

/// Up to four influences per point, heaviest first, summing to 1. Joints
/// past the rig are spring joints in chain order.
pub type Influences = [(u8, f64); 4];

pub struct Skin {
    pub weights: Vec<Influences>,
    pub chains: Vec<Chain>,
}

impl Skin {
    /// The first joint index of each chain.
    pub fn chain_base(&self) -> Vec<usize> {
        let mut at = BONES.len();
        self.chains
            .iter()
            .map(|c| {
                let base = at;
                at += c.points.len() - 1;
                base
            })
            .collect()
    }
}

fn top4(dense: &[f64]) -> Influences {
    let mut order: Vec<usize> = (0..dense.len()).filter(|j| dense[*j] > 0.0).collect();
    order.sort_by(|a, b| dense[*b].total_cmp(&dense[*a]).then(a.cmp(b)));
    order.truncate(4);
    let mut total = 0.0;
    for j in &order {
        total += dense[*j];
    }
    let mut out = [(0u8, 0.0); 4];
    for (slot, j) in out.iter_mut().zip(&order) {
        *slot = (*j as u8, dense[*j] / total);
    }
    out
}

/// Cotangent weights of the surface, per point: (neighbour, weight), sorted.
fn laplacian(mid: &Mid) -> Vec<Vec<(u32, f64)>> {
    let mut rows: Vec<Vec<(u32, f64)>> = mid.ring.iter().map(|r| r.iter().map(|o| (*o, 0.0)).collect()).collect();
    for t in &mid.tris {
        for k in 0..3 {
            let (at, a, b) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            let (u, v) = (sub(mid.pos[a as usize], mid.pos[at as usize]), sub(mid.pos[b as usize], mid.pos[at as usize]));
            let cot = 0.5 * dot(u, v) / len(cross(u, v));
            for (i, j) in [(a, b), (b, a)] {
                let row = &mut rows[i as usize];
                let slot = row.binary_search_by_key(&j, |e| e.0).expect("a triangle's corners are neighbours");
                row[slot].1 += cot;
            }
        }
    }
    // Obtuse triangles must not make the system indefinite.
    for row in &mut rows {
        for e in row {
            e.1 = e.1.max(1.0e-4);
        }
    }
    rows
}

/// Rig weights of every point: copied from the coat where the match is
/// sure, harmonic in between.
fn transfer(mid: &Mid, body: &Body, coat: &Collider) -> Vec<Vec<f64>> {
    let n = mid.pos.len();
    let from_coat = |i: usize| {
        let hit = coat.closest(mid.pos[i]);
        let mut dense = vec![0.0; BONES.len()];
        for (corner, w) in coat.tris[hit.tri as usize].iter().zip(hit.w) {
            for k in 0..4 {
                dense[usize::from(body.joints[*corner as usize][k])] += w * body.weights[*corner as usize][k];
            }
        }
        (hit.dist <= SURE_DIST && dot(hit.normal, mid.normal[i]) >= SURE_COS, dense)
    };
    let ids: Vec<usize> = (0..n).collect();
    let matched = par::map(&ids, |i| from_coat(*i));
    let any_sure = matched.iter().any(|m| m.0);
    let sure: Vec<bool> = matched.iter().map(|m| m.0 || !any_sure).collect();
    let mut dense: Vec<Vec<f64>> = matched.into_iter().map(|m| m.1).collect();
    if sure.iter().all(|s| *s) {
        return dense;
    }
    let rows = laplacian(mid);
    let diag: Vec<f64> = rows
        .iter()
        .map(|r| {
            let mut d = 0.0;
            for e in r {
                d += e.1;
            }
            d
        })
        .collect();
    let apply = |x: &[f64], out: &mut [f64]| {
        for i in 0..n {
            if sure[i] {
                out[i] = 0.0;
                continue;
            }
            let mut acc = diag[i] * x[i];
            for (j, w) in &rows[i] {
                if !sure[*j as usize] {
                    acc -= w * x[*j as usize];
                }
            }
            out[i] = acc;
        }
    };
    // Sums run in index order: no parallel reduction (OUTFITS §2.3 rule 3).
    let inner = |a: &[f64], b: &[f64]| {
        let mut s = 0.0;
        for i in 0..n {
            s += a[i] * b[i];
        }
        s
    };
    let bones: Vec<usize> = (0..BONES.len()).collect();
    let solved = par::map(&bones, |bone| {
        let mut r = vec![0.0; n];
        let mut any = false;
        for i in 0..n {
            if sure[i] {
                continue;
            }
            for (j, w) in &rows[i] {
                if sure[*j as usize] {
                    r[i] += w * dense[*j as usize][*bone];
                }
            }
            any |= r[i] != 0.0;
        }
        let mut x = vec![0.0; n];
        if !any {
            return x;
        }
        let mut p = r.clone();
        let mut ap = vec![0.0; n];
        let mut rr = inner(&r, &r);
        for _ in 0..CG_ITERATIONS {
            apply(&p, &mut ap);
            let pap = inner(&p, &ap);
            if rr == 0.0 || pap == 0.0 {
                break;
            }
            let alpha = rr / pap;
            for i in 0..n {
                x[i] += alpha * p[i];
                r[i] -= alpha * ap[i];
            }
            let next = inner(&r, &r);
            let beta = next / rr;
            rr = next;
            for i in 0..n {
                p[i] = r[i] + beta * p[i];
            }
        }
        x
    });
    for (bone, column) in solved.iter().enumerate() {
        for i in 0..n {
            if !sure[i] {
                dense[i][bone] = column[i].max(0.0);
            }
        }
    }
    dense
}

/// Stages 8 and 9.
pub fn skin(mid: &Mid, body: &Body, coat: &Collider, fabric_at: &dyn Fn(u32) -> Fabric) -> Skin {
    let n = mid.pos.len();
    let rig = transfer(mid, body, coat);
    let ids: Vec<usize> = (0..n).collect();
    let off: Vec<f64> = par::map(&ids, |i| coat.closest(mid.pos[*i]).dist);
    let hangs: Vec<bool> = off.iter().map(|d| *d > HANG).collect();
    let held: Vec<u32> = (0..n as u32).filter(|i| !hangs[*i as usize]).collect();
    let (depth, back) = distances(&mid.pos, &mid.ring, &held);

    // Chain tips: hanging points on a free edge, the furthest off the coat
    // first, then each as far as possible from the ones chosen.
    let mut tips: Vec<u32> = Vec::new();
    if !held.is_empty() {
        let edge: Vec<u32> = (0..n as u32).filter(|i| hangs[*i as usize] && mid.free_dist[*i as usize] == 0.0 && depth[*i as usize].is_finite()).collect();
        while tips.len() < CHAINS {
            let mut best = None::<(f64, u32)>;
            for v in &edge {
                let score = match tips.is_empty() {
                    true => off[*v as usize],
                    false => tips.iter().fold(f64::INFINITY, |a, t| a.min(dist(mid.pos[*v as usize], mid.pos[*t as usize]))),
                };
                if best.is_none_or(|b| score > b.0) {
                    best = Some((score, *v));
                }
            }
            match best {
                Some((score, v)) if tips.is_empty() || score >= CHAIN_APART => tips.push(v),
                _ => break,
            }
        }
    }
    let mut chains = Vec::new();
    // Per chain: its path as (point, arc from the root).
    let mut paths: Vec<Vec<(V3, f64)>> = Vec::new();
    for tip in &tips {
        let mut walk = vec![*tip];
        while back[*walk.last().expect("a path has its tip") as usize] != u32::MAX {
            walk.push(back[*walk.last().expect("a path has its tip") as usize]);
        }
        walk.reverse();
        let mut path = vec![(mid.pos[walk[0] as usize], 0.0)];
        for w in walk.windows(2) {
            let at = path[path.len() - 1].1 + dist(mid.pos[w[0] as usize], mid.pos[w[1] as usize]);
            path.push((mid.pos[w[1] as usize], at));
        }
        let total = path[path.len() - 1].1;
        let joints = ((total / JOINT_EVERY).round() as usize).clamp(1, JOINTS);
        let mut points = Vec::with_capacity(joints + 1);
        let mut seg = 0;
        for j in 0..=joints {
            let target = total * j as f64 / joints as f64;
            while seg + 2 < path.len() && path[seg + 1].1 < target {
                seg += 1;
            }
            let (a, b) = (path[seg], path[seg + 1]);
            points.push(madd(a.0, sub(b.0, a.0), ((target - a.1) / (b.1 - a.1)).clamp(0.0, 1.0)));
        }
        let fabric = fabric_at(mid.first[*tip as usize]);
        let root = &rig[walk[0] as usize];
        let mut parent = 0;
        for b in 1..BONES.len() {
            if root[b] > root[parent] {
                parent = b;
            }
        }
        chains.push(Chain {
            parent: parent as u8,
            points,
            stiffness: ((fabric.bend - 1.0e-6) / 1.0e-4).clamp(0.05, 1.0),
            drag: 0.2 + 0.5 * (fabric.density / 0.6).min(1.0),
            radius: 0.01,
        });
        paths.push(path);
    }

    let skin = Skin { weights: Vec::new(), chains };
    let base = skin.chain_base();
    let weights = (0..n)
        .map(|i| {
            let mut dense = rig[i].clone();
            dense.resize(BONES.len() + CHAINS * JOINTS, 0.0);
            if hangs[i] && !paths.is_empty() && depth[i].is_finite() {
                let alpha = (depth[i] / SPRING_BLEND).min(1.0);
                // The chain whose path passes closest, and how far along it.
                let mut best = (f64::INFINITY, 0usize, 0.0);
                for (c, path) in paths.iter().enumerate() {
                    for (p, arc) in path {
                        let d = dist(mid.pos[i], *p);
                        if d < best.0 {
                            best = (d, c, *arc);
                        }
                    }
                }
                let (_, c, arc) = best;
                let joints = skin.chains[c].points.len() - 1;
                let s = arc / paths[c][paths[c].len() - 1].1 * joints as f64;
                let j = (s as usize).min(joints - 1);
                let f = if j + 1 < joints { s - j as f64 } else { 0.0 };
                for w in &mut dense[..BONES.len()] {
                    *w *= 1.0 - alpha;
                }
                let total: f64 = {
                    let mut t = 0.0;
                    for w in &rig[i] {
                        t += w;
                    }
                    t
                };
                dense[base[c] + j] += alpha * total * (1.0 - f);
                if f > 0.0 {
                    dense[base[c] + j + 1] += alpha * total * f;
                }
            }
            top4(&dense)
        })
        .collect();
    Skin { weights, ..skin }
}

/// The first pose that fails, and how deep every point went.
pub struct PoseReport {
    /// Per point: the deepest it entered the coat in any pose, m.
    pub depth: Vec<f64>,
    /// (clip, sample, what): the first failure in clip order.
    pub first: Option<(usize, usize, &'static str)>,
}

impl PoseReport {
    pub fn failing(&self) -> Vec<u32> {
        (0..self.depth.len() as u32).filter(|i| self.depth[*i as usize] > POSE_DEPTH).collect()
    }
}

/// The garment skinned and chained in the dress pose, carried back to the
/// rest pose the rig is bound in: each point by the inverse of the blend that
/// skins it from rest to the dress pose, each chain by its parent bone's (a
/// spring joint follows that bone rigidly in a pose it has not swung in).
/// The coat is never unposed: linear blend skinning does not compose.
pub fn unpose(mid: &Mid, skin: &Skin, body: &Body) -> (Mid, Skin) {
    let to_dress = body.from_rest(body.dress_pose());
    let mut joint = to_dress.clone();
    for chain in &skin.chains {
        joint.extend(std::iter::repeat_n(to_dress[usize::from(chain.parent)], chain.points.len() - 1));
    }
    let ids: Vec<usize> = (0..mid.pos.len()).collect();
    let pos = par::map(&ids, |i| {
        let mut m = [[0.0; 4]; 3];
        for (j, w) in skin.weights[*i] {
            for (row, from) in m.iter_mut().zip(joint[usize::from(j)].0) {
                for (x, y) in row.iter_mut().zip(from) {
                    *x += w * y;
                }
            }
        }
        M34(m).inverse().point(mid.pos[*i])
    });
    let chains = skin
        .chains
        .iter()
        .map(|c| {
            let back = to_dress[usize::from(c.parent)].inverse();
            Chain { points: c.points.iter().map(|p| back.point(*p)).collect(), ..c.clone() }
        })
        .collect();
    let normal = area_normals(&pos, &mid.tris);
    (Mid { pos, normal, ..mid.clone() }, Skin { weights: skin.weights.clone(), chains })
}

/// Stage 10: the garment's inner face skinned through every sampled pose,
/// spring chains simulated at 60 Hz, against the skinned coat. `mid` and
/// `skin` are in the rest pose ([`unpose`]).
pub fn pose_check(mid: &Mid, skin: &Skin, body: &Body) -> PoseReport {
    let n = mid.pos.len();
    let inner: Vec<V3> = (0..n).map(|i| madd(mid.pos[i], mid.normal[i], -0.5 * mid.thickness[i])).collect();
    let base = skin.chain_base();
    let per_clip = par::map(&body.clips, |clip| {
        let mut depth = vec![0.0f64; n];
        let mut first = None::<(usize, &'static str)>;
        let pose = |s: usize| -> Vec<M34> { body.from_rest(&clip.samples[s]) };
        // Chain points in the world: now and one step ago.
        let start = pose(0);
        let mut now: Vec<Vec<V3>> = skin.chains.iter().map(|c| c.points.iter().map(|p| start[usize::from(c.parent)].point(*p)).collect()).collect();
        let mut before = now.clone();
        for s in 0..clip.samples.len() {
            let to = pose(s);
            let from = pose(s.saturating_sub(1));
            let steps = if s == 0 { 1 } else { usize::from(clip.substeps) };
            for step in 1..=steps {
                let t = step as f64 / steps as f64;
                for (c, chain) in skin.chains.iter().enumerate() {
                    let parent = M34::blend(&from[usize::from(chain.parent)], &to[usize::from(chain.parent)], t);
                    now[c][0] = parent.point(chain.points[0]);
                    for k in 1..chain.points.len() {
                        let cur = now[c][k];
                        let rest = parent.point(chain.points[k]);
                        let mut next = madd(cur, sub(cur, before[c][k]), 1.0 - chain.drag);
                        next = madd(next, sub(rest, cur), chain.stiffness * 0.5);
                        next[1] -= 9.8 / 3600.0 * (1.0 - chain.stiffness);
                        let bone = dist(chain.points[k], chain.points[k - 1]);
                        let dir = unit(sub(next, now[c][k - 1]));
                        before[c][k] = cur;
                        now[c][k] = madd(now[c][k - 1], dir, bone);
                    }
                }
            }
            // Joint matrices of this sample: the rig's, then each spring joint.
            let mut joints = to.clone();
            for (c, chain) in skin.chains.iter().enumerate() {
                let parent = &to[usize::from(chain.parent)];
                for k in 0..chain.points.len() - 1 {
                    let rest_dir = unit(parent.vector(sub(chain.points[k + 1], chain.points[k])));
                    let r = rotation_between(rest_dir, unit(sub(now[c][k + 1], now[c][k])));
                    let turn = M34([[r[0][0], r[0][1], r[0][2], 0.0], [r[1][0], r[1][1], r[1][2], 0.0], [r[2][0], r[2][1], r[2][2], 0.0]]);
                    let spin = M34([
                        [parent.0[0][0], parent.0[0][1], parent.0[0][2], 0.0],
                        [parent.0[1][0], parent.0[1][1], parent.0[1][2], 0.0],
                        [parent.0[2][0], parent.0[2][1], parent.0[2][2], 0.0],
                    ]);
                    debug_assert_eq!(joints.len(), base[c] + k);
                    joints.push(M34::translation(now[c][k]).mul(&turn).mul(&spin).mul(&M34::translation(scale(chain.points[k], -1.0))));
                }
            }
            let coat = Surface::new(body.coat_in(&to), body.tris.clone());
            let keepouts: Vec<(V3, f64, bool)> =
                body.keepouts.iter().map(|k| (clip.samples[s][usize::from(k.bone)].point(k.centre), k.radius, k.eye)).collect();
            for i in 0..n {
                let mut p = ZERO;
                for (j, w) in skin.weights[i] {
                    p = madd(p, joints[usize::from(j)].point(inner[i]), w);
                }
                let (d, _) = coat.signed(p);
                depth[i] = depth[i].max(-d);
                let covered = keepouts.iter().find(|k| dist(p, k.0) < k.1);
                if first.is_none() {
                    if let Some(k) = covered {
                        first = Some((s, if k.2 { "covers an eye" } else { "covers an ear" }));
                    } else if -d > POSE_DEPTH {
                        first = Some((s, "enters the coat"));
                    }
                }
            }
        }
        (depth, first)
    });
    let mut report = PoseReport { depth: vec![0.0; n], first: None };
    for (c, (depth, first)) in per_clip.into_iter().enumerate() {
        for i in 0..n {
            report.depth[i] = report.depth[i].max(depth[i]);
        }
        if report.first.is_none() {
            report.first = first.map(|(s, what)| (c, s, what));
        }
    }
    report
}

/// The one automatic fix of stage 10: the failing points and their
/// neighbours move out along the coat's normal.
pub fn inflate(mid: &mut Mid, coat: &Collider, failing: &[u32]) {
    let mut region: Vec<u32> = failing.to_vec();
    for v in failing {
        region.extend(&mid.ring[*v as usize]);
    }
    region.sort_unstable();
    region.dedup();
    for v in region {
        let hit = coat.closest(mid.pos[v as usize]);
        mid.pos[v as usize] = madd(mid.pos[v as usize], hit.normal, INFLATE);
    }
    mid.normal = crate::finish::area_normals(&mid.pos, &mid.tris);
}
