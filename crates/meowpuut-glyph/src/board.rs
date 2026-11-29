//! The keyboard under your hands, drawn in 字景: the companion app's home hero (FINAL.md §2.1; the prototype
//! `design-preview/pc/c-porch` `makeBoard`, `drawBoard`, `legendOf`, `boardQuiet`, `?v=app`). The real layout (Mac or
//! Windows keycaps, 全鍵拼音 or 注音大千) stands on the place's land; each key is only its four corner marks and its
//! legend, so the land runs on between the keys and thins round each legend. A key held down lights its key (the
//! platform captures the keys natively while the app has focus, and says so with [`Board::key_down`] /
//! [`Board::key_up`]); a key that types sends the two cats a step along the ridge, in the same frame. Hold ⌘ (Ctrl on
//! Windows, [`Board::set_hold`]) and the keyboard becomes the app's map: the keys that go somewhere show where, the
//! rest step back. With the cats out on the desktop ([`Board::set_out`]) an empty cushion waits on the space bar.
//!
//! FINAL.md §2.1 asks for a lower keyboard than the prototype's (a key pitch of about 44 points instead of 56):
//! [`Board::new`] takes the pitch, and everything that is not hand-cut pixels scales with it.
//!
//! The picture is a place framed as a keyboard frames it, with depth at level 2 (as the prototype's page asks), calm,
//! fading out over 18 points at the bottom. No clock (the platform ticks it with [`Board::step`] while
//! [`Board::busy`]), no randomness, no file, no `unsafe`, no panic on any input.

use crate::cats::{self, CatSprite};
use crate::engine::Key as KeyKind;
use crate::noise::{bayer, h2, round};
use crate::page::{self, Type};
use crate::pools::{PixelHanzi, Pools};
use crate::raster::Canvas;
use crate::scape::Scape;
use crate::scenes::{self, ALL};
use crate::sink::Sink;
use crate::theme::{Colors, Layout, Theme};
use crate::world::{CatId, World};

/// Which keycaps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Os {
    #[default]
    Mac,
    Windows,
}

/// Which way of typing the keys are printed for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ime {
    /// 全鍵拼音: the letters.
    #[default]
    Pinyin,
    /// 注音（大千）: each key's Zhuyin, its letter small in the corner.
    Zhuyin,
}

/// The prototype's key pitch.
pub const PITCH: f64 = 56.0;
/// Keys across a row, in units of the pitch.
pub const UNITS: f64 = 15.0;

const MAC_ROWS: [&str; 5] = [
    "Backquote Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 Digit0 Minus Equal Backspace:2",
    "Tab:1.5 KeyQ KeyW KeyE KeyR KeyT KeyY KeyU KeyI KeyO KeyP BracketLeft BracketRight Backslash:1.5",
    "CapsLock:1.75 KeyA KeyS KeyD KeyF KeyG KeyH KeyJ KeyK KeyL Semicolon Quote Enter:2.25",
    "ShiftLeft:2.25 KeyZ KeyX KeyC KeyV KeyB KeyN KeyM Comma Period Slash ShiftRight:2.75",
    "Fn ControlLeft AltLeft MetaLeft:1.25 Space:5.5 MetaRight:1.25 AltRight ArrowLeft ArrowUD ArrowRight",
];
const WIN_ROWS: [&str; 5] = [
    MAC_ROWS[0],
    MAC_ROWS[1],
    MAC_ROWS[2],
    MAC_ROWS[3],
    "ControlLeft:1.25 Fn MetaLeft:1.25 AltLeft:1.25 Space:4.75 AltRight:1.25 ControlRight:1.25 ArrowLeft ArrowUD ArrowRight",
];

/// The keyboard's own legends cut by hand in 5 × 7 cells (`G7`), beside the engine's letters ([`page::F5`]).
const G7: &[(&str, &[&str])] = &[
    ("0", &[".XXX.", "X...X", "X..XX", "X.X.X", "XX..X", "X...X", ".XXX."]),
    ("1", &["..X..", ".XX..", "..X..", "..X..", "..X..", "..X..", ".XXX."]),
    ("2", &[".XXX.", "X...X", "....X", "...X.", "..X..", ".X...", "XXXXX"]),
    ("3", &["XXXXX", "...X.", "..X..", "...X.", "....X", "X...X", ".XXX."]),
    ("4", &["...X.", "..XX.", ".X.X.", "X..X.", "XXXXX", "...X.", "...X."]),
    ("5", &["XXXXX", "X....", "XXXX.", "....X", "....X", "X...X", ".XXX."]),
    ("6", &["..XX.", ".X...", "X....", "XXXX.", "X...X", "X...X", ".XXX."]),
    ("7", &["XXXXX", "....X", "...X.", "..X..", ".X...", ".X...", ".X..."]),
    ("8", &[".XXX.", "X...X", "X...X", ".XXX.", "X...X", "X...X", ".XXX."]),
    ("9", &[".XXX.", "X...X", "X...X", ".XXXX", "....X", "...X.", ".XX.."]),
    ("`", &[".X...", "..X..", ".....", ".....", ".....", ".....", "....."]),
    ("-", &[".....", ".....", ".....", "XXXXX", ".....", ".....", "....."]),
    ("=", &[".....", ".....", "XXXXX", ".....", "XXXXX", ".....", "....."]),
    ("[", &[".XXX.", ".X...", ".X...", ".X...", ".X...", ".X...", ".XXX."]),
    ("]", &[".XXX.", "...X.", "...X.", "...X.", "...X.", "...X.", ".XXX."]),
    ("\\", &[".....", "X....", ".X...", "..X..", "...X.", "....X", "....."]),
    (";", &[".....", "..X..", ".....", ".....", "..X..", "..X..", ".X..."]),
    ("'", &["..X..", "..X..", ".X...", ".....", ".....", ".....", "....."]),
    (",", &[".....", ".....", ".....", ".....", "..X..", "..X..", ".X..."]),
    (".", &[".....", ".....", ".....", ".....", ".....", ".XX..", ".XX.."]),
    ("/", &[".....", "....X", "...X.", "..X..", ".X...", "X....", "....."]),
    ("cmd", &["XX...XX", "X.X.X.X", ".XXXXX.", "..X.X..", ".XXXXX.", "X.X.X.X", "XX...XX"]),
    ("opt", &["XXX..XXXX", "...X.....", "....X....", ".....X...", "......XXX"]),
    ("ctrl", &["..X..", ".X.X.", "X...X"]),
    ("tab", &["X.....X..", "X......X.", "XXXXXXXXX", "X......X.", "X.....X.."]),
    ("caps", &["...X...", "..X.X..", ".X...X.", "XX...XX", "..X.X..", "..XXX..", ".......", "..XXX.."]),
    ("win", &["XXX.XXX", "XXX.XXX", "XXX.XXX", ".......", "XXX.XXX", "XXX.XXX", "XXX.XXX"]),
    ("left", &["..X..", ".XX..", "XXXXX", ".XX..", "..X.."]),
    ("right", &["..X..", "..XX.", "XXXXX", "..XX.", "..X.."]),
    ("ud", &["..X..", ".XXX.", ".....", ".XXX.", "..X.."]),
];

fn g7(name: &str) -> Option<&'static [&'static str]> {
    G7.iter().find(|(n, _)| *n == name).map(|(_, r)| *r).or_else(|| page::f5(name))
}

const PUNCT: [(&str, &str); 11] = [("Backquote", "`"), ("Minus", "-"), ("Equal", "="), ("BracketLeft", "["), ("BracketRight", "]"), ("Backslash", "\\"), ("Semicolon", ";"), ("Quote", "'"), ("Comma", ","), ("Period", "."), ("Slash", "/")];

/// 注音 on the 大千 layout (the one printed on keyboards sold in Taiwan).
const DAQIAN: [(&str, &str); 41] = [
    ("Digit1", "ㄅ"), ("Digit2", "ㄉ"), ("Digit3", "ˇ"), ("Digit4", "ˋ"), ("Digit5", "ㄓ"), ("Digit6", "ˊ"), ("Digit7", "˙"), ("Digit8", "ㄚ"), ("Digit9", "ㄞ"), ("Digit0", "ㄢ"), ("Minus", "ㄦ"),
    ("KeyQ", "ㄆ"), ("KeyW", "ㄊ"), ("KeyE", "ㄍ"), ("KeyR", "ㄐ"), ("KeyT", "ㄔ"), ("KeyY", "ㄗ"), ("KeyU", "ㄧ"), ("KeyI", "ㄛ"), ("KeyO", "ㄟ"), ("KeyP", "ㄣ"),
    ("KeyA", "ㄇ"), ("KeyS", "ㄋ"), ("KeyD", "ㄎ"), ("KeyF", "ㄑ"), ("KeyG", "ㄕ"), ("KeyH", "ㄘ"), ("KeyJ", "ㄨ"), ("KeyK", "ㄜ"), ("KeyL", "ㄠ"), ("Semicolon", "ㄤ"),
    ("KeyZ", "ㄈ"), ("KeyX", "ㄌ"), ("KeyC", "ㄏ"), ("KeyV", "ㄒ"), ("KeyB", "ㄖ"), ("KeyN", "ㄙ"), ("KeyM", "ㄩ"), ("Comma", "ㄝ"), ("Period", "ㄡ"), ("Slash", "ㄥ"),
];

/// What each key does in the app while ⌘ (Ctrl) is held (`MAPKEYS`): its sign, and where it goes.
pub const MAP: [(&str, &str, &str); 10] = [
    ("Digit0", "home", "首頁"),
    ("Digit1", "hut", "鍵盤設定"),
    ("Digit2", "lantern", "鍵盤衣櫥"),
    ("Digit3", "light", "行旅"),
    ("Digit4", "torii", "爪印本"),
    ("Digit5", "photo", "生活照"),
    ("KeyK", "post", "路牌"),
    ("KeyT", "caret", "試打"),
    ("KeyW", "door", "收起"),
    ("Comma", "key", "快捷鍵"),
];

/// Where ⌘ (Ctrl) with this key goes, by the key's code: its sign's picture and its name.
#[must_use]
pub fn map_key(code: &str) -> Option<(&'static str, &'static str)> {
    MAP.iter().find(|m| m.0 == code).map(|m| (m.1, m.2))
}

/// One key: its code (as the web's `KeyboardEvent.code`: `KeyA`, `Digit1`, `Space`, `MetaLeft`…; the up and down
/// arrows share `ArrowUD`), its rectangle in points from the board's top-left, its row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyCap {
    pub code: &'static str,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub row: usize,
}

/// What a key shows (`legendOf`).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Legend {
    Bits { rows: &'static [&'static str], half: bool, word: Option<&'static str>, accent: bool },
    Zhuyin { zy: &'static str, small: &'static str },
    Text(&'static str),
    Space,
    Blank,
}

fn legend_of(code: &str, os: Os, ime: Ime) -> Legend {
    let plain = |rows| Legend::Bits { rows, half: false, word: None, accent: false };
    let ch: Option<&'static str> = if let Some(l) = code.strip_prefix("Key") {
        page::F5.iter().map(|f| f.0).find(|n| n.eq_ignore_ascii_case(l))
    } else if let Some(d) = code.strip_prefix("Digit") {
        G7.iter().map(|g| g.0).find(|n| *n == d)
    } else {
        PUNCT.iter().find(|p| p.0 == code).map(|p| p.1)
    };
    if let Some(ch) = ch {
        if ime == Ime::Zhuyin {
            if let Some(&(_, zy)) = DAQIAN.iter().find(|d| d.0 == code) {
                return Legend::Zhuyin { zy, small: ch };
            }
        }
        return g7(ch).map_or(Legend::Blank, plain);
    }
    let mac = os == Os::Mac;
    let bits = |name: &str| g7(name).map_or(Legend::Blank, plain);
    match code {
        "Backspace" => bits("⌫"),
        "Tab" => bits("tab"),
        "CapsLock" => bits("caps"),
        "Enter" => g7("確認").map_or(Legend::Blank, |rows| Legend::Bits { rows, half: false, word: None, accent: true }),
        "ShiftLeft" | "ShiftRight" => bits("⇧"),
        "Space" => Legend::Space,
        "Fn" => Legend::Text(if mac { "fn" } else { "Fn" }),
        "ControlLeft" | "ControlRight" if mac => g7("ctrl").map_or(Legend::Blank, |rows| Legend::Bits { rows, half: false, word: Some("control"), accent: false }),
        "ControlLeft" | "ControlRight" => Legend::Text("Ctrl"),
        "AltLeft" | "AltRight" if mac => g7("opt").map_or(Legend::Blank, |rows| Legend::Bits { rows, half: false, word: Some("option"), accent: false }),
        "AltLeft" | "AltRight" => Legend::Text("Alt"),
        "MetaLeft" | "MetaRight" if mac => g7("cmd").map_or(Legend::Blank, |rows| Legend::Bits { rows, half: false, word: Some("command"), accent: false }),
        "MetaLeft" | "MetaRight" => bits("win"),
        "ArrowLeft" | "ArrowRight" | "ArrowUD" => {
            let name = match code {
                "ArrowLeft" => "left",
                "ArrowRight" => "right",
                _ => "ud",
            };
            g7(name).map_or(Legend::Blank, |rows| Legend::Bits { rows, half: true, word: None, accent: false })
        }
        _ => Legend::Blank,
    }
}

/// The keys of a layout at a pitch: `keyRectsFor`.
fn key_rects(os: Os, pitch: f64, top: f64, row_h: f64) -> Vec<KeyCap> {
    let rows = if os == Os::Mac { &MAC_ROWS } else { &WIN_ROWS };
    let mut out = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let mut x = 0.0;
        for tok in row.split(' ') {
            let (code, w) = tok.split_once(':').map_or((tok, 1.0), |(c, w)| (c, w.parse::<f64>().unwrap_or(1.0)));
            let code: &'static str = ALL_CODES.iter().copied().find(|c| *c == code).unwrap_or("");
            out.push(KeyCap { code, x: x * pitch, y: top + r as f64 * row_h, w: w * pitch, h: row_h, row: r });
            x += w;
        }
    }
    out
}

/// Every code a layout has (so the keys can hold `'static` names).
const ALL_CODES: [&str; 78] = [
    "Backquote", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8", "Digit9", "Digit0", "Minus", "Equal", "Backspace",
    "Tab", "KeyQ", "KeyW", "KeyE", "KeyR", "KeyT", "KeyY", "KeyU", "KeyI", "KeyO", "KeyP", "BracketLeft", "BracketRight", "Backslash",
    "CapsLock", "KeyA", "KeyS", "KeyD", "KeyF", "KeyG", "KeyH", "KeyJ", "KeyK", "KeyL", "Semicolon", "Quote", "Enter",
    "ShiftLeft", "KeyZ", "KeyX", "KeyC", "KeyV", "KeyB", "KeyN", "KeyM", "Comma", "Period", "Slash", "ShiftRight",
    "Fn", "ControlLeft", "AltLeft", "MetaLeft", "Space", "MetaRight", "AltRight", "ArrowLeft", "ArrowUD", "ArrowRight", "ControlRight",
    "ArrowUp", "ArrowDown", "Escape", "Delete", "Home", "End", "PageUp", "PageDown", "F1", "F2", "F3", "F4", "F5", "IntlBackslash",
];

/// The ring a key sends out with depth (`RING`): four still pictures, these radii, this much of the screen.
const RING_RADII: [f64; 4] = [12.0, 22.0, 32.0, 42.0];
const RING_COVER: [f64; 4] = [1.0, 0.72, 0.46, 0.24];

/// The keyboard hero: its keys, its place, its two cats.
pub struct Board {
    os: Os,
    ime: Ime,
    pitch: f64,
    width: f64,
    height: f64,
    keys: Vec<KeyCap>,
    held: Vec<&'static str>,
    hold: bool,
    composing: bool,
    out: bool,
    place: usize,
    world: World,
    scape: Scape,
    layout: Layout,
    pools: Pools,
    /// The ring on now: where, and which of its four pictures.
    ring: Option<(f64, f64, usize)>,
    worn: bool,
    /// The land as last drawn, and what it was drawn for: a key that only lights a key draws over it.
    land: Option<(u64, Vec<u32>)>,
}

impl Board {
    /// A board of `os`'s keycaps printed for `ime`, at a key pitch of `pitch` points (the prototype's 56; FINAL.md asks
    /// for about 44), in the sea, light, at level 2 with depth.
    #[must_use]
    pub fn new(os: Os, ime: Ime, pitch: f64) -> Self {
        let mut b = Self {
            os,
            ime,
            pitch: 0.0,
            width: 0.0,
            height: 0.0,
            keys: Vec::new(),
            held: Vec::new(),
            hold: false,
            composing: false,
            out: false,
            place: scenes::index_of("海").unwrap_or(0),
            world: World::new(Theme::new(false, 2)),
            scape: Scape::new(),
            layout: Layout::none(),
            pools: Pools::new(PixelHanzi::Removed),
            ring: None,
            worn: false,
            land: None,
        };
        b.world.form_fix = Some(1.0);
        b.lay_out(pitch);
        b
    }

    fn scale(&self) -> f64 {
        self.pitch / PITCH
    }

    fn lay_out(&mut self, pitch: f64) {
        let pitch = if pitch.is_finite() { pitch.clamp(24.0, 160.0).round() } else { PITCH };
        let s = pitch / PITCH;
        let row_h = (54.0 * s).round();
        let top = (79.0 * s).round();
        self.pitch = pitch;
        self.width = UNITS * pitch;
        self.height = top + 5.0 * row_h + 6.0;
        self.keys = key_rects(self.os, pitch, top, row_h);
        let centers: Vec<f64> = (0..5).map(|r| top + f64::from(r) * row_h + row_h / 2.0).collect();
        // the rows framing puts the cats' ridge where the prototype has it (150 points at 56), the skyline at 40
        let ridge = (150.0 * s).round();
        let mid = (centers[0] + centers[1]) / 2.0;
        let mut layout = Layout::new(self.width, self.height, &centers, 2.0 * (ridge - mid + 2.0), (20.0 * s).round(), (40.0 * s).round() - 6.0, 0.0);
        layout.skyline_floor = 0.0;
        self.layout = layout;
        self.quiet();
        self.worn = false;
    }

    /// The land thins round each key's legend (`boardQuiet`).
    fn quiet(&mut self) {
        let mw = (self.width / 2.0).ceil() as usize + 8;
        let mh = (self.height / 2.0).ceil() as usize + 8;
        let mut m = vec![1.0f32; mw * mh];
        for k in &self.keys {
            let (cx, cy) = (k.x + k.w / 2.0, k.y + k.h / 2.0);
            let (hw, hh) = ((k.w / 2.0 - 6.0).min(15.0), 14.0);
            let y0 = ((cy - hh - 8.0) / 2.0).floor() as i64;
            let y1 = ((cy + hh + 8.0) / 2.0).ceil() as i64;
            let x0 = ((cx - hw - 8.0) / 2.0).floor() as i64;
            let x1 = ((cx + hw + 8.0) / 2.0).ceil() as i64;
            for y in y0.max(0)..=y1.min(mh as i64 - 1) {
                for x in x0.max(0)..=x1.min(mw as i64 - 1) {
                    let d = (((x * 2 + 1) as f64 - cx).abs() - hw).max(0.0).hypot((((y * 2 + 1) as f64 - cy).abs() - hh).max(0.0));
                    let v = if d >= 8.0 { 1.0 } else { 0.45 + 0.55 * (d / 8.0).powf(1.4) };
                    let at = y as usize * mw + x as usize;
                    if (v as f32) < m[at] {
                        m[at] = v as f32;
                    }
                }
            }
        }
        self.scape.set_quiet(m, mw, mh);
    }

    fn wear(&mut self) {
        if self.worn {
            return;
        }
        self.world.scene = self.place;
        self.scape.wear(&self.world.theme, self.place, &self.layout);
        self.scape.fade = Some(18.0);
        self.world.gain = self.scape.walk_gain();
        self.world.lanes = None;
        self.quiet();
        self.worn = true;
    }

    // ---- settings ---------------------------------------------------------------------------------------------------

    /// The board's size in points.
    #[must_use]
    pub fn size(&self) -> (f64, f64) {
        (self.width, self.height)
    }

    /// The keys, for hit testing (a click on one is a key).
    #[must_use]
    pub fn keys(&self) -> &[KeyCap] {
        &self.keys
    }

    /// The keycaps and the way of typing they are printed for.
    pub fn set_layout(&mut self, os: Os, ime: Ime) {
        if (os, ime) != (self.os, self.ime) {
            self.os = os;
            self.ime = ime;
            let p = self.pitch;
            self.lay_out(p);
        }
    }

    /// The key pitch in points.
    pub fn set_pitch(&mut self, pitch: f64) {
        self.lay_out(pitch);
    }

    /// The place the board stands in (an index of [`crate::scenes::ALL`]; past the last, the last).
    pub fn set_place(&mut self, place: usize) {
        let p = place.min(ALL.len() - 1);
        if p != self.place {
            self.place = p;
            self.worn = false;
        }
    }

    /// Light or dark, the effects level (0–3), the system's reduced motion, depth.
    pub fn set_theme(&mut self, dark: bool, level: i32, still: bool, deep: bool) {
        let t = Theme { dark, level: level.clamp(0, 3), still, deep, ..Theme::new(dark, 2) };
        if still || !deep || t.level < 2 {
            self.ring = None; // a ring going out stops with the motion
        }
        if t != self.world.theme {
            self.world.theme = t;
            self.worn = false;
        }
    }

    /// Light or dark.
    pub fn set_dark(&mut self, dark: bool) {
        let t = self.world.theme;
        self.set_theme(dark, t.level, t.still, t.deep);
    }

    /// ⌘ (Ctrl on Windows) held: the keyboard is the app's map, and the cats step aside.
    pub fn set_hold(&mut self, on: bool) {
        self.hold = on;
    }

    /// Something is being composed: the space bar shows that it will choose.
    pub fn set_composing(&mut self, on: bool) {
        self.composing = on;
    }

    /// The cats are out on the desktop: an empty cushion waits on the space bar.
    pub fn set_out(&mut self, out: bool) {
        self.out = out;
    }

    // ---- keys -------------------------------------------------------------------------------------------------------

    /// A key went down (its web `code`). Its key lights while it is held; a key that types sends the cats a step and a
    /// ring out from it. Returns whether the board has such a key.
    pub fn key_down(&mut self, code: &str) -> bool {
        let code = if matches!(code, "ArrowUp" | "ArrowDown") { "ArrowUD" } else { code };
        let Some(k) = self.keys.iter().find(|k| k.code == code).copied() else { return false };
        if !self.held.contains(&k.code) {
            self.held.push(k.code);
        }
        if self.hold || matches!(k.code, "MetaLeft" | "MetaRight" | "ControlLeft" | "ControlRight" | "AltLeft" | "AltRight" | "ShiftLeft" | "ShiftRight" | "Fn") {
            return true; // a shortcut, or a modifier: the app's, not a step
        }
        self.wear();
        let at = (k.x + k.w / 2.0, k.y + k.h / 2.0);
        let w = &mut self.world;
        let kind = match k.code {
            "Backspace" => KeyKind::Delete,
            "Space" => KeyKind::Space,
            "Enter" => KeyKind::Return,
            c if c.starts_with("Key") || c.starts_with("Digit") || PUNCT.iter().any(|p| p.0 == c) => KeyKind::Letter,
            _ => KeyKind::Other,
        };
        match kind {
            KeyKind::Letter => w.letter("", Some(at)),
            KeyKind::Delete => w.backspace(Some(at)),
            KeyKind::Space | KeyKind::Return if self.composing => w.chosen(Some(at)),
            KeyKind::Space => w.plain(Some(at), false),
            KeyKind::Return => w.plain(Some(at), true),
            KeyKind::Other => w.other(Some(at)),
        }
        w.spectacle.reset();
        if w.theme.deep && w.theme.level >= 2 && !w.theme.still {
            self.ring = Some((at.0, at.1, 0));
        }
        true
    }

    /// A key came up.
    pub fn key_up(&mut self, code: &str) {
        let code = if matches!(code, "ArrowUp" | "ArrowDown") { "ArrowUD" } else { code };
        self.held.retain(|c| *c != code);
    }

    /// The window lost focus: every key is up.
    pub fn release_all(&mut self) {
        self.held.clear();
    }

    /// One tick (twelve a second while [`Board::busy`]): the ground comes down under a step, the ring goes on, the cats
    /// settle. Returns whether the picture changed.
    pub fn step(&mut self) -> bool {
        self.wear();
        let mut changed = self.world.land();
        if let Some((x, y, f)) = self.ring {
            self.ring = (f + 1 < RING_RADII.len()).then_some((x, y, f + 1));
            changed = true;
        }
        let scape = &self.scape;
        changed |= self.world.step(&self.layout, scape.rows_framing(), scape.ready(), &|x| scape.ridge_at(x));
        self.world.spectacle.reset();
        changed
    }

    /// The world (for tests and tools).
    #[must_use]
    pub fn world(&self) -> &World {
        &self.world
    }

    /// Whether a ring is going out from a key now.
    #[must_use]
    pub fn ring_on(&self) -> bool {
        self.ring.is_some()
    }

    /// Whether another tick is worth taking.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.ring.is_some() || self.world.busy() || self.world.pos < f64::from(self.world.target)
    }

    // ---- drawing ----------------------------------------------------------------------------------------------------

    /// A canvas the board's size at `k`.
    #[must_use]
    pub fn canvas(&self, k: u32) -> Canvas<'static> {
        Canvas::new(self.width as u32, self.height as u32, k)
    }

    /// What the land would show now: the place, the theme, where the land has got to by whole cells, the turn of the
    /// type, the fog, a glitch, the canvas.
    fn land_key(&self, canvas: &Canvas) -> u64 {
        let w = &self.world;
        let t = &w.theme;
        let mut h = 0xCBF2_9CE4_8422_2325u64;
        let mut mix = |v: u64| h = (h ^ v).wrapping_mul(0x0100_0000_01B3).rotate_left(5);
        mix(self.place as u64);
        mix(u64::from(t.dark) | u64::from(t.still) << 1 | u64::from(t.deep) << 2 | (t.level as u64) << 3);
        mix(self.scape.land_key(w) as u64);
        mix(w.run().to_bits());
        mix(w.epoch as u64);
        mix(w.fog.to_bits());
        mix(if w.tick < w.glitch { w.tick as u64 } else { u64::MAX });
        mix(u64::from(canvas.k) | u64::from(canvas.width) << 8 | u64::from(canvas.height) << 32);
        mix((i64::from(canvas.origin.0) << 32 | i64::from(canvas.origin.1) & 0xFFFF_FFFF) as u64);
        mix(self.pitch.to_bits() ^ (self.os as u64) << 1);
        h
    }

    /// Draws the board into `canvas` (its size at any `k`; another is drawn into from its top-left). The land is kept
    /// between frames: a key that only lights a key, a ring and a step of the cats draw over the land kept.
    pub fn draw(&mut self, canvas: &mut Canvas) {
        self.wear();
        let c = Colors::of(self.world.theme.dark);
        let key = self.land_key(canvas);
        match &self.land {
            Some((k, land)) if *k == key && land.len() == canvas.pixels.len() => canvas.pixels.copy_from_slice(land),
            _ => {
                self.scape.draw(&self.world, &self.pools, canvas, c);
                if let Some(t) = self.scape.tear(&self.world) {
                    canvas.apply_tear(&t);
                }
                self.land = Some((key, canvas.pixels.clone()));
            }
        }
        self.draw_ring(canvas, c);
        if self.world.theme.deep && !self.world.theme.opaque {
            self.scape.draw_near(&self.world, canvas, c, false);
        }
        self.draw_keys(canvas, c);
        if !self.hold && !self.out {
            self.draw_cats(canvas, c);
        }
        if self.hold {
            let text = if self.os == Os::Mac { "放開 ⌘，回到鍵盤" } else { "放開 Ctrl，回到鍵盤" };
            let w = page::text_width(canvas.glyphs(), text, 1);
            page::say(canvas, text, self.width - 12.0 - w, 20.0 * self.scale().max(0.6), Type::ink(c.ink).halo(c.paper));
        }
    }

    /// The ring a key sent out (`drawRings`, with depth): a band of the picture's pixels, ink with a rim of paper.
    fn draw_ring(&self, sink: &mut dyn Sink, c: Colors) {
        let Some((px, py, step)) = self.ring else { return };
        let (r, life) = (RING_RADII[step], RING_COVER[step]);
        let f = 2.0;
        let (x0, x1) = (((px - r - 6.0) / f).floor() as i32, ((px + r + 6.0) / f).ceil() as i32);
        let (y0, y1) = (((py - (r + 6.0) / 1.4) / f).floor() as i32, ((py + (r + 6.0) / 1.4) / f).ceil() as i32);
        for y in y0..=y1.min((self.height / f).ceil() as i32) {
            for x in x0.max(0)..=x1.min((self.width / f).ceil() as i32) {
                let d = ((f64::from(x) * f + 1.0 - px).hypot((f64::from(y) * f + 1.0 - py) * 1.4) - r).abs();
                if d > 7.0 {
                    continue;
                }
                let b = bayer(x, y);
                let ink = if d <= 2.0 {
                    b < 1.4 * life
                } else if d <= 4.0 {
                    b < 0.7 * life * (1.0 - (d - 2.0) / 2.0)
                } else {
                    false
                };
                let rim = !ink && d > 3.0 && d <= 5.0 && b < 0.5 * life;
                if ink || rim {
                    sink.rect(f64::from(x) * f, f64::from(y) * f, f, f, if ink { c.ink } else { c.paper });
                }
            }
        }
    }

    fn draw_keys(&self, cv: &mut Canvas, c: Colors) {
        let dark = self.world.theme.dark;
        let s = self.scale();
        let mute = if dark { 0xFF7A_756B } else { 0xFF7D_766B };
        let corner = page::mix(c.ink, c.paper, if dark { 0.45 } else { 0.5 });
        let dim = if dark { 0.28 } else { 0.22 };
        let hold_key = if self.os == Os::Mac { "MetaLeft" } else { "ControlLeft" };
        let even = |v: f64| f64::from(round(v / 2.0)) * 2.0;
        for k in &self.keys {
            let legend = legend_of(k.code, self.os, self.ime);
            let (cx, cy) = (k.x + k.w / 2.0, k.y + k.h / 2.0);
            let down = self.held.contains(&k.code) || (self.hold && k.code == hold_key);
            let mapped = if self.hold { map_key(k.code) } else { None };
            // the case: four corner marks show where each key is, and leave the land free
            let (x0, y0) = (f64::from(round(k.x + 3.0)), f64::from(round(k.y + 4.0)));
            let (x1, y1) = (f64::from(round(k.x + k.w - 5.0)), f64::from(round(k.y + k.h - 6.0)));
            for (ax, ay, sx, sy) in [(x0, y0, 1.0, 1.0), (x1, y0, -1.0, 1.0), (x0, y1, 1.0, -1.0), (x1, y1, -1.0, -1.0)] {
                cv.rect(if sx > 0.0 { ax } else { ax - 4.0 }, ay, 6.0, 2.0, corner);
                cv.rect(ax, if sy > 0.0 { ay } else { ay - 4.0 }, 2.0, 6.0, corner);
            }
            let alpha = if self.hold && mapped.is_none() && !down { dim } else { 1.0 };
            let a = |color: u32| Colors::with_alpha(color, alpha);
            let accent = matches!(legend, Legend::Bits { accent: true, .. });
            if down || mapped.is_some() {
                let w = even(k.w - 12.0).max(4.0);
                let h = even(40.0 * s);
                let (x, y) = (even(cx - w / 2.0), even(cy - h / 2.0));
                page::stepped(cv, x - 2.0, y - 2.0, w + 4.0, h + 4.0, 2.0, a(c.paper));
                page::stepped(cv, x, y, w, h, 2.0, a(if mapped.is_some() && !down { c.paper } else { c.ink }));
                if mapped.is_some() && !down {
                    page::stepped_ring(cv, x, y, w, h, 2.0, c.ink);
                }
            }
            if accent && !down {
                let aw = even(k.w - 16.0).max(4.0);
                let ah = even(38.0 * s);
                let (ax, y) = (even(cx - aw / 2.0), even(cy - ah / 2.0));
                page::stepped(cv, ax - 2.0, y - 2.0, aw + 4.0, ah + 4.0, 2.0, a(c.paper));
                page::stepped(cv, ax, y, aw, ah, 2.0, a(c.red));
            }
            let ink = a(if down || accent { c.paper } else { c.ink });
            let halo = if down || accent || mapped.is_some() { None } else { Some(a(c.paper)) };
            if let (Some((sign, label)), false) = (mapped, down) {
                if let Some(pat) = page::pattern(sign) {
                    let u = 2.0;
                    let (pw, ph) = (pat[0].len() as f64 * u, pat.len() as f64 * u);
                    page::stamp(cv, pat, f64::from(round(cx - pw / 2.0)), f64::from(round(cy - 6.0 * s - ph / 2.0)), u, None, c, dark, None);
                }
                page::say(cv, label, cx, cy + 12.0 * s, Type::ink(c.ink).centre());
                continue;
            }
            match legend {
                Legend::Space => {
                    let inset = (24.0 * s).round();
                    let (x0, x1, yb) = (f64::from(round(k.x + inset)), f64::from(round(k.x + k.w - inset)), f64::from(round(cy + 4.0)));
                    if !down {
                        cv.rect(x0 - 3.0, yb - 9.0, x1 - x0 + 6.0, 14.0, a(c.paper));
                    }
                    cv.rect(x0, yb, x1 - x0, 3.0, ink);
                    cv.rect(x0, yb - 6.0, 3.0, 6.0, ink);
                    cv.rect(x1 - 3.0, yb - 6.0, 3.0, 6.0, ink);
                    if self.composing {
                        cv.rect(x0 + 6.0, yb - 6.0, x1 - x0 - 12.0, 3.0, ink);
                    }
                    if self.out && !self.hold {
                        // the cushion they sleep on, left empty while they are out
                        let (cw, ch) = (44.0, 10.0);
                        let (qx, qy) = (f64::from(round(cx - cw / 2.0)), yb - 6.0 - ch);
                        page::step_rect(cv, qx - 2.0, qy - 2.0, cw + 4.0, ch + 4.0, 2.0, c.paper);
                        page::step_rect(cv, qx, qy, cw, ch, 2.0, c.ink);
                        page::step_rect(cv, qx + 2.0, qy + 2.0, cw - 4.0, ch - 4.0, 2.0, c.red);
                        cv.rect(qx + 8.0, qy + 4.0, cw - 16.0, 2.0, page::mix(c.red, c.paper, 0.45));
                    }
                }
                Legend::Zhuyin { zy, small } => {
                    page::say(cv, zy, cx + 3.0, cy + 2.0, Type { ink, halo, scale: 2, centre: true });
                    let sm = if down { c.paper } else { mute };
                    page::say(cv, small, k.x + 10.0, k.y + 13.0, Type { ink: a(sm), halo: if down { None } else { Some(a(c.paper)) }, scale: 1, centre: false });
                }
                Legend::Bits { rows, half, word, .. } => {
                    let u = if half { 2.0 } else { 3.0 };
                    page::bits(cv, rows, cx, cy - if word.is_some() { 6.0 } else { 0.0 }, u, ink, halo);
                    if let Some(word) = word {
                        let sm = if down { c.paper } else { mute };
                        page::say(cv, word, cx, cy + 13.0, Type { ink: a(sm), halo: if down { None } else { Some(a(c.paper)) }, scale: 1, centre: true });
                    }
                }
                Legend::Text(t) => {
                    page::say(cv, t, cx, cy, Type { ink, halo, scale: 1, centre: true });
                }
                Legend::Blank => {}
            }
        }
    }

    /// The two of them walk on the ridge between the rows of keys (`drawCats`), each on its shadow.
    fn draw_cats(&self, cv: &mut Canvas, c: Colors) {
        let w = &self.world;
        let dark = w.theme.dark;
        let mx = f64::from(round(self.width * 0.26));
        let suit = ALL[self.place].suit;
        let mood = w.mood.is_some() && w.tick < w.mood_until;
        let lifted = w.theme.deep && w.pos < f64::from(w.target) && !w.theme.still && w.tick >= w.glitch && !mood;
        for (cat, x) in [(CatId::Momo, mx), (CatId::Mimi, mx + 62.0)] {
            let st = w.cat_state(cat);
            let walking = matches!(st.pose, "walkA" | "walkB");
            let feet = self.scape.ridge_at(x + 20.0) + 2.0 - if lifted && walking { 2.0 } else { 0.0 };
            let hop = if st.hop { [0.0, -3.0, -5.0, -3.0, 0.0][w.tick.wrapping_sub(w.hop_at).clamp(0, 4) as usize] } else { 0.0 };
            if w.theme.deep {
                // its shadow: a dash under its feet, and a wedge away from the light
                let ink = if dark { c.paper } else { c.ink };
                let side = -self.scape.light_side();
                let len = f64::from(round(14.0 + 30.0 * self.scape.low_light()));
                let (x0, y0) = (round(x), round(feet));
                for b in 0..3 {
                    for a in 0..40 {
                        let e = 1.0 - ((f64::from(a) - 20.0) / 20.0).powi(2) - f64::from(b) * 0.22;
                        if bayer(a + x0, b) < e * 0.85 {
                            cv.rect(f64::from(x0 + a), f64::from(y0 + b), 1.0, 1.0, ink);
                        }
                    }
                }
                for b in 0..2 {
                    let mut a = 0.0;
                    while a < len - f64::from(b) * 8.0 {
                        let sx = if side < 0 { f64::from(x0) + 6.0 - a } else { f64::from(x0) + 34.0 + a };
                        if bayer((sx as i32) >> 1, b) < if a < len / 2.0 { 0.5 } else { 0.25 } {
                            cv.rect(sx, f64::from(y0 + b * 2), 2.0, 2.0, ink);
                        }
                        a += 2.0;
                    }
                }
            }
            let night = dark && cat == CatId::Mimi && !mood;
            let top = f64::from(round(feet - cats::tall(cat) as f64 * 2.0 + hop));
            let sprite = CatSprite { cat, pose: st.pose, face: st.face, x: f64::from(round(x)), y: top, px: 2.0, eyes_only: night, suit, alpha: 1.0 };
            if w.tick < w.glitch {
                let ax = f64::from(round(x - 6.0 - 10.0 * h2(w.tick, x as i32)));
                cats::draw(cv, &CatSprite { x: ax, alpha: 0.4, ..sprite }, c, dark);
            }
            cats::draw(cv, &sprite, c, dark);
            if st.z {
                for i in 0..3 {
                    let zx = x + 36.0 + f64::from(i) * 9.0 + f64::from(((w.tick / 8) + i) % 2);
                    cv.key_type('ㄗ', zx, feet - 24.0 - f64::from(i) * 10.0, 12, c.ink, Some(c.paper), None);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layouts_are_fifteen_keys_wide() {
        for os in [Os::Mac, Os::Windows] {
            let b = Board::new(os, Ime::Pinyin, PITCH);
            assert_eq!(b.size(), (840.0, 355.0));
            for r in 0..5 {
                let right = b.keys().iter().filter(|k| k.row == r).map(|k| k.x + k.w).fold(0.0, f64::max);
                assert_eq!(right, 840.0, "row {r} of {os:?}");
            }
            assert!(b.keys().iter().all(|k| !k.code.is_empty()), "every code is known");
        }
        let small = Board::new(Os::Mac, Ime::Zhuyin, 44.0);
        assert_eq!(small.size().0, 660.0);
        assert!(small.size().1 < 300.0, "the lower board FINAL.md asks for");
    }

    #[test]
    fn legends_follow_the_layout_and_the_way_of_typing() {
        assert!(matches!(legend_of("KeyA", Os::Mac, Ime::Pinyin), Legend::Bits { .. }));
        assert_eq!(legend_of("KeyJ", Os::Mac, Ime::Zhuyin), Legend::Zhuyin { zy: "ㄨ", small: "j" });
        assert_eq!(legend_of("ControlLeft", Os::Windows, Ime::Pinyin), Legend::Text("Ctrl"));
        assert!(matches!(legend_of("MetaLeft", Os::Mac, Ime::Pinyin), Legend::Bits { word: Some("command"), .. }));
        assert!(matches!(legend_of("Enter", Os::Mac, Ime::Pinyin), Legend::Bits { accent: true, .. }));
        assert_eq!(legend_of("Nonsense", Os::Mac, Ime::Pinyin), Legend::Blank);
        assert_eq!(map_key("Digit3"), Some(("light", "行旅")));
    }

    #[test]
    fn a_key_lights_steps_the_cats_and_comes_up() {
        let mut b = Board::new(Os::Mac, Ime::Pinyin, PITCH);
        assert!(b.key_down("KeyJ"));
        assert!(!b.key_down("NoSuchKey"));
        let before = b.world.target;
        assert!(b.busy());
        assert!(b.step());
        assert!(b.world.target >= before);
        b.key_up("KeyJ");
        assert!(b.held.is_empty());
        b.set_hold(true);
        assert!(b.key_down("Digit3"), "a shortcut lights its key but is not a step");
        b.release_all();
        let mut cv = b.canvas(1);
        b.draw(&mut cv);
        assert!(cv.pixels.iter().all(|&p| p >> 24 == 255), "the board is opaque");
        // the cats sit, blink and doze for twenty seconds after the last key, then nothing moves
        for _ in 0..12 * 21 {
            b.step();
        }
        assert!(!b.busy(), "it comes to rest");
    }
}
