//! [`ThemeModel`] fields the P1 packages fill (plan §4: C4a/C4b layout, C5a/C5b v3 ops, C8 feel/hint/env, C9 font),
//! defined once here by C2 so no package of a later wave edits the struct. Each mirrors a frozen format: the MDL1 v3
//! op it lowers to (`docs/mew/MDL1.md` §3.7–3.8), the THM section the compiler writes from it (`THM.md` §5), or the
//! `layout {}` line it comes from (`LAYOUT.md` §2). Every field defaults to "the theme did not say", which draws as
//! today; `MODL` carries all of them.

/// A `#L / #D` colour pair (`0xRRGGBBAA`).
pub(crate) type Pair = (u32, u32);

/// `layout { legend: … }` (LAYOUT.md §2): a turned key's legend stays upright or turns with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LegendMode {
    #[default]
    Upright,
    Follow,
}

/// `layout { balloon: … }`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum BalloonMode {
    #[default]
    Upright,
    Follow,
    Above,
    Inset,
    None,
}

/// `layout { height[ <type>]: N% min a% max b% }` (LAYOUT.md §2.5), in percent of Core's `default_h`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HeightRule {
    pub pct: f32,
    pub min: f32,
    pub max: f32,
}

impl Default for HeightRule {
    fn default() -> Self {
        Self { pct: 100.0, min: 80.0, max: 140.0 }
    }
}

/// The height types of LAYOUT.md §2.5, the index into [`Layout::heights`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
#[expect(dead_code, reason = "C4b resolves the panel and handwriting heights from MLI1 (LAYOUT.md §2.5); HINT has no slot for them")]
pub(crate) enum HeightType {
    Ime = 0,
    NineKey = 1,
    Panel = 2,
    Handwriting = 3,
    Float = 4,
}

pub(crate) const HEIGHT_TYPES: usize = 5;

/// A named colour (`@tok`): the `fill_tok` / `ink_tok` of `MLY1` and `MLC1` style records index this table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ColorToken {
    pub name: String,
    pub color: Pair,
}

/// What the draw list needs from `layout {}`; the geometry itself is `LAYO`'s (C3/C4a), never here.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Layout {
    pub legend: LegendMode,
    pub balloon: BalloonMode,
    /// `None`: the type was not written (it takes `heights[Ime]`, LAYOUT.md §2.5 "預設").
    pub heights: [Option<HeightRule>; HEIGHT_TYPES],
    pub tokens: Vec<ColorToken>,
}

/// `KEY_FX` (0x56, C5a).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct KeyFx {
    pub press_style: u8,
    /// bit0 face only, bit1 legend glow.
    pub flags: u8,
    pub scale_x: f32,
    pub scale_y: f32,
    pub pressed_text: Option<Pair>,
    pub glow: Option<Pair>,
    pub glow_radius: f32,
}

/// `POPOVER_STYLE` (0x5B, C5a), one per target (0 balloon, 1 alternates, 2 langmenu).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Popover {
    pub target: u8,
    pub shape: u8,
    pub rise_curve: u8,
    pub flags: u8,
    pub param: f32,
    pub fill: Pair,
    pub fill_to: Pair,
    pub text: Pair,
    pub highlight: Pair,
    pub shadow: Pair,
    pub shadow_dx: f32,
    pub shadow_dy: f32,
    pub shadow_blur: f32,
    pub rise_ms: f32,
    pub shader_id: u16,
}

/// `ANIM_AMBIENT` (0x51) with the v3 kinds and binds (C5a); `target` is what it moves (C5a defines the values).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Ambient {
    pub target: u8,
    pub kind: u8,
    pub bind: u8,
    pub params: [f32; 6],
}

/// `EMITTER` (0x57, C5b); at most four per list.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Emitter {
    pub kernel: u8,
    pub trigger: u8,
    pub shape: u8,
    pub blend: u8,
    pub count: u16,
    pub shader_id: u16,
    pub life_ms: f32,
    pub size: f32,
    pub speed: f32,
    pub spread: f32,
    pub palette: [Pair; 4],
    pub key_filter: u16,
    pub origin: u8,
    pub reference: u8,
}

/// One `TIMELINE` key: `value` is the `f32` bits for channels 0..5, else the `u32` itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TimelineKey {
    pub t_ms_bits: u32,
    pub value: u32,
    pub easing: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Track {
    pub channel: u8,
    pub keys: Vec<TimelineKey>,
}

/// `TIMELINE` (0x58, C5b); `target` is the scope it animates (C5b defines the values).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Timeline {
    pub target: u8,
    pub trigger: u8,
    pub mode: u8,
    pub period_ms: f32,
    pub horizon_ms: f32,
    pub tracks: Vec<Track>,
}

/// `REACT` (0x59, C5b): rows of `when, when_arg, do, do_arg`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct React {
    pub idle_q: [u8; 3],
    pub rows: Vec<[u8; 4]>,
}

/// `TRANSITION` (0x5A, C5b).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Transition {
    pub kind: u8,
    pub style: u8,
    pub easing: u8,
    pub duration_ms: f32,
    pub dx: f32,
    pub dy: f32,
}

/// A `CLIP_PATH` (0x5C) path in the deck's coordinates (C5b).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ClipPath {
    pub fill_rule: u8,
    pub verbs: Vec<u8>,
    pub points: Vec<(f32, f32)>,
}

/// A `GRAD_CONIC` (0x5D) deck fill (C5b); stops are `(colour, t)` per tone.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Conic {
    pub cx: f32,
    pub cy: f32,
    pub start_angle: f32,
    pub span: f32,
    pub light: Vec<(u32, f32)>,
    pub dark: Vec<(u32, f32)>,
}

/// The v3 ops a theme asks for (C5a, C5b).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Ops {
    pub key_fx: Option<KeyFx>,
    pub popovers: Vec<Popover>,
    pub ambients: Vec<Ambient>,
    pub emitters: Vec<Emitter>,
    pub timelines: Vec<Timeline>,
    pub react: Option<React>,
    pub transitions: Vec<Transition>,
    pub deck_clip: Option<ClipPath>,
    pub deck_conic: Option<Conic>,
}

/// One `FEEL` cue (THM.md §5.2): by event and key role only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cue {
    pub event: u8,
    pub role: u8,
    pub sound: u8,
    pub haptic: u8,
    pub volume: u8,
    pub pitch: u8,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Sound {
    pub asset: u16,
    pub gain: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct HapticSeg {
    pub at: f32,
    pub kind: u8,
    pub strength: f32,
    pub sharp: f32,
    pub dur: f32,
}

/// Sounds, haptics and their cues (C8); the compiler writes `FEEL` from these.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Feel {
    pub cues: Vec<Cue>,
    pub sounds: Vec<Sound>,
    pub haptics: Vec<Vec<HapticSeg>>,
}

/// What the theme says for `HINT` beyond what the compiler derives (C8).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Hint {
    /// `None`: derived by the compiler.
    pub motion: Option<u8>,
    pub rate_hz: u8,
    /// `HINT.env_axes`: the env axes the theme reads.
    pub env_axes: u32,
}

/// The key groups of a palette an env pick can patch (`palette` line keys); one group depends on one axis only
/// (`E-ENV-001`).
pub(crate) const PALETTE_GROUPS: [&str; 6] = ["deck", "bar", "pill", "keys", "accent", "wash"];

/// One env pick (C8): while env `axis` (its `HINT.env_axes` bit) is `value`, the palette groups it names wear these
/// tones (the other fields of `light` and `dark` are the theme's own and are not copied).
#[derive(Clone, Debug)]
pub(crate) struct EnvPick {
    pub axis: u8,
    pub value: u8,
    /// Indexes into [`PALETTE_GROUPS`].
    pub groups: Vec<u8>,
    pub light: super::TonePalette,
    pub dark: super::TonePalette,
}

/// What the keyboard host quantized (`MKDEnv`); 0 is unknown and matches no pick (for `power`, `mode` and `field_kind`,
/// whose 0 is a value, `known` says whether the axis was supplied).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Env {
    pub daypart: u8,
    pub season: u8,
    pub weather: u8,
    pub temp: u8,
    pub battery: u8,
    /// bit0 charging, bit1 low power mode.
    pub power: u8,
    pub festival: u8,
    pub mode: u8,
    pub field_kind: u8,
    /// Which of `power`, `mode`, `field_kind` the host actually supplied (`ENV_KNOWN_*`): their value 0 is a real
    /// value, so an all-zero env must not read as "letters, not charging, default field". Bits 3–7 are ignored.
    pub known: u8,
}

/// `Env::known` bit for `power` (`MKD_ENV_KNOWN_POWER`).
pub const ENV_KNOWN_POWER: u8 = 1;
/// `Env::known` bit for `mode` (`MKD_ENV_KNOWN_MODE`).
pub const ENV_KNOWN_MODE: u8 = 2;
/// `Env::known` bit for `field_kind` (`MKD_ENV_KNOWN_FIELD`).
pub const ENV_KNOWN_FIELD: u8 = 4;

impl Env {
    /// The value code on the axis with `HINT.env_axes` bit `bit`.
    pub(crate) const fn value_on(&self, bit: u8) -> u8 {
        match bit {
            0 => self.daypart,
            1 => self.season,
            2 => self.weather,
            3 => self.temp,
            4 => self.battery,
            5 if self.known & ENV_KNOWN_POWER != 0 => (self.power & 1) + 1,
            6 => self.festival,
            7 if self.known & ENV_KNOWN_MODE != 0 => self.mode + 1,
            8 if self.known & ENV_KNOWN_FIELD != 0 => self.field_kind + 1,
            _ => 0,
        }
    }
}

/// One `ASST` entry (THM.md §5.3): assets live beside the THM, by hash.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AssetRef {
    pub kind: u8,
    pub slot: u8,
    pub byte_len: u32,
    pub w_px: u16,
    pub h_px: u16,
    pub sha256: [u8; 32],
}

/// The theme's own type (C9): the `ASST` font it is cut from and where the `FONT` atlas (`GLYPH_RUN atlas_id 2`) is
/// used.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FontUse {
    pub asset: u16,
    pub legends: bool,
    pub candidates: bool,
}
