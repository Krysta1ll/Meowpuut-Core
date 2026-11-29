//! The twelve places and how each is built (Kotlin `GlyphScenes`).
//!
//! A place is layers of land, far to near; each layer's `cell` is the size of
//! its type in points (far layers small and pale, near ones large and dark).
//! Heights (`base`, `amp`) are parts of the picture; the keyboard frames them
//! (see [`crate::scape::Scape::wear`]).

/// How a layer of the land is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerKind {
    Land,
    Skyline,
    Stems,
}

/// `Cone`: one mountain, alone and far off. `Dunes`: long backs and short faces.
/// `Mesa`: table rock. `Craters`: bowls with a raised lip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LandShape {
    Hills,
    Peaks,
    Island,
    Flat,
    Cone,
    Dunes,
    Mesa,
    Craters,
}

/// `Sakura` and `Maple` are all colour: a crown of petals, or of leaves in three reds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeKind {
    Round,
    Pine,
    Sakura,
    Maple,
}

/// One layer of the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerSpec {
    pub kind: LayerKind,
    pub cell: i32,
    pub pool: &'static str,
    pub seed: i32,
    pub speed: f64,
    pub tone: f64,
    pub base: f64,
    pub amp: f64,
    pub freq: f64,
    pub edge: f64,
    pub shape: LandShape,
    pub trees: Option<TreeKind>,
    pub sparse: f64,
    pub grass: bool,
    pub haze: f64,
    pub marks: Option<&'static [&'static str]>,
    pub cap: f64,
    pub bw: i32,
    pub stride: i32,
    pub w: i32,
    /// `Cone`: where the mountain stands (a part of the width) and how wide its feet are.
    pub at: f64,
    pub spread: f64,
    /// `Cone`: it has a mouth; it runs.
    pub crater: bool,
    pub lava: bool,
    /// `Dunes`: how far along a dune its crest is.
    pub crest: f64,
    /// Something stands on the road every this many blocks, not now and then.
    pub every: i32,
    /// A skyline's own signs, down the sides of its dark fronts.
    pub signs: Option<&'static [&'static str]>,
    /// The share of a skyline's towers that are landmarks.
    pub landmarks: f64,
    /// The place's own ink (see [`HUES`]) that some of this layer's type is set in, and how much of it.
    pub hue: Option<&'static str>,
    pub hue_share: f64,
    /// On a phone, no stamp stands within `avoid` (a part of the width) of `avoid_at`.
    pub avoid_at: f64,
    pub avoid: f64,
}

impl LayerSpec {
    /// The defaults of every field but the six every layer names.
    pub const DEFAULT: LayerSpec = LayerSpec {
        kind: LayerKind::Land,
        cell: 6,
        pool: "dust",
        seed: 0,
        speed: 0.0,
        tone: 0.0,
        base: 0.0,
        amp: 0.0,
        freq: 0.0,
        edge: 1.0,
        shape: LandShape::Hills,
        trees: None,
        sparse: 0.0,
        grass: false,
        haze: 0.0,
        marks: None,
        cap: 0.0,
        bw: 0,
        stride: 0,
        w: 0,
        at: 0.0,
        spread: 0.0,
        crater: false,
        lava: false,
        crest: 0.0,
        every: 0,
        signs: None,
        landmarks: 0.0,
        hue: None,
        hue_share: 0.0,
        avoid_at: -1.0,
        avoid: 0.0,
    };
}

/// The sky's own layer: fine dust that drifts.
pub const SKY_LAYER: LayerSpec = LayerSpec { kind: LayerKind::Land, cell: 6, pool: "dust", seed: 0, speed: 0.05, tone: 0.0, ..LayerSpec::DEFAULT };

/// A sun, a moon or the Earth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiscSpec {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    pub sun: bool,
    pub crescent: bool,
    pub hue: Option<&'static str>,
    pub earth: bool,
}

const DISC: DiscSpec = DiscSpec { x: 0.0, y: 0.0, r: 0.0, sun: false, crescent: false, hue: None, earth: false };

/// What falls: `red` in the vermilion, `hue` in one ink of the place, or `hues`
/// in several (an empty name is the vermilion).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FallSpec {
    pub glyphs: &'static str,
    pub dx: f64,
    pub dy: f64,
    pub red: bool,
    pub hue: Option<&'static str>,
    pub hues: Option<&'static [&'static str]>,
}

const FALL: FallSpec = FallSpec { glyphs: "", dx: 0.0, dy: 0.0, red: false, hue: None, hues: None };

/// The sky of a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkySpec {
    pub floor: f64,
    pub clouds: f64,
    pub stars: f64,
    pub birds: i32,
    pub fall: Option<FallSpec>,
    pub disc: Option<DiscSpec>,
    /// The place has a mountain that breathes out smoke (and throws stones).
    pub plume: bool,
    /// Tumbleweed rolls along the ridge.
    pub tumble: bool,
}

const SKY: SkySpec = SkySpec { floor: 0.0, clouds: 0.0, stars: 0.0, birds: 0, fall: None, disc: None, plume: false, tumble: false };

/// The kinds of ground in front of the land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroundKind {
    Plain,
    Sea,
    Street,
    Floor,
    Snow,
    Regolith,
    Sand,
}

/// `lava`: the field has a river of fire; `reflect`: the sea has the mountain of
/// that layer (1-based, in back) upside down in it; `red`: what has fallen is the trees' colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundSpec {
    pub kind: GroundKind,
    pub top: f64,
    pub mass: f64,
    pub pool: &'static str,
    pub lava: bool,
    pub reflect: i32,
    pub red: bool,
}

const GROUND: GroundSpec = GroundSpec { kind: GroundKind::Plain, top: 0.0, mass: 0.0, pool: "wave", lava: false, reflect: 0, red: false };

/// How the keyboard frames a place. `Wide`: the picture as a picture of its own
/// (the app's home and statistics): heights are parts of the picture. `Poster`:
/// a still with the ridge where it is asked for ([`crate::theme::Poster`], the
/// prototype's `poster` option: the candidate strip).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Framing {
    Rows,
    Skyline,
    Wide,
    Poster,
}

/// One place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneSpec {
    pub name: &'static str,
    /// How the keyboard frames this place; `None` is the skyline framing.
    pub kb: Option<Framing>,
    pub front: &'static [LayerSpec],
    pub back: &'static [LayerSpec],
    /// The index, in front followed by back, of the layer the cats walk on.
    pub walk: usize,
    pub ground: Option<GroundSpec>,
    pub kb_ground: Option<GroundSpec>,
    pub kb_first: bool,
    pub sky: SkySpec,
    /// How rare the place is, as a share of the places (0 for the common ones).
    pub rare: f64,
    /// The place's own inks, by what they are used on ("grass", "leaf", "river", "water", "window", "pine"; "signs" takes several).
    pub tint: &'static [(&'static str, &'static [&'static str])],
    /// The cats wear suits here.
    pub suit: bool,
    /// How tall the land stands above the cats' ridge, as a part of the prototype's (a phone's sky is shorter).
    pub fit: f64,
    /// How large the sun, moon or Earth is, as a part of the prototype's, where the sky is too short to hold it whole.
    pub disc_fit: f64,
    /// Where the sun, moon or Earth stands on a phone (a part of the width), when the bar's own type would be over it.
    pub disc_kb_x: f64,
    /// Whether the place is offered at all.
    pub enabled: bool,
}

const SCENE: SceneSpec = SceneSpec {
    name: "",
    kb: None,
    front: &[],
    back: &[],
    walk: 0,
    ground: None,
    kb_ground: None,
    kb_first: false,
    sky: SKY,
    rare: 0.0,
    tint: &[],
    suit: false,
    fit: 1.0,
    disc_fit: 1.0,
    disc_kb_x: 0.0,
    enabled: true,
};

impl SceneSpec {
    /// The first ink the place has for `key`, if any.
    #[must_use]
    pub fn tint_of(&self, key: &str) -> Option<&'static [&'static str]> {
        self.tint.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
    }
}

/// Things the road passes now and then. `X` is solid; `R` is solid vermilion; `o`
/// is a window or a lamp: paper by day, lit at night. `G Y B P O C M` are the
/// place's own inks (green, gold, blue, pink, orange, cyan, magenta).
pub const STAMPS: &[(&str, &[&str])] = &[
    ("torii", &["RRRRRRRRRRR", ".RRRRRRRRR.", "..R.....R..", ".RRRRRRRRR.", "..R.....R..", "..R.....R..", "..R.....R..", "..R.....R..", "..R.....R.."]),
    ("hut", &["....X....", "...XXX...", "..XXXXX..", ".XXXXXXX.", "XXXXXXXXX", ".XoXXXoX.", ".XXXXXXX.", ".XXXoXXX.", ".XXXoXXX."]),
    ("light", &["..X..", ".ooo.", ".XXX.", "..X..", ".XXX.", "..X..", ".XXX.", "..X..", ".XXX.", "XXXXX"]),
    ("lamp", &[".o.", "XXX", ".X.", ".X.", ".X.", ".X.", ".X.", ".X."]),
    ("lantern", &["..X..", ".XXX.", "XXXXX", ".XoX.", ".XXX.", "..X..", "..X..", ".XXX."]),
    ("snowman", &[".XXX.", "X...X", "X.X.X", ".XXX.", "X...X", "X...X", "X...X", ".XXX."]),
    ("flag", &["X....", "XRR..", "XRRRR", "XRR..", "X....", "X....", "X....", "X...."]),
    ("pagoda", &[".....X.....", ".....X.....", "...XXXXX...", "....XXX....", "..XXXXXXX..", "....XoX....", ".XXXXXXXXX.", "....XXX....", "XXXXXXXXXXX", "...XXoXX...", "XXXXXXXXXXX", "...XXXXX...", "...XoXoX...", "...XXXXX...", "..XXXXXXX.."]),
    ("junk", &["....R......", "...RR..R...", "..RRR.RR...", ".RRRR.RRR..", ".RRRR.RRR..", "....X..X...", "XXXXXXXXXXX", ".XXXXXXXXX.", "..XXXXXXX.."]),
    ("ferry", &["...XXXXX...", "..XoXoXoX..", ".XXXXXXXXX.", "XXXXXXXXXXX", ".XXXXXXXXX."]),
    ("tram", &["......X....", ".....X.....", ".XXXXXXXXX.", ".XooXooXoX.", ".XXXXXXXXX.", ".XooXooXoX.", ".XXXXXXXXX.", ".XRRRRRRRX.", ".XXXXXXXXX.", "..XX...XX.."]),
    ("neon", &["XXXXXX.", "X.RRRR.", "X.RooR.", "X.RRRR.", "X.RooR.", "X.RRRR.", "X.RooR.", "X.RRRR.", "X......", "X......", "X......"]),
    ("neonM", &["XXXXXX.", "X.MMMM.", "X.MooM.", "X.MMMM.", "X.MooM.", "X.MMMM.", "X......", "X......", "X......", "X......", "X......"]),
    ("neonC", &[".XXXXXX", ".CCCC.X", ".CooC.X", ".CCCC.X", ".CooC.X", ".CCCC.X", ".CooC.X", ".CCCC.X", "......X", "......X", "......X"]),
    ("cactus", &["...G...", "...G...", "G..G...", "G..G..G", "GGGG..G", "...GGGG", "...G...", "...G...", "...G..."]),
    ("lander", &["...XXX...", "..XoXoX..", "..XXXXX..", ".XXXXXXX.", ".XYYYYYX.", ".XYYYYYX.", "X..X.X..X", "X.......X"]),
    ("rover", &["....X....", "..XXXXX..", "XXXXXXXXX", ".X.X.X.X."]),
    ("wheel", &["...XXXXX...", "..X..X..X..", ".X...X...X.", "X.X..X..X.X", "X..X.X.X..X", "XXXXXXXXXXX", "X..X.X.X..X", "X.X..X..X.X", ".X...X...X.", "..X..X..X..", "...XXXXX...", "....X.X....", "...X...X...", "..XXXXXXX.."]),
    ("deer", &["......X.X.X", ".......XXX.", ".......XX..", "......XXXX.", "oXXXXXXX...", "XXXXXXXX...", ".XXXXXXX...", ".X.X..X.X..", ".X.X..X.X.."]),
    ("saguaro", &["...P...", "...G...", "G..G...", "G..G..G", "G..G..G", "GGGGGGG", "...G...", "...G...", "...G...", "...G..."]),
];

/// The picture of a stamp, by name.
#[must_use]
pub fn stamp(name: &str) -> Option<&'static [&'static str]> {
    STAMPS.iter().find(|(n, _)| *n == name).map(|(_, rows)| *rows)
}

/// The inks a place may have besides the ink and the vermilion, as ARGB: by day, by night.
pub const HUES: &[(&str, u32, u32)] = &[
    ("green", 0xFF4E_8B57, 0xFF7C_C08A),
    ("blue", 0xFF2F_6DA8, 0xFF6F_A9E6),
    ("pink", 0xFFDE_7C95, 0xFFF2_9DB3),
    ("gold", 0xFFD2_9A22, 0xFFF3_C64E),
    ("orange", 0xFFDD_7A2B, 0xFFF3_9A4A),
    ("ice", 0xFF6F_A6CF, 0xFFA6_D1F0),
    ("cyan", 0xFF1F_97A3, 0xFF55_CAD6),
    ("magenta", 0xFFC6_427C, 0xFFEE_74AC),
    ("ochre", 0xFFB9_8236, 0xFFD9_A65A),
];

/// The ink of this name by day or by night, or `None`.
#[must_use]
pub fn hue(name: &str, dark: bool) -> Option<u32> {
    HUES.iter().find(|(n, _, _)| *n == name).map(|&(_, day, night)| if dark { night } else { day })
}

/// Hong Kong's signs: tea restaurants, ice rooms, mahjong, pharmacies.
pub const HK: &[&str] = &["茶餐廳", "冰室", "麻雀", "藥房", "酒家", "雲吞麵", "粥麵", "喵喵"];

/// Signs down the sides of the town's dark fronts.
pub const SIGNS: &[&str] = &["ラーメン", "カラオケ", "ホテル", "スシ", "ネコ", "ニャー", "喵喵"];

const L: LayerSpec = LayerSpec::DEFAULT;

/// The places, in the prototype's order. The order is part of the journey (see [`crate::journey`]).
pub static ALL: [SceneSpec; 12] = [
    SceneSpec {
        name: "山野",
        kb: Some(Framing::Rows),
        walk: 0,
        tint: &[("grass", &["green"]), ("leaf", &["green"]), ("river", &["blue"])],
        ground: Some(GroundSpec { kind: GroundKind::Plain, top: 0.74, mass: 0.7, pool: "kata", ..GROUND }),
        sky: SkySpec { floor: 0.34, clouds: 0.5, birds: 3, disc: Some(DiscSpec { x: 0.8, y: 0.2, r: 0.085, sun: true, ..DISC }), ..SKY },
        back: &[
            LayerSpec { kind: LayerKind::Land, cell: 6, pool: "bopo", seed: 3, speed: 0.5, tone: 0.64, base: 0.74, amp: 0.26, freq: 0.026, edge: 1.0, trees: Some(TreeKind::Round), sparse: 0.88, grass: true, haze: 0.3, marks: Some(&["hut", "torii"]), ..L },
            LayerSpec { kind: LayerKind::Land, cell: 6, pool: "hira", seed: 11, speed: 0.24, tone: 0.44, base: 0.64, amp: 0.36, freq: 0.015, edge: 0.8, haze: 0.2, trees: Some(TreeKind::Round), sparse: 0.93, ..L },
            LayerSpec { kind: LayerKind::Land, cell: 4, pool: "pinyin", seed: 23, speed: 0.1, tone: 0.24, base: 0.56, amp: 0.46, freq: 0.008, edge: 0.5, haze: 0.17, ..L },
        ],
        ..SCENE
    },
    SceneSpec {
        name: "海",
        walk: 0,
        tint: &[("water", &["blue"])],
        front: &[LayerSpec { kind: LayerKind::Land, cell: 8, pool: "bopo", seed: 4, speed: 0.5, tone: 0.4, base: 0.84, amp: 0.09, freq: 0.022, edge: 1.0, grass: true, marks: Some(&["light", "torii"]), ..L }],
        ground: Some(GroundSpec { kind: GroundKind::Sea, top: 0.5, pool: "wave", ..GROUND }),
        sky: SkySpec { floor: 0.4, clouds: 0.38, birds: 4, disc: Some(DiscSpec { x: 0.62, y: 0.5, r: 0.12, sun: true, ..DISC }), ..SKY },
        back: &[LayerSpec { kind: LayerKind::Land, cell: 4, pool: "pinyin", seed: 8, speed: 0.07, tone: 0.34, base: 0.5, amp: 0.2, freq: 0.006, edge: 0.7, shape: LandShape::Island, ..L }],
        ..SCENE
    },
    SceneSpec {
        name: "街",
        kb: Some(Framing::Rows),
        walk: 0,
        tint: &[("window", &["gold"]), ("signs", &["magenta", "cyan", "gold"])],
        front: &[LayerSpec { kind: LayerKind::Land, cell: 8, pool: "kata", seed: 2, speed: 0.5, tone: 0.8, base: 0.8, amp: 0.0, freq: 0.0, edge: 1.0, shape: LandShape::Flat, marks: Some(&["lamp"]), ..L }],
        ground: None,
        kb_ground: Some(GroundSpec { kind: GroundKind::Street, ..GROUND }),
        sky: SkySpec { floor: 0.3, clouds: 0.12, stars: 0.5, disc: Some(DiscSpec { x: 0.18, y: 0.17, r: 0.07, crescent: true, ..DISC }), ..SKY },
        back: &[
            LayerSpec { kind: LayerKind::Skyline, cell: 6, pool: "kata", seed: 5, speed: 0.3, tone: 1.0, base: 0.8, amp: 0.5, bw: 18, ..L },
            LayerSpec { kind: LayerKind::Skyline, cell: 4, pool: "window", seed: 9, speed: 0.14, tone: 0.4, base: 0.74, amp: 0.56, bw: 16, ..L },
        ],
        ..SCENE
    },
    SceneSpec {
        name: "竹林",
        kb: Some(Framing::Rows),
        walk: 0,
        tint: &[("grass", &["green"])],
        front: &[LayerSpec { kind: LayerKind::Land, cell: 8, pool: "bopo", seed: 6, speed: 0.55, tone: 0.5, base: 0.86, amp: 0.04, freq: 0.03, edge: 1.0, grass: true, marks: Some(&["lantern", "torii"]), ..L }],
        ground: None,
        kb_ground: Some(GroundSpec { kind: GroundKind::Floor, ..GROUND }),
        kb_first: true,
        sky: SkySpec { stars: 0.35, fall: Some(FallSpec { glyphs: "ノヽく", dx: -1.5, dy: 1.7, ..FALL }), ..SKY },
        back: &[
            LayerSpec { kind: LayerKind::Stems, cell: 8, pool: "bopo", seed: 3, speed: 0.55, tone: 1.0, stride: 22, w: 2, hue: Some("green"), ..L },
            LayerSpec { kind: LayerKind::Stems, cell: 6, pool: "stem", seed: 7, speed: 0.3, tone: 0.56, stride: 13, w: 1, ..L },
            LayerSpec { kind: LayerKind::Stems, cell: 4, pool: "stem", seed: 12, speed: 0.15, tone: 0.3, stride: 9, w: 1, ..L },
        ],
        ..SCENE
    },
    SceneSpec {
        name: "雪山",
        kb: Some(Framing::Rows),
        walk: 0,
        tint: &[("pine", &["green"])],
        front: &[LayerSpec { kind: LayerKind::Land, cell: 8, pool: "snow", seed: 14, speed: 0.5, tone: 0.08, base: 0.82, amp: 0.1, freq: 0.02, edge: 1.0, trees: Some(TreeKind::Pine), sparse: 0.84, marks: Some(&["snowman", "hut"]), ..L }],
        ground: Some(GroundSpec { kind: GroundKind::Snow, top: 0.8, ..GROUND }),
        sky: SkySpec { stars: 1.0, fall: Some(FallSpec { glyphs: "・＊゜", dx: -0.7, dy: 2.3, ..FALL }), disc: Some(DiscSpec { x: 0.76, y: 0.15, r: 0.06, sun: true, ..DISC }), ..SKY },
        back: &[
            LayerSpec { kind: LayerKind::Land, cell: 6, pool: "rock", seed: 17, speed: 0.2, tone: 0.6, base: 0.8, amp: 0.56, freq: 0.019, edge: 1.0, shape: LandShape::Peaks, cap: 0.17, ..L },
            LayerSpec { kind: LayerKind::Land, cell: 4, pool: "pinyin", seed: 29, speed: 0.09, tone: 0.26, base: 0.72, amp: 0.52, freq: 0.007, edge: 0.6, shape: LandShape::Peaks, haze: 0.24, cap: 0.08, hue: Some("ice"), hue_share: 0.6, ..L },
        ],
        ..SCENE
    },
    SceneSpec {
        name: "月",
        rare: 0.1,
        walk: 0,
        front: &[LayerSpec { kind: LayerKind::Land, cell: 8, pool: "dust", seed: 31, speed: 0.5, tone: 0.14, base: 0.86, amp: 0.05, freq: 0.012, edge: 1.0, marks: Some(&["flag"]), ..L }],
        ground: Some(GroundSpec { kind: GroundKind::Snow, top: 0.7, ..GROUND }),
        sky: SkySpec { stars: 1.6, fall: Some(FallSpec { glyphs: "・˙", dx: 0.4, dy: -0.9, ..FALL }), disc: Some(DiscSpec { x: 0.5, y: 0.44, r: 0.3, sun: true, hue: Some("gold"), ..DISC }), ..SKY },
        back: &[],
        ..SCENE
    },
    // 富士: the one mountain, snow on it, upside down in the lake; blossom on the near shore, and it is falling
    SceneSpec {
        name: "富士",
        kb: Some(Framing::Rows),
        walk: 0,
        fit: 0.88,
        tint: &[("water", &["blue"]), ("grass", &["green"])],
        front: &[LayerSpec { kind: LayerKind::Land, cell: 8, pool: "bopo", seed: 61, speed: 0.5, tone: 0.5, base: 0.84, amp: 0.06, freq: 0.02, edge: 1.0, grass: true, trees: Some(TreeKind::Sakura), sparse: 0.86, marks: Some(&["torii", "lantern"]), ..L }],
        ground: Some(GroundSpec { kind: GroundKind::Sea, top: 0.62, pool: "wave", reflect: 2, ..GROUND }),
        sky: SkySpec {
            floor: 0.3,
            clouds: 0.3,
            birds: 2,
            fall: Some(FallSpec { glyphs: "。・゜", dx: -1.3, dy: 1.5, red: true, hue: Some("pink"), ..FALL }),
            disc: Some(DiscSpec { x: 0.18, y: 0.2, r: 0.062, sun: true, ..DISC }),
            ..SKY
        },
        back: &[
            LayerSpec { kind: LayerKind::Land, cell: 6, pool: "hira", seed: 63, speed: 0.22, tone: 0.5, base: 0.62, amp: 0.08, freq: 0.02, edge: 1.0, trees: Some(TreeKind::Sakura), sparse: 0.8, marks: Some(&["pagoda"]), every: 130, haze: 0.12, avoid_at: 0.6, avoid: 0.3, ..L },
            LayerSpec { kind: LayerKind::Land, cell: 4, pool: "rock", seed: 67, speed: 0.0, tone: 0.66, base: 0.62, amp: 0.54, edge: 1.0, shape: LandShape::Cone, at: 0.6, spread: 1.55, cap: 0.32, hue: Some("blue"), hue_share: 0.75, ..L },
        ],
        ..SCENE
    },
    // 香港: the Peak, the towers under it, the harbour and what crosses it; the cats are on the far shore, among the signs
    SceneSpec {
        name: "香港",
        kb: Some(Framing::Rows),
        walk: 0,
        fit: 0.85,
        tint: &[("window", &["gold"]), ("signs", &["magenta", "cyan", "gold"])],
        front: &[LayerSpec { kind: LayerKind::Land, cell: 8, pool: "kata", seed: 71, speed: 0.5, tone: 0.8, base: 0.82, amp: 0.0, freq: 0.0, edge: 1.0, shape: LandShape::Flat, marks: Some(&["neon", "neonC", "tram", "neonM", "lamp", "neonC"]), every: 44, ..L }],
        ground: None,
        kb_ground: Some(GroundSpec { kind: GroundKind::Street, ..GROUND }),
        sky: SkySpec { floor: 0.24, clouds: 0.16, birds: 2, stars: 0.3, disc: Some(DiscSpec { x: 0.12, y: 0.15, r: 0.055, sun: true, ..DISC }), ..SKY },
        back: &[
            LayerSpec { kind: LayerKind::Land, cell: 6, pool: "wave", seed: 73, speed: 0.36, tone: 0.16, base: 0.64, amp: 0.0, freq: 0.0, edge: 1.0, shape: LandShape::Flat, marks: Some(&["junk", "wheel", "ferry"]), every: 92, hue: Some("cyan"), hue_share: 0.5, ..L },
            LayerSpec { kind: LayerKind::Skyline, cell: 6, pool: "kata", seed: 75, speed: 0.2, tone: 1.0, base: 0.64, amp: 0.46, bw: 10, signs: Some(HK), landmarks: 0.3, ..L },
            LayerSpec { kind: LayerKind::Skyline, cell: 4, pool: "window", seed: 77, speed: 0.12, tone: 0.4, base: 0.61, amp: 0.46, bw: 9, ..L },
            LayerSpec { kind: LayerKind::Land, cell: 4, pool: "pinyin", seed: 79, speed: 0.06, tone: 0.2, base: 0.56, amp: 0.44, freq: 0.006, edge: 0.6, haze: 0.3, ..L },
        ],
        ..SCENE
    },
    // 火山: it is awake. What runs down it is the only colour, and it reaches the feet
    SceneSpec {
        name: "火山",
        kb: Some(Framing::Rows),
        walk: 0,
        fit: 0.9,
        ground: Some(GroundSpec { kind: GroundKind::Plain, top: 0.78, mass: 0.6, pool: "kata", lava: true, ..GROUND }),
        sky: SkySpec { floor: 0.42, clouds: 0.5, stars: 0.4, plume: true, ..SKY },
        back: &[
            LayerSpec { kind: LayerKind::Land, cell: 6, pool: "rock", seed: 93, speed: 0.5, tone: 0.8, base: 0.78, amp: 0.14, freq: 0.02, edge: 1.0, haze: 0.2, marks: Some(&["hut"]), ..L },
            LayerSpec { kind: LayerKind::Land, cell: 4, pool: "rock", seed: 95, speed: 0.0, tone: 0.6, base: 0.78, amp: 0.6, edge: 1.0, shape: LandShape::Cone, at: 0.56, spread: 1.2, crater: true, lava: true, ..L },
        ],
        ..SCENE
    },
    // 沙漠: dunes with one side in the light, table rock far off, a sun too large
    SceneSpec {
        name: "沙漠",
        kb: Some(Framing::Rows),
        walk: 0,
        fit: 0.8,
        disc_fit: 0.8,
        front: &[LayerSpec { kind: LayerKind::Land, cell: 8, pool: "dust", seed: 101, speed: 0.5, tone: 0.3, base: 0.86, amp: 0.1, freq: 0.014, edge: 1.0, shape: LandShape::Dunes, crest: 0.82, marks: Some(&["cactus", "saguaro"]), every: 84, ..L }],
        ground: Some(GroundSpec { kind: GroundKind::Sand, top: 0.8, ..GROUND }),
        sky: SkySpec { birds: 1, tumble: true, disc: Some(DiscSpec { x: 0.72, y: 0.24, r: 0.12, sun: true, ..DISC }), ..SKY },
        back: &[
            LayerSpec { kind: LayerKind::Land, cell: 6, pool: "dust", seed: 103, speed: 0.22, tone: 0.24, base: 0.8, amp: 0.34, freq: 0.012, edge: 1.0, shape: LandShape::Dunes, crest: 0.84, ..L },
            LayerSpec { kind: LayerKind::Land, cell: 6, pool: "rock", seed: 105, speed: 0.1, tone: 0.56, base: 0.72, amp: 0.46, freq: 0.006, edge: 1.0, shape: LandShape::Mesa, ..L },
            LayerSpec { kind: LayerKind::Land, cell: 4, pool: "pinyin", seed: 107, speed: 0.06, tone: 0.2, base: 0.68, amp: 0.2, freq: 0.004, edge: 0.6, shape: LandShape::Dunes, ..L },
        ],
        ..SCENE
    },
    // 紅葉: every tree is the one colour, and so is what is coming down
    SceneSpec {
        name: "紅葉",
        kb: Some(Framing::Rows),
        walk: 0,
        fit: 0.9,
        front: &[LayerSpec { kind: LayerKind::Land, cell: 8, pool: "bopo", seed: 111, speed: 0.55, tone: 0.5, base: 0.86, amp: 0.05, freq: 0.03, edge: 1.0, grass: true, trees: Some(TreeKind::Maple), sparse: 0.8, marks: Some(&["deer", "lantern", "deer", "torii"]), every: 96, ..L }],
        ground: None,
        kb_ground: Some(GroundSpec { kind: GroundKind::Floor, red: true, ..GROUND }),
        kb_first: true,
        sky: SkySpec {
            clouds: 0.2,
            floor: 0.3,
            fall: Some(FallSpec { glyphs: "ヽノく、", dx: -1.6, dy: 1.3, red: true, hues: Some(&["", "orange", "gold"]), ..FALL }),
            disc: Some(DiscSpec { x: 0.84, y: 0.2, r: 0.06, sun: true, ..DISC }),
            ..SKY
        },
        back: &[
            LayerSpec { kind: LayerKind::Land, cell: 6, pool: "hira", seed: 113, speed: 0.3, tone: 0.5, base: 0.8, amp: 0.2, freq: 0.02, edge: 1.0, trees: Some(TreeKind::Maple), sparse: 0.66, haze: 0.3, ..L },
            LayerSpec { kind: LayerKind::Land, cell: 6, pool: "hira", seed: 115, speed: 0.16, tone: 0.36, base: 0.7, amp: 0.34, freq: 0.012, edge: 0.8, trees: Some(TreeKind::Maple), sparse: 0.74, haze: 0.2, ..L },
            LayerSpec { kind: LayerKind::Land, cell: 4, pool: "pinyin", seed: 117, speed: 0.08, tone: 0.22, base: 0.6, amp: 0.44, freq: 0.007, edge: 0.5, haze: 0.17, ..L },
        ],
        ..SCENE
    },
    // 月球: rarer than the moon itself. The Earth is up, in its own colours; the two of them are in suits
    SceneSpec {
        name: "月球",
        rare: 0.04,
        kb: Some(Framing::Rows),
        walk: 0,
        suit: true,
        fit: 0.7,
        disc_fit: 0.7,
        disc_kb_x: 0.5,
        front: &[LayerSpec { kind: LayerKind::Land, cell: 8, pool: "dust", seed: 81, speed: 0.5, tone: 0.12, base: 0.87, amp: 0.07, freq: 0.01, edge: 1.0, shape: LandShape::Craters, marks: Some(&["flag", "lander", "rover"]), every: 104, ..L }],
        ground: Some(GroundSpec { kind: GroundKind::Regolith, top: 0.68, ..GROUND }),
        sky: SkySpec { stars: 2.0, disc: Some(DiscSpec { x: 0.68, y: 0.39, r: 0.2, earth: true, ..DISC }), ..SKY },
        back: &[
            LayerSpec { kind: LayerKind::Land, cell: 6, pool: "dust", seed: 83, speed: 0.2, tone: 0.2, base: 0.68, amp: 0.14, freq: 0.006, edge: 1.0, shape: LandShape::Craters, ..L },
            LayerSpec { kind: LayerKind::Land, cell: 4, pool: "pinyin", seed: 85, speed: 0.08, tone: 0.14, base: 0.63, amp: 0.2, freq: 0.012, edge: 0.6, ..L },
        ],
        ..SCENE
    },
];

/// A place by its index; an index past the end is the last place.
#[must_use]
pub fn scene(index: usize) -> &'static SceneSpec {
    &ALL[index.min(ALL.len() - 1)]
}

/// The index of the place of this name.
#[must_use]
pub fn index_of(name: &str) -> Option<usize> {
    ALL.iter().position(|s| s.name == name)
}

/// The common places (offered, not rare), in order.
#[must_use]
pub fn common() -> Vec<usize> {
    (0..ALL.len()).filter(|&i| ALL[i].rare == 0.0 && ALL[i].enabled).collect()
}

/// The rare places in order, each taking its share of the places.
#[must_use]
pub fn rares() -> Vec<usize> {
    (0..ALL.len()).filter(|&i| ALL[i].rare > 0.0 && ALL[i].enabled).collect()
}

/// Where the `n`th rare place's share begins (the shares are laid end to end from 0).
#[must_use]
pub fn rare_from(n: usize) -> f64 {
    rares().iter().take(n).fold(0.0, |sum, &i| sum + ALL[i].rare)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mark_and_ink_named_is_there() {
        for s in &ALL {
            for l in s.front.iter().chain(s.back) {
                for m in l.marks.unwrap_or(&[]) {
                    let rows = stamp(m).unwrap_or_else(|| panic!("{}: stamp {m}", s.name));
                    assert!(rows.iter().all(|r| r.len() == rows[0].len() && r.is_ascii()), "{m} is a rectangle");
                }
                if let Some(h) = l.hue {
                    assert!(hue(h, false).is_some(), "{h}");
                }
            }
            for (_, inks) in s.tint {
                assert!(inks.iter().all(|h| hue(h, true).is_some()));
            }
            assert!(s.walk < s.front.len() + s.back.len());
        }
        assert_eq!(common().len(), 10);
        assert_eq!(rares(), vec![5, 11]);
        assert_eq!(rare_from(0), 0.0);
        assert_eq!(rare_from(1), 0.1);
    }
}
