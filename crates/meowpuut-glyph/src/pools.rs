//! The type the land is set in (Kotlin `GlyphPools`).
//!
//! Every pool is sorted from its lightest glyph to its heaviest, so a tone
//! (0 pale, 1 dark) picks a weight. The order was measured offline (the ink each
//! glyph leaves in a square cell, set in a CJK sans) and is written down here;
//! nothing is measured at run time. The "pixel" pool holds the glyphs that fill
//! a cell the way a pixel does.
//!
//! A platform may drop a glyph its fonts cannot draw (see [`Pools::with_fonts`]),
//! so no cell ever shows a missing-character box.

use std::collections::HashMap;

use crate::noise::{h2, round};

const BOPO: &str = "˙ˊˋˇㄧㄑㄟㄚㄏㄣㄒㄥㄅㄐㄋㄔㄙㄈㄕㄦㄇㄩㄨㄍㄗㄘㄎㄛㄜㄢㄤㄉㄊㄆㄡㄠㄝㄌㄓㄞㄖ";
const PINYIN: &str = "rlciíìtjfzīsǐxunoyúùehüǖaǚǘǜūwkǔóòèéōǒáàēdmqbpěāǎg";
const HIRA: &str = "へくしりいつこてとうよにんらふけろすそたえひさちやかせもれわのみるむなをまはきゆめねおほあぬ";
const KATA: &str = "ノヘトンニイリレソフハシナツワクアコメヒユウエケテラヤミマスムヲルチヌタサキオネロカモセヨホ";

/// Pool name to glyphs, lightest first.
pub const ORDER: &[(&str, &str)] = &[
    ("bopo", BOPO),
    ("pinyin", PINYIN),
    ("hira", HIRA),
    ("kata", KATA),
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
    ("window", "ㅁ口日目田回"),
    ("rock", "ㄟ∠∧ㄏヘへㄙ人入"),
    ("stem", "│ㄧǀ｜丨"),
    ("blade", "ヽㄑノ㇏〱く"),
    ("pixel", "・ㄑㄚㅁ○ㄐ□ㄇㄨㄍㄛㄤㄡ〇ㄝㄌㄞ円"),
];

/// What a glitch turns the type into: the look of text read in the wrong encoding.
const MOJI: &str = "縺繧繝蜷荳譁ｧｨｩ\u{FFFD}▚▞▒";

/// The verses the cells read on from: the syllables of a quiet poem about the moon, and a cat.
pub const LINES: &[(&str, &str)] = &[
    ("bopo", "ㄔㄨㄤˊㄑㄧㄢˊㄇㄧㄥˊㄩㄝˋㄍㄨㄤㄧˊㄕˋㄉㄧˋㄕㄤˋㄕㄨㄤㄐㄩˇㄊㄡˊㄨㄤˋㄇㄧㄥˊㄩㄝˋㄉㄧㄊㄡˊㄙㄍㄨˋㄒㄧㄤㄇㄧㄠ"),
    ("pinyin", "chuángqiánmíngyuèguāngyíshìdìshàngshuāngjǔtóuwàngmíngyuèdītóusīgùxiāngmiāo"),
];

/// Which script a part is set in. This is a Zhuyin and Pinyin keyboard, so the
/// land is mostly pixel glyphs, then Zhuyin and Pinyin; kana is a guest. A layer
/// names its part and the part sets the shares.
pub const SHARES: &[(&str, &[(&str, f64)])] = &[
    ("bopo", &[("pixel", 0.78), ("bopo", 0.12), ("pinyin", 0.07), ("hira", 0.03)]),
    ("hira", &[("pixel", 0.74), ("bopo", 0.10), ("pinyin", 0.13), ("kata", 0.03)]),
    ("pinyin", &[("pixel", 0.62), ("pinyin", 0.38)]),
    ("kata", &[("pixel", 0.80), ("bopo", 0.10), ("pinyin", 0.07), ("kata", 0.03)]),
];

/// The Chinese characters among the pools (in "pixel" and "window") that the
/// owner's settled decision 11 (`design-preview/pc/FINAL.md` §10: the landscape
/// uses no Chinese characters) takes out on every platform at once.
pub const SETTLED_HANZI: [char; 6] = ['口', '日', '田', '回', '目', '円'];

/// Whether the pools keep [`SETTLED_HANZI`].
///
/// [`PixelHanzi::Kept`] is the current behaviour of the shipped mobile engines
/// and of the prototype the parity vectors were written from, so it is the
/// default. [`PixelHanzi::Removed`] is decision 11; the engines (Rust, Swift,
/// Kotlin) flip together, with the parity vectors written again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PixelHanzi {
    /// The pools as the prototype has them (parity).
    #[default]
    Kept,
    /// Decision 11: no `口日田回目円` anywhere in the land.
    Removed,
}

struct Pool {
    glyphs: Vec<char>,
    ranks: HashMap<char, f64>,
}

/// The pools, built once (Kotlin `GlyphPools`).
pub struct Pools {
    pools: HashMap<&'static str, Pool>,
    poems: HashMap<&'static str, Vec<char>>,
    moji: Vec<char>,
    hanzi: PixelHanzi,
}

impl Default for Pools {
    fn default() -> Self {
        Self::new(PixelHanzi::default())
    }
}

impl Pools {
    /// Every glyph available (no font to ask).
    #[must_use]
    pub fn new(hanzi: PixelHanzi) -> Self {
        Self::with_fonts(hanzi, |_| true)
    }

    /// `has_glyph` lets the platform drop a glyph its fonts cannot draw.
    #[must_use]
    pub fn with_fonts(hanzi: PixelHanzi, has_glyph: impl Fn(char) -> bool) -> Self {
        let keep = |c: char| has_glyph(c) && !(hanzi == PixelHanzi::Removed && SETTLED_HANZI.contains(&c));
        let mut pools = HashMap::new();
        for &(name, text) in ORDER {
            let mut glyphs: Vec<char> = Vec::new();
            for c in text.chars() {
                if !glyphs.contains(&c) && keep(c) {
                    glyphs.push(c);
                }
            }
            if glyphs.is_empty() {
                glyphs.push('・');
            }
            let last = (glyphs.len() as f64 - 1.0).max(1.0);
            let ranks = glyphs.iter().enumerate().map(|(i, &c)| (c, i as f64 / last)).collect();
            pools.insert(name, Pool { glyphs, ranks });
        }
        let mut poems = HashMap::new();
        for &(name, text) in LINES {
            let ranks = pools.get(name).map(|p: &Pool| &p.ranks);
            let line: Vec<char> = text.chars().filter(|c| ranks.is_some_and(|r| r.contains_key(c))).collect();
            poems.insert(name, line);
        }
        let mut moji: Vec<char> = MOJI.chars().filter(|&c| has_glyph(c)).collect();
        if moji.is_empty() {
            moji.push('縺');
        }
        Self { pools, poems, moji, hanzi }
    }

    /// Which way decision 11 was taken for these pools.
    #[must_use]
    pub fn hanzi(&self) -> PixelHanzi {
        self.hanzi
    }

    /// Whether there is a pool of that name.
    #[must_use]
    pub fn has(&self, pool: &str) -> bool {
        self.pools.contains_key(pool)
    }

    /// The glyphs of a pool, lightest first (empty for an unknown pool).
    #[must_use]
    pub fn list(&self, pool: &str) -> &[char] {
        self.pools.get(pool).map_or(&[], |p| p.glyphs.as_slice())
    }

    /// Where a glyph stands in its pool, 0 (lightest) to 1 (heaviest).
    #[must_use]
    pub fn rank(&self, pool: &str, glyph: char) -> Option<f64> {
        self.pools.get(pool)?.ranks.get(&glyph).copied()
    }

    /// The line of verse a pool's cells read on from, or `None` for the pools that have none.
    #[must_use]
    pub fn poem(&self, pool: &str) -> Option<&[char]> {
        self.poems.get(pool).filter(|l| !l.is_empty()).map(Vec::as_slice)
    }

    /// What a glitch turns the type into.
    #[must_use]
    pub fn moji(&self) -> &[char] {
        &self.moji
    }

    /// The glyph of `pool` at tone `t`; the cell's own place in the world
    /// (`hash`, 0..1) picks among its neighbours. An unknown pool answers `・`.
    #[must_use]
    pub fn glyph(&self, pool: &str, t: f64, hash: f64) -> char {
        let Some(p) = self.pools.get(pool) else { return '・' };
        let n = p.glyphs.len() as i32;
        let at = round(t * f64::from(n - 1) + (hash - 0.5) * f64::from(n) * 0.45).clamp(0, n - 1);
        p.glyphs[at as usize]
    }

    /// One pool picked by weight from the part's shares. Scripts come in patches
    /// a few cells wide, as a line of text does. A part with no shares is its own pool.
    #[must_use]
    pub fn script(part: &'static str, wx: i32, row: i32, seed: i32) -> &'static str {
        let Some(shares) = shares(part) else { return part };
        let half = row >> 1;
        let mut u = h2(
            (f64::from(wx.wrapping_add(half.wrapping_mul(3))) / 6.0).floor() as i32,
            half.wrapping_mul(31).wrapping_add(seed).wrapping_add(700),
        );
        for &(name, share) in shares {
            if u < share {
                return name;
            }
            u -= share;
        }
        shares[0].0
    }
}

/// The shares of a part, or `None` for a part that is a pool of its own.
#[must_use]
pub fn shares(part: &str) -> Option<&'static [(&'static str, f64)]> {
    SHARES.iter().find(|(name, _)| *name == part).map(|(_, s)| *s)
}

/// A pool drawn in Latin letters: set larger in a monospaced face, since a letter sits small in its square.
#[must_use]
pub fn is_mono(pool: &str) -> bool {
    pool == "pinyin"
}

/// The size of the type in a cell of this pool, as a share of the cell.
#[must_use]
pub fn face_scale(pool: &str) -> f64 {
    if pool == "pinyin" {
        1.2
    } else {
        1.05
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pools_are_the_prototypes_by_default() {
        let pools = Pools::default();
        assert_eq!(pools.hanzi(), PixelHanzi::Kept);
        assert_eq!(pools.list("window"), &['ㅁ', '口', '日', '目', '田', '回']);
        assert_eq!(*pools.list("pixel").last().unwrap_or(&' '), '円');
        assert_eq!(pools.rank("window", 'ㅁ'), Some(0.0));
        assert_eq!(pools.rank("window", '回'), Some(1.0));
        assert_eq!(pools.poem("bopo").map(<[char]>::len), Some(LINES[0].1.chars().count()));
        assert!(pools.poem("kata").is_none());
        assert_eq!(pools.glyph("nothing", 0.5, 0.5), '・');
    }

    /// Decision 11: the switch takes `口日田回目円` out of every pool, and only those.
    #[test]
    fn the_settled_switch_removes_the_hanzi_from_every_pool() {
        let kept = Pools::new(PixelHanzi::Kept);
        let removed = Pools::new(PixelHanzi::Removed);
        let mut gone = 0;
        for &(name, _) in ORDER {
            let before = kept.list(name);
            let after = removed.list(name);
            assert!(after.iter().all(|c| !SETTLED_HANZI.contains(c)), "{name}: {after:?}");
            let expected: Vec<char> = before.iter().copied().filter(|c| !SETTLED_HANZI.contains(c)).collect();
            assert_eq!(after, expected.as_slice(), "{name}: nothing else goes");
            gone += before.len() - after.len();
        }
        assert_eq!(gone, 6, "every one of the six was somewhere in the pools");
        assert_eq!(removed.list("window"), &['ㅁ']);
        assert!(!removed.list("pixel").contains(&'円'));
        // and no glyph drawn from them is ever one of the six, at any tone
        for &(name, _) in ORDER {
            for t in 0..=20 {
                for h in 0..=20 {
                    let c = removed.glyph(name, f64::from(t) / 20.0, f64::from(h) / 20.0);
                    assert!(!SETTLED_HANZI.contains(&c), "{name} {t} {h}: {c}");
                }
            }
        }
    }

    #[test]
    fn a_font_that_lacks_a_glyph_drops_it_and_an_empty_pool_is_a_dot() {
        let pools = Pools::with_fonts(PixelHanzi::Kept, |c| c != 'ㅁ' && !"│ㄧǀ｜丨".contains(c));
        assert!(!pools.list("window").contains(&'ㅁ'));
        assert_eq!(pools.list("stem"), &['・']);
        assert_eq!(Pools::with_fonts(PixelHanzi::Kept, |_| false).moji(), &['縺']);
    }

    #[test]
    fn scripts_come_by_their_shares() {
        assert_eq!(Pools::script("window", 3, 4, 5), "window");
        let mut seen = HashMap::new();
        for wx in 0..600 {
            for row in 0..40 {
                *seen.entry(Pools::script("bopo", wx, row, 3)).or_insert(0) += 1;
            }
        }
        assert!(seen["pixel"] > seen["bopo"] && seen["bopo"] > seen["hira"]);
    }
}
