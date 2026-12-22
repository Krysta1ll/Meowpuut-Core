//! The theme's own type (C9): a font file cut to the codepoints the keyboard shows, baked into the `FONT` SDF atlas, and
//! the legends and candidates that are set from it (`GLYPH_RUN atlas_id 2`).
//!
//! The format and the SDF arithmetic are `meowpuut_glyph::font`'s; this file reads the font's outlines (ttf-parser),
//! chooses the subset, and decides per run whether the theme's type draws it.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;

use meowpuut_glyph::font::{self, BakeOptions, Baked, FontAtlas, FontError, GlyphInput, Pt};
use ttf_parser::{Face, OutlineBuilder};

use super::model::AssetRef;
use super::*;

/// The font a theme is compiled with. The file itself stays beside the THM (`ASST` kind 2, by hash): only the atlas
/// is in it.
#[derive(Clone, Debug)]
pub struct ThmFont {
    pub face: Vec<u8>,
    /// The face of a collection (`.ttc`); 0 for a single font.
    pub face_index: u32,
    /// Key legends are set in it.
    pub legends: bool,
    /// Candidate words are set in it, a word at a time when every character is in the atlas.
    pub candidates: bool,
    /// Codepoints beyond [`standard_codepoints`], e.g. the commonest candidate characters.
    pub extra: BTreeSet<u32>,
}

#[derive(Debug)]
pub enum FontCompileError {
    /// The file is not a font this reader opens.
    Face(String),
    Bake(FontError),
    /// The font has none of the codepoints a keyboard needs.
    Empty,
}

impl std::fmt::Display for FontCompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FontCompileError::Face(e) => write!(f, "font: {e}"),
            FontCompileError::Bake(e) => write!(f, "font: {e}"),
            FontCompileError::Empty => write!(f, "font: it has none of the keyboard's characters"),
        }
    }
}

/// The symbol page's characters: the full-width punctuation and marks the hosts' symbol pages set (the pages carry
/// ASCII punctuation too, which [`standard_codepoints`] has).
const SYMBOL_PAGE: &str = "，。、；：？！…—～·「」『』（）［］｛｝〈〉《》【】〔〕＠＃％＆＊＋－＝／＼＿＄＾｜＜＞￥￠￡§※○●◎△▲□■◇◆★☆→←↑↓♪";

/// What a keyboard sets on its own pages: ASCII, the bopomofo letters and tone marks (the zhuyin page), the symbol
/// page, and the digits' full-width forms.
pub fn standard_codepoints() -> BTreeSet<u32> {
    let mut out: BTreeSet<u32> = (0x20..0x7F).collect();
    out.extend(0x3105..=0x312F); // bopomofo
    out.extend([0x02C9, 0x02CA, 0x02C7, 0x02CB, 0x02D9]); // ˉ ˊ ˇ ˋ ˙
    out.extend(SYMBOL_PAGE.chars().map(u32::from));
    out.extend(0xFF10..=0xFF19); // ０-９
    out
}

/// A contour list in baked pixels, built from a glyph's outline.
struct Contours {
    scale: f32,
    done: Vec<Vec<Pt>>,
    open: Vec<Pt>,
}

impl Contours {
    fn at(&self, x: f32, y: f32) -> Pt {
        (x * self.scale, -y * self.scale)
    }

    fn last(&self) -> Pt {
        *self.open.last().expect("a contour is open after move_to")
    }

    fn flatten(&mut self, steps: usize, curve: impl Fn(f32) -> Pt) {
        for i in 1..=steps {
            let p = curve(i as f32 / steps as f32);
            self.open.push(p);
        }
    }

    fn end(&mut self) {
        if self.open.len() >= 3 {
            self.done.push(std::mem::take(&mut self.open));
        } else {
            self.open.clear();
        }
    }
}

impl OutlineBuilder for Contours {
    fn move_to(&mut self, x: f32, y: f32) {
        self.end();
        let p = self.at(x, y);
        self.open.push(p);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.open.push(p);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (p0, p1, p2) = (self.last(), self.at(x1, y1), self.at(x, y));
        let len = dist(p0, p1) + dist(p1, p2);
        self.flatten(steps(len), |t| {
            let u = 1.0 - t;
            (u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0, u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1)
        });
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (p0, p1, p2, p3) = (self.last(), self.at(x1, y1), self.at(x2, y2), self.at(x, y));
        let len = dist(p0, p1) + dist(p1, p2) + dist(p2, p3);
        self.flatten(steps(len), |t| {
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            (a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0, a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1)
        });
    }

    fn close(&mut self) {
        self.end();
    }
}

fn dist(a: Pt, b: Pt) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// A segment about every 1/4 px of control polygon keeps the flattening error far under a texel's 1/(2·range) step.
fn steps(len: f32) -> usize {
    ((len * 4.0).ceil() as usize).clamp(4, 48)
}

/// Cuts `face` to `codepoints` and bakes the atlas. The codepoints the face has no glyph for are returned too, so the
/// caller can tell the author which characters the theme's type will not draw.
pub fn bake_face(face: &[u8], face_index: u32, codepoints: &BTreeSet<u32>, opts: BakeOptions) -> Result<(Baked, Vec<u32>), FontCompileError> {
    let parsed = Face::parse(face, face_index).map_err(|e| FontCompileError::Face(e.to_string()))?;
    let scale = f32::from(opts.em_px) / f32::from(parsed.units_per_em());
    let mut glyphs = Vec::new();
    let mut missing = Vec::new();
    for &cp in codepoints {
        let Some(gid) = char::from_u32(cp).and_then(|c| parsed.glyph_index(c)) else {
            missing.push(cp);
            continue;
        };
        let mut b = Contours { scale, done: Vec::new(), open: Vec::new() };
        let has_outline = parsed.outline_glyph(gid, &mut b).is_some();
        b.end();
        let advance_px = f32::from(parsed.glyph_hor_advance(gid).unwrap_or(0)) * scale;
        // A space has an advance and no outline; a glyph the reader cannot outline (colour, bitmap) is missing.
        if !has_outline && !char::from_u32(cp).is_some_and(char::is_whitespace) {
            missing.push(cp);
            continue;
        }
        glyphs.push(GlyphInput { cp, contours: b.done, advance_px });
    }
    if glyphs.is_empty() {
        return Err(FontCompileError::Empty);
    }
    Ok((font::bake(&glyphs, opts).map_err(FontCompileError::Bake)?, missing))
}

/// The `FONT` section a theme compiled with `font` carries, and its `ASST` entry.
pub(crate) fn compile_font(font: &ThmFont) -> Result<(Vec<u8>, AssetRef, Vec<u32>), FontCompileError> {
    use sha2::{Digest, Sha256};
    let mut cps = standard_codepoints();
    cps.extend(&font.extra);
    let (baked, missing) = bake_face(&font.face, font.face_index, &cps, BakeOptions::default())?;
    let sha256: [u8; 32] = Sha256::digest(&font.face).into();
    let asset = AssetRef { kind: 2, slot: 0, byte_len: font.face.len() as u32, w_px: 0, h_px: 0, sha256 };
    Ok((baked.section, asset, missing))
}

thread_local! {
    /// The atlas of the theme being built: set for the span of one build, like the clock's rate.
    static THEME_FONT: RefCell<Option<Arc<FontAtlas>>> = const { RefCell::new(None) };
}

/// Whether a theme atlas is in scope for this build: only then can a run be set from it (`GLYPH_RUN` atlas 2).
pub(crate) fn atlas_in_scope() -> bool {
    THEME_FONT.with(|f| f.borrow().is_some())
}

/// While alive, text the theme sets in its own type is drawn from `atlas`; the previous atlas is restored on drop.
pub(crate) struct FontScope(Option<Arc<FontAtlas>>);

pub(crate) fn enter(atlas: Option<Arc<FontAtlas>>) -> FontScope {
    FontScope(THEME_FONT.with(|f| f.replace(atlas)))
}

impl Drop for FontScope {
    fn drop(&mut self) {
        THEME_FONT.with(|f| *f.borrow_mut() = self.0.take());
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    Legend,
    Candidate,
}

/// Where the em box's baseline lies below the text's centre line, in ems: a 1 em box whose ascent is 0.88 (the faces
/// keyboards set legends in are 0.8–0.95), so the type sits where the system's does.
const BASELINE_BELOW_CENTRE: f32 = 0.38;

/// `text` centred on (`x`, `cy`) in the theme's own type when it is set for `role` and every character is in the atlas;
/// otherwise the system's, as [`centred_text`]. A run is never half in each: the hosts fall back per run. Returns
/// whether the theme's type drew it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn themed_text(enc: &mut Encoder, tm: &ThemeModel, role: Role, text: &str, x: f32, cy: f32, size: f32, color: u32, align: u8, weight: u8, family: u8, pixel: bool) -> bool {
    let wants = tm.font.as_ref().is_some_and(|f| if role == Role::Legend { f.legends } else { f.candidates });
    if wants && !pixel {
        let drawn = THEME_FONT.with(|f| {
            let f = f.borrow();
            let atlas = f.as_deref().filter(|a| a.covers(text))?;
            let size = size.clamp(4.0, 96.0);
            let width = atlas.width(text, size);
            let mut pen = match align {
                0 => x,
                2 => x - width,
                _ => x - width * 0.5,
            };
            let baseline = cy + BASELINE_BELOW_CENTRE * size;
            let k = size / f32::from(atlas.em_px);
            let run: Vec<(u32, f32, f32)> = text
                .chars()
                .map(|c| {
                    let at = (u32::from(c), pen, baseline);
                    pen += f32::from(atlas.glyph(u32::from(c)).expect("covers() checked").advance_q4) / 16.0 * k;
                    at
                })
                .collect();
            Some(enc.glyph_run(size, color, 0, 2, family, weight, 0, false, 0.0, &run))
        });
        if drawn.is_some() {
            return true;
        }
    }
    centred_text(enc, text, x, cy, size, color, align, weight, family, pixel);
    false
}
