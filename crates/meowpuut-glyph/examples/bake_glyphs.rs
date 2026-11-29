//! Bakes the 字景 glyph table (`assets/glyphs-cubic11.bin`) from the two pixel fonts.
//!
//! ```sh
//! cargo run -p meowpuut-glyph --example bake_glyphs                # writes assets/glyphs-cubic11.bin
//! cargo run -p meowpuut-glyph --example bake_glyphs -- --show 字喵ǎ  # prints glyphs of the written table
//! cargo run -p meowpuut-glyph --example bake_glyphs -- --all /tmp/all.bin   # every character either font has
//! ```
//!
//! The fonts are found under `design-preview/fonts/` in a folder above this crate (the repositories'
//! root), or given with `--cubic` and `--fusion`:
//!
//! * `Cubic_11.ttf`: 俐方體 11 號 v1.451 (ACh-K/Cubic-11), sha256 `0193f5f0…dcf62`, OFL 1.1;
//! * `fusion-pixel-12px-proportional-zh_hant.otf`: Fusion Pixel 12px 2026.11.10 (TakWolf), sha256
//!   `c2d91e19…91624`, OFL 1.1.
//!
//! Each character of [`repertoire`] is taken from Cubic 11 if it has it, else from the hand-drawn
//! supplement below (eight characters neither font has, and `〱`, which Fusion Pixel draws two ems
//! tall for vertical text), else from Fusion Pixel (set one pixel lower, and a full-width one pixel
//! right in a 13 pixel advance, so the two share Cubic 11's grid). Outlines are read with `ttf-parser`
//! (safe, zero-allocation, maintained by the `fontdue`/`ab_glyph`/`cosmic-text` ecosystem, and it reads
//! both TrueType and CFF outlines) and sampled at the centre of each pixel with the non-zero rule:
//! both fonts draw on a 100-unit grid at 12 pixels, so a pixel's centre is never on an edge and the
//! sample is exact, with no threshold to choose. A glyph whose box is off that grid is reported.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use meowpuut_glyph::glyphs::{encode, repertoire, Face, GlyphTable, Metrics, OwnedGlyph};
use ttf_parser::{GlyphId, OutlineBuilder};

const EM: f64 = 12.0;

/// Characters neither font has, drawn on Cubic 11's grid: `(char, advance, x0, y0, rows)` (`x0` the
/// ink's left from the pen, `y0` its top above the baseline; the body of a full-width character is
/// columns 1..12 and rows 9..-2), rows from the top, `#` set. Each is drawn after the Cubic 11 glyph
/// it sits next to in its pool, a little lighter or heavier as the pool's order wants (pools are
/// sorted lightest first), and centred on the body as Cubic 11 centres its own.
const SUPPLEMENT: &[(char, u8, i8, i8, &[&str])] = &[
    // stem pool `│ㄧǀ｜丨`: a letter-height bar (Latin dental click), Cubic 11's `l`
    ('ǀ', 4, 1, 9, &["#", "#", "#", "#", "#", "#", "#", "#", "#", "#"]),
    // rise pool `ˊ／∕ノㄥ`: division slash, steeper and shorter than ／
    ('∕', 13, 3, 8, &[
        "......#",
        ".....#.",
        ".....#.",
        "....#..",
        "...#...",
        "..#....",
        ".#.....",
        ".#.....",
        "#......",
    ]),
    // fall pool `ˋヽ∖＼ㄟ`: set minus, the mirror of ∕
    ('∖', 13, 3, 8, &[
        "#......",
        ".#.....",
        ".#.....",
        "..#....",
        "...#...",
        "....#..",
        ".....#.",
        ".....#.",
        "......#",
    ]),
    // star pool `˙・⁺∗＊✧✦`: asterisk operator, smaller than ＊ and on the middle of the body
    ('∗', 13, 4, 6, &[
        "..#..",
        "#.#.#",
        ".###.",
        "#.#.#",
        "..#..",
    ]),
    // wave pool `∽⌒〜～≈しㄙつ`: two of Cubic 11's ～
    ('≈', 13, 2, 7, &[
        ".###.....",
        "#...#...#",
        ".....###.",
        ".........",
        ".###.....",
        "#...#...#",
        ".....###.",
    ]),
    // star pool: white four-pointed star, an outline
    ('✧', 13, 2, 8, &[
        "....#....",
        "....#....",
        "...#.#...",
        "..#...#..",
        "##.....##",
        "..#...#..",
        "...#.#...",
        "....#....",
        "....#....",
    ]),
    // star pool, heaviest: black four-pointed star
    ('✦', 13, 1, 9, &[
        ".....#.....",
        ".....#.....",
        "....###....",
        "...#####...",
        "..#######..",
        "###########",
        "..#######..",
        "...#####...",
        "....###....",
        ".....#.....",
        ".....#.....",
    ]),
    // blade pool `ヽㄑノ㇏〱く`: the falling-right stroke (捺), flattening into its foot
    ('㇏', 13, 1, 8, &[
        "#..........",
        ".#.........",
        "..#........",
        "...#.......",
        "....#......",
        ".....#.....",
        "......##...",
        "........##.",
        "..........#",
    ]),
    // blade pool: Fusion Pixel draws 〱 two ems tall (for vertical text); one em here, a tall く
    ('〱', 13, 4, 9, &[
        ".....#",
        "....#.",
        "...#..",
        "..#...",
        ".#....",
        "#.....",
        ".#....",
        "..#...",
        "...#..",
        "....#.",
        ".....#",
    ]),
];

/// An outline flattened to edges, in font units.
#[derive(Default)]
struct Edges {
    edges: Vec<(f64, f64, f64, f64)>,
    start: (f64, f64),
    at: (f64, f64),
}

impl Edges {
    fn line(&mut self, x: f64, y: f64) {
        self.edges.push((self.at.0, self.at.1, x, y));
        self.at = (x, y);
    }
}

impl OutlineBuilder for Edges {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = (f64::from(x), f64::from(y));
        self.at = self.start;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.line(f64::from(x), f64::from(y));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x0, y0) = self.at;
        for i in 1..=8 {
            let t = f64::from(i) / 8.0;
            let u = 1.0 - t;
            self.line(u * u * x0 + 2.0 * u * t * f64::from(x1) + t * t * f64::from(x), u * u * y0 + 2.0 * u * t * f64::from(y1) + t * t * f64::from(y));
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x0, y0) = self.at;
        for i in 1..=12 {
            let t = f64::from(i) / 12.0;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.line(a * x0 + b * f64::from(x1) + c * f64::from(x2) + d * f64::from(x), a * y0 + b * f64::from(y1) + c * f64::from(y2) + d * f64::from(y));
        }
    }

    fn close(&mut self) {
        let (x, y) = self.start;
        if self.at != (x, y) {
            self.line(x, y);
        }
    }
}

/// Non-zero winding of the outline around (`x`, `y`).
fn inside(edges: &[(f64, f64, f64, f64)], x: f64, y: f64) -> bool {
    let mut w = 0i32;
    for &(x0, y0, x1, y1) in edges {
        if (y0 <= y && y < y1) || (y1 <= y && y < y0) {
            let xi = x0 + (y - y0) * (x1 - x0) / (y1 - y0);
            if xi > x {
                w += if y1 > y0 { 1 } else { -1 };
            }
        }
    }
    w != 0
}

struct Font<'a> {
    face: ttf_parser::Face<'a>,
    which: Face,
    unit: f64,
}

impl<'a> Font<'a> {
    fn open(data: &'a [u8], which: Face) -> Result<Self, ttf_parser::FaceParsingError> {
        let face = ttf_parser::Face::parse(data, 0)?;
        let unit = f64::from(face.units_per_em()) / EM;
        Ok(Self { face, which, unit })
    }

    /// The glyph for `ch` on Cubic 11's grid, or `None` if the font lacks it; `off_grid` counts boxes off the pixel grid.
    fn cut(&self, ch: char, off_grid: &mut Vec<char>) -> Option<OwnedGlyph> {
        let gid = self.face.glyph_index(ch).filter(|g| *g != GlyphId(0))?;
        let mut e = Edges::default();
        let bbox = self.face.outline_glyph(gid, &mut e);
        let advance = (f64::from(self.face.glyph_hor_advance(gid).unwrap_or(0)) / self.unit).round() as i32;
        let mut g = OwnedGlyph { ch, face: self.which, advance: advance.clamp(0, 255) as u8, x0: 0, y0: 0, w: 0, h: 0, pixels: Vec::new() };
        if let Some(b) = bbox {
            if [b.x_min, b.x_max, b.y_min, b.y_max].iter().any(|&v| f64::from(v) % self.unit != 0.0) {
                off_grid.push(ch);
            }
            let left = (f64::from(b.x_min) / self.unit).floor() as i32;
            let right = (f64::from(b.x_max) / self.unit).ceil() as i32;
            let top = (f64::from(b.y_max) / self.unit).ceil() as i32;
            let bottom = (f64::from(b.y_min) / self.unit).floor() as i32;
            let mut set = Vec::new();
            for row in 0..(top - bottom) {
                for col in 0..(right - left) {
                    let x = (f64::from(left + col) + 0.5) * self.unit;
                    let y = (f64::from(top - row) - 0.5) * self.unit;
                    if inside(&e.edges, x, y) {
                        set.push((left + col, top - row - 1)); // (pixel column from the pen, pixel row: its bottom edge above the baseline)
                    }
                }
            }
            if let (Some(c0), Some(c1), Some(r0), Some(r1)) =
                (set.iter().map(|p| p.0).min(), set.iter().map(|p| p.0).max(), set.iter().map(|p| p.1).min(), set.iter().map(|p| p.1).max())
            {
                let (w, h) = (c1 - c0 + 1, r1 - r0 + 1);
                g.x0 = c0 as i8;
                g.y0 = (r1 + 1) as i8; // the top of the ink, above the baseline
                g.w = w as u8;
                g.h = h as u8;
                g.pixels = vec![false; (w * h) as usize];
                for (c, r) in set {
                    g.pixels[((r1 - r) * w + (c - c0)) as usize] = true;
                }
            }
        }
        if self.which == Face::FusionPixel12 {
            // Fusion Pixel stands one pixel higher than Cubic 11 and fills a 12 pixel advance from its left:
            // one pixel lower, and a full-width character one pixel right in Cubic 11's 13.
            g.y0 -= 1;
            if g.advance == EM as u8 {
                g.advance += 1;
                g.x0 += 1;
            }
        }
        Some(g)
    }
}

fn supplement(ch: char) -> Option<OwnedGlyph> {
    let &(_, advance, x0, y0, rows) = SUPPLEMENT.iter().find(|s| s.0 == ch)?;
    let w = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let pixels = rows.iter().flat_map(|r| (0..w).map(move |i| r.as_bytes().get(i) == Some(&b'#'))).collect();
    Some(OwnedGlyph { ch, face: Face::Supplement, advance, x0, y0, w: w as u8, h: rows.len() as u8, pixels })
}

fn find(name: &str) -> Option<PathBuf> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.ancestors().map(|a| a.join("design-preview/fonts").join(name)).find(|p| p.is_file())
}

fn fnv(data: &[u8]) -> u32 {
    meowpuut_glyph::glyphs::fnv1a(&[data])
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let out = arg("--out").map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/glyphs-cubic11.bin"), PathBuf::from);
    if let Some(chars) = arg("--show") {
        let data = std::fs::read(&out)?;
        let table = GlyphTable::parse(&data)?;
        for ch in chars.chars() {
            match table.get(ch) {
                Some(g) => {
                    println!("{ch} U+{:04X} {:?} advance {} ink at ({}, {}) {}x{}", u32::from(ch), g.face, g.advance, g.x0, g.y0, g.w, g.h);
                    for line in g.art() {
                        println!("  {line}");
                    }
                }
                None => println!("{ch} U+{:04X} missing", u32::from(ch)),
            }
        }
        return Ok(());
    }
    let cubic_path = arg("--cubic").map(PathBuf::from).or_else(|| find("Cubic_11.ttf")).ok_or("Cubic_11.ttf not found: pass --cubic")?;
    let fusion_path =
        arg("--fusion").map(PathBuf::from).or_else(|| find("fusion-pixel-12px-proportional-zh_hant.otf")).ok_or("Fusion Pixel not found: pass --fusion")?;
    let cubic_data = std::fs::read(&cubic_path)?;
    let fusion_data = std::fs::read(&fusion_path)?;
    let fonts = [Font::open(&cubic_data, Face::Cubic11)?, Font::open(&fusion_data, Face::FusionPixel12)?];
    println!("{} ({} bytes, fnv {:08x})", cubic_path.display(), cubic_data.len(), fnv(&cubic_data));
    println!("{} ({} bytes, fnv {:08x})", fusion_path.display(), fusion_data.len(), fnv(&fusion_data));

    // the repertoire, or (--all) every character either font maps
    let all = arg("--all");
    let chars: Vec<char> = if all.is_some() {
        let mut set = std::collections::BTreeSet::new();
        for f in &fonts {
            for sub in f.face.tables().cmap.iter().flat_map(|c| c.subtables) {
                if sub.is_unicode() {
                    sub.codepoints(|cp| {
                        if let Some(c) = char::from_u32(cp) {
                            set.insert(c);
                        }
                    });
                }
            }
        }
        set.extend(SUPPLEMENT.iter().map(|s| s.0));
        set.into_iter().collect()
    } else {
        repertoire()
    };

    let mut glyphs = Vec::new();
    let mut off_grid = Vec::new();
    let mut by_face: BTreeMap<Face, String> = BTreeMap::new();
    let mut missing = String::new();
    for &ch in &chars {
        // Cubic 11, then the supplement (which also stands in for a Fusion Pixel glyph made for vertical text), then Fusion Pixel
        let g = fonts[0].cut(ch, &mut off_grid).or_else(|| supplement(ch)).or_else(|| fonts[1].cut(ch, &mut off_grid));
        match g {
            Some(g) => {
                by_face.entry(g.face).or_default().push(ch);
                glyphs.push(g);
            }
            None => missing.push(ch),
        }
    }
    let data = encode(Metrics::CUBIC11, &glyphs);
    let table = GlyphTable::parse(&data)?;
    let target = all.map_or(out, PathBuf::from);
    std::fs::write(&target, &data)?;
    println!("wrote {} ({} glyphs, {} bytes)", target.display(), table.len(), data.len());
    for (face, list) in &by_face {
        if list.chars().count() <= 64 {
            println!("{face:?}: {} {list}", list.chars().count());
        } else {
            println!("{face:?}: {}", list.chars().count());
        }
    }
    if !off_grid.is_empty() {
        println!("off the pixel grid: {}", off_grid.iter().collect::<String>());
    }
    if !missing.is_empty() {
        println!("in no face: {missing}");
    }
    Ok(())
}
