//! `MBC1` `ext_table` trailing section and `fx_table` constants
//! (LANGUAGE.md §16.3, CANVAS.md §9.2).
//!
//! Layout (little-endian, omitted entirely when [`ExtTable::is_empty`]):
//! - Header (8 B): `u8 timers (<=8)`, `u8 assets (<=4)`, `u16 fx_count (<=64)`,
//!   `u16 save_fields (<=32)`, `u8 sprites (<=32)`, `u8 pad (=0)`. Byte 6 was
//!   a zero pad before the sprite table, so older modules read as 0 sprites.
//! - `asset_ids[assets]` (36 B each): `u8 kind (0|1)`, `u8[32] hash`, `u8[3] pad (=0)`
//! - `fx_table[fx_count]`: tagged records (`u8 tag`):
//!   - `tag = 0`: `SynthPatch` (G-16 `sfx.synth`): `u8 wave (0..=4)`, `u16 pad (=0)`,
//!     `f64[11]` (`freq to attack decay sustain hold release gain cutoff
//!     vibrato_depth vibrato_rate`)
//!   - `tag = 2`: `SynthPatch2` (CANVAS-LIMITS G-7): `u8 wave (0..=4)`, `u8 filter (0..=2)`,
//!     `u8 pad (=0)`, `f64[16]` (the tag 0 eleven, then `q noise noise_center noise_q
//!     noise_decay`). Written only for a patch that uses a G-7 field; every other patch
//!     stays tag 0, byte for byte.
//!   - `tag = 1`: `HapticPattern`: `u8 seg_count (1..=16)`, `u16 pad (=0)`,
//!     `segs[seg_count]` (20 B each: `f32 at`, `u8 kind (0 tap | 1 buzz)`,
//!     `u8[3] pad (=0)`, `f32 strength`, `f32 sharp`, `f32 dur`)
//! - `sprites[sprites]` (`L§9.4`, `C§8.3`, CANVAS-LIMITS G-3): `u8 w (1..=32)`,
//!   `u8 h (1..=32)`, `u8 colors (1..=15)`, `u8 flags (0|1)`, then the palette and
//!   `u8 pixels[ceil(w*h/2)]`: 4-bit row-major cells, high nibble first, `0`
//!   transparent, `v` = `palette[v-1]`; the spare low nibble of an odd count is 0.
//!   - `flags = 0`: `u8 palette[colors]`, each an index into `KIT_TOKENS` (a colour
//!     token `< 14`). Byte 3 was a zero pad, so every older sprite reads unchanged.
//!   - `flags = 1` (wide palette): `palette[colors]` of 8 B each: `u8 kind` (`0` kit,
//!     `1` fixed), `u8 token` (`< 14` for kit, `0` for fixed), `u16 pad (=0)`,
//!     `u32 rgba` (`0xRRGGBBAA` for fixed, `0` for kit).
//!   The compiler writes `flags = 0` whenever every entry is a kit colour.
//! - `save_schema_hash`: `u8[32]` (all zeros when `save_fields == 0`).
//! - save record (only when `save_fields > 0`, `save_msb1`): `cart_hash`,
//!   `defaults[save cells]`, `domain[save cells]`.

use super::fx::{SynthFilter, SynthPatch, SynthWave};
use super::save_msb1::{decode_save_record, encode_save_record, SaveMeta};
use super::MbcError;
use crate::limits;

pub const MAX_TIMERS: u8 = 8;
pub const MAX_ASSETS: u8 = 4;
pub const EXT_HEADER_BYTES: usize = 8;
pub const ASSET_REF_BYTES: usize = 36;
pub const HAPTIC_SEG_BYTES: usize = 20;
pub const SPRITE_HEADER_BYTES: usize = 4;
/// Sprite record flags bit 0: the palette is wide (8-byte entries, fixed colours allowed).
pub const SPRITE_FLAG_WIDE: u8 = 1;
const SPRITE_WIDE_ENTRY_BYTES: usize = 8;
/// `KIT_TOKENS[..14]` are the colour tokens a sprite palette may name.
pub const KIT_COLOR_TOKENS: u8 = 14;

/// Tag byte of a `SynthPatch` record inside `fx_table` (G-16).
pub const FX_TAG_SYNTH: u8 = 0;
const SYNTH_VALUES: usize = 11;
/// Tag byte of a `SynthPatch2` record inside `fx_table` (CANVAS-LIMITS G-7).
pub const FX_TAG_SYNTH2: u8 = 2;
const SYNTH2_VALUES: usize = 16;

/// Tag byte of a `HapticPattern` record inside `fx_table`.
pub const FX_TAG_HAPTIC: u8 = 1;

/// Segment kind of a `haptic.pattern` entry (CANVAS.md §9.2).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum HapticSegKind {
    Tap = 0,
    Buzz = 1,
}

impl HapticSegKind {
    pub const fn from_byte(b: u8) -> Option<Self> {
        match b {
            0 => Some(Self::Tap),
            1 => Some(Self::Buzz),
            _ => None,
        }
    }
}

/// One segment of a constant `haptic.pattern` (CANVAS.md §9.2).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct HapticSeg {
    pub at: f32,
    pub kind: HapticSegKind,
    pub strength: f32,
    pub sharp: f32,
    pub dur: f32,
}

/// A validated constant `haptic.pattern` stored in `MBC1` `ext_table.fx_table`.
#[derive(Clone, PartialEq, Debug)]
pub struct HapticPattern {
    pub segs: Vec<HapticSeg>,
}

impl HapticPattern {
    /// End time in seconds of the latest-ending segment (`<= 2.0`).
    pub fn duration_secs(&self) -> f32 {
        self.segs.iter().fold(0.0f32, |acc, s| acc.max(s.at + s.dur))
    }

    /// Validates all CANVAS.md §9.2 bounds and invariants.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.segs.is_empty() || self.segs.len() > limits::HAPTIC_PATTERN_SEGS as usize {
            return Err("segment count out of range (1..=16)");
        }
        let max_secs = limits::HAPTIC_PATTERN_MAX_SECS as f32;
        let min_buzz = limits::HAPTIC_BUZZ_MIN_DUR as f32;
        let max_buzz = limits::HAPTIC_BUZZ_MAX_DUR as f32;
        let mut prev_at = 0.0f32;
        for (i, s) in self.segs.iter().enumerate() {
            if !s.at.is_finite() || s.at < 0.0 || s.at > max_secs {
                return Err("segment `at` out of range (0..=2)");
            }
            if i > 0 && s.at < prev_at {
                return Err("segment `at` must be non-decreasing");
            }
            if !s.strength.is_finite() || !(0.0..=1.0).contains(&s.strength) {
                return Err("segment `strength` out of range (0..=1)");
            }
            if !s.sharp.is_finite() || !(0.0..=1.0).contains(&s.sharp) {
                return Err("segment `sharp` out of range (0..=1)");
            }
            if !s.dur.is_finite() {
                return Err("segment `dur` must be finite");
            }
            match s.kind {
                HapticSegKind::Tap => {
                    if s.dur != 0.0 {
                        return Err("`tap` segment `dur` must be 0");
                    }
                }
                HapticSegKind::Buzz => {
                    if s.dur < min_buzz || s.dur > max_buzz {
                        return Err("`buzz` segment `dur` out of range (0.01..=0.5)");
                    }
                }
            }
            if s.at + s.dur > max_secs {
                return Err("segment end (`at + dur`) exceeds 2 seconds");
            }
            prev_at = s.at;
        }
        Ok(())
    }
}

/// Asset slot reference in `ext_table` (`LANGUAGE.md §16.3`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AssetRef {
    pub kind: u8,
    pub hash: [u8; 32],
}

/// One sprite palette entry: a kit colour token, resolved per kit, or a fixed colour.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpriteInk {
    /// `KIT_TOKENS` index (a colour token, `< 14`).
    Kit(u8),
    /// `0xRRGGBBAA`, straight alpha (CANVAS-LIMITS G-3: colour literals and `zj.*`).
    Fixed(u32),
}

/// A program's own pixel art (`sprite NAME WxH [kit.*] { … }`, `L§9.4`) as
/// `MBC1` `ext_table` carries it; `pixels` holds one cell per pixel here.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SpriteDef {
    pub w: u8,
    pub h: u8,
    pub palette: Vec<SpriteInk>,
    /// Row-major, `w * h` cells: `0` transparent, `v` = `palette[v - 1]`.
    pub pixels: Vec<u8>,
}

impl SpriteDef {
    /// Bytes of the straight-alpha `RGBA8` image [`Self::write_rgba`] writes.
    pub fn rgba_len(&self) -> usize {
        usize::from(self.w) * usize::from(self.h) * 4
    }

    /// Resolves the sprite with `kit_colors` (`VmEnv::kit_colors`, `[0..=1]`) into straight-alpha
    /// sRGB `RGBA8`, row-major; transparent cells are `0,0,0,0`. The FFI (`mpl_vm_sprite`) and
    /// the reference raster both call this. `out.len()` must equal [`Self::rgba_len`].
    pub fn write_rgba(&self, kit_colors: &[[f64; 4]; 14], out: &mut [u8]) {
        assert_eq!(out.len(), self.rgba_len(), "sprite RGBA buffer size");
        for (px, &cell) in out.chunks_exact_mut(4).zip(&self.pixels) {
            let rgba = match cell {
                0 => [0; 4],
                v => match self.palette[usize::from(v - 1)] {
                    SpriteInk::Kit(k) => {
                        let [r, g, b, a] = kit_colors[usize::from(k)];
                        super::flicker::pack_rgba(r, g, b, a).to_be_bytes()
                    }
                    SpriteInk::Fixed(rgba) => rgba.to_be_bytes(),
                },
            };
            px.copy_from_slice(&rgba);
        }
    }

    /// The sprite's average colour over its whole box, straight alpha `0xRRGGBBAA` (alpha =
    /// coverage): what the flash limiter paints for a `SPRITE` op (`L§16.4a` step 1).
    pub fn mean_rgba(&self, kit_colors: &[[f64; 4]; 14]) -> u32 {
        let mut px = vec![0u8; self.rgba_len()];
        self.write_rgba(kit_colors, &mut px);
        let (mut sum, mut a_sum) = ([0u64; 3], 0u64);
        for p in px.chunks_exact(4) {
            let a = u64::from(p[3]);
            for (s, &c) in sum.iter_mut().zip(&p[..3]) {
                *s += u64::from(c) * a;
            }
            a_sum += a;
        }
        if a_sum == 0 {
            return 0;
        }
        let [r, g, b] = sum.map(|s| ((s + a_sum / 2) / a_sum) as u32);
        let a = ((a_sum + self.pixels.len() as u64 / 2) / self.pixels.len() as u64) as u32;
        (r << 24) | (g << 16) | (b << 8) | a
    }

    /// The record needs the wide palette encoding (a fixed colour in it).
    pub fn is_wide(&self) -> bool {
        self.palette.iter().any(|e| matches!(e, SpriteInk::Fixed(_)))
    }

    /// The `MBC1` bounds are the widest any host allows (CANVAS-LIMITS G-3); the
    /// checker holds each host to its own [`limits::sprite_caps`].
    fn validate(&self) -> bool {
        let side = 1..=limits::SPRITE_SIDE_WIDE;
        side.contains(&u16::from(self.w))
            && side.contains(&u16::from(self.h))
            && (1..=limits::SPRITE_COLORS_WIDE).contains(&self.palette.len())
            && self.palette.iter().all(|e| match *e {
                SpriteInk::Kit(k) => k < KIT_COLOR_TOKENS,
                SpriteInk::Fixed(_) => true,
            })
            && self.pixels.len() == usize::from(self.w) * usize::from(self.h)
            && self.pixels.iter().all(|&v| usize::from(v) <= self.palette.len())
    }
}

/// One entry in `MBC1` `ext_table.fx_table` (`<= 64` entries total).
#[derive(Clone, PartialEq, Debug)]
pub enum FxEntry {
    Synth(SynthPatch),
    Haptic(HapticPattern),
}

impl FxEntry {
    /// The record's `fx_table` tag byte.
    pub fn tag(&self) -> u8 {
        match self {
            FxEntry::Synth(p) if p.uses_v2() => FX_TAG_SYNTH2,
            FxEntry::Synth(_) => FX_TAG_SYNTH,
            FxEntry::Haptic(_) => FX_TAG_HAPTIC,
        }
    }
}

/// `ext_table` section (`LANGUAGE.md §16.3`) apart from its save part,
/// which `Module::save_meta` carries (`save_fields`, `save_schema_hash` and
/// the save record are written from it).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct ExtTable {
    pub timers: u8,
    pub assets: Vec<AssetRef>,
    pub fx_table: Vec<FxEntry>,
    /// Program sprites in declaration order (`draw.sprite` / sprite particles index them).
    pub sprites: Vec<SpriteDef>,
}

impl ExtTable {
    pub fn is_empty(&self) -> bool {
        self.timers == 0 && self.assets.is_empty() && self.fx_table.is_empty() && self.sprites.is_empty()
    }
}

/// Appends the `ext_table` section to `out`; omitted when there is neither an
/// extension nor a `save` declaration.
pub fn encode_ext(ext: &ExtTable, save: Option<&SaveMeta>, out: &mut Vec<u8>) {
    if ext.is_empty() && save.is_none() {
        return;
    }
    let assets_n = u8::try_from(ext.assets.len()).expect("MBC1 ext_table: assets > u8");
    let fx_n = u16::try_from(ext.fx_table.len()).expect("MBC1 ext_table: fx_table > u16");
    out.push(ext.timers);
    out.push(assets_n);
    out.extend_from_slice(&fx_n.to_le_bytes());
    out.extend_from_slice(&save.map_or(0, |m| m.save_fields).to_le_bytes());
    out.push(u8::try_from(ext.sprites.len()).expect("MBC1 ext_table: sprites > u8"));
    out.push(0);
    for a in &ext.assets {
        out.push(a.kind);
        out.extend_from_slice(&a.hash);
        out.extend_from_slice(&[0u8; 3]);
    }
    for entry in &ext.fx_table {
        match entry {
            FxEntry::Synth(p) if p.uses_v2() => {
                out.extend_from_slice(&[FX_TAG_SYNTH2, p.wave as u8, p.filter as u8, 0]);
                for v in p.values_v2() {
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
            FxEntry::Synth(p) => {
                out.extend_from_slice(&[FX_TAG_SYNTH, p.wave as u8, 0, 0]);
                for v in p.values() {
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
            FxEntry::Haptic(pat) => {
                let seg_n = u8::try_from(pat.segs.len()).expect("MBC1 fx_table: segs > u8");
                out.push(FX_TAG_HAPTIC);
                out.push(seg_n);
                out.extend_from_slice(&0u16.to_le_bytes());
                for s in &pat.segs {
                    out.extend_from_slice(&s.at.to_le_bytes());
                    out.push(s.kind as u8);
                    out.extend_from_slice(&[0u8; 3]);
                    out.extend_from_slice(&s.strength.to_le_bytes());
                    out.extend_from_slice(&s.sharp.to_le_bytes());
                    out.extend_from_slice(&s.dur.to_le_bytes());
                }
            }
        }
    }
    for sp in &ext.sprites {
        let wide = sp.is_wide();
        out.extend_from_slice(&[sp.w, sp.h, sp.palette.len() as u8, if wide { SPRITE_FLAG_WIDE } else { 0 }]);
        for e in &sp.palette {
            match (*e, wide) {
                (SpriteInk::Kit(k), false) => out.push(k),
                (SpriteInk::Kit(k), true) => out.extend_from_slice(&[0, k, 0, 0, 0, 0, 0, 0]),
                (SpriteInk::Fixed(rgba), _) => {
                    out.extend_from_slice(&[1, 0, 0, 0]);
                    out.extend_from_slice(&rgba.to_le_bytes());
                }
            }
        }
        for pair in sp.pixels.chunks(2) {
            out.push((pair[0] << 4) | pair.get(1).copied().unwrap_or(0));
        }
    }
    match save {
        Some(meta) => {
            out.extend_from_slice(&meta.schema_hash);
            encode_save_record(meta, out);
        }
        None => out.extend_from_slice(&[0u8; 32]),
    }
}

/// Decodes and validates an untrusted `ext_table` slice starting at file offset
/// `base`; the save part is present iff `save_fields > 0` and has one default
/// and domain per `save_slots` cell.
pub fn decode_ext(tail: &[u8], base: usize, save_slots: u16) -> Result<(ExtTable, Option<SaveMeta>), MbcError> {
    let err = |off: usize| MbcError::ExtTable { at: base + off };
    if tail.len() < EXT_HEADER_BYTES + 32 {
        return Err(err(0));
    }
    let timers = tail[0];
    let assets_n = tail[1];
    let fx_n = u16::from_le_bytes([tail[2], tail[3]]);
    let save_fields = u16::from_le_bytes([tail[4], tail[5]]);
    let sprites_n = tail[6];
    if tail[7] != 0
        || usize::from(sprites_n) > limits::SPRITES_WIDE
        || timers > MAX_TIMERS
        || assets_n > MAX_ASSETS
        || usize::from(fx_n) > limits::FX_TABLE_MAX
        || usize::from(save_fields) > limits::SAVE_FIELDS
    {
        return Err(err(0));
    }

    let mut at = EXT_HEADER_BYTES;
    let mut assets = Vec::with_capacity(usize::from(assets_n));
    for _ in 0..assets_n {
        let rec = tail.get(at..at + ASSET_REF_BYTES).ok_or(err(at))?;
        let kind = rec[0];
        if kind > 1 || rec[33..36] != [0, 0, 0] {
            return Err(err(at));
        }
        let mut hash = [0u8; 32];
        hash.copy_from_slice(&rec[1..33]);
        let asset = AssetRef { kind, hash };
        // The host resolves slots from these records (`mpl_vm_image_refs`), so a
        // malformed built-in name is rejected here, once.
        if crate::host::ImageId::from_asset_ref(&asset).is_none() {
            return Err(err(at));
        }
        assets.push(asset);
        at += ASSET_REF_BYTES;
    }

    let mut fx_table = Vec::with_capacity(usize::from(fx_n));
    for _ in 0..fx_n {
        let tag = *tail.get(at).ok_or(err(at))?;
        match tag {
            FX_TAG_SYNTH => {
                let rec = tail.get(at..at + 4 + 8 * SYNTH_VALUES).ok_or(err(at))?;
                let wave = SynthWave::from_byte(rec[1]).ok_or(err(at + 1))?;
                if rec[2] != 0 || rec[3] != 0 {
                    return Err(err(at + 2));
                }
                let values = std::array::from_fn(|i| {
                    f64::from_le_bytes(std::array::from_fn(|b| rec[4 + 8 * i + b]))
                });
                let patch = SynthPatch::from_values(wave, values);
                if patch.validate().is_err() {
                    return Err(err(at));
                }
                at += rec.len();
                fx_table.push(FxEntry::Synth(patch));
            }
            FX_TAG_SYNTH2 => {
                let rec = tail.get(at..at + 4 + 8 * SYNTH2_VALUES).ok_or(err(at))?;
                let wave = SynthWave::from_byte(rec[1]).ok_or(err(at + 1))?;
                let filter = SynthFilter::from_byte(rec[2]).ok_or(err(at + 2))?;
                if rec[3] != 0 {
                    return Err(err(at + 3));
                }
                let values = std::array::from_fn(|i| f64::from_le_bytes(std::array::from_fn(|b| rec[4 + 8 * i + b])));
                let patch = SynthPatch::from_values_v2(wave, filter, values);
                // A tag 2 record that uses no G-7 field has a canonical tag 0 spelling; accepting
                // both would give one patch two encodings.
                if patch.validate().is_err() || !patch.uses_v2() {
                    return Err(err(at));
                }
                at += rec.len();
                fx_table.push(FxEntry::Synth(patch));
            }
            FX_TAG_HAPTIC => {
                let hdr = tail.get(at..at + 4).ok_or(err(at))?;
                let seg_n = hdr[1];
                if hdr[2] != 0 || hdr[3] != 0 || seg_n == 0 || u32::from(seg_n) > limits::HAPTIC_PATTERN_SEGS {
                    return Err(err(at));
                }
                at += 4;
                let mut segs = Vec::with_capacity(usize::from(seg_n));
                for _ in 0..seg_n {
                    let s = tail.get(at..at + HAPTIC_SEG_BYTES).ok_or(err(at))?;
                    let at_s = f32::from_le_bytes([s[0], s[1], s[2], s[3]]);
                    let kind = HapticSegKind::from_byte(s[4]).ok_or(err(at + 4))?;
                    if s[5..8] != [0, 0, 0] {
                        return Err(err(at + 5));
                    }
                    let strength = f32::from_le_bytes([s[8], s[9], s[10], s[11]]);
                    let sharp = f32::from_le_bytes([s[12], s[13], s[14], s[15]]);
                    let dur = f32::from_le_bytes([s[16], s[17], s[18], s[19]]);
                    segs.push(HapticSeg { at: at_s, kind, strength, sharp, dur });
                    at += HAPTIC_SEG_BYTES;
                }
                let pat = HapticPattern { segs };
                if pat.validate().is_err() {
                    return Err(err(at));
                }
                fx_table.push(FxEntry::Haptic(pat));
            }
            _ => return Err(err(at)),
        }
    }

    let mut sprites = Vec::with_capacity(usize::from(sprites_n));
    for _ in 0..sprites_n {
        let (sprite, end) = decode_sprite(tail, at).ok_or(err(at))?;
        sprites.push(sprite);
        at = end;
    }

    let hash_bytes = tail.get(at..at + 32).ok_or(err(at))?;
    let mut save_schema_hash = [0u8; 32];
    save_schema_hash.copy_from_slice(hash_bytes);
    at += 32;
    let save = if save_fields > 0 {
        let (meta, end) = decode_save_record(tail, at, base, save_slots, save_fields, save_schema_hash)?;
        at = end;
        Some(meta)
    } else if save_schema_hash != [0; 32] {
        return Err(err(at - 32));
    } else {
        None
    };
    if at != tail.len() {
        return Err(err(at));
    }

    let ext = ExtTable { timers, assets, fx_table, sprites };
    if ext.is_empty() && save.is_none() {
        return Err(err(0));
    }
    Ok((ext, save))
}

/// One sprite record at `tail[at..]` and the offset after it; `None` when it is
/// truncated or breaks a `L§9.4` bound (side, colours, kit index, cell value, pad).
fn decode_sprite(tail: &[u8], at: usize) -> Option<(SpriteDef, usize)> {
    let hdr = tail.get(at..at + SPRITE_HEADER_BYTES)?;
    let (w, h, colors) = (hdr[0], hdr[1], usize::from(hdr[2]));
    let pal_at = at + SPRITE_HEADER_BYTES;
    let (palette, px_at) = match hdr[3] {
        0 => {
            let raw = tail.get(pal_at..pal_at + colors)?;
            (raw.iter().map(|&k| SpriteInk::Kit(k)).collect::<Vec<_>>(), pal_at + colors)
        }
        SPRITE_FLAG_WIDE => {
            let raw = tail.get(pal_at..pal_at + colors * SPRITE_WIDE_ENTRY_BYTES)?;
            let palette = raw
                .chunks_exact(SPRITE_WIDE_ENTRY_BYTES)
                .map(|e| {
                    let rgba = u32::from_le_bytes([e[4], e[5], e[6], e[7]]);
                    match (e[0], e[1], e[2], e[3]) {
                        (0, k, 0, 0) if rgba == 0 => Some(SpriteInk::Kit(k)),
                        (1, 0, 0, 0) => Some(SpriteInk::Fixed(rgba)),
                        _ => None,
                    }
                })
                .collect::<Option<Vec<_>>>()?;
            // One canonical encoding: a palette of kit colours only is never wide.
            if !palette.iter().any(|e| matches!(e, SpriteInk::Fixed(_))) {
                return None;
            }
            (palette, pal_at + raw.len())
        }
        _ => return None,
    };
    let cells = usize::from(w) * usize::from(h);
    let packed = tail.get(px_at..px_at + cells.div_ceil(2))?;
    if cells % 2 == 1 && packed[cells / 2] & 0x0F != 0 {
        return None;
    }
    let pixels = (0..cells).map(|i| (packed[i / 2] >> (4 * (1 - i % 2))) & 0x0F).collect();
    let sprite = SpriteDef { w, h, palette, pixels };
    sprite.validate().then_some((sprite, px_at + packed.len()))
}
