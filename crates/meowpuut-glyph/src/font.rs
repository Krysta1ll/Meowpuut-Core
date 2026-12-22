//! The theme's own type (C9): the `FONT` section of a THM (THM.md §5.4), the SDF atlas `GLYPH_RUN atlas_id 2` draws.
//!
//! This module is the format and what is pure arithmetic over it: contours baked into signed-distance pages
//! ([`bake`]), the section's bytes ([`Baked::section`]) and their reader ([`FontAtlas::parse`]), the legend rule
//! ([`legend_follows_output`]) and a software sampler ([`FontAtlas::draw`]) that the hosts' shaders must match. Reading
//! a font file into contours is the builder's (`meowpuut-kdl`), so this crate keeps no font parser.
//!
//! Bitmap geometry, which THM.md leaves to the reader of `x_off` / `y_off`: a glyph's bitmap is `w_px × h_px` texels at
//! (`u_px`, `v_px`) of its page; its left edge lies `x_off` pixels right of the pen and its top edge `y_off` pixels
//! above the baseline, both at `em_px`. Texel `(i, j)` samples the distance at its centre. A texel value `v` is the
//! signed distance to the outline, inside positive, as `(v / 255 - 0.5) * 2 * sdf_range_px` pixels at `em_px`.

use std::collections::BTreeSet;

/// `FONT` page edge in pixels (THM.md §5.4).
pub const PAGE_PX: usize = 512;
/// Pages a `FONT` section may carry.
pub const MAX_PAGES: usize = 2;
/// Glyph records a `FONT` section may carry.
pub const MAX_GLYPHS: usize = 4096;

const HEADER: usize = 24;
const RECORD: usize = 20;

/// A point of an outline in pixels at `em_px`, y down from the baseline's line (a point above the baseline has `y < 0`).
pub type Pt = (f32, f32);

/// One glyph to bake: closed contours (the last point joins the first) and its advance, both in pixels at `em_px`.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphInput {
    pub cp: u32,
    pub contours: Vec<Vec<Pt>>,
    pub advance_px: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BakeOptions {
    pub em_px: u16,
    pub range_px: u8,
}

impl Default for BakeOptions {
    /// 48 px keeps a 17 pt legend at 3× (51 px) within a few percent of the bake size.
    fn default() -> Self {
        Self { em_px: 48, range_px: 6 }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum FontError {
    /// More glyphs than a `FONT` section holds.
    TooManyGlyphs(usize),
    /// A glyph's bitmap is wider or taller than 255 texels, or its offset leaves an `i8`.
    GlyphTooLarge(u32),
    /// The glyphs do not fit two pages; the codepoint is the first that found no room.
    NoRoom(u32),
    /// The section is not a valid `FONT` section; the reason names the field.
    Section(&'static str),
}

impl std::fmt::Display for FontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FontError::TooManyGlyphs(n) => write!(f, "{n} glyphs, a FONT section holds {MAX_GLYPHS}"),
            FontError::GlyphTooLarge(cp) => write!(f, "U+{cp:04X} is too large for the atlas at this size"),
            FontError::NoRoom(cp) => write!(f, "the glyphs do not fit {MAX_PAGES} pages ({PAGE_PX}x{PAGE_PX}); U+{cp:04X} found no room"),
            FontError::Section(why) => write!(f, "FONT section: {why}"),
        }
    }
}

impl std::error::Error for FontError {}

/// One glyph record of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub cp: u32,
    pub page: u16,
    pub u: u16,
    pub v: u16,
    pub w: u8,
    pub h: u8,
    pub x_off: i8,
    pub y_off: i8,
    /// Advance width in 1/16 px at `em_px`.
    pub advance_q4: u16,
}

/// A decoded `FONT` section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontAtlas {
    pub em_px: u16,
    pub range_px: u8,
    pub glyphs: Vec<Glyph>,
    pub pages: Vec<Vec<u8>>,
}

pub struct Baked {
    pub section: Vec<u8>,
    pub atlas: FontAtlas,
}

/// Distance from `p` to the segment `a b`.
fn seg_dist(p: Pt, a: Pt, b: Pt) -> f32 {
    let (abx, aby) = (b.0 - a.0, b.1 - a.1);
    let len2 = abx * abx + aby * aby;
    let t = if len2 > 0.0 { (((p.0 - a.0) * abx + (p.1 - a.1) * aby) / len2).clamp(0.0, 1.0) } else { 0.0 };
    let (dx, dy) = (a.0 + abx * t - p.0, a.1 + aby * t - p.1);
    (dx * dx + dy * dy).sqrt()
}

/// Non-zero winding of the contours around `p`.
fn winding(segs: &[(Pt, Pt)], p: Pt) -> i32 {
    let mut w = 0;
    for &(a, b) in segs {
        if (a.1 <= p.1) != (b.1 <= p.1) {
            let x = a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0);
            if x > p.0 {
                w += if b.1 > a.1 { 1 } else { -1 };
            }
        }
    }
    w
}

struct Cut {
    glyph: Glyph,
    texels: Vec<u8>,
}

fn cut(g: &GlyphInput, opts: BakeOptions) -> Result<Cut, FontError> {
    let advance_q4 = (g.advance_px * 16.0).round().clamp(0.0, f32::from(u16::MAX)) as u16;
    let segs: Vec<(Pt, Pt)> = g
        .contours
        .iter()
        .filter(|c| c.len() >= 2)
        .flat_map(|c| (0..c.len()).map(move |i| (c[i], c[(i + 1) % c.len()])))
        .collect();
    let blank = Glyph { cp: g.cp, page: 0, u: 0, v: 0, w: 0, h: 0, x_off: 0, y_off: 0, advance_q4 };
    if segs.is_empty() {
        return Ok(Cut { glyph: blank, texels: Vec::new() });
    }
    let pad = f32::from(opts.range_px);
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &(a, _) in &segs {
        x0 = x0.min(a.0);
        y0 = y0.min(a.1);
        x1 = x1.max(a.0);
        y1 = y1.max(a.1);
    }
    let (left, top) = ((x0 - pad).floor(), (y0 - pad).floor());
    let (right, bottom) = ((x1 + pad).ceil(), (y1 + pad).ceil());
    let (w, h) = (right - left, bottom - top);
    // `y_off` is the top edge above the baseline: a negative `top` (above) is a positive offset.
    let (x_off, y_off) = (left, -top);
    if w > 255.0 || h > 255.0 || x_off < -128.0 || x_off > 127.0 || y_off < -128.0 || y_off > 127.0 {
        return Err(FontError::GlyphTooLarge(g.cp));
    }
    let (w, h) = (w as usize, h as usize);
    let range = f32::from(opts.range_px);
    let mut texels = Vec::with_capacity(w * h);
    for j in 0..h {
        for i in 0..w {
            let p = (left + i as f32 + 0.5, top + j as f32 + 0.5);
            let d = segs.iter().map(|&(a, b)| seg_dist(p, a, b)).fold(f32::MAX, f32::min);
            let signed = if winding(&segs, p) != 0 { d } else { -d };
            texels.push(((0.5 + signed / (2.0 * range)) * 255.0).round().clamp(0.0, 255.0) as u8);
        }
    }
    Ok(Cut { glyph: Glyph { w: w as u8, h: h as u8, x_off: x_off as i8, y_off: y_off as i8, ..blank }, texels })
}

/// Bakes `glyphs` into pages and the `FONT` section. Glyph order in the input does not matter; the table is sorted by
/// codepoint and a codepoint given twice keeps its first outline.
pub fn bake(glyphs: &[GlyphInput], opts: BakeOptions) -> Result<Baked, FontError> {
    let mut seen = BTreeSet::new();
    let unique: Vec<&GlyphInput> = glyphs.iter().filter(|g| seen.insert(g.cp)).collect();
    if unique.len() > MAX_GLYPHS {
        return Err(FontError::TooManyGlyphs(unique.len()));
    }
    let mut cuts = unique.iter().map(|g| cut(g, opts)).collect::<Result<Vec<_>, _>>()?;
    // Shelf packing, tallest first: deterministic for a given set.
    let mut order: Vec<usize> = (0..cuts.len()).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(cuts[i].glyph.h), cuts[i].glyph.cp));
    let mut pages: Vec<Vec<u8>> = vec![vec![0u8; PAGE_PX * PAGE_PX]];
    let (mut page, mut x, mut y, mut shelf) = (0usize, 0usize, 0usize, 0usize);
    for i in order {
        let (w, h) = (usize::from(cuts[i].glyph.w), usize::from(cuts[i].glyph.h));
        if w == 0 {
            continue;
        }
        if x + w > PAGE_PX {
            x = 0;
            y += shelf;
            shelf = 0;
        }
        if y + h > PAGE_PX {
            page += 1;
            if page == MAX_PAGES {
                return Err(FontError::NoRoom(cuts[i].glyph.cp));
            }
            pages.push(vec![0u8; PAGE_PX * PAGE_PX]);
            (x, y, shelf) = (0, 0, 0);
        }
        for row in 0..h {
            let at = (y + row) * PAGE_PX + x;
            pages[page][at..at + w].copy_from_slice(&cuts[i].texels[row * w..(row + 1) * w]);
        }
        let g = &mut cuts[i].glyph;
        (g.page, g.u, g.v) = (page as u16, x as u16, y as u16);
        x += w;
        shelf = shelf.max(h);
    }
    let mut table: Vec<Glyph> = cuts.into_iter().map(|c| c.glyph).collect();
    table.sort_by_key(|g| g.cp);
    let atlas = FontAtlas { em_px: opts.em_px, range_px: opts.range_px, glyphs: table, pages };
    Ok(Baked { section: atlas.encode(), atlas })
}

impl FontAtlas {
    /// The `FONT` section (THM.md §5.4).
    pub fn encode(&self) -> Vec<u8> {
        let off_pages = (HEADER + RECORD * self.glyphs.len()).next_multiple_of(16);
        let mut o = Vec::with_capacity(off_pages + self.pages.len() * PAGE_PX * PAGE_PX);
        o.extend_from_slice(&(HEADER as u32).to_le_bytes());
        o.extend_from_slice(&(self.pages.len() as u16).to_le_bytes());
        o.extend_from_slice(&(PAGE_PX as u16).to_le_bytes());
        o.extend_from_slice(&(self.glyphs.len() as u32).to_le_bytes());
        o.push(0);
        o.push(self.range_px);
        o.extend_from_slice(&self.em_px.to_le_bytes());
        o.extend_from_slice(&(HEADER as u32).to_le_bytes());
        o.extend_from_slice(&(off_pages as u32).to_le_bytes());
        for g in &self.glyphs {
            o.extend_from_slice(&g.cp.to_le_bytes());
            o.extend_from_slice(&g.page.to_le_bytes());
            o.extend_from_slice(&g.u.to_le_bytes());
            o.extend_from_slice(&g.v.to_le_bytes());
            o.extend_from_slice(&[g.w, g.h, g.x_off as u8, g.y_off as u8]);
            o.extend_from_slice(&g.advance_q4.to_le_bytes());
            o.extend_from_slice(&0u32.to_le_bytes());
        }
        o.resize(off_pages, 0);
        for p in &self.pages {
            o.extend_from_slice(p);
        }
        o
    }

    pub fn parse(s: &[u8]) -> Result<Self, FontError> {
        Self::parse_with(s, true)
    }

    /// The glyph table without the SDF pages (`pages` is empty): what the keyboard's Core reads (which characters the
    /// font covers and how wide they are). The host uploads the pages from its mapping of the section, so Core keeps
    /// no 256 KiB copy of each.
    pub fn parse_table(s: &[u8]) -> Result<Self, FontError> {
        Self::parse_with(s, false)
    }

    fn parse_with(s: &[u8], keep_pages: bool) -> Result<Self, FontError> {
        let bad = FontError::Section;
        let u16_at = |at: usize| s.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let u32_at = |at: usize| s.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if u32_at(0) != Some(HEADER as u32) {
            return Err(bad("struct_size"));
        }
        let pages = usize::from(u16_at(4).ok_or(bad("length"))?);
        let glyphs = u32_at(8).ok_or(bad("length"))? as usize;
        let (off_glyphs, off_pages) = (u32_at(16).ok_or(bad("length"))? as usize, u32_at(20).ok_or(bad("length"))? as usize);
        if !(1..=MAX_PAGES).contains(&pages) || usize::from(u16_at(6).ok_or(bad("length"))?) != PAGE_PX || glyphs > MAX_GLYPHS || s.get(12) != Some(&0) {
            return Err(bad("header"));
        }
        if off_glyphs < HEADER || off_glyphs + glyphs * RECORD > off_pages || off_pages % 16 != 0 || off_pages + pages * PAGE_PX * PAGE_PX != s.len() {
            return Err(bad("offsets"));
        }
        let mut table = Vec::with_capacity(glyphs);
        for i in 0..glyphs {
            let at = off_glyphs + i * RECORD;
            let g = Glyph {
                cp: u32_at(at).ok_or(bad("length"))?,
                page: u16_at(at + 4).ok_or(bad("length"))?,
                u: u16_at(at + 6).ok_or(bad("length"))?,
                v: u16_at(at + 8).ok_or(bad("length"))?,
                w: s[at + 10],
                h: s[at + 11],
                x_off: s[at + 12] as i8,
                y_off: s[at + 13] as i8,
                advance_q4: u16_at(at + 14).ok_or(bad("length"))?,
            };
            if table.last().is_some_and(|l: &Glyph| l.cp >= g.cp)
                || usize::from(g.page) >= pages
                || usize::from(g.u) + usize::from(g.w) > PAGE_PX
                || usize::from(g.v) + usize::from(g.h) > PAGE_PX
            {
                return Err(bad("glyph"));
            }
            table.push(g);
        }
        let pages = if keep_pages { (0..pages).map(|p| s[off_pages + p * PAGE_PX * PAGE_PX..off_pages + (p + 1) * PAGE_PX * PAGE_PX].to_vec()).collect() } else { Vec::new() };
        Ok(Self { em_px: u16_at(14).ok_or(bad("length"))?, range_px: s[13], glyphs: table, pages })
    }

    pub fn glyph(&self, cp: u32) -> Option<&Glyph> {
        self.glyphs.binary_search_by_key(&cp, |g| g.cp).ok().map(|i| &self.glyphs[i])
    }

    /// Whether every character of `text` has a glyph: the codepoint rule's gate. A run with one missing falls back to
    /// the host's own type as a whole, never half in each.
    pub fn covers(&self, text: &str) -> bool {
        !text.is_empty() && text.chars().all(|c| self.glyph(u32::from(c)).is_some())
    }

    /// Advance of `text` in pixels at `size_px`.
    pub fn width(&self, text: &str, size_px: f32) -> f32 {
        let k = size_px / f32::from(self.em_px);
        text.chars().filter_map(|c| self.glyph(u32::from(c))).map(|g| f32::from(g.advance_q4) / 16.0 * k).sum()
    }

    fn sample(&self, g: &Glyph, u: f32, v: f32) -> f32 {
        // Texel centres sit at integer + 0.5; clamp to the glyph's own bitmap so a neighbour never bleeds in.
        let (fu, fv) = ((u - 0.5).clamp(0.0, f32::from(g.w) - 1.0), (v - 0.5).clamp(0.0, f32::from(g.h) - 1.0));
        let (iu, iv) = (fu.floor(), fv.floor());
        let (tu, tv) = (fu - iu, fv - iv);
        let page = &self.pages[usize::from(g.page)];
        let at = |du: f32, dv: f32| {
            let x = (iu + du).min(f32::from(g.w) - 1.0) as usize + usize::from(g.u);
            let y = (iv + dv).min(f32::from(g.h) - 1.0) as usize + usize::from(g.v);
            f32::from(page[y * PAGE_PX + x])
        };
        let top = at(0.0, 0.0) * (1.0 - tu) + at(1.0, 0.0) * tu;
        let bottom = at(0.0, 1.0) * (1.0 - tu) + at(1.0, 1.0) * tu;
        top * (1.0 - tv) + bottom * tv
    }

    /// Draws `text` with its pen at (`x`, `baseline`) into the R8 coverage `canvas` (`width × height`, max-combined),
    /// at `size_px`. Coverage is the distance to the edge in target pixels, clamped to one pixel across: what a shader
    /// does with `clamp(d + 0.5, 0, 1)`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, canvas: &mut [u8], width: usize, height: usize, text: &str, size_px: f32, x: f32, baseline: f32) {
        let k = size_px / f32::from(self.em_px);
        let to_px = 2.0 * f32::from(self.range_px) * k / 255.0;
        let mut pen = x;
        for c in text.chars() {
            let Some(g) = self.glyph(u32::from(c)) else { continue };
            if g.w > 0 {
                let (left, top) = (pen + f32::from(g.x_off) * k, baseline - f32::from(g.y_off) * k);
                let (x0, x1) = (left.floor().max(0.0) as usize, ((left + f32::from(g.w) * k).ceil().max(0.0) as usize).min(width));
                let (y0, y1) = (top.floor().max(0.0) as usize, ((top + f32::from(g.h) * k).ceil().max(0.0) as usize).min(height));
                for py in y0..y1 {
                    for px in x0..x1 {
                        let (u, v) = ((px as f32 + 0.5 - left) / k, (py as f32 + 0.5 - top) / k);
                        if u < 0.0 || v < 0.0 || u > f32::from(g.w) || v > f32::from(g.h) {
                            continue;
                        }
                        let d = (self.sample(g, u, v) - 127.5) * to_px;
                        let cov = ((d + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                        let at = &mut canvas[py * width + px];
                        *at = (*at).max(cov);
                    }
                }
            }
            pen += f32::from(g.advance_q4) / 16.0 * k;
        }
    }
}

/// The codepoint rule of THM.md §5.4 for a letter key: the legend's codepoints equal the output's, whatever the case, so
/// a theme's own type can restyle a letter but never turn `a` into another one.
pub fn legend_follows_output(legend: &str, output: &str) -> bool {
    let fold = |s: &str| s.chars().flat_map(char::to_lowercase).collect::<Vec<_>>();
    fold(legend) == fold(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(cp: u32, a: f32, b: f32) -> GlyphInput {
        GlyphInput { cp, contours: vec![vec![(a, -b), (b, -b), (b, -a), (a, -a)]], advance_px: 20.0 }
    }

    fn texel(atlas: &FontAtlas, cp: u32, px: f32, py: f32) -> u8 {
        let g = atlas.glyph(cp).unwrap();
        // Baseline-relative pixel (px, py) to the glyph's texel.
        let (i, j) = ((px - f32::from(g.x_off)).floor() as usize, (py + f32::from(g.y_off)).floor() as usize);
        atlas.pages[usize::from(g.page)][(usize::from(g.v) + j) * PAGE_PX + usize::from(g.u) + i]
    }

    #[test]
    fn the_table_alone_parses_without_copying_the_pages() {
        let b = bake(&[square(0x41, 4.0, 14.0)], BakeOptions { em_px: 24, range_px: 4 }).unwrap();
        let t = FontAtlas::parse_table(&b.section).unwrap();
        assert!(t.pages.is_empty() && !b.atlas.pages.is_empty());
        assert_eq!((t.glyphs.clone(), t.em_px), (b.atlas.glyphs.clone(), b.atlas.em_px));
    }

    #[test]
    fn distance_is_signed_and_zero_at_the_edge() {
        let b = bake(&[square(0x41, 4.0, 14.0)], BakeOptions { em_px: 24, range_px: 4 }).unwrap();
        // Centre of a 10 px square: 5 px inside, past the range, so full.
        assert_eq!(texel(&b.atlas, 0x41, 9.5, -9.5), 255);
        // Half a pixel inside the left edge: 0.5 px of range 4 -> 0.5 + 0.5/8.
        let inside = f32::from(texel(&b.atlas, 0x41, 4.5, -9.5));
        assert!((inside - (0.5 + 0.5 / 8.0) * 255.0).abs() <= 1.0, "{inside}");
        let outside = f32::from(texel(&b.atlas, 0x41, 3.5, -9.5));
        assert!((outside - (0.5 - 0.5 / 8.0) * 255.0).abs() <= 1.0, "{outside}");
        // 3.5 px out of a range of 4.
        let far = f32::from(texel(&b.atlas, 0x41, 0.5, -9.5));
        assert!((far - (0.5 - 3.5 / 8.0) * 255.0).abs() <= 1.0, "{far}");
    }

    #[test]
    fn a_counter_is_outside_by_winding() {
        let ring = GlyphInput {
            cp: 0x4F,
            contours: vec![vec![(0.0, -20.0), (20.0, -20.0), (20.0, 0.0), (0.0, 0.0)], vec![(6.0, -14.0), (6.0, -6.0), (14.0, -6.0), (14.0, -14.0)]],
            advance_px: 24.0,
        };
        let b = bake(&[ring], BakeOptions { em_px: 32, range_px: 4 }).unwrap();
        assert!(texel(&b.atlas, 0x4F, 10.0, -10.0) < 128, "the hole is outside");
        assert!(texel(&b.atlas, 0x4F, 2.5, -10.0) > 128, "the ring is inside");
    }

    #[test]
    fn the_section_round_trips_and_is_sorted() {
        let b = bake(&[square(0x62, 1.0, 9.0), square(0x61, 2.0, 12.0), GlyphInput { cp: 0x20, contours: vec![], advance_px: 8.0 }, square(0x61, 0.0, 3.0)], BakeOptions::default()).unwrap();
        assert_eq!(b.atlas.glyphs.iter().map(|g| g.cp).collect::<Vec<_>>(), [0x20, 0x61, 0x62]);
        assert_eq!(b.section.len() % 16, 0);
        let again = FontAtlas::parse(&b.section).unwrap();
        assert_eq!(again, b.atlas);
        assert_eq!(again.glyph(0x20).map(|g| (g.w, g.advance_q4)), Some((0, 128)));
        assert!(again.covers("ab a") && !again.covers("abc") && !again.covers(""));
    }

    #[test]
    fn a_section_that_lies_is_refused() {
        let b = bake(&[square(0x61, 2.0, 12.0)], BakeOptions::default()).unwrap();
        let mut s = b.section.clone();
        s[7] = 0; // page_px
        assert!(FontAtlas::parse(&s).is_err());
        assert!(FontAtlas::parse(&b.section[..b.section.len() - 1]).is_err());
        let mut t = b.section.clone();
        t[24 + 4] = 9; // page index past page_count
        assert!(FontAtlas::parse(&t).is_err());
    }

    #[test]
    fn packing_overflows_to_a_second_page_then_errors() {
        let big = |cp: u32| GlyphInput { cp, contours: vec![vec![(0.0, -40.0), (40.0, -40.0), (40.0, 0.0), (0.0, 0.0)]], advance_px: 40.0 };
        // 52 px bitmaps: 9 per row, 9 rows = 81 per page.
        let one_page: Vec<_> = (0..81).map(|i| big(0x100 + i)).collect();
        assert_eq!(bake(&one_page, BakeOptions::default()).unwrap().atlas.pages.len(), 1);
        let two: Vec<_> = (0..120).map(|i| big(0x100 + i)).collect();
        let b = bake(&two, BakeOptions::default()).unwrap();
        assert_eq!(b.atlas.pages.len(), 2);
        assert!(b.atlas.glyphs.iter().any(|g| g.page == 1));
        let many: Vec<_> = (0..200).map(|i| big(0x100 + i)).collect();
        assert!(matches!(bake(&many, BakeOptions::default()), Err(FontError::NoRoom(_))));
    }

    #[test]
    fn drawing_a_square_covers_it_with_clean_edges() {
        let b = bake(&[square(0x61, 4.0, 14.0)], BakeOptions { em_px: 24, range_px: 4 }).unwrap();
        let (w, h) = (40, 30);
        let mut canvas = vec![0u8; w * h];
        // Same size as baked, pen at x 5, baseline at y 20: the square spans x 9..19 and y 6..16.
        b.atlas.draw(&mut canvas, w, h, "a", 24.0, 5.0, 20.0);
        let at = |x: usize, y: usize| canvas[y * w + x];
        assert_eq!(at(14, 11), 255);
        assert_eq!(at(0, 0), 0);
        // The edge column sits on a pixel boundary: 255 inside, 0 outside, never a ghost.
        assert!(at(9, 11) >= 250 && at(8, 11) <= 5, "{} {}", at(9, 11), at(8, 11));
        let area: u32 = canvas.iter().map(|&c| u32::from(c)).sum();
        assert!((f64::from(area) / 255.0 - 100.0).abs() < 2.0, "{}", f64::from(area) / 255.0);
    }

    #[test]
    fn a_letter_keeps_its_codepoint_whatever_the_case() {
        assert!(legend_follows_output("A", "a") && legend_follows_output("a", "A") && legend_follows_output("ㄅ", "ㄅ"));
        assert!(!legend_follows_output("b", "a") && !legend_follows_output("ab", "a"));
    }
}
