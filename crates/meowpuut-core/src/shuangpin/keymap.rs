#![forbid(unsafe_code)]
//! Clean-room Mandarin phonotactics, preset layouts, keymap serialization
//! (`MPSP1:` and `key=value`), and zero-allocation 2-key syllable expansion.

use std::fmt;
use std::ops::Deref;

/// The 21 Mandarin consonant initials in canonical order.
pub const INITIALS: [Initial; 21] = [
    Initial::B,
    Initial::P,
    Initial::M,
    Initial::F,
    Initial::D,
    Initial::T,
    Initial::N,
    Initial::L,
    Initial::G,
    Initial::K,
    Initial::H,
    Initial::J,
    Initial::Q,
    Initial::X,
    Initial::Zh,
    Initial::Ch,
    Initial::Sh,
    Initial::R,
    Initial::Z,
    Initial::C,
    Initial::S,
];

/// The 35 Mandarin finals in canonical `MPSP1` order.
pub const FINALS: [Final; 35] = [
    Final::A,
    Final::O,
    Final::E,
    Final::Ai,
    Final::Ei,
    Final::Ao,
    Final::Ou,
    Final::An,
    Final::En,
    Final::Ang,
    Final::Eng,
    Final::Er,
    Final::I,
    Final::Ia,
    Final::Ie,
    Final::Iao,
    Final::Iu,
    Final::Ian,
    Final::In,
    Final::Iang,
    Final::Ing,
    Final::Iong,
    Final::U,
    Final::Ua,
    Final::Uo,
    Final::Uai,
    Final::Ui,
    Final::Uan,
    Final::Un,
    Final::Uang,
    Final::Ong,
    Final::V,
    Final::Ve,
    Final::Van,
    Final::Vn,
];

/// Mandarin Pinyin syllable onset (21 consonant initials, semi-vowels `y`/`w`, or bare zero-initial).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Initial {
    B = 0,
    P = 1,
    M = 2,
    F = 3,
    D = 4,
    T = 5,
    N = 6,
    L = 7,
    G = 8,
    K = 9,
    H = 10,
    J = 11,
    Q = 12,
    X = 13,
    Zh = 14,
    Ch = 15,
    Sh = 16,
    R = 17,
    Z = 18,
    C = 19,
    S = 20,
    Y = 21,
    W = 22,
    Zero = 23,
}

impl Initial {
    /// Lowercase Pinyin spelling of this initial (`""` for zero-initial).
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::B => "b",
            Self::P => "p",
            Self::M => "m",
            Self::F => "f",
            Self::D => "d",
            Self::T => "t",
            Self::N => "n",
            Self::L => "l",
            Self::G => "g",
            Self::K => "k",
            Self::H => "h",
            Self::J => "j",
            Self::Q => "q",
            Self::X => "x",
            Self::Zh => "zh",
            Self::Ch => "ch",
            Self::Sh => "sh",
            Self::R => "r",
            Self::Z => "z",
            Self::C => "c",
            Self::S => "s",
            Self::Y => "y",
            Self::W => "w",
            Self::Zero => "",
        }
    }
}

/// One of the 35 Mandarin finals (`ü` represented as `v`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Final {
    A = 0,
    O = 1,
    E = 2,
    Ai = 3,
    Ei = 4,
    Ao = 5,
    Ou = 6,
    An = 7,
    En = 8,
    Ang = 9,
    Eng = 10,
    Er = 11,
    I = 12,
    Ia = 13,
    Ie = 14,
    Iao = 15,
    Iu = 16,
    Ian = 17,
    In = 18,
    Iang = 19,
    Ing = 20,
    Iong = 21,
    U = 22,
    Ua = 23,
    Uo = 24,
    Uai = 25,
    Ui = 26,
    Uan = 27,
    Un = 28,
    Uang = 29,
    Ong = 30,
    V = 31,
    Ve = 32,
    Van = 33,
    Vn = 34,
}

impl Final {
    /// Canonical lowercase key name (`a`, `ai`, ..., `v`, `ve`, `van`, `vn`).
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::A => "a",
            Self::O => "o",
            Self::E => "e",
            Self::Ai => "ai",
            Self::Ei => "ei",
            Self::Ao => "ao",
            Self::Ou => "ou",
            Self::An => "an",
            Self::En => "en",
            Self::Ang => "ang",
            Self::Eng => "eng",
            Self::Er => "er",
            Self::I => "i",
            Self::Ia => "ia",
            Self::Ie => "ie",
            Self::Iao => "iao",
            Self::Iu => "iu",
            Self::Ian => "ian",
            Self::In => "in",
            Self::Iang => "iang",
            Self::Ing => "ing",
            Self::Iong => "iong",
            Self::U => "u",
            Self::Ua => "ua",
            Self::Uo => "uo",
            Self::Uai => "uai",
            Self::Ui => "ui",
            Self::Uan => "uan",
            Self::Un => "un",
            Self::Uang => "uang",
            Self::Ong => "ong",
            Self::V => "v",
            Self::Ve => "ve",
            Self::Van => "van",
            Self::Vn => "vn",
        }
    }

    /// Parses a canonical final name (or `ue` alias for `ve`).
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "a" => Some(Self::A),
            "o" => Some(Self::O),
            "e" => Some(Self::E),
            "ai" => Some(Self::Ai),
            "ei" => Some(Self::Ei),
            "ao" => Some(Self::Ao),
            "ou" => Some(Self::Ou),
            "an" => Some(Self::An),
            "en" => Some(Self::En),
            "ang" => Some(Self::Ang),
            "eng" => Some(Self::Eng),
            "er" => Some(Self::Er),
            "i" => Some(Self::I),
            "ia" => Some(Self::Ia),
            "ie" => Some(Self::Ie),
            "iao" => Some(Self::Iao),
            "iu" => Some(Self::Iu),
            "ian" => Some(Self::Ian),
            "in" => Some(Self::In),
            "iang" => Some(Self::Iang),
            "ing" => Some(Self::Ing),
            "iong" => Some(Self::Iong),
            "u" => Some(Self::U),
            "ua" => Some(Self::Ua),
            "uo" => Some(Self::Uo),
            "uai" => Some(Self::Uai),
            "ui" => Some(Self::Ui),
            "uan" => Some(Self::Uan),
            "un" => Some(Self::Un),
            "uang" => Some(Self::Uang),
            "ong" => Some(Self::Ong),
            "v" => Some(Self::V),
            "ve" | "ue" => Some(Self::Ve),
            "van" => Some(Self::Van),
            "vn" => Some(Self::Vn),
            _ => None,
        }
    }
}

/// How bare zero-initial Mandarin syllables (`a, o, e, ai, ei, ao, ou, an, en, ang, eng, er`) are typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZeroInitialRule {
    /// `aa/oo/ee` for 1-letter finals, literal 2-letter (`ai/ei/ao/ou/an/en/er`), and
    /// first letter + final key (`a+key(ang)`, `e+key(eng)`) for 3-letter finals.
    RepeatOrFinalKey,
    /// Fixed leading key (e.g. `b'o'`) followed by the mapped final key.
    FixedLeadKey(u8),
}

/// Built-in Shuangpin keyboard presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShuangpinPreset {
    /// Original ergonomic thumb-balanced 26-key `a..=z` layout ("喵撲雙拼").
    MeowpuutPaw,
    /// Standard 26-key general layout ("國標通用雙拼").
    NationalStandard,
    /// Classic O-guided layout with `;` for `ing` ("經典 O 引導雙拼").
    ClassicO,
}

impl ShuangpinPreset {
    /// Traditional Chinese display name for UI pickers.
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::MeowpuutPaw => "喵撲雙拼",
            Self::NationalStandard => "國標通用雙拼",
            Self::ClassicO => "經典 O 引導雙拼",
        }
    }

    /// Builds the [`ShuangpinKeymap`] for this preset.
    #[inline]
    pub fn keymap(self) -> ShuangpinKeymap {
        ShuangpinKeymap::from_preset(self)
    }
}

/// Errors returned when parsing or validating a custom Shuangpin keymap spec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShuangpinSpecError {
    InvalidFormat(&'static str),
    InvalidZeroRule,
    InvalidKeyByte(u8),
    DuplicateInitialKey(u8),
    UnknownEntry(String),
    MissingEntry(&'static str),
    UnreachableSyllable(&'static str),
}

impl fmt::Display for ShuangpinSpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFormat(msg) => write!(f, "invalid shuangpin spec format: {msg}"),
            Self::InvalidZeroRule => write!(f, "invalid zero-initial rule"),
            Self::InvalidKeyByte(b) => write!(f, "invalid key byte: 0x{b:02x}"),
            Self::DuplicateInitialKey(b) => write!(f, "duplicate compound initial key '{}'", char::from(*b)),
            Self::UnknownEntry(k) => write!(f, "unknown shuangpin entry '{k}'"),
            Self::MissingEntry(k) => write!(f, "missing shuangpin mapping for '{k}'"),
            Self::UnreachableSyllable(syl) => write!(f, "mandarin syllable '{syl}' is unreachable"),
        }
    }
}

impl std::error::Error for ShuangpinSpecError {}

/// Single entry in the static Mandarin phonotactics table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MandarinSyllable {
    pub initial: Initial,
    pub fin: Final,
    pub pinyin: &'static str,
}

const fn syl(initial: Initial, fin: Final, pinyin: &'static str) -> MandarinSyllable {
    MandarinSyllable { initial, fin, pinyin }
}

/// Complete static Mandarin phonotactic table (normalizing `j/q/x+v -> u`,
/// preserving `n/l+v`, and normalizing zero-initial `y/w` spellings).
pub const MANDARIN_SYLLABLES: &[MandarinSyllable] = &[
    // Zero-initial (bare a/e/o)
    syl(Initial::Zero, Final::A, "a"),
    syl(Initial::Zero, Final::O, "o"),
    syl(Initial::Zero, Final::E, "e"),
    syl(Initial::Zero, Final::Ai, "ai"),
    syl(Initial::Zero, Final::Ei, "ei"),
    syl(Initial::Zero, Final::Ao, "ao"),
    syl(Initial::Zero, Final::Ou, "ou"),
    syl(Initial::Zero, Final::An, "an"),
    syl(Initial::Zero, Final::En, "en"),
    syl(Initial::Zero, Final::Ang, "ang"),
    syl(Initial::Zero, Final::Eng, "eng"),
    syl(Initial::Zero, Final::Er, "er"),
    // Y zero-initial spellings
    syl(Initial::Y, Final::I, "yi"),
    syl(Initial::Y, Final::A, "ya"),
    syl(Initial::Y, Final::O, "yo"),
    syl(Initial::Y, Final::E, "ye"),
    syl(Initial::Y, Final::Ao, "yao"),
    syl(Initial::Y, Final::Ou, "you"),
    syl(Initial::Y, Final::An, "yan"),
    syl(Initial::Y, Final::In, "yin"),
    syl(Initial::Y, Final::Ang, "yang"),
    syl(Initial::Y, Final::Ing, "ying"),
    syl(Initial::Y, Final::Iong, "yong"),
    syl(Initial::Y, Final::U, "yu"),
    syl(Initial::Y, Final::Ve, "yue"),
    syl(Initial::Y, Final::Van, "yuan"),
    syl(Initial::Y, Final::Vn, "yun"),
    // W zero-initial spellings
    syl(Initial::W, Final::U, "wu"),
    syl(Initial::W, Final::A, "wa"),
    syl(Initial::W, Final::O, "wo"),
    syl(Initial::W, Final::Ai, "wai"),
    syl(Initial::W, Final::Ei, "wei"),
    syl(Initial::W, Final::An, "wan"),
    syl(Initial::W, Final::En, "wen"),
    syl(Initial::W, Final::Ang, "wang"),
    syl(Initial::W, Final::Eng, "weng"),
    // b
    syl(Initial::B, Final::A, "ba"),
    syl(Initial::B, Final::O, "bo"),
    syl(Initial::B, Final::Ai, "bai"),
    syl(Initial::B, Final::Ei, "bei"),
    syl(Initial::B, Final::Ao, "bao"),
    syl(Initial::B, Final::An, "ban"),
    syl(Initial::B, Final::En, "ben"),
    syl(Initial::B, Final::Ang, "bang"),
    syl(Initial::B, Final::Eng, "beng"),
    syl(Initial::B, Final::I, "bi"),
    syl(Initial::B, Final::Ie, "bie"),
    syl(Initial::B, Final::Iao, "biao"),
    syl(Initial::B, Final::Ian, "bian"),
    syl(Initial::B, Final::In, "bin"),
    syl(Initial::B, Final::Ing, "bing"),
    syl(Initial::B, Final::U, "bu"),
    // p
    syl(Initial::P, Final::A, "pa"),
    syl(Initial::P, Final::O, "po"),
    syl(Initial::P, Final::Ai, "pai"),
    syl(Initial::P, Final::Ei, "pei"),
    syl(Initial::P, Final::Ao, "pao"),
    syl(Initial::P, Final::Ou, "pou"),
    syl(Initial::P, Final::An, "pan"),
    syl(Initial::P, Final::En, "pen"),
    syl(Initial::P, Final::Ang, "pang"),
    syl(Initial::P, Final::Eng, "peng"),
    syl(Initial::P, Final::I, "pi"),
    syl(Initial::P, Final::Ie, "pie"),
    syl(Initial::P, Final::Iao, "piao"),
    syl(Initial::P, Final::Ian, "pian"),
    syl(Initial::P, Final::In, "pin"),
    syl(Initial::P, Final::Ing, "ping"),
    syl(Initial::P, Final::U, "pu"),
    // m
    syl(Initial::M, Final::A, "ma"),
    syl(Initial::M, Final::O, "mo"),
    syl(Initial::M, Final::E, "me"),
    syl(Initial::M, Final::Ai, "mai"),
    syl(Initial::M, Final::Ei, "mei"),
    syl(Initial::M, Final::Ao, "mao"),
    syl(Initial::M, Final::Ou, "mou"),
    syl(Initial::M, Final::An, "man"),
    syl(Initial::M, Final::En, "men"),
    syl(Initial::M, Final::Ang, "mang"),
    syl(Initial::M, Final::Eng, "meng"),
    syl(Initial::M, Final::I, "mi"),
    syl(Initial::M, Final::Ie, "mie"),
    syl(Initial::M, Final::Iao, "miao"),
    syl(Initial::M, Final::Iu, "miu"),
    syl(Initial::M, Final::Ian, "mian"),
    syl(Initial::M, Final::In, "min"),
    syl(Initial::M, Final::Ing, "ming"),
    syl(Initial::M, Final::U, "mu"),
    // f
    syl(Initial::F, Final::A, "fa"),
    syl(Initial::F, Final::O, "fo"),
    syl(Initial::F, Final::Ei, "fei"),
    syl(Initial::F, Final::Ou, "fou"),
    syl(Initial::F, Final::An, "fan"),
    syl(Initial::F, Final::En, "fen"),
    syl(Initial::F, Final::Ang, "fang"),
    syl(Initial::F, Final::Eng, "feng"),
    syl(Initial::F, Final::U, "fu"),
    // d
    syl(Initial::D, Final::A, "da"),
    syl(Initial::D, Final::E, "de"),
    syl(Initial::D, Final::Ai, "dai"),
    syl(Initial::D, Final::Ei, "dei"),
    syl(Initial::D, Final::Ao, "dao"),
    syl(Initial::D, Final::Ou, "dou"),
    syl(Initial::D, Final::An, "dan"),
    syl(Initial::D, Final::En, "den"),
    syl(Initial::D, Final::Ang, "dang"),
    syl(Initial::D, Final::Eng, "deng"),
    syl(Initial::D, Final::I, "di"),
    syl(Initial::D, Final::Ia, "dia"),
    syl(Initial::D, Final::Ie, "die"),
    syl(Initial::D, Final::Iao, "diao"),
    syl(Initial::D, Final::Iu, "diu"),
    syl(Initial::D, Final::Ian, "dian"),
    syl(Initial::D, Final::Ing, "ding"),
    syl(Initial::D, Final::U, "du"),
    syl(Initial::D, Final::Uo, "duo"),
    syl(Initial::D, Final::Ui, "dui"),
    syl(Initial::D, Final::Uan, "duan"),
    syl(Initial::D, Final::Un, "dun"),
    syl(Initial::D, Final::Ong, "dong"),
    // t
    syl(Initial::T, Final::A, "ta"),
    syl(Initial::T, Final::E, "te"),
    syl(Initial::T, Final::Ai, "tai"),
    syl(Initial::T, Final::Ei, "tei"),
    syl(Initial::T, Final::Ao, "tao"),
    syl(Initial::T, Final::Ou, "tou"),
    syl(Initial::T, Final::An, "tan"),
    syl(Initial::T, Final::Ang, "tang"),
    syl(Initial::T, Final::Eng, "teng"),
    syl(Initial::T, Final::I, "ti"),
    syl(Initial::T, Final::Ie, "tie"),
    syl(Initial::T, Final::Iao, "tiao"),
    syl(Initial::T, Final::Ian, "tian"),
    syl(Initial::T, Final::Ing, "ting"),
    syl(Initial::T, Final::U, "tu"),
    syl(Initial::T, Final::Uo, "tuo"),
    syl(Initial::T, Final::Ui, "tui"),
    syl(Initial::T, Final::Uan, "tuan"),
    syl(Initial::T, Final::Un, "tun"),
    syl(Initial::T, Final::Ong, "tong"),
    // n (preserving nv / nve)
    syl(Initial::N, Final::A, "na"),
    syl(Initial::N, Final::E, "ne"),
    syl(Initial::N, Final::Ai, "nai"),
    syl(Initial::N, Final::Ei, "nei"),
    syl(Initial::N, Final::Ao, "nao"),
    syl(Initial::N, Final::Ou, "nou"),
    syl(Initial::N, Final::An, "nan"),
    syl(Initial::N, Final::En, "nen"),
    syl(Initial::N, Final::Ang, "nang"),
    syl(Initial::N, Final::Eng, "neng"),
    syl(Initial::N, Final::I, "ni"),
    syl(Initial::N, Final::Ie, "nie"),
    syl(Initial::N, Final::Iao, "niao"),
    syl(Initial::N, Final::Iu, "niu"),
    syl(Initial::N, Final::Ian, "nian"),
    syl(Initial::N, Final::In, "nin"),
    syl(Initial::N, Final::Iang, "niang"),
    syl(Initial::N, Final::Ing, "ning"),
    syl(Initial::N, Final::U, "nu"),
    syl(Initial::N, Final::Uo, "nuo"),
    syl(Initial::N, Final::Uan, "nuan"),
    syl(Initial::N, Final::Ong, "nong"),
    syl(Initial::N, Final::V, "nv"),
    syl(Initial::N, Final::Ve, "nve"),
    // l (preserving lv / lve)
    syl(Initial::L, Final::A, "la"),
    syl(Initial::L, Final::O, "lo"),
    syl(Initial::L, Final::E, "le"),
    syl(Initial::L, Final::Ai, "lai"),
    syl(Initial::L, Final::Ei, "lei"),
    syl(Initial::L, Final::Ao, "lao"),
    syl(Initial::L, Final::Ou, "lou"),
    syl(Initial::L, Final::An, "lan"),
    syl(Initial::L, Final::Ang, "lang"),
    syl(Initial::L, Final::Eng, "leng"),
    syl(Initial::L, Final::I, "li"),
    syl(Initial::L, Final::Ia, "lia"),
    syl(Initial::L, Final::Ie, "lie"),
    syl(Initial::L, Final::Iao, "liao"),
    syl(Initial::L, Final::Iu, "liu"),
    syl(Initial::L, Final::Ian, "lian"),
    syl(Initial::L, Final::In, "lin"),
    syl(Initial::L, Final::Iang, "liang"),
    syl(Initial::L, Final::Ing, "ling"),
    syl(Initial::L, Final::U, "lu"),
    syl(Initial::L, Final::Uo, "luo"),
    syl(Initial::L, Final::Uan, "luan"),
    syl(Initial::L, Final::Un, "lun"),
    syl(Initial::L, Final::Ong, "long"),
    syl(Initial::L, Final::V, "lv"),
    syl(Initial::L, Final::Ve, "lve"),
    // g
    syl(Initial::G, Final::A, "ga"),
    syl(Initial::G, Final::E, "ge"),
    syl(Initial::G, Final::Ai, "gai"),
    syl(Initial::G, Final::Ei, "gei"),
    syl(Initial::G, Final::Ao, "gao"),
    syl(Initial::G, Final::Ou, "gou"),
    syl(Initial::G, Final::An, "gan"),
    syl(Initial::G, Final::En, "gen"),
    syl(Initial::G, Final::Ang, "gang"),
    syl(Initial::G, Final::Eng, "geng"),
    syl(Initial::G, Final::U, "gu"),
    syl(Initial::G, Final::Ua, "gua"),
    syl(Initial::G, Final::Uo, "guo"),
    syl(Initial::G, Final::Uai, "guai"),
    syl(Initial::G, Final::Ui, "gui"),
    syl(Initial::G, Final::Uan, "guan"),
    syl(Initial::G, Final::Un, "gun"),
    syl(Initial::G, Final::Uang, "guang"),
    syl(Initial::G, Final::Ong, "gong"),
    // k
    syl(Initial::K, Final::A, "ka"),
    syl(Initial::K, Final::E, "ke"),
    syl(Initial::K, Final::Ai, "kai"),
    syl(Initial::K, Final::Ei, "kei"),
    syl(Initial::K, Final::Ao, "kao"),
    syl(Initial::K, Final::Ou, "kou"),
    syl(Initial::K, Final::An, "kan"),
    syl(Initial::K, Final::En, "ken"),
    syl(Initial::K, Final::Ang, "kang"),
    syl(Initial::K, Final::Eng, "keng"),
    syl(Initial::K, Final::U, "ku"),
    syl(Initial::K, Final::Ua, "kua"),
    syl(Initial::K, Final::Uo, "kuo"),
    syl(Initial::K, Final::Uai, "kuai"),
    syl(Initial::K, Final::Ui, "kui"),
    syl(Initial::K, Final::Uan, "kuan"),
    syl(Initial::K, Final::Un, "kun"),
    syl(Initial::K, Final::Uang, "kuang"),
    syl(Initial::K, Final::Ong, "kong"),
    // h
    syl(Initial::H, Final::A, "ha"),
    syl(Initial::H, Final::E, "he"),
    syl(Initial::H, Final::Ai, "hai"),
    syl(Initial::H, Final::Ei, "hei"),
    syl(Initial::H, Final::Ao, "hao"),
    syl(Initial::H, Final::Ou, "hou"),
    syl(Initial::H, Final::An, "han"),
    syl(Initial::H, Final::En, "hen"),
    syl(Initial::H, Final::Ang, "hang"),
    syl(Initial::H, Final::Eng, "heng"),
    syl(Initial::H, Final::U, "hu"),
    syl(Initial::H, Final::Ua, "hua"),
    syl(Initial::H, Final::Uo, "huo"),
    syl(Initial::H, Final::Uai, "huai"),
    syl(Initial::H, Final::Ui, "hui"),
    syl(Initial::H, Final::Uan, "huan"),
    syl(Initial::H, Final::Un, "hun"),
    syl(Initial::H, Final::Uang, "huang"),
    syl(Initial::H, Final::Ong, "hong"),
    // j (normalizing v, ve, van, vn -> ju, jue, juan, jun)
    syl(Initial::J, Final::I, "ji"),
    syl(Initial::J, Final::Ia, "jia"),
    syl(Initial::J, Final::Ie, "jie"),
    syl(Initial::J, Final::Iao, "jiao"),
    syl(Initial::J, Final::Iu, "jiu"),
    syl(Initial::J, Final::Ian, "jian"),
    syl(Initial::J, Final::In, "jin"),
    syl(Initial::J, Final::Iang, "jiang"),
    syl(Initial::J, Final::Ing, "jing"),
    syl(Initial::J, Final::Iong, "jiong"),
    syl(Initial::J, Final::V, "ju"),
    syl(Initial::J, Final::Ve, "jue"),
    syl(Initial::J, Final::Van, "juan"),
    syl(Initial::J, Final::Vn, "jun"),
    // q
    syl(Initial::Q, Final::I, "qi"),
    syl(Initial::Q, Final::Ia, "qia"),
    syl(Initial::Q, Final::Ie, "qie"),
    syl(Initial::Q, Final::Iao, "qiao"),
    syl(Initial::Q, Final::Iu, "qiu"),
    syl(Initial::Q, Final::Ian, "qian"),
    syl(Initial::Q, Final::In, "qin"),
    syl(Initial::Q, Final::Iang, "qiang"),
    syl(Initial::Q, Final::Ing, "qing"),
    syl(Initial::Q, Final::Iong, "qiong"),
    syl(Initial::Q, Final::V, "qu"),
    syl(Initial::Q, Final::Ve, "que"),
    syl(Initial::Q, Final::Van, "quan"),
    syl(Initial::Q, Final::Vn, "qun"),
    // x
    syl(Initial::X, Final::I, "xi"),
    syl(Initial::X, Final::Ia, "xia"),
    syl(Initial::X, Final::Ie, "xie"),
    syl(Initial::X, Final::Iao, "xiao"),
    syl(Initial::X, Final::Iu, "xiu"),
    syl(Initial::X, Final::Ian, "xian"),
    syl(Initial::X, Final::In, "xin"),
    syl(Initial::X, Final::Iang, "xiang"),
    syl(Initial::X, Final::Ing, "xing"),
    syl(Initial::X, Final::Iong, "xiong"),
    syl(Initial::X, Final::V, "xu"),
    syl(Initial::X, Final::Ve, "xue"),
    syl(Initial::X, Final::Van, "xuan"),
    syl(Initial::X, Final::Vn, "xun"),
    // zh
    syl(Initial::Zh, Final::A, "zha"),
    syl(Initial::Zh, Final::E, "zhe"),
    syl(Initial::Zh, Final::I, "zhi"),
    syl(Initial::Zh, Final::Ai, "zhai"),
    syl(Initial::Zh, Final::Ei, "zhei"),
    syl(Initial::Zh, Final::Ao, "zhao"),
    syl(Initial::Zh, Final::Ou, "zhou"),
    syl(Initial::Zh, Final::An, "zhan"),
    syl(Initial::Zh, Final::En, "zhen"),
    syl(Initial::Zh, Final::Ang, "zhang"),
    syl(Initial::Zh, Final::Eng, "zheng"),
    syl(Initial::Zh, Final::U, "zhu"),
    syl(Initial::Zh, Final::Ua, "zhua"),
    syl(Initial::Zh, Final::Uo, "zhuo"),
    syl(Initial::Zh, Final::Uai, "zhuai"),
    syl(Initial::Zh, Final::Ui, "zhui"),
    syl(Initial::Zh, Final::Uan, "zhuan"),
    syl(Initial::Zh, Final::Un, "zhun"),
    syl(Initial::Zh, Final::Uang, "zhuang"),
    syl(Initial::Zh, Final::Ong, "zhong"),
    // ch
    syl(Initial::Ch, Final::A, "cha"),
    syl(Initial::Ch, Final::E, "che"),
    syl(Initial::Ch, Final::I, "chi"),
    syl(Initial::Ch, Final::Ai, "chai"),
    syl(Initial::Ch, Final::Ao, "chao"),
    syl(Initial::Ch, Final::Ou, "chou"),
    syl(Initial::Ch, Final::An, "chan"),
    syl(Initial::Ch, Final::En, "chen"),
    syl(Initial::Ch, Final::Ang, "chang"),
    syl(Initial::Ch, Final::Eng, "cheng"),
    syl(Initial::Ch, Final::U, "chu"),
    syl(Initial::Ch, Final::Ua, "chua"),
    syl(Initial::Ch, Final::Uo, "chuo"),
    syl(Initial::Ch, Final::Uai, "chuai"),
    syl(Initial::Ch, Final::Ui, "chui"),
    syl(Initial::Ch, Final::Uan, "chuan"),
    syl(Initial::Ch, Final::Un, "chun"),
    syl(Initial::Ch, Final::Uang, "chuang"),
    syl(Initial::Ch, Final::Ong, "chong"),
    // sh
    syl(Initial::Sh, Final::A, "sha"),
    syl(Initial::Sh, Final::E, "she"),
    syl(Initial::Sh, Final::I, "shi"),
    syl(Initial::Sh, Final::Ai, "shai"),
    syl(Initial::Sh, Final::Ei, "shei"),
    syl(Initial::Sh, Final::Ao, "shao"),
    syl(Initial::Sh, Final::Ou, "shou"),
    syl(Initial::Sh, Final::An, "shan"),
    syl(Initial::Sh, Final::En, "shen"),
    syl(Initial::Sh, Final::Ang, "shang"),
    syl(Initial::Sh, Final::Eng, "sheng"),
    syl(Initial::Sh, Final::U, "shu"),
    syl(Initial::Sh, Final::Ua, "shua"),
    syl(Initial::Sh, Final::Uo, "shuo"),
    syl(Initial::Sh, Final::Uai, "shuai"),
    syl(Initial::Sh, Final::Ui, "shui"),
    syl(Initial::Sh, Final::Uan, "shuan"),
    syl(Initial::Sh, Final::Un, "shun"),
    syl(Initial::Sh, Final::Uang, "shuang"),
    // r
    syl(Initial::R, Final::E, "re"),
    syl(Initial::R, Final::I, "ri"),
    syl(Initial::R, Final::Ao, "rao"),
    syl(Initial::R, Final::Ou, "rou"),
    syl(Initial::R, Final::An, "ran"),
    syl(Initial::R, Final::En, "ren"),
    syl(Initial::R, Final::Ang, "rang"),
    syl(Initial::R, Final::Eng, "reng"),
    syl(Initial::R, Final::U, "ru"),
    syl(Initial::R, Final::Ua, "rua"),
    syl(Initial::R, Final::Uo, "ruo"),
    syl(Initial::R, Final::Ui, "rui"),
    syl(Initial::R, Final::Uan, "ruan"),
    syl(Initial::R, Final::Un, "run"),
    syl(Initial::R, Final::Ong, "rong"),
    // z
    syl(Initial::Z, Final::A, "za"),
    syl(Initial::Z, Final::E, "ze"),
    syl(Initial::Z, Final::I, "zi"),
    syl(Initial::Z, Final::Ai, "zai"),
    syl(Initial::Z, Final::Ei, "zei"),
    syl(Initial::Z, Final::Ao, "zao"),
    syl(Initial::Z, Final::Ou, "zou"),
    syl(Initial::Z, Final::An, "zan"),
    syl(Initial::Z, Final::En, "zen"),
    syl(Initial::Z, Final::Ang, "zang"),
    syl(Initial::Z, Final::Eng, "zeng"),
    syl(Initial::Z, Final::U, "zu"),
    syl(Initial::Z, Final::Uo, "zuo"),
    syl(Initial::Z, Final::Ui, "zui"),
    syl(Initial::Z, Final::Uan, "zuan"),
    syl(Initial::Z, Final::Un, "zun"),
    syl(Initial::Z, Final::Ong, "zong"),
    // c
    syl(Initial::C, Final::A, "ca"),
    syl(Initial::C, Final::E, "ce"),
    syl(Initial::C, Final::I, "ci"),
    syl(Initial::C, Final::Ai, "cai"),
    syl(Initial::C, Final::Ao, "cao"),
    syl(Initial::C, Final::Ou, "cou"),
    syl(Initial::C, Final::An, "can"),
    syl(Initial::C, Final::En, "cen"),
    syl(Initial::C, Final::Ang, "cang"),
    syl(Initial::C, Final::Eng, "ceng"),
    syl(Initial::C, Final::U, "cu"),
    syl(Initial::C, Final::Uo, "cuo"),
    syl(Initial::C, Final::Ui, "cui"),
    syl(Initial::C, Final::Uan, "cuan"),
    syl(Initial::C, Final::Un, "cun"),
    syl(Initial::C, Final::Ong, "cong"),
    // s
    syl(Initial::S, Final::A, "sa"),
    syl(Initial::S, Final::E, "se"),
    syl(Initial::S, Final::I, "si"),
    syl(Initial::S, Final::Ai, "sai"),
    syl(Initial::S, Final::Ei, "sei"),
    syl(Initial::S, Final::Ao, "sao"),
    syl(Initial::S, Final::Ou, "sou"),
    syl(Initial::S, Final::An, "san"),
    syl(Initial::S, Final::En, "sen"),
    syl(Initial::S, Final::Ang, "sang"),
    syl(Initial::S, Final::Eng, "seng"),
    syl(Initial::S, Final::U, "su"),
    syl(Initial::S, Final::Uo, "suo"),
    syl(Initial::S, Final::Ui, "sui"),
    syl(Initial::S, Final::Uan, "suan"),
    syl(Initial::S, Final::Un, "sun"),
    syl(Initial::S, Final::Ong, "song"),
];

/// Stack-allocated list of phonotactically valid Pinyin syllables for a 2-key Shuangpin pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpandedSyllables {
    items: [&'static str; 64],
    len: usize,
}

impl Default for ExpandedSyllables {
    fn default() -> Self {
        Self::new()
    }
}

impl ExpandedSyllables {
    #[inline]
    pub const fn new() -> Self {
        Self { items: [""; 64], len: 0 }
    }

    #[inline]
    pub fn push_unique(&mut self, s: &'static str) {
        if self.len < self.items.len() && !self.items[..self.len].contains(&s) {
            self.items[self.len] = s;
            self.len += 1;
        }
    }

    #[inline]
    pub fn as_slice(&self) -> &[&'static str] {
        &self.items[..self.len]
    }
}

impl Deref for ExpandedSyllables {
    type Target = [&'static str];

    #[inline]
    fn deref(&self) -> &Self::Target {
        self.as_slice()
    }
}

/// Stack-allocated onset prefixes (`"b"`, `"zh"`, `"a"`, etc.) for an incomplete 1-key prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InitialPrefixes {
    items: [&'static str; 8],
    len: usize,
}

impl InitialPrefixes {
    #[inline]
    pub fn as_slice(&self) -> &[&'static str] {
        &self.items[..self.len]
    }

    #[inline]
    fn push_unique(&mut self, s: &'static str) {
        if self.len < self.items.len() && !self.items[..self.len].contains(&s) {
            self.items[self.len] = s;
            self.len += 1;
        }
    }
}

/// Mapping between Shuangpin keys (`a..=z` + optional `;`) and Mandarin initials/finals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShuangpinKeymap {
    zero_rule: ZeroInitialRule,
    zh_key: u8,
    ch_key: u8,
    sh_key: u8,
    final_keys: [u8; 35],
    hints: [String; 27],
}

#[inline]
fn key_slot(byte: u8) -> Option<usize> {
    let low = byte.to_ascii_lowercase();
    match low {
        b'a'..=b'z' => Some(usize::from(low - b'a')),
        b';' => Some(26),
        _ => None,
    }
}

#[inline]
fn is_valid_final_key(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte == b';'
}

/// Looks up the canonical Mandarin Pinyin spelling for `(initial, fin)` if legal.
#[inline]
pub fn mandarin_syllable(initial: Initial, fin: Final) -> Option<&'static str> {
    MANDARIN_SYLLABLES
        .iter()
        .find(|e| e.initial == initial && e.fin == fin)
        .map(|e| e.pinyin)
}

impl ShuangpinKeymap {
    /// Constructs one of the three built-in Shuangpin presets.
    pub fn from_preset(preset: ShuangpinPreset) -> Self {
        match preset {
            // Original ergonomic thumb-balanced 26-key layout:
            // Zero-initial: RepeatOrFinalKey; zh=v, ch=i, sh=u;
            // Eliminates high-frequency same-key bigrams on x/q/z/c/b/t/w/d/f/j/p.
            ShuangpinPreset::MeowpuutPaw => Self::from_parts(
                ZeroInitialRule::RepeatOrFinalKey,
                b'v',
                b'i',
                b'u',
                *b"aoelqkxjfhgriwzcbmndysuwotvrpdsvtrp",
            )
            .expect("valid MeowpuutPaw preset"),
            // Standard 26-key general layout (RepeatOrFinalKey, zh=v, ch=i, sh=u).
            ShuangpinPreset::NationalStandard => Self::from_parts(
                ZeroInitialRule::RepeatOrFinalKey,
                b'v',
                b'i',
                b'u',
                *b"aoelzkbjfhgriwxcqmndysuwoyvrpdsvtrp",
            )
            .expect("valid NationalStandard preset"),
            // Classic O-guided layout (FixedLeadKey('o'), zh=v, ch=i, sh=u, ing=';', vn='y').
            ShuangpinPreset::ClassicO => Self::from_parts(
                ZeroInitialRule::FixedLeadKey(b'o'),
                b'v',
                b'i',
                b'u',
                *b"aoelzkbjfhgriwxcqmnd;suwoyvrpdsvtry",
            )
            .expect("valid ClassicO preset"),
        }
    }

    fn from_parts(
        zero_rule: ZeroInitialRule,
        zh_key: u8,
        ch_key: u8,
        sh_key: u8,
        final_keys: [u8; 35],
    ) -> Result<Self, ShuangpinSpecError> {
        let zh_key = zh_key.to_ascii_lowercase();
        let ch_key = ch_key.to_ascii_lowercase();
        let sh_key = sh_key.to_ascii_lowercase();
        for k in [zh_key, ch_key, sh_key] {
            if !k.is_ascii_lowercase() {
                return Err(ShuangpinSpecError::InvalidKeyByte(k));
            }
        }
        if zh_key == ch_key {
            return Err(ShuangpinSpecError::DuplicateInitialKey(zh_key));
        }
        if ch_key == sh_key || zh_key == sh_key {
            return Err(ShuangpinSpecError::DuplicateInitialKey(sh_key));
        }
        let zero_rule = match zero_rule {
            ZeroInitialRule::RepeatOrFinalKey => ZeroInitialRule::RepeatOrFinalKey,
            ZeroInitialRule::FixedLeadKey(k) => {
                let low = k.to_ascii_lowercase();
                if !low.is_ascii_lowercase() {
                    return Err(ShuangpinSpecError::InvalidZeroRule);
                }
                ZeroInitialRule::FixedLeadKey(low)
            }
        };
        let mut norm_finals = [0u8; 35];
        for (i, &b) in final_keys.iter().enumerate() {
            let low = b.to_ascii_lowercase();
            if !is_valid_final_key(low) {
                return Err(ShuangpinSpecError::InvalidKeyByte(b));
            }
            norm_finals[i] = low;
        }
        let hints = Self::build_hints(zh_key, ch_key, sh_key, &norm_finals);
        let km = Self { zero_rule, zh_key, ch_key, sh_key, final_keys: norm_finals, hints };
        km.validate_reachability()?;
        Ok(km)
    }

    fn build_hints(zh_key: u8, ch_key: u8, sh_key: u8, final_keys: &[u8; 35]) -> [String; 27] {
        let mut hints: [String; 27] = std::array::from_fn(|_| String::new());
        let push_label = |slot: &mut String, label: &str, sep: &str| {
            if !slot.is_empty() {
                slot.push_str(sep);
            }
            slot.push_str(label);
        };
        if let Some(s) = key_slot(zh_key) {
            push_label(&mut hints[s], "zh", " ");
        }
        if let Some(s) = key_slot(ch_key) {
            push_label(&mut hints[s], "ch", " ");
        }
        if let Some(s) = key_slot(sh_key) {
            push_label(&mut hints[s], "sh", " ");
        }
        let mut has_finals = [false; 27];
        for (idx, fin) in FINALS.iter().enumerate() {
            if let Some(s) = key_slot(final_keys[idx]) {
                let sep = if has_finals[s] { "/" } else if !hints[s].is_empty() { " " } else { "" };
                push_label(&mut hints[s], fin.as_str(), sep);
                has_finals[s] = true;
            }
        }
        hints
    }

    /// Parses either `MPSP1:<zero_rule>:<zh><ch><sh>:<35-final-keys>` or `key=value` pairs
    /// (`zh=v;ch=i;sh=u;ai=d;...`), validating that every legal Mandarin syllable is reachable.
    pub fn parse_spec(spec: &str) -> Result<Self, ShuangpinSpecError> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return Err(ShuangpinSpecError::InvalidFormat("empty spec"));
        }
        if let Some(rest) = trimmed.strip_prefix("MPSP1:") {
            return Self::parse_compact(rest);
        }
        Self::parse_kv(trimmed)
    }

    fn parse_compact(rest: &str) -> Result<Self, ShuangpinSpecError> {
        let mut parts = rest.split(':');
        let zero_str = parts.next().ok_or(ShuangpinSpecError::InvalidFormat("missing zero rule"))?;
        let init_str = parts.next().ok_or(ShuangpinSpecError::InvalidFormat("missing initials"))?;
        let finals_str = parts.next().ok_or(ShuangpinSpecError::InvalidFormat("missing finals"))?;
        if parts.next().is_some() {
            return Err(ShuangpinSpecError::InvalidFormat("unexpected extra ':' section"));
        }
        let zero_rule = parse_zero_rule(zero_str)?;
        let init_bytes = init_str.as_bytes();
        if init_bytes.len() != 3 {
            return Err(ShuangpinSpecError::InvalidFormat("initials must be 3 bytes (<zh><ch><sh>)"));
        }
        let fbytes = finals_str.as_bytes();
        if fbytes.len() != 35 {
            return Err(ShuangpinSpecError::InvalidFormat("finals must be 35 keys"));
        }
        let mut final_keys = [0u8; 35];
        final_keys.copy_from_slice(fbytes);
        Self::from_parts(zero_rule, init_bytes[0], init_bytes[1], init_bytes[2], final_keys)
    }

    fn parse_kv(spec: &str) -> Result<Self, ShuangpinSpecError> {
        let mut zero_rule: Option<ZeroInitialRule> = None;
        let mut zh_key: Option<u8> = None;
        let mut ch_key: Option<u8> = None;
        let mut sh_key: Option<u8> = None;
        let mut final_keys: [Option<u8>; 35] = [None; 35];

        let bytes = spec.as_bytes();
        let mut cursor = 0usize;
        while cursor < bytes.len() {
            while cursor < bytes.len()
                && matches!(bytes[cursor], b';' | b',' | b' ' | b'\t' | b'\r' | b'\n')
            {
                cursor += 1;
            }
            if cursor >= bytes.len() {
                break;
            }
            let key_start = cursor;
            while cursor < bytes.len()
                && !matches!(bytes[cursor], b'=' | b';' | b',' | b' ' | b'\t' | b'\r' | b'\n')
            {
                cursor += 1;
            }
            if cursor >= bytes.len() || bytes[cursor] != b'=' {
                let bad = std::str::from_utf8(&bytes[key_start..cursor]).unwrap_or("");
                return Err(ShuangpinSpecError::UnknownEntry(bad.to_owned()));
            }
            let raw_k = std::str::from_utf8(&bytes[key_start..cursor]).unwrap_or("");
            cursor += 1; // skip '='
            while cursor < bytes.len() && matches!(bytes[cursor], b' ' | b'\t') {
                cursor += 1;
            }
            let val_start = cursor;
            // Allow `;` as an explicit single-character value right after `=`.
            if cursor < bytes.len() && bytes[cursor] == b';' {
                cursor += 1;
            } else {
                while cursor < bytes.len()
                    && !matches!(bytes[cursor], b';' | b',' | b' ' | b'\t' | b'\r' | b'\n')
                {
                    cursor += 1;
                }
            }
            let raw_v = std::str::from_utf8(&bytes[val_start..cursor]).unwrap_or("");
            let k = raw_k.trim().to_ascii_lowercase();
            let v = raw_v.trim().to_ascii_lowercase();
            let tok = format!("{raw_k}={raw_v}");
            match k.as_str() {
                "preset" => {
                    let base = match v.as_str() {
                        "meowpuut" | "meowpuut_paw" | "paw" => Self::from_preset(ShuangpinPreset::MeowpuutPaw),
                        "national" | "national_standard" | "standard" => {
                            Self::from_preset(ShuangpinPreset::NationalStandard)
                        }
                        "classic" | "classic_o" | "o" => Self::from_preset(ShuangpinPreset::ClassicO),
                        _ => return Err(ShuangpinSpecError::UnknownEntry(tok.to_owned())),
                    };
                    zero_rule = Some(base.zero_rule);
                    zh_key = Some(base.zh_key);
                    ch_key = Some(base.ch_key);
                    sh_key = Some(base.sh_key);
                    for (i, &fk) in base.final_keys.iter().enumerate() {
                        final_keys[i] = Some(fk);
                    }
                }
                "zero" | "zero_rule" => {
                    zero_rule = Some(parse_zero_rule(&v)?);
                }
                "zh" => zh_key = Some(single_letter_byte(&v)?),
                "ch" => ch_key = Some(single_letter_byte(&v)?),
                "sh" => sh_key = Some(single_letter_byte(&v)?),
                other => {
                    let fin = Final::from_name(other)
                        .ok_or_else(|| ShuangpinSpecError::UnknownEntry(raw_k.to_owned()))?;
                    let vb = v.as_bytes();
                    if vb.len() != 1 || !is_valid_final_key(vb[0]) {
                        return Err(ShuangpinSpecError::InvalidKeyByte(vb.first().copied().unwrap_or(0)));
                    }
                    final_keys[fin as usize] = Some(vb[0]);
                }
            }
        }

        let zh = zh_key.ok_or(ShuangpinSpecError::MissingEntry("zh"))?;
        let ch = ch_key.ok_or(ShuangpinSpecError::MissingEntry("ch"))?;
        let sh = sh_key.ok_or(ShuangpinSpecError::MissingEntry("sh"))?;
        let mut resolved = [0u8; 35];
        for (i, fin) in FINALS.iter().enumerate() {
            resolved[i] = final_keys[i].ok_or(ShuangpinSpecError::MissingEntry(fin.as_str()))?;
        }
        Self::from_parts(
            zero_rule.unwrap_or(ZeroInitialRule::RepeatOrFinalKey),
            zh,
            ch,
            sh,
            resolved,
        )
    }

    /// Serializes this keymap into `MPSP1:<zero_rule>:<zh><ch><sh>:<35-final-keys>`.
    pub fn to_compact_code(&self) -> String {
        let mut out = String::with_capacity(50);
        out.push_str("MPSP1:");
        match self.zero_rule {
            ZeroInitialRule::RepeatOrFinalKey => out.push('R'),
            ZeroInitialRule::FixedLeadKey(k) => {
                out.push('F');
                out.push(char::from(k));
            }
        }
        out.push(':');
        out.push(char::from(self.zh_key));
        out.push(char::from(self.ch_key));
        out.push(char::from(self.sh_key));
        out.push(':');
        for &b in &self.final_keys {
            out.push(char::from(b));
        }
        out
    }

    /// Compact corner hint label for keycap UI (`""` when unmapped).
    #[inline]
    pub fn key_hint(&self, letter: u8) -> &str {
        match key_slot(letter) {
            Some(idx) => &self.hints[idx],
            None => "",
        }
    }

    #[inline]
    pub const fn zero_initial_rule(&self) -> ZeroInitialRule {
        self.zero_rule
    }

    #[inline]
    pub const fn zh_key(&self) -> u8 {
        self.zh_key
    }

    #[inline]
    pub const fn ch_key(&self) -> u8 {
        self.ch_key
    }

    #[inline]
    pub const fn sh_key(&self) -> u8 {
        self.sh_key
    }

    #[inline]
    pub const fn final_key(&self, fin: Final) -> u8 {
        self.final_keys[fin as usize]
    }

    /// Whether `byte` (case-insensitive) is an active Shuangpin key (`a..=z`, or `;` if mapped).
    #[inline]
    pub fn is_active_key(&self, byte: u8) -> bool {
        let low = byte.to_ascii_lowercase();
        low.is_ascii_lowercase() || (low == b';' && self.final_keys.contains(&b';'))
    }

    /// Expands a 2-key Shuangpin pair `(k1, k2)` into ALL phonotactically legal
    /// Mandarin Pinyin syllables (never collapsing prematurely to a single string).
    pub fn expand_pair(&self, k1: u8, k2: u8) -> ExpandedSyllables {
        let mut out = ExpandedSyllables::new();
        let k1 = k1.to_ascii_lowercase();
        let k2 = k2.to_ascii_lowercase();
        if !k1.is_ascii_lowercase() || !is_valid_final_key(k2) {
            return out;
        }

        // 1. Zero-initial (bare a/e/o syllables).
        match self.zero_rule {
            ZeroInitialRule::FixedLeadKey(lead) => {
                if k1 == lead {
                    for &fin in &FINALS[..12] {
                        if self.final_keys[fin as usize] == k2 {
                            out.push_unique(fin.as_str());
                        }
                    }
                }
            }
            ZeroInitialRule::RepeatOrFinalKey => {
                for &fin in &FINALS[..12] {
                    let s = fin.as_str().as_bytes();
                    let matched = match s.len() {
                        1 => k1 == s[0] && (k2 == s[0] || k2 == self.final_keys[fin as usize]),
                        2 => {
                            k1 == s[0]
                                && (k2 == s[1]
                                    || (fin == Final::Er && k2 == self.final_keys[fin as usize]))
                        }
                        3 => k1 == s[0] && k2 == self.final_keys[fin as usize],
                        _ => false,
                    };
                    if matched {
                        out.push_unique(fin.as_str());
                    }
                }
            }
        }

        // 2. Initials mapped to `k1`.
        let mut inits = [Initial::Zero; 4];
        let mut init_len = 0usize;
        if let Some(single) = single_initial_for_key(k1) {
            inits[init_len] = single;
            init_len += 1;
        }
        if k1 == self.zh_key {
            inits[init_len] = Initial::Zh;
            init_len += 1;
        }
        if k1 == self.ch_key {
            inits[init_len] = Initial::Ch;
            init_len += 1;
        }
        if k1 == self.sh_key {
            inits[init_len] = Initial::Sh;
            init_len += 1;
        }
        if k1 == b'y' {
            inits[init_len] = Initial::Y;
            init_len += 1;
        }
        if k1 == b'w' {
            inits[init_len] = Initial::W;
            init_len += 1;
        }

        for &init in &inits[..init_len] {
            for (idx, &fin) in FINALS.iter().enumerate() {
                if self.final_keys[idx] != k2 {
                    continue;
                }
                if let Some(p) = mandarin_syllable(init, fin) {
                    out.push_unique(p);
                }
                // Practical Shuangpin aliases:
                // - `j/q/x + u` also spells `ju/qu/xu` (in addition to `j/q/x + v`).
                // - `y + v` also spells `yu` (in addition to `y + u`).
                // - `y + ong` also spells `yong` (in addition to `y + iong`).
                // - `w + uo` also spells `wo` (in addition to `w + o`).
                match (init, fin) {
                    (Initial::J, Final::U) => out.push_unique("ju"),
                    (Initial::Q, Final::U) => out.push_unique("qu"),
                    (Initial::X, Final::U) => out.push_unique("xu"),
                    (Initial::Y, Final::V) => out.push_unique("yu"),
                    (Initial::Y, Final::Ong) => out.push_unique("yong"),
                    (Initial::W, Final::Uo) => out.push_unique("wo"),
                    _ => {}
                }
            }
        }
        out
    }

    /// Returns Pinyin onset prefixes (`"n"`, `"zh"`, `"a"`, ...) represented by a single key `k1`.
    pub fn initial_prefixes(&self, k1: u8) -> InitialPrefixes {
        let mut out = InitialPrefixes { items: [""; 8], len: 0 };
        let k1 = k1.to_ascii_lowercase();
        if k1 == self.zh_key {
            out.push_unique("zh");
        }
        if k1 == self.ch_key {
            out.push_unique("ch");
        }
        if k1 == self.sh_key {
            out.push_unique("sh");
        }
        if let Some(init) = single_initial_for_key(k1) {
            out.push_unique(init.as_str());
        }
        match k1 {
            b'y' => out.push_unique("y"),
            b'w' => out.push_unique("w"),
            b'a' => out.push_unique("a"),
            b'e' => out.push_unique("e"),
            b'o' => out.push_unique("o"),
            _ => {}
        }
        if let ZeroInitialRule::FixedLeadKey(lead) = self.zero_rule {
            if k1 == lead {
                out.push_unique("a");
                out.push_unique("o");
                out.push_unique("e");
            }
        }
        out
    }

    /// Validates that every legal Mandarin syllable in [`MANDARIN_SYLLABLES`] is reachable
    /// by at least one 2-key pair `(k1, k2)`.
    pub fn validate_reachability(&self) -> Result<(), ShuangpinSpecError> {
        let mut candidate_keys = [0u8; 27];
        let mut key_len = 26usize;
        for i in 0..26 {
            candidate_keys[i] = b'a' + i as u8;
        }
        if self.final_keys.contains(&b';') {
            candidate_keys[26] = b';';
            key_len = 27;
        }

        for entry in MANDARIN_SYLLABLES {
            let mut reachable = false;
            let k1_candidates = self.candidate_k1_for_initial(entry.initial);
            for &k1 in k1_candidates.iter().flatten() {
                for &k2 in &candidate_keys[..key_len] {
                    if self.expand_pair(k1, k2).contains(&entry.pinyin) {
                        reachable = true;
                        break;
                    }
                }
                if reachable {
                    break;
                }
            }
            if !reachable {
                return Err(ShuangpinSpecError::UnreachableSyllable(entry.pinyin));
            }
        }
        Ok(())
    }

    fn candidate_k1_for_initial(&self, initial: Initial) -> [Option<u8>; 3] {
        match initial {
            Initial::Zh => [Some(self.zh_key), None, None],
            Initial::Ch => [Some(self.ch_key), None, None],
            Initial::Sh => [Some(self.sh_key), None, None],
            Initial::Y => [Some(b'y'), None, None],
            Initial::W => [Some(b'w'), None, None],
            Initial::Zero => match self.zero_rule {
                ZeroInitialRule::FixedLeadKey(lead) => [Some(lead), None, None],
                ZeroInitialRule::RepeatOrFinalKey => [Some(b'a'), Some(b'o'), Some(b'e')],
            },
            other => [other.as_str().as_bytes().first().copied(), None, None],
        }
    }
}

const fn single_initial_for_key(k: u8) -> Option<Initial> {
    match k {
        b'b' => Some(Initial::B),
        b'p' => Some(Initial::P),
        b'm' => Some(Initial::M),
        b'f' => Some(Initial::F),
        b'd' => Some(Initial::D),
        b't' => Some(Initial::T),
        b'n' => Some(Initial::N),
        b'l' => Some(Initial::L),
        b'g' => Some(Initial::G),
        b'k' => Some(Initial::K),
        b'h' => Some(Initial::H),
        b'j' => Some(Initial::J),
        b'q' => Some(Initial::Q),
        b'x' => Some(Initial::X),
        b'r' => Some(Initial::R),
        b'z' => Some(Initial::Z),
        b'c' => Some(Initial::C),
        b's' => Some(Initial::S),
        _ => None,
    }
}

fn single_letter_byte(s: &str) -> Result<u8, ShuangpinSpecError> {
    let b = s.as_bytes();
    if b.len() == 1 && b[0].is_ascii_lowercase() {
        Ok(b[0])
    } else {
        Err(ShuangpinSpecError::InvalidKeyByte(b.first().copied().unwrap_or(0)))
    }
}

fn parse_zero_rule(s: &str) -> Result<ZeroInitialRule, ShuangpinSpecError> {
    let low = s.to_ascii_lowercase();
    if low == "r" || low == "repeat" || low == "repeat_or_final_key" {
        return Ok(ZeroInitialRule::RepeatOrFinalKey);
    }
    if let Some(rest) = low.strip_prefix('f') {
        let b = rest.trim_start_matches(':').as_bytes();
        if b.len() == 1 && b[0].is_ascii_lowercase() {
            return Ok(ZeroInitialRule::FixedLeadKey(b[0]));
        }
        return Err(ShuangpinSpecError::InvalidZeroRule);
    }
    let b = low.as_bytes();
    if b.len() == 1 && b[0].is_ascii_lowercase() {
        return Ok(ZeroInitialRule::FixedLeadKey(b[0]));
    }
    Err(ShuangpinSpecError::InvalidZeroRule)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meowpuut_paw_final_array_matches_35_finals() {
        // Verify MeowpuutPaw final key string length & roundtrip!
        let km = ShuangpinKeymap::from_preset(ShuangpinPreset::MeowpuutPaw);
        assert_eq!(km.final_key(Final::A), b'a');
        assert_eq!(km.final_key(Final::V), b'v');
        assert_eq!(km.final_key(Final::Ve), b't');
        assert_eq!(km.final_key(Final::Ing), b'y');
    }
}
