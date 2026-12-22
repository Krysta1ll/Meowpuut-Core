//! The cat a garment is baked on: `MGB1` (docs/MGB1.md), checked once here.

use meowpuut_script::outfit::pattern::MOUNTS;
use meowpuut_script::outfit::tables::{Cat, Measures};

use crate::math::{madd, M34, V3, ZERO};

/// `rig24.py BONES`.
pub const BONES: [&str; 24] = [
    "Root", "Pelvis", "Spine", "Chest", "Neck", "Head", "Ear_L", "Eye_L", "Ear_R", "Eye_R", "Arm_L", "Paw_L", "Arm_R",
    "Paw_R", "Hip_L", "HindPaw_L", "Hip_R", "HindPaw_R", "Tail_1", "Tail_2", "Tail_3", "Tail_4", "Tail_5", "Tail_6",
];

const MAGIC: &[u8; 4] = b"MGB1";
/// The `MGB1` version this baker reads and writes (docs/MGB1.md). Version 1
/// had no dress pose: garments were cut on the sitting rest pose.
pub const VERSION: u16 = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub parent: Option<u8>,
    /// Rest pose, world.
    pub rest: M34,
}

/// A placement cylinder (PET_OUTFIT §3.5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mount {
    pub origin: V3,
    pub axis: V3,
    pub reference: V3,
    pub radius: f64,
    pub turns: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keepout {
    pub eye: bool,
    pub bone: u8,
    /// In the bone's rest frame.
    pub centre: V3,
    pub radius: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub name: String,
    /// 60 Hz steps between two samples.
    pub substeps: u16,
    /// Per sample, the 24 bone world matrices.
    pub samples: Vec<Vec<M34>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    pub cat: Cat,
    /// The dress pose: a sample of one of [`Body::clips`], as (clip, sample).
    pub dress: (usize, usize),
    /// `body.*` in cm, in `tables::BODY_NAMES` order, measured in the dress pose.
    pub cm: [f64; 12],
    pub bones: Vec<Bone>,
    /// Rest pose (the bind pose skinning uses), world.
    pub verts: Vec<V3>,
    pub joints: Vec<[u8; 4]>,
    /// Sum 1 per vertex.
    pub weights: Vec<[f64; 4]>,
    pub tris: Vec<[u32; 3]>,
    /// In [`MOUNTS`] order.
    pub mounts: Vec<Mount>,
    pub keepouts: Vec<Keepout>,
    pub clips: Vec<Clip>,
}

impl Body {
    /// The bone with the most weight on coat vertex `i`, the first on a tie.
    pub fn dominant(&self, i: usize) -> u8 {
        let w = &self.weights[i];
        let mut best = 0;
        for k in 1..4 {
            if w[k] > w[best] {
                best = k;
            }
        }
        self.joints[i][best]
    }

    /// What a pattern is cut to.
    pub fn measures(&self) -> Measures {
        Measures { cat: self.cat, cm: self.cm }
    }

    /// The 24 bone world matrices garments are cut and draped on.
    pub fn dress_pose(&self) -> &[M34] {
        &self.clips[self.dress.0].samples[self.dress.1]
    }

    /// Per bone, the map from the rest pose to `pose` (bone world matrices).
    pub fn from_rest(&self, pose: &[M34]) -> Vec<M34> {
        pose.iter().zip(&self.bones).map(|(m, b)| m.mul(&b.rest.inverse())).collect()
    }

    /// The coat skinned by `to` (per bone, from the rest pose).
    pub fn coat_in(&self, to: &[M34]) -> Vec<V3> {
        (0..self.verts.len())
            .map(|i| {
                let mut p = ZERO;
                for k in 0..4 {
                    p = madd(p, to[usize::from(self.joints[i][k])].point(self.verts[i]), self.weights[i][k]);
                }
                p
            })
            .collect()
    }
}

struct Reader<'b>(&'b [u8]);

impl<'b> Reader<'b> {
    fn take(&mut self, n: usize) -> Result<&'b [u8], &'static str> {
        if self.0.len() < n {
            return Err("an MGB1 body is cut short");
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }

    fn u8(&mut self) -> Result<u8, &'static str> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, &'static str> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Result<u32, &'static str> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn f(&mut self) -> Result<f64, &'static str> {
        let v = f32::from_bits(self.u32()?);
        if !v.is_finite() {
            return Err("an MGB1 body holds a number that is not finite");
        }
        Ok(f64::from(v))
    }

    fn v3(&mut self) -> Result<V3, &'static str> {
        Ok([self.f()?, self.f()?, self.f()?])
    }

    fn m34(&mut self) -> Result<M34, &'static str> {
        let mut m = [[0.0; 4]; 3];
        for row in &mut m {
            for x in row {
                *x = self.f()?;
            }
        }
        Ok(M34(m))
    }

    fn name(&mut self, n: usize) -> Result<&'b str, &'static str> {
        let raw = self.take(n)?;
        let end = raw.iter().position(|b| *b == 0).unwrap_or(n);
        std::str::from_utf8(&raw[..end]).map_err(|_| "an MGB1 name is not UTF-8")
    }
}

/// Reads one `MGB1` body: the app's input, checked once here.
pub fn parse(bytes: &[u8]) -> Result<Body, &'static str> {
    let mut r = Reader(bytes);
    if r.take(4)? != MAGIC {
        return Err("a body pack does not start with \"MGB1\"");
    }
    match r.u16()? {
        VERSION => {}
        1 => {
            return Err("the body pack is MGB1 version 1 (garments cut on the sitting rest pose, no measurements); \
                        this baker reads version 2: re-export it with Meowpuut-Pets tools/outfits/export_clip_samples.py")
        }
        _ => return Err("the body pack is of an MGB1 version this baker does not read (it reads version 2)"),
    }
    let cat = Cat::ALL.get(usize::from(r.u8()?)).copied().ok_or("unknown cat in MGB1")?;
    r.u8()?;
    let (n_verts, n_tris) = (r.u32()? as usize, r.u32()? as usize);
    let (n_keepouts, n_clips) = (r.u16()?, r.u16()?);
    let dress = (usize::from(r.u16()?), usize::from(r.u16()?));
    let mut cm = [0.0; 12];
    for x in &mut cm {
        *x = r.f()?;
        if *x <= 0.0 {
            return Err("an MGB1 body measurement is not positive");
        }
    }
    let mut bones = Vec::with_capacity(24);
    for (i, expected) in BONES.iter().enumerate() {
        if r.name(16)? != *expected {
            return Err("the MGB1 bones are not rig24's, in order");
        }
        let parent = r.u8()? as i8;
        r.take(3)?;
        let parent = match parent {
            -1 => None,
            p if p >= 0 && (p as usize) < i => Some(p as u8),
            _ => return Err("an MGB1 bone's parent does not come before it"),
        };
        bones.push(Bone { parent, rest: r.m34()? });
    }
    if n_verts == 0 || n_tris == 0 || n_verts.saturating_mul(24) > bytes.len() || n_tris.saturating_mul(12) > bytes.len() {
        return Err("the MGB1 coat counts do not fit the file");
    }
    let verts = (0..n_verts).map(|_| r.v3()).collect::<Result<Vec<_>, _>>()?;
    let mut joints = Vec::with_capacity(n_verts);
    let mut weights = Vec::with_capacity(n_verts);
    for _ in 0..n_verts {
        let j = r.take(4)?;
        if j.iter().any(|b| usize::from(*b) >= BONES.len()) {
            return Err("an MGB1 coat vertex names a bone past the rig");
        }
        let w = [r.u16()?, r.u16()?, r.u16()?, r.u16()?];
        if w.iter().map(|x| u32::from(*x)).sum::<u32>() != 65535 {
            return Err("an MGB1 coat vertex's weights do not sum to 65535");
        }
        joints.push([j[0], j[1], j[2], j[3]]);
        weights.push(w.map(|x| f64::from(x) / 65535.0));
    }
    let mut tris = Vec::with_capacity(n_tris);
    for _ in 0..n_tris {
        let t = [r.u32()?, r.u32()?, r.u32()?];
        if t.iter().any(|i| *i as usize >= n_verts) {
            return Err("an MGB1 coat triangle names a vertex past the coat");
        }
        tris.push(t);
    }
    let mut mounts = Vec::with_capacity(MOUNTS.len());
    for _ in 0..MOUNTS.len() {
        let m = Mount { origin: r.v3()?, axis: r.v3()?, reference: r.v3()?, radius: r.f()?, turns: r.f()? };
        if m.radius <= 0.0 || m.turns == 0.0 || m.axis == [0.0; 3] || m.reference == [0.0; 3] {
            return Err("an MGB1 placement cylinder has no size");
        }
        mounts.push(m);
    }
    let mut keepouts = Vec::with_capacity(usize::from(n_keepouts));
    for _ in 0..n_keepouts {
        let (kind, bone) = (r.u8()?, r.u8()?);
        r.u16()?;
        if kind > 1 || usize::from(bone) >= BONES.len() {
            return Err("an MGB1 keep-out names an unknown kind or bone");
        }
        keepouts.push(Keepout { eye: kind == 1, bone, centre: r.v3()?, radius: r.f()? });
    }
    let mut clips = Vec::with_capacity(usize::from(n_clips));
    for _ in 0..n_clips {
        let name = r.name(32)?.to_string();
        let (n, substeps) = (r.u16()?, r.u16()?);
        if n == 0 || substeps == 0 {
            return Err("an MGB1 clip has no samples or no steps");
        }
        let mut samples = Vec::with_capacity(usize::from(n));
        for _ in 0..n {
            samples.push((0..BONES.len()).map(|_| r.m34()).collect::<Result<Vec<_>, _>>()?);
        }
        clips.push(Clip { name, substeps, samples });
    }
    if !r.0.is_empty() {
        return Err("an MGB1 body has bytes after its clips");
    }
    if clips.get(dress.0).is_none_or(|c| dress.1 >= c.samples.len()) {
        return Err("the MGB1 dress pose names a clip sample the body does not have");
    }
    Ok(Body { cat, dress, cm, bones, verts, joints, weights, tris, mounts, keepouts, clips })
}

fn put_f(out: &mut Vec<u8>, x: f64) {
    out.extend_from_slice(&(x as f32).to_le_bytes());
}

fn put_v3(out: &mut Vec<u8>, v: V3) {
    for x in v {
        put_f(out, x);
    }
}

fn put_m34(out: &mut Vec<u8>, m: &M34) {
    for row in m.0 {
        for x in row {
            put_f(out, x);
        }
    }
}

fn put_name(out: &mut Vec<u8>, name: &str, n: usize) {
    let mut raw = vec![0u8; n];
    raw[..name.len()].copy_from_slice(name.as_bytes());
    out.extend_from_slice(&raw);
}

/// The weights of one vertex as u16 summing to 65535: rounded down, the
/// remainder to the first (largest) slot.
fn quantize_weights(w: [f64; 4]) -> [u16; 4] {
    let mut q = w.map(|x| (x * 65535.0) as u16);
    let total: u32 = q.iter().map(|x| u32::from(*x)).sum();
    q[0] += (65535 - total) as u16;
    q
}

/// The bytes [`parse`] reads back.
pub fn encode(b: &Body) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&[b.cat as u8, 0]);
    out.extend_from_slice(&(b.verts.len() as u32).to_le_bytes());
    out.extend_from_slice(&(b.tris.len() as u32).to_le_bytes());
    out.extend_from_slice(&(b.keepouts.len() as u16).to_le_bytes());
    out.extend_from_slice(&(b.clips.len() as u16).to_le_bytes());
    out.extend_from_slice(&(b.dress.0 as u16).to_le_bytes());
    out.extend_from_slice(&(b.dress.1 as u16).to_le_bytes());
    for x in b.cm {
        put_f(&mut out, x);
    }
    for (bone, name) in b.bones.iter().zip(BONES) {
        put_name(&mut out, name, 16);
        out.extend_from_slice(&[bone.parent.map_or(-1i8, |p| p as i8) as u8, 0, 0, 0]);
        put_m34(&mut out, &bone.rest);
    }
    for v in &b.verts {
        put_v3(&mut out, *v);
    }
    for (j, w) in b.joints.iter().zip(&b.weights) {
        out.extend_from_slice(j);
        for x in quantize_weights(*w) {
            out.extend_from_slice(&x.to_le_bytes());
        }
    }
    for t in &b.tris {
        for i in t {
            out.extend_from_slice(&i.to_le_bytes());
        }
    }
    for m in &b.mounts {
        put_v3(&mut out, m.origin);
        put_v3(&mut out, m.axis);
        put_v3(&mut out, m.reference);
        put_f(&mut out, m.radius);
        put_f(&mut out, m.turns);
    }
    for k in &b.keepouts {
        out.extend_from_slice(&[u8::from(k.eye), k.bone, 0, 0]);
        put_v3(&mut out, k.centre);
        put_f(&mut out, k.radius);
    }
    for c in &b.clips {
        put_name(&mut out, &c.name, 32);
        out.extend_from_slice(&(c.samples.len() as u16).to_le_bytes());
        out.extend_from_slice(&c.substeps.to_le_bytes());
        for s in &c.samples {
            for m in s {
                put_m34(&mut out, m);
            }
        }
    }
    out
}
