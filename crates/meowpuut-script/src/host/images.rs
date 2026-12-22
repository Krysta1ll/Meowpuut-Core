//! Local sandboxed images (`LANGUAGE.md` §9.5, `CANVAS.md` §8.11, `L§17.3a`):
//! content-addressed image ids, per-program slot table (`0..4`), import-time
//! `E-AST-004` decoded-byte budget checks, pixel ids, metadata-free PNG re-encoding,
//! and neutral-grey placeholder rules for missing `img:` references.

#[cfg(feature = "png")]
use std::collections::BTreeMap;

use super::{Cap, HostId};
use crate::check::save::{sha256, sha256_parts};
use crate::mbc::AssetRef;
use crate::check::Checked;
use crate::diag::{Code, Diagnostic};
use crate::limits;
use crate::span::Span;
use crate::ty::is_image_id;

/// Neutral grey placeholder colour (`#808080`, full alpha) drawn when a
/// referenced `img:` asset is missing or skipped at import (`L§9.5`, `L§16.4b`).
pub const MISSING_IMAGE_PLACEHOLDER_RGBA: u32 = 0x8080_80FF;

/// Parsed, validated `asset.image(...)` identifier (`L§9.5`).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum ImageId {
    /// `"img:"` + 64 lowercase hex digits (the pixel id, [`pixel_id`]).
    User([u8; 32]),
    /// `"builtin:"` + `[a-z0-9_]{1,24}` (first-party closed asset id).
    Builtin(String),
}

impl ImageId {
    /// Parses a validated image id string; returns `None` on malformed input.
    pub fn parse(id: &str) -> Option<Self> {
        if !is_image_id(id) {
            return None;
        }
        if let Some(hex) = id.strip_prefix("img:") {
            let digest = decode_hex32(hex)?;
            Some(Self::User(digest))
        } else {
            let name = id.strip_prefix("builtin:")?;
            Some(Self::Builtin(name.to_string()))
        }
    }

    /// 32-byte key written into `MDL1` `IMAGE_DEF (0x4E)`: the raw digest for
    /// `img:<sha256>`, or `SHA-256("builtin:<name>")` for built-ins.
    pub fn content_hash(&self) -> [u8; 32] {
        match self {
            Self::User(h) => *h,
            Self::Builtin(name) => sha256(format!("builtin:{name}").as_bytes()),
        }
    }

    /// `MBC1` `ext_table` asset record (`LANGUAGE.md` §16.3): kind `0` with the
    /// digest, or kind `1` with the NUL-padded built-in name (the host needs the
    /// name to find the asset; a hash could not be reversed).
    pub fn asset_ref(&self) -> AssetRef {
        match self {
            Self::User(h) => AssetRef { kind: 0, hash: *h },
            Self::Builtin(name) => {
                let mut hash = [0u8; 32];
                hash[..name.len()].copy_from_slice(name.as_bytes());
                AssetRef { kind: 1, hash }
            }
        }
    }

    /// Inverse of [`Self::asset_ref`]; `None` for a malformed built-in name.
    pub fn from_asset_ref(r: &AssetRef) -> Option<Self> {
        match r.kind {
            0 => Some(Self::User(r.hash)),
            1 => {
                let len = r.hash.iter().position(|&b| b == 0).unwrap_or(32);
                if r.hash[len..].iter().any(|&b| b != 0) {
                    return None;
                }
                let name = std::str::from_utf8(&r.hash[..len]).ok()?;
                Self::parse(&format!("builtin:{name}"))
            }
            _ => None,
        }
    }

    /// Canonical `img:<sha256>` or `builtin:<name>` string.
    pub fn as_id_string(&self) -> String {
        match self {
            Self::User(h) => format!("img:{}", encode_hex32(h)),
            Self::Builtin(name) => format!("builtin:{name}"),
        }
    }
}

/// Host-supplied dimensions and content hash for one resolved image.
/// Scripts only ever observe `width_px` and `height_px` — never pixel values.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ImageMeta {
    pub width_px: u16,
    pub height_px: u16,
    pub sha256: [u8; 32],
}

impl ImageMeta {
    /// Decoded RGBA8 byte size (`w * h * 4`, `L§9.5`).
    pub const fn decoded_bytes(self) -> u64 {
        (self.width_px as u64) * (self.height_px as u64) * 4
    }
}

/// One resolved entry (`slot` in `0..4`) in a program's image slot table.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ImageSlot {
    pub slot: u16,
    pub id: String,
    pub sha256: [u8; 32],
    pub width_px: u16,
    pub height_px: u16,
    pub present: bool,
}

impl ImageSlot {
    /// Decoded RGBA8 bytes (`0` when the image is missing/skipped).
    pub const fn decoded_bytes(&self) -> u64 {
        if self.present {
            (self.width_px as u64) * (self.height_px as u64) * 4
        } else {
            0
        }
    }
}

/// Resolved per-program image slot table (`0..=4` entries, `L§9.5`).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ImageSlotTable {
    slots: Vec<ImageSlot>,
}

impl ImageSlotTable {
    pub const fn empty() -> Self {
        Self { slots: Vec::new() }
    }

    pub fn slots(&self) -> &[ImageSlot] {
        &self.slots
    }

    pub fn get(&self, slot: u16) -> Option<&ImageSlot> {
        self.slots.get(usize::from(slot))
    }

    /// `asset.width(i)`: pixel width, or `0` for a missing/invalid slot (`L§9.5`).
    pub fn width_px(&self, slot: u16) -> u16 {
        self.get(slot).filter(|s| s.present).map_or(0, |s| s.width_px)
    }

    /// `asset.height(i)`: pixel height, or `0` for a missing/invalid slot (`L§9.5`).
    pub fn height_px(&self, slot: u16) -> u16 {
        self.get(slot).filter(|s| s.present).map_or(0, |s| s.height_px)
    }

    /// Total decoded RGBA8 bytes across all present slots (`w * h * 4`).
    pub fn total_decoded_bytes(&self) -> u64 {
        self.slots.iter().fold(0u64, |acc, s| acc.saturating_add(s.decoded_bytes()))
    }

    /// Looks up the slot index for a given image id string.
    pub fn find_slot(&self, id: &str) -> Option<u16> {
        self.slots.iter().find(|s| s.id == id).map(|s| s.slot)
    }

    /// Resolves `ids` against `lookup` and enforces the host's `image_bytes`
    /// budget (`L§17.3a`) at import time, failing fast with `E-AST-004` on
    /// overflow. Missing `img:` entries stay in the table with `present = false`
    /// (`width_px = height_px = 0`) so the host renders the grey placeholder.
    pub fn resolve<F>(host: HostId, ids: &[String], mut lookup: F) -> Result<Self, Diagnostic>
    where
        F: FnMut(&str) -> Option<ImageMeta>,
    {
        let profile = host.profile();
        if !ids.is_empty() && !profile.caps.contains(Cap::Asset) {
            return Err(Diagnostic::new(
                Code::ECap001,
                Span::default(),
                format!("host `{}` does not grant the `asset` capability", profile.id),
            ));
        }
        if ids.len() > limits::IMAGES {
            return Err(Diagnostic::new(
                Code::EAst002,
                Span::default(),
                format!("a program uses at most {} different images (found {})", limits::IMAGES, ids.len()),
            ));
        }

        let mut slots = Vec::with_capacity(ids.len());
        let mut total_bytes: u64 = 0;
        let budget = u64::from(profile.budgets.image_bytes);

        for (idx, raw_id) in ids.iter().enumerate() {
            let Some(parsed) = ImageId::parse(raw_id) else {
                return Err(Diagnostic::new(
                    Code::EAst001,
                    Span::default(),
                    format!("malformed image id `{raw_id}`"),
                ));
            };
            let expected_hash = parsed.content_hash();
            let slot_entry = match lookup(raw_id) {
                Some(meta) => {
                    let max_side = limits::IMAGE_MAX_SIDE as u16;
                    if meta.width_px == 0
                        || meta.height_px == 0
                        || meta.width_px > max_side
                        || meta.height_px > max_side
                    {
                        return Err(Diagnostic::new(
                            Code::EAst004,
                            Span::default(),
                            format!(
                                "image `{raw_id}` dimensions {}x{} exceed the {} px limit",
                                meta.width_px, meta.height_px, limits::IMAGE_MAX_SIDE
                            ),
                        ));
                    }
                    let hash = if matches!(parsed, ImageId::User(_)) {
                        expected_hash
                    } else {
                        meta.sha256
                    };
                    let bytes = meta.decoded_bytes();
                    total_bytes = total_bytes.saturating_add(bytes);
                    ImageSlot {
                        slot: idx as u16,
                        id: raw_id.clone(),
                        sha256: hash,
                        width_px: meta.width_px,
                        height_px: meta.height_px,
                        present: true,
                    }
                }
                None => ImageSlot {
                    slot: idx as u16,
                    id: raw_id.clone(),
                    sha256: expected_hash,
                    width_px: 0,
                    height_px: 0,
                    present: false,
                },
            };
            slots.push(slot_entry);
        }

        if total_bytes > budget {
            return Err(Diagnostic::new(
                Code::EAst004,
                Span::default(),
                format!(
                    "decoded images need {total_bytes} bytes, over `{}` budget of {budget} bytes",
                    profile.id
                ),
            ));
        }

        Ok(Self { slots })
    }

    /// Binds host-decoded dimensions to `ids` in slot order (`CANVAS.md` §8.11):
    /// slot `i` gets `dims[i]`, and `(0, 0)` marks a missing or skipped image
    /// (grey placeholder, `asset.width/height == 0`, `L§9.5`). Pixels never
    /// enter Core; the replayer samples the host's texture for the slot.
    pub fn bind(host: HostId, ids: &[ImageId], dims: &[(u16, u16)]) -> Result<Self, ImageBindError> {
        if ids.len() != dims.len() || ids.len() > limits::IMAGES {
            return Err(ImageBindError::SlotCount);
        }
        let max_side = limits::IMAGE_MAX_SIDE as u16;
        let mut slots = Vec::with_capacity(ids.len());
        for (i, (id, &(w, h))) in ids.iter().zip(dims).enumerate() {
            let present = (w, h) != (0, 0);
            if present && (w == 0 || h == 0 || w > max_side || h > max_side) {
                return Err(ImageBindError::Dimensions { slot: i as u16 });
            }
            slots.push(ImageSlot {
                slot: i as u16,
                id: id.as_id_string(),
                sha256: id.content_hash(),
                width_px: w,
                height_px: h,
                present,
            });
        }
        let table = Self { slots };
        let budget = u64::from(host.profile().budgets.image_bytes);
        let need = table.total_decoded_bytes();
        if need > budget {
            return Err(ImageBindError::Budget { need, budget });
        }
        Ok(table)
    }

    /// Convenience wrapper resolving directly from a [`Checked`] program.
    pub fn resolve_checked<F>(checked: &Checked<'_>, lookup: F) -> Result<Self, Diagnostic>
    where
        F: FnMut(&str) -> Option<ImageMeta>,
    {
        Self::resolve(checked.host, &checked.images, lookup)
    }
}

/// Why host-supplied slot dimensions were refused by [`ImageSlotTable::bind`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImageBindError {
    /// The slot count differs from the program's image references (or exceeds 4).
    SlotCount,
    /// One side is `0` (but not both) or longer than 2048 px.
    Dimensions { slot: u16 },
    /// `Σ w·h·4` exceeds the host's `image_bytes` (`L§17.3a`, `E-AST-004` at import).
    Budget { need: u64, budget: u64 },
}

/// Domain prefix of the canonical pixel encoding hashed into an `img:` id.
const PIXEL_ID_MAGIC: &[u8; 8] = b"MEWIMG1\0";

/// `img:` digest of canonical pixels (`L§9.5`): SHA-256 over
/// `MEWIMG1\0 ‖ w:u16le ‖ h:u16le ‖ RGBA8 rows` (straight alpha, top-down, no
/// padding). The container never enters the id, so re-encoding never changes it.
pub fn pixel_id(width_px: u16, height_px: u16, rgba: &[u8]) -> [u8; 32] {
    assert_eq!(rgba.len(), usize::from(width_px) * usize::from(height_px) * 4, "pixel_id: buffer is not {width_px}x{height_px} RGBA8");
    let mut head = [0u8; 12];
    head[..8].copy_from_slice(PIXEL_ID_MAGIC);
    head[8..10].copy_from_slice(&width_px.to_le_bytes());
    head[10..12].copy_from_slice(&height_px.to_le_bytes());
    sha256_parts(&[&head, rgba])
}

/// Errors when decoding, encoding or storing a PNG.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImageStoreError {
    /// Not a readable PNG, or not 8-bit RGBA (colour type 6).
    BadPng,
    DimensionsOutOfRange,
    PixelBufferMismatch,
}

/// A metadata-free PNG (`IHDR`, `IDAT`, `IEND` only) with its pixel id, ready for
/// `assets/<sha256>.png`. The bytes are not canonical; only `sha256` is.
#[cfg(feature = "png")]
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SanitizedPng {
    pub bytes: Vec<u8>,
    pub sha256: [u8; 32],
    pub id: String,
    pub width_px: u16,
    pub height_px: u16,
}

#[cfg(feature = "png")]
impl SanitizedPng {
    pub fn meta(&self) -> ImageMeta {
        ImageMeta { width_px: self.width_px, height_px: self.height_px, sha256: self.sha256 }
    }

    /// Relative sandbox path `assets/<64-hex>.png` (`L§9.5`).
    pub fn relative_path(&self) -> String {
        format!("assets/{}.png", encode_hex32(&self.sha256))
    }
}

/// Decoded straight-alpha RGBA8 pixels of a PNG.
#[cfg(feature = "png")]
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Rgba8Image {
    pub width_px: u16,
    pub height_px: u16,
    pub rgba: Vec<u8>,
}

/// Decodes an imported PNG (the trust boundary, `L§9.5`). Only 8-bit RGBA is
/// accepted; sides above 2048 px are refused before any pixel is inflated.
#[cfg(feature = "png")]
pub fn decode_rgba8_png(png_bytes: &[u8]) -> Result<Rgba8Image, ImageStoreError> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png_bytes))
        .read_info()
        .map_err(|_| ImageStoreError::BadPng)?;
    let info = reader.info();
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err(ImageStoreError::BadPng);
    }
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || w > limits::IMAGE_MAX_SIDE || h > limits::IMAGE_MAX_SIDE {
        return Err(ImageStoreError::DimensionsOutOfRange);
    }
    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    reader.next_frame(&mut rgba).map_err(|_| ImageStoreError::BadPng)?;
    Ok(Rgba8Image { width_px: w as u16, height_px: h as u16, rgba })
}

/// Encodes straight-alpha RGBA8 pixels into a metadata-free PNG (real deflate,
/// adaptive filters) and computes its pixel id.
#[cfg(feature = "png")]
pub fn encode_rgba8_png(width_px: u16, height_px: u16, rgba: &[u8]) -> Result<SanitizedPng, ImageStoreError> {
    let (w, h) = (u32::from(width_px), u32::from(height_px));
    if w == 0 || h == 0 || w > limits::IMAGE_MAX_SIDE || h > limits::IMAGE_MAX_SIDE {
        return Err(ImageStoreError::DimensionsOutOfRange);
    }
    if rgba.len() != (w as usize) * (h as usize) * 4 {
        return Err(ImageStoreError::PixelBufferMismatch);
    }
    let mut bytes = Vec::new();
    let mut enc = png::Encoder::new(&mut bytes, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Balanced);
    // Writing into a Vec cannot fail; an error here is a broken png-crate invariant.
    let mut writer = enc.write_header().expect("PNG header into Vec");
    writer.write_image_data(rgba).expect("PNG data into Vec (length checked above)");
    writer.finish().expect("PNG IEND into Vec");
    let sha256 = pixel_id(width_px, height_px, rgba);
    let id = format!("img:{}", encode_hex32(&sha256));
    Ok(SanitizedPng { bytes, sha256, id, width_px, height_px })
}

/// Content-addressed local image store (`assets/<sha256>.png`, `L§9.5`).
/// Deduplicates by pixel id and exposes only [`ImageMeta`] (dimensions + id)
/// to scripts — never raw pixels.
#[cfg(feature = "png")]
#[derive(Clone, Debug, Default)]
pub struct ContentAddressedImageStore {
    entries: BTreeMap<[u8; 32], SanitizedPng>,
}

#[cfg(feature = "png")]
impl ContentAddressedImageStore {
    pub fn new() -> Self {
        Self { entries: BTreeMap::new() }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Decodes `raw_png` once, re-encodes it without metadata, deduplicates by
    /// pixel id, and returns its canonical `img:<sha256>` identifier.
    pub fn insert_png(&mut self, raw_png: &[u8]) -> Result<String, ImageStoreError> {
        let img = decode_rgba8_png(raw_png)?;
        self.insert_rgba8(img.width_px, img.height_px, &img.rgba)
    }

    /// Encodes straight-alpha RGBA8 pixels to a metadata-free PNG, deduplicates
    /// by pixel id, and returns its canonical `img:<sha256>` identifier.
    pub fn insert_rgba8(&mut self, width_px: u16, height_px: u16, rgba: &[u8]) -> Result<String, ImageStoreError> {
        let sanitized = encode_rgba8_png(width_px, height_px, rgba)?;
        let id = sanitized.id.clone();
        self.entries.entry(sanitized.sha256).or_insert(sanitized);
        Ok(id)
    }

    /// Metadata lookup for import-time slot resolution (`width_px`, `height_px`, `sha256`).
    pub fn lookup_meta(&self, id: &str) -> Option<ImageMeta> {
        let ImageId::User(digest) = ImageId::parse(id)? else {
            return None;
        };
        self.entries.get(&digest).map(SanitizedPng::meta)
    }

    /// Host-side PNG bytes for GPU texture upload, keyed by `IMAGE_DEF.sha256`.
    pub fn png_bytes(&self, sha256: &[u8; 32]) -> Option<&[u8]> {
        self.entries.get(sha256).map(|e| e.bytes.as_slice())
    }

    /// Relative sandbox path (`assets/<sha256>.png`) for a stored image.
    pub fn relative_path(sha256: &[u8; 32]) -> String {
        format!("assets/{}.png", encode_hex32(sha256))
    }
}

pub(crate) fn encode_hex32(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

fn decode_hex32(hex: &str) -> Option<[u8; 32]> {
    let b = hex.as_bytes();
    if b.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        let hi = hex_nibble(b[i * 2])?;
        let lo = hex_nibble(b[i * 2 + 1])?;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_nibble(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    }
}
