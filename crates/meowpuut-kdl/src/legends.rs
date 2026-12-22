//! Hand-cut key legends for open keys (`keycap { legend: bits <pt> }`): letters and figures on a
//! 5×7 grid, the keyboard icons and the mode keys, one bit a cell (iOS `GlyphLegends`, the 字景
//! prototype's F5 cut). A label not here is set in type by the builder.

/// One legend: `cols × rows` bits, row-major, top row first, packed MSB-first (the `PIXEL_BITS` layout).
pub struct Legend {
    pub cols: u8,
    pub rows: u8,
    pub bits: Vec<u8>,
}

fn pack(rows: &[&str]) -> Legend {
    let cols = rows[0].len();
    let mut bits = vec![0u8; (cols * rows.len()).div_ceil(8)];
    for (r, line) in rows.iter().enumerate() {
        for (c, ch) in line.bytes().enumerate() {
            if ch == b'X' {
                let i = r * cols + c;
                bits[i / 8] |= 0x80 >> (i % 8);
            }
        }
    }
    Legend { cols: cols as u8, rows: rows.len() as u8, bits }
}

/// The plain return titles whose legend is the hooked arrow; any other title is set in type.
pub fn is_return_title(label: &str) -> bool {
    matches!(label, "換行" | "换行" | "確認" | "确认" | "return" | "↵")
}

/// The legend of a keyboard icon (`MKDKeyMetric.icon_id`).
pub fn icon(icon_id: u8) -> Option<Legend> {
    let rows: &[&str] = match icon_id {
        0x80 => &["...X...", "..X.X..", ".X...X.", "XXX.XXX", "..X.X..", "..X.X..", "..XXX.."],
        0x81 => &["...X...", "..XXX..", ".XXXXX.", "XXXXXXX", "..XXX..", "..XXX..", "..XXX.."],
        0x82 => &["...X...", "..XXX..", ".XXXXX.", "XXXXXXX", "..XXX..", "..XXX..", ".......", "..XXX.."],
        0x83 => &["..XXXXXXX", ".XX.....X", "XX.X.X..X", "X...X...X", "XX.X.X..X", ".XX.....X", "..XXXXXXX"],
        0x84 => RETURN,
        0x85 => &["..XXX..", ".X.X.X.", "X..X..X", "XXXXXXX", "X..X..X", ".X.X.X.", "..XXX.."],
        0x86 => &["..XXX..", ".X...X.", "X.X.X.X", "X.....X", "X.XXX.X", ".X...X.", "..XXX.."],
        0x87 => &["XXXXXXXXX", "X.X.X.X.X", "XXXXXXXXX", "X.XXXXX.X", "XXXXXXXXX", ".........", "...XXX...", "....X...."],
        _ => return None,
    };
    Some(pack(rows))
}

const RETURN: &[&str] = &["......X", "......X", "..X...X", ".XX...X", "XXXXXXX", ".XX....", "..X...."];
const PAGE: &[&str] = &[".X.X.", "XXXXX", ".X.X.", "XXXXX", ".X.X."];
const ABC: &[&str] = &[".X..XX...XX", "X.X.X.X.X..", "XXX.XX..X..", "X.X.X.X.X..", "X.X.XX...XX"];

/// The hand-cut legend of a label; the return key's plain titles are the arrow.
pub fn label(label: &str, is_return: bool) -> Option<Legend> {
    if is_return && is_return_title(label) {
        return Some(pack(RETURN));
    }
    let rows: &[&str] = match label {
        "a" => &[".....", ".....", ".XXX.", "....X", ".XXXX", "X...X", ".XXXX"],
        "b" => &["X....", "X....", "XXXX.", "X...X", "X...X", "X...X", "XXXX."],
        "c" => &[".....", ".....", ".XXXX", "X....", "X....", "X....", ".XXXX"],
        "d" => &["....X", "....X", ".XXXX", "X...X", "X...X", "X...X", ".XXXX"],
        "e" => &[".....", ".....", ".XXX.", "X...X", "XXXXX", "X....", ".XXXX"],
        "f" => &["..XX.", ".X...", "XXXX.", ".X...", ".X...", ".X...", ".X..."],
        "g" => &[".....", ".XXXX", "X...X", "X...X", ".XXXX", "....X", ".XXX."],
        "h" => &["X....", "X....", "XXXX.", "X...X", "X...X", "X...X", "X...X"],
        "i" => &["..X..", ".....", ".XX..", "..X..", "..X..", "..X..", ".XXX."],
        "j" => &["...X.", ".....", "..XX.", "...X.", "...X.", "X..X.", ".XX.."],
        "k" => &["X....", "X....", "X..X.", "X.X..", "XX...", "X.X..", "X..X."],
        "l" => &[".XX..", "..X..", "..X..", "..X..", "..X..", "..X..", ".XXX."],
        "m" => &[".....", ".....", "XX.X.", "X.X.X", "X.X.X", "X.X.X", "X.X.X"],
        "n" => &[".....", ".....", "XXXX.", "X...X", "X...X", "X...X", "X...X"],
        "o" => &[".....", ".....", ".XXX.", "X...X", "X...X", "X...X", ".XXX."],
        "p" => &[".....", "XXXX.", "X...X", "X...X", "XXXX.", "X....", "X...."],
        "q" => &[".....", ".XXXX", "X...X", "X...X", ".XXXX", "....X", "....X"],
        "r" => &[".....", ".....", "X.XX.", "XX..X", "X....", "X....", "X...."],
        "s" => &[".....", ".....", ".XXXX", "X....", ".XXX.", "....X", "XXXX."],
        "t" => &[".X...", ".X...", "XXXX.", ".X...", ".X...", ".X..X", "..XX."],
        "u" => &[".....", ".....", "X...X", "X...X", "X...X", "X..XX", ".XX.X"],
        "v" => &[".....", ".....", "X...X", "X...X", "X...X", ".X.X.", "..X.."],
        "w" => &[".....", ".....", "X...X", "X.X.X", "X.X.X", "X.X.X", ".X.X."],
        "x" => &[".....", ".....", "X...X", ".X.X.", "..X..", ".X.X.", "X...X"],
        "y" => &[".....", "X...X", "X...X", "X...X", ".XXXX", "....X", ".XXX."],
        "z" => &[".....", ".....", "XXXXX", "...X.", "..X..", ".X...", "XXXXX"],
        "A" => &[".XXX.", "X...X", "X...X", "XXXXX", "X...X", "X...X", "X...X"],
        "B" => &["XXXX.", "X...X", "X...X", "XXXX.", "X...X", "X...X", "XXXX."],
        "C" => &[".XXX.", "X...X", "X....", "X....", "X....", "X...X", ".XXX."],
        "D" => &["XXXX.", "X...X", "X...X", "X...X", "X...X", "X...X", "XXXX."],
        "E" => &["XXXXX", "X....", "X....", "XXXX.", "X....", "X....", "XXXXX"],
        "F" => &["XXXXX", "X....", "X....", "XXXX.", "X....", "X....", "X...."],
        "G" => &[".XXX.", "X...X", "X....", "X.XXX", "X...X", "X...X", ".XXXX"],
        "H" => &["X...X", "X...X", "X...X", "XXXXX", "X...X", "X...X", "X...X"],
        "I" => &[".XXX.", "..X..", "..X..", "..X..", "..X..", "..X..", ".XXX."],
        "J" => &["..XXX", "...X.", "...X.", "...X.", "...X.", "X..X.", ".XX.."],
        "K" => &["X...X", "X..X.", "X.X..", "XX...", "X.X..", "X..X.", "X...X"],
        "L" => &["X....", "X....", "X....", "X....", "X....", "X....", "XXXXX"],
        "M" => &["X...X", "XX.XX", "X.X.X", "X.X.X", "X...X", "X...X", "X...X"],
        "N" => &["X...X", "X...X", "XX..X", "X.X.X", "X..XX", "X...X", "X...X"],
        "O" => &[".XXX.", "X...X", "X...X", "X...X", "X...X", "X...X", ".XXX."],
        "P" => &["XXXX.", "X...X", "X...X", "XXXX.", "X....", "X....", "X...."],
        "Q" => &[".XXX.", "X...X", "X...X", "X...X", "X.X.X", "X..X.", ".XX.X"],
        "R" => &["XXXX.", "X...X", "X...X", "XXXX.", "X.X..", "X..X.", "X...X"],
        "S" => &[".XXXX", "X....", "X....", ".XXX.", "....X", "....X", "XXXX."],
        "T" => &["XXXXX", "..X..", "..X..", "..X..", "..X..", "..X..", "..X.."],
        "U" => &["X...X", "X...X", "X...X", "X...X", "X...X", "X...X", ".XXX."],
        "V" => &["X...X", "X...X", "X...X", "X...X", "X...X", ".X.X.", "..X.."],
        "W" => &["X...X", "X...X", "X...X", "X.X.X", "X.X.X", "X.X.X", ".X.X."],
        "X" => &["X...X", "X...X", ".X.X.", "..X..", ".X.X.", "X...X", "X...X"],
        "Y" => &["X...X", "X...X", ".X.X.", "..X..", "..X..", "..X..", "..X.."],
        "Z" => &["XXXXX", "....X", "...X.", "..X..", ".X...", "X....", "XXXXX"],
        "0" => &[".XXX.", "X...X", "X..XX", "X.X.X", "XX..X", "X...X", ".XXX."],
        "1" => &["..X..", ".XX..", "..X..", "..X..", "..X..", "..X..", ".XXX."],
        "2" => &[".XXX.", "X...X", "....X", "...X.", "..X..", ".X...", "XXXXX"],
        "3" => &["XXXXX", "...X.", "..X..", "...X.", "....X", "X...X", ".XXX."],
        "4" => &["...X.", "..XX.", ".X.X.", "X..X.", "XXXXX", "...X.", "...X."],
        "5" => &["XXXXX", "X....", "XXXX.", "....X", "....X", "X...X", ".XXX."],
        "6" => &["..XX.", ".X...", "X....", "XXXX.", "X...X", "X...X", ".XXX."],
        "7" => &["XXXXX", "....X", "...X.", "..X..", ".X...", ".X...", ".X..."],
        "8" => &[".XXX.", "X...X", "X...X", ".XXX.", "X...X", "X...X", ".XXX."],
        "9" => &[".XXX.", "X...X", "X...X", ".XXXX", "....X", "...X.", ".XX.."],
        "↵" => RETURN,
        "符" | "符號" | "符号" | "#+=" => PAGE,
        "ABC" | "abc" => ABC,
        "123" => &[".X..XX..XX.", "XX....X...X", ".X...X...X.", ".X..X.....X", "XXX.XXX.XX."],
        "^_^" => &[".X.....X.", "X.X...X.X", ".........", ".........", "..XXXXX.."],
        "ˉ" => &["XXXXXXX", "XXXXXXX"],
        "ˊ" => &["....XX", "...XX.", "..XX..", ".XX...", "XX...."],
        "ˇ" => &["XX...XX", ".XX.XX.", "..XXX..", "...X..."],
        "ˋ" => &["XX....", ".XX...", "..XX..", "...XX.", "....XX"],
        "˙" => &["XXX", "XXX", "XXX"],
        _ => return None,
    };
    Some(pack(rows))
}
