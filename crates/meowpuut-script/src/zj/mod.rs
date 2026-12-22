//! 字景 for the Mew canvas (CANVAS-LIMITS G-4, G-5): the `zj.*` colours, the
//! `draw.zjCat` / `draw.zjStamp` names, and the expansion of a cat or stamp into one
//! 1-bit mask per colour (`MDL1` `PIXEL_BITS`, a version-1 op every replayer draws).

pub mod art;

use art::{CatFace, CatId, CatPose, CatSpriteBuf, StampId};

/// `zj.<name>` colours, `0xRRGGBBAA`. The cat colours are the fixed pixel colours of
/// [`art::fixed_rgb`]; `paper`, `ink`, `red` and the nine hues are the 字景 sRGB8 palette in
/// its light form, and `…Night` in its dark form (`meowpuut-zijing` `Palette::new(Srgb8, …)`
/// and `Hue::rgb(…, Srgb8)`; a test there holds the two together). Constants: a program
/// picks the night form itself from `device.scheme`.
pub const COLOURS: &[(&str, u32)] = &[
    ("fur", 0x2B2725FF),
    ("furSoft", 0x4B4440FF),
    ("eye", 0xF3CF4BFF),
    ("pupil", 0x12100FFF),
    ("nose", 0xA8857AFF),
    ("grey", 0x8F8377FF),
    ("cream", 0xF4E6D3FF),
    ("creamShade", 0xE3CFB6FF),
    ("brown", 0x5C3D2EFF),
    ("sky", 0x8CC6EEFF),
    ("white", 0xFFFFFFFF),
    ("cocoa", 0x3A251BFF),
    ("tan", 0xC9A58FFF),
    ("pink", 0xD98F86FF),
    ("suit", 0xF4F1E8FF),
    ("paper", 0xECE8DCFF),
    ("ink", 0x1E1C1AFF),
    ("red", 0xC4402AFF),
    ("paperNight", 0x151413FF),
    ("inkNight", 0xE9E4D6FF),
    ("redNight", 0xE2573AFF),
    ("green", 0x4E8B57FF),
    ("blue", 0x2F6DA8FF),
    ("rose", 0xDE7C95FF),
    ("gold", 0xD29A22FF),
    ("orange", 0xDD7A2BFF),
    ("ice", 0x6FA6CFFF),
    ("cyan", 0x1F97A3FF),
    ("magenta", 0xC6427CFF),
    ("ochre", 0xB98236FF),
    ("greenNight", 0x7CC08AFF),
    ("blueNight", 0x6FA9E6FF),
    ("roseNight", 0xF29DB3FF),
    ("goldNight", 0xF3C64EFF),
    ("orangeNight", 0xF39A4AFF),
    ("iceNight", 0xA6D1F0FF),
    ("cyanNight", 0x55CAD6FF),
    ("magentaNight", 0xEE74ACFF),
    ("ochreNight", 0xD9A65AFF),
];

/// `draw.glyphRow` pools (CANVAS-LIMITS G-2), frozen for the canvas: the decorative pools of
/// `meowpuut_glyph::pools::ORDER` (not the text pools `bopo pinyin hira kata`) without the
/// characters of owner decision 11 (`SETTLED_HANZI`). Not filtered by any font: the same cart
/// picks the same glyphs everywhere, and the hosts' pixel atlas covers every one of them (a
/// test in `meowpuut-zijing` holds this table to the glyph crate's).
pub const POOLS: &[(&str, &str)] = &[
    ("dust", "˙ˊˋ・、゛゜。"),
    ("rise", "ˊ／∕ノㄥ"),
    ("fall", "ˋヽ∖＼ㄟ"),
    ("flat", "‐＿‾ㄧー一￣"),
    ("grass", "ˇヾㄑｖㄐㄩｗψ"),
    ("leaf", "゜。◦◯○ㄛ〇の●"),
    ("wave", "∽⌒〜～≈しㄙつ"),
    ("cloud", "∽⌒︵っへつの"),
    ("star", "˙・⁺∗＊✧✦"),
    ("snow", "˙・、゜。＊"),
    ("window", "ㅁ"),
    ("rock", "ㄟ∠∧ㄏヘへㄙ人入"),
    ("stem", "│ㄧǀ｜丨"),
    ("blade", "ヽㄑノ㇏〱く"),
    ("pixel", "・ㄑㄚㅁ○ㄐ□ㄇㄨㄍㄛㄤㄡ〇ㄝㄌㄞ"),
];
/// `ZjPool` in wire order.
pub const POOL_NAMES: &[&str] =
    &["dust", "rise", "fall", "flat", "grass", "leaf", "wave", "cloud", "star", "snow", "window", "rock", "stem", "blade", "pixel"];

/// The wire index of a register holding a `ZjPose` / `ZjFace` / `ZjStamp` / `ZjPool` value.
/// These are not host enum tables (`mbc::compile`'s `HOST_ENUM_TABLES`, which would renumber
/// any user enum whose members they contain), so the compiler gives them the plain enum
/// ordinal `1 + index among the sorted names`. Out-of-range cells (an untrusted module)
/// clamp to the nearest member.
#[must_use]
pub fn wire_from_ordinal(names: &[&str], cell: f64) -> usize {
    let n = names.len();
    let ord = if cell.is_finite() { cell.round().clamp(1.0, n as f64) as usize } else { 1 };
    let mut sorted: [&str; 32] = [""; 32];
    assert!(n <= sorted.len(), "zj enum longer than 32");
    sorted[..n].copy_from_slice(names);
    sorted[..n].sort_unstable();
    names.iter().position(|m| *m == sorted[ord - 1]).expect("a sorted member is a member")
}

/// murmur3's 32-bit finaliser: the integer mix `draw.glyphRow` picks glyphs with.
#[must_use]
pub const fn mix32(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^ (h >> 16)
}

/// Glyph `i` of a `draw.glyphRow` and its vertical offset in `-jitter..=jitter` units.
/// `key` comes from the run's host seed and is never readable by the program, so `seed`
/// varies a row but cannot pick its glyphs: a row is decoration, never chosen text.
#[must_use]
pub fn row_glyph(pool: &str, key: u32, seed: u32, i: u32, jitter: u32) -> (char, i32) {
    let h = mix32(mix32(key ^ seed).wrapping_add(i));
    let n = pool.chars().count() as u32;
    let glyph = pool.chars().nth((h % n) as usize).expect("non-empty pool");
    let dy = (mix32(h ^ 0x68E3_1DA4) % (2 * jitter + 1)) as i32 - jitter as i32;
    (glyph, dy)
}

/// The `zj.<name>` colour, `0xRRGGBBAA`.
pub fn colour(name: &str) -> Option<u32> {
    COLOURS.iter().find(|(n, _)| *n == name).map(|&(_, c)| c)
}

/// Most draw ops one `draw.zjCat` / `draw.zjStamp` emits (PUSH, XFORM, a mask per colour,
/// POP) and most cells it walks; `tests/canvas_limits.rs` holds them to the art.
pub const MAX_OPS: usize = 2 + 10;
pub const MAX_CELLS: usize = 32 * 32;

/// `ZjPose` in wire order (index = `art::CatPose as u8`).
pub const POSES: &[&str] = &["walkA", "walkB", "sit", "sleep", "back", "loaf"];
/// `ZjFace` in wire order (index = `art::CatFace as u8`).
pub const FACES: &[&str] = &[
    "neutral", "blink", "happy", "smug", "wide", "left", "focus", "meow", "sparkle", "love", "dizzy", "angry", "wink",
    "up", "blep", "yawn",
];
/// `ZjStamp` in wire order: the 28 stamps of [`StampId`] (index = `StampId as u8`), then the
/// birds and the fish.
pub const STAMPS: &[&str] = &[
    "torii", "hut", "light", "lamp", "lantern", "snowman", "flag", "pagoda", "junk", "ferry", "tram", "neon", "neonM",
    "neonC", "cactus", "lander", "rover", "wheel", "deer", "saguaro", "gate", "mooring", "morningBoat", "teaHouse",
    "shelter", "bench", "signal", "scope", "flyerUp", "flyerDown", "perchedBird", "fish",
];

const POSE_IDS: [CatPose; 6] =
    [CatPose::WalkA, CatPose::WalkB, CatPose::Sit, CatPose::Sleep, CatPose::Back, CatPose::Loaf];
const FACE_IDS: [CatFace; 16] = [
    CatFace::Neutral,
    CatFace::Blink,
    CatFace::Happy,
    CatFace::Smug,
    CatFace::Wide,
    CatFace::Left,
    CatFace::Focus,
    CatFace::Meow,
    CatFace::Sparkle,
    CatFace::Love,
    CatFace::Dizzy,
    CatFace::Angry,
    CatFace::Wink,
    CatFace::Up,
    CatFace::Blep,
    CatFace::Yawn,
];
const STAMP_IDS: [StampId; 28] = [
    StampId::Torii,
    StampId::Hut,
    StampId::Light,
    StampId::Lamp,
    StampId::Lantern,
    StampId::Snowman,
    StampId::Flag,
    StampId::Pagoda,
    StampId::Junk,
    StampId::Ferry,
    StampId::Tram,
    StampId::Neon,
    StampId::NeonM,
    StampId::NeonC,
    StampId::Cactus,
    StampId::Lander,
    StampId::Rover,
    StampId::Wheel,
    StampId::Deer,
    StampId::Saguaro,
    StampId::Gate,
    StampId::Mooring,
    StampId::MorningBoat,
    StampId::TeaHouse,
    StampId::Shelter,
    StampId::Bench,
    StampId::Signal,
    StampId::Scope,
];

/// One colour of a picture: a row-major 1-bit mask (MSB first, `PIXEL_BITS` order) of
/// `w × h` cells, and its colour `0xRRGGBBAA`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Layer {
    pub rgba: u32,
    pub bits: Vec<u8>,
}

/// A picture split into one mask per colour, in first-appearance order (row-major), so the
/// expansion is deterministic.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Picture {
    pub w: u8,
    pub h: u8,
    pub layers: Vec<Layer>,
}

/// Splits `rows` (`.` transparent) into masks, colouring each character with `ink`; a
/// character `ink` maps to `None` is left out.
fn split(rows: &[&[u8]], ink: impl Fn(u8) -> Option<u32>) -> Picture {
    let h = rows.len();
    let w = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let mut chars: Vec<u8> = Vec::new();
    for row in rows {
        for &c in *row {
            if c != b'.' && !chars.contains(&c) {
                chars.push(c);
            }
        }
    }
    let mut layers: Vec<Layer> = Vec::new();
    for c in chars {
        let Some(rgba) = ink(c) else { continue };
        let mut bits = vec![0u8; (w * h).div_ceil(8)];
        for (y, row) in rows.iter().enumerate() {
            for (x, &cell) in row.iter().enumerate() {
                if cell == c {
                    let i = y * w + x;
                    bits[i / 8] |= 0x80 >> (i % 8);
                }
            }
        }
        // Two characters of one colour (`K` and `b`, `W` and `g`) share a mask.
        match layers.iter_mut().find(|l| l.rgba == rgba) {
            Some(l) => l.bits.iter_mut().zip(&bits).for_each(|(a, b)| *a |= b),
            None => layers.push(Layer { rgba, bits }),
        }
    }
    Picture { w: w as u8, h: h as u8, layers }
}

/// `draw.zjCat`: `who` is the Mew `CAT` ordinal (0 米米莫, 1 莫莫), `pose` and `face` the
/// [`POSES`] / [`FACES`] ordinals. `h` and `R` (the suit's trim) take `ink` and `red`.
pub fn cat(who: usize, pose: usize, face: usize, suit: bool, ink: u32, red: u32) -> Option<Picture> {
    let id = match who {
        0 => CatId::Mimi,
        1 => CatId::Momo,
        _ => return None,
    };
    let buf = CatSpriteBuf::build(id, *POSE_IDS.get(pose)?, *FACE_IDS.get(face)?, suit);
    let rows: Vec<&[u8]> = buf.rows[..buf.h].iter().map(|r| &r[..buf.w]).collect();
    Some(split(&rows, |c| {
        Some(match art::fixed_rgb(c) {
            Some(rgb) => (rgb << 8) | 0xFF,
            None if c == b'R' => red,
            None => ink,
        })
    }))
}

/// `draw.zjStamp`: `stamp` is the [`STAMPS`] ordinal. `X` takes `ink`, `R` `red`, the hue
/// letters their light 字景 hue, and `o` (a window) `window` (`None` leaves it empty, as the
/// light 字景 draws it).
pub fn stamp(stamp: usize, ink: u32, red: u32, window: Option<u32>) -> Option<Picture> {
    let rows: &[&[u8]] = match stamp {
        i if i < STAMP_IDS.len() => STAMP_IDS[i].rows(),
        28 => &art::FLYER_UP,
        29 => &art::FLYER_DOWN,
        30 => &art::PERCHED_BIRD,
        31 => &art::FISH_ROWS,
        _ => return None,
    };
    let hue = |name: &str| colour(name);
    Some(split(rows, |c| match c {
        b'X' => Some(ink),
        b'R' => Some(red),
        b'o' => window,
        b'G' => hue("green"),
        b'Y' => hue("gold"),
        b'B' => hue("blue"),
        b'P' => hue("rose"),
        b'O' => hue("orange"),
        b'C' => hue("cyan"),
        b'M' => hue("magenta"),
        _ => Some(ink),
    }))
}
