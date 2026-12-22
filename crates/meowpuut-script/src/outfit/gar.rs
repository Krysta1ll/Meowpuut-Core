//! Baked garments the device has (`gar:<sha256>`, PET_OUTFIT §3.8): what
//! `pet.outfit` needs to check a `wear` over one, as the app passes it next
//! to the source. The app keeps one `MGI1` record beside each
//! `outfits/garments/<sha>.mga1`; the baker writes both.
//!
//! `MGI1` (little-endian): `"MGI1"`, SHA-256 of the `MGA1` (32 B), slot u8,
//! `for` u8, LOD0 triangles u32 and vertices u32 (the larger cat's),
//! resident bytes u32, spring chains u8, bones of the longest chain u8,
//! region count u8, then each region as length u8 + UTF-8. Records are
//! concatenated.

use super::tables::{For, Slot};
use crate::limits;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GarInfo {
    pub hash: [u8; 32],
    pub slot: Slot,
    pub cats: For,
    /// The `garment.regions` of the pattern, in order; every one takes a
    /// print (a baked panel always has cm UVs).
    pub regions: Vec<String>,
    pub tris: u32,
    pub verts: u32,
    pub bytes: u32,
    pub springs: u8,
    pub spring_bones: u8,
}

const MAGIC: &[u8; 4] = b"MGI1";

/// Reads concatenated `MGI1` records: the app's input, checked once here.
pub fn parse(mut bytes: &[u8]) -> Result<Vec<GarInfo>, &'static str> {
    let mut out = Vec::new();
    while !bytes.is_empty() {
        let mut r = Reader(bytes);
        if r.take(4)? != MAGIC {
            return Err("an MGI1 record does not start with \"MGI1\"");
        }
        let hash: [u8; 32] = r.take(32)?.try_into().map_err(|_| "short MGI1 hash")?;
        let slot = Slot::ALL.get(usize::from(r.u8()?)).copied().ok_or("unknown slot in MGI1")?;
        let cats = For::ALL.get(usize::from(r.u8()?)).copied().ok_or("unknown `for` in MGI1")?;
        let (tris, verts, size) = (r.u32()?, r.u32()?, r.u32()?);
        let (springs, spring_bones) = (r.u8()?, r.u8()?);
        let count = r.u8()?;
        if !(1..=limits::PATTERN_REGIONS as u8).contains(&count) {
            return Err("an MGI1 garment has 1 to 6 regions");
        }
        let mut regions = Vec::new();
        for _ in 0..count {
            let len = usize::from(r.u8()?);
            let name = std::str::from_utf8(r.take(len)?).map_err(|_| "an MGI1 region name is not UTF-8")?;
            regions.push(name.to_string());
        }
        out.push(GarInfo { hash, slot, cats, regions, tris, verts, bytes: size, springs, spring_bones });
        bytes = r.0;
    }
    Ok(out)
}

/// One record, as the baker writes it.
pub fn encode(g: &GarInfo) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&g.hash);
    out.extend_from_slice(&[g.slot as u8, g.cats as u8]);
    for v in [g.tris, g.verts, g.bytes] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&[g.springs, g.spring_bones, g.regions.len() as u8]);
    for r in &g.regions {
        out.push(r.len() as u8);
        out.extend_from_slice(r.as_bytes());
    }
    out
}

struct Reader<'b>(&'b [u8]);

impl<'b> Reader<'b> {
    fn take(&mut self, n: usize) -> Result<&'b [u8], &'static str> {
        if self.0.len() < n {
            return Err("an MGI1 record is cut short");
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }

    fn u8(&mut self) -> Result<u8, &'static str> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, &'static str> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}
