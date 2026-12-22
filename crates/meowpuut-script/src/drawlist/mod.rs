//! Normative `MDL1` binary draw list (`docs/mew/LANGUAGE.md` §16.4, `HOSTS.md` §3.1 & §5.10).
//!
//! Shared across `keyboard.theme`, `keyboard.canvas`, and `deco.*` hosts.

pub mod anim;
pub mod encode;
pub mod field;
pub mod particles;
pub mod pose;
mod rope;
pub mod steps;
pub mod sensitive;
pub mod validate;
mod validate_v3;
pub mod view_eval;

pub use anim::{
    ca_ease_out, compute_damage, eval_anim_ambient, eval_anim_ambient_hit, eval_anim_entry, eval_anim_key, newest_hit,
    AmbientCtx, DamageRect, EvalTransform, FrameState, HitEvent, TouchSlot, MAX_DAMAGE_RECTS, MAX_RECENT_HITS, MAX_TOUCHES,
};
pub use encode::{
    BudgetCfg, Encoder, FillOpts, GradStop, KeyFx, PathExOpts, PopoverStyle, PopoverTarget, ShadeKey, TextBoxOpts,
    SHADE_KEYS_MAX,
};
pub use field::{Field, FieldKey, KIND_LETTERS, LIVE_FLOATS, LIVE_HITS};
pub use particles::{particle_color, Particle, ParticleShape, ParticlesOp, OP_PARTICLES};
pub use pose::{
    ChangePose, Driver, KeyFeel, KeyPose, KnotPose, LayerPose, PartPose, PilePose, Pose, PoseOut, Rig, RigOn, Scene, SceneEvent, StrandPose, PILE_MAX,
};
pub use validate::{
    decode_text_box, validate, validate_with_max_version, DecodedTextBox, Header, OpIter, RawOp,
    ValidateError,
};

pub const MAGIC: [u8; 4] = *b"MDL1";
pub const VERSION: u16 = 1;
pub const VERSION_V2: u16 = 2;
/// P1 keyboard.theme ops `0x55..=0x5D` and the extensions of existing ops (`MDL1.md` §3.5–§3.8).
pub const VERSION_V3: u16 = 3;
/// Motion worked out in Core (`POSE 0x5F`, `RIG 0x60`) and shadows inside a shape (`MDL1.md` §3.9).
pub const VERSION_V4: u16 = 4;
/// Not shipped: `BLUR_GROUP 0x5E` and `SHADER_DEF` `samples_deck` (`MDL1.md` §3.10).
pub const VERSION_V5: u16 = 5;
pub const HEADER_LEN: usize = 16;
/// The `TEXT` of a key's view that stands for what the key says (`draw.legend`): a noncharacter, so no text means it. The
/// builder puts the legend in its place as it appends the view ([`Encoder::append_view`]), so no finished list has it
/// and the view's cache never holds a label.
pub const LEGEND_MARK: &str = "\u{FDD0}";

// Core MDL1 opcodes (0x01..0x30)
pub const OP_CLEAR: u8 = 0x01;
pub const OP_RECT: u8 = 0x02;
pub const OP_RRECT: u8 = 0x03;
pub const OP_CIRCLE: u8 = 0x04;
pub const OP_ELLIPSE: u8 = 0x05;
pub const OP_LINE: u8 = 0x06;
pub const OP_TRI: u8 = 0x07;
pub const OP_POLY: u8 = 0x08;
pub const OP_ARC: u8 = 0x09;
pub const OP_TEXT: u8 = 0x0A;
pub const OP_SPRITE: u8 = 0x0B;
pub const OP_CAT: u8 = 0x0C;
pub const OP_ICON: u8 = 0x0D;
pub const OP_SHADE: u8 = 0x0E;
pub const OP_PUSH: u8 = 0x10;
pub const OP_POP: u8 = 0x11;
pub const OP_XFORM: u8 = 0x12;
pub const OP_ALPHA: u8 = 0x13;
pub const OP_CLIP: u8 = 0x14;
pub const OP_LIVE_CLOCK: u8 = 0x20;
pub const OP_LIVE_TIMER: u8 = 0x21;
pub const OP_LIVE_PROGRESS: u8 = 0x22;
pub const OP_A11Y: u8 = 0x30;

// Extended L3a / keyboard & widget MDL1 opcodes (0x40..0x54)
pub const OP_GRAD_LINEAR: u8 = 0x40;
pub const OP_GRAD_RADIAL: u8 = 0x41;
pub const OP_SILHOUETTE: u8 = 0x42;
pub const OP_SHADOW_DROP: u8 = 0x43;
pub const OP_MATERIAL_BACKDROP: u8 = 0x44;
pub const OP_GLYPH_RUN: u8 = 0x45;
pub const OP_PIXEL_BITS: u8 = 0x46;
pub const OP_BLEND_MODE: u8 = 0x47;
pub const OP_SHADE_RECT: u8 = 0x48;
pub const OP_SHADER_DEF: u8 = 0x49;
pub const OP_PATH_BEZIER: u8 = 0x4A;
// --- G-08: MDL1 v2 `PATH_EX` (LANGUAGE.md §16.4b) ---
pub const OP_PATH_EX: u8 = 0x4B;
pub const PATH_VERB_MOVE: u8 = 0;
pub const PATH_VERB_LINE: u8 = 1;
pub const PATH_VERB_QUAD: u8 = 2;
pub const PATH_VERB_CUBIC: u8 = 3;
pub const PATH_VERB_CLOSE: u8 = 4;

pub const PATH_FILL_NONZERO: u8 = 0;
pub const PATH_FILL_EVENODD: u8 = 1;
pub const PATH_CAP_BUTT: u8 = 0;
pub const PATH_CAP_ROUND: u8 = 1;
pub const PATH_CAP_SQUARE: u8 = 2;
pub const PATH_JOIN_MITER: u8 = 0;
pub const PATH_JOIN_ROUND: u8 = 1;
pub const PATH_JOIN_BEVEL: u8 = 2;

/// Number of `(f32 x, f32 y)` points consumed by one `PATH_EX` verb (`L§16.4b` #1).
pub const fn path_verb_points(verb: u8) -> Option<usize> {
    match verb {
        PATH_VERB_MOVE | PATH_VERB_LINE => Some(1),
        PATH_VERB_QUAD => Some(2),
        PATH_VERB_CUBIC => Some(3),
        PATH_VERB_CLOSE => Some(0),
        _ => None,
    }
}
// MDL1 v2 opcodes (`LANGUAGE.md` §16.4b)
pub const OP_IMAGE: u8 = 0x4D;
pub const OP_IMAGE_DEF: u8 = 0x4E;
// MDL1 v2 opcodes (`LANGUAGE.md` §16.4b)
pub const OP_TEXT_BOX: u8 = 0x4C;
pub const OP_ANIM_KEY: u8 = 0x50;
pub const OP_ANIM_AMBIENT: u8 = 0x51;
pub const OP_ANIM_TELEMETRY: u8 = 0x52;
pub const OP_LAYER_REGION: u8 = 0x53;
/// Entry tween of a `PUSH..POP` group keyed to a key's touch-down (the press balloon's rise). Admitted in
/// version 1 like 0x50..0x53; a replayer that predates it rejects the list (`MDL1.md` §3.5 rule 3).
pub const OP_ANIM_ENTRY: u8 = 0x54;

// MDL1 v3 (`MDL1.md` §3.7) and v4 (§3.9): keyboard.theme only, never emitted by the Mew VM (E-MBC-027).
pub const OP_SHADE_KEYS: u8 = 0x55;
pub const OP_KEY_FX: u8 = 0x56;
pub const OP_EMITTER: u8 = 0x57;
pub const OP_TIMELINE: u8 = 0x58;
pub const OP_REACT: u8 = 0x59;
pub const OP_TRANSITION: u8 = 0x5A;
pub const OP_POPOVER_STYLE: u8 = 0x5B;
pub const OP_CLIP_PATH: u8 = 0x5C;
pub const OP_GRAD_CONIC: u8 = 0x5D;
pub const OP_BLUR_GROUP: u8 = 0x5E;
pub const OP_POSE: u8 = 0x5F;
pub const OP_RIG: u8 = 0x60;
pub const OP_FIELD: u8 = 0x61;
/// `SHADOW_DROP` byte `+41`: what part of the shadow is drawn.
pub const SHADOW_CUTOUT: u8 = 1;
/// Version 4: the shadow the shape's own edge throws inside it.
pub const SHADOW_INSIDE: u8 = 2;
/// Image slots a version-3 list may use (`limits::IMAGES` slots before it).
pub const IMAGE_SLOTS_V3: usize = 20;

// Fill flags on 0x02..0x05, 0x07, 0x08
pub const FLAG_OUTLINE: u8 = 0x01;
pub const FLAG_LINEAR_GRAD: u8 = 0x02;
pub const FLAG_SQUIRCLE: u8 = 0x04;

// TEXT flags on 0x0A
pub const TEXT_FLAG_PIXEL_ATLAS: u8 = 0x20;
/// Version 4: an `f32` after the text, the space added after every letter (pt), the last one too.
pub const TEXT_FLAG_SPACED: u8 = 0x40;
/// `TEXT.weight` up to version 3 (semibold), and from version 4 on (bold).
pub const TEXT_WEIGHT_MAX: [u8; 2] = [3, 4];

// CAT (0x0C) `pose` codes used by first-party art (index into the `Pose` enum, HOSTS.md §3.3).
pub const CAT_POSE_SIT: u8 = 0;
pub const CAT_POSE_SLEEP: u8 = 3;
pub const CAT_POSE_LOAF: u8 = 4;
pub const CAT_POSE_CHEER: u8 = 10;
pub const CAT_POSE_PEEK: u8 = 12;

// CAT `cat_flags` bits 1..3: the art the cat is drawn with (HOSTS.md §3.1 CAT art table).
// 5..7 are reserved and drawn as SCULPTED.
pub const CAT_STYLE_SCULPTED: u16 = 0;
pub const CAT_STYLE_PIXEL: u16 = 1;
pub const CAT_STYLE_CLASSIC: u16 = 2;
pub const CAT_STYLE_CENTENARY: u16 = 3;
/// The classic 米米莫's tail laid along the bar's lower edge; 莫莫 has none, so `who = 1` draws nothing.
pub const CAT_STYLE_TAIL: u16 = 4;

pub fn cat_flags(style: u16, flip_x: bool) -> u16 {
    ((style & 7) << 1) | u16::from(flip_x)
}

pub const fn cat_style(cat_flags: u16) -> u16 {
    (cat_flags >> 1) & 7
}

/// Width / height of a `CAT` canvas: `size` is the canvas height and the width is `size` times this.
/// Normative (HOSTS.md §3.1): producers place by it and every replayer stretches its art to it.
pub fn cat_aspect(who: u8, pose: u8, cat_flags: u16) -> f32 {
    match cat_style(cat_flags) {
        CAT_STYLE_PIXEL | CAT_STYLE_CENTENARY => 1.0,
        CAT_STYLE_CLASSIC => if who == 0 { 0.9135 } else { 1.0543 },
        CAT_STYLE_TAIL => 4.02,
        _ => match pose {
            CAT_POSE_LOAF => 112.0 / 72.0,
            CAT_POSE_SIT => 72.0 / 80.0,
            _ => 1.0,
        },
    }
}

// ShapeKind shared across 0x40..0x44, 0x48
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ShapeKind {
    Rect = 0,
    RRect = 1,
    Squircle = 2,
    Stepped = 3,
    Chamfer = 4,
    Wave = 5,
    Cloud = 6,
    TopRounded = 7,
}

impl ShapeKind {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Rect),
            1 => Some(Self::RRect),
            2 => Some(Self::Squircle),
            3 => Some(Self::Stepped),
            4 => Some(Self::Chamfer),
            5 => Some(Self::Wave),
            6 => Some(Self::Cloud),
            7 => Some(Self::TopRounded),
            _ => None,
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "rect" | "flat" | "square" => Some(Self::Rect),
            "rrect" | "rounded" | "pill" | "capsule" | "circle" => Some(Self::RRect),
            "squircle" | "bevel" => Some(Self::Squircle),
            "stepped" | "pixel" => Some(Self::Stepped),
            "chamfer" => Some(Self::Chamfer),
            "wave" => Some(Self::Wave),
            "cloud" => Some(Self::Cloud),
            "topRounded" => Some(Self::TopRounded),
            _ => None,
        }
    }
}

// G-06: 16 blend modes in MDL1 wire order 0..=15 (CANVAS.md §8.6, LANGUAGE.md §16.4b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum BlendMode {
    SrcOver = 0,
    Clear = 1,
    PlusLighter = 2,
    DstOut = 3,
    Multiply = 4,
    Screen = 5,
    Overlay = 6,
    Darken = 7,
    Lighten = 8,
    Dodge = 9,
    Burn = 10,
    HardLight = 11,
    SoftLight = 12,
    Difference = 13,
    Exclusion = 14,
    Mask = 15,
}

impl BlendMode {
    pub const ALL: [Self; 16] = [
        Self::SrcOver,
        Self::Clear,
        Self::PlusLighter,
        Self::DstOut,
        Self::Multiply,
        Self::Screen,
        Self::Overlay,
        Self::Darken,
        Self::Lighten,
        Self::Dodge,
        Self::Burn,
        Self::HardLight,
        Self::SoftLight,
        Self::Difference,
        Self::Exclusion,
        Self::Mask,
    ];

    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::SrcOver),
            1 => Some(Self::Clear),
            2 => Some(Self::PlusLighter),
            3 => Some(Self::DstOut),
            4 => Some(Self::Multiply),
            5 => Some(Self::Screen),
            6 => Some(Self::Overlay),
            7 => Some(Self::Darken),
            8 => Some(Self::Lighten),
            9 => Some(Self::Dodge),
            10 => Some(Self::Burn),
            11 => Some(Self::HardLight),
            12 => Some(Self::SoftLight),
            13 => Some(Self::Difference),
            14 => Some(Self::Exclusion),
            15 => Some(Self::Mask),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::SrcOver => "normal",
            Self::Clear => "clear",
            Self::PlusLighter => "add",
            Self::DstOut => "erase",
            Self::Multiply => "multiply",
            Self::Screen => "screen",
            Self::Overlay => "overlay",
            Self::Darken => "darken",
            Self::Lighten => "lighten",
            Self::Dodge => "dodge",
            Self::Burn => "burn",
            Self::HardLight => "hardLight",
            Self::SoftLight => "softLight",
            Self::Difference => "difference",
            Self::Exclusion => "exclusion",
            Self::Mask => "mask",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "normal" => Some(Self::SrcOver),
            "clear" => Some(Self::Clear),
            "add" => Some(Self::PlusLighter),
            "erase" => Some(Self::DstOut),
            "multiply" => Some(Self::Multiply),
            "screen" => Some(Self::Screen),
            "overlay" => Some(Self::Overlay),
            "darken" => Some(Self::Darken),
            "lighten" => Some(Self::Lighten),
            "dodge" => Some(Self::Dodge),
            "burn" => Some(Self::Burn),
            "hardLight" => Some(Self::HardLight),
            "softLight" => Some(Self::SoftLight),
            "difference" => Some(Self::Difference),
            "exclusion" => Some(Self::Exclusion),
            "mask" => Some(Self::Mask),
            _ => None,
        }
    }

    /// Modes 4..=15 read destination pixels and require MDL1 header `version = 2` (LANGUAGE.md §16.4b).
    pub const fn requires_v2(self) -> bool {
        (self as u8) >= 4
    }

    /// Area budget multiplier inside `draw.blend(mode)` scope (`CANVAS.md` §8.8, `LANGUAGE.md` §16.4b).
    pub const fn area_multiplier(self) -> u32 {
        if self.requires_v2() { 2 } else { 1 }
    }

    /// Normative premultiplied-sRGB compositing (`CANVAS.md` §8.6) for all 16 modes.
    /// `src_pre` and `dst_pre` are premultiplied `[r*a, g*a, b*a, a]` in `[0, 1]`; `cov` is shape coverage in `[0, 1]`.
    pub fn composite(self, src_pre: [f32; 4], dst_pre: [f32; 4], cov: f32) -> [f32; 4] {
        let c = cov.clamp(0.0, 1.0);
        let s = [src_pre[0] * c, src_pre[1] * c, src_pre[2] * c, src_pre[3] * c];
        let d = dst_pre;
        match self {
            Self::SrcOver => {
                let inv = 1.0 - s[3];
                [
                    (s[0] + d[0] * inv).clamp(0.0, 1.0),
                    (s[1] + d[1] * inv).clamp(0.0, 1.0),
                    (s[2] + d[2] * inv).clamp(0.0, 1.0),
                    (s[3] + d[3] * inv).clamp(0.0, 1.0),
                ]
            }
            Self::Clear => {
                let keep = 1.0 - c;
                [d[0] * keep, d[1] * keep, d[2] * keep, d[3] * keep]
            }
            Self::PlusLighter => [
                (d[0] + s[0]).min(1.0),
                (d[1] + s[1]).min(1.0),
                (d[2] + s[2]).min(1.0),
                (d[3] + s[3]).min(1.0),
            ],
            Self::DstOut => {
                let keep = 1.0 - s[3];
                [d[0] * keep, d[1] * keep, d[2] * keep, d[3] * keep]
            }
            Self::Mask => {
                let sa = s[3].clamp(0.0, 1.0);
                [d[0] * sa, d[1] * sa, d[2] * sa, d[3] * sa]
            }
            _ => {
                let sa = s[3].clamp(0.0, 1.0);
                let da = d[3].clamp(0.0, 1.0);
                let cs = if sa > 0.0 {
                    [(s[0] / sa).clamp(0.0, 1.0), (s[1] / sa).clamp(0.0, 1.0), (s[2] / sa).clamp(0.0, 1.0)]
                } else {
                    [0.0; 3]
                };
                let cd = if da > 0.0 {
                    [(d[0] / da).clamp(0.0, 1.0), (d[1] / da).clamp(0.0, 1.0), (d[2] / da).clamp(0.0, 1.0)]
                } else {
                    [0.0; 3]
                };
                let inv_sa = 1.0 - sa;
                let inv_da = 1.0 - da;
                let sada = sa * da;
                let mut out = [0.0f32; 4];
                for i in 0..3 {
                    let b = self.blend_channel(cd[i], cs[i]);
                    out[i] = (inv_sa * d[i] + inv_da * s[i] + sada * b).clamp(0.0, 1.0);
                }
                out[3] = (sa + da - sada).clamp(0.0, 1.0);
                out
            }
        }
    }

    #[inline]
    fn blend_channel(self, cd: f32, cs: f32) -> f32 {
        match self {
            Self::Multiply => cd * cs,
            Self::Screen => cd + cs - cd * cs,
            Self::Overlay => {
                if cd <= 0.5 { 2.0 * cd * cs } else { 1.0 - 2.0 * (1.0 - cd) * (1.0 - cs) }
            }
            Self::Darken => cd.min(cs),
            Self::Lighten => cd.max(cs),
            Self::Dodge => {
                if cd <= 0.0 { 0.0 } else if cs >= 1.0 { 1.0 } else { (cd / (1.0 - cs)).min(1.0) }
            }
            Self::Burn => {
                if cd >= 1.0 { 1.0 } else if cs <= 0.0 { 0.0 } else { 1.0 - ((1.0 - cd) / cs).min(1.0) }
            }
            Self::HardLight => {
                if cs <= 0.5 { 2.0 * cd * cs } else { 1.0 - 2.0 * (1.0 - cd) * (1.0 - cs) }
            }
            Self::SoftLight => {
                if cs <= 0.5 {
                    cd - (1.0 - 2.0 * cs) * cd * (1.0 - cd)
                } else {
                    let d_fn = if cd <= 0.25 {
                        ((16.0 * cd - 12.0) * cd + 4.0) * cd
                    } else {
                        cd.sqrt()
                    };
                    cd + (2.0 * cs - 1.0) * (d_fn - cd)
                }
            }
            Self::Difference => (cd - cs).abs(),
            Self::Exclusion => cd + cs - 2.0 * cd * cs,
            Self::SrcOver | Self::Clear | Self::PlusLighter | Self::DstOut | Self::Mask => cs,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MaterialKind {
    Glass = 0,
    Frosted = 1,
    Enamel = 2,
    Acrylic = 3,
    Holographic = 4,
}

impl MaterialKind {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Glass),
            1 => Some(Self::Frosted),
            2 => Some(Self::Enamel),
            3 => Some(Self::Acrylic),
            4 => Some(Self::Holographic),
            _ => None,
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "glass" => Some(Self::Glass),
            "frosted" => Some(Self::Frosted),
            "enamel" => Some(Self::Enamel),
            "acrylic" => Some(Self::Acrylic),
            "holographic" => Some(Self::Holographic),
            _ => None,
        }
    }
}

/// `IMAGE (0x4D)` fit mode (`LANGUAGE.md` §16.4b, `CANVAS.md` §8.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ImageFit {
    Fill = 0,
    Contain = 1,
    Cover = 2,
}

impl ImageFit {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Fill),
            1 => Some(Self::Contain),
            2 => Some(Self::Cover),
            _ => None,
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "fill" => Some(Self::Fill),
            "contain" => Some(Self::Contain),
            "cover" => Some(Self::Cover),
            _ => None,
        }
    }
}

/// `IMAGE (0x4D)` texture sampling mode (`LANGUAGE.md` §16.4b).
/// `IMAGE_DEF` kind (`MDL1.md` §3.8): a still image of the host's image table, or an animated asset (`gif`, `webp`) the
/// host decodes as a stream, two frames resident at most. A theme that must stand still (Reduce Motion, a sensitive
/// field) names a still image instead: the host never picks a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ImageKind {
    Still = 0,
    Playing = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ImageSampling {
    Linear = 0,
    Nearest = 1,
}

impl ImageSampling {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Linear),
            1 => Some(Self::Nearest),
            _ => None,
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "linear" => Some(Self::Linear),
            "nearest" => Some(Self::Nearest),
            _ => None,
        }
    }
}

/// Deterministic advance width in logical points shared across Rust, Swift, and Kotlin
/// (`HOSTS.md` §3.1 `draw.textWidth`).
pub fn text_width(text: &str, size_pt: f32) -> f32 {
    if !size_pt.is_finite() || size_pt <= 0.0 {
        return 0.0;
    }
    let s = size_pt.clamp(4.0, 96.0);
    let mut units = 0.0f32;
    for ch in text.chars() {
        units += char_em_width(ch);
    }
    units * s
}

pub fn char_em_width(ch: char) -> f32 {
    match ch {
        ' ' => 0.30,
        'i' | 'l' | 'I' | '!' | '.' | ',' | ':' | ';' | '\'' | '|' => 0.32,
        'f' | 'j' | 'r' | 't' | '(' | ')' | '[' | ']' | '-' => 0.42,
        'm' | 'w' => 0.82,
        'M' | 'W' | '@' | '%' => 0.88,
        'A'..='Z' => 0.66,
        '0'..='9' => 0.58,
        c if c.is_ascii() => 0.56,
        '\u{3000}'..='\u{303F}'
        | '\u{3040}'..='\u{30FF}'
        | '\u{3100}'..='\u{312F}'
        | '\u{3400}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}'
        | '\u{FF01}'..='\u{FF60}' => 1.0,
        _ => 0.92,
    }
}

/// Packs straight-alpha `[0..=1]` RGBA into little-endian `u32` `0xRRGGBBAA`.
pub fn pack_rgba_f64(c: [f64; 4]) -> u32 {
    let q = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u32;
    (q(c[0]) << 24) | (q(c[1]) << 16) | (q(c[2]) << 8) | q(c[3])
}

/// Packs `0x00RRGGBB` + `alpha_u8` into `0xRRGGBBAA`.
pub const fn rgb_a(rgb: u32, alpha: u8) -> u32 {
    ((rgb & 0x00FF_FFFF) << 8) | (alpha as u32)
}

/// Unpacks `0xRRGGBBAA` into `[r, g, b, a]` bytes.
pub const fn unpack_rgba(c: u32) -> [u8; 4] {
    [(c >> 24) as u8, (c >> 16) as u8, (c >> 8) as u8, c as u8]
}
