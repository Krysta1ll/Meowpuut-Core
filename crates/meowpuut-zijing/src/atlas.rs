//! Shared Glyph Atlas catalog, pools, palettes (RGB555 keyboard & sRGB8 web),
//! night inks, Earth disc sampler, and WCAG key-region contrast check.

use std::sync::OnceLock;

use crate::fx::{self, asin, div, h2, mul, n1, n2, pow, rat, round_i32, round_ties_away_i32, sqrt, Fx, INV_HALF_PI_APPROX, ONE};

/// Font family slot in the shared glyph atlas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum GlyphFace {
    /// CJK proportional sans (`PingFang TC` / `Noto Sans TC`).
    Proportional = 0,
    /// Monospace Latin (`Menlo` / `ui-monospace`).
    Mono = 1,
    /// 12px 1-bit pixel face (`Cubic 11` + `Fusion Pixel 12`).
    Pixel = 2,
    /// UI semi-bold label (`PingFang TC` 600, used by web galaxy / road signs).
    UiSans = 3,
}

/// One entry in the shared glyph atlas catalog (`id == 0` is reserved for "no glyph").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct AtlasGlyph {
    pub id: u16,
    pub face: u8,
    pub reserved: u8,
    pub codepoint: u32,
}

/// The 19 glyph pools (`0..4` are script parts that mix scripts via `SHARES`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PoolId {
    Bopo = 0,
    Hira = 1,
    Pinyin = 2,
    Kata = 3,
    Pixel = 4,
    Dust = 5,
    Rise = 6,
    Fall = 7,
    Flat = 8,
    Grass = 9,
    Leaf = 10,
    Wave = 11,
    Cloud = 12,
    Star = 13,
    Snow = 14,
    Window = 15,
    Rock = 16,
    Stem = 17,
    Blade = 18,
}

impl PoolId {
    pub const COUNT: usize = 19;

    #[inline]
    pub const fn is_part(self) -> bool {
        (self as u8) <= 3
    }

    #[inline]
    pub const fn is_mono(self) -> bool {
        matches!(self, Self::Pinyin)
    }

    #[inline]
    pub const fn face_scale(self) -> Fx {
        if self.is_mono() { rat(120, 100) } else { rat(105, 100) }
    }
}

pub const MEASURED_POOLS: [&str; PoolId::COUNT] = [
    /* Bopo */ "˙ˊˋˇㄧㄑㄟㄚㄏㄣㄒㄥㄅㄐㄋㄔㄙㄈㄕㄦㄇㄩㄨㄍㄗㄘㄎㄛㄜㄢㄤㄉㄊㄆㄡㄠㄝㄌㄓㄞㄖ",
    /* Hira */ "へくしりいつこてとうよにんらふけろすそたえひさちやかせもれわのみるむなをまはきゆめねおほあぬ",
    /* Pinyin */ "rlciíìtjfzīsǐxunoyúùehüǖaǚǘǜūwkǔóòèéōǒáàēdmqbpěāǎg",
    /* Kata */ "ノヘトンニイリレソフハシナツワクアコメヒユウエケテラヤミマスムヲルチヌタサキオネロカモセヨホ",
    /* Pixel */ "・ㄑㄚㅁ○ㄐ□ㄇㄨㄍㄛㄤㄡ〇ㄝㄌㄞ円",
    /* Dust */ "˙ˊˋ・、゛゜。",
    /* Rise */ "ˊ／∕ノㄥ",
    /* Fall */ "ˋヽ∖＼ㄟ",
    /* Flat */ "‐＿‾ㄧー一￣",
    /* Grass */ "ˇヾㄑｖㄐㄩｗψ",
    /* Leaf */ "゜。◦◯○ㄛ〇の●",
    /* Wave */ "∽⌒〜～≈しㄙつ",
    /* Cloud */ "∽⌒︵っへつの",
    /* Star */ "˙・⁺∗＊✧✦",
    /* Snow */ "˙・、゜。＊",
    /* Window */ "ㅁ口日目田回",
    /* Rock */ "ㄟ∠∧ㄏヘへㄙ人入",
    /* Stem */ "│ㄧǀ｜丨",
    /* Blade */ "ヽㄑノ㇏〱く",
];

pub const HEAVY_POOLS: [&str; PoolId::COUNT] = [
    /* Bopo */ "˙ˊˋˇㄧㄑㄟㄚㄏㄣㄒㄥㄅㄐㄋㄔㄙㄈㄕㄦㄇㄩㄨㄍㄗㄘㄎㄛㄜㄢㄤㄉㄊㄆㄡㄠㄝㄌㄓㄞㄖ",
    /* Hira */ "へくしりいつこてとうよにんらふけろすそたえひさちやかせもれわのみるむなをまはきゆめねおほあぬ",
    /* Pinyin */ "rlciíìtjfzīsǐxunoyúùehüǖaǚǘǜūwkǔóòèéōǒáàēdmqbpěāǎg",
    /* Kata */ "ノヘトンニイリレソフハシナツワクアコメヒユウエケテラヤミマスムヲルチヌタサキオネロカモセヨホ",
    /* Pixel */ "・ㄑㄚㅁ○ㄐ□ㄇㄨㄍㄛㄤㄡ〇ㄝㄌㄞロ",
    /* Dust */ "˙ˊˋ・、゛゜。",
    /* Rise */ "ˊ／∕ノㄥ",
    /* Fall */ "ˋヽ∖＼ㄟ",
    /* Flat */ "‐＿‾ㄧー￣",
    /* Grass */ "ˇヾㄑｖㄐㄩｗψ",
    /* Leaf */ "゜。◦◯○ㄛ〇の●",
    /* Wave */ "∽⌒〜～≈しㄙつ",
    /* Cloud */ "∽⌒︵っへつの",
    /* Star */ "˙・⁺∗＊✧✦",
    /* Snow */ "˙・、゜。＊",
    /* Window */ "ㅁロ□◻▢",
    /* Rock */ "ㄟ∠∧ㄏヘへㄙㅅΛ",
    /* Stem */ "│ㄧǀ｜",
    /* Blade */ "ヽㄑノ〱く",
];

pub const BOPO_LINE: &str =
    "ㄔㄨㄤˊㄑㄧㄢˊㄇㄧㄥˊㄩㄝˋㄍㄨㄤㄧˊㄕˋㄉㄧˋㄕㄤˋㄕㄨㄤㄐㄩˇㄊㄡˊㄨㄤˋㄇㄧㄥˊㄩㄝˋㄉㄧㄊㄡˊㄙㄍㄨˋㄒㄧㄤㄇㄧㄠ";
pub const PINYIN_LINE: &str =
    "chuángqiánmíngyuèguāngyíshìdìshàngshuāngjǔtóuwàngmíngyuèdītóusīgùxiāngmiāo";
pub const MOJI_CHARS: &str = "縺繧繝蜷荳譁ｧｨｩ\u{FFFD}▚▞▒";

pub const STREET_SIGNS: [&str; 7] = ["ラーメン", "カラオケ", "ホテル", "スシ", "ネコ", "ニャー", "喵喵"];
pub const HK_SIGNS: [&str; 8] = ["茶餐廳", "冰室", "麻雀", "藥房", "酒家", "雲吞麵", "粥麵", "喵喵"];

const EXTRA_PROPORTIONAL: &str = "ㄅㄆㄇㄈㄉㄊㄋㄌㄍㄎㄏㄐㄑㄒㄓㄔㄕㄖㄗㄘㄙㄧㄨㄩㄚㄛㄜㄝㄞㄟㄠㄡㄢㄣㄤㄥㄦˊˇˋ˙\
abcdefghijklmnopqrstuvwxyzノ丿ヽく・＊゜˙へーㄗ。◦◯○〇●〜ロヨコ◻▢ㅅΛ";
const EXTRA_PIXEL: &str = "— 山野海街竹林雪山月富士香港火山沙漠紅葉月球河口長卷縱谷茶徑晨渡暮橋聽雨窗雪站喵撲宇宙海上日出下雙貓第一行ㄗノ丿ヽ";
const EXTRA_UI_SANS: &str = "喵撲宇宙ㄅㄆㄇabc注音全鍵拼音九鍵拼音";

pub struct AtlasCatalog {
    pub glyphs: Vec<AtlasGlyph>,
    pub pools: [[Vec<u16>; PoolId::COUNT]; 2], // [0 = standard, 1 = heavy]
    pub ranks: [[Vec<Fx>; PoolId::COUNT]; 2],
    pub bopo_line: [Vec<u16>; 2],
    pub pinyin_line: [Vec<u16>; 2],
    pub moji: [Vec<u16>; 2],
    pub street_signs: [Vec<Vec<u16>>; 2],
    pub hk_signs: [Vec<Vec<u16>>; 2],
}

static CATALOG: OnceLock<AtlasCatalog> = OnceLock::new();

impl AtlasCatalog {
    pub fn get() -> &'static Self {
        CATALOG.get_or_init(Self::build)
    }

    fn build() -> Self {
        let mut glyphs = vec![AtlasGlyph { id: 0, face: 0, reserved: 0, codepoint: 0 }];
        let mut find_or_insert = |ch: char, face: GlyphFace| -> u16 {
            let cp = ch as u32;
            let fb = face as u8;
            if let Some(g) = glyphs.iter().skip(1).find(|g| g.codepoint == cp && g.face == fb) {
                return g.id;
            }
            let id = glyphs.len() as u16;
            glyphs.push(AtlasGlyph { id, face: fb, reserved: 0, codepoint: cp });
            id
        };

        // 1. Register proportional & mono alphabet in the exact order of iOS GlyphType.
        for (pi, pool) in MEASURED_POOLS.iter().enumerate() {
            let face = if pi == PoolId::Pinyin as usize { GlyphFace::Mono } else { GlyphFace::Proportional };
            for ch in pool.chars() {
                find_or_insert(ch, face);
                if face == GlyphFace::Mono {
                    find_or_insert(ch, GlyphFace::Proportional);
                }
            }
        }
        for ch in EXTRA_PROPORTIONAL.chars() {
            find_or_insert(ch, GlyphFace::Proportional);
        }
        for s in STREET_SIGNS.iter().chain(HK_SIGNS.iter()) {
            for ch in s.chars() {
                find_or_insert(ch, GlyphFace::Proportional);
            }
        }
        // 2. Register heavy-mode pixel pool glyphs.
        for pool in &HEAVY_POOLS {
            for ch in pool.chars() {
                find_or_insert(ch, GlyphFace::Pixel);
            }
        }
        for ch in MOJI_CHARS.chars() {
            find_or_insert(ch, GlyphFace::Proportional);
            find_or_insert(ch, GlyphFace::Pixel);
        }
        for s in STREET_SIGNS.iter().chain(HK_SIGNS.iter()) {
            for ch in s.chars() {
                find_or_insert(ch, GlyphFace::Pixel);
            }
        }
        // 3. Register pixel-text and UI sans glyphs.
        for ch in EXTRA_PIXEL.chars() {
            find_or_insert(ch, GlyphFace::Pixel);
        }
        for ch in EXTRA_UI_SANS.chars() {
            find_or_insert(ch, GlyphFace::UiSans);
        }

        let total = glyphs.len();
        let build_mode = |heavy: bool| {
            let src = if heavy { &HEAVY_POOLS } else { &MEASURED_POOLS };
            let pools: [Vec<u16>; PoolId::COUNT] = std::array::from_fn(|pi| {
                let face = if heavy {
                    GlyphFace::Pixel
                } else if pi == PoolId::Pinyin as usize {
                    GlyphFace::Mono
                } else {
                    GlyphFace::Proportional
                };
                src[pi].chars().map(|ch| {
                    glyphs.iter().skip(1).find(|g| g.codepoint == ch as u32 && g.face == face as u8).unwrap().id
                }).collect()
            });
            let ranks: [Vec<Fx>; PoolId::COUNT] = std::array::from_fn(|pi| {
                let mut table = vec![-ONE; total];
                let list = &pools[pi];
                let denom = (list.len().saturating_sub(1)).max(1) as i64;
                for (i, &gid) in list.iter().enumerate() {
                    table[gid as usize] = rat(i as i64, denom);
                }
                table
            });
            let line_for = |text: &str, pid: PoolId| -> Vec<u16> {
                let face = if heavy {
                    GlyphFace::Pixel
                } else if pid.is_mono() {
                    GlyphFace::Mono
                } else {
                    GlyphFace::Proportional
                };
                text.chars()
                    .filter_map(|ch| glyphs.iter().skip(1).find(|g| g.codepoint == ch as u32 && g.face == face as u8).map(|g| g.id))
                    .filter(|&gid| ranks[pid as usize][gid as usize] >= 0)
                    .collect()
            };
            let face_sign = if heavy { GlyphFace::Pixel } else { GlyphFace::Proportional };
            let lookup = |ch: char, f: GlyphFace| -> u16 {
                glyphs.iter().skip(1).find(|g| g.codepoint == ch as u32 && g.face == f as u8).unwrap().id
            };
            let moji = MOJI_CHARS.chars().map(|c| lookup(c, face_sign)).collect();
            let street = STREET_SIGNS.iter().map(|s| s.chars().map(|c| lookup(c, face_sign)).collect()).collect();
            let hk = HK_SIGNS.iter().map(|s| s.chars().map(|c| lookup(c, face_sign)).collect()).collect();
            let bopo_l = line_for(BOPO_LINE, PoolId::Bopo);
            let pinyin_l = line_for(PINYIN_LINE, PoolId::Pinyin);
            (pools, ranks, bopo_l, pinyin_l, moji, street, hk)
        };

        let (p0, r0, bl0, pl0, m0, st0, hk0) = build_mode(false);
        let (p1, r1, bl1, pl1, m1, st1, hk1) = build_mode(true);

        Self {
            glyphs,
            pools: [p0, p1],
            ranks: [r0, r1],
            bopo_line: [bl0, bl1],
            pinyin_line: [pl0, pl1],
            moji: [m0, m1],
            street_signs: [st0, st1],
            hk_signs: [hk0, hk1],
        }
    }

    #[inline]
    pub fn id_of(&self, ch: char, face: GlyphFace) -> Option<u16> {
        let cp = ch as u32;
        let fb = face as u8;
        self.glyphs.iter().skip(1).find(|g| g.codepoint == cp && g.face == fb).map(|g| g.id)
    }

    #[inline]
    pub fn pick_glyph(&self, heavy: bool, pool: PoolId, tone: Fx, hash: Fx) -> u16 {
        let list = &self.pools[usize::from(heavy)][pool as usize];
        let n = list.len() as i32;
        let nf = fx::from_i32(n);
        let idx = round_i32(mul(tone, fx::from_i32(n - 1)) + mul(mul(hash - fx::HALF, nf), rat(45, 100)));
        list[idx.clamp(0, n - 1) as usize]
    }
}

#[inline]
pub fn script_for(part: PoolId, wx: i32, row: i32, seed: i32) -> PoolId {
    let shares: &[(PoolId, Fx)] = match part {
        PoolId::Bopo => &[(PoolId::Pixel, rat(78, 100)), (PoolId::Bopo, rat(12, 100)), (PoolId::Pinyin, rat(7, 100)), (PoolId::Hira, rat(3, 100))],
        PoolId::Hira => &[(PoolId::Pixel, rat(74, 100)), (PoolId::Bopo, rat(10, 100)), (PoolId::Pinyin, rat(13, 100)), (PoolId::Kata, rat(3, 100))],
        PoolId::Pinyin => &[(PoolId::Pixel, rat(62, 100)), (PoolId::Pinyin, rat(38, 100))],
        PoolId::Kata => &[(PoolId::Pixel, rat(80, 100)), (PoolId::Bopo, rat(10, 100)), (PoolId::Pinyin, rat(7, 100)), (PoolId::Kata, rat(3, 100))],
        other => return other,
    };
    let cell_patch = (wx.wrapping_add((row >> 1).wrapping_mul(3))).div_euclid(6);
    let mut u = h2(cell_patch, (row >> 1).wrapping_mul(31).wrapping_add(seed).wrapping_add(700));
    for &(pid, share) in shares {
        if u < share {
            return pid;
        }
        u -= share;
    }
    shares[0].0
}

// ---- Palettes, hues, night colours, Earth sampler, and WCAG contrast ----------------------------

/// Colour quantization mode: 16-bit RGB555 for keyboard strips (zero 16-bit dither)
/// and 24-bit sRGB8 for web hero viewports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PaletteMode {
    Rgb555 = 0,
    Srgb8 = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Hue {
    Green = 0,
    Blue = 1,
    Pink = 2,
    Gold = 3,
    Orange = 4,
    Ice = 5,
    Cyan = 6,
    Magenta = 7,
    Ochre = 8,
}

impl Hue {
    pub const fn rgb(self, dark: bool, mode: PaletteMode) -> u32 {
        match mode {
            PaletteMode::Rgb555 => match self {
                Self::Green => if dark { 0x7BBD8C } else { 0x4A8C5A },
                Self::Blue => if dark { 0x6BADE6 } else { 0x316BA5 },
                Self::Pink => if dark { 0xEF9CB5 } else { 0xDE7B94 },
                Self::Gold => if dark { 0xF7C54A } else { 0xD69C21 },
                Self::Orange => if dark { 0xF79C4A } else { 0xDE7B29 },
                Self::Ice => if dark { 0xA5CEEF } else { 0x6BA5CE },
                Self::Cyan => if dark { 0x52CED6 } else { 0x2194A5 },
                Self::Magenta => if dark { 0xEF73AD } else { 0xC5427B },
                Self::Ochre => if dark { 0xD6A55A } else { 0xB5843A },
            },
            PaletteMode::Srgb8 => match self {
                Self::Green => if dark { 0x7CC08A } else { 0x4E8B57 },
                Self::Blue => if dark { 0x6FA9E6 } else { 0x2F6DA8 },
                Self::Pink => if dark { 0xF29DB3 } else { 0xDE7C95 },
                Self::Gold => if dark { 0xF3C64E } else { 0xD29A22 },
                Self::Orange => if dark { 0xF39A4A } else { 0xDD7A2B },
                Self::Ice => if dark { 0xA6D1F0 } else { 0x6FA6CF },
                Self::Cyan => if dark { 0x55CAD6 } else { 0x1F97A3 },
                Self::Magenta => if dark { 0xEE74AC } else { 0xC6427C },
                Self::Ochre => if dark { 0xD9A65A } else { 0xB98236 },
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub mode: PaletteMode,
    pub dark: bool,
    pub tints: bool,
    pub paper: u32,
    pub ink: u32,
    pub red: u32,
}

impl Palette {
    pub const THINNED_KEY: u32 = 0x08F708;
    pub const NIGHT_BODY: u32 = 0x0B0A0A;

    pub const fn new(mode: PaletteMode, dark: bool, tints: bool) -> Self {
        let (paper, ink, red) = match mode {
            PaletteMode::Rgb555 => {
                if dark {
                    (0x101010, 0xE6E6D6, 0xDE5A3A)
                } else {
                    (0xEFE6DE, 0x191919, 0xC54229)
                }
            }
            PaletteMode::Srgb8 => {
                if dark {
                    (0x151413, 0xE9E4D6, 0xE2573A)
                } else {
                    (0xECE8DC, 0x1E1C1A, 0xC4402A)
                }
            }
        };
        Self { mode, dark, tints, paper, ink, red }
    }

    #[inline]
    pub const fn hue(self, h: Option<Hue>) -> Option<u32> {
        if !self.tints {
            return None;
        }
        match h {
            Some(v) => Some(v.rgb(self.dark, self.mode)),
            None => None,
        }
    }

    #[inline]
    pub fn mix(self, a: u32, b: u32, t: Fx) -> u32 {
        match self.mode {
            PaletteMode::Rgb555 => mix_rgb555(a, b, t),
            PaletteMode::Srgb8 => mix_srgb8(a, b, t),
        }
    }

    #[inline]
    pub const fn night_air(self) -> u32 {
        match self.mode {
            PaletteMode::Rgb555 => snap_rgb555(0x2B3554),
            PaletteMode::Srgb8 => 0x2B3554,
        }
    }

    #[inline]
    pub const fn night_pale(self) -> u32 {
        match self.mode {
            PaletteMode::Rgb555 => snap_rgb555(0x4A5C8C),
            PaletteMode::Srgb8 => 0x4A5C8C,
        }
    }

    #[inline]
    pub const fn night_moon(self) -> u32 {
        match self.mode {
            PaletteMode::Rgb555 => snap_rgb555(0x8FA0C8),
            PaletteMode::Srgb8 => 0x8FA0C8,
        }
    }

    #[inline]
    pub const fn night_warm(self) -> u32 {
        match self.mode {
            PaletteMode::Rgb555 => snap_rgb555(0x3B3850),
            PaletteMode::Srgb8 => 0x3B3850,
        }
    }

    #[inline]
    pub const fn night_firefly(self) -> u32 {
        match self.mode {
            PaletteMode::Rgb555 => snap_rgb555(0xE4F58A),
            PaletteMode::Srgb8 => 0xE4F58A,
        }
    }

    #[inline]
    pub const fn night_crater(self) -> u32 {
        match self.mode {
            PaletteMode::Rgb555 => snap_rgb555(0x8A3A22),
            PaletteMode::Srgb8 => 0x8A3A22,
        }
    }

    #[inline]
    pub fn shade_ink(self) -> u32 {
        if self.dark {
            self.paper
        } else if let Some(blue) = self.hue(Some(Hue::Blue)) {
            self.mix(self.ink, blue, rat(55, 100))
        } else {
            self.mix(self.ink, self.paper, rat(35, 100))
        }
    }

    #[inline]
    pub fn night_ink(self, dim: Fx) -> u32 {
        if dim <= fx::HALF {
            let step = match self.mode {
                PaletteMode::Rgb555 => round_ties_away_i32(dim * 20),
                PaletteMode::Srgb8 => round_i32(dim * 20),
            };
            self.mix(self.ink, self.night_moon(), rat(step as i64, 10))
        } else {
            let step = match self.mode {
                PaletteMode::Rgb555 => round_ties_away_i32((dim - fx::HALF) * 12),
                PaletteMode::Srgb8 => round_i32((dim - fx::HALF) * 12),
            };
            self.mix(self.night_moon(), self.night_air(), rat(step as i64, 10))
        }
    }
}

#[inline]
pub const fn snap_channel_555(c: i32) -> u32 {
    let c_clamped = if c < 0 { 0 } else if c > 255 { 255 } else { c };
    let c5 = (c_clamped * 31 + 127) / 255;
    ((c5 * 255 + 15) / 31) as u32
}

#[inline]
pub const fn snap_rgb555(rgb: u32) -> u32 {
    let r = snap_channel_555(((rgb >> 16) & 0xFF) as i32);
    let g = snap_channel_555(((rgb >> 8) & 0xFF) as i32);
    let b = snap_channel_555((rgb & 0xFF) as i32);
    (r << 16) | (g << 8) | b
}

#[inline]
pub fn mix_rgb555(a: u32, b: u32, t: Fx) -> u32 {
    let mut out = 0u32;
    for shift in [16u32, 8, 0] {
        let x = fx::from_i32(((a >> shift) & 0xFF) as i32);
        let y = fx::from_i32(((b >> shift) & 0xFF) as i32);
        let c = round_ties_away_i32(x + mul(y - x, t));
        out |= snap_channel_555(c) << shift;
    }
    out
}

#[inline]
pub fn mix_srgb8(a: u32, b: u32, t: Fx) -> u32 {
    let mut out = 0u32;
    for shift in [16u32, 8, 0] {
        let x = fx::from_i32(((a >> shift) & 0xFF) as i32);
        let y = fx::from_i32(((b >> shift) & 0xFF) as i32);
        let c = round_i32(x + mul(y - x, t)).clamp(0, 255) as u32;
        out |= c << shift;
    }
    out
}

/// Deterministic Earth disc sampler (`(u, v)` in `[-1, 1]` Q32.32).
pub fn earth_rgb(u: Fx, v: Fx, spin: Fx) -> u32 {
    let rr = mul(u, u) + mul(v, v);
    let denom = sqrt((ONE - mul(v, v)).max(rat(2, 100)));
    let lon = mul(asin(div(u, denom).clamp(-ONE, ONE)), INV_HALF_PI_APPROX);
    let shade = mul(u, rat(75, 100)) + mul(v, rat(55, 100)) > rat(40, 100);
    if rr > rat(86, 100) {
        return if shade { 0x1A3559 } else { 0x8FCBF4 };
    }
    let k = mul(n2(mul(lon, rat(15, 10)) + spin + fx::from_i32(20), mul(v, rat(23, 10)), 71), rat(62, 100))
        + mul(n2(mul(lon, rat(42, 10)) + mul(spin, rat(26, 10)) + fx::from_i32(9), mul(v, rat(55, 10)), 72), rat(38, 100));
    let cloud = mul(n2(mul(lon, rat(24, 10)) - mul(spin, rat(17, 10)) + fx::from_i32(4), mul(v, rat(65, 10)), 73), rat(70, 100))
        + mul(n2(mul(lon, fx::from_i32(7)) - mul(spin, fx::from_i32(3)) + ONE, mul(v, fx::from_i32(3)), 74), rat(30, 100));
    if v.abs() > rat(80, 100) - mul(rat(6, 100), n1(mul(lon, fx::from_i32(4)) + spin, 3)) || cloud > rat(63, 100) {
        return if shade { 0x8E9BB0 } else { 0xFFFFFF };
    }
    if k > rat(53, 100) {
        if n2(mul(lon, fx::from_i32(3)) + mul(spin, fx::from_i32(2)) + fx::from_i32(50), mul(v, fx::from_i32(3)), 75) > rat(58, 100)
            && v.abs() < fx::HALF
        {
            return if shade { 0x6B5A3A } else { 0xC9A766 };
        }
        return if shade { 0x235233 } else { 0x3F9A4E };
    }
    if shade {
        0x102F5E
    } else if k > rat(47, 100) {
        0x3C8BE0
    } else {
        0x1F64B8
    }
}

/// WCAG 2.x relative luminance of an `0xRRGGBB` sRGB colour in Q32.32 `[0, 1]`.
pub fn relative_luminance(rgb: u32) -> Fx {
    let ch = |shift: u32| -> Fx {
        let c = rat(((rgb >> shift) & 0xFF) as i64, 255);
        if c <= rat(4045, 100_000) {
            div(c, rat(1292, 100))
        } else {
            pow(div(c + rat(55, 1_000), rat(1055, 1_000)), rat(24, 10))
        }
    };
    let r = ch(16);
    let g = ch(8);
    let b = ch(0);
    mul(rat(2_126, 10_000), r) + mul(rat(7_152, 10_000), g) + mul(rat(722, 10_000), b)
}

/// WCAG 2.x contrast ratio `(L_max + 0.05) / (L_min + 0.05)` in Q32.32 (`1.0 .. 21.0`).
#[inline]
pub fn contrast_ratio(a: u32, b: u32) -> Fx {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    div(hi + rat(5, 100), lo + rat(5, 100))
}
