//! Stage 12 (OUTFITS §2.1): one cat's garment as canonical glTF 2.0 binary
//! (PET_OUTFIT §3.8). Canonical: positions on the 1/65536 m grid, every
//! other number quantised before it is written, fixed buffer order, no
//! generator string or timestamp (OUTFITS §2.3 rule 6).

use std::fmt::Write;

use crate::body::{Body, BONES};
use crate::detail::{Detail, Face};
use crate::math::{add, cross, sub, unit, M34, ZERO};
use crate::skin::Skin;

const FLOAT: u32 = 5126;
const U8: u32 = 5121;
const U16: u32 = 5123;
const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;

/// What the room pays for one cat's garment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// LOD0.
    pub tris: u32,
    pub verts: u32,
    /// Vertex and index bytes of every LOD.
    pub bytes: u32,
}

/// The distinct (position, wedge, region) of `faces`, sorted: the vertices
/// a renderer needs.
fn vertices(faces: &[Face]) -> Vec<(u8, u32, u32)> {
    let mut keys: Vec<(u8, u32, u32)> = faces.iter().flat_map(|f| (0..3).map(|k| (f.region, f.p[k], f.w[k]))).collect();
    keys.sort_unstable();
    keys.dedup();
    keys
}

pub fn vertex_count(faces: &[Face]) -> usize {
    vertices(faces).len()
}

struct Writer {
    bin: Vec<u8>,
    views: Vec<String>,
    accessors: Vec<String>,
}

impl Writer {
    fn push(&mut self, bytes: &[u8], component: u32, count: usize, kind: &str, normalized: bool, target: Option<u32>, bounds: &str) -> usize {
        let offset = self.bin.len();
        self.bin.extend_from_slice(bytes);
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        let target = target.map_or(String::new(), |t| format!(",\"target\":{t}"));
        self.views.push(format!("{{\"buffer\":0,\"byteOffset\":{offset},\"byteLength\":{}{target}}}", bytes.len()));
        let normalized = if normalized { ",\"normalized\":true" } else { "" };
        self.accessors.push(format!(
            "{{\"bufferView\":{},\"componentType\":{component},\"count\":{count},\"type\":\"{kind}\"{normalized}{bounds}}}",
            self.views.len() - 1
        ));
        self.accessors.len() - 1
    }
}

fn floats(values: impl IntoIterator<Item = f32>) -> Vec<u8> {
    values.into_iter().flat_map(f32::to_le_bytes).collect()
}

fn list(values: impl IntoIterator<Item = String>) -> String {
    values.into_iter().collect::<Vec<_>>().join(",")
}

/// Column-major, as glTF writes a matrix.
fn matrix(m: &M34) -> [f32; 16] {
    let r = &m.0;
    [
        r[0][0] as f32, r[1][0] as f32, r[2][0] as f32, 0.0, r[0][1] as f32, r[1][1] as f32, r[2][1] as f32, 0.0,
        r[0][2] as f32, r[1][2] as f32, r[2][2] as f32, 0.0, r[0][3] as f32, r[1][3] as f32, r[2][3] as f32, 1.0,
    ]
}

fn grid(x: f64, steps: f64) -> f32 {
    ((x * steps).round() / steps) as f32
}

/// Four weights as bytes summing to 255: rounded down, the rest to the heaviest.
fn weight_bytes(w: [(u8, f64); 4]) -> ([u8; 4], [u8; 4]) {
    let mut q = w.map(|(_, x)| (x * 255.0) as u8);
    let total: u32 = q.iter().map(|x| u32::from(*x)).sum();
    q[0] += (255 - total) as u8;
    // A joint with no weight is joint 0, as glTF asks.
    let mut joints = w.map(|(j, _)| j);
    for k in 0..4 {
        if q[k] == 0 {
            joints[k] = 0;
        }
    }
    (joints, q)
}

/// The `.glb` of one cat: the rig's joints, the spring joints, LOD0..2 with
/// one primitive per region.
pub fn write(detail: &Detail, lods: &[Vec<Face>; 3], skin: &Skin, body: &Body, regions: &[String]) -> (Vec<u8>, Stats) {
    let mut w = Writer { bin: Vec::new(), views: Vec::new(), accessors: Vec::new() };
    let mut stats = Stats::default();
    let base = skin.chain_base();

    // Joints: rest world matrix and parent of each.
    let mut joints: Vec<(String, M34, Option<usize>)> =
        body.bones.iter().zip(BONES).map(|(b, name)| (name.to_string(), b.rest, b.parent.map(usize::from))).collect();
    for (c, chain) in skin.chains.iter().enumerate() {
        for k in 0..chain.points.len() - 1 {
            let parent = if k == 0 { usize::from(chain.parent) } else { base[c] + k - 1 };
            joints.push((format!("Spr_{c}_{k}"), M34::translation(chain.points[k]), Some(parent)));
        }
    }
    let ibm = floats(joints.iter().flat_map(|j| matrix(&j.1.inverse())));
    let ibm = w.push(&ibm, FLOAT, joints.len(), "MAT4", false, None, "");

    let mut meshes = Vec::new();
    for (level, faces) in lods.iter().enumerate() {
        let mut normal = vec![ZERO; detail.pos.len()];
        for f in faces {
            let [a, b, c] = f.p.map(|p| detail.pos[p as usize]);
            let n = cross(sub(b, a), sub(c, a));
            for p in f.p {
                normal[p as usize] = add(normal[p as usize], n);
            }
        }
        let keys = vertices(faces);
        if level == 0 {
            stats.tris = faces.len() as u32;
            stats.verts = keys.len() as u32;
        }
        let mut primitives = Vec::new();
        for (r, name) in regions.iter().enumerate() {
            let from = keys.partition_point(|k| usize::from(k.0) < r);
            let verts = &keys[from..keys.partition_point(|k| usize::from(k.0) <= r)];
            if verts.is_empty() {
                continue;
            }
            let position: Vec<[f32; 3]> = verts.iter().map(|k| detail.pos[k.1 as usize].map(|x| grid(x, 65536.0))).collect();
            let (mut lo, mut hi) = (position[0], position[0]);
            for p in &position {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            let bounds = format!(",\"min\":[{},{},{}],\"max\":[{},{},{}]", lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]);
            let n = verts.len();
            let a_pos = w.push(&floats(position.into_iter().flatten()), FLOAT, n, "VEC3", false, Some(ARRAY_BUFFER), &bounds);
            let normals = floats(verts.iter().flat_map(|k| unit(normal[k.1 as usize]).map(|x| grid(x, 1024.0))));
            let a_normal = w.push(&normals, FLOAT, n, "VEC3", false, Some(ARRAY_BUFFER), "");
            let uv0 = floats(verts.iter().flat_map(|k| detail.wedges[k.2 as usize].uv0.map(|x| grid(x, 1024.0))));
            let a_uv0 = w.push(&uv0, FLOAT, n, "VEC2", false, Some(ARRAY_BUFFER), "");
            let uv1 = floats(verts.iter().flat_map(|k| detail.wedges[k.2 as usize].uv1.map(|x| grid(x, 4096.0))));
            let a_uv1 = w.push(&uv1, FLOAT, n, "VEC2", false, Some(ARRAY_BUFFER), "");
            let colour: Vec<u8> = verts.iter().flat_map(|k| [detail.wedges[k.2 as usize].panel, 0, 0, 255]).collect();
            let a_colour = w.push(&colour, U8, n, "VEC4", true, Some(ARRAY_BUFFER), "");
            let bound: Vec<([u8; 4], [u8; 4])> = verts.iter().map(|k| weight_bytes(skin.weights[detail.source[k.1 as usize] as usize])).collect();
            let a_joints = w.push(&bound.iter().flat_map(|b| b.0).collect::<Vec<u8>>(), U8, n, "VEC4", false, Some(ARRAY_BUFFER), "");
            let a_weights = w.push(&bound.iter().flat_map(|b| b.1).collect::<Vec<u8>>(), U8, n, "VEC4", true, Some(ARRAY_BUFFER), "");
            let index: Vec<u8> = faces
                .iter()
                .filter(|f| usize::from(f.region) == r)
                .flat_map(|f| (0..3).map(|k| verts.binary_search(&(f.region, f.p[k], f.w[k])).expect("every corner is a vertex") as u16))
                .flat_map(u16::to_le_bytes)
                .collect();
            let a_index = w.push(&index, U16, index.len() / 2, "SCALAR", false, Some(ELEMENT_ARRAY_BUFFER), "");
            stats.bytes += (n * 52 + index.len()) as u32;
            primitives.push(format!(
                "{{\"attributes\":{{\"POSITION\":{a_pos},\"NORMAL\":{a_normal},\"TEXCOORD_0\":{a_uv0},\"TEXCOORD_1\":{a_uv1},\"COLOR_0\":{a_colour},\"JOINTS_0\":{a_joints},\"WEIGHTS_0\":{a_weights}}},\"indices\":{a_index},\"extras\":{{\"region\":\"{name}\"}}}}"
            ));
        }
        meshes.push(format!("{{\"name\":\"LOD{level}\",\"primitives\":[{}]}}", primitives.join(",")));
    }

    let mut nodes = Vec::new();
    for (i, (name, rest, parent)) in joints.iter().enumerate() {
        let local = parent.map_or(*rest, |p| joints[p].1.inverse().mul(rest));
        let children: Vec<String> = joints.iter().enumerate().filter(|(_, j)| j.2 == Some(i)).map(|(c, _)| c.to_string()).collect();
        let children = if children.is_empty() { String::new() } else { format!(",\"children\":[{}]", children.join(",")) };
        nodes.push(format!("{{\"name\":\"{name}\",\"matrix\":[{}]{children}}}", list(matrix(&local).iter().map(|x| x.to_string()))));
    }
    let mut roots: Vec<String> = joints.iter().enumerate().filter(|(_, j)| j.2.is_none()).map(|(i, _)| i.to_string()).collect();
    for level in 0..3 {
        roots.push(nodes.len().to_string());
        nodes.push(format!("{{\"name\":\"LOD{level}\",\"mesh\":{level},\"skin\":0}}"));
    }
    let springs = list(skin.chains.iter().enumerate().map(|(c, chain)| {
        let bones = list((0..chain.points.len() - 1).map(|k| format!("\"Spr_{c}_{k}\"")));
        let tip = chain.points[chain.points.len() - 1].map(|x| grid(x, 65536.0));
        format!(
            "{{\"name\":\"spring_{c}\",\"bones\":[{bones}],\"parent\":\"{}\",\"tip\":[{},{},{}],\"stiffness\":{},\"drag\":{},\"radius\":{}}}",
            BONES[usize::from(chain.parent)],
            tip[0],
            tip[1],
            tip[2],
            grid(chain.stiffness, 1024.0),
            grid(chain.drag, 1024.0),
            grid(chain.radius, 65536.0)
        )
    }));

    let mut json = String::new();
    write!(
        json,
        "{{\"asset\":{{\"version\":\"2.0\"}},\"scene\":0,\"scenes\":[{{\"nodes\":[{}],\"extras\":{{\"springs\":[{springs}]}}}}],\"nodes\":[{}],\"meshes\":[{}],\"skins\":[{{\"joints\":[{}],\"inverseBindMatrices\":{ibm}}}],\"accessors\":[{}],\"bufferViews\":[{}],\"buffers\":[{{\"byteLength\":{}}}]}}",
        roots.join(","),
        nodes.join(","),
        meshes.join(","),
        list((0..joints.len()).map(|j| j.to_string())),
        w.accessors.join(","),
        w.views.join(","),
        w.bin.len()
    )
    .expect("writing to a String");
    while !json.len().is_multiple_of(4) {
        json.push(' ');
    }
    let total = 12 + 8 + json.len() + 8 + w.bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(json.as_bytes());
    out.extend_from_slice(&(w.bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&w.bin);
    (out, stats)
}
