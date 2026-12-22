//! A keyboard laid out in whole cells (`mew.cells` of a pack's manifest): a cell is a whole number of device pixels, and every
//! key, the bar and the page of candidates lie on cells. The skin gives the numbers and the app its keys; this places them.

use serde_json::Value;

type Result<T> = std::result::Result<T, String>;

/// Sizes in points and, unless said otherwise, in cells.
#[derive(Clone, Debug, PartialEq)]
pub struct Cells {
    /// Points of one cell: upright, on its side (rounded down to whole pixels), tablet.
    size: [f64; 3],
    /// The fewest cells across: a cell loses pixels until they fit.
    across: i32,
    /// Left free at both ends.
    margin: i32,
    /// The first one that leaves each row of keys `row` is taken, else the last.
    screens: Vec<Screen>,
    /// The spaces between keys tried, the wider key wins: phone, on its side, tablet.
    gaps: [[i32; 2]; 3],
    /// `[row, space]`: below a key when a row has at least so many.
    between: Vec<[i32; 2]>,
    tallest: i32,
    /// Times a column: shift and delete.
    wide: f64,
    /// The small keys of the last row: at least so many cells; times a column with ten, with more, and on a tablet.
    small: [f64; 4],
    /// Return: times a column, times the gap; times a column on a tablet.
    confirm: [f64; 3],
    nine: Nine,
    page: Page,
}

#[derive(Clone, Debug, PartialEq)]
struct Screen {
    h: i32,
    /// The glass: from the left, from the top, from the right, and its height.
    glass: [i32; 4],
    row: i32,
}

#[derive(Clone, Debug, PartialEq)]
struct Nine {
    /// The widest it gets: phone, tablet.
    across: [i32; 2],
    gap: i32,
    /// Columns the middle three are cut from.
    columns: f64,
    /// Shares of the width: small keys, return.
    small: f64,
    confirm: f64,
    /// The keys only a tablet has.
    tablet: i32,
}

#[derive(Clone, Debug, PartialEq)]
struct Page {
    /// The keys beside it.
    side: i32,
    /// The least a column is wide.
    word: i32,
    head: i32,
    /// The least a row is high, the same when only two fit, and the most.
    row: [i32; 3],
}

/// What the app asks with, in points.
#[derive(Clone, Copy, Debug)]
pub struct Ask<'a> {
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    /// 0 upright, 1 on its side, 2 tablet.
    pub idiom: usize,
    /// What the system keeps at the left and right.
    pub insets: [f64; 2],
    pub columns: i32,
    /// A keypad of five columns.
    pub nine: bool,
    /// Each row's way to lie: 0 centred, 1 filled, 2 its first and last key at the ends.
    pub rows: &'a [u8],
    pub keys: &'a [AskKey],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AskKey {
    pub row: u8,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Character = 0,
    Space = 1,
    Return = 2,
    Utility = 3,
    /// A key only a tablet has.
    Extra = 4,
}

impl Kind {
    pub fn from_u8(v: u8) -> Option<Self> {
        [Self::Character, Self::Space, Self::Return, Self::Utility, Self::Extra].get(usize::from(v)).copied()
    }
}

pub type Rect = [f32; 4];

/// In points.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub cell: f32,
    pub glass: Rect,
    /// Where the keys' part begins.
    pub deck: f32,
    /// Each key's frame and the part of the keys' area that is its own.
    pub keys: Vec<(Rect, Rect)>,
    /// The page of all candidates over the keys: its panel, its first word, columns, rows and the keys beside it.
    pub panel: Rect,
    pub word: Rect,
    pub grid: [i32; 2],
    pub side: [Rect; 4],
}

fn bad(what: &str) -> String {
    format!("mew.cells.{what}")
}

fn list<const N: usize>(v: &Value, name: &str, max: f64) -> Result<[f64; N]> {
    let l = v.as_array().filter(|l| l.len() == N).ok_or_else(|| bad(name))?;
    let mut out = [0.0; N];
    for (o, v) in out.iter_mut().zip(l) {
        *o = v.as_f64().filter(|v| (0.0..=max).contains(v)).ok_or_else(|| bad(name))?;
    }
    Ok(out)
}

fn whole<const N: usize>(v: &Value, name: &str) -> Result<[i32; N]> {
    let l = list::<N>(v, name, 600.0)?;
    if l.iter().any(|v| v.fract() != 0.0) { Err(bad(name)) } else { Ok(l.map(|v| v as i32)) }
}

fn only(v: &Value, name: &str, keys: &[&str]) -> Result<()> {
    let o = v.as_object().ok_or_else(|| bad(name))?;
    if o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k)) { Ok(()) } else { Err(bad(name)) }
}

/// Numbers of a request before its rows and keys, and of an answer before its keys.
const ASK: usize = 10;
const LAID: usize = 34;

impl Cells {
    /// [`Self::lay`] over plain numbers, for the hosts: `[width, height, scale, idiom, inset left, inset right, columns, nine,
    /// rows n, keys n]`, each row's way to lie, then each key's row and kind. The answer: `[cell, deck, columns, rows]`, the
    /// rects `x y w h` of the glass, the page's panel, its first word and its four side keys, two zeros, then each key's
    /// frame and own part.
    pub fn lay_numbers(&self, ask: &[f32]) -> Option<Vec<f32>> {
        let small = |v: f32| (v.fract() == 0.0 && (0.0..256.0).contains(&v)).then_some(v as usize);
        let (rows, keys) = (small(*ask.get(8)?)?, small(*ask.get(9)?)?);
        if ask.len() != ASK + rows + 2 * keys {
            return None;
        }
        let lie = ask[ASK..ASK + rows].iter().map(|v| small(*v).map(|v| v as u8)).collect::<Option<Vec<_>>>()?;
        let keys = ask[ASK + rows..].chunks_exact(2).map(|k| Some(AskKey { row: small(k[0])? as u8, kind: Kind::from_u8(small(k[1])? as u8)? })).collect::<Option<Vec<_>>>()?;
        let laid = self.lay(&Ask {
            width: f64::from(ask[0]),
            height: f64::from(ask[1]),
            scale: f64::from(ask[2]),
            idiom: small(ask[3])?,
            insets: [f64::from(ask[4]), f64::from(ask[5])],
            columns: small(ask[6])? as i32,
            nine: ask[7] != 0.0,
            rows: &lie,
            keys: &keys,
        })?;
        let mut out = vec![laid.cell, laid.deck, laid.grid[0] as f32, laid.grid[1] as f32];
        [laid.glass, laid.panel, laid.word].iter().chain(&laid.side).for_each(|r| out.extend(r));
        out.resize(LAID, 0.0);
        laid.keys.iter().for_each(|(f, hit)| out.extend(f.iter().chain(hit)));
        Some(out)
    }

    pub fn parse(v: &Value) -> Result<Self> {
        only(v, "", &["size", "across", "margin", "screens", "gaps", "between", "tallest", "wide", "small", "confirm", "nine", "page"])?;
        let one = |name: &str| whole::<1>(&Value::Array(vec![v[name].clone()]), name).map(|l| l[0]);
        let part = |name: &str, max: usize| v[name].as_array().filter(|l| (1..=max).contains(&l.len())).ok_or_else(|| bad(name));
        let size = list::<3>(&v["size"], "size", 8.0)?;
        let gaps = part("gaps", 3)?;
        let mut screens = Vec::new();
        for s in part("screens", 4)? {
            only(s, "screens", &["h", "glass", "row"])?;
            let [h, row] = whole::<2>(&Value::Array(vec![s["h"].clone(), s["row"].clone()]), "screens")?;
            screens.push(Screen { h, glass: whole(&s["glass"], "screens.glass")?, row });
        }
        let between = part("between", 8)?.iter().map(|b| whole::<2>(b, "between")).collect::<Result<Vec<_>>>()?;
        let (n, p) = (&v["nine"], &v["page"]);
        only(n, "nine", &["across", "gap", "columns", "small", "confirm", "tablet"])?;
        only(p, "page", &["side", "word", "head", "row"])?;
        let [gap, tablet] = whole::<2>(&Value::Array(vec![n["gap"].clone(), n["tablet"].clone()]), "nine")?;
        let [columns, small, confirm] = list::<3>(&Value::Array(vec![n["columns"].clone(), n["small"].clone(), n["confirm"].clone()]), "nine", 8.0)?;
        let [side, word, head] = whole::<3>(&Value::Array(vec![p["side"].clone(), p["word"].clone(), p["head"].clone()]), "page")?;
        let [wide] = list::<1>(&Value::Array(vec![v["wide"].clone()]), "wide", 8.0)?;
        let out = Self {
            size,
            across: one("across")?,
            margin: one("margin")?,
            screens,
            gaps: if gaps.len() == 3 { [whole(&gaps[0], "gaps")?, whole(&gaps[1], "gaps")?, whole(&gaps[2], "gaps")?] } else { return Err(bad("gaps")) },
            between,
            tallest: one("tallest")?,
            wide,
            small: list(&v["small"], "small", 600.0)?,
            confirm: list(&v["confirm"], "confirm", 8.0)?,
            nine: Nine { across: whole(&n["across"], "nine.across")?, gap, columns, small, confirm, tablet },
            page: Page { side, word, head, row: whole(&p["row"], "page.row")? },
        };
        let sound = size.iter().all(|s| *s >= 0.5) && out.tallest >= 4 && out.nine.columns >= 3.0 && word >= 4 && out.page.row.iter().all(|r| *r >= 4);
        if sound { Ok(out) } else { Err(bad("size")) }
    }

    /// Device pixels of one cell.
    fn pixels(&self, px: i32, scale: f64, idiom: usize) -> i32 {
        let ideal = self.size[idiom] * scale;
        let mut n = (if idiom == 1 { (ideal + 0.001).floor() } else { ideal.round() }).max(1.0) as i32;
        while n > 1 && px / n < self.across {
            n -= 1;
        }
        n
    }

    /// `None` for numbers no keyboard has.
    pub fn lay(&self, a: &Ask<'_>) -> Option<Laid> {
        let sizes = [a.width, a.height].iter().all(|v| (40.0..=4096.0).contains(v)) && (1.0..=4.0).contains(&a.scale);
        let insets = a.insets.iter().all(|v| (0.0..=a.width / 4.0).contains(v));
        if !sizes || !insets || a.idiom > 2 || a.rows.is_empty() || a.rows.len() > 8 || !(1..=16).contains(&a.columns) {
            return None;
        }
        let px = (a.width * a.scale).round() as i32;
        let n = self.pixels(px, a.scale, a.idiom);
        let cells = |pt: f64| (pt * a.scale).round() as i32 / n;
        let (w, h) = (cells(a.width), cells(a.height));
        let (x0, x1) = (cells(a.insets[0]), w - cells(a.insets[1]));
        let lines = a.rows.len() as i32;
        let tablet = a.idiom == 2;

        let pitch_of = |s: &Screen| (h - s.h - 4) / lines;
        let screen = self.screens.iter().find(|s| pitch_of(s) >= s.row).or(self.screens.last())?;
        let deck = screen.h + 3;
        let pitch = pitch_of(screen).max(4);
        let between = self.between.iter().find(|b| pitch >= b[0]).or(self.between.last())?[1];
        let cap = (pitch - between).clamp(2, self.tallest);
        let row_y = |r: i32| deck + 1 + r * pitch;

        let room = x1 - x0 - 2 * self.margin;
        let [g0, g1] = self.gaps[a.idiom].map(|g| (g, (room - (a.columns - 1) * g) / a.columns));
        let (g, col) = if g1.1 > g0.1 { g1 } else { g0 };
        let used = a.columns * col + (a.columns - 1) * g;
        let x = x0 + self.margin + ((room - used) >> 1);
        let end = x + used;
        let wide = times(f64::from(col), self.wide);

        let mut frames: Vec<[i32; 4]> = Vec::with_capacity(a.keys.len());
        for (r, lie) in a.rows.iter().enumerate() {
            let row: Vec<Kind> = a.keys.iter().filter(|k| usize::from(k.row) == r).map(|k| k.kind).collect();
            let last = r + 1 == a.rows.len();
            let spans = if a.nine {
                self.nine_row(&row, last, x0, x1, tablet)
            } else if last && row.contains(&Kind::Space) {
                let share = if tablet { self.small[3] } else if a.columns > 10 { self.small[2] } else { self.small[1] };
                let small = times(f64::from(col), share).max(self.small[0] as i32);
                let ret = if tablet { times(f64::from(col), self.confirm[2]) } else { (f64::from(col) * self.confirm[0] + f64::from(g) * self.confirm[1]).round() as i32 };
                // The space bar keeps two columns, whatever the last row holds.
                let smalls = row.iter().filter(|k| !matches!(k, Kind::Space | Kind::Return)).count() as i32;
                let most = (used - ret - 2 * col - (row.len() as i32 - 1) * g) / smalls.max(1);
                spread(x, end, g, &row.iter().map(|k| match k { Kind::Space => 0, Kind::Return => ret, _ => small.min(most).max(4) }).collect::<Vec<_>>())
            } else if row.len() as i32 == a.columns && *lie == 1 {
                spread(x, end, g, &vec![col; row.len()])
            } else if *lie == 2 && row.len() > 2 {
                let inner = row.len() as i32 - 2;
                let iw = inner * col + (inner - 1) * g;
                let ix = x0 + ((x1 - x0 - iw) >> 1);
                let s = wide.min(ix - x - 2 * g).max(4);
                let mut out = vec![(x, s)];
                out.extend(spread(ix, ix + iw, g, &vec![col; inner as usize]));
                out.push((end - s, s));
                out
            } else if *lie == 1 && row.contains(&Kind::Character) {
                spread(x, end, g, &row.iter().map(|k| if *k == Kind::Character { 0 } else { wide }).collect::<Vec<_>>())
            } else if *lie == 1 {
                spread(x, end, g, &vec![0; row.len()])
            } else {
                let iw = row.len() as i32 * col + (row.len() as i32 - 1) * g;
                let ix = x0 + ((x1 - x0 - iw) >> 1);
                spread(ix, ix + iw, g, &vec![col; row.len()])
            };
            frames.extend(spans.iter().map(|&(x, w)| [x, row_y(r as i32), w.max(1), cap]));
        }
        if frames.len() != a.keys.len() {
            return None;
        }

        // Pixels that fill no cell: half at each end, the odd one and those below at the right and the foot.
        let (cell, left) = (f64::from(n) / a.scale, f64::from((px - w * n) / 2) / a.scale);
        let at = |[x, y, w, h]: [i32; 4]| [left + f64::from(x) * cell, f64::from(y) * cell, f64::from(w) * cell, f64::from(h) * cell].map(|v| v as f32);
        let keys = frames.iter().enumerate().map(|(i, f)| {
            let row = a.keys[i].row;
            let mid = |p: [i32; 4], q: [i32; 4]| left + f64::from(p[0] + p[2] + q[0]) * 0.5 * cell;
            let l = if i > 0 && a.keys[i - 1].row == row { mid(frames[i - 1], *f) } else { 0.0 };
            let r = if i + 1 < frames.len() && a.keys[i + 1].row == row { mid(*f, frames[i + 1]) } else { a.width };
            let foot = |r: i32| (f64::from(row_y(r)) + f64::from(cap) + f64::from(pitch - cap) * 0.5) * cell;
            let t = if row == 0 { f64::from(deck) * cell } else { foot(i32::from(row) - 1) };
            let b = if i32::from(row) + 1 == lines { a.height } else { foot(i32::from(row)) };
            (at(*f), [l, t, r - l, b - t].map(|v| v as f32))
        });

        let p = &self.page;
        let pw = x1 - x0 - p.side - 7;
        let cols = ((pw - 10) / p.word).max(1);
        let (top, tall) = (deck + p.head + 2, h - 5 - deck - p.head - 2);
        let rows = if tall / p.row[0] > 2 { tall / p.row[0] } else { tall / p.row[1] }.max(1);
        let [l, t, r, gh] = screen.glass;
        Some(Laid {
            cell: cell as f32,
            glass: at([x0 + l, t, x1 - r - x0 - l, gh]),
            deck: (f64::from(deck) * cell) as f32,
            keys: keys.collect(),
            panel: at([x0 + self.margin, deck, pw, h - deck - 4]),
            word: at([x0 + self.margin + 5, top, (pw - 10) / cols, (tall / rows).min(p.row[2])]),
            grid: [cols, rows],
            side: core::array::from_fn(|i| {
                let pitch = (h - deck - 1) / 4;
                at([x1 - p.side - 2, deck + 1 + i as i32 * pitch, p.side, (pitch - between).clamp(2, self.tallest)])
            }),
        })
    }

    fn nine_row(&self, row: &[Kind], last: bool, x0: i32, x1: i32, tablet: bool) -> Vec<(i32, i32)> {
        let n = &self.nine;
        let w = (x1 - x0 - 2 * self.margin).min(n.across[usize::from(tablet)]);
        let x = x0 + ((x1 - x0 - w) >> 1);
        let widths: Vec<i32> = if last {
            row.iter().map(|k| match k {
                Kind::Space => 0,
                Kind::Return => times(f64::from(w), n.confirm),
                Kind::Extra => n.tablet,
                _ => times(f64::from(w), n.small),
            }).collect()
        } else {
            let mid = (f64::from(w - 4 * n.gap) / n.columns).floor() as i32;
            let side = (w - 4 * n.gap - 3 * mid) / 2;
            (0..row.len()).map(|i| match i { 0 => side, 2 => 0, i if i + 1 == row.len() => side, _ => mid }).collect()
        };
        spread(x, x + w, n.gap, &widths)
    }
}

fn times(v: f64, by: f64) -> i32 {
    (v * by).round() as i32
}

/// Keys from `x` to `end`. A width of 0 takes what is left; several share it, the first ones one cell wider.
fn spread(mut x: i32, end: i32, g: i32, widths: &[i32]) -> Vec<(i32, i32)> {
    let free = widths.iter().filter(|w| **w == 0).count() as i32;
    let left = (end - x - (widths.len() as i32 - 1) * g - widths.iter().sum::<i32>()).max(0);
    let mut extra = if free > 0 { left % free } else { 0 };
    widths.iter().map(|&w| {
        let w = if w > 0 {
            w
        } else {
            extra -= 1;
            left / free + i32::from(extra >= 0)
        };
        let at = (x, w);
        x += w + g;
        at
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: &str = r#"{"size":[1.6666667,1.6666667,2],"across":212,"margin":2,
        "screens":[{"h":46,"glass":[5,24,5,22],"row":22},{"h":27,"glass":[4,4,110,22],"row":0}],
        "gaps":[[3,2],[3,2],[5,4]],"between":[[30,5],[26,4],[19,3],[0,2]],"tallest":32,"wide":1.45,"small":[27,1.45,1.55,1],
        "confirm":[2.3,1.25,1.6],"nine":{"across":[276,300],"gap":3,"columns":4.4,"small":0.135,"confirm":0.177,"tablet":26},
        "page":{"side":29,"word":39,"head":20,"row":[23,21,27]}}"#;

    /// `c` a character, `s` space, `r` return, `u` the small keys.
    fn board(rows: &[&str]) -> Vec<AskKey> {
        let kind = |c| match c { 'c' => Kind::Character, 's' => Kind::Space, 'r' => Kind::Return, _ => Kind::Utility };
        rows.iter().enumerate().flat_map(|(r, s)| s.chars().map(move |c| AskKey { row: r as u8, kind: kind(c) })).collect()
    }

    /// Against the design's own numbers (`design-preview/skins-2027/像素/src/layout.js`): `[x, y, w]` of some keys.
    #[test]
    fn keys_lie_where_the_design_puts_them() {
        let spec = Cells::parse(&serde_json::from_str(SPEC).unwrap()).unwrap();
        let abc = board(&["cccccccccc", "ccccccccc", "ucccccccu", "uusr"]);
        let zhuyin = board(&["ccccccccccc", "cccccccccc", "cccccccccc", "ccccccccccc", "uusr"]);
        let nine = board(&["ccccu", "ccccu", "ccccu", "uusur"]);
        let symbols = board(&["cccccccccc", "cccccccccc", "ucccccu", "uuusr"]);
        let phone = Ask { width: 241.0 * 5.0 / 3.0, height: 179.0 * 5.0 / 3.0, scale: 3.0, idiom: 0, insets: [0.0; 2], columns: 10, nine: false, rows: &[0, 0, 2, 1], keys: &abc };
        let side = Ask { width: 524.0 * 5.0 / 3.0, height: 121.0 * 5.0 / 3.0, idiom: 1, insets: [60.0; 2], ..phone };
        type Want<'a> = (Ask<'a>, i32, i32, [i32; 4], &'a [(usize, [i32; 3])], [i32; 4], [i32; 2]);
        let cases: [Want<'_>; 5] = [
            (phone, 49, 27, [5, 24, 231, 22], &[(0, [2, 50, 21]), (9, [218, 50, 21]), (10, [14, 82, 21]), (19, [2, 114, 30]), (20, [38, 114, 21]), (27, [209, 114, 30]), (29, [35, 146, 30]), (30, [68, 146, 116]), (31, [187, 146, 52])], [7, 71, 39, 25], [5, 4]),
            (side, 30, 19, [40, 4, 338, 22], &[(0, [38, 31, 43]), (19, [38, 75, 62]), (20, [105, 75, 43]), (30, [166, 97, 217]), (31, [385, 97, 101])], [43, 52, 40, 21], [10, 3]),
            (Ask { height: 187.0 * 5.0 / 3.0, columns: 11, rows: &[1, 0, 0, 1, 1], keys: &zhuyin, ..phone }, 49, 23, [5, 24, 231, 22], &[(0, [6, 50, 19]), (11, [16, 77, 19]), (41, [216, 131, 19]), (42, [6, 158, 29]), (44, [68, 158, 119]), (45, [189, 158, 46])], [7, 71, 39, 27], [5, 4]),
            (Ask { nine: true, rows: &[1; 4], keys: &nine, ..phone }, 49, 27, [5, 24, 231, 22], &[(0, [2, 50, 36]), (2, [95, 50, 51]), (4, [203, 50, 36]), (15, [2, 146, 32]), (17, [72, 146, 87]), (19, [197, 146, 42])], [7, 71, 39, 25], [5, 4]),
            (Ask { rows: &[0, 0, 1, 1], keys: &symbols, ..phone }, 49, 27, [5, 24, 231, 22], &[(20, [2, 114, 30]), (21, [35, 114, 32]), (26, [209, 114, 30]), (30, [101, 146, 83]), (31, [187, 146, 52])], [7, 71, 39, 25], [5, 4]),
        ];
        for (n, (ask, deck, cap, glass, some, word, grid)) in cases.into_iter().enumerate() {
            let laid = spec.lay(&ask).unwrap();
            let cells = |r: Rect| r.map(|v| {
                let c = v / laid.cell;
                assert!((c - c.round()).abs() < 1e-2, "{n}: {c} is no whole cell");
                c.round() as i32
            });
            assert_eq!((cells(laid.glass), (laid.deck / laid.cell).round() as i32, cells(laid.word), laid.grid), (glass, deck, word, grid), "{n}");
            for &(i, [x, y, w]) in some {
                assert_eq!(cells(laid.keys[i].0), [x, y, w, cap], "{n}: key {i}");
            }
            // The keys' own parts cover the deck once.
            let area: f32 = laid.keys.iter().map(|k| k.1[2] * k.1[3]).sum();
            let whole = ask.width as f32 * (ask.height as f32 - laid.deck);
            assert!((area - whole).abs() < 1.0, "{n}: {area} of {whole}");
        }
    }

    #[test]
    fn numbers_out_of_range_are_refused() {
        let mut v: Value = serde_json::from_str(SPEC).unwrap();
        v["tallest"] = 0.into();
        assert!(Cells::parse(&v).is_err());
    }
}
