//! What the companion app's pages draw besides the places themselves (the prototypes `design-preview/pc/b-scroll`
//! `scroll.js` and `design-preview/pc/c-porch` `porch.*.js`): the pixel type of their labels, the hand-cut letters, the
//! stamps, the seals, the rollers, the bands of cloud (霞) between two places, the edge a picture thins out at, and a
//! range of mountains set in the land's own type ([`range`], the prototype's `rangeP`).
//!
//! Everything is in points, drawn into a [`Sink`] (or a [`Canvas`] where there is type or an antialiased shape), so a
//! picture drawn a tile at a time meets itself without a seam: nothing here depends on where a canvas begins.
//!
//! The paper skins' own shapes are here too where the prototype draws them with the same functions as 字景's (its
//! `paperSeal` and the paper branch of `roller`): antialiased, from four by four samples a device pixel. The type is
//! always the pixel face (俐方體 11 at 12 px × a whole number), in every skin.

use crate::glyphs::GlyphTable;
use crate::noise::{bayer, h2, n1, n2, q, round};
use crate::pools::Pools;
use crate::raster::{over_premultiplied, premultiply, Canvas};
use crate::scape::paint_loose_cell;
use crate::sink::Sink;
use crate::theme::Colors;
use crate::world::World;

/// Every word the pages set in the pixel face (the scroll's dates and labels, the 引首's, the keyboard's map, the
/// guide's): [`crate::glyphs::repertoire`] bakes them into the table, so a page never asks a font.
pub const TEXT: &str = concat!(
    "一二三四五六七八九十月年日今天·—　",
    "更早的路已經捲起來了",
    "冬至聖誕節新年情人節春節貓之日元宵端午國際貓日七夕中秋萬聖節",
    "還沒遇見到過次？清晨白天傍晚晚上深夜小丘山坡山高山雪峰百字內百字起五百起千五起四千起米米莫莫莫",
    "首頁鍵盤設定鍵盤衣櫥行旅爪印本生活照路牌試打收起快捷鍵放開，回到鍵盤⌘",
    "。下不也交亮什以任何你個入全兩再出分加去只可台哪問喵在地大太好就帶常平幾廊式後得怎成我扇才把拼按換撲數文方是時景會有條標注游灣片玻現璃用登皮看程空穿系給統線縫繁能膚落著裡要記走跟輸這進選邊那都重鎖門陽隨雲音預體麼（）＋：",
);

/// A colour mixed toward another, `t` of the way (the prototype's `mix`).
#[must_use]
pub fn mix(a: u32, b: u32, t: f64) -> u32 {
    crate::night::mix(a, b, t)
}

/// One of the places' own inks by name, by day or by night; the plain ink when there is none.
#[must_use]
pub fn hue_or(name: &str, dark: bool, ink: u32) -> u32 {
    crate::scenes::hue(name, dark).unwrap_or(ink)
}

/// The skin's own colours for a page, beside the picture's [`Colors`] (the prototype's `SKINS[…].L` / `.D`): its paper
/// and second paper (the mounting silk between months, the foot of a cut), its ink, its muted ink, its vermilion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tokens {
    pub paper: u32,
    pub paper2: u32,
    pub ink: u32,
    pub mute: u32,
    pub red: u32,
}

impl Tokens {
    /// 字景 (No.04): the page wears the pictures' own paper, ink and vermilion ([`Colors`]: the prototypes' `colour()`,
    /// Android's, this crate's), so a page and a picture on it meet without an edge, and the page takes its CSS from
    /// here. The prototypes' skin table has #EFE6DE / #101010 for the page beside #ECE8DC / #151413 for the pictures
    /// (they only ever meet at a ruled line there); those first two are the iPhone's 16-bit-exact neighbours of the
    /// pictures' colours, which a page drawn at 32 bits does not need. `paper2` (the mounting silk, the foot of a cut)
    /// and `mute` are the skin's own.
    #[must_use]
    pub fn glyph(dark: bool) -> Self {
        let c = Colors::of(dark);
        if dark {
            Self { paper: c.paper, paper2: 0xFF1B_1A18, ink: c.ink, mute: 0xFF7A_756B, red: c.red }
        } else {
            Self { paper: c.paper, paper2: 0xFFE7_DDD2, ink: c.ink, mute: 0xFF7D_766B, red: c.red }
        }
    }

    /// 日常玻璃 (No.01), the default skin: the paper world.
    #[must_use]
    pub fn current(dark: bool) -> Self {
        if dark {
            Self { paper: 0xFF2A_2326, paper2: 0xFF20_1A1D, ink: 0xFFF5_EFE9, mute: 0xFFB9_AEAA, red: 0xFFFF_917A }
        } else {
            Self { paper: 0xFFFA_F2E6, paper2: 0xFFEF_E0CE, ink: 0xFF3A_3334, mute: 0xFF6B_5F60, red: 0xFFB8_2E1F }
        }
    }

    /// The muted ink c-porch's pictures use (its `tone().mute`), with the picture's colours.
    #[must_use]
    pub fn porch(dark: bool) -> Self {
        let c = Colors::of(dark);
        Self { paper: c.paper, paper2: c.paper, ink: c.ink, mute: if dark { 0xFF7A_756B } else { 0xFF7D_766B }, red: c.red }
    }
}

// ---- a sink that moves what is drawn ----------------------------------------------------------------------------------

/// Draws into `inner` moved by (`dx`, `dy`) points: a picture laid out in its own coordinates placed on a page.
pub struct Offset<'a> {
    pub inner: &'a mut dyn Sink,
    pub dx: f64,
    pub dy: f64,
}

impl Sink for Offset<'_> {
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: u32) {
        self.inner.rect(x + self.dx, y + self.dy, w, h, color);
    }

    fn text(&mut self, ch: char, cx: f64, cy: f64, size: i32, mono: bool, color: u32, weight: u16) {
        self.inner.text(ch, cx + self.dx, cy + self.dy, size, mono, color, weight);
    }

    fn erase(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.inner.erase(x + self.dx, y + self.dy, w, h);
    }

    fn layer_end(&mut self) {
        self.inner.layer_end();
    }
}

// ---- pixel type ---------------------------------------------------------------------------------------------------------

/// How a label is set: its ink, the halo round it (every bit within √10 bits of a set one), its size as a multiple
/// of 12 px (1 or 2), and whether `x` is its middle rather than its left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Type {
    pub ink: u32,
    pub halo: Option<u32>,
    pub scale: i32,
    pub centre: bool,
}

impl Type {
    /// Plain 12 px type in `ink`, left-aligned, no halo.
    #[must_use]
    pub fn ink(ink: u32) -> Self {
        Self { ink, halo: None, scale: 1, centre: false }
    }

    #[must_use]
    pub fn halo(self, halo: u32) -> Self {
        Self { halo: Some(halo), ..self }
    }

    #[must_use]
    pub fn big(self) -> Self {
        Self { scale: 2, ..self }
    }

    #[must_use]
    pub fn centre(self) -> Self {
        Self { centre: true, ..self }
    }
}

/// How far the pen moves past `ch` at 12 px, in points: the table's advance, else half an em for ASCII and a whole
/// one for anything else.
#[must_use]
pub fn advance(glyphs: &GlyphTable, ch: char) -> f64 {
    glyphs.get(ch).map_or(if ch.is_ascii() { 6.0 } else { 12.0 }, |g| f64::from(g.advance))
}

/// The width of `text` set at 12 px × `scale` (c-porch's `textW`).
#[must_use]
pub fn text_width(glyphs: &GlyphTable, text: &str, scale: i32) -> f64 {
    text.chars().map(|ch| advance(glyphs, ch)).sum::<f64>() * f64::from(scale.clamp(1, 8))
}

/// Sets `text` with its middle at `mid` (the prototypes' `say` / `drawPix`): from `x` (or centred on it), a point of
/// margin either side as the prototype's bitmap has, every bit a whole `scale × k` square of device pixels. Returns
/// the width it took, margins included (`pixWidth`).
pub fn say(canvas: &mut Canvas, text: &str, x: f64, mid: f64, t: Type) -> f64 {
    let s = t.scale.clamp(1, 8);
    let sf = f64::from(s);
    let k = i64::from(canvas.k);
    let w = text_width(canvas.glyphs(), text, s) + 2.0 * sf;
    if !(x.is_finite() && mid.is_finite()) {
        return w;
    }
    let start = f64::from(round(if t.centre { x - w / 2.0 } else { x })) + sf;
    // the whole line's halo first, then its ink (one glyph's halo never covers the one before it)
    let passes: &[(u32, Option<u32>)] = match t.halo {
        Some(h) => &[(h, Some(h)), (t.ink, None)],
        None => &[(t.ink, None)],
    };
    for &(ink, halo) in passes {
        let mut pen = start;
        for ch in text.chars() {
            let adv = advance(canvas.glyphs(), ch);
            if !ch.is_whitespace() {
                // the centre that puts the glyph's pen exactly on `pen` at this k (the raster halves the advance in device pixels)
                let half = ((adv as i64) * i64::from(s) * k / 2) as f64 / k as f64;
                canvas.key_type(ch, pen + half, mid, 12 * s, ink, halo, None);
            }
            pen += adv * sf;
        }
    }
    w
}

/// Sets `text` downward, one character every `step` points from `y`, each centred on `x` (the prototype's `vlabel`).
pub fn say_down(canvas: &mut Canvas, text: &str, x: f64, y: f64, step: f64, t: Type) {
    for (i, ch) in text.chars().enumerate() {
        let mut b = [0u8; 4];
        say(canvas, ch.encode_utf8(&mut b), x, y + i as f64 * step, Type { centre: true, ..t });
    }
}

// ---- hand-cut letters and stamps --------------------------------------------------------------------------------------

/// The engine's hand-cut letters (`F5`): a–z in 5 × 7, and the keys ⇧ ⌫ 確認.
pub const F5: &[(&str, &[&str])] = &[
    ("a", &[".....", ".....", ".XXX.", "....X", ".XXXX", "X...X", ".XXXX"]),
    ("b", &["X....", "X....", "XXXX.", "X...X", "X...X", "X...X", "XXXX."]),
    ("c", &[".....", ".....", ".XXXX", "X....", "X....", "X....", ".XXXX"]),
    ("d", &["....X", "....X", ".XXXX", "X...X", "X...X", "X...X", ".XXXX"]),
    ("e", &[".....", ".....", ".XXX.", "X...X", "XXXXX", "X....", ".XXXX"]),
    ("f", &["..XX.", ".X...", "XXXX.", ".X...", ".X...", ".X...", ".X..."]),
    ("g", &[".....", ".XXXX", "X...X", "X...X", ".XXXX", "....X", ".XXX."]),
    ("h", &["X....", "X....", "XXXX.", "X...X", "X...X", "X...X", "X...X"]),
    ("i", &["..X..", ".....", ".XX..", "..X..", "..X..", "..X..", ".XXX."]),
    ("j", &["...X.", ".....", "..XX.", "...X.", "...X.", "X..X.", ".XX.."]),
    ("k", &["X....", "X....", "X..X.", "X.X..", "XX...", "X.X..", "X..X."]),
    ("l", &[".XX..", "..X..", "..X..", "..X..", "..X..", "..X..", ".XXX."]),
    ("m", &[".....", ".....", "XX.X.", "X.X.X", "X.X.X", "X.X.X", "X.X.X"]),
    ("n", &[".....", ".....", "XXXX.", "X...X", "X...X", "X...X", "X...X"]),
    ("o", &[".....", ".....", ".XXX.", "X...X", "X...X", "X...X", ".XXX."]),
    ("p", &[".....", "XXXX.", "X...X", "X...X", "XXXX.", "X....", "X...."]),
    ("q", &[".....", ".XXXX", "X...X", "X...X", ".XXXX", "....X", "....X"]),
    ("r", &[".....", ".....", "X.XX.", "XX..X", "X....", "X....", "X...."]),
    ("s", &[".....", ".....", ".XXXX", "X....", ".XXX.", "....X", "XXXX."]),
    ("t", &[".X...", ".X...", "XXXX.", ".X...", ".X...", ".X..X", "..XX."]),
    ("u", &[".....", ".....", "X...X", "X...X", "X...X", "X..XX", ".XX.X"]),
    ("v", &[".....", ".....", "X...X", "X...X", "X...X", ".X.X.", "..X.."]),
    ("w", &[".....", ".....", "X...X", "X.X.X", "X.X.X", "X.X.X", ".X.X."]),
    ("x", &[".....", ".....", "X...X", ".X.X.", "..X..", ".X.X.", "X...X"]),
    ("y", &[".....", "X...X", "X...X", "X...X", ".XXXX", "....X", ".XXX."]),
    ("z", &[".....", ".....", "XXXXX", "...X.", "..X..", ".X...", "XXXXX"]),
    ("⇧", &["...X...", "..XXX..", ".XXXXX.", "XXXXXXX", "..XXX..", "..XXX..", "..XXX.."]),
    ("⌫", &["..XXXXXXX", ".XX.....X", "XX.X.X..X", "X...X...X", "XX.X.X..X", ".XX.....X", "..XXXXXXX"]),
    ("確認", &["......X", "......X", "..X...X", ".XX...X", "XXXXXXX", ".XX....", "..X...."]),
];

/// A hand-cut letter of [`F5`] by name.
#[must_use]
pub fn f5(name: &str) -> Option<&'static [&'static str]> {
    F5.iter().find(|(n, _)| *n == name).map(|(_, rows)| *rows)
}

/// Bits centred on (`cx`, `cy`), `u` points each, with a halo of a bit round each (the prototype's `drawBits`).
#[allow(clippy::too_many_arguments)]
pub fn bits(sink: &mut dyn Sink, rows: &[&str], cx: f64, cy: f64, u: f64, ink: u32, halo: Option<u32>) {
    let w = rows.first().map_or(0, |r| r.len()) as f64;
    let x0 = f64::from(round(cx - w * u / 2.0));
    let y0 = f64::from(round(cy - rows.len() as f64 * u / 2.0));
    let on = || rows.iter().enumerate().flat_map(|(r, row)| row.bytes().enumerate().filter(|&(_, b)| b == b'X').map(move |(k, _)| (k as f64, r as f64)));
    if let Some(h) = halo {
        for (k, r) in on() {
            sink.rect(x0 + (k - 1.0) * u, y0 + (r - 1.0) * u, 3.0 * u, 3.0 * u, h);
        }
    }
    for (k, r) in on() {
        sink.rect(x0 + k * u, y0 + r * u, u, u, ink);
    }
}

/// The name in hand-cut pixels, `meowpuut`, its top-left at (`x`, `y`), `u` points a pixel (`wordmark`). Returns its width.
pub fn wordmark(sink: &mut dyn Sink, x: f64, y: f64, u: f64, ink: u32) -> f64 {
    let mut pen = x;
    for ch in ["m", "e", "o", "w", "p", "u", "u", "t"] {
        if let Some(rows) = f5(ch) {
            bits(sink, rows, pen + 5.0 * u / 2.0, y + 9.0 * u / 2.0, u, ink, None);
        }
        pen += 6.0 * u;
    }
    pen - x - u
}

/// Landmarks the engine has no stamp for (`scroll.js` `MARKS`).
pub const MARKS: &[(&str, &[&str])] = &[
    ("volcano", &["....R.R....", ".....R.....", "....XRX....", "...XXRXX...", "..XXXRXXX..", ".XXXXRXXXX.", "XXXXXXXXXXX"]),
    ("moon", &["...YYYY...", ".YYYYYYYY.", ".YYYYYYYY.", "YYYYYYYYYY", "YYYYYYYYYY", "YYYYYYYYYY", "YYYYYYYYYY", ".YYYYYYYY.", ".YYYYYYYY.", "...YYYY..."]),
    ("pine", &["....X....", "...XXX...", "..XXXXX..", "...XXX...", "..XXXXX..", ".XXXXXXX.", "XXXXXXXXX", "....X....", "....X...."]),
    ("paw", &["..XX.XX..", "..XX.XX..", "XX.....XX", "XX.....XX", "...XXX...", "..XXXXX..", ".XXXXXXX.", ".XXXXXXX.", "..XX.XX.."]),
    ("question", &[".XXX.", "X...X", "....X", "...X.", "..X..", ".....", "..X.."]),
    ("hill", &["....XX....", "...XXXX...", "..XXXXXX..", ".XXXXXXXX.", "XXXXXXXXXX"]),
    ("cloud", &["..XXXXXXXXXX..", ".X..........X.", "X..XXXXXXXX..X", ".X..........X.", "..XXXXXXXXXX.."]),
];

/// The app's own signs (c-porch `XST`): the map's keys, the doors and the keys of the guide.
pub const SIGNS: &[(&str, &[&str])] = &[
    ("photo", &["XXXXXXXXX", "X.......X", "X..o....X", "X.......X", "X...X...X", "X..XXX..X", "X.XXXXX.X", "XXXXXXXXX"]),
    ("post", &["XXXXXXX..", "XXXXXXXX.", "XXXXXXX..", "...X.....", "..XXXXXXX", ".XXXXXXXX", "..XXXXXXX", "...X.....", "...X.....", "..XXX...."]),
    ("caret", &["RR", "RR", "RR", "RR", "RR", "RR", "RR", "RR"]),
    ("door", &[".XXXXXXX.", "XRRRXRRRX", "XRRRXRRRX", "XRRRXRRRX", "XRRoXoRRX", "XRRRXRRRX", "XRRRXRRRX", "XRRRXRRRX", "XXXXXXXXX"]),
    ("shield", &["XXXXXXX", "XRRRXoX", "XRRRXoX", "XoooRRX", ".XooRX.", "..XXX.."]),
    ("pawsign", &["..X.X..", ".X...X.", "...X...", "X.XXX.X", "..XXX..", "..XXX.."]),
    ("sun", &["..RRR..", ".RRRRR.", "RRRRRRR", "RRRRRRR", "RRRRRRR", ".RRRRR.", "..RRR.."]),
    ("moonc", &["..XXX..", ".XX....", "XX.....", "XX.....", "XX.....", ".XX....", "..XXX.."]),
    ("key", &["XXXXXXXXX", "X.......X", "X..XXX..X", "X..X.X..X", "X..XXX..X", "X.......X", "XXXXXXXXX", ".XXXXXXX."]),
    ("dawn", &["..RRR..", ".RRRRR.", "RRRRRRR", ".......", "XXXXXXX", "..XXX.."]),
    ("home", &["....X....", "...XXX...", "..XX.XX..", ".XX...XX.", "XXXXXXXXX", ".X.....X.", ".X.XXX.X.", ".X.X.X.X.", ".XXX.XXX."]),
];

/// A festival the scroll can mark on a day: its stamp (`specs/festivals-world.stamps.json`) and its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Festival {
    pub key: &'static str,
    pub name: &'static str,
    pub rows: &'static [&'static str],
}

/// The festivals the scroll knows (the prototype's `FESTS`); a day names one by its index.
pub const FESTIVALS: &[Festival] = &[
    Festival { key: "tangyuan", name: "冬至", rows: &["...X...X...", "....X...X..", "...X...X...", ".R...X...R.", "RRR.XoX.RRR", "XXXXXXXXXXX", "XXXXXXXXXXX", ".XXXXXXXXX.", "..XXXXXXX..", "...XXXXX..."] },
    Festival { key: "christmas", name: "聖誕節", rows: &["......R......", ".....GGG.....", "....GGGGG....", ".....GGG.....", "....GGGGG....", "...GGGGGGG...", "....GGGGG....", "...GGGGGGG...", "..GGGGGGGGG..", "......XXX....", "......XXX...."] },
    Festival { key: "new_year", name: "新年", rows: &[".....X.....", ".R...X...R.", "..X..X..X..", "...X.X.X...", "....XXX....", "XX.XXRXX.XX", "....XXX....", "...X.X.X...", "..X..X..X..", ".R...X...R.", ".....X....."] },
    Festival { key: "valentine", name: "情人節", rows: &[".RRR...RRR.", "RRRRR.RRRRR", "RRRRRRRRRRR", "RoRRRRRRRoR", "RRRRRRRRRRR", ".RRRRRRRRR.", "..RRRRRRR..", "...RRRRR...", "....RRR....", ".....R....."] },
    Festival { key: "crackers", name: "春節", rows: &["....X....", "....X....", "..RRXRR..", "..RRXRR..", "....X....", "..RRXRR..", "..RRXRR..", "....X....", "..RRXRR..", "..RRXRR..", "....X....", "...X.X..."] },
    Festival { key: "cat_day_jp", name: "貓之日", rows: &[".X.......X.", ".XX.....XX.", ".XXX...XXX.", ".XXXXXXXXX.", "XXXXXXXXXXX", "XXoXXXXXoXX", "XXoXXXXXoXX", "XXXXXRXXXXX", "XXXoXXXoXXX", ".XXXXXXXXX.", "..XXXXXXX.."] },
    Festival { key: "lantern2", name: "元宵", rows: &["...XXX...", "..RoRoR..", ".RRoRoRR.", "RRRoRoRRR", "RRRoRoRRR", "RRRoRoRRR", ".RRoRoRR.", "..RoRoR..", "...XXX...", "....X....", "...XXX...", "....X...."] },
    Festival { key: "zongzi", name: "端午", rows: &[".....R.....", ".....X.....", "....XXX....", "...XXXXX...", "..XXXXXXX..", ".RRRRRRRRR.", "XXXXXXXXXXX", "XXXXXXXXXXX"] },
    Festival { key: "intl_cat_day", name: "國際貓日", rows: &[".X.......X.", ".XX.....XX.", ".XXXXXXXXX.", "XXXXXXXXXXX", "XXoXXXXXoXX", "XXXXXXXXXXX", ".XXXXRXXXX.", "..XXXXXXX..", ".....R.....", ".....Y....."] },
    Festival { key: "magpies", name: "七夕", rows: &["..X.......R..", ".XXX.....RRR.", "XXXXX.X.RRRRR", ".XXX.X.X.RRR.", "..X.......R.."] },
    Festival { key: "rabbit", name: "中秋", rows: &["...XXXXX...", "..X.....X..", ".X..R.R..X.", "X...R.R...X", "X...RRR...X", "X..RRRRR..X", "X..RRRRR..X", "X...RRR...X", ".X.......X.", "..X.....X..", "...XXXXX..."] },
    Festival { key: "halloween", name: "萬聖節", rows: &["......X......", ".....XX......", "...OOOOOOO...", "..OOOOOOOOO..", ".OOoOOOOOoOO.", ".OOooOOOooOO.", ".OOOOOoOOOOO.", ".OOoOOOOOoOO.", "..OOoooooOO..", "...OOOOOOO..."] },
];

/// A picture by name: the engine's stamps, then [`MARKS`], [`SIGNS`] and the festivals' (the prototype's `patOf`).
#[must_use]
pub fn pattern(name: &str) -> Option<&'static [&'static str]> {
    crate::scenes::stamp(name)
        .or_else(|| MARKS.iter().find(|(n, _)| *n == name).map(|(_, r)| *r))
        .or_else(|| SIGNS.iter().find(|(n, _)| *n == name).map(|(_, r)| *r))
        .or_else(|| FESTIVALS.iter().find(|f| f.key == name).map(|f| f.rows))
}

/// The colour of a stamp's letter: `X` the ink, `R` the vermilion, `o` a window (paper by day, lit at night), the
/// places' own inks `G Y B P O C M` (green, gold, blue, pink, orange, cyan, magenta).
#[must_use]
pub fn stamp_color(ch: u8, c: Colors, dark: bool) -> u32 {
    let name = match ch {
        b'X' => return c.ink,
        b'R' => return c.red,
        b'o' => return if dark { c.ink } else { c.paper },
        b'G' => "green",
        b'Y' => "gold",
        b'B' => "blue",
        b'P' => "pink",
        b'O' => "orange",
        b'C' => "cyan",
        b'M' => "magenta",
        _ => "",
    };
    hue_or(name, dark, c.ink)
}

/// A stamp with its top-left at (`x`, `y`), `u` points a pixel; `halo`: a margin of that colour three pixels round
/// each; `mono`: every pixel in one colour (the prototype's `stamp`).
#[allow(clippy::too_many_arguments)]
pub fn stamp(sink: &mut dyn Sink, rows: &[&str], x: f64, y: f64, u: f64, halo: Option<u32>, c: Colors, dark: bool, mono: Option<u32>) {
    let on = || rows.iter().enumerate().flat_map(|(r, row)| row.bytes().enumerate().filter(|&(_, b)| b != b'.').map(move |(k, b)| (k as f64, r as f64, b)));
    if let Some(h) = halo {
        for (k, r, _) in on() {
            sink.rect(x + (k - 1.0) * u, y + (r - 1.0) * u, 3.0 * u, 3.0 * u, h);
        }
    }
    for (k, r, b) in on() {
        sink.rect(x + k * u, y + r * u, u, u, mono.unwrap_or_else(|| stamp_color(b, c, dark)));
    }
}

/// The scroll's stepped block (`stepRect`): a rectangle with a `u` step cut off each corner.
pub fn step_rect(sink: &mut dyn Sink, x: f64, y: f64, w: f64, h: f64, u: f64, color: u32) {
    sink.rect(x + u, y, w - 2.0 * u, h, color);
    sink.rect(x, y + u, w, h - 2.0 * u, color);
}

/// c-porch's stepped outline (`steppedPath`, two steps at each corner), filled: see [`crate::strip`].
pub fn stepped(sink: &mut dyn Sink, x: f64, y: f64, w: f64, h: f64, s: f64, color: u32) {
    crate::strip::stepped(sink, x, y, w, h, s, color);
}

/// The ring between two stepped outlines, `line` points wide (`steppedPath` twice, even-odd).
pub fn stepped_ring(sink: &mut dyn Sink, x: f64, y: f64, w: f64, h: f64, line: f64, color: u32) {
    let rows = h.max(0.0).ceil() as i64;
    for r in 0..rows.min(1 << 16) {
        let py = y + r as f64;
        let Some((a, b)) = crate::strip::stepped_span(x, y, w, h, 2.0, py) else { continue };
        match crate::strip::stepped_span(x + line, y + line, w - 2.0 * line, h - 2.0 * line, 2.0, py) {
            Some((c, d)) => {
                sink.rect(a, py, c - a, 1.0, color);
                sink.rect(d, py, b - d, 1.0, color);
            }
            None => sink.rect(a, py, b - a, 1.0, color),
        }
    }
}

/// The guide's signboard: a board with a pointed end, `h` points tall (c-porch's `plank`).
#[allow(clippy::too_many_arguments)]
pub fn plank(sink: &mut dyn Sink, x: f64, y: f64, w: f64, h: f64, fill: u32, edge: u32) {
    let uu = 2.0;
    let rows = (h / uu).floor().clamp(0.0, 4096.0) as i32;
    let mid = f64::from(rows - 1) / 2.0;
    let span = |r: i32| w - f64::from(round((f64::from(r.clamp(0, (rows - 1).max(0))) - mid).abs())) * uu;
    for r in -1..=rows {
        sink.rect(x - uu, y + f64::from(r) * uu, span(r) + 2.0 * uu, uu, edge);
    }
    for r in 0..rows {
        sink.rect(x, y + f64::from(r) * uu, span(r), uu, fill);
    }
}

// ---- seals -------------------------------------------------------------------------------------------------------------

/// 字景's seal (`seal`): vermilion (or `ink`), stepped corners, a ring of paper inside it, and a picture cut out of it.
#[allow(clippy::too_many_arguments)]
pub fn seal(sink: &mut dyn Sink, c: Colors, x: f64, y: f64, s: f64, pat: Option<&[&str]>, ring: bool, ink: Option<u32>) {
    let u = 2.0;
    step_rect(sink, x, y, s, s, u, ink.unwrap_or(c.red));
    if ring {
        sink.rect(x + 2.0 * u, y + 2.0 * u, s - 4.0 * u, u, c.paper);
        sink.rect(x + 2.0 * u, y + s - 3.0 * u, s - 4.0 * u, u, c.paper);
        sink.rect(x + 2.0 * u, y + 2.0 * u, u, s - 4.0 * u, c.paper);
        sink.rect(x + s - 3.0 * u, y + 2.0 * u, u, s - 4.0 * u, c.paper);
    }
    let Some(pat) = pat.filter(|p| !p.is_empty()) else { return };
    let cols = pat[0].len();
    let dim = pat.len().max(cols).max(1) as f64;
    let pu = ((s - 8.0 * u) / dim).floor().max(1.0);
    let (pw, ph) = (cols as f64 * pu, pat.len() as f64 * pu);
    let x0 = f64::from(round(x + (s - pw) / 2.0));
    let y0 = f64::from(round(y + (s - ph) / 2.0));
    for (r, row) in pat.iter().enumerate() {
        for (k, b) in row.bytes().enumerate() {
            if b != b'.' {
                sink.rect(x0 + k as f64 * pu, y0 + r as f64 * pu, pu, pu, c.paper);
            }
        }
    }
}

/// A place not met yet (`blankSeal`): a dashed square and a question mark, nothing more.
pub fn blank_seal(sink: &mut dyn Sink, c: Colors, x: f64, y: f64, s: f64) {
    let dash = mix(c.ink, c.paper, 0.6);
    let mut k = 0.0;
    while k < s {
        sink.rect(x + k, y, 3.0, 2.0, dash);
        sink.rect(x + k, y + s - 2.0, 3.0, 2.0, dash);
        sink.rect(x, y + k, 2.0, 3.0, dash);
        sink.rect(x + s - 2.0, y + k, 2.0, 3.0, dash);
        k += 6.0;
    }
    let mark = mix(c.ink, c.paper, 0.45);
    if let Some(pat) = MARKS.iter().find(|(n, _)| *n == "question").map(|(_, r)| *r) {
        for (r, row) in pat.iter().enumerate() {
            for (k, b) in row.bytes().enumerate() {
                if b != b'.' {
                    sink.rect(x + s / 2.0 - 5.0 + k as f64 * 2.0, y + s / 2.0 - 7.0 + r as f64 * 2.0, 2.0, 2.0, mark);
                }
            }
        }
    }
}

// ---- antialiased shapes (the paper skins) -------------------------------------------------------------------------------

/// Whether (`px`, `py`) is inside the rectangle (`x`, `y`, `w`, `h`) with corners of radius `r`.
#[must_use]
pub fn in_round_rect(px: f64, py: f64, x: f64, y: f64, w: f64, h: f64, r: f64) -> bool {
    if px < x || py < y || px > x + w || py > y + h {
        return false;
    }
    let r = r.clamp(0.0, w.min(h) / 2.0);
    let cx = px.clamp(x + r, x + w - r);
    let cy = py.clamp(y + r, y + h - r);
    (px - cx) * (px - cx) + (py - cy) * (py - cy) <= r * r
}

/// Paints every device pixel of `canvas` that the box (`x0`, `y0`)–(`x1`, `y1`) touches with the colour `paint` gives
/// at each of its sixteen samples (`None`: nothing there), weighed by how many samples have one: an antialiased
/// shape, blended over what is there. The colour of a pixel is its first sample's.
pub fn shade(canvas: &mut Canvas, (x0, y0, x1, y1): (f64, f64, f64, f64), paint: &dyn Fn(f64, f64) -> Option<u32>) {
    if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
        return;
    }
    let k = f64::from(canvas.k);
    let (ox, oy) = (f64::from(canvas.origin.0), f64::from(canvas.origin.1));
    let (w, h) = (i64::from(canvas.width), i64::from(canvas.height));
    let dx0 = (((x0 - ox) * k).floor() as i64).clamp(0, w);
    let dx1 = (((x1 - ox) * k).ceil() as i64).clamp(0, w);
    let dy0 = (((y0 - oy) * k).floor() as i64).clamp(0, h);
    let dy1 = (((y1 - oy) * k).ceil() as i64).clamp(0, h);
    for dy in dy0..dy1 {
        for dx in dx0..dx1 {
            let mut hit = 0u32;
            let mut color = 0u32;
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = ox + (dx as f64 + (f64::from(sx) + 0.5) / 4.0) / k;
                    let py = oy + (dy as f64 + (f64::from(sy) + 0.5) / 4.0) / k;
                    if let Some(c) = paint(px, py) {
                        if hit == 0 {
                            color = c;
                        }
                        hit += 1;
                    }
                }
            }
            if hit == 0 {
                continue;
            }
            let a = f64::from(color >> 24) / 255.0 * f64::from(hit) / 16.0;
            let src = premultiply(Colors::with_alpha(color, a));
            let at = dy as usize * canvas.width as usize + dx as usize;
            if let Some(px) = canvas.pixels.get_mut(at) {
                *px = over_premultiplied(src, *px);
            }
        }
    }
}

/// The paper skins' 朱印 (`paperSeal`): round-cornered vermilion (`red`), a ring of the cut colour inside it when
/// `ring`, and the paw cut out of it (four toes and the pad); `cut` is white by day and the paper by night.
pub fn paper_seal(canvas: &mut Canvas, x: f64, y: f64, s: f64, ring: bool, red: u32, cut: u32) {
    let r = s * 0.18;
    shade(canvas, (x, y, x + s, y + s), &|px, py| in_round_rect(px, py, x, y, s, s, r).then_some(red));
    if ring {
        let lw = (s / 22.0).max(1.0);
        let (rx, ry, rs, rr) = (x + s * 0.09, y + s * 0.09, s * 0.82, s * 0.12);
        let ink = Colors::with_alpha(cut, 0.75);
        shade(canvas, (rx - lw, ry - lw, rx + rs + lw, ry + rs + lw), &|px, py| {
            let outer = in_round_rect(px, py, rx - lw / 2.0, ry - lw / 2.0, rs + lw, rs + lw, rr + lw / 2.0);
            let inner = in_round_rect(px, py, rx + lw / 2.0, ry + lw / 2.0, rs - lw, rs - lw, (rr - lw / 2.0).max(0.0));
            (outer && !inner).then_some(ink)
        });
    }
    let (cx, cy, k) = (x + s / 2.0, y + s / 2.0, s / 40.0);
    let dots = [(0.0, 6.0, 9.0, 7.5), (-10.0, -5.0, 3.6, 4.4), (-4.0, -11.0, 3.6, 4.4), (4.0, -11.0, 3.6, 4.4), (10.0, -5.0, 3.6, 4.4)];
    shade(canvas, (x, y, x + s, y + s), &|px, py| {
        dots.iter()
            .any(|&(dx, dy, rx, ry)| {
                let (ex, ey) = ((px - cx - dx * k) / (rx * k), (py - cy - dy * k) / (ry * k));
                ex * ex + ey * ey <= 1.0
            })
            .then_some(cut)
    });
}

// ---- the roller ---------------------------------------------------------------------------------------------------------

/// How a roller is drawn (`roller`'s options): the knobs at its ends (`cap` points; 0 for none), a line of light down
/// it (`light`), its paper (`fill`; `None` is the paper).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Roll {
    pub cap: f64,
    pub light: bool,
    pub fill: Option<u32>,
}

/// The scroll wound round its rod, in 字景's pixels: its turns of paper as lines, shaded at its sides (`roller`).
/// Returns how thick it is.
#[allow(clippy::too_many_arguments)]
pub fn roller(sink: &mut dyn Sink, c: Colors, dark: bool, x: f64, y: f64, h: f64, thick: f64, o: Roll) -> f64 {
    let u = 2.0;
    let t = q(thick.max(8.0), u);
    let pale = mix(c.ink, c.paper, 0.7);
    if o.cap > 0.0 {
        step_rect(sink, x + t / 2.0 - 5.0, y - o.cap, 10.0, o.cap + 4.0, u, c.ink);
        step_rect(sink, x + t / 2.0 - 5.0, y + h - 4.0, 10.0, o.cap + 4.0, u, c.ink);
        sink.rect(x + t / 2.0 - 1.0, y - o.cap + 2.0, 2.0, o.cap - 4.0, c.paper);
        sink.rect(x + t / 2.0 - 1.0, y + h + 2.0, 2.0, o.cap - 4.0, c.paper);
    }
    sink.rect(x, y, t, h, o.fill.unwrap_or(c.paper));
    let mut k = 0.0;
    while k < t {
        let e = ((k + 1.0) / t - 0.42).abs() * 2.0;
        if e > 0.5 {
            let ink = mix(c.ink, c.paper, 1.0 - (e - 0.5) * 1.2);
            let mut yy = 0.0;
            while yy < h {
                if bayer((k / u) as i32, (yy / u) as i32) < (e - 0.5) * 1.4 {
                    sink.rect(x + k, y + yy, u, u, ink);
                }
                yy += u;
            }
        }
        k += u;
    }
    let mut k = 6.0;
    while k < t - 4.0 {
        sink.rect(x + k, y, u, h, pale);
        k += 6.0;
    }
    sink.rect(x, y, u, h, c.ink);
    sink.rect(x + t - u, y, u, h, c.ink);
    sink.rect(x, y, t, u, c.ink);
    sink.rect(x, y + h - u, t, u, c.ink);
    if o.light {
        sink.rect(x + q(t * 0.42, u), y + 6.0, u, h - 12.0, if dark { crate::night::MOON } else { c.paper });
    }
    t
}

/// The paper skins' roller: a round rod of the skin's paper on its axle (the paper branch of `roller`), smooth.
/// Returns how thick it is.
#[allow(clippy::too_many_arguments)]
pub fn paper_roller(canvas: &mut Canvas, t: &Tokens, x: f64, y: f64, h: f64, thick: f64, cap: f64) -> f64 {
    let th = f64::from(round(thick)).max(8.0);
    let axle = mix(t.ink, t.paper, 0.35);
    let (ax, ay, aw, ah) = (x + th / 2.0 - 4.0, y - cap, 8.0, h + 2.0 * cap);
    shade(canvas, (ax, ay, ax + aw, ay + ah), &|px, py| in_round_rect(px, py, ax, ay, aw, ah, 4.0).then_some(axle));
    let stops = [(0.0, mix(t.ink, t.paper2, 0.72)), (0.42, t.paper), (1.0, mix(t.ink, t.paper2, 0.62))];
    let at = |f: f64| {
        let f = f.clamp(0.0, 1.0);
        let i = usize::from(f > stops[1].0);
        let (a, b) = (stops[i], stops[i + 1]);
        mix(a.1, b.1, (f - a.0) / (b.0 - a.0))
    };
    shade(canvas, (x, y, x + th, y + h), &|px, py| in_round_rect(px, py, x, y, th, h, (th / 2.0).min(6.0)).then(|| at((px - x) / th)));
    let line = mix(t.ink, t.paper, 0.78);
    let mut k = 5.0;
    while k < th - 3.0 {
        canvas.rect(x + k, y + 4.0, 1.0, h - 8.0, line);
        k += 5.0;
    }
    th
}

// ---- 霞, and an edge that thins out ---------------------------------------------------------------------------------------

/// How the bands of cloud lie (`kasumi`'s options): how many, how long against the height (`None`: from the height),
/// and over which part of the height they lie (`from`, `reach`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kasumi {
    pub bands: i32,
    pub len: Option<f64>,
    pub from: f64,
    pub reach: f64,
}

impl Default for Kasumi {
    fn default() -> Self {
        Self { bands: 2, len: None, from: 0.1, reach: 0.42 }
    }
}

/// 霞: long flat bands of cloud across a seam, the way a picture scroll passes from one scene to the next (すやり霞),
/// centred on `cx`, over the height `top`..`top + h`: paper with an ink edge along their lobes, a little gilding by
/// day, more by night (`kasumi`). Every coordinate is relative to `cx`'s own grid of two points.
#[allow(clippy::too_many_arguments)]
pub fn kasumi(sink: &mut dyn Sink, c: Colors, dark: bool, cx: f64, top: f64, h: f64, seed: i32, o: Kasumi) {
    let u = 2.0;
    let n = o.bands.clamp(0, 16);
    let gold = hue_or("gold", dark, c.ink);
    let edge = if dark { mix(gold, c.paper, 0.55) } else { mix(c.ink, c.paper, 0.42) };
    let kk = o.len.unwrap_or_else(|| (h / 620.0).clamp(0.42, 1.0));
    let lines = mix(edge, c.paper, 0.45);
    for b in 0..n {
        let len = q(kk * (200.0 + 150.0 * h2(seed, b * 7 + 1)), u);
        let th = q((kk * (16.0 + 8.0 * h2(seed, b * 7 + 2))).max(10.0), u);
        let lobe = q((kk * (22.0 + 12.0 * h2(seed, b * 7 + 5))).max(14.0), u);
        let bump = q(th * 0.5, u);
        let y = q(top + h * (o.from + o.reach * ((f64::from(b) + 0.25 + 0.5 * h2(seed, b * 7 + 3)) / f64::from(n))), u);
        let x0 = q(cx - len * (0.35 + 0.3 * h2(seed, b * 7 + 4)), u);
        let half = th / 2.0;
        let top_at = |x: f64| {
            let e = x.min(len - x);
            if e < half {
                return half - (half * half - (half - e) * (half - e)).max(0.0).sqrt();
            }
            let k2 = ((x + lobe * h2(seed, b)) % lobe) / lobe;
            let l = (1.0 - (2.0 * k2 - 1.0) * (2.0 * k2 - 1.0)).max(0.0).sqrt();
            -bump * l * ((e - half) / lobe).min(1.0)
        };
        let bot_at = |x: f64| {
            let e = x.min(len - x);
            if e < half {
                half + (half * half - (half - e) * (half - e)).max(0.0).sqrt()
            } else {
                th
            }
        };
        let mut cols = Vec::new();
        let mut x = 0.0;
        while x < len && cols.len() < 4096 {
            cols.push((q(top_at(x + 1.0), u), q(bot_at(x + 1.0), u)));
            x += u;
        }
        for (i, &(t0, b0)) in cols.iter().enumerate() {
            sink.rect(x0 + i as f64 * u, y + t0, u, b0 - t0, c.paper);
        }
        let share = if dark { 0.1 } else { 0.045 };
        for (i, &(t0, b0)) in cols.iter().enumerate() {
            let mut yy = t0 + 2.0 * u;
            while yy < b0 - 2.0 * u {
                if bayer(((x0 + i as f64 * u) / u) as i32, ((y + yy) / u) as i32) < share * (0.5 + n1(i as f64 * 0.05, seed.wrapping_add(b))) {
                    sink.rect(x0 + i as f64 * u, y + yy, u, u, gold);
                }
                yy += u;
            }
        }
        for (i, &(t0, b0)) in cols.iter().enumerate() {
            let p = if i > 0 { cols[i - 1] } else { (t0, b0) };
            let nx = cols.get(i + 1).copied().unwrap_or((t0, b0));
            let lo = t0.min(p.0).min(nx.0);
            let hi = t0.max(p.0).max(nx.0);
            let xx = x0 + i as f64 * u;
            sink.rect(xx, y + lo, u, (hi - lo).max(u), edge);
            sink.rect(xx, y + t0, u, u, edge);
            sink.rect(xx, y + b0 - u, u, u, edge);
            if i == 0 || i == cols.len() - 1 {
                sink.rect(xx, y + t0, u, b0 - t0, edge);
            }
        }
        let mut x = q(th, u);
        while x < len - th {
            if h2(x as i32, seed.wrapping_add(b)) < 0.5 {
                sink.rect(x0 + x, q(y + th * 0.6, u), 8.0, u, lines);
            }
            x += 14.0;
        }
    }
}

/// A picture thins to nothing at its left edge (`side` < 0) or its right, over `span` points, in dots of two points,
/// showing what is under it (`edgeMist`): the dots are erased. `w` and `h` are the picture's own size.
pub fn edge_mist(sink: &mut dyn Sink, w: f64, h: f64, side: i32, span: f64) {
    let mut x = 0.0;
    while x < span {
        let t = 1.0 - x / span;
        let xx = if side < 0 { x } else { w - 2.0 - x };
        let mut y = 0.0;
        while y < h {
            if t * (0.9 + 0.3 * (n1(y * 0.02, 7 + side) - 0.5)) > bayer((xx as i32) >> 1, (y as i32) >> 1) {
                sink.erase(xx, y, 2.0, 2.0);
            }
            y += 2.0;
        }
        x += 2.0;
    }
}

// ---- 生活照, first as type -----------------------------------------------------------------------------------------------

/// 字景's 生活照 (FINAL.md §2.5; the prototypes' `photoType` and `drawPhoto`): a photograph first set in type, its
/// darks as solid blocks, its middle tones as type, its lights as paper (by night the other way round), at
/// `out_w × out_h` points and `k` device pixels a point; a click shows the photograph itself (the page's).
///
/// `rgba` is the photograph, `w × h` pixels of straight RGBA, row by row. It is fitted to cover the picture (cut to
/// its middle, as `object-fit: cover`), averaged down to two blocks a cell of six points, its tones spread evenly
/// over the picture (each block by its rank among all of them), and each cell set as the land's cells are: in the
/// Zhuyin part's scripts, from the pools without 「口日田回目円」, the solid blocks on the screen's threshold so the
/// photograph keeps its shape. A photograph that is not `w × h × 4` bytes, or has no pixels, leaves plain paper. The
/// picture is at most 4096 points a side.
#[must_use]
pub fn photo_type(rgba: &[u8], w: u32, h: u32, out_w: u32, out_h: u32, k: u32, dark: bool) -> Canvas<'static> {
    let c = Colors::of(dark);
    let (ow, oh) = (out_w.clamp(1, 4096), out_h.clamp(1, 4096));
    let mut cv = Canvas::new(ow, oh, k);
    cv.clear(c.paper);
    let need = (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(4));
    if w == 0 || h == 0 || need.is_none_or(|n| rgba.len() < n) {
        return cv;
    }
    const CELL: f64 = 6.0;
    let cols = (f64::from(ow) / CELL).ceil() as usize;
    let rows = (f64::from(oh) / CELL).ceil() as usize;
    let (gw, gh) = (cols * 2, rows * 2);
    // cover: the photograph scaled to fill the grid, its middle kept
    let (wf, hf) = (f64::from(w), f64::from(h));
    let s = (gw as f64 / wf).max(gh as f64 / hf);
    let (offx, offy) = ((gw as f64 - wf * s) / 2.0, (gh as f64 - hf * s) / 2.0);
    let span = |g: usize, off: f64, len: u32| {
        let a = ((g as f64 - off) / s).floor().clamp(0.0, f64::from(len - 1)) as u32;
        let b = (((g + 1) as f64 - off) / s).ceil().clamp(f64::from(a + 1), f64::from(len)) as u32;
        (a, b)
    };
    let mut lum = vec![0.0f32; gw * gh];
    for gy in 0..gh {
        let (y0, y1) = span(gy, offy, h);
        let ys = ((y1 - y0) / 16).max(1);
        for gx in 0..gw {
            let (x0, x1) = span(gx, offx, w);
            let xs = ((x1 - x0) / 16).max(1);
            let (mut sum, mut n) = (0.0f64, 0u32);
            let mut y = y0;
            while y < y1 {
                let mut x = x0;
                while x < x1 {
                    let i = (y as usize * w as usize + x as usize) * 4;
                    sum += 0.3 * f64::from(rgba[i]) + 0.59 * f64::from(rgba[i + 1]) + 0.11 * f64::from(rgba[i + 2]);
                    n += 1;
                    x += xs;
                }
                y += ys;
            }
            lum[gy * gw + gx] = (sum / f64::from(n.max(1))) as f32;
        }
    }
    // each block's tone by its rank among all of them (`hist`)
    let mut hist = [0u32; 256];
    for &l in &lum {
        hist[(l as usize).min(255)] += 1;
    }
    for i in 1..256 {
        hist[i] += hist[i - 1];
    }
    let total = f64::from(hist[255].max(1));
    let mut world = World::new(crate::theme::Theme::new(dark, 2));
    world.form_fix = Some(1.0);
    let pools = Pools::new(crate::pools::PixelHanzi::Removed);
    let mut v = [0.0f64; 4];
    for r in 0..rows {
        for col in 0..cols {
            for (kk, slot) in v.iter_mut().enumerate() {
                let (bx, by) = (col * 2 + (kk & 1), r * 2 + (kk >> 1));
                let l = f64::from(hist[(lum[by * gw + bx] as usize).min(255)]) / total;
                let d = if dark { l } else { 1.0 - l };
                *slot = if d > 0.56 + 0.4 * bayer(bx as i32, by as i32) {
                    1.0
                } else if d < 0.2 {
                    -1.0
                } else {
                    (d - 0.2) * 0.62
                };
            }
            paint_loose_cell(&world, &pools, &mut cv, c, (col as f64 * CELL, r as f64 * CELL), CELL as i32, &v, "bopo", (col as i32, r as i32, 71), None);
        }
    }
    cv
}

// ---- a range of mountains set in the land's type --------------------------------------------------------------------------

/// A range of mountains (the prototype's `rangeP`, c-porch's `range`): the tops of the range, one every three points
/// (`top`, from `x` 0), down to `base`; set in cells of six points of the land's own type (`part`), the ridge solid,
/// paler toward the foot over `span` points (`tone`), with a cap of snow where `cap` says, an ink of its own for the
/// whole (`ink`) or along the ridge of each stretch (`hue_at`), and a script of its own along the ridge (`part_at`).
pub struct Range<'a> {
    pub base: f64,
    pub top: &'a [f32],
    pub cap: Option<&'a [f32]>,
    pub tone: f64,
    pub seed: i32,
    pub span: f64,
    pub part: &'static str,
    pub ink: Option<u32>,
    pub hue_at: Option<&'a dyn Fn(usize) -> Option<u32>>,
    pub part_at: Option<&'a dyn Fn(usize, f64) -> &'static str>,
}

/// Draws `r` `w` points wide from `ox`, only the columns of cells `cols.0 .. cols.1` (a tile's; everything else is
/// drawn the same as without), in `world`'s level, appearance and turn of the type.
#[allow(clippy::too_many_arguments)]
pub fn range(sink: &mut dyn Sink, world: &World, pools: &Pools, c: Colors, ox: f64, w: f64, cols: (i32, i32), r: &Range) {
    const CELL: f64 = 6.0;
    const SUB: f64 = 3.0;
    if r.top.is_empty() || !(w.is_finite() && r.base.is_finite()) {
        return;
    }
    let n = r.top.len();
    let lowest = r.top.iter().copied().fold(f32::INFINITY, f32::min);
    let r0 = ((f64::from(lowest) - 6.0) / CELL).floor().max(0.0) as i32;
    let rows = (r.base / CELL).ceil().clamp(0.0, 65_536.0) as i32;
    // (a cell's glyph leans a little into the next: one cell more each side of the columns asked for)
    let c0 = cols.0.saturating_sub(1).max(0);
    let c1 = cols.1.saturating_add(1).min((w / CELL).ceil().clamp(0.0, 1e9) as i32);
    let mut v = [0.0f64; 4];
    for row in r0..=rows {
        for col in c0..c1 {
            let mut any = false;
            let mut ink = r.ink;
            let mut part = r.part;
            for (k, slot) in v.iter_mut().enumerate() {
                let i = (col * 2) as usize + (k & 1);
                let py = f64::from(row * 2 + (k >> 1) as i32) * SUB + SUB / 2.0;
                let t = q(f64::from(r.top[i.min(n - 1)]), SUB);
                if py < t || py > r.base {
                    *slot = -1.0;
                    continue;
                }
                let depth = py - t;
                any = true;
                let capped = r.cap.is_some_and(|cap| !cap.is_empty() && depth < f64::from(cap[i.min(cap.len() - 1)]));
                *slot = if depth < SUB {
                    1.0
                } else if capped {
                    0.02
                } else {
                    (r.tone * (1.0 - depth / r.span)).max(0.1) * (0.55 + 0.45 * n2(i as f64 * 0.33, py * 0.12, r.seed))
                };
                if depth < 10.0 {
                    if let Some(h) = r.hue_at.and_then(|f| f(i)) {
                        ink = Some(h);
                    }
                }
                if let Some(f) = r.part_at {
                    part = f(i, depth);
                }
            }
            if any {
                paint_loose_cell(world, pools, sink, c, (ox + f64::from(col) * CELL, f64::from(row) * CELL), CELL as i32, &v, part, (col, row, r.seed), ink);
            }
        }
    }
}

/// Lifts a range's tops (`arr`, one every three points from 0, down to `base`) by a mountain at `x0`, `hh` tall and
/// `half` wide at its foot, its sides curved by `pow`, roughened by `rough`; where it is the highest it also sets the
/// cap of snow (`cap_of`, with `cap`) and who owns the column (`who`, with `owner`) (the prototype's `lift`).
#[allow(clippy::too_many_arguments)]
pub fn lift(arr: &mut [f32], base: f64, x0: f64, hh: f64, half: f64, pow: f64, rough: f64, cap: Option<(&mut [f32], f64)>, owner: Option<(&mut [i32], i32)>) {
    let n = arr.len() as i64;
    if n == 0 || !(x0.is_finite() && hh.is_finite() && half.is_finite()) || half <= 0.0 {
        return;
    }
    let from = ((x0 - half) / 3.0).floor().max(0.0) as i64;
    let to = (((x0 + half) / 3.0).ceil() as i64).min(n - 1);
    let (mut cap, mut owner) = (cap, owner);
    for k in from..=to {
        let y = base - hh * (1.0 - ((k * 3) as f64 + 1.5 - x0).abs() / half).max(0.0).powf(pow) - rough * n1(k as f64 * 0.7, 3);
        let at = k as usize;
        if (y as f32) < arr[at] {
            arr[at] = y as f32;
            if let Some((c, of)) = cap.as_mut() {
                if let Some(slot) = c.get_mut(at) {
                    *slot = (*of * (0.6 + 0.8 * n1(k as f64 * 0.5, 8))) as f32;
                }
            }
            if let Some((o, who)) = owner.as_mut() {
                if let Some(slot) = o.get_mut(at) {
                    *slot = *who;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sink::DisplayList;

    #[test]
    fn every_named_picture_is_found_and_rectangular() {
        for name in ["flag", "volcano", "paw", "door", "key", "home", "photo", "rabbit", "halloween", "hut", "torii"] {
            let p = pattern(name).unwrap_or_else(|| panic!("{name}"));
            assert!(p.iter().all(|r| r.len() == p[0].len()), "{name}");
        }
        assert!(pattern("nothing").is_none());
        for (n, rows) in F5 {
            assert!(rows.iter().all(|r| r.len() == rows[0].len()), "{n}");
        }
    }

    #[test]
    fn a_seal_cuts_its_picture_out_of_the_vermilion() {
        let c = Colors::LIGHT;
        let mut list = DisplayList::new();
        seal(&mut list, c, 0.0, 0.0, 30.0, pattern("paw"), true, None);
        assert!(list.rects().any(|r| r.4 == c.red) && list.rects().any(|r| r.4 == c.paper));
        let mut plain = DisplayList::new();
        seal(&mut plain, c, 0.0, 0.0, 30.0, None, false, Some(0xFF12_3456));
        assert!(plain.rects().all(|r| r.4 == 0xFF12_3456), "no ring, no picture: the seal alone in its own ink");
        let mut blank = DisplayList::new();
        blank_seal(&mut blank, c, 0.0, 0.0, 44.0);
        assert!(blank.rects().count() > 20);
    }

    #[test]
    fn the_paper_seal_is_smooth_and_stays_in_its_square() {
        let t = Tokens::current(false);
        let mut cv = Canvas::new(40, 40, 2);
        paper_seal(&mut cv, 4.0, 4.0, 30.0, true, t.red, 0xFFFF_FFFF);
        let alphas: std::collections::BTreeSet<u32> = cv.pixels.iter().map(|p| p >> 24).collect();
        assert!(alphas.len() > 3, "the corners are antialiased: {alphas:?}");
        assert_eq!(cv.pixel(2, 2) >> 24, 0, "outside the seal");
        // a shape that is not a number paints nothing and does not panic
        shade(&mut cv, (f64::NAN, 0.0, 1.0, 1.0), &|_, _| Some(0xFFFF_FFFF));
    }

    #[test]
    fn type_lands_on_whole_pixels_at_every_k() {
        for k in 1..=3 {
            let mut cv = Canvas::new(80, 20, k);
            let w = say(&mut cv, "abc", 3.0, 10.0, Type::ink(0xFF00_0000));
            assert_eq!(w, text_width(cv.glyphs(), "abc", 1) + 2.0);
            assert!(cv.pixels.contains(&0xFF00_0000));
            assert_eq!(cv.stats.size_violations, 0);
        }
        let mut cv = Canvas::new(10, 10, 1);
        say(&mut cv, "a", f64::NAN, 1.0, Type::ink(0xFF00_0000));
        assert!(cv.pixels.iter().all(|&p| p == 0));
    }

    #[test]
    fn a_photograph_is_set_in_type_and_nothing_breaks_it() {
        // a dark left half, a light right half: blocks and type on the left, paper on the right
        let (w, h) = (40u32, 20u32);
        let mut img = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let v = if x < w / 2 { 20 } else { 240 };
                let i = ((y * w + x) * 4) as usize;
                img[i..i + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        for k in [1, 2] {
            let cv = photo_type(&img, w, h, 120, 60, k, false);
            let paper = premultiply(Colors::LIGHT.paper);
            let half = cv.width / 2;
            let inked = |x0: u32, x1: u32| (0..cv.height).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| cv.pixel(i64::from(x), i64::from(y)) != paper).count();
            assert!(inked(0, half) > inked(half, cv.width) * 4, "the dark half is the inked one at k={k}");
            assert_eq!((cv.stats.missing_glyphs, cv.stats.not_numbers), (0, 0));
        }
        let night = photo_type(&img, w, h, 60, 30, 1, true);
        assert!(night.pixels.iter().any(|&p| p != premultiply(Colors::DARK.paper)));
        // a photograph that is not what it says, or nothing at all: plain paper, no panic
        for (data, w, h) in [(&img[..10], w, h), (&img[..], 0, 5), (&img[..], u32::MAX, u32::MAX), (&img[..], 1, 1)] {
            let cv = photo_type(data, w, h, 30, 30, 1, false);
            assert_eq!(cv.width, 30);
        }
        let huge = photo_type(&img, w, h, u32::MAX, 0, 1, false);
        assert_eq!((huge.width, huge.height), (4096, 1));
    }

    #[test]
    fn lifting_keeps_the_highest_and_names_its_owner() {
        let mut top = vec![100.0f32; 20];
        let mut cap = vec![0.0f32; 20];
        let mut owner = vec![-1i32; 20];
        lift(&mut top, 100.0, 30.0, 40.0, 15.0, 1.2, 0.0, Some((&mut cap, 10.0)), Some((&mut owner, 3)));
        assert!(top[9] < 70.0 && owner[9] == 3 && cap[9] > 0.0);
        assert_eq!(owner[0], -1);
        lift(&mut top, 100.0, f64::NAN, 40.0, 15.0, 1.2, 0.0, None, None);
        lift(&mut [], 100.0, 1.0, 1.0, 1.0, 1.0, 0.0, None, None);
    }
}
