//! All 22 字景 scenes (12 shipped keyboard places + 10 website editions),
//! device framings (Phone, Laptop, Large 4K, KeyboardStrip), and Journey rotation.

use crate::atlas::{Hue, PoolId};
use crate::cats::StampId;
use crate::fx::{self, h2, mul, rat, trunc_i32, Fx, SeamGrain};

pub const SCENE_COUNT: usize = 22;
pub const SHIPPED_SCENE_COUNT: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum SceneId {
    Hills = 0,          // 山野
    Sea = 1,            // 海 (must never change)
    Street = 2,         // 街
    Bamboo = 3,         // 竹林
    Snow = 4,           // 雪山
    Moon = 5,           // 月
    Fuji = 6,           // 富士
    HongKong = 7,       // 香港
    Volcano = 8,        // 火山
    Desert = 9,         // 沙漠
    Maple = 10,         // 紅葉
    Lunar = 11,         // 月球
    EstuaryScroll = 12, // 河口長卷
    RiftValley = 13,    // 縱谷茶徑
    DawnFerry = 14,     // 晨渡
    DuskBridge = 15,    // 暮橋
    RainWindow = 16,    // 聽雨窗
    WinterPlatform = 17,// 雪站
    GlyphGalaxy = 18,   // 喵撲宇宙
    DayPoster = 19,     // 海上日出
    NightPoster = 20,   // 月下雙貓
    FirstLine = 21,     // 第一行
}

impl SceneId {
    pub const ALL: [Self; SCENE_COUNT] = [
        Self::Hills, Self::Sea, Self::Street, Self::Bamboo, Self::Snow, Self::Moon,
        Self::Fuji, Self::HongKong, Self::Volcano, Self::Desert, Self::Maple, Self::Lunar,
        Self::EstuaryScroll, Self::RiftValley, Self::DawnFerry, Self::DuskBridge,
        Self::RainWindow, Self::WinterPlatform, Self::GlyphGalaxy,
        Self::DayPoster, Self::NightPoster, Self::FirstLine,
    ];

    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        if (v as usize) < SCENE_COUNT {
            Some(Self::ALL[v as usize])
        } else {
            None
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.slug() == slug || s.journey_id() == slug || s.hant_name() == slug)
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Hills => "hills",
            Self::Sea => "sea",
            Self::Street => "street",
            Self::Bamboo => "bamboo",
            Self::Snow => "snow",
            Self::Moon => "moon",
            Self::Fuji => "fuji",
            Self::HongKong => "hong-kong",
            Self::Volcano => "volcano",
            Self::Desert => "desert",
            Self::Maple => "maple",
            Self::Lunar => "lunar",
            Self::EstuaryScroll => "estuary-scroll",
            Self::RiftValley => "rift-valley",
            Self::DawnFerry => "dawn-ferry",
            Self::DuskBridge => "dusk-bridge",
            Self::RainWindow => "rain-window",
            Self::WinterPlatform => "winter-platform",
            Self::GlyphGalaxy => "glyph-galaxy",
            Self::DayPoster => "day-poster",
            Self::NightPoster => "night-poster",
            Self::FirstLine => "first-line",
        }
    }

    pub const fn journey_id(self) -> &'static str {
        match self {
            Self::Hills => "fields",
            Self::HongKong => "harbour",
            other => other.slug(),
        }
    }

    pub const fn hant_name(self) -> &'static str {
        match self {
            Self::Hills => "山野",
            Self::Sea => "海",
            Self::Street => "街",
            Self::Bamboo => "竹林",
            Self::Snow => "雪山",
            Self::Moon => "月",
            Self::Fuji => "富士",
            Self::HongKong => "香港",
            Self::Volcano => "火山",
            Self::Desert => "沙漠",
            Self::Maple => "紅葉",
            Self::Lunar => "月球",
            Self::EstuaryScroll => "河口長卷",
            Self::RiftValley => "縱谷茶徑",
            Self::DawnFerry => "晨渡",
            Self::DuskBridge => "暮橋",
            Self::RainWindow => "聽雨窗",
            Self::WinterPlatform => "雪站",
            Self::GlyphGalaxy => "喵撲宇宙",
            Self::DayPoster => "海上日出",
            Self::NightPoster => "月下雙貓",
            Self::FirstLine => "第一行",
        }
    }

    pub const fn hans_name(self) -> &'static str {
        match self {
            Self::Maple => "红叶",
            Self::EstuaryScroll => "河口长卷",
            Self::RiftValley => "纵谷茶径",
            Self::DawnFerry => "晨渡",
            Self::DuskBridge => "暮桥",
            Self::RainWindow => "听雨窗",
            Self::GlyphGalaxy => "喵扑宇宙",
            Self::NightPoster => "月下双猫",
            other => other.hant_name(),
        }
    }

    #[inline]
    pub const fn is_shipped(self) -> bool {
        (self as usize) < SHIPPED_SCENE_COUNT
    }

    #[inline]
    pub const fn in_journey(self) -> bool {
        !matches!(self, Self::DayPoster | Self::NightPoster | Self::FirstLine)
    }

    pub const fn rarity(self) -> Fx {
        match self {
            Self::Moon => rat(10, 100),
            Self::Lunar => rat(4, 100),
            Self::GlyphGalaxy => rat(5, 100),
            _ => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum DeviceClass {
    Phone = 0,
    Laptop = 1,
    Large = 2,
}

impl DeviceClass {
    #[inline]
    pub fn classify(css_w: i32, css_h: i32) -> Self {
        let h = css_h.max(1) as i64;
        let w = css_w as i64;
        if css_w < 600 || w * 5 <= h * 4 {
            Self::Phone
        } else if css_w >= 2200 || (css_w >= 1600 && w * 9 >= h * 21) {
            Self::Large
        } else {
            Self::Laptop
        }
    }

    pub const fn default_level(self) -> u8 {
        match self {
            Self::Phone | Self::Laptop => 2,
            Self::Large => 3,
        }
    }

    pub const fn cat_px(self) -> i32 {
        match self {
            Self::Phone => 2,
            Self::Laptop | Self::Large => 3,
        }
    }

    pub const fn density(self) -> Fx {
        match self {
            Self::Phone => rat(80, 100),
            Self::Laptop => rat(94, 100),
            Self::Large => fx::ONE,
        }
    }

    pub const fn zoom_to(self) -> i32 {
        match self {
            Self::Phone | Self::Laptop => 0,
            Self::Large => 1920,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerKind {
    Land,
    Skyline,
    Stems,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LandShape {
    Rolling,
    Peaks,
    Island,
    Flat,
    Cone,
    Dunes,
    Mesa,
    Craters,
    Valley,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeKind {
    Round,
    Pine,
    Sakura,
    Maple,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignBank {
    Street,
    HongKong,
}

#[derive(Clone, Copy, Debug)]
pub struct PinnedMark {
    pub stamp: StampId,
    pub x: Fx,
}

#[derive(Clone, Debug)]
pub struct LayerSpec {
    pub kind: LayerKind,
    pub cell: i32,
    pub shape: LandShape,
    pub base: Fx,
    pub amp: Fx,
    pub freq: Fx,
    pub speed: Fx,
    pub tone: Fx,
    pub edge: Fx,
    pub pool: PoolId,
    pub seed: i32,
    pub trees: Option<TreeKind>,
    pub sparse: Fx,
    pub grass: bool,
    pub haze: Fx,
    pub marks: &'static [StampId],
    pub pinned_marks: Vec<PinnedMark>,
    pub cap: Fx,
    pub bw: i32,
    pub stride: i32,
    pub w: i32,
    pub at: Fx,
    pub spread: Fx,
    pub crater: bool,
    pub lava: bool,
    pub crest: Fx,
    pub every: i32,
    pub landmarks: Fx,
    pub signs: SignBank,
    pub hue: Option<Hue>,
    pub hue_share: Fx,
    pub valley: Fx,
    pub terraces: bool,
}

impl LayerSpec {
    pub fn land(cell: i32, base: Fx, amp: Fx, freq: Fx, speed: Fx, tone: Fx, pool: PoolId, seed: i32) -> Self {
        Self {
            kind: LayerKind::Land,
            cell,
            shape: LandShape::Rolling,
            base,
            amp,
            freq,
            speed,
            tone,
            edge: fx::ONE,
            pool,
            seed,
            trees: None,
            sparse: 0,
            grass: false,
            haze: 0,
            marks: &[],
            pinned_marks: Vec::new(),
            cap: 0,
            bw: 0,
            stride: 0,
            w: 0,
            at: fx::HALF,
            spread: fx::ONE,
            crater: false,
            lava: false,
            crest: rat(70, 100),
            every: 0,
            landmarks: 0,
            signs: SignBank::Street,
            hue: None,
            hue_share: rat(40, 100),
            valley: 0,
            terraces: false,
        }
    }

    pub fn skyline(cell: i32, base: Fx, amp: Fx, bw: i32, speed: Fx, tone: Fx, pool: PoolId, seed: i32) -> Self {
        let mut s = Self::land(cell, base, amp, 0, speed, tone, pool, seed);
        s.kind = LayerKind::Skyline;
        s.bw = bw;
        s
    }

    pub fn stems(cell: i32, stride: i32, w: i32, speed: Fx, tone: Fx, pool: PoolId, seed: i32) -> Self {
        let mut s = Self::land(cell, 0, 0, 0, speed, tone, pool, seed);
        s.kind = LayerKind::Stems;
        s.stride = stride;
        s.w = w;
        s
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroundKind {
    Plain,
    Sea,
    Street,
    Floor,
    Snow,
    Regolith,
    Sand,
    Sill,
    Way,
}

#[derive(Clone, Copy, Debug)]
pub struct GroundSpec {
    pub kind: GroundKind,
    pub top: Fx,
    pub mass: Fx,
    pub pool: PoolId,
    pub reflect: usize,
    pub red: bool,
    pub lava: bool,
    pub fork_ends: [Fx; 3],
}

impl GroundSpec {
    pub const fn simple(kind: GroundKind, top: Fx) -> Self {
        Self {
            kind,
            top,
            mass: 0,
            pool: PoolId::Kata,
            reflect: 0,
            red: false,
            lava: false,
            fork_ends: [rat(26, 100), fx::HALF, rat(74, 100)],
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DiscSpec {
    pub x: Fx,
    pub y: Fx,
    pub r: Fx,
    pub sun: bool,
    pub crescent: bool,
    pub hue: Option<Hue>,
    pub earth: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct FallSpec {
    pub glyphs: &'static str,
    pub dx: Fx,
    pub dy: Fx,
    pub red: bool,
    pub hues: &'static [Option<Hue>],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SkySpec {
    pub clouds: Fx,
    pub floor: Fx,
    pub stars: Fx,
    pub birds: i32,
    pub disc: Option<DiscSpec>,
    pub fall: Option<FallSpec>,
    pub plume: bool,
    pub tumble: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TintsSpec {
    pub grass: Option<Hue>,
    pub leaf: Option<Hue>,
    pub water: Option<Hue>,
    pub river: Option<Hue>,
    pub window: Option<Hue>,
    pub pine: Option<Hue>,
    pub signs: &'static [Hue],
}

#[derive(Clone, Copy, Debug)]
pub struct SpireSpec {
    pub back: usize,
    pub over: Fx,
    pub gain: Fx,
}

#[derive(Clone, Copy, Debug)]
pub struct SeamSpec {
    pub grain: SeamGrain,
    pub band: Fx,
    pub inner: Fx,
    pub wander: Fx,
    pub leak: Fx,
    pub spire: Option<SpireSpec>,
    pub rise: Fx,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkyArt {
    Scroll,
    Cable,
    Dawn,
    Bridge,
    Window,
    Snow,
    Galaxy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PosterEdition {
    Day,
    Night,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NightSpec {
    pub fireflies: i32,
    pub glow: Option<Option<u32>>, // None => default air; Some(None) => space (no glow); Some(Some(rgb)) => city glow
    pub stars: Option<Fx>,
    pub aurora: bool,
    pub crater: bool,
    pub milky: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ForeSpec {
    pub bloom: Option<Hue>,
    pub snow: bool,
    pub bamboo: bool,
    pub mast: bool,
    pub pole: bool,
    pub thin: bool,
    pub bare: bool,
    pub cactus: bool,
    pub plumes: bool,
    pub antenna: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CornerSpec {
    pub reeds: usize,
    pub tip: Option<Hue>,
    pub rock: bool,
    pub wall: bool,
    pub snow: bool,
    pub lamp: Option<Hue>,
    pub ember: Option<Hue>,
}

#[derive(Clone, Debug)]
pub struct BuiltScene {
    pub id: SceneId,
    pub base_id: SceneId,
    pub rows: bool,
    pub suit: bool,
    pub tint: TintsSpec,
    pub front: Vec<LayerSpec>,
    pub back: Vec<LayerSpec>,
    pub ground: Option<GroundSpec>,
    pub kb_ground: Option<GroundSpec>,
    pub kb_first: bool,
    pub sky: SkySpec,
    pub seam: SeamSpec,
    pub night: NightSpec,
    pub fore: Option<ForeSpec>,
    pub corner: Option<CornerSpec>,
    pub sky_art: Option<SkyArt>,
    pub art_front: bool,
    pub box_prop: bool,
    pub guide: bool,
    pub poster: Option<PosterEdition>,
}

#[derive(Clone, Copy, Debug)]
pub struct WebFrame {
    pub ridge: Fx,
    pub fs: Fx,
    pub sun_x: Fx,
    pub sun_y: Fx,
    pub disc: Fx,
    pub cats: [Fx; 2],
    pub camera: i32,
    pub cone_at: Option<Fx>,
    pub spread: Option<Fx>,
}

const fn wf(ridge: i64, fs: i64, sx: i64, sy: i64, disc: i64, c0: i64, c1: i64, cam: i32) -> WebFrame {
    WebFrame {
        ridge: rat(ridge, 100),
        fs: rat(fs, 100),
        sun_x: rat(sx, 100),
        sun_y: rat(sy, 100),
        disc: rat(disc, 100),
        cats: [rat(c0, 100), rat(c1, 100)],
        camera: cam,
        cone_at: None,
        spread: None,
    }
}

const fn wf_cone(ridge: i64, fs: i64, sx: i64, sy: i64, disc: i64, c0: i64, c1: i64, cam: i32, ca: i64, sp: i64) -> WebFrame {
    WebFrame {
        cone_at: Some(rat(ca, 100)),
        spread: Some(rat(sp, 100)),
        ..wf(ridge, fs, sx, sy, disc, c0, c1, cam)
    }
}

pub const fn web_frame(id: SceneId, cls: DeviceClass) -> WebFrame {
    let views: [WebFrame; 3] = match id {
        SceneId::Hills => [wf(84, 74, 76, 35, 86, 7, 25, 76), wf(88, 91, 75, 22, 104, 12, 19, 41), wf(85, 104, 66, 23, 108, 24, 31, 118)],
        SceneId::Sea => [wf(85, 64, 33, 56, 78, 15, 35, 61), wf(86, 81, 49, 49, 102, 16, 24, 184), wf(88, 95, 62, 53, 106, 23, 30, 279)],
        SceneId::Street => [wf(83, 96, 76, 22, 78, 12, 30, 32), wf(86, 104, 25, 26, 102, 26, 34, 117), wf(88, 89, 18, 22, 116, 34, 40, 206)],
        SceneId::Bamboo => [wf(84, 65, 78, 24, 100, 16, 34, 8), wf(87, 91, 72, 20, 100, 24, 32, 97), wf(87, 78, 74, 20, 100, 16, 23, 232)],
        SceneId::Snow => [wf(82, 100, 74, 23, 100, 12, 32, 131), wf(87, 110, 27, 20, 118, 15, 22, 196), wf(87, 103, 73, 23, 131, 32, 38, 378)],
        SceneId::Moon => [wf(86, 45, 64, 53, 81, 15, 36, 78), wf(88, 68, 66, 55, 114, 18, 25, 161), wf(86, 84, 60, 48, 119, 27, 34, 248)],
        SceneId::Fuji => [
            wf_cone(86, 60, 27, 55, 98, 12, 34, 137, 63, 97),
            wf_cone(87, 85, 27, 52, 136, 14, 22, 219, 64, 172),
            wf_cone(87, 91, 23, 52, 142, 23, 30, 345, 67, 162),
        ],
        SceneId::HongKong => [wf(88, 98, 74, 15, 90, 11, 30, 44), wf(88, 109, 18, 19, 105, 14, 22, 97), wf(91, 101, 26, 20, 113, 28, 35, 230)],
        SceneId::Volcano => [
            wf_cone(85, 80, 72, 31, 100, 8, 28, 119, 60, 81),
            wf_cone(85, 99, 70, 24, 100, 19, 26, 238, 63, 129),
            wf_cone(87, 96, 75, 22, 100, 20, 26, 312, 61, 164),
        ],
        SceneId::Desert => [wf(86, 87, 75, 29, 90, 10, 28, 127), wf(88, 94, 69, 31, 118, 28, 36, 241), wf(86, 110, 73, 26, 126, 18, 24, 372)],
        SceneId::Maple => [wf(84, 77, 76, 38, 86, 11, 29, 4), wf(87, 92, 69, 26, 112, 23, 30, 109), wf(87, 101, 80, 25, 118, 25, 32, 258)],
        SceneId::Lunar => [wf(84, 73, 67, 38, 79, 6, 23, 82), wf(86, 91, 65, 36, 109, 18, 25, 167), wf(86, 98, 72, 35, 107, 31, 38, 312)],
        SceneId::EstuaryScroll => [wf(84, 54, 72, 40, 68, 10, 29, 122), wf(86, 74, 28, 31, 86, 17, 24, 304), wf(87, 89, 25, 29, 90, 25, 32, 573)],
        SceneId::RiftValley => [wf(88, 103, 62, 18, 55, 11, 29, 47), wf(89, 95, 48, 20, 78, 14, 21, 186), wf(88, 86, 41, 19, 78, 26, 33, 322)],
        SceneId::DawnFerry => [wf(85, 67, 55, 61, 68, 8, 28, 19), wf(88, 83, 59, 55, 99, 18, 25, 247), wf(86, 92, 67, 57, 106, 28, 35, 369)],
        SceneId::DuskBridge => [wf(86, 67, 77, 53, 77, 10, 31, 114), wf(86, 84, 70, 53, 106, 20, 27, 289), wf(89, 95, 69, 50, 112, 18, 24, 427)],
        SceneId::RainWindow => [wf(84, 81, 74, 18, 50, 50, 20, 64), wf(87, 90, 70, 18, 60, 32, 20, 180), wf(88, 76, 72, 18, 70, 40, 30, 301)],
        SceneId::WinterPlatform => [wf(85, 96, 71, 24, 64, 10, 30, 14), wf(87, 97, 31, 20, 82, 20, 27, 126), wf(88, 90, 61, 24, 94, 22, 29, 275)],
        SceneId::GlyphGalaxy => [wf(84, 44, 67, 26, 60, 12, 32, 77), wf(87, 62, 67, 27, 80, 22, 29, 192), wf(86, 71, 70, 25, 80, 27, 34, 305)],
        SceneId::DayPoster => [wf(63, 62, 50, 58, 112, 30, 53, 52), wf(69, 71, 44, 65, 148, 35, 46, 90), wf(67, 76, 52, 63, 148, 40, 55, 132)],
        SceneId::NightPoster => [wf(65, 69, 65, 72, 80, 55, 8, 60), wf(67, 78, 56, 75, 100, 51, 16, 102), wf(65, 86, 60, 74, 108, 58, 25, 191)],
        SceneId::FirstLine => [wf(66, 72, 35, 31, 83, 25, 55, 34), wf(64, 86, 35, 23, 105, 12, 20, 128), wf(63, 94, 44, 22, 118, 14, 20, 223)],
    };
    views[cls as usize]
}

fn web_marks_for(id: SceneId) -> &'static [(StampId, [i64; 3])] {
    use StampId::*;
    match id {
        SceneId::Hills => &[(Hut, [92, 36, 14]), (Torii, [68, 64, 78])],
        SceneId::Sea => &[(Light, [76, 72, 85]), (Torii, [5, 37, 43])],
        SceneId::Street => &[(Lamp, [73, 61, 80])],
        SceneId::Bamboo => &[(Lantern, [51, 12, 61]), (Torii, [81, 65, 86])],
        SceneId::Snow => &[(Snowman, [68, 46, 74]), (Hut, [91, 77, 16])],
        SceneId::Moon => &[(Flag, [82, 55, 76])],
        SceneId::Fuji => &[(Torii, [78, 57, 78]), (Lantern, [52, 35, 51]), (Pagoda, [40, 82, 38])],
        SceneId::HongKong => &[
            (Junk, [15, 33, 16]), (Wheel, [53, 56, 68]), (Ferry, [84, 78, 88]),
            (Tram, [63, 69, 54]), (Neon, [4, 10, 7]), (NeonM, [85, 39, 72]),
            (NeonC, [96, 84, 82]), (Lamp, [45, 49, 42]),
        ],
        SceneId::Volcano => &[(Hut, [84, 78, 76])],
        SceneId::Desert => &[(Cactus, [58, 44, 34]), (Saguaro, [86, 77, 82])],
        SceneId::Maple => &[(Deer, [57, 40, 17]), (Lantern, [94, 72, 63]), (Torii, [78, 58, 79])],
        SceneId::Lunar => &[(Flag, [42, 40, 18]), (Lander, [66, 58, 56]), (Rover, [87, 76, 86])],
        SceneId::EstuaryScroll => &[(Mooring, [77, 70, 85])],
        SceneId::RiftValley => &[(TeaHouse, [78, 65, 71])],
        SceneId::DawnFerry => &[(MorningBoat, [36, 44, 53]), (Mooring, [73, 68, 82])],
        SceneId::DuskBridge => &[(Mooring, [84, 72, 79])],
        SceneId::RainWindow => &[],
        SceneId::WinterPlatform => &[(Shelter, [74, 61, 66]), (Bench, [50, 42, 46]), (Signal, [93, 82, 88])],
        SceneId::GlyphGalaxy => &[(Scope, [76, 64, 72])],
        SceneId::DayPoster => &[(Light, [86, 69, 78]), (Torii, [10, 20, 32])],
        SceneId::NightPoster => &[(Flag, [91, 80, 84])],
        SceneId::FirstLine => &[(Gate, [72, 73, 75])],
    }
}

pub fn cat_x_web(id: SceneId, is_momo: bool, wf: &WebFrame, cat_px: i32, w: i32, h: i32) -> i32 {
    let wf_w = fx::from_i32(w);
    let wf_h = fx::from_i32(h);
    match id {
        SceneId::DayPoster | SceneId::NightPoster => {
            let moon = matches!(id, SceneId::NightPoster);
            let radius = mul(mul(wf_h, if moon { rat(30, 100) } else { rat(12, 100) }), wf.disc);
            let offset = if moon {
                if is_momo {
                    fx::from_i32(-10 * cat_px)
                } else {
                    -mul(rat(89, 100), radius) - fx::from_i32(26 * cat_px)
                }
            } else if is_momo {
                fx::from_i32(-24 * cat_px)
            } else {
                fx::from_i32(4 * cat_px)
            };
            let raw = fx::round_i32(mul(wf.sun_x, wf_w) + offset);
            raw.clamp(2, (w - 22 * cat_px - 2).max(2))
        }
        _ => fx::round_i32(mul(wf.cats[if is_momo { 0 } else { 1 }], wf_w)),
    }
}

/// Howard Hinnant civil-days since 1970-01-01, matching `Date.UTC(y, m-1, d) / 86400000`.
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = (y as i64) - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = (m as i64 + if m > 2 { -3 } else { 9 }) as u64;
    let doy = (153 * mp + 2) / 5 + (d as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

pub fn pick_for_local_time(year: i32, month: u32, day: u32, hour: u32) -> SceneId {
    use SceneId::*;
    let day_num = days_from_civil(year, month.clamp(1, 12), day.clamp(1, 31));
    if (5..8).contains(&hour) {
        let c = [DawnFerry, Sea, DawnFerry, RiftValley];
        return c[day_num.rem_euclid(c.len() as i64) as usize];
    }
    if (16..19).contains(&hour) {
        let c = [DuskBridge, Fuji, EstuaryScroll, DuskBridge];
        return c[day_num.rem_euclid(c.len() as i64) as usize];
    }
    if hour >= 20 || hour < 5 {
        let c = [GlyphGalaxy, Moon, HongKong, Lunar, GlyphGalaxy, Street, Bamboo];
        return c[day_num.rem_euclid(c.len() as i64) as usize];
    }
    let (s0, s1) = if month == 12 || month <= 2 {
        (WinterPlatform, Snow)
    } else if month <= 6 {
        (RainWindow, Bamboo)
    } else if month <= 9 {
        (RainWindow, Sea)
    } else {
        (Maple, EstuaryScroll)
    };
    let c = [FirstLine, Hills, Sea, Street, Volcano, Desert, RiftValley, EstuaryScroll, s0, s1, s0, s1];
    c[day_num.rem_euclid(c.len() as i64) as usize]
}

const CITY_SIGNS: &[Hue] = &[Hue::Magenta, Hue::Cyan, Hue::Gold];
const PINK_FALL: &[Option<Hue>] = &[Some(Hue::Pink)];
const MAPLE_FALL: &[Option<Hue>] = &[None, Some(Hue::Orange), Some(Hue::Gold)];
const BLUE_FALL: &[Option<Hue>] = &[Some(Hue::Blue)];
const ICE_FALL: &[Option<Hue>] = &[Some(Hue::Ice)];

fn build_shipped_base(id: SceneId) -> BuiltScene {
    use PoolId::*;
    use StampId::*;
    let default_seam = SeamSpec { grain: SeamGrain::Bayer, band: fx::from_i32(26), inner: fx::from_i32(12), wander: 0, leak: 0, spire: None, rise: 0 };
    let mut s = BuiltScene {
        id,
        base_id: id,
        rows: false,
        suit: false,
        tint: TintsSpec::default(),
        front: Vec::new(),
        back: Vec::new(),
        ground: None,
        kb_ground: None,
        kb_first: false,
        sky: SkySpec::default(),
        seam: default_seam,
        night: NightSpec::default(),
        fore: None,
        corner: None,
        sky_art: None,
        art_front: false,
        box_prop: false,
        guide: false,
        poster: None,
    };
    match id {
        SceneId::Hills => {
            s.rows = true;
            s.tint = TintsSpec { grass: Some(Hue::Green), leaf: Some(Hue::Green), river: Some(Hue::Blue), ..Default::default() };
            let mut g = GroundSpec::simple(GroundKind::Plain, rat(74, 100));
            g.mass = rat(70, 100);
            s.ground = Some(g);
            s.sky = SkySpec {
                clouds: fx::HALF, floor: rat(34, 100), birds: 3,
                disc: Some(DiscSpec { x: rat(80, 100), y: rat(20, 100), r: rat(85, 1_000), sun: true, crescent: false, hue: None, earth: false }),
                ..Default::default()
            };
            let mut b0 = LayerSpec::land(6, rat(74, 100), rat(26, 100), rat(26, 1_000), fx::HALF, rat(64, 100), Bopo, 3);
            b0.trees = Some(TreeKind::Round); b0.sparse = rat(88, 100); b0.grass = true; b0.haze = rat(30, 100); b0.marks = &[Hut, Torii];
            let mut b1 = LayerSpec::land(6, rat(64, 100), rat(36, 100), rat(15, 1_000), rat(24, 100), rat(44, 100), Hira, 11);
            b1.edge = rat(80, 100); b1.haze = rat(20, 100); b1.trees = Some(TreeKind::Round); b1.sparse = rat(93, 100);
            let mut b2 = LayerSpec::land(4, rat(56, 100), rat(46, 100), rat(8, 1_000), rat(10, 100), rat(24, 100), Pinyin, 23);
            b2.edge = fx::HALF; b2.haze = rat(17, 100);
            s.back = vec![b0, b1, b2];
            s.seam = SeamSpec { grain: SeamGrain::Bayer, band: fx::from_i32(26), inner: fx::from_i32(12), wander: fx::from_i32(8), leak: 0, spire: None, rise: 0 };
            s.night = NightSpec { fireflies: 9, ..Default::default() };
            s.fore = Some(ForeSpec { bloom: Some(Hue::Green), ..Default::default() });
            s.corner = Some(CornerSpec { reeds: 5, tip: Some(Hue::Green), ..Default::default() });
        }
        SceneId::Sea => {
            s.tint = TintsSpec { water: Some(Hue::Blue), ..Default::default() };
            let mut f0 = LayerSpec::land(8, rat(84, 100), rat(9, 100), rat(22, 1_000), fx::HALF, rat(40, 100), Bopo, 4);
            f0.grass = true; f0.marks = &[Light, Torii];
            s.front = vec![f0];
            let mut g = GroundSpec::simple(GroundKind::Sea, fx::HALF);
            g.pool = Wave;
            s.ground = Some(g);
            s.sky = SkySpec {
                clouds: rat(38, 100), floor: rat(40, 100), birds: 4,
                disc: Some(DiscSpec { x: rat(62, 100), y: fx::HALF, r: rat(12, 100), sun: true, crescent: false, hue: None, earth: false }),
                ..Default::default()
            };
            let mut b0 = LayerSpec::land(4, fx::HALF, rat(20, 100), rat(6, 1_000), rat(7, 100), rat(34, 100), Pinyin, 8);
            b0.shape = LandShape::Island; b0.edge = rat(70, 100);
            s.back = vec![b0];
            s.seam = SeamSpec { grain: SeamGrain::Rows, band: fx::from_i32(22), inner: fx::from_i32(8), wander: 0, leak: 0, spire: None, rise: 0 };
            s.fore = Some(ForeSpec { mast: true, ..Default::default() });
            s.corner = Some(CornerSpec { rock: true, ..Default::default() });
        }
        SceneId::Street => {
            s.rows = true;
            s.tint = TintsSpec { window: Some(Hue::Gold), signs: CITY_SIGNS, ..Default::default() };
            let mut f0 = LayerSpec::land(8, rat(80, 100), 0, 0, fx::HALF, rat(80, 100), Kata, 2);
            f0.shape = LandShape::Flat; f0.marks = &[Lamp];
            s.front = vec![f0];
            s.kb_ground = Some(GroundSpec::simple(GroundKind::Street, rat(80, 100)));
            s.sky = SkySpec {
                clouds: rat(12, 100), floor: rat(30, 100), stars: fx::HALF,
                disc: Some(DiscSpec { x: rat(18, 100), y: rat(17, 100), r: rat(7, 100), sun: false, crescent: true, hue: None, earth: false }),
                ..Default::default()
            };
            s.back = vec![
                LayerSpec::skyline(6, rat(80, 100), fx::HALF, 18, rat(30, 100), fx::ONE, Kata, 5),
                LayerSpec::skyline(4, rat(74, 100), rat(56, 100), 16, rat(14, 100), rat(40, 100), Window, 9),
            ];
            s.seam = SeamSpec { grain: SeamGrain::Bayer, band: fx::from_i32(16), inner: fx::from_i32(6), wander: 0, leak: fx::ONE, spire: Some(SpireSpec { back: 0, over: rat(80, 100), gain: rat(35, 10) }), rise: 0 };
            s.night = NightSpec { glow: Some(Some(0x3D2A4C)), stars: Some(rat(30, 100)), ..Default::default() };
            s.fore = Some(ForeSpec { pole: true, ..Default::default() });
            s.corner = Some(CornerSpec { wall: true, lamp: Some(Hue::Gold), ..Default::default() });
        }
        SceneId::Bamboo => {
            s.rows = true;
            s.tint = TintsSpec { grass: Some(Hue::Green), ..Default::default() };
            let mut f0 = LayerSpec::land(8, rat(86, 100), rat(4, 100), rat(30, 1_000), rat(55, 100), fx::HALF, Bopo, 6);
            f0.grass = true; f0.marks = &[Lantern, Torii];
            s.front = vec![f0];
            s.kb_ground = Some(GroundSpec::simple(GroundKind::Floor, rat(86, 100)));
            s.kb_first = true;
            s.sky = SkySpec {
                stars: rat(35, 100),
                fall: Some(FallSpec { glyphs: "ノヽく", dx: rat(-15, 10), dy: rat(17, 10), red: false, hues: &[] }),
                ..Default::default()
            };
            let mut st0 = LayerSpec::stems(8, 22, 2, rat(55, 100), fx::ONE, Bopo, 3);
            st0.hue = Some(Hue::Green);
            s.back = vec![
                st0,
                LayerSpec::stems(6, 13, 1, rat(30, 100), rat(56, 100), Stem, 7),
                LayerSpec::stems(4, 9, 1, rat(15, 100), rat(30, 100), Stem, 12),
            ];
            s.seam = SeamSpec { grain: SeamGrain::Cols, band: fx::from_i32(26), inner: fx::from_i32(12), wander: 0, leak: rat(40, 100), spire: None, rise: 0 };
            s.night = NightSpec { fireflies: 12, stars: Some(fx::HALF), ..Default::default() };
            s.fore = Some(ForeSpec { bamboo: true, ..Default::default() });
            s.corner = Some(CornerSpec { reeds: 4, tip: Some(Hue::Green), ..Default::default() });
        }
        SceneId::Snow => {
            s.rows = true;
            s.tint = TintsSpec { pine: Some(Hue::Green), ..Default::default() };
            let mut f0 = LayerSpec::land(8, rat(82, 100), rat(10, 100), rat(20, 1_000), fx::HALF, rat(8, 100), Snow, 14);
            f0.trees = Some(TreeKind::Pine); f0.sparse = rat(84, 100); f0.marks = &[Snowman, Hut];
            s.front = vec![f0];
            s.ground = Some(GroundSpec::simple(GroundKind::Snow, rat(80, 100)));
            s.sky = SkySpec {
                stars: fx::ONE,
                disc: Some(DiscSpec { x: rat(76, 100), y: rat(15, 100), r: rat(6, 100), sun: true, crescent: false, hue: None, earth: false }),
                fall: Some(FallSpec { glyphs: "・＊゜", dx: rat(-7, 10), dy: rat(23, 10), red: false, hues: &[] }),
                ..Default::default()
            };
            let mut b0 = LayerSpec::land(6, rat(80, 100), rat(56, 100), rat(19, 1_000), rat(20, 100), rat(60, 100), Rock, 17);
            b0.shape = LandShape::Peaks; b0.cap = rat(17, 100);
            let mut b1 = LayerSpec::land(4, rat(72, 100), rat(52, 100), rat(7, 1_000), rat(9, 100), rat(26, 100), Pinyin, 29);
            b1.shape = LandShape::Peaks; b1.edge = rat(60, 100); b1.haze = rat(24, 100); b1.cap = rat(8, 100);
            b1.hue = Some(Hue::Ice); b1.hue_share = rat(60, 100);
            s.back = vec![b0, b1];
            s.seam = SeamSpec { grain: SeamGrain::Noise, band: fx::from_i32(24), inner: fx::from_i32(10), wander: fx::from_i32(3), leak: rat(60, 100), spire: Some(SpireSpec { back: 0, over: rat(66, 100), gain: rat(33, 10) }), rise: 0 };
            s.night = NightSpec { aurora: true, stars: Some(fx::ONE), ..Default::default() };
            s.fore = Some(ForeSpec { snow: true, ..Default::default() });
            s.corner = Some(CornerSpec { snow: true, reeds: 2, ..Default::default() });
        }
        SceneId::Moon => {
            let mut f0 = LayerSpec::land(8, rat(86, 100), rat(5, 100), rat(12, 1_000), fx::HALF, rat(14, 100), Dust, 31);
            f0.marks = &[Flag];
            s.front = vec![f0];
            s.ground = Some(GroundSpec::simple(GroundKind::Snow, rat(70, 100)));
            s.sky = SkySpec {
                stars: rat(16, 10),
                disc: Some(DiscSpec { x: fx::HALF, y: rat(44, 100), r: rat(30, 100), sun: true, crescent: false, hue: Some(Hue::Gold), earth: false }),
                fall: Some(FallSpec { glyphs: "・˙", dx: rat(4, 10), dy: rat(-9, 10), red: false, hues: &[] }),
                ..Default::default()
            };
            s.seam = SeamSpec { grain: SeamGrain::Noise, band: fx::from_i32(30), inner: fx::from_i32(14), wander: 0, leak: fx::from_i32(2), spire: None, rise: fx::from_i32(10) };
            s.night = NightSpec { stars: Some(rat(16, 10)), ..Default::default() };
            s.fore = Some(ForeSpec { plumes: true, ..Default::default() });
            s.corner = Some(CornerSpec { reeds: 5, ..Default::default() });
        }
        SceneId::Fuji => {
            s.rows = true;
            s.tint = TintsSpec { water: Some(Hue::Blue), grass: Some(Hue::Green), ..Default::default() };
            let mut f0 = LayerSpec::land(8, rat(84, 100), rat(6, 100), rat(20, 1_000), fx::HALF, fx::HALF, Bopo, 61);
            f0.grass = true; f0.trees = Some(TreeKind::Sakura); f0.sparse = rat(86, 100); f0.marks = &[Torii, Lantern];
            s.front = vec![f0];
            let mut g = GroundSpec::simple(GroundKind::Sea, rat(62, 100));
            g.pool = Wave; g.reflect = 2;
            s.ground = Some(g);
            s.sky = SkySpec {
                clouds: rat(30, 100), floor: rat(30, 100), birds: 2,
                disc: Some(DiscSpec { x: rat(18, 100), y: rat(20, 100), r: rat(62, 1_000), sun: true, crescent: false, hue: None, earth: false }),
                fall: Some(FallSpec { glyphs: "。・゜", dx: rat(-13, 10), dy: rat(15, 10), red: true, hues: PINK_FALL }),
                ..Default::default()
            };
            let mut b0 = LayerSpec::land(6, rat(62, 100), rat(8, 100), rat(20, 1_000), rat(22, 100), fx::HALF, Hira, 63);
            b0.trees = Some(TreeKind::Sakura); b0.sparse = rat(80, 100); b0.marks = &[Pagoda]; b0.every = 130; b0.haze = rat(12, 100);
            let mut b1 = LayerSpec::land(4, rat(62, 100), rat(54, 100), 0, 0, rat(66, 100), Rock, 67);
            b1.shape = LandShape::Cone; b1.at = rat(60, 100); b1.spread = rat(155, 100); b1.cap = rat(32, 100);
            b1.hue = Some(Hue::Blue); b1.hue_share = rat(75, 100);
            s.back = vec![b0, b1];
            s.seam = SeamSpec { grain: SeamGrain::Bayer, band: fx::from_i32(24), inner: fx::from_i32(10), wander: fx::from_i32(6), leak: 0, spire: None, rise: 0 };
            s.night = NightSpec { stars: Some(rat(90, 100)), ..Default::default() };
            s.fore = Some(ForeSpec { bloom: Some(Hue::Pink), ..Default::default() });
            s.corner = Some(CornerSpec { reeds: 5, tip: Some(Hue::Green), ..Default::default() });
        }
        SceneId::HongKong => {
            s.rows = true;
            s.tint = TintsSpec { window: Some(Hue::Gold), signs: CITY_SIGNS, ..Default::default() };
            let mut f0 = LayerSpec::land(8, rat(82, 100), 0, 0, fx::HALF, rat(80, 100), Kata, 71);
            f0.shape = LandShape::Flat; f0.marks = &[Neon, NeonC, Tram, NeonM, Lamp, NeonC]; f0.every = 44;
            s.front = vec![f0];
            s.kb_ground = Some(GroundSpec::simple(GroundKind::Street, rat(82, 100)));
            s.sky = SkySpec {
                clouds: rat(16, 100), floor: rat(24, 100), birds: 2, stars: rat(30, 100),
                disc: Some(DiscSpec { x: rat(12, 100), y: rat(15, 100), r: rat(55, 1_000), sun: true, crescent: false, hue: None, earth: false }),
                ..Default::default()
            };
            let mut b0 = LayerSpec::land(6, rat(64, 100), 0, 0, rat(36, 100), rat(16, 100), Wave, 73);
            b0.shape = LandShape::Flat; b0.marks = &[Junk, Wheel, Ferry]; b0.every = 92; b0.hue = Some(Hue::Cyan); b0.hue_share = fx::HALF;
            let mut b1 = LayerSpec::skyline(6, rat(64, 100), rat(46, 100), 10, rat(20, 100), fx::ONE, Kata, 75);
            b1.signs = SignBank::HongKong; b1.landmarks = rat(30, 100);
            let b2 = LayerSpec::skyline(4, rat(61, 100), rat(46, 100), 9, rat(12, 100), rat(40, 100), Window, 77);
            let mut b3 = LayerSpec::land(4, rat(56, 100), rat(44, 100), rat(6, 1_000), rat(6, 100), rat(20, 100), Pinyin, 79);
            b3.edge = rat(60, 100); b3.haze = rat(30, 100);
            s.back = vec![b0, b1, b2, b3];
            s.seam = SeamSpec { grain: SeamGrain::Bayer, band: fx::from_i32(16), inner: fx::from_i32(6), wander: 0, leak: rat(60, 100), spire: Some(SpireSpec { back: 1, over: rat(80, 100), gain: rat(26, 10) }), rise: 0 };
            s.night = NightSpec { glow: Some(Some(0x43294A)), stars: Some(rat(20, 100)), ..Default::default() };
            s.fore = Some(ForeSpec { pole: true, ..Default::default() });
            s.corner = Some(CornerSpec { wall: true, lamp: Some(Hue::Magenta), ..Default::default() });
        }
        SceneId::Volcano => {
            s.rows = true;
            let mut g = GroundSpec::simple(GroundKind::Plain, rat(78, 100));
            g.mass = rat(60, 100); g.lava = true;
            s.ground = Some(g);
            s.sky = SkySpec { clouds: fx::HALF, floor: rat(42, 100), stars: rat(40, 100), plume: true, ..Default::default() };
            let mut b0 = LayerSpec::land(6, rat(78, 100), rat(14, 100), rat(20, 1_000), fx::HALF, rat(80, 100), Rock, 93);
            b0.haze = rat(20, 100); b0.marks = &[Hut];
            let mut b1 = LayerSpec::land(4, rat(78, 100), rat(60, 100), 0, 0, rat(60, 100), Rock, 95);
            b1.shape = LandShape::Cone; b1.at = rat(56, 100); b1.spread = rat(120, 100); b1.crater = true; b1.lava = true;
            s.back = vec![b0, b1];
            s.seam = SeamSpec { grain: SeamGrain::Noise, band: fx::from_i32(26), inner: fx::from_i32(12), wander: 0, leak: 0, spire: None, rise: 0 };
            s.night = NightSpec { crater: true, stars: Some(rat(70, 100)), ..Default::default() };
            s.fore = Some(ForeSpec { thin: true, bare: true, ..Default::default() });
            s.corner = Some(CornerSpec { rock: true, ember: Some(Hue::Orange), ..Default::default() });
        }
        SceneId::Desert => {
            s.rows = true;
            let mut f0 = LayerSpec::land(8, rat(86, 100), rat(10, 100), rat(14, 1_000), fx::HALF, rat(30, 100), Dust, 101);
            f0.shape = LandShape::Dunes; f0.crest = rat(82, 100); f0.marks = &[Cactus, Saguaro]; f0.every = 84;
            s.front = vec![f0];
            s.ground = Some(GroundSpec::simple(GroundKind::Sand, rat(80, 100)));
            s.sky = SkySpec {
                birds: 1, tumble: true,
                disc: Some(DiscSpec { x: rat(72, 100), y: rat(24, 100), r: rat(12, 100), sun: true, crescent: false, hue: None, earth: false }),
                ..Default::default()
            };
            let mut b0 = LayerSpec::land(6, rat(80, 100), rat(34, 100), rat(12, 1_000), rat(22, 100), rat(24, 100), Dust, 103);
            b0.shape = LandShape::Dunes; b0.crest = rat(84, 100);
            let mut b1 = LayerSpec::land(6, rat(72, 100), rat(46, 100), rat(6, 1_000), rat(10, 100), rat(56, 100), Rock, 105);
            b1.shape = LandShape::Mesa;
            let mut b2 = LayerSpec::land(4, rat(68, 100), rat(20, 100), rat(4, 1_000), rat(6, 100), rat(20, 100), Pinyin, 107);
            b2.shape = LandShape::Dunes; b2.edge = rat(60, 100);
            s.back = vec![b0, b1, b2];
            s.seam = SeamSpec { grain: SeamGrain::Rows, band: fx::from_i32(20), inner: fx::from_i32(8), wander: 0, leak: 0, spire: None, rise: 0 };
            s.night = NightSpec { milky: true, stars: Some(rat(11, 10)), ..Default::default() };
            s.fore = Some(ForeSpec { cactus: true, ..Default::default() });
            s.corner = Some(CornerSpec { rock: true, reeds: 3, tip: Some(Hue::Ochre), ..Default::default() });
        }
        SceneId::Maple => {
            s.rows = true;
            let mut f0 = LayerSpec::land(8, rat(86, 100), rat(5, 100), rat(30, 1_000), rat(55, 100), fx::HALF, Bopo, 111);
            f0.grass = true; f0.trees = Some(TreeKind::Maple); f0.sparse = rat(80, 100);
            f0.marks = &[Deer, Lantern, Deer, Torii]; f0.every = 96;
            s.front = vec![f0];
            let mut kg = GroundSpec::simple(GroundKind::Floor, rat(86, 100));
            kg.red = true;
            s.kb_ground = Some(kg);
            s.kb_first = true;
            s.sky = SkySpec {
                clouds: rat(20, 100), floor: rat(30, 100),
                disc: Some(DiscSpec { x: rat(84, 100), y: rat(20, 100), r: rat(6, 100), sun: true, crescent: false, hue: None, earth: false }),
                fall: Some(FallSpec { glyphs: "ヽノく、", dx: rat(-16, 10), dy: rat(13, 10), red: true, hues: MAPLE_FALL }),
                ..Default::default()
            };
            let mut b0 = LayerSpec::land(6, rat(80, 100), rat(20, 100), rat(20, 1_000), rat(30, 100), fx::HALF, Hira, 113);
            b0.trees = Some(TreeKind::Maple); b0.sparse = rat(66, 100); b0.haze = rat(30, 100);
            let mut b1 = LayerSpec::land(6, rat(70, 100), rat(34, 100), rat(12, 1_000), rat(16, 100), rat(36, 100), Hira, 115);
            b1.edge = rat(80, 100); b1.trees = Some(TreeKind::Maple); b1.sparse = rat(74, 100); b1.haze = rat(20, 100);
            let mut b2 = LayerSpec::land(4, rat(60, 100), rat(44, 100), rat(7, 1_000), rat(8, 100), rat(22, 100), Pinyin, 117);
            b2.edge = fx::HALF; b2.haze = rat(17, 100);
            s.back = vec![b0, b1, b2];
            s.seam = SeamSpec { grain: SeamGrain::Cols, band: fx::from_i32(24), inner: fx::from_i32(12), wander: 0, leak: 0, spire: None, rise: 0 };
            s.night = NightSpec { fireflies: 7, stars: Some(rat(60, 100)), ..Default::default() };
            s.fore = Some(ForeSpec { bloom: Some(Hue::Orange), ..Default::default() });
            s.corner = Some(CornerSpec { reeds: 4, tip: Some(Hue::Orange), ..Default::default() });
        }
        SceneId::Lunar | _ => {
            s.rows = true;
            s.suit = true;
            let mut f0 = LayerSpec::land(8, rat(87, 100), rat(7, 100), rat(10, 1_000), fx::HALF, rat(12, 100), Dust, 81);
            f0.shape = LandShape::Craters; f0.marks = &[Flag, Lander, Rover]; f0.every = 104;
            s.front = vec![f0];
            s.ground = Some(GroundSpec::simple(GroundKind::Regolith, rat(68, 100)));
            s.sky = SkySpec {
                stars: fx::from_i32(2),
                disc: Some(DiscSpec { x: rat(68, 100), y: rat(39, 100), r: rat(20, 100), sun: false, crescent: false, hue: None, earth: true }),
                ..Default::default()
            };
            let mut b0 = LayerSpec::land(6, rat(68, 100), rat(14, 100), rat(6, 1_000), rat(20, 100), rat(20, 100), Dust, 83);
            b0.shape = LandShape::Craters;
            let mut b1 = LayerSpec::land(4, rat(63, 100), rat(20, 100), rat(12, 1_000), rat(8, 100), rat(14, 100), Pinyin, 85);
            b1.edge = rat(60, 100);
            s.back = vec![b0, b1];
            s.seam = SeamSpec { grain: SeamGrain::Noise, band: fx::from_i32(30), inner: fx::from_i32(14), wander: 0, leak: fx::from_i32(2), spire: None, rise: 0 };
            s.night = NightSpec { glow: Some(None), stars: Some(rat(16, 10)), milky: true, ..Default::default() };
            s.fore = Some(ForeSpec { antenna: true, ..Default::default() });
            s.corner = Some(CornerSpec { rock: true, ..Default::default() });
        }
    }
    s
}

/// Build the full `BuiltScene` for either Web Hero (`is_web == true`) or Keyboard Strip (`is_web == false`).
/// For the 12 shipped keyboard scenes (`!is_web && id.is_shipped()`), the base scene is returned verbatim.
pub fn build_scene(id: SceneId, is_web: bool, cls: DeviceClass) -> BuiltScene {
    use StampId::*;
    let base_id = match id {
        SceneId::EstuaryScroll | SceneId::RiftValley | SceneId::DawnFerry | SceneId::DuskBridge | SceneId::DayPoster => SceneId::Sea,
        SceneId::RainWindow => SceneId::Street,
        SceneId::WinterPlatform => SceneId::Snow,
        SceneId::GlyphGalaxy | SceneId::NightPoster => SceneId::Moon,
        SceneId::FirstLine => SceneId::Hills,
        shipped => shipped,
    };
    let mut s = build_shipped_base(base_id);
    s.id = id;
    s.base_id = base_id;

    let water_edge = |s: &mut BuiltScene, marks: &'static [StampId]| {
        let f = &mut s.front[0];
        f.shape = LandShape::Flat;
        f.amp = 0;
        f.tone = rat(42, 100);
        f.grass = false;
        f.trees = None;
        f.marks = marks;
        s.sky.clouds = rat(16, 100);
        s.sky.birds = 2;
    };

    match id {
        SceneId::EstuaryScroll => {
            water_edge(&mut s, &[Mooring]);
            s.back[0].amp = rat(10, 100);
            s.back[0].freq = rat(38, 10_000);
            if let Some(d) = &mut s.sky.disc { d.r = rat(62, 1_000); }
            s.sky_art = Some(SkyArt::Scroll);
        }
        SceneId::RiftValley => {
            let valleys = [rat(63, 100), rat(47, 100), rat(42, 100)];
            let valleys2 = [rat(59, 100), rat(45, 100), rat(40, 100)];
            let idx = if is_web { cls as usize } else { 1 };
            let mut b0 = LayerSpec::land(6, rat(68, 100), rat(40, 100), 0, rat(26, 100), rat(39, 100), PoolId::Grass, 191);
            b0.shape = LandShape::Valley; b0.valley = valleys[idx]; b0.edge = rat(88, 100); b0.terraces = true;
            let mut b1 = LayerSpec::land(4, rat(57, 100), rat(59, 100), 0, rat(12, 100), rat(26, 100), PoolId::Pinyin, 197);
            b1.shape = LandShape::Valley; b1.valley = valleys2[idx]; b1.edge = rat(65, 100);
            let mut b2 = LayerSpec::land(4, rat(51, 100), rat(15, 100), rat(9, 1_000), rat(8, 100), rat(34, 100), PoolId::Pinyin, 199);
            b2.shape = LandShape::Peaks; b2.edge = rat(70, 100);
            s.back = vec![b0, b1, b2];
            s.front[0].grass = true; s.front[0].marks = &[TeaHouse]; s.front[0].tone = rat(34, 100);
            s.tint = TintsSpec { water: Some(Hue::Blue), grass: Some(Hue::Green), ..Default::default() };
            s.sky = SkySpec {
                clouds: rat(20, 100), floor: rat(40, 100), birds: 2,
                disc: Some(DiscSpec { x: rat(60, 100), y: rat(21, 100), r: rat(57, 1_000), sun: true, crescent: false, hue: None, earth: false }),
                ..Default::default()
            };
            s.sky_art = Some(SkyArt::Cable);
            s.art_front = true;
            if !is_web {
                s.rows = true;
                s.seam = SeamSpec { grain: SeamGrain::Bayer, band: fx::from_i32(24), inner: fx::from_i32(10), wander: fx::from_i32(5), leak: 0, spire: None, rise: 0 };
            }
        }
        SceneId::DawnFerry => {
            water_edge(&mut s, &[Mooring]);
            let g_top = s.ground.map_or(fx::HALF, |g| g.top);
            let mut boat = s.front[0].clone();
            boat.base = g_top; boat.amp = 0; boat.cell = 6; boat.seed = 202; boat.speed = rat(18, 100);
            boat.marks = &[MorningBoat]; boat.pool = PoolId::Wave; boat.tone = rat(18, 100); boat.haze = rat(25, 1_000);
            if !is_web { boat.every = 140; }
            s.back.insert(0, boat);
            s.back[1].amp = rat(12, 100);
            s.sky = SkySpec {
                clouds: rat(16, 100), floor: rat(40, 100), birds: 3,
                disc: Some(DiscSpec { x: rat(59, 100), y: rat(48, 100), r: rat(95, 1_000), sun: true, crescent: false, hue: None, earth: false }),
                ..Default::default()
            };
            s.sky_art = Some(SkyArt::Dawn);
        }
        SceneId::DuskBridge => {
            water_edge(&mut s, &[Mooring]);
            s.back[0].amp = rat(75, 1_000);
            s.back[0].freq = rat(4, 1_000);
            s.sky = SkySpec {
                clouds: rat(16, 100), floor: rat(40, 100), birds: 3,
                disc: Some(DiscSpec { x: rat(67, 100), y: rat(48, 100), r: rat(78, 1_000), sun: true, crescent: false, hue: None, earth: false }),
                ..Default::default()
            };
            s.sky_art = Some(SkyArt::Bridge);
        }
        SceneId::RainWindow => {
            s.front[0].marks = &[];
            s.front[0].pool = PoolId::Flat;
            s.front[0].base = rat(85, 100);
            s.front[0].tone = rat(42, 100);
            for l in &mut s.back {
                l.amp = mul(l.amp, rat(65, 100));
                l.bw *= 2;
                l.tone = l.tone.min(rat(65, 100));
            }
            s.tint = TintsSpec::default();
            let mut sill = GroundSpec::simple(GroundKind::Sill, rat(85, 100));
            sill.pool = PoolId::Flat;
            s.kb_ground = Some(sill);
            s.sky = SkySpec {
                clouds: rat(57, 100), floor: rat(46, 100),
                fall: Some(FallSpec { glyphs: "ノ丿ヽ", dx: rat(-38, 100), dy: rat(138, 100), red: false, hues: BLUE_FALL }),
                ..Default::default()
            };
            s.sky_art = Some(SkyArt::Window);
            s.art_front = true;
            s.box_prop = true;
            s.seam = SeamSpec { grain: SeamGrain::Cols, band: fx::from_i32(22), inner: fx::from_i32(10), wander: 0, leak: 0, spire: None, rise: 0 };
        }
        SceneId::WinterPlatform => {
            s.front[0].shape = LandShape::Flat;
            s.front[0].amp = 0;
            s.front[0].trees = None;
            s.front[0].marks = &[Shelter, Bench, Signal];
            if !is_web { s.front[0].every = 76; }
            s.front[0].tone = rat(12, 100);
            s.tint = TintsSpec::default();
            s.back[0].amp = mul(s.back[0].amp, rat(67, 100));
            s.back[1].amp = mul(s.back[1].amp, rat(77, 100));
            s.sky = SkySpec {
                stars: rat(57, 100),
                disc: s.sky.disc,
                fall: Some(FallSpec { glyphs: "・゜＊", dx: rat(-32, 100), dy: rat(84, 100), red: false, hues: ICE_FALL }),
                ..Default::default()
            };
            s.sky_art = Some(SkyArt::Snow);
        }
        SceneId::GlyphGalaxy => {
            s.front[0].amp = rat(11, 100);
            s.front[0].marks = &[Scope];
            if !is_web { s.front[0].every = 120; s.rows = true; }
            s.front[0].tone = rat(16, 100);
            s.sky = SkySpec { stars: rat(78, 100), ..Default::default() };
            s.sky_art = Some(SkyArt::Galaxy);
        }
        SceneId::DayPoster => {
            let f_base = s.front[0].base;
            if let Some(g) = &mut s.ground { g.top = f_base; }
            s.back[0].base = f_base - rat(25, 1_000);
            s.back[0].amp = rat(45, 1_000);
            s.poster = Some(PosterEdition::Day);
        }
        SceneId::NightPoster => {
            let f_base = s.front[0].base;
            if let Some(g) = &mut s.ground { g.top = f_base; }
            s.poster = Some(PosterEdition::Night);
        }
        SceneId::FirstLine => {
            let forks = match (is_web, cls) {
                (true, DeviceClass::Phone) => [rat(66, 392), fx::HALF, rat(326, 392)],
                (true, DeviceClass::Laptop) | (false, _) => [rat(26, 100), fx::HALF, rat(74, 100)],
                (true, DeviceClass::Large) => [rat(22, 100), rat(52, 100), rat(83, 100)],
            };
            s.ground = Some(GroundSpec {
                kind: GroundKind::Way,
                top: rat(74, 100),
                mass: rat(86, 100),
                pool: PoolId::Kata,
                reflect: 0,
                red: false,
                lava: false,
                fork_ends: forks,
            });
            s.sky = SkySpec {
                floor: rat(34, 100),
                disc: Some(DiscSpec { x: rat(42, 100), y: rat(20, 100), r: rat(85, 1_000), sun: true, crescent: false, hue: None, earth: false }),
                ..Default::default()
            };
            s.back[0].amp = rat(20, 100); s.back[0].marks = &[Gate];
            s.back[1].amp = rat(42, 100); s.back[1].freq = rat(30, 1_000); s.back[1].haze = rat(26, 100);
            s.back[2].shape = LandShape::Peaks; s.back[2].amp = rat(62, 100); s.back[2].freq = rat(20, 1_000);
            s.back[2].tone = rat(30, 100); s.back[2].edge = rat(70, 100); s.back[2].haze = rat(30, 100);
            s.guide = true;
        }
        _ => {}
    }

    if is_web {
        let dens = cls.density();
        let idx = cls as usize;
        let marks_table = web_marks_for(id);
        for l in s.front.iter_mut().chain(s.back.iter_mut()) {
            if l.kind == LayerKind::Land && l.tone < fx::ONE {
                l.tone = mul(l.tone, dens);
            }
            if l.sparse > 0 {
                l.sparse = (l.sparse + mul(fx::ONE - dens, rat(20, 100))).min(rat(98, 100));
            }
            if !l.marks.is_empty() {
                for &(st, xs) in marks_table {
                    if l.marks.contains(&st) {
                        l.pinned_marks.push(PinnedMark { stamp: st, x: rat(xs[idx], 100) });
                    }
                }
            }
        }
    } else if !id.is_shipped() {
        if matches!(id, SceneId::DayPoster | SceneId::NightPoster) {
            let marks_table = web_marks_for(id);
            for l in s.front.iter_mut().chain(s.back.iter_mut()) {
                for &(st, xs) in marks_table {
                    if l.marks.contains(&st) {
                        l.pinned_marks.push(PinnedMark { stamp: st, x: rat(xs[1], 100) });
                    }
                }
            }
        } else {
            for l in s.front.iter_mut().chain(s.back.iter_mut()) {
                if !l.marks.is_empty() && l.every == 0 {
                    l.every = 112;
                }
            }
        }
    }
    s
}

// ---- Journey rotation (k=0 Sea, 2400..3999 units, 8 units/char, expanded 19 places + shipped 12) ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum JourneyPool {
    /// All 19 journey places (12 shipped + 7 new landscape places; posters & onboarding fork excluded).
    Expanded = 0,
    /// Legacy 12 shipped keyboard places only.
    Shipped12 = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct JourneyLeg {
    pub number: u32,
    pub scene: SceneId,
    pub start: u64,
    pub end: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JourneyWalk {
    pub pool: JourneyPool,
    pub reached: u32,
    pub last: Option<SceneId>,
    pub start: u64,
    pub end: u64,
}

impl JourneyWalk {
    pub const UNITS_PER_CHAR: u64 = 8;
    pub const MAX_PLACES: u32 = 1 << 22;

    pub const fn new(pool: JourneyPool) -> Self {
        Self { pool, reached: 0, last: None, start: 0, end: 0 }
    }

    #[inline]
    pub const fn distance_for_chars(chars: u64) -> u64 {
        chars.saturating_mul(Self::UNITS_PER_CHAR)
    }

    pub fn current(&self) -> Option<JourneyLeg> {
        self.last.map(|scene| JourneyLeg {
            number: self.reached - 1,
            scene,
            start: self.start,
            end: self.end,
        })
    }

    pub fn leg_length(k: u32) -> u64 {
        2400 + (trunc_i32(h2(k as i32, 777) * 1600).max(0) as u64)
    }

    pub fn scene_at_step(pool: JourneyPool, k: u32, before: Option<SceneId>) -> SceneId {
        if k == 0 {
            return SceneId::Sea;
        }
        let candidates: &[SceneId] = match pool {
            JourneyPool::Shipped12 => &SceneId::ALL[..SHIPPED_SCENE_COUNT],
            JourneyPool::Expanded => &[
                SceneId::Hills, SceneId::Sea, SceneId::Street, SceneId::Bamboo, SceneId::Snow, SceneId::Moon,
                SceneId::Fuji, SceneId::HongKong, SceneId::Volcano, SceneId::Desert, SceneId::Maple, SceneId::Lunar,
                SceneId::EstuaryScroll, SceneId::RiftValley, SceneId::DawnFerry, SceneId::DuskBridge,
                SceneId::RainWindow, SceneId::WinterPlatform, SceneId::GlyphGalaxy,
            ],
        };
        let prev_rare = before.is_some_and(|b| b.rarity() > 0);
        if k > 1 && !prev_rare {
            let u = h2(k as i32, 4242);
            let mut lo: Fx = 0;
            for &s in candidates {
                let r = s.rarity();
                if r > 0 {
                    if u >= lo && u < lo + r {
                        return s;
                    }
                    lo += r;
                }
            }
        }
        let mut common = [SceneId::Sea; SCENE_COUNT];
        let mut n_common = 0usize;
        let mut skip_idx: Option<usize> = None;
        for &s in candidates {
            if s.rarity() == 0 {
                if Some(s) == before {
                    skip_idx = Some(n_common);
                }
                common[n_common] = s;
                n_common += 1;
            }
        }
        let count = n_common - usize::from(skip_idx.is_some());
        let mut i = trunc_i32(h2(k as i32, 99) * (count as i64)).clamp(0, (count - 1) as i32) as usize;
        if let Some(sk) = skip_idx {
            if i >= sk {
                i += 1;
            }
        }
        common[i]
    }

    pub fn walk_to(&mut self, distance: u64) {
        while self.reached < Self::MAX_PLACES && self.end <= distance {
            let s = Self::scene_at_step(self.pool, self.reached, self.last);
            let next_end = self.end.saturating_add(Self::leg_length(self.reached));
            self.start = self.end;
            self.end = next_end;
            self.last = Some(s);
            self.reached += 1;
            if next_end == u64::MAX {
                break;
            }
        }
    }

    pub fn leg_at(pool: JourneyPool, distance: u64) -> JourneyLeg {
        let mut w = Self::new(pool);
        w.walk_to(distance);
        w.current().unwrap()
    }
}
