//! `legend: cells …`: every letter Core sets lies on whole cells, one bit a cell, and changes at once. The theme brings
//! the legends it draws itself (`legend: cut …`); any other character is the pixel type at its own 12.

use meowpuut_glyph::{page::advance, GlyphTable};
use meowpuut_script::drawlist::steps::{Phase, StepPose};

use super::ugc::overrides::matches_key;
use super::ugc::Words;
use super::*;

type Pair = (u32, u32);

#[derive(Clone, Debug, Default)]
pub(crate) struct Cells {
    /// The number parameter the host says the cell in (points), and what it said.
    param: String,
    pub cell: f32,
    /// `[cap height, side, sink]`: the first one a cap is at least as high as. The legend's middle is the face's, the cap
    /// without its side; a key goes down by its sink.
    foot: Vec<[i32; 3]>,
    /// After the finger leaves: for so many ms so many cells down.
    up: Vec<(f32, i32)>,
    /// The corner mark: from the right and from the top, and its colour.
    marks: (i32, i32, Pair),
    /// What lies behind a mark of the waiting bar and a word of the panel: its edge and its face. The edge also dots the
    /// spaces between the bar's words.
    chips: Option<(Pair, Pair)>,
    cuts: Vec<Cut>,
}

/// A legend of the theme's own. `name`: the label it stands for, a key (`shift`, `emoji` …), or `~` and a corner mark.
#[derive(Clone, Debug)]
struct Cut {
    name: String,
    top: i32,
    cols: u8,
    rows: u8,
    bits: Vec<u8>,
}

const CUTS_MAX: usize = 160;
/// Rows of a line of type, and how far below its top the baseline lies.
const LINE: i32 = 13;
const BASELINE: i32 = 10;
/// Cells between two full-width characters.
const GAP: i32 = 1;

fn bad(tok: &str) -> LineProblem {
    LineProblem::UnknownValue(tok.into())
}

fn int(tok: &str) -> Result<i32, LineProblem> {
    tok.parse().ok().filter(|v| (-64..=2000).contains(v)).ok_or_else(|| bad(tok))
}

impl Cells {
    /// `cells <param> foot <h:side:sink> … up <ms:cells> … marks <right> <top> #light / #dark
    /// chips #edge / #edge #face / #face`
    pub(crate) fn parse(w: &mut Words<'_>) -> Result<Self, LineProblem> {
        let mut c = Self { param: w.value("cells")?.to_string(), cell: 5.0 / 3.0, ..Self::default() };
        while let Some(word) = w.next() {
            match word {
                "foot" => {
                    while let Some(tok) = w.peek().filter(|t| t.contains(':')) {
                        w.next();
                        let v = tok.split(':').map(int).collect::<Result<Vec<_>, _>>()?;
                        c.foot.push(v.try_into().map_err(|_| bad(tok))?);
                    }
                }
                "up" => {
                    while let Some((ms, by)) = w.peek().and_then(|t| t.split_once(':')) {
                        w.next();
                        c.up.push((int(ms)? as f32, int(by)?));
                    }
                }
                "marks" => c.marks = (int(w.value("marks")?)?, int(w.value("marks")?)?, w.hex_pair("marks")?),
                "chips" => c.chips = Some((w.hex_pair("chips")?, w.hex_pair("chips")?)),
                other => return Err(bad(other)),
            }
        }
        Ok(c)
    }

    /// `cut <name> <top> <cols> <rows in hex, the first bit the leftmost>`
    pub(crate) fn cut(&mut self, w: &mut Words<'_>) -> Result<(), LineProblem> {
        let name = w.value("cut")?.to_string();
        let top = int(w.value("cut")?)?;
        let cols = int(w.value("cut")?)?;
        let hex = w.value("cut")?;
        let row = usize::try_from(cols).ok().filter(|c| (1..=32).contains(c)).ok_or_else(|| bad(&name))?.div_ceil(8) * 2;
        let rows = hex.len() / row;
        if !hex.is_ascii() || hex.len() % row != 0 || !(1..=24).contains(&rows) || self.cuts.len() == CUTS_MAX {
            return Err(bad(hex));
        }
        let cols = cols as usize;
        let mut bits = vec![0u8; (cols * rows).div_ceil(8)];
        for r in 0..rows {
            for c in 0..cols {
                let byte = r * row + c / 8 * 2;
                let byte = u8::from_str_radix(&hex[byte..byte + 2], 16).map_err(|_| bad(hex))?;
                if byte & (0x80 >> (c % 8)) != 0 {
                    let i = r * cols + c;
                    bits[i / 8] |= 0x80 >> (i % 8);
                }
            }
        }
        self.cuts.push(Cut { name, top, cols: cols as u8, rows: rows as u8, bits });
        Ok(())
    }

    /// What the host says the cell is.
    pub(crate) fn size(&mut self, params: &ParamOverrides) {
        if let Some(ParamValue::Num(v)) = params.values.iter().find(|(n, _)| *n == self.param).map(|p| &p.1) {
            self.cell = (*v as f32).clamp(0.5, 8.0);
        }
    }

    fn named(&self, name: &str) -> Option<&Cut> {
        self.cuts.iter().find(|c| c.name == name)
    }

    /// `[side, sink]` of a cap of `h` cells.
    fn foot(&self, k: &KeyMetric) -> (i32, i32) {
        let h = (k.h / self.cell).round() as i32;
        let cap = matches!(k.role, KeyRole::Character | KeyRole::Utility | KeyRole::Accent | KeyRole::Space);
        self.foot.iter().find(|f| cap && h >= f[0]).map_or((0, 0), |f| (f[1], f[2]))
    }

    /// Opens the scope a key's legend jumps in; the caller pops it when true.
    pub(crate) fn open_steps(&self, enc: &mut Encoder, index: usize, k: &KeyMetric) -> bool {
        let sink = self.foot(k).1;
        if sink == 0 || !enc.push() {
            return false;
        }
        let step = |phase, at, by: i32| Pose::Step(StepPose { key: index as u16, phase, at, shift: (0.0, by as f32 * self.cell), alpha: (1.0, 1.0) });
        enc.pose(&step(Phase::Down, (0.0, StepPose::ON), sink));
        let mut from = 0.0;
        for &(ms, by) in &self.up {
            enc.pose(&step(Phase::Up, (from, from + ms), by));
            from += ms;
        }
        true
    }

    fn put(&self, enc: &mut Encoder, c: &Cut, (x, y): (f32, f32), ink: u32) {
        enc.pixel_bits(x, y + c.top as f32 * self.cell, self.cell, ink, 0, c.cols, c.rows, 0, 0, &c.bits);
    }

    /// The legend of `k` and its corner mark.
    pub(crate) fn legend(&self, enc: &mut Encoder, k: &KeyMetric, label: &str, ink: u32, dark: bool) {
        let c = self.cell;
        let (w, h) = ((k.w / c).round() as i32, (k.h / c).round() as i32);
        let at = |x: i32, y: i32| (k.x + x as f32 * c, k.y + y as f32 * c);
        let (top, mid) = ((h - self.foot(k).0 - LINE) >> 1, w >> 1);
        let letters = matches!(k.role, KeyRole::Character | KeyRole::Panel);
        let digit = label.len() == 1 && label.as_bytes()[0].is_ascii_digit();
        let one = self.named(label).or_else(|| self.cuts.iter().find(|c| k.icon_id != 0 && matches_key(&c.name, k)));
        let spelt = || label.chars().map(|ch| self.named(ch.encode_utf8(&mut [0; 4]))).collect::<Option<Vec<_>>>();
        let run = match one {
            Some(c) => Some(vec![c]),
            None if letters || digit => spelt().filter(|r| !r.is_empty()),
            None => None,
        };
        if let Some(run) = run {
            let wide: i32 = run.iter().map(|c| i32::from(c.cols) + 1).sum::<i32>() - 1;
            let mut x = match k.hint.is_empty() {
                false if wide + 14 > w => 2,
                false if wide > 30 => mid - (wide >> 1) - 3,
                _ => mid - (wide >> 1),
            };
            for c in run {
                self.put(enc, c, at(x, top), ink);
                x += i32::from(c.cols) + 1;
            }
        } else if k.icon_id == 0 && !label.is_empty() {
            let table = GlyphTable::builtin();
            let mut chars = label.chars();
            let lone = match (chars.next(), chars.next()) {
                (Some(ch), None) => table.get(ch).filter(|g| g.w > 0),
                _ => None,
            };
            // One character stands by its ink, and is a cell bolder unless its strokes lie too close.
            let x = lone.as_ref().map_or_else(|| mid - (width(label, 0) >> 1), |g| mid - ((i32::from(g.w) + 1) >> 1) - i32::from(g.x0));
            let bold = label.chars().nth(1).is_none() && (letters && !"#%@€&$".contains(label) || "，。？".contains(label));
            for dx in 0..=i32::from(bold) {
                self.type_run(enc, label, at(x + dx, top), ink, 0, f32::INFINITY);
            }
        }
        if let Some(mark) = (!k.hint.is_empty()).then(|| self.named(&format!("~{}", k.hint))).flatten() {
            let (right, down, colour) = self.marks;
            self.put(enc, mark, at(w - right - i32::from(mark.cols), down), if dark { colour.1 } else { colour.0 });
        }
    }

    /// The chip a word or a mark lies on.
    pub(crate) fn chip(&self, enc: &mut Encoder, c: &CandidateItem, dark: bool) {
        let Some((edge, face)) = self.chips.map(|(e, f)| if dark { (e.1, f.1) } else { (e.0, f.0) }) else { return };
        let (w, h) = ((c.w / self.cell).round(), (c.h / self.cell).round());
        let mut r = |x: f32, y: f32, w: f32, h: f32, ink| enc.rect(c.x + x * self.cell, c.y + y * self.cell, w * self.cell, h * self.cell, ink, FillOpts::default());
        r(2.0, 0.0, w - 4.0, h, edge);
        r(1.0, 1.0, w - 2.0, h - 2.0, edge);
        r(0.0, 2.0, w, h - 4.0, edge);
        r(2.0, 1.0, w - 4.0, h - 2.0, face);
        r(1.0, 2.0, w - 2.0, h - 4.0, face);
    }

    /// The dotted line over a word of a panel one word wide.
    pub(crate) fn rule(&self, enc: &mut Encoder, c: &CandidateItem, dark: bool) {
        let Some((edge, _)) = self.chips else { return };
        for x in (2..(c.w / self.cell).round() as i32 - 2).step_by(2) {
            enc.rect(c.x + x as f32 * self.cell, c.y - self.cell, self.cell, self.cell, if dark { edge.1 } else { edge.0 }, FillOpts::default());
        }
    }

    /// Three dots in the space before a word of the bar.
    pub(crate) fn dots(&self, enc: &mut Encoder, c: &CandidateItem, dark: bool) {
        let Some((edge, _)) = self.chips else { return };
        for y in [5.0, 8.0, 11.0] {
            enc.rect(c.x - 3.0 * self.cell, c.y + y * self.cell, self.cell, self.cell, if dark { edge.1 } else { edge.0 }, FillOpts::default());
        }
    }

    /// A word in the box the host laid for it.
    /// A letter that would run past `end`, where the row stops, is left out whole: half a pixel letter reads as another.
    pub(crate) fn word(&self, enc: &mut Encoder, c: &CandidateItem, ink: u32, scale: f32, end: f32) {
        let (w, h) = ((c.w / self.cell).round() as i32, (c.h / self.cell).round() as i32);
        let snap = |v: f32| (v * scale).round() / scale;
        let x = ((w - width(&c.text, GAP)) >> 1) - i32::from(!c.secondary);
        let at = (snap(c.x) + x as f32 * self.cell, snap(c.y) + ((h - LINE) >> 1) as f32 * self.cell);
        if c.text.chars().any(emoji) {
            if c.x + c.w * 0.5 + 6.0 * self.cell > end {
                return;
            }
            // Pictures keep their own face and colours.
            centred_text(enc, &c.text, c.x + c.w * 0.5, c.y + c.h * 0.5, 12.0 * self.cell, ink, 1, 1, 0, false);
        } else {
            self.type_run(enc, &c.text, at, ink, GAP, end);
        }
    }

    /// `text` from its top left. What the built-in type lacks is the host's own pixel face.
    fn type_run(&self, enc: &mut Encoder, text: &str, (x, y): (f32, f32), ink: u32, gap: i32, end: f32) {
        let (table, c) = (GlyphTable::builtin(), self.cell);
        let mut lacking = Vec::new();
        let mut pen = 0;
        for ch in text.chars() {
            if x + (pen + advance(&table, ch) as i32) as f32 * c > end {
                break;
            }
            match table.get(ch) {
                Some(g) if g.w > 0 => {
                    let (cols, rows) = (u32::from(g.w), u32::from(g.h));
                    let mut bits = vec![0u8; ((cols * rows) as usize).div_ceil(8)];
                    for i in (0..cols * rows).filter(|i| g.bit(i % cols, i / cols)) {
                        bits[i as usize / 8] |= 0x80 >> (i % 8);
                    }
                    let (gx, gy) = (pen + i32::from(g.x0), BASELINE - i32::from(g.y0));
                    enc.pixel_bits(x + gx as f32 * c, y + gy as f32 * c, c, ink, 0, g.w, g.h, 0, 0, &bits);
                }
                Some(_) => {}
                // A host's cell begins 9 rows above the baseline.
                None => lacking.push((u32::from(ch), x + pen as f32 * c, y + (BASELINE - 9) as f32 * c)),
            }
            pen += pitch(&table, ch, gap);
        }
        enc.glyph_run(12.0 * c, ink, 0, 1, 4, 1, 0, false, 0.0, &lacking);
    }
}

fn emoji(ch: char) -> bool {
    matches!(u32::from(ch), 0x1F000..=0x1FAFF | 0xFE0F)
}

fn pitch(table: &GlyphTable<'_>, ch: char, gap: i32) -> i32 {
    let a = advance(table, ch) as i32;
    if a >= 11 { a + gap } else { a }
}

/// Cells `text` is wide, without the space after its last character.
fn width(text: &str, gap: i32) -> i32 {
    let table = GlyphTable::builtin();
    let last = text.chars().next_back().map_or(0, |ch| pitch(&table, ch, gap) - pitch(&table, ch, 0));
    text.chars().map(|ch| pitch(&table, ch, gap)).sum::<i32>() - last - 1
}

/// Cells a word of candidates takes (`mkd_cells_word`).
#[must_use]
pub fn word_cells(text: &str) -> i32 {
    width(text, GAP).max(0)
}
