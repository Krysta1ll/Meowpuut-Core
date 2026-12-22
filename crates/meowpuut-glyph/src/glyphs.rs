//! The type the picture is set in, as 1-bit bitmaps on the pixel font's own grid (字景 on the PC).
//!
//! 俐方體 11 號 (Cubic 11) draws its characters 11 pixels square on an em of 12 (1200 units, 100 a
//! pixel), so it is set at 12 pixels or a whole multiple of 12, never at 11 (which drops a row: 字
//! loses its dot). The table holds every character the model can emit at that native size, once;
//! a renderer enlarges a bit to a `j × k` block of device pixels (nearest neighbour, which is exact
//! for a pixel font). No system font is ever asked: the table travels inside the binary
//! ([`GlyphTable::builtin`]), so the Windows TSF DLL inside a game and the macOS input method draw
//! the same pixels.
//!
//! Where the glyphs come from (`examples/bake_glyphs.rs` writes `assets/glyphs-cubic11.bin`):
//!
//! * [`Face::Cubic11`] first, for every character it has;
//! * [`Face::FusionPixel12`] (Fusion Pixel 12px proportional, zh_hant) for what Cubic 11 lacks
//!   (the pinyin vowels with macron and caron, `ㅁ`, `丨`, `◦`, the shade blocks, `�`), set one
//!   pixel lower so that both faces share a baseline and a height, as the iOS keyboard does;
//! * [`Face::Supplement`]: eight characters neither face has (`ǀ ∕ ∖ ∗ ≈ ✦ ✧ ㇏`), and `〱` (which
//!   Fusion Pixel draws two ems tall, for vertical text), drawn by hand on Cubic 11's grid in the
//!   bake tool.
//!
//! Both fonts are under the SIL Open Font License 1.1; the texts are next to the table in `assets/`.
//!
//! # Format (version 1, little endian)
//!
//! Made to be read in place (from `include_bytes!` or a mapped file): a fixed header, a fixed-size
//! index sorted by code point (binary search, no allocation, no alignment needed), then the bits.
//!
//! | offset | size | field |
//! | --- | --- | --- |
//! | 0 | 4 | magic `MPGT` |
//! | 4 | 2 | version (1) |
//! | 6 | 2 | header size (32) |
//! | 8 | 4 | glyph count `n` |
//! | 12 | 1 | em, in pixels (12) |
//! | 13 | 1 | body width (11): the box a full-width character fills |
//! | 14 | 1 | body height (11) |
//! | 15 | 1 | body top: rows of the body above the baseline (9) |
//! | 16 | 4 | size of the bits section in bytes |
//! | 20 | 4 | FNV-1a (32 bit) of the header's first 20 bytes, then of everything after the header |
//! | 24 | 8 | reserved (0) |
//! | 32 | 16 `n` | index |
//! | 32 + 16 `n` | | bits |
//!
//! An index entry is the code point (u32), the offset of its bits in the bits section (u32), the
//! face (u8), the advance in pixels (u8), the left of the ink from the pen (i8), the top of the ink
//! above the baseline (i8), the ink's width and height (u8 each, at most [`MAX_SIDE`]) and two
//! reserved bytes. A glyph's bits are its ink box, row by row from the top, most significant bit
//! first, `w × h` bits padded to a whole byte. [`GlyphTable::parse`] checks all of it once
//! (sizes, the checksum, the order, every offset), so a short, long or damaged file is an error and
//! never a panic.

use std::fmt;
use std::sync::OnceLock;

/// The table baked from Cubic 11 (and Fusion Pixel 12 for what it lacks).
pub static BUILTIN: &[u8] = include_bytes!("../assets/glyphs-cubic11.bin");

pub const MAGIC: [u8; 4] = *b"MPGT";
pub const VERSION: u16 = 1;
pub const HEADER: usize = 32;
pub const ENTRY: usize = 16;
/// The largest width or height of a glyph's ink, in pixels.
pub const MAX_SIDE: u8 = 32;

/// Which font a glyph was cut from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Face {
    /// 俐方體 11 號, ACh-K/Cubic-11 (OFL 1.1).
    Cubic11,
    /// Fusion Pixel 12px proportional zh_hant, TakWolf/fusion-pixel-font 2026.11.10 (OFL 1.1).
    FusionPixel12,
    /// Drawn by hand on Cubic 11's grid, for the few characters neither font has.
    Supplement,
    /// A face this version does not know (a later table).
    Other(u8),
}

impl Face {
    #[must_use]
    pub fn from_byte(b: u8) -> Self {
        match b {
            0 => Self::Cubic11,
            1 => Self::FusionPixel12,
            2 => Self::Supplement,
            n => Self::Other(n),
        }
    }

    #[must_use]
    pub fn to_byte(self) -> u8 {
        match self {
            Self::Cubic11 => 0,
            Self::FusionPixel12 => 1,
            Self::Supplement => 2,
            Self::Other(n) => n,
        }
    }
}

/// The grid every glyph of a table is drawn on, in pixels at the native size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metrics {
    /// The size the font is set at (12): one pixel of it is one bit.
    pub em: u8,
    /// The box a full-width character fills (11 × 11), which is centred on the point it is drawn at.
    pub body_w: u8,
    pub body_h: u8,
    /// How many rows of that box stand above the baseline (9).
    pub body_top: u8,
}

impl Metrics {
    /// Cubic 11's grid.
    pub const CUBIC11: Metrics = Metrics { em: 12, body_w: 11, body_h: 11, body_top: 9 };
}

/// Why a table was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableError {
    TooShort,
    Magic,
    Version(u16),
    Header,
    Size,
    Checksum,
    /// Entry `n`: its code point is not a character, or not above the one before.
    Order(usize),
    /// Entry `n`: its box is too large, or its bits run past the end.
    Glyph(usize),
}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort => write!(f, "shorter than its header"),
            Self::Magic => write!(f, "not a glyph table"),
            Self::Version(v) => write!(f, "version {v} is not known"),
            Self::Header => write!(f, "bad header"),
            Self::Size => write!(f, "sizes do not add up"),
            Self::Checksum => write!(f, "checksum does not match"),
            Self::Order(n) => write!(f, "entry {n} is out of order or not a character"),
            Self::Glyph(n) => write!(f, "entry {n} has a bad box or offset"),
        }
    }
}

impl std::error::Error for TableError {}

/// One glyph, borrowed from its table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyph<'a> {
    pub ch: char,
    pub face: Face,
    /// How far the pen moves, in pixels: a glyph is centred on its advance.
    pub advance: u8,
    /// The left of the ink, from the pen.
    pub x0: i8,
    /// The top of the ink, above the baseline.
    pub y0: i8,
    pub w: u8,
    pub h: u8,
    bits: &'a [u8],
}

impl Glyph<'_> {
    /// Whether the pixel at (`col`, `row`) of the ink box (from its top-left) is set.
    #[must_use]
    pub fn bit(&self, col: u32, row: u32) -> bool {
        if col >= u32::from(self.w) || row >= u32::from(self.h) {
            return false;
        }
        let i = (row * u32::from(self.w) + col) as usize;
        self.bits.get(i / 8).is_some_and(|b| b & (0x80 >> (i % 8)) != 0)
    }

    /// How many pixels are set.
    #[must_use]
    pub fn ink(&self) -> u32 {
        let mut n = 0;
        for row in 0..u32::from(self.h) {
            for col in 0..u32::from(self.w) {
                n += u32::from(self.bit(col, row));
            }
        }
        n
    }

    /// The glyph as text, `#` for a set pixel (for tests and the bake tool's report).
    #[must_use]
    pub fn art(&self) -> Vec<String> {
        (0..u32::from(self.h)).map(|r| (0..u32::from(self.w)).map(|c| if self.bit(c, r) { '#' } else { '.' }).collect()).collect()
    }
}

/// A glyph table, read in place.
#[derive(Clone, Copy, Debug)]
pub struct GlyphTable<'a> {
    pub metrics: Metrics,
    index: &'a [u8],
    bits: &'a [u8],
}

fn u16_at(d: &[u8], at: usize) -> u16 {
    d.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

fn u32_at(d: &[u8], at: usize) -> u32 {
    d.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// FNV-1a, 32 bit, of `parts` one after another.
#[must_use]
pub fn fnv1a(parts: &[&[u8]]) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for part in parts {
        for &b in *part {
            h ^= u32::from(b);
            h = h.wrapping_mul(0x0100_0193);
        }
    }
    h
}

fn bytes_for(w: u8, h: u8) -> usize {
    (usize::from(w) * usize::from(h)).div_ceil(8)
}

impl<'a> GlyphTable<'a> {
    /// Reads and checks a table. Nothing in `data` can make it panic.
    pub fn parse(data: &'a [u8]) -> Result<Self, TableError> {
        if data.len() < HEADER {
            return Err(TableError::TooShort);
        }
        if data[..4] != MAGIC {
            return Err(TableError::Magic);
        }
        let version = u16_at(data, 4);
        if version != VERSION {
            return Err(TableError::Version(version));
        }
        let header = usize::from(u16_at(data, 6));
        let n = u32_at(data, 8) as usize;
        let metrics = Metrics { em: data[12], body_w: data[13], body_h: data[14], body_top: data[15] };
        if header < HEADER || header > data.len() || metrics.em == 0 || metrics.body_w == 0 || metrics.body_h == 0 || metrics.body_top > metrics.body_h {
            return Err(TableError::Header);
        }
        let bits_len = u32_at(data, 16) as usize;
        let index_len = n.checked_mul(ENTRY).ok_or(TableError::Size)?;
        let total = header.checked_add(index_len).and_then(|v| v.checked_add(bits_len)).ok_or(TableError::Size)?;
        if total != data.len() {
            return Err(TableError::Size);
        }
        if fnv1a(&[&data[..20], &data[header..]]) != u32_at(data, 20) {
            return Err(TableError::Checksum);
        }
        let index = &data[header..header + index_len];
        let bits = &data[header + index_len..];
        let mut last: Option<u32> = None;
        for i in 0..n {
            let e = &index[i * ENTRY..(i + 1) * ENTRY];
            let cp = u32_at(e, 0);
            if char::from_u32(cp).is_none() || last.is_some_and(|l| cp <= l) {
                return Err(TableError::Order(i));
            }
            last = Some(cp);
            let (w, h) = (e[12], e[13]);
            let at = u32_at(e, 4) as usize;
            if w > MAX_SIDE || h > MAX_SIDE || at.checked_add(bytes_for(w, h)).is_none_or(|end| end > bits.len()) {
                return Err(TableError::Glyph(i));
            }
        }
        Ok(Self { metrics, index, bits })
    }

    /// The table this crate carries. Should it ever fail its checks (it is tested not to), an empty table:
    /// the picture is then drawn without type rather than not at all.
    ///
    /// Checked once per process: the reference rasteriser asks for it for every character it stamps.
    #[must_use]
    pub fn builtin() -> GlyphTable<'static> {
        static TABLE: OnceLock<GlyphTable<'static>> = OnceLock::new();
        *TABLE.get_or_init(|| {
            GlyphTable::parse(BUILTIN).unwrap_or(GlyphTable { metrics: Metrics::CUBIC11, index: &[], bits: &[] })
        })
    }

    /// How many glyphs there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.index.len() / ENTRY
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    fn entry(&self, i: usize) -> Option<Glyph<'a>> {
        let e = self.index.get(i * ENTRY..(i + 1) * ENTRY)?;
        let ch = char::from_u32(u32_at(e, 0))?;
        let (w, h) = (e[12], e[13]);
        let at = u32_at(e, 4) as usize;
        let bits = self.bits.get(at..at.checked_add(bytes_for(w, h))?)?;
        Some(Glyph { ch, face: Face::from_byte(e[8]), advance: e[9], x0: e[10] as i8, y0: e[11] as i8, w, h, bits })
    }

    /// The glyph for `ch`, if the table has it.
    #[must_use]
    pub fn get(&self, ch: char) -> Option<Glyph<'a>> {
        let want = u32::from(ch);
        let (mut lo, mut hi) = (0usize, self.len());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let cp = u32_at(self.index, mid * ENTRY);
            if cp < want {
                lo = mid + 1;
            } else if cp > want {
                hi = mid;
            } else {
                return self.entry(mid);
            }
        }
        None
    }

    /// Whether the table has `ch` (for [`crate::Pools::with_fonts`]).
    #[must_use]
    pub fn has(&self, ch: char) -> bool {
        self.get(ch).is_some()
    }

    /// Every glyph, in code point order.
    pub fn iter(&self) -> impl Iterator<Item = Glyph<'a>> + '_ {
        (0..self.len()).filter_map(|i| self.entry(i))
    }
}

/// A glyph to be written into a table (the bake tool's side).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedGlyph {
    pub ch: char,
    pub face: Face,
    pub advance: u8,
    pub x0: i8,
    pub y0: i8,
    pub w: u8,
    pub h: u8,
    /// `w × h` pixels, row by row from the top.
    pub pixels: Vec<bool>,
}

/// Writes a table. Glyphs are sorted and the first of each character kept; a box larger than
/// [`MAX_SIDE`] is cut to it.
#[must_use]
pub fn encode(metrics: Metrics, glyphs: &[OwnedGlyph]) -> Vec<u8> {
    let mut sorted: Vec<&OwnedGlyph> = glyphs.iter().collect();
    sorted.sort_by_key(|g| g.ch);
    sorted.dedup_by_key(|g| g.ch);
    let mut index = Vec::with_capacity(sorted.len() * ENTRY);
    let mut bits: Vec<u8> = Vec::new();
    for g in &sorted {
        let (w, h) = (g.w.min(MAX_SIDE), g.h.min(MAX_SIDE));
        index.extend_from_slice(&u32::from(g.ch).to_le_bytes());
        index.extend_from_slice(&(bits.len() as u32).to_le_bytes());
        index.extend_from_slice(&[g.face.to_byte(), g.advance, g.x0 as u8, g.y0 as u8, w, h, 0, 0]);
        let mut packed = vec![0u8; bytes_for(w, h)];
        for r in 0..usize::from(h) {
            for c in 0..usize::from(w) {
                if g.pixels.get(r * usize::from(g.w) + c).copied().unwrap_or(false) {
                    let i = r * usize::from(w) + c;
                    packed[i / 8] |= 0x80 >> (i % 8);
                }
            }
        }
        bits.extend_from_slice(&packed);
    }
    let mut out = Vec::with_capacity(HEADER + index.len() + bits.len());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&(HEADER as u16).to_le_bytes());
    out.extend_from_slice(&(sorted.len() as u32).to_le_bytes());
    out.extend_from_slice(&[metrics.em, metrics.body_w, metrics.body_h, metrics.body_top]);
    out.extend_from_slice(&(bits.len() as u32).to_le_bytes());
    let mut body = index;
    body.extend_from_slice(&bits);
    let sum = fnv1a(&[&out, &body]);
    out.extend_from_slice(&sum.to_le_bytes());
    out.extend_from_slice(&[0; 8]);
    out.extend_from_slice(&body);
    out
}

/// Characters the model draws that are written as literals in its code (the air, the smoke, the
/// firework, the cats' dust), not held in a pool or a place.
pub const LITERALS: &str = "へー・。◦○◯〇●｜＊゜゛☆˙､,";

/// What a key echoes into the type (`Engine::key`'s letter) and the name of the place on the bar
/// (`— 山野 —`, `字景`): ASCII, Bopomofo and its tones.
fn keys_and_banner() -> impl Iterator<Item = char> {
    ('!'..='~').chain('\u{3105}'..='\u{3129}').chain("ˊˇˋ˙字景—".chars())
}

/// Every character the model can emit, sorted: the pools (both ways of decision 11), their verses,
/// the glitch's mojibake, the places' names, signs and falling glyphs, the literals of the air,
/// what the keys echo, and the companion's pages' own words ([`crate::page::TEXT`]). The bake tool
/// bakes exactly this; a test holds the drawn frames to it.
#[must_use]
pub fn repertoire() -> Vec<char> {
    use crate::pools::{Pools, LINES, ORDER};
    use crate::scenes::{ALL, HK, SIGNS};
    let mut all: Vec<char> = Vec::new();
    for (_, text) in ORDER.iter().chain(LINES) {
        all.extend(text.chars());
    }
    all.extend(Pools::default().moji());
    for s in &ALL {
        all.extend(s.name.chars());
        if let Some(f) = s.sky.fall {
            all.extend(f.glyphs.chars());
        }
        for l in s.front.iter().chain(s.back) {
            for sign in l.signs.unwrap_or(&[]) {
                all.extend(sign.chars());
            }
        }
    }
    for sign in HK.iter().chain(SIGNS) {
        all.extend(sign.chars());
    }
    all.extend(LITERALS.chars());
    all.extend(crate::page::TEXT.chars());
    all.extend(keys_and_banner());
    all.retain(|c| !c.is_whitespace() && !c.is_control());
    all.sort_unstable();
    all.dedup();
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let g = |ch, w: u8, h: u8| OwnedGlyph { ch, face: Face::Cubic11, advance: 13, x0: 1, y0: 9, w, h, pixels: (0..usize::from(w) * usize::from(h)).map(|i| i % 3 == 0).collect() };
        encode(Metrics::CUBIC11, &[g('字', 11, 11), g('a', 5, 6), g('ー', 9, 2), g('a', 1, 1)])
    }

    #[test]
    fn a_table_reads_back_what_was_written() {
        let data = sample();
        let t = GlyphTable::parse(&data).expect("valid");
        assert_eq!(t.len(), 3, "sorted, one of each");
        assert_eq!(t.metrics, Metrics::CUBIC11);
        let g = t.get('字').expect("present");
        assert_eq!((g.w, g.h, g.advance, g.x0, g.y0), (11, 11, 13, 1, 9));
        assert!(g.bit(0, 0) && !g.bit(1, 0) && g.bit(3, 0));
        assert!(!g.bit(11, 0) && !g.bit(0, 11), "outside the box is empty");
        assert_eq!(t.get('a').map(|g| (g.w, g.h)), Some((5, 6)), "the first of a character is kept");
        assert!(t.get('b').is_none());
        assert_eq!(t.iter().map(|g| g.ch).collect::<String>(), "aー字");
    }

    #[test]
    fn no_damage_makes_it_panic_and_most_is_refused() {
        let data = sample();
        for len in 0..data.len() {
            assert!(GlyphTable::parse(&data[..len]).is_err(), "truncated to {len}");
        }
        let mut longer = data.clone();
        longer.push(0);
        assert_eq!(GlyphTable::parse(&longer).err(), Some(TableError::Size));
        for at in 0..data.len() {
            for flip in [0x01u8, 0x80, 0xFF] {
                let mut bad = data.clone();
                bad[at] ^= flip;
                // a flip in the reserved bytes is harmless; anywhere else the table is refused
                let refused = GlyphTable::parse(&bad).is_err();
                assert!(refused || (24..32).contains(&at), "flip {flip:#x} at {at} was accepted");
            }
        }
    }

    #[test]
    fn the_builtin_table_is_valid_and_holds_the_repertoire() {
        let t = GlyphTable::parse(BUILTIN).expect("the committed table is valid");
        assert_eq!(t.metrics, Metrics::CUBIC11);
        assert_eq!(GlyphTable::builtin().len(), t.len());
        let missing: String = repertoire().into_iter().filter(|&c| !t.has(c)).collect();
        assert!(missing.is_empty(), "missing from assets/glyphs-cubic11.bin (run examples/bake_glyphs.rs): {missing}");
    }
}
