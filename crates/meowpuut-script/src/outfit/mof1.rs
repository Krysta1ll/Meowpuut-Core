//! `MOF1`, the outfit record the room loads (PET_OUTFIT §2.5). Little-endian;
//! every field an integer, so the bytes are the same on every platform.
//!
//! | field | bytes |
//! | --- | --- |
//! | magic `"MOF1"`, garment table version u16, `for` u8, `set` u16 (0 = none) | 9 |
//! | name: length u8 + UTF-8 (≤ 64 B) | |
//! | layer count u8, then per layer by slot id: | |
//! | · slot u8, base kind u8 (0 id, 1 `gar`), id u16 or SHA-256 32 B | |
//! | · 6 weights u16, region count u8 + fabric index u8 per region | |
//! | · flags u8 (1 sway, 2 print), sway u16 (0 when absent) | |
//! | · print when flagged: image SHA-256 32 B, region u8, scale u16 (cm×100), offset 2 × i16 (cm×100), rotate i16 (deg×10) | |
//! | fabric count u8, then per fabric: | |
//! | · response u8, shade u16, flags u8 (1 edge, 2 relief), edge RGBA8 (0 when absent), depth u16 (µm) | |
//! | · Godot text: length u32 + UTF-8, its SHA-256 32 B | |
//! | SHA-256 of everything above: the outfit id | 32 |

use super::dress::{Base, Layer, Outfit, Print, Response};
use super::tables::{For, Slot, GARMENTS_VERSION};
use crate::check::save::sha256;
use crate::limits;

const MAGIC: &[u8; 4] = b"MOF1";
/// 16 glyphs of at most 4 UTF-8 bytes.
pub const NAME_BYTES: usize = limits::OUTFIT_NAME_GLYPHS * 4;
/// Layer flags.
pub const SWAY: u8 = 1;
pub const PRINT: u8 = 2;
/// Fabric flags.
pub const EDGE: u8 = 1;
pub const RELIEF: u8 = 2;

pub fn encode(o: &Outfit) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&GARMENTS_VERSION.to_le_bytes());
    out.push(o.cats as u8);
    out.extend_from_slice(&o.set.unwrap_or(0).to_le_bytes());
    out.push(o.name.len() as u8);
    out.extend_from_slice(o.name.as_bytes());
    out.push(o.layers.len() as u8);
    for l in &o.layers {
        out.push(l.slot as u8);
        match l.base {
            Base::Id(id) => {
                out.push(0);
                out.extend_from_slice(&id.to_le_bytes());
            }
            Base::Gar(hash) => {
                out.push(1);
                out.extend_from_slice(&hash);
            }
        }
        for w in l.weights {
            out.extend_from_slice(&w.to_le_bytes());
        }
        out.push(l.fabrics.len() as u8);
        out.extend_from_slice(&l.fabrics);
        out.push(if l.sway.is_some() { SWAY } else { 0 } | if l.print.is_some() { PRINT } else { 0 });
        out.extend_from_slice(&l.sway.unwrap_or(0).to_le_bytes());
        if let Some(p) = &l.print {
            out.extend_from_slice(&p.image);
            out.push(p.region);
            out.extend_from_slice(&p.scale.to_le_bytes());
            for v in [p.offset[0], p.offset[1], p.rotate] {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    out.push(o.fabrics.len() as u8);
    for f in &o.fabrics {
        out.push(f.response as u8);
        out.extend_from_slice(&f.shade.to_le_bytes());
        out.push(if f.edge.is_some() { EDGE } else { 0 } | if f.relief_fn.is_some() { RELIEF } else { 0 });
        out.extend_from_slice(&f.edge.unwrap_or([0; 4]));
        out.extend_from_slice(&f.depth.to_le_bytes());
        out.extend_from_slice(&(f.godot.len() as u32).to_le_bytes());
        out.extend_from_slice(f.godot.as_bytes());
        out.extend_from_slice(&sha256(f.godot.as_bytes()));
    }
    let id = sha256(&out);
    out.extend_from_slice(&id);
    out
}

/// A decoded record: what the room reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// The garment table version the outfit was compiled against.
    pub version: u16,
    pub name: String,
    pub cats: For,
    pub set: Option<u16>,
    pub layers: Vec<Layer>,
    pub fabrics: Vec<RecordFabric>,
    /// SHA-256 of the record: the outfit id.
    pub id: [u8; 32],
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecordFabric {
    pub response: Response,
    pub shade: u16,
    pub edge: Option<[u8; 4]>,
    pub relief: bool,
    pub depth: u16,
    pub godot: String,
    pub godot_sha256: [u8; 32],
    /// Byte range of the Godot text inside the record.
    pub godot_at: (u32, u32),
}

/// Reads a record from outside (a file, the bridge): every field checked,
/// the id verified.
pub fn decode(bytes: &[u8]) -> Result<Record, &'static str> {
    if bytes.len() < MAGIC.len() + 32 {
        return Err("too short for MOF1");
    }
    let (body, id) = bytes.split_at(bytes.len() - 32);
    if sha256(body) != id {
        return Err("the MOF1 hash does not match its bytes");
    }
    let mut r = Reader { bytes: body, at: 0 };
    if r.take(4)? != MAGIC {
        return Err("not an MOF1 record");
    }
    let version = r.u16()?;
    let cats = *For::ALL.get(usize::from(r.u8()?)).ok_or("unknown `for` in MOF1")?;
    let set = Some(r.u16()?).filter(|s| *s != 0);
    let len = usize::from(r.u8()?);
    if len > NAME_BYTES {
        return Err("MOF1 name is longer than 64 bytes");
    }
    let name = std::str::from_utf8(r.take(len)?).map_err(|_| "MOF1 name is not UTF-8")?.to_string();
    let count = usize::from(r.u8()?);
    if count > limits::OUTFIT_WEARS {
        return Err("MOF1 has more than 6 layers");
    }
    let mut layers = Vec::new();
    for _ in 0..count {
        let slot = *Slot::ALL.get(usize::from(r.u8()?)).ok_or("unknown slot in MOF1")?;
        let base = match r.u8()? {
            0 => Base::Id(r.u16()?),
            1 => Base::Gar(r.hash()?),
            _ => return Err("unknown base kind in MOF1"),
        };
        let mut weights = [0u16; 6];
        for w in &mut weights {
            *w = r.u16()?;
        }
        let n = usize::from(r.u8()?);
        if n > limits::PATTERN_REGIONS {
            return Err("an MOF1 layer has more than 6 regions");
        }
        let fabrics = r.take(n)?.to_vec();
        let flags = r.u8()?;
        let sway = (flags & SWAY != 0).then_some(r.u16()?);
        let print = if flags & PRINT != 0 {
            Some(Print {
                image: r.hash()?,
                region: r.u8()?,
                scale: r.u16()?,
                offset: [r.i16()?, r.i16()?],
                rotate: r.i16()?,
            })
        } else {
            None
        };
        layers.push(Layer { slot, base, weights, fabrics, sway, print });
    }
    let count = usize::from(r.u8()?);
    if count > limits::OUTFIT_FABRICS {
        return Err("MOF1 has more than 4 fabrics");
    }
    let mut fabrics = Vec::new();
    for _ in 0..count {
        let response = *Response::ALL.get(usize::from(r.u8()?)).ok_or("unknown response in MOF1")?;
        let shade = r.u16()?;
        let flags = r.u8()?;
        let edge: [u8; 4] = r.take(4)?.try_into().map_err(|_| "short MOF1 edge")?;
        let depth = r.u16()?;
        let len = r.u32()? as usize;
        let start = r.at as u32;
        let godot = std::str::from_utf8(r.take(len)?).map_err(|_| "MOF1 Godot text is not UTF-8")?.to_string();
        let godot_at = (start, len as u32);
        let godot_sha256 = r.hash()?;
        fabrics.push(RecordFabric {
            response,
            shade,
            edge: (flags & EDGE != 0).then_some(edge),
            relief: flags & RELIEF != 0,
            depth,
            godot,
            godot_sha256,
            godot_at,
        });
    }
    if r.at != body.len() {
        return Err("MOF1 has bytes after its last fabric");
    }
    let id = id.try_into().map_err(|_| "short MOF1 id")?;
    Ok(Record { version, name, cats, set, layers, fabrics, id })
}

struct Reader<'b> {
    bytes: &'b [u8],
    at: usize,
}

impl<'b> Reader<'b> {
    fn take(&mut self, n: usize) -> Result<&'b [u8], &'static str> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.bytes.len()).ok_or("MOF1 is cut short")?;
        let out = &self.bytes[self.at..end];
        self.at = end;
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, &'static str> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, &'static str> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn i16(&mut self) -> Result<i16, &'static str> {
        let b = self.take(2)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Result<u32, &'static str> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn hash(&mut self) -> Result<[u8; 32], &'static str> {
        self.take(32)?.try_into().map_err(|_| "short MOF1 hash")
    }
}
