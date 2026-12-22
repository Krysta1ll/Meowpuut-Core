//! Outline fonts for the reference raster's `TEXT` op: the faces iOS draws key legends and
//! candidates with (SF Pro, SF Pro Rounded, SF Mono; for codepoints they lack, the zh-Hant system
//! cascade of [`system_text::cascade_face`]), read from the Mac at golden time so goldens are
//! comparable with device captures. Never bundled into an app.
//!
//! The cascade's CJK face, `.PingFangUITextTC`, keeps its outlines in Apple's `hvgl` table, which
//! ttf-parser cannot read: this raster draws those codepoints with the downloadable PingFang TC cut
//! (about 5 % larger, slightly heavier) on UIKit's line box. Device replayers draw the real cascade
//! face (SPEC §5); the reference raster is not the pixel standard (DECISIONS #17).

use std::path::{Path, PathBuf};

use ttf_parser::{name_id, Face, OutlineBuilder, Tag};

use crate::system_text::{self, CascadeFace};

const SF: &str = "/System/Library/Fonts/SFNS.ttf";
const SF_ROUNDED: &str = "/System/Library/Fonts/SFNSRounded.ttf";
const SF_MONO: &str = "/System/Library/Fonts/SFNSMono.ttf";
/// iOS `.serif` design (`TEXT.family` 2).
const NEW_YORK: &str = "/System/Library/Fonts/NewYork.ttf";
/// PingFang ships as a downloadable font asset; its folder name is a content hash.
const ASSET_ROOT: &str = "/System/Library/AssetsV2";
const HELVETICA_NEUE: &str = "/System/Library/Fonts/HelveticaNeue.ttc";

/// `TEXT.weight` (0 light, 1 regular, 2 medium, 3 semibold, 4 bold) -> the SF `wght` axis and the cascade faces
/// (CoreText picks Helvetica Neue Medium for a semibold U+02C9).
const WGHT: [f32; 5] = [300.0, 400.0, 510.0, 590.0, 700.0];
const PINGFANG_TC: [&str; 4] = ["PingFangTC-Light", "PingFangTC-Regular", "PingFangTC-Medium", "PingFangTC-Semibold"];
const HELVETICA: [&str; 4] = ["HelveticaNeue-Light", "HelveticaNeue", "HelveticaNeue-Medium", "HelveticaNeue-Medium"];

pub struct RefFonts {
    sf: Vec<u8>,
    rounded: Vec<u8>,
    mono: Vec<u8>,
    serif: Vec<u8>,
    pingfang: Vec<u8>,
    pingfang_tc: [u32; 4],
    helvetica: Vec<u8>,
    helvetica_faces: [u32; 4],
}

/// One positioned glyph outline in device pixels.
pub struct PlacedGlyph {
    pub lines: Vec<((f32, f32), (f32, f32))>,
}

fn find_pingfang() -> Result<PathBuf, String> {
    let root = Path::new(ASSET_ROOT);
    let dirs = std::fs::read_dir(root).map_err(|e| format!("{ASSET_ROOT}: {e}"))?;
    for family in dirs.flatten().filter(|d| d.file_name().to_string_lossy().starts_with("com_apple_MobileAsset_Font")) {
        let Ok(assets) = std::fs::read_dir(family.path()) else { continue };
        for asset in assets.flatten() {
            let candidate = asset.path().join("AssetData/PingFang.ttc");
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err(format!("PingFang.ttc not found under {ASSET_ROOT}/com_apple_MobileAsset_Font*"))
}

/// PostScript names are ASCII by spec; Helvetica Neue stores them only as Mac Roman records.
fn postscript_name(face: &Face<'_>) -> Option<String> {
    let mut records = face.names().into_iter().filter(|n| n.name_id == name_id::POST_SCRIPT_NAME);
    records.find_map(|n| if n.is_unicode() { n.to_string() } else { n.name.is_ascii().then(|| String::from_utf8_lossy(n.name).into_owned()) })
}

/// The collection index of the face whose PostScript name is `wanted`.
fn collection_index(path: &str, data: &[u8], wanted: &str) -> Result<u32, String> {
    let count = ttf_parser::fonts_in_collection(data).ok_or_else(|| format!("{path} is not a font collection"))?;
    for index in 0..count {
        let face = Face::parse(data, index).map_err(|e| format!("{path} face {index}: {e}"))?;
        if postscript_name(&face).as_deref() == Some(wanted) {
            return Ok(index);
        }
    }
    Err(format!("{path} has no `{wanted}` face"))
}

impl RefFonts {
    /// Loads the iOS system faces from this Mac.
    pub fn load_macos() -> Result<Self, String> {
        let read = |p: &str| std::fs::read(p).map_err(|e| format!("{p}: {e}"));
        let pingfang_path = find_pingfang()?;
        let pingfang_name = pingfang_path.display().to_string();
        let pingfang = read(&pingfang_name)?;
        let helvetica = read(HELVETICA_NEUE)?;
        let (mut pingfang_tc, mut helvetica_faces) = ([0u32; 4], [0u32; 4]);
        for slot in 0..4 {
            pingfang_tc[slot] = collection_index(&pingfang_name, &pingfang, PINGFANG_TC[slot])?;
            helvetica_faces[slot] = collection_index(HELVETICA_NEUE, &helvetica, HELVETICA[slot])?;
        }
        Ok(Self { sf: read(SF)?, rounded: read(SF_ROUNDED)?, mono: read(SF_MONO)?, serif: read(NEW_YORK)?, pingfang, pingfang_tc, helvetica, helvetica_faces })
    }

    /// The primary face for a `TEXT.family` (0 system, 1 rounded, 2 serif = New York, 3 mono),
    /// at the `wght` of `weight` and the optical size of `size` (UIKit picks Text/Display by size).
    fn primary(&self, family: u8, weight: u8, size: f32) -> Face<'_> {
        let data = match family {
            1 => &self.rounded,
            2 => &self.serif,
            3 => &self.mono,
            _ => &self.sf,
        };
        let mut face = Face::parse(data, 0).expect("system font parsed at load");
        face.set_variation(Tag::from_bytes(b"wght"), WGHT[usize::from(weight.min(4))]);
        face.set_variation(Tag::from_bytes(b"opsz"), size);
        face
    }

    /// The cascade face for a codepoint the primary face of `family` lacks.
    fn cascade(&self, family: u8, weight: u8, ch: char) -> Face<'_> {
        let w = usize::from(weight.min(3));
        match system_text::cascade_face(family, ch) {
            CascadeFace::HelveticaNeue => Face::parse(&self.helvetica, self.helvetica_faces[w]).expect("Helvetica Neue parsed at load"),
            CascadeFace::SfPro | CascadeFace::PingFangUi => Face::parse(&self.pingfang, self.pingfang_tc[w]).expect("PingFang TC parsed at load"),
        }
    }

    /// The face that draws `ch`: the family's face, else the system cascade's.
    fn face_for(&self, family: u8, weight: u8, size: f32, ch: char) -> Option<Face<'_>> {
        let primary = self.primary(family, weight, size);
        if primary.glyph_index(ch).is_some() {
            return Some(primary);
        }
        let fallback = self.cascade(family, weight, ch);
        fallback.glyph_index(ch).is_some().then_some(fallback)
    }

    /// Advance width of `s` in points at `size` pt.
    pub fn width(&self, family: u8, weight: u8, s: &str, size: f32) -> f32 {
        s.chars()
            .filter_map(|ch| {
                let face = self.face_for(family, weight, size, ch)?;
                let gid = face.glyph_index(ch)?;
                Some(f32::from(face.glyph_hor_advance(gid)?) * size / f32::from(face.units_per_em()))
            })
            .sum()
    }

    /// Ascender and descender (positive, points at `size`) of the line box UILabel centres:
    /// [`system_text::line_box`] for the families it covers, else the primary face's hhea box.
    pub fn line_metrics(&self, family: u8, weight: u8, s: &str, size: f32) -> (f32, f32) {
        if system_text::has_line_box(family) {
            let (above, below) = system_text::line_box(s, weight, family);
            return (above * size, below * size);
        }
        let face = self.primary(family, weight, size);
        let k = size / f32::from(face.units_per_em());
        (f32::from(face.ascender()) * k, -f32::from(face.descender()) * k)
    }

    /// Outlines of `s` laid out from `(pen_x, baseline)` in points, `spacing` after each letter, mapped by `to_px` to device pixels.
    pub fn outlines(&self, family: u8, weight: u8, s: &str, size: f32, (pen_x, baseline, spacing): (f32, f32, f32), to_px: impl Fn(f32, f32) -> (f32, f32)) -> Vec<PlacedGlyph> {
        let mut out = Vec::new();
        let mut pen = pen_x;
        for ch in s.chars() {
            let Some(face) = self.face_for(family, weight, size, ch) else { continue };
            let Some(gid) = face.glyph_index(ch) else { continue };
            let k = size / f32::from(face.units_per_em());
            let mut sink = Flatten { lines: Vec::new(), start: (0.0, 0.0), last: (0.0, 0.0), map: |x: f32, y: f32| to_px(pen + x * k, baseline - y * k) };
            if face.outline_glyph(gid, &mut sink).is_some() {
                out.push(PlacedGlyph { lines: sink.lines });
            }
            pen += f32::from(face.glyph_hor_advance(gid).unwrap_or(0)) * k + spacing;
        }
        out
    }
}

/// Flattens a glyph outline into device-space line segments.
struct Flatten<F: Fn(f32, f32) -> (f32, f32)> {
    lines: Vec<((f32, f32), (f32, f32))>,
    start: (f32, f32),
    last: (f32, f32),
    map: F,
}

impl<F: Fn(f32, f32) -> (f32, f32)> Flatten<F> {
    fn to(&mut self, p: (f32, f32)) {
        self.lines.push((self.last, p));
        self.last = p;
    }

    fn steps(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> usize {
        let len = (b.0 - a.0).hypot(b.1 - a.1) + (c.0 - b.0).hypot(c.1 - b.1);
        ((len / 1.5).ceil() as usize).clamp(2, 48)
    }
}

impl<F: Fn(f32, f32) -> (f32, f32)> OutlineBuilder for Flatten<F> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = (self.map)(x, y);
        self.start = p;
        self.last = p;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = (self.map)(x, y);
        self.to(p);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (p0, p1, p2) = (self.last, (self.map)(x1, y1), (self.map)(x, y));
        let n = Self::steps(p0, p1, p2);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            self.to((u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0, u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1));
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (p0, p1, p2, p3) = (self.last, (self.map)(x1, y1), (self.map)(x2, y2), (self.map)(x, y));
        let n = Self::steps(p0, p1, p2) + Self::steps(p1, p2, p3);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.to((a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0, a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1));
        }
    }

    fn close(&mut self) {
        if self.last != self.start {
            let s = self.start;
            self.to(s);
        }
    }
}

/// A glyph drawn from the bundled pixel fonts when the `MPGT` table has none (`MDL1.md` §5.1): 1-bit, 12 px, no
/// anti-aliasing, laid out like an `MPGT` entry (`y_off` = rows above the baseline, which sits at row 9 of the cell).
pub struct PixelBits {
    pub w: u8,
    pub h: u8,
    pub x_off: i8,
    pub y_off: i8,
    pub advance: u8,
    /// Row-major, `w * h`.
    pub bits: Vec<bool>,
}

/// The fonts the apps bundle for `atlas_id 1`: Cubic 11 (`pixel_a`) first, Fusion Pixel 12 (`pixel_b`) for what it
/// lacks. Read at golden time from the iOS app's `Keyboard/Fonts`, like [`RefFonts`] reads the system faces.
pub struct PixelFaces {
    a: Vec<u8>,
    b: Vec<u8>,
}

impl PixelFaces {
    /// From `dir`, holding `MeowpuutGlyphPixel-A.ttf` and `MeowpuutGlyphPixel-B.otf`.
    pub fn load(dir: &Path) -> Result<Self, String> {
        let read = |n: &str| std::fs::read(dir.join(n)).map_err(|e| format!("{}: {e}", dir.join(n).display()));
        Ok(Self { a: read("MeowpuutGlyphPixel-A.ttf")?, b: read("MeowpuutGlyphPixel-B.otf")? })
    }

    /// `MEOWPUUT_PIXEL_FONTS`, else the sibling `Meowpuut-iOS` checkout of this repository set.
    pub fn load_default() -> Result<Self, String> {
        if let Some(dir) = std::env::var_os("MEOWPUUT_PIXEL_FONTS") {
            return Self::load(Path::new(&dir));
        }
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let tried: Vec<PathBuf> = ["../../../Meowpuut-iOS", "../../../../Meowpuut-iOS"].iter().map(|r| here.join(r).join("iOS/Keyboard/Fonts")).collect();
        tried.iter().find(|d| d.is_dir()).map_or_else(|| Err(format!("no pixel fonts under {tried:?}; set MEOWPUUT_PIXEL_FONTS")), |d| Self::load(d))
    }

    /// `ch` as a 12 px 1-bit bitmap from the first face that has it; `None` when neither does (a build error on
    /// the apps, `MDL1.md` §5.1).
    pub fn glyph(&self, ch: char) -> Option<PixelBits> {
        [&self.a, &self.b].into_iter().find_map(|data| {
            let face = Face::parse(data, 0).ok()?;
            let gid = face.glyph_index(ch)?;
            let k = 12.0 / f32::from(face.units_per_em());
            let advance = (f32::from(face.glyph_hor_advance(gid)?) * k).round().clamp(0.0, 255.0) as u8;
            let Some(bb) = face.glyph_bounding_box(gid) else {
                return Some(PixelBits { w: 0, h: 0, x_off: 0, y_off: 0, advance, bits: Vec::new() });
            };
            let (x0, x1) = ((f32::from(bb.x_min) * k).floor() as i32, (f32::from(bb.x_max) * k).ceil() as i32);
            let (top, bottom) = ((f32::from(bb.y_max) * k).ceil() as i32, (f32::from(bb.y_min) * k).floor() as i32);
            let (w, h) = ((x1 - x0).clamp(0, 64), (top - bottom).clamp(0, 64));
            let mut sink = Flatten { lines: Vec::new(), start: (0.0, 0.0), last: (0.0, 0.0), map: |x: f32, y: f32| (x * k, y * k) };
            face.outline_glyph(gid, &mut sink)?;
            // Non-zero winding at each pixel centre: no anti-aliasing.
            let winding = |px: f32, py: f32| -> i32 {
                sink.lines.iter().map(|&((ax, ay), (bx, by))| {
                    if (ay <= py) == (by <= py) {
                        return 0;
                    }
                    let t = (py - ay) / (by - ay);
                    if ax + t * (bx - ax) > px { if by > ay { 1 } else { -1 } } else { 0 }
                }).sum()
            };
            let bits = (0..h).flat_map(|j| (0..w).map(move |i| (i, j))).map(|(i, j)| winding((x0 + i) as f32 + 0.5, (top - j) as f32 - 0.5) != 0).collect();
            Some(PixelBits { w: w as u8, h: h as u8, x_off: x0 as i8, y_off: top as i8, advance, bits })
        })
    }
}
