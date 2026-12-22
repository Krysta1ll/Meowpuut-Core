//! Structured persistent save (`MSB1`, LANGUAGE.md §16.5a, CANVAS.md §10)
//! and the save record of the `MBC1` `ext_table` section.
//!
//! Layout of `MSB1` (little-endian):
//! - `0..4`:   magic `"MSB1"`
//! - `4..6`:   `u16` version (`1`)
//! - `6..8`:   `u16` cells (`1..=256`)
//! - `8..40`:  `u8[32]` `schema_hash`
//! - `40..72`: `u8[32]` `cart_hash`
//! - `72..72+8*cells`: `f64[cells]` payload
//! - `72+8*cells..104+8*cells`: `u8[32]` HMAC-SHA256(key, bytes[0..72+8*cells])

use super::MbcError;
use crate::check::save::sha256;
use crate::fold::math::total;
use crate::limits;

pub const MSB1_MAGIC: [u8; 4] = *b"MSB1";
pub const MSB1_VERSION: u16 = 1;
pub const MSB1_HEADER_BYTES: usize = 72;
pub const MSB1_MAC_BYTES: usize = 32;
pub const MSB1_MAX_CELLS: u16 = limits::SAVE_CELLS as u16;
/// `72 + 256 * 8 + 32 = 2152` (≤ 2160 bytes per LANGUAGE.md §16.5a).
pub const MSB1_MAX_BYTES: usize = MSB1_HEADER_BYTES + (MSB1_MAX_CELLS as usize) * 8 + MSB1_MAC_BYTES;

const MAX_ENUM_SET: usize = 32;

/// Domain constraint for one flattened `save` cell (validated once at `MSB1` load).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SaveCellKind {
    /// Finite `f64` (`num` or `vec2`..`vec4` component).
    Num,
    /// Exactly `0.0` or `1.0`.
    Bool,
    /// Straight-alpha sRGB channel in `0.0..=1.0`.
    Color,
    /// Closed enum whose valid ordinals form a contiguous integer range `min..=max`.
    EnumRange { min: u8, max: u8 },
    /// Closed enum whose valid ordinals are a non-contiguous sorted set (e.g. host enum subset).
    EnumSet(Vec<u8>),
}

impl SaveCellKind {
    /// Checks whether a finite cell value lies in this cell's domain.
    pub fn accepts(&self, v: f64) -> bool {
        if !v.is_finite() {
            return false;
        }
        match self {
            SaveCellKind::Num => true,
            SaveCellKind::Bool => v == 0.0 || v == 1.0,
            SaveCellKind::Color => (0.0..=1.0).contains(&v),
            SaveCellKind::EnumRange { min, max } => {
                v.fract() == 0.0 && v >= f64::from(*min) && v <= f64::from(*max)
            }
            SaveCellKind::EnumSet(allowed) => {
                v.fract() == 0.0
                    && (0.0..=255.0).contains(&v)
                    && allowed.binary_search(&(v as u8)).is_ok()
            }
        }
    }

    pub fn from_ordinals(mut ords: Vec<u8>) -> Self {
        ords.sort_unstable();
        ords.dedup();
        debug_assert!(!ords.is_empty());
        let min = ords[0];
        let max = *ords.last().unwrap();
        if usize::from(max - min) + 1 == ords.len() {
            SaveCellKind::EnumRange { min, max }
        } else {
            SaveCellKind::EnumSet(ords)
        }
    }
}

/// Compile-time save schema, cart identity, declared defaults, and cell domains
/// carried in `MBC1`'s trailing `ext_table`; present iff the program declares `save`.
#[derive(Clone, PartialEq, Debug)]
pub struct SaveMeta {
    pub save_fields: u16,
    pub schema_hash: [u8; 32],
    pub cart_hash: [u8; 32],
    pub defaults: Vec<f64>,
    pub cell_kinds: Vec<SaveCellKind>,
}

/// Validation failure when loading or saving an `MSB1` (or legacy `MSV1`) blob.
/// Every `MSB1` load failure maps to diagnostic `E-SAV-002` (「存檔已重置」).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SaveError {
    BadMagic,
    UnsupportedVersion(u16),
    SlotCountMismatch { expected: u16, found: u16 },
    Malformed,
    BadMac,
    SchemaMismatch,
    CartMismatch,
    NonFinite { slot: usize },
    OutOfRange { slot: usize },
    NoSaveSchema,
}

impl SaveError {
    pub const fn code(self) -> &'static str {
        "E-SAV-002"
    }
}

/// HMAC-SHA256 (RFC 2104) with a 32-byte key, dependency-free.
pub fn hmac_sha256(key: &[u8; 32], data: &[u8]) -> [u8; 32] {
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..32 {
        ipad[i] ^= key[i];
        opad[i] ^= key[i];
    }
    let mut inner_in = Vec::with_capacity(64 + data.len());
    inner_in.extend_from_slice(&ipad);
    inner_in.extend_from_slice(data);
    let inner = sha256(&inner_in);

    let mut outer_in = [0u8; 96];
    outer_in[..64].copy_from_slice(&opad);
    outer_in[64..].copy_from_slice(&inner);
    sha256(&outer_in)
}

/// Constant-time 32-byte tag comparison.
fn ct_eq(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

/// Content hash of canonical `@meow 8.0` source (matches `meowpuut-skin::share::content_hash`
/// when there are no external image assets).
pub fn cart_content_hash(canonical_source: &str) -> [u8; 32] {
    const PREFIX: &[u8] = b"meow-content-v1\0";
    let mut buf = Vec::with_capacity(PREFIX.len() + canonical_source.len());
    buf.extend_from_slice(PREFIX);
    buf.extend_from_slice(canonical_source.as_bytes());
    sha256(&buf)
}

/// Encodes `cells` into `MSB1` (`out` is cleared and filled).
pub fn encode_msb1_into(
    key: &[u8; 32],
    schema_hash: &[u8; 32],
    cart_hash: &[u8; 32],
    cells: &[f64],
    out: &mut Vec<u8>,
) -> Result<(), SaveError> {
    if cells.is_empty() || cells.len() > usize::from(MSB1_MAX_CELLS) {
        return Err(SaveError::NoSaveSchema);
    }
    let body_len = MSB1_HEADER_BYTES + cells.len() * 8;
    out.clear();
    out.reserve(body_len + MSB1_MAC_BYTES);
    out.extend_from_slice(&MSB1_MAGIC);
    out.extend_from_slice(&MSB1_VERSION.to_le_bytes());
    out.extend_from_slice(&(cells.len() as u16).to_le_bytes());
    out.extend_from_slice(schema_hash);
    out.extend_from_slice(cart_hash);
    for &v in cells {
        let norm = total(v);
        out.extend_from_slice(&norm.to_le_bytes());
    }
    let mac = hmac_sha256(key, out);
    out.extend_from_slice(&mac);
    Ok(())
}

/// Decodes and validates an untrusted `MSB1` blob once at the trust boundary.
/// Writes validated cell values into `dst` (which must have length `== cell_kinds.len()`)
/// only if every check succeeds.
pub fn decode_msb1_into(
    key: &[u8; 32],
    expected_schema_hash: &[u8; 32],
    expected_cart_hash: &[u8; 32],
    cell_kinds: &[SaveCellKind],
    blob: &[u8],
    dst: &mut [f64],
) -> Result<(), SaveError> {
    if cell_kinds.is_empty() || cell_kinds.len() > usize::from(MSB1_MAX_CELLS) {
        return Err(SaveError::NoSaveSchema);
    }
    if blob.len() < MSB1_HEADER_BYTES + MSB1_MAC_BYTES || blob.len() > MSB1_MAX_BYTES {
        return Err(SaveError::Malformed);
    }
    if blob[0..4] != MSB1_MAGIC {
        return Err(SaveError::BadMagic);
    }
    let ver = u16::from_le_bytes([blob[4], blob[5]]);
    if ver != MSB1_VERSION {
        return Err(SaveError::UnsupportedVersion(ver));
    }
    let found_cells = u16::from_le_bytes([blob[6], blob[7]]);
    let expected_cells = cell_kinds.len() as u16;
    if found_cells == 0 || found_cells > MSB1_MAX_CELLS || found_cells != expected_cells {
        return Err(SaveError::SlotCountMismatch { expected: expected_cells, found: found_cells });
    }
    let body_len = MSB1_HEADER_BYTES + usize::from(found_cells) * 8;
    if blob.len() != body_len + MSB1_MAC_BYTES {
        return Err(SaveError::Malformed);
    }
    let expected_mac = hmac_sha256(key, &blob[..body_len]);
    let found_mac: &[u8; 32] = blob[body_len..].try_into().map_err(|_| SaveError::Malformed)?;
    if !ct_eq(&expected_mac, found_mac) {
        return Err(SaveError::BadMac);
    }
    if &blob[8..40] != expected_schema_hash {
        return Err(SaveError::SchemaMismatch);
    }
    if &blob[40..72] != expected_cart_hash {
        return Err(SaveError::CartMismatch);
    }

    let count = usize::from(found_cells);
    let mut parsed = [0.0f64; MSB1_MAX_CELLS as usize];
    for (i, kind) in cell_kinds.iter().enumerate() {
        let at = MSB1_HEADER_BYTES + i * 8;
        let raw: [u8; 8] = blob[at..at + 8].try_into().map_err(|_| SaveError::Malformed)?;
        let v = f64::from_le_bytes(raw);
        if !v.is_finite() {
            return Err(SaveError::NonFinite { slot: i });
        }
        if !kind.accepts(v) {
            return Err(SaveError::OutOfRange { slot: i });
        }
        parsed[i] = if v == 0.0 { 0.0 } else { v };
    }
    dst[..count].copy_from_slice(&parsed[..count]);
    Ok(())
}

/// Writes the save record of the `ext_table` (`LANGUAGE.md` §16.3, after
/// `save_schema_hash`): `cart_hash`, the declared defaults and the cell domains.
pub fn encode_save_record(meta: &SaveMeta, out: &mut Vec<u8>) {
    out.extend_from_slice(&meta.cart_hash);
    for &d in &meta.defaults {
        out.extend_from_slice(&total(d).to_le_bytes());
    }
    for kind in &meta.cell_kinds {
        match kind {
            SaveCellKind::Num => out.push(0),
            SaveCellKind::Bool => out.push(1),
            SaveCellKind::Color => out.push(2),
            SaveCellKind::EnumRange { min, max } => out.extend_from_slice(&[3, *min, *max]),
            SaveCellKind::EnumSet(ords) => {
                out.extend_from_slice(&[4, ords.len() as u8]);
                out.extend_from_slice(ords);
            }
        }
    }
}

/// Decodes and validates the untrusted save record of an `ext_table` slice
/// (`tail`, at file offset `base`) starting at `at`; returns it and the offset
/// just past it.
pub fn decode_save_record(
    tail: &[u8],
    mut at: usize,
    base: usize,
    save_slots: u16,
    save_fields: u16,
    schema_hash: [u8; 32],
) -> Result<(SaveMeta, usize), MbcError> {
    let err = |off: usize| MbcError::ExtTable { at: base + off };
    let cart_hash: [u8; 32] = tail.get(at..at + 32).ok_or(err(at))?.try_into().expect("32-byte slice");
    at += 32;

    let slots = usize::from(save_slots);
    let mut defaults = Vec::with_capacity(slots);
    for _ in 0..slots {
        let raw = tail.get(at..at + 8).ok_or(err(at))?;
        let v = f64::from_le_bytes(raw.try_into().expect("8-byte slice"));
        defaults.push(if v == 0.0 { 0.0 } else { v });
        at += 8;
    }

    let mut cell_kinds = Vec::with_capacity(slots);
    for &default in &defaults {
        let byte = |off: usize| tail.get(off).copied().ok_or(err(off));
        let tag = byte(at)?;
        at += 1;
        let kind = match tag {
            0 => SaveCellKind::Num,
            1 => SaveCellKind::Bool,
            2 => SaveCellKind::Color,
            3 => {
                let (min, max) = (byte(at)?, byte(at + 1)?);
                at += 2;
                if min > max {
                    return Err(err(at));
                }
                SaveCellKind::EnumRange { min, max }
            }
            4 => {
                let count = usize::from(byte(at)?);
                at += 1;
                let ords = tail.get(at..at + count).ok_or(err(at))?;
                if count == 0 || count > MAX_ENUM_SET || ords.windows(2).any(|w| w[0] >= w[1]) {
                    return Err(err(at));
                }
                at += count;
                SaveCellKind::EnumSet(ords.to_vec())
            }
            _ => return Err(err(at - 1)),
        };
        // `accepts` also rejects non-finite defaults.
        if !kind.accepts(default) {
            return Err(err(at));
        }
        cell_kinds.push(kind);
    }
    Ok((SaveMeta { save_fields, schema_hash, cart_hash, defaults, cell_kinds }, at))
}
