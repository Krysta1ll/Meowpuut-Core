//! A hand-made cat of capsules, standing in its rest pose (which is its dress
//! pose), sized from its own made-up measurements: what the baker's tests and
//! the CI determinism job bake on, small and independent of the real cats'
//! `MGB1` packs in Meowpuut-Pets. Not a shipped asset.

use meowpuut_script::outfit::tables::{Cat, BODY_NAMES};

use crate::body::{self, Body, Bone, Clip, Keepout, Mount, BONES};
use crate::math::{add, cross, dot, madd, scale, sin_cos, sub, unit, M34, V3};

const TAU: f64 = std::f64::consts::TAU;

struct Part {
    a: V3,
    b: V3,
    r: f64,
    /// Bones along `a → b`, blended linearly.
    bones: &'static [&'static str],
}

fn bone(name: &str) -> u8 {
    BONES.iter().position(|b| *b == name).expect("a rig24 bone name") as u8
}

/// A capsule from `a` to `b` as rings of `SEGS` vertices: its triangles face
/// outward, its vertices carry `t` = 0 at `a` .. 1 at `b` along the axis.
fn capsule(part: &Part, verts: &mut Vec<V3>, along: &mut Vec<f64>, tris: &mut Vec<[u32; 3]>) {
    const SEGS: u32 = 20;
    const CAP: u32 = 5;
    const MID: u32 = 8;
    let d = unit(sub(part.b, part.a));
    let side = if d[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let u = unit(cross(d, side));
    let w = cross(d, u);
    // (centre, radius, t) of every ring from the pole at `a` to the pole at `b`.
    let mut rings = Vec::new();
    for i in 1..=CAP {
        let (s, c) = sin_cos(TAU / 4.0 * f64::from(i) / f64::from(CAP));
        rings.push((madd(part.a, d, -part.r * c), part.r * s, 0.0));
    }
    for i in 1..MID {
        let t = f64::from(i) / f64::from(MID);
        rings.push((madd(part.a, sub(part.b, part.a), t), part.r, t));
    }
    for i in (1..=CAP).rev() {
        let (s, c) = sin_cos(TAU / 4.0 * f64::from(i) / f64::from(CAP));
        rings.push((madd(part.b, d, part.r * c), part.r * s, 1.0));
    }
    let base = verts.len() as u32;
    verts.push(madd(part.a, d, -part.r));
    along.push(0.0);
    for (centre, radius, t) in &rings {
        for k in 0..SEGS {
            let (s, c) = sin_cos(TAU * f64::from(k) / f64::from(SEGS));
            verts.push(add(*centre, add(scale(u, radius * c), scale(w, radius * s))));
            along.push(*t);
        }
    }
    let last = verts.len() as u32;
    verts.push(madd(part.b, d, part.r));
    along.push(1.0);
    let ring = |i: u32, k: u32| base + 1 + i * SEGS + k % SEGS;
    let n = rings.len() as u32;
    for k in 0..SEGS {
        tris.push([base, ring(0, k + 1), ring(0, k)]);
        for i in 0..n - 1 {
            tris.push([ring(i, k), ring(i, k + 1), ring(i + 1, k)]);
            tris.push([ring(i, k + 1), ring(i + 1, k + 1), ring(i + 1, k)]);
        }
        tris.push([last, ring(n - 1, k), ring(n - 1, k + 1)]);
    }
}

/// Turns every triangle of a capsule to face away from its axis `a b`.
fn face_outward(part: &Part, verts: &[V3], tris: &mut [[u32; 3]]) {
    let axis = sub(part.b, part.a);
    for t in tris {
        let [a, b, c] = t.map(|i| verts[i as usize]);
        let centre = scale(add(add(a, b), c), 1.0 / 3.0);
        let s = (dot(sub(centre, part.a), axis) / dot(axis, axis)).clamp(0.0, 1.0);
        if dot(cross(sub(b, a), sub(c, a)), sub(centre, madd(part.a, axis, s))) < 0.0 {
            t.swap(1, 2);
        }
    }
}

/// `world` with `root` and everything under it turned by `angle` about the
/// world axis `axis` through `root`'s origin.
fn turn(bones: &[Bone], world: &mut [M34], root: usize, axis: usize, angle: f64) {
    let (s, c) = sin_cos(angle);
    let (i, j) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut rot = M34::IDENTITY;
    rot.0[i][i] = c;
    rot.0[i][j] = -s;
    rot.0[j][i] = s;
    rot.0[j][j] = c;
    let p = world[root].origin();
    let about = M34::translation(p).mul(&rot).mul(&M34::translation(scale(p, -1.0)));
    for b in 0..bones.len() {
        let mut at = Some(b as u8);
        while let Some(x) = at {
            if usize::from(x) == root {
                world[b] = about.mul(&world[b]);
                break;
            }
            at = bones[usize::from(x)].parent;
        }
    }
}

/// The fixture's `body.*`, cm, in `BODY_NAMES` order, by cat (米米莫, 莫莫).
const CM: [[f64; 12]; 2] = [
    [22.0, 36.0, 32.0, 42.0, 11.0, 13.0, 18.0, 22.0, 9.0, 8.0, 27.0, 4.5],
    [18.37, 30.06, 26.72, 35.07, 9.185, 10.855, 15.03, 18.37, 7.515, 6.68, 22.545, 3.7575],
];

fn raw(cat: Cat) -> Body {
    let cm = CM[cat as usize];
    let m = |name: &str| cm[BODY_NAMES.iter().position(|n| *n == name).expect("a body.* name")] * 0.01;
    let (rt, rn, rh) = (m("chest") / TAU, m("neck") / TAU, m("head") / TAU);
    let (rl, rtail) = (m("armhole") / TAU * 0.8, m("tail") / TAU);
    let back = m("back");
    let yc = m("hindleg") * 0.6 + rt;
    let (zn, zt) = (back / 2.0, -back / 2.0);
    let neck_a = [0.0, yc + rt * 0.35, zn - rn * 0.2];
    let head_c = [0.0, yc + rt * 0.9 + rh * 0.3, zn + rh * 0.9];
    let leg = |x: f64, z: f64| ([x * rt * 0.55, yc - rt * 0.5, z], [x * rt * 0.55, rl, z]);
    let (fl, fr) = (leg(1.0, zn - rl), leg(-1.0, zn - rl));
    let (hl, hr) = (leg(1.0, zt + rl), leg(-1.0, zt + rl));
    let tail_a = [0.0, yc + rt * 0.3, zt];
    let tail_b = [0.0, yc + rt * 0.8, zt - m("hindleg") * 0.8];
    let parts = [
        Part { a: [0.0, yc, zt], b: [0.0, yc, zn], r: rt, bones: &["Pelvis", "Spine", "Chest"] },
        Part { a: neck_a, b: head_c, r: rn, bones: &["Neck"] },
        Part { a: head_c, b: madd(head_c, [0.0, 0.0, 1.0], rh * 0.2), r: rh, bones: &["Head"] },
        Part { a: fl.0, b: fl.1, r: rl, bones: &["Arm_L", "Paw_L"] },
        Part { a: fr.0, b: fr.1, r: rl, bones: &["Arm_R", "Paw_R"] },
        Part { a: hl.0, b: hl.1, r: rl, bones: &["Hip_L", "HindPaw_L"] },
        Part { a: hr.0, b: hr.1, r: rl, bones: &["Hip_R", "HindPaw_R"] },
        Part { a: tail_a, b: tail_b, r: rtail, bones: &["Tail_1", "Tail_2", "Tail_3", "Tail_4", "Tail_5", "Tail_6"] },
    ];
    let (mut verts, mut tris, mut joints, mut weights) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for part in &parts {
        let mut along = Vec::new();
        let first = tris.len();
        capsule(part, &mut verts, &mut along, &mut tris);
        face_outward(part, &verts, &mut tris[first..]);
        for t in along {
            let x = t * (part.bones.len() - 1) as f64;
            let i = (x as usize).min(part.bones.len().saturating_sub(2));
            let f = x - i as f64;
            if part.bones.len() == 1 {
                joints.push([bone(part.bones[0]), 0, 0, 0]);
                weights.push([1.0, 0.0, 0.0, 0.0]);
            } else {
                joints.push([bone(part.bones[i]), bone(part.bones[i + 1]), 0, 0]);
                weights.push([1.0 - f, f, 0.0, 0.0]);
            }
        }
    }

    let ear = |x: f64| add(head_c, [x * rh * 0.5, rh * 0.75, rh * 0.7]);
    let eye = |x: f64| add(head_c, [x * rh * 0.4, rh * 0.1, rh * 1.1]);
    let tail = |k: f64| madd(tail_a, sub(tail_b, tail_a), k / 6.0);
    let at: [(V3, Option<&str>); 24] = [
        ([0.0; 3], None),
        ([0.0, yc, zt * 0.7], Some("Root")),
        ([0.0, yc, 0.0], Some("Pelvis")),
        ([0.0, yc, zn * 0.7], Some("Spine")),
        (neck_a, Some("Chest")),
        (head_c, Some("Neck")),
        (ear(1.0), Some("Head")),
        (eye(1.0), Some("Head")),
        (ear(-1.0), Some("Head")),
        (eye(-1.0), Some("Head")),
        (fl.0, Some("Chest")),
        (fl.1, Some("Arm_L")),
        (fr.0, Some("Chest")),
        (fr.1, Some("Arm_R")),
        (hl.0, Some("Pelvis")),
        (hl.1, Some("Hip_L")),
        (hr.0, Some("Pelvis")),
        (hr.1, Some("Hip_R")),
        (tail(0.0), Some("Pelvis")),
        (tail(1.0), Some("Tail_1")),
        (tail(2.0), Some("Tail_2")),
        (tail(3.0), Some("Tail_3")),
        (tail(4.0), Some("Tail_4")),
        (tail(5.0), Some("Tail_5")),
    ];
    let bones: Vec<Bone> = at.iter().map(|(p, parent)| Bone { parent: parent.map(bone), rest: M34::translation(*p) }).collect();

    let torso = |axis: V3, origin: V3, reference: V3| Mount { origin, axis, reference, radius: rt, turns: 1.0 };
    let limb = |(a, b): (V3, V3), from: f64| Mount {
        origin: madd(a, sub(b, a), from),
        axis: scale(sub(b, a), 1.0 - from),
        reference: [0.0, 0.0, 1.0],
        radius: rl,
        turns: 1.0,
    };
    let neck_axis = sub(head_c, neck_a);
    let up = [0.0, 1.0, 0.0];
    let neck_ref = unit(madd(up, neck_axis, -dot(up, neck_axis) / dot(neck_axis, neck_axis)));
    let ear_mount = |x: f64| Mount { origin: ear(x), axis: [0.0, 0.03, 0.0], reference: [0.0, 0.0, 1.0], radius: 0.008, turns: 1.0 };
    let full = [0.0, 0.0, -back];
    let neck_end = [0.0, yc, zn];
    let mounts = vec![
        torso(full, neck_end, up),
        torso(scale(full, 0.5), neck_end, [0.0, -1.0, 0.0]),
        torso(scale(full, 0.5), [0.0, yc, 0.0], [0.0, -1.0, 0.0]),
        // A mirrored pair: the same `u` is the mirrored place (u < 0.5 toward the
        // belly, where OUTFITS §2.6 puts the cape's fronts: the other way round
        // laid them over the back and the side seams had 9 cm to travel).
        Mount { turns: 0.5, ..torso(full, neck_end, [1.0, 0.0, 0.0]) },
        Mount { turns: -0.5, ..torso(full, neck_end, [-1.0, 0.0, 0.0]) },
        limb(fl, 0.0),
        limb(fr, 0.0),
        Mount { origin: neck_a, axis: neck_axis, reference: neck_ref, radius: rn, turns: 1.0 },
        Mount { origin: add(head_c, [0.0, 0.0, rh * 0.3]), axis: [0.0, 0.0, -4.0 * rh], reference: up, radius: rh, turns: 1.0 },
        ear_mount(1.0),
        ear_mount(-1.0),
        Mount { origin: tail_a, axis: sub(tail_b, tail_a), reference: unit(cross(sub(tail_b, tail_a), [1.0, 0.0, 0.0])), radius: rtail, turns: 1.0 },
        limb(fl, 0.5),
        limb(fr, 0.5),
        limb(hl, 0.5),
        limb(hr, 0.5),
    ];
    // Each reaches past the cloth's contact layer on the coat around it (the
    // ear is 8 mm thick, the eye sits 3 mm under the face): smaller, cloth
    // lying on an ear or an eye could never cover it.
    let keepouts = vec![
        Keepout { eye: false, bone: bone("Ear_L"), centre: [0.0; 3], radius: 0.012 },
        Keepout { eye: false, bone: bone("Ear_R"), centre: [0.0; 3], radius: 0.012 },
        Keepout { eye: true, bone: bone("Eye_L"), centre: [0.0; 3], radius: 0.008 },
        Keepout { eye: true, bone: bone("Eye_R"), centre: [0.0; 3], radius: 0.008 },
    ];

    let rest: Vec<M34> = bones.iter().map(|b| b.rest).collect();
    let sway = [0.0, 0.12, 0.0, -0.12, 0.0]
        .iter()
        .map(|angle| {
            let mut world = rest.clone();
            turn(&bones, &mut world, usize::from(bone("Chest")), 1, *angle);
            turn(&bones, &mut world, usize::from(bone("Head")), 0, *angle);
            world
        })
        .collect();
    let clips = vec![
        Clip { name: "rest".to_string(), substeps: 10, samples: vec![rest] },
        Clip { name: "sway".to_string(), substeps: 10, samples: sway },
    ];
    // The dress pose is clip `rest`, sample 0.
    Body { cat, dress: (0, 0), cm, bones, verts, joints, weights, tris, mounts, keepouts, clips }
}

/// The fixture as its `MGB1` bytes.
pub fn bytes(cat: Cat) -> Vec<u8> {
    body::encode(&raw(cat))
}

/// The fixture as the baker gets every body: through [`body::parse`].
pub fn body(cat: Cat) -> Body {
    body::parse(&bytes(cat)).expect("the fixture is a valid MGB1")
}
