//! 字景 pixel art shared by the 字景 scene core (`meowpuut-zijing`) and the Mew canvas
//! (`draw.zjCat`, `draw.zjStamp`, `zj.*` colours; CANVAS-LIMITS G-4, G-5): 米米莫 & 莫莫
//! (6 poses, 16 faces, spacesuit), 28 road/harbour stamps, flyers, perched birds and fish.
//! The one copy of these tables: `meowpuut-zijing` re-exports them (it depends on this crate,
//! so the canvas VM cannot depend on it).
//!
//! Zero heap allocation on the render path: cat grids assemble on a fixed
//! `24 × 18` stack buffer.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum CatId {
    Momo = 0,
    Mimi = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum CatPose {
    WalkA = 0,
    WalkB = 1,
    Sit = 2,
    Sleep = 3,
    Back = 4,
    Loaf = 5,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum CatFace {
    Neutral = 0,
    Blink = 1,
    Happy = 2,
    Smug = 3,
    Wide = 4,
    Left = 5,
    Focus = 6,
    Meow = 7,
    Sparkle = 8,
    Love = 9,
    Dizzy = 10,
    Angry = 11,
    Wink = 12,
    Up = 13,
    Blep = 14,
    Yawn = 15,
}

impl CatId {
    /// `MDL1 CAT.who` (Mew `CAT` enum order: `mimimo`, `momo`). Not the `repr(u8)` value:
    /// the legacy sprite order puts 莫莫 first, the wire puts 米米莫 first.
    pub const fn mdl_who(self) -> u8 {
        match self {
            Self::Mimi => 0,
            Self::Momo => 1,
        }
    }
}

impl CatPose {
    /// `MDL1 CAT.pose` (index into Mew's `POSE` enum). Both walk frames are one wire pose:
    /// the replayer animates the gait. `Back` has no wire pose and is drawn sitting.
    pub const fn mdl_pose(self) -> u8 {
        match self {
            Self::WalkA | Self::WalkB => 1,
            Self::Sit | Self::Back => 0,
            Self::Sleep => 3,
            Self::Loaf => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatState {
    pub pose: CatPose,
    pub face: CatFace,
    pub hop: bool,
    pub z: bool,
    pub walking: bool,
}

/// The fixed colour of a cat pixel character, `0xRRGGBB`. `h` (ink) and `R` (red) follow the
/// 字景 palette and are not here; [`None`] for them and for any character the tables do not use.
#[inline]
pub const fn fixed_rgb(ch: u8) -> Option<u32> {
    Some(match ch {
        b'K' | b'b' => 0x2B2725,
        b'k' => 0x4B4440,
        b'Y' => 0xF3CF4B,
        b'P' => 0x12100F,
        b'm' => 0xA8857A,
        b'e' => 0x8F8377,
        b'C' => 0xF4E6D3,
        b'c' => 0xE3CFB6,
        b'B' => 0x5C3D2E,
        b'U' => 0x8CC6EE,
        b'W' | b'g' => 0xFFFFFF,
        b'n' => 0x3A251B,
        b'z' => 0xC9A58F,
        b'p' => 0xD98F86,
        b'S' => 0xF4F1E8,
        _ => return None,
    })
}


const MIMI_POSES: [[&str; 16]; 6] = [
    // WalkA
    [
        ".............K.....K..",
        "............KKK...KKK.",
        "............KKKk.kKKK.",
        "...........KKKKKKKKKKK",
        "..K........KKKKKKKKKKK",
        ".K.........KYYPKKKYYPK",
        ".K.........KYYPKKKYYPK",
        ".K.........KKKKmKmKKKK",
        ".KK..KKKKKKKKKKKmKKKK.",
        "..KKKKKKKKKKKKKKKKKK..",
        "...KKKKKKKKKKKKKKKK...",
        "...KKKKKKKKKKKKKKKK...",
        "...KKKKKKKKKKKKKKKK...",
        "....KKKKKKKKKKKKKK....",
        "...KK.KK......KK.KK...",
        "...KK.KK......KK.KK...",
    ],
    // WalkB
    [
        ".............K.....K..",
        "............KKK...KKK.",
        "............KKKk.kKKK.",
        "...........KKKKKKKKKKK",
        "...........KKKKKKKKKKK",
        ".KK........KYYPKKKYYPK",
        "K..........KYYPKKKYYPK",
        "K..........KKKKmKmKKKK",
        ".K...KKKKKKKKKKKmKKKK.",
        "..KKKKKKKKKKKKKKKKKK..",
        "...KKKKKKKKKKKKKKKK...",
        "...KKKKKKKKKKKKKKKK...",
        "...KKKKKKKKKKKKKKKK...",
        "....KKKKKKKKKKKKKK....",
        "..KK...KK....KK...KK..",
        ".KK.....KK...KK....KK.",
    ],
    // Sit
    [
        ".............K.....K..",
        "............KKK...KKK.",
        "............KKKk.kKKK.",
        "...........KKKKKKKKKKK",
        "...........KKKKKKKKKKK",
        "...........KYYPKKKYYPK",
        "...........KYYPKKKYYPK",
        "..KK.......KKKKmKmKKKK",
        ".K..........KKKKmKKKK.",
        ".K.......KKKKKKKKKKKK.",
        ".K.....KKKKKKKKKKKKKK.",
        ".KK...KKKKKKKKKKKKKKKK",
        "..KK.KKKKKKKKKKKKKKKKK",
        "..KKKKKKKKKKKKKKKKKKKK",
        "...KKKKKKKKKKKKKKKKKK.",
        "....KKKKKKKKKKK.KK.KK.",
    ],
    // Sleep
    [
        "......................",
        "......................",
        "......................",
        "......................",
        "......................",
        "......................",
        "..............K....K..",
        ".............KKK..KKK.",
        ".......KKKKKKKKKKKKKKK",
        ".....KKKKKKKKKKKKKKKKK",
        "...KKKKKKKKKKKeeKKKeeK",
        "..KKKKKKKKKKKKKKKmKKKK",
        ".KKKKKKKKKKKKKKKKKKKKK",
        "KKKKKKKKKKKKKKKKKKKKKK",
        "KKKKKKKKKKKKKKKKKKKKK.",
        ".KKKKKKKKKKKKKKKKKKK..",
    ],
    // Back
    [
        ".............K.....K..",
        "............KKK...KKK.",
        "............KKKK.KKKK.",
        "...........KKKKKKKKKKK",
        "...........KKKKKKKKKKK",
        "...........KKKKKKKKKKK",
        "...........KKKKKKKKKKK",
        "..KK.......KKKKKKKKKKK",
        ".K..........KKKKKKKKK.",
        ".K.......KKKKKKKKKKKK.",
        ".K.....KKKKKKKKKKKKKK.",
        ".KK...KKKKKKKKKKKKKKKK",
        "..KK.KKKKKKKKKKKKKKKKK",
        "..KKKKKKKKKKKKKKKKKKKK",
        "...KKKKKKKKKKKKKKKKKK.",
        "....KKKKKKKKKKK.KK.KK.",
    ],
    // Loaf
    [
        ".............K.....K..",
        "............KKK...KKK.",
        "............KKKk.kKKK.",
        "...........KKKKKKKKKKK",
        "...........KKKKKKKKKKK",
        "...........KYYPKKKYYPK",
        "...........KYYPKKKYYPK",
        "...........KKKKmKmKKKK",
        "............KKKKmKKKK.",
        ".........KKKKKKKKKKKK.",
        ".......KKKKKKKKKKKKKK.",
        "......KKKKKKKKKKKKKKKK",
        "...K.KKKKKKKKKKKKKKKKK",
        "..KKKKKKKKKKKKKKKKKKKK",
        "...KKKKKKKKKKKKKKKKKK.",
        "...KKKKKKKKKKKKKKKKK..",
    ],
];

const MOMO_POSES: [[&str; 15]; 6] = [
    // WalkA
    [
        "...........B.....B..",
        "..........BBB...BBB.",
        "..........BBBC.CBBB.",
        ".........CCCCCCCCCCC",
        "..B......CCBBBBBBBCC",
        ".B.......CBBBBBBBBBC",
        ".B.......CBUPBBBUPBC",
        ".B.......CBUPBnBUPBC",
        ".BB..CCCCCCBBnBnBBC.",
        "..BCCCCCCCCCCBBBCC..",
        "...CCCCCCCCCCCCC....",
        "...CCCCCCCCCCCCC....",
        "...CCCCCCCCCCCCC....",
        "...CC.CC....CC.CC...",
        "...BB.BB....BB.BB...",
    ],
    // WalkB
    [
        "...........B.....B..",
        "..........BBB...BBB.",
        "..........BBBC.CBBB.",
        ".........CCCCCCCCCCC",
        ".........CCBBBBBBBCC",
        ".BB......CBBBBBBBBBC",
        "B........CBUPBBBUPBC",
        "B........CBUPBnBUPBC",
        ".B...CCCCCCBBnBnBBC.",
        "..BCCCCCCCCCCBBBCC..",
        "...CCCCCCCCCCCCC....",
        "...CCCCCCCCCCCCC....",
        "...CCCCCCCCCCCCC....",
        "..CC...CC..CC...CC..",
        ".BB.....BB.BB....BB.",
    ],
    // Sit
    [
        "...........B.....B..",
        "..........BBB...BBB.",
        "..........BBBC.CBBB.",
        ".........CCCCCCCCCCC",
        ".........CCBBBBBBBCC",
        ".........CBBBBBBBBBC",
        ".........CBUPBBBUPBC",
        "..BB.....CBUPBnBUPBC",
        ".B........CBBnBnBBC.",
        ".B.....CCCCCBBBCCC..",
        ".B....CCCCCCCCCCCC..",
        ".BB..CCCCCCCCCCCCC..",
        "..BBCCCCCCCCCCCCCC..",
        "...CCCCCCCCCCCCCCC..",
        "...CCCCCCCCBB.BB.BB.",
    ],
    // Sleep
    [
        "....................",
        "....................",
        "....................",
        "....................",
        "....................",
        "....................",
        "............B....B..",
        "...........BBB..BBB.",
        "......CCCCCCCCCCCCCC",
        "....CCCCCCCCCBBBBBBC",
        "...CCCCCCCCCBnnBBnnB",
        "..BCCCCCCCCCCBBnBBBC",
        ".BCCCCCCCCCCCCCCCCC.",
        "BBCCCCCCCCCCCCCCCCC.",
        ".BBCCCCCCCCCCCCCCC..",
    ],
    // Back
    [
        "...........B.....B..",
        "..........BBB...BBB.",
        "..........BBBB.BBBB.",
        ".........CCCCCCCCCCC",
        ".........CCCCCCCCCCC",
        ".........CCCCCCCCCCC",
        ".........CCCCCCCCCCC",
        "..BB.....CCCCCCCCCCC",
        ".B........CCCCCCCCC.",
        ".B.....CCCCCCCCCCC..",
        ".B....CCCCCCCCCCCC..",
        ".BB..CCCCCCCCCCCCC..",
        "..BBCCCCCCCCCCCCCC..",
        "...CCCCCCCCCCCCCCC..",
        "...CCCCCCCCBB.BB.BB.",
    ],
    // Loaf
    [
        "...........B.....B..",
        "..........BBB...BBB.",
        "..........BBBC.CBBB.",
        ".........CCCCCCCCCCC",
        ".........CCBBBBBBBCC",
        ".........CBBBBBBBBBC",
        ".........CBUPBBBUPBC",
        ".........CBUPBnBUPBC",
        "..........CBBnBnBBC.",
        ".......CCCCCBBBCCC..",
        "......CCCCCCCCCCCC..",
        ".....CCCCCCCCCCCCC..",
        "..BBCCCCCCCCCCCCCC..",
        "...CCCCCCCCCCCCCCC..",
        "...CCCCCCCCCCCCCC...",
    ],
];

const fn mimi_face_edits(face: CatFace) -> &'static [(usize, usize, &'static [u8])] {
    match face {
        CatFace::Neutral => &[],
        CatFace::Blink => &[(5, 12, b"KKK"), (6, 12, b"eee"), (5, 18, b"KKK"), (6, 18, b"eee")],
        CatFace::Happy => &[(5, 12, b"KYK"), (6, 12, b"YKY"), (5, 18, b"KYK"), (6, 18, b"YKY")],
        CatFace::Smug => &[(5, 12, b"KKK"), (6, 12, b"YYP"), (5, 18, b"KKK"), (6, 18, b"YYP")],
        CatFace::Wide => &[(4, 12, b"YYY"), (5, 12, b"YPY"), (6, 12, b"YYY"), (4, 18, b"YYY"), (5, 18, b"YPY"), (6, 18, b"YYY")],
        CatFace::Left => &[(5, 12, b"PYY"), (6, 12, b"PYY"), (5, 18, b"PYY"), (6, 18, b"PYY")],
        CatFace::Focus | CatFace::Angry => &[(5, 12, b"YKK"), (6, 12, b"YYP"), (5, 18, b"KKY"), (6, 18, b"PYY")],
        CatFace::Meow => &[(8, 15, b"ppp")],
        CatFace::Sparkle => &[(5, 12, b"YWP"), (6, 12, b"YYP"), (5, 18, b"YWP"), (6, 18, b"YYP")],
        CatFace::Love => &[(5, 12, b"pKp"), (6, 12, b"KpK"), (5, 18, b"pKp"), (6, 18, b"KpK")],
        CatFace::Dizzy => &[(5, 12, b"PYP"), (6, 12, b"YPY"), (5, 18, b"PYP"), (6, 18, b"YPY")],
        CatFace::Wink => &[(5, 12, b"KKK"), (6, 12, b"eee")],
        CatFace::Up => &[(4, 12, b"YPY"), (5, 12, b"YYY"), (6, 12, b"KKK"), (4, 18, b"YPY"), (5, 18, b"YYY"), (6, 18, b"KKK")],
        CatFace::Blep => &[(9, 16, b"p")],
        CatFace::Yawn => &[(5, 12, b"KKK"), (6, 12, b"eee"), (5, 18, b"KKK"), (6, 18, b"eee"), (8, 15, b"ppp"), (9, 15, b"pPp")],
    }
}

const fn momo_face_edits(face: CatFace) -> &'static [(usize, usize, &'static [u8])] {
    match face {
        CatFace::Neutral => &[],
        CatFace::Blink => &[(6, 11, b"BB"), (7, 11, b"zz"), (6, 16, b"BB"), (7, 16, b"zz")],
        CatFace::Happy => &[(6, 10, b"BzB"), (7, 10, b"zBz"), (6, 16, b"BzB"), (7, 16, b"zBz")],
        CatFace::Smug => &[(6, 11, b"BB"), (7, 11, b"UP"), (6, 16, b"BB"), (7, 16, b"UP")],
        CatFace::Wide => &[(5, 11, b"UU"), (6, 11, b"UP"), (7, 11, b"UU"), (5, 16, b"UU"), (6, 16, b"UP"), (7, 16, b"UU")],
        CatFace::Left => &[(6, 11, b"PU"), (7, 11, b"PU"), (6, 16, b"PU"), (7, 16, b"PU")],
        CatFace::Focus => &[(6, 11, b"BU"), (7, 11, b"UP"), (6, 16, b"UB"), (7, 16, b"PU")],
        CatFace::Meow => &[(8, 14, b"p"), (9, 13, b"BpB")],
        CatFace::Sparkle => &[(6, 11, b"WP"), (7, 11, b"UP"), (6, 16, b"WP"), (7, 16, b"UP")],
        CatFace::Love => &[(6, 11, b"pp"), (7, 11, b"pp"), (6, 16, b"pp"), (7, 16, b"pp")],
        CatFace::Dizzy => &[(6, 11, b"PU"), (7, 11, b"UP"), (6, 16, b"PU"), (7, 16, b"UP")],
        CatFace::Angry => &[(6, 11, b"UB"), (7, 11, b"UP"), (6, 16, b"BU"), (7, 16, b"PU")],
        CatFace::Wink => &[(6, 11, b"BB"), (7, 11, b"zz")],
        CatFace::Up => &[(5, 11, b"UP"), (6, 11, b"UU"), (7, 11, b"BB"), (5, 16, b"UP"), (6, 16, b"UU"), (7, 16, b"BB")],
        CatFace::Blep => &[(9, 14, b"p")],
        CatFace::Yawn => &[(6, 11, b"BB"), (7, 11, b"zz"), (6, 16, b"BB"), (7, 16, b"zz"), (8, 13, b"ppp"), (9, 13, b"pPp")],
    }
}

pub struct CatSpriteBuf {
    pub w: usize,
    pub h: usize,
    pub rows: [[u8; 24]; 18],
}

impl CatSpriteBuf {
    #[inline]
    pub const fn sit_height(cat: CatId) -> i32 {
        match cat {
            CatId::Momo => 15,
            CatId::Mimi => 16,
        }
    }

    pub fn build(cat: CatId, pose: CatPose, face: CatFace, suit: bool) -> Self {
        let mut base = [[b'.'; 24]; 18];
        let (w0, h0) = match cat {
            CatId::Mimi => {
                for (r, line) in MIMI_POSES[pose as usize].iter().enumerate() {
                    base[r][..22].copy_from_slice(line.as_bytes());
                }
                (22usize, 16usize)
            }
            CatId::Momo => {
                for (r, line) in MOMO_POSES[pose as usize].iter().enumerate() {
                    base[r][..20].copy_from_slice(line.as_bytes());
                }
                (20usize, 15usize)
            }
        };
        if !matches!(pose, CatPose::Sleep | CatPose::Back) {
            let edits = match cat {
                CatId::Mimi => mimi_face_edits(face),
                CatId::Momo => momo_face_edits(face),
            };
            for &(r, col, ink) in edits {
                if r < h0 && col + ink.len() <= w0 {
                    base[r][col..col + ink.len()].copy_from_slice(ink);
                }
            }
        }
        if !suit {
            return Self { w: w0, h: h0, rows: base };
        }
        let mut out = [[b'.'; 24]; 18];
        for r in 0..h0 {
            out[r + 1][..w0].copy_from_slice(&base[r][..w0]);
        }
        let lying = matches!(pose, CatPose::Sleep);
        let x0 = if lying { w0 - 11 } else { w0 - 12 };
        let x1 = w0;
        let y0 = if lying { 6usize } else { 0usize };
        let y1 = if lying { 14usize } else { 10usize };
        for cy in 1..=h0 {
            for cx in 0..=w0 {
                if out[cy][cx] == b'.' || (cx > x0 && cx < x1 && cy > y0 && cy < y1) {
                    continue;
                }
                out[cy][cx] = if cy == h0 { b'b' } else { b'S' };
            }
        }
        for cy in y0..=y1.min(h0) {
            for cx in x0..=x1 {
                let edge = cx == x0 || cx == x1 || cy == y0 || cy == y1;
                let corner = (cx - x0 < 2 || x1 - cx < 2) && (cy - y0 < 2 || y1 - cy < 2);
                let inner = (cx == x0 + 1 || cx + 1 == x1) && (cy == y0 + 1 || cy + 1 == y1);
                if (edge && !corner) || inner {
                    out[cy][cx] = if cy == y1 { b'R' } else { b'h' };
                }
            }
        }
        for cy in [y0 + 2, y0 + 3] {
            if cy <= h0 && out[cy][x0 + 2] == b'.' {
                out[cy][x0 + 2] = b'g';
            }
        }
        Self { w: w0 + 1, h: h0 + 1, rows: out }
    }

    #[inline]
    pub fn occupied(&self, cx: i32, cy: i32) -> bool {
        cy >= 0 && cx >= 0 && (cy as usize) < self.h && (cx as usize) < self.w && self.rows[cy as usize][cx as usize] != b'.'
    }
}

/// All 28 stamps: `0..20` shipped keyboard stamps, `20..28` web edition stamps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum StampId {
    Torii = 0,
    Hut = 1,
    Light = 2,
    Lamp = 3,
    Lantern = 4,
    Snowman = 5,
    Flag = 6,
    Pagoda = 7,
    Junk = 8,
    Ferry = 9,
    Tram = 10,
    Neon = 11,
    NeonM = 12,
    NeonC = 13,
    Cactus = 14,
    Lander = 15,
    Rover = 16,
    Wheel = 17,
    Deer = 18,
    Saguaro = 19,
    // Web editions + onboarding gate
    Gate = 20,
    Mooring = 21,
    MorningBoat = 22,
    TeaHouse = 23,
    Shelter = 24,
    Bench = 25,
    Signal = 26,
    Scope = 27,
}

impl StampId {
    pub const fn rows(self) -> &'static [&'static [u8]] {
        match self {
            Self::Torii => &[b"RRRRRRRRRRR", b".RRRRRRRRR.", b"..R.....R..", b".RRRRRRRRR.", b"..R.....R..", b"..R.....R..", b"..R.....R..", b"..R.....R..", b"..R.....R.."],
            Self::Hut => &[b"....X....", b"...XXX...", b"..XXXXX..", b".XXXXXXX.", b"XXXXXXXXX", b".XoXXXoX.", b".XXXXXXX.", b".XXXoXXX.", b".XXXoXXX."],
            Self::Light => &[b"..X..", b".ooo.", b".XXX.", b"..X..", b".XXX.", b"..X..", b".XXX.", b"..X..", b".XXX.", b"XXXXX"],
            Self::Lamp => &[b".o.", b"XXX", b".X.", b".X.", b".X.", b".X.", b".X.", b".X."],
            Self::Lantern => &[b"..X..", b".XXX.", b"XXXXX", b".XoX.", b".XXX.", b"..X..", b"..X..", b".XXX."],
            Self::Snowman => &[b".XXX.", b"X...X", b"X.X.X", b".XXX.", b"X...X", b"X...X", b"X...X", b".XXX."],
            Self::Flag => &[b"X....", b"XRR..", b"XRRRR", b"XRR..", b"X....", b"X....", b"X....", b"X...."],
            Self::Pagoda => &[b".....X.....", b".....X.....", b"...XXXXX...", b"....XXX....", b"..XXXXXXX..", b"....XoX....", b".XXXXXXXXX.", b"....XXX....", b"XXXXXXXXXXX", b"...XXoXX...", b"XXXXXXXXXXX", b"...XXXXX...", b"...XoXoX...", b"...XXXXX...", b"..XXXXXXX.."],
            Self::Junk => &[b"....R......", b"...RR..R...", b"..RRR.RR...", b".RRRR.RRR..", b".RRRR.RRR..", b"....X..X...", b"XXXXXXXXXXX", b".XXXXXXXXX.", b"..XXXXXXX.."],
            Self::Ferry => &[b"...XXXXX...", b"..XoXoXoX..", b".XXXXXXXXX.", b"XXXXXXXXXXX", b".XXXXXXXXX."],
            Self::Tram => &[b"......X....", b".....X.....", b".XXXXXXXXX.", b".XooXooXoX.", b".XXXXXXXXX.", b".XooXooXoX.", b".XXXXXXXXX.", b".XRRRRRRRX.", b".XXXXXXXXX.", b"..XX...XX.."],
            Self::Neon => &[b"XXXXXX.", b"X.RRRR.", b"X.RooR.", b"X.RRRR.", b"X.RooR.", b"X.RRRR.", b"X.RooR.", b"X.RRRR.", b"X......", b"X......", b"X......"],
            Self::NeonM => &[b"XXXXXX.", b"X.MMMM.", b"X.MooM.", b"X.MMMM.", b"X.MooM.", b"X.MMMM.", b"X......", b"X......", b"X......", b"X......", b"X......"],
            Self::NeonC => &[b".XXXXXX", b".CCCC.X", b".CooC.X", b".CCCC.X", b".CooC.X", b".CCCC.X", b".CooC.X", b".CCCC.X", b"......X", b"......X", b"......X"],
            Self::Cactus => &[b"...G...", b"...G...", b"G..G...", b"G..G..G", b"GGGG..G", b"...GGGG", b"...G...", b"...G...", b"...G..."],
            Self::Lander => &[b"...XXX...", b"..XoXoX..", b"..XXXXX..", b".XXXXXXX.", b".XYYYYYX.", b".XYYYYYX.", b"X..X.X..X", b"X.......X"],
            Self::Rover => &[b"....X....", b"..XXXXX..", b"XXXXXXXXX", b".X.X.X.X."],
            Self::Wheel => &[b"...XXXXX...", b"..X..X..X..", b".X...X...X.", b"X.X..X..X.X", b"X..X.X.X..X", b"XXXXXXXXXXX", b"X..X.X.X..X", b"X.X..X..X.X", b".X...X...X.", b"..X..X..X..", b"...XXXXX...", b"....X.X....", b"...X...X...", b"..XXXXXXX.."],
            Self::Deer => &[b"......X.X.X", b".......XXX.", b".......XX..", b"......XXXX.", b"oXXXXXXX...", b"XXXXXXXX...", b".XXXXXXX...", b".X.X..X.X..", b".X.X..X.X.."],
            Self::Saguaro => &[b"...P...", b"...G...", b"G..G...", b"G..G..G", b"G..G..G", b"GGGGGGG", b"...G...", b"...G...", b"...G...", b"...G..."],
            Self::Gate => &[b"....XXX....", b"..XXXXXXX..", b"XXXXXXXXXXX", b".X.......X.", b".XRR...RRX.", b".XRR...RRX.", b".XRR...RRX.", b".XRR...RRX.", b".X.......X."],
            Self::Mooring => &[b"....XXXX...", b".....XX....", b".....XX....", b"...XXXXXX..", b".XX..XX..XX", b"XX...XX...X", b".....XX....", b"...XXXXXX.."],
            Self::MorningBoat => &[
                b"...........XX.............",
                b"...........XX..R..........",
                b"...........XX.RR..........",
                b"......XXXXXXXXXXXXXX......",
                b"......XoXooXooXooXoX......",
                b".....XXXXXXXXXXXXXXXX.....",
                b"....XooXooXooXooXooXoX....",
                b"...XXXXXXXXXXXXXXXXXXXX...",
                b".RRRRRRRRRRRRRRRRRRRRRRRR.",
                b"XXXXXXXXXXXXXXXXXXXXXXXXXX",
                b"..XXXXXXXXXXXXXXXXXXXXXX..",
                b".....XXXXXXXXXXXXXXXX.....",
            ],
            Self::TeaHouse => &[
                b".......XX........",
                b".....XXXXXX......",
                b"...XXXXXXXXXX....",
                b".XXXXXXXXXXXXXX..",
                b"XXXXXXXXXXXXXXXX.",
                b"...XooXooXooX....",
                b"...XooXooXooX....",
                b"...XXXXXXXXXX....",
                b"..XX..XX...XXX...",
            ],
            Self::Shelter => &[
                b".........XX..............",
                b".......XXXXXX............",
                b".....XXooooooXX..........",
                b"...XXooooooooooXX........",
                b".XXooooooooooooooXX......",
                b"XXXXXXXXXXXXXXXXXXXXXXXXX",
                b"...XX..........X......XX.",
                b"...XX..XXXXXX..X......XX.",
                b"...XX..XoXXoX..X......XX.",
                b"...XX..XoXXoX..X......XX.",
                b"...XX..XXXXXX..X......XX.",
                b"...XX..........X......XX.",
                b"...XX..........X......XX.",
                b"..XXXX........XXX....XXXX",
            ],
            Self::Bench => &[b".XXXXXXXXXXX.", b".XoooooooooX.", b".XXXXXXXXXXX.", b".............", b"XXXXXXXXXXXXX", b"..XX.....XX..", b"..XX.....XX.."],
            Self::Signal => &[b".XXX.", b"XRRRX", b"XRRRX", b"XXXXX", b"XoooX", b".XXX.", b"..X..", b"..X..", b"..X..", b"..X..", b".XXX."],
            Self::Scope => &[
                b".....XXX....",
                b"....XXoXX...",
                b"...XXoXX....",
                b"..XXoXX.....",
                b".XXXX.......",
                b"..XX.X......",
                b"....XXX.....",
                b".....X......",
                b"....XXX.....",
                b"...X.X.X....",
                b"..X..X..X...",
                b".XX..X..XX..",
            ],
        }
    }
}

pub const FISH_ROWS: [&[u8]; 3] = [b"..XXX..X", b".XXXXXXX", b"..XXX..X"];
pub const FLYER_UP: [&[u8]; 4] = [b"X.....X", b".X...X.", b"..XXX..", b"...XX.."];
pub const FLYER_DOWN: [&[u8]; 4] = [b"...XX..", b"..XXX..", b".X...X.", b"X.....X"];
pub const PERCHED_BIRD: [&[u8]; 6] = [b".....XXX.", b"....XXoXX", b"X..XXXXX.", b"XXXXXXXX.", b".XXXXXX..", b"...X.X..."];
