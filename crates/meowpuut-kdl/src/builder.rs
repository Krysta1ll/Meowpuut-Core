//! Mew `@meow 8.0 for keyboard.theme` (plus `@meow <=6.0` / `theme.json` adapter) -> `MDL1` builder.
//!
//! All five built-in skins (`current`, `classic`, `pixel`, `centenary`, `glyph`) and all imported
//! `@meow 8.0` themes go through `meowpuut_script::bake_theme_for_kdl` and this builder.


use std::sync::{Arc, Mutex, PoisonError};

use meowpuut_script::ast::BlockName;
use meowpuut_script::check::ShaderPoint;
use meowpuut_script::diag::Code;
use meowpuut_script::drawlist::view_eval::{FieldEmitter, FieldFrame, ViewEnv};
use meowpuut_script::drawlist::*;
use meowpuut_script::shade::{Emitted, LiveReads, Target};
use meowpuut_script::theme_keys::{self, Kdl};
use meowpuut_script::{bake_key_views_for_kdl, bake_theme_for_kdl, Expanded, ParamOverrides, ParamValue};

use crate::builtins::{builtin, candidate_palette_slug, BuiltinSkin};
use crate::legends;
use crate::system_text;

pub mod cells;
mod chassis;
mod chassis_assets;
mod compile;
mod day;
mod emit;
mod motifs;
mod flash;
mod gates;
#[cfg(feature = "motion-decode")]
pub mod motion_decode;
mod font;
mod geometry;
mod glyph;
mod model;
mod modl;
mod motion;
mod rigs;
mod scenes;
#[cfg(feature = "strip")]
pub mod strip;
mod touch;
mod ugc;

use chassis::{emit_circadian, emit_layers};
use motifs::emit_motifs;
use emit::*;
use font::{themed_text, Role};
use glyph::*;
use touch::*;
pub use font::{bake_face, standard_codepoints, FontCompileError, ThmFont};
pub use compile::{CancelCheck, 
    build_keyboard_thm, build_keyboard_thm_env, builtin_thm, compile_builtin_thm, compile_thm, compile_thm_with_font, model_round_trip, thm_model_count, thm_snapshot,
    CompiledThm, take_view_misses, ThmBuildError, ThmCompileError, ThmCompileOptions, VIEW_BOXES,
};
pub(crate) use compile::layout_body;
pub use day::check_day;
pub use flash::{measure_list, measure_lists, motion_laps, Budget, FlashMeter, FlashReport, MeterError, MotionWatch, Verdict, AREA_SHARE as FLASH_AREA_SHARE, WORK_CAP as FLASH_WORK_CAP};
pub use gates::{contrast_ratio, Gate, MotionFrame, MotionMeasure, MAX_FLASHES_PER_S, MIN_CONTRAST};
pub(crate) use gates::{busiest_second_dark, FLASH_STEP};
pub use model::{Env, ENV_KNOWN_FIELD, ENV_KNOWN_MODE, ENV_KNOWN_POWER};
pub use emit::cats::{built_cats, BuiltCat, CatSeat};
pub use motion::Motion;
pub use geometry::{build_thm, layout_state, layout_theme_of_thm, BridgeError, BuildParams, BuildThmError, KeyFace};
pub use glyph::{
    glyph_eclipse, glyph_event, glyph_event_from_wire, glyph_field_emitter, glyph_hide, glyph_release, glyph_show,
    glyph_world_count, GlyphEvent,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum KeyRole {
    Character = 0,
    Utility = 1,
    Accent = 2,
    Space = 3,
    /// The expanded page of words: its tabs (the open one is `TabOn`), the box the words lie in (`Panel`), and the word
    /// under a finger (`WordOn` the one the space bar takes). The words themselves are candidates lying in the `Panel`.
    Tab = 4,
    TabOn = 5,
    Word = 6,
    WordOn = 7,
    Panel = 8,
}

impl KeyRole {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Utility,
            2 => Self::Accent,
            3 => Self::Space,
            4 => Self::Tab,
            5 => Self::TabOn,
            6 => Self::Word,
            7 => Self::WordOn,
            8 => Self::Panel,
            _ => Self::Character,
        }
    }
}

#[derive(Clone, Debug)]
pub struct KeyMetric {
    pub id: String,
    pub label: String,
    /// The swipe-tone mark or nine-key digits: a small mark in the top-right corner.
    pub hint: String,
    /// The Pinyin reading under a Zhuyin letter (or a Cangjie / Shuangpin reading): a line at the cap's foot, the letter
    /// raised above it, breathing on the list's clock. Empty: none.
    pub pinyin_hint: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub corner_radius: f32,
    pub row: u16,
    pub col: u16,
    pub role: KeyRole,
    pub icon_id: u8,
    pub has_menu_dot: bool,
    pub dimmed: bool,
    /// Legend size in points from the layout (iOS `KeyboardKey.fontSize`); 0 = per-role size.
    pub label_pt: f32,
}

#[derive(Clone, Debug)]
pub struct CandidateItem {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub selected: bool,
    /// Status text (input mode) in the secondary ink rather than a candidate word.
    pub secondary: bool,
}

/// A key's turn and stacking on a solved page (`MLY1` key record: `angle`, `z`, `legend_mode`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KeyTurn {
    /// Radians, clockwise, about the key's centre.
    pub angle: f32,
    /// Drawn in ascending z (slot order within one z): a key placed over its neighbours is drawn over them.
    pub z: u16,
    /// `legend: follow`: the legend turns with the cap; otherwise it stays upright.
    pub legend_follow: bool,
}

/// Where the layout resolved put a cat (`MLY1` `MLYCat`, `LAYOUT.md` §3): canvas centre, canvas height, turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CatPlace {
    pub cx: f32,
    pub cy: f32,
    pub size: f32,
    pub rot: f32,
}

#[derive(Clone, Debug)]
pub struct LayoutState {
    pub view_w: f32,
    pub view_h: f32,
    pub scale: f32,
    pub bar_x: f32,
    pub bar_y: f32,
    pub bar_w: f32,
    pub bar_h: f32,
    pub grid_rows: u16,
    pub grid_cols: u16,
    pub dark: bool,
    pub high_contrast: bool,
    pub reduce_motion: bool,
    pub opaque: bool,
    pub palette_index: u8,
    pub glass_shape_override: u8,
    pub effects_tier: u8,
    pub glyph_scene: u8,
    pub keys: Vec<KeyMetric>,
    pub candidates: Vec<CandidateItem>,
    /// Key whose press balloon is shown (touch-down state; the list is rebuilt on down/up only).
    pub popup_key: Option<u16>,
    /// Ambient / 字景 arrival clock in milliseconds (`0.0` at t=0).
    pub clock_ms: f32,
    /// The bar's chevron can act (iOS `CandidateRegionView.chevron` `enabled`): full ink when true.
    pub chevron_enabled: bool,
    /// The centre of the host's expand key (its hit target, both apps' `CandidateRegionLayout.chevron`): the bar's
    /// chevron is drawn there. The host moves the key with a solved glass (`withGlass`), which Core cannot tell from
    /// the bar's rectangle alone. `None` (a build with no host bar: the goldens, the reference raster) places it as
    /// the default bar does (`emit::bar::chevron_center`); a solved page's `geometry` wins over both.
    pub chevron_at: Option<(f32, f32)>,
    /// 字景 journey distance in engine units (iOS `GlyphBackdrop.journeyDistance()`): picks the place
    /// and the horizontal scroll phase within its leg.
    pub glyph_distance: i64,
    /// 字景's horizon for the places framed on the skyline, in points from the view's top (Android 26A035 lays its
    /// idle row in the sky with `rows[0] - 27/2 - 1`); 0 = Core's own, just under the bar's top (iOS 1.3.0).
    pub glyph_horizon: f32,
    /// The field being typed in is sensitive (`MKDBuildInput.flags` bit4, `MDL1.md` §13.2; LANGUAGE.md §8.6): the
    /// list shows no click position (no hit ring, no spring or ripple from hits, no hit-point particle) and carries
    /// no `REACT`.
    pub sensitive: bool,
    /// The wall-clock hour, 0..24, for `surface { circadian }`; the host rebuilds when it moves a little (a quarter
    /// hour is plenty). Default noon.
    pub hour: f32,
    /// The wall-clock date (year, month, day), for the views that read `date.*`. The host sends a new minute only when
    /// [`views_read_clock`] says the theme draws with it.
    pub date: (u16, u8, u8),
    /// The layout's own seats for 米米莫 and 莫莫 (`cat X: place | anchor`); `None` = the theme's arrangement.
    pub cats: [Option<CatPlace>; 2],
    /// The host's own platter shows above the keyboard and rounds the corners there (iOS keeps a band of its grey over
    /// a third-party keyboard, inside its corners, and clips the extension to its window): above zero, the deck's top
    /// corners are square and the deck's top this many points fades into the platter, so there is one frame, not two.
    /// The bar, the keys and the cats keep their full strength. 0 = the deck as the theme draws it.
    pub platter_fade: f32,
    /// Host-bound local image slots of a `keyboard.theme` (`L§9.5`; empty for themes without images).
    pub images: meowpuut_script::host::ImageSlotTable,
    /// The page's solved geometry (`mkd_layout_resolve`, plan C3). When present the chevron and 字景's row centres
    /// are read from it instead of being recomputed from the theme and the host's key metrics.
    pub geometry: Option<std::sync::Arc<crate::layout::Layout>>,
    /// The text size of each candidate, parallel to `candidates` (a solved page gives it: the status cell is smaller);
    /// empty or 0: the size the cell's height implies.
    pub candidate_label_pt: Vec<f32>,
    /// The turn of each candidate, in radians clockwise about its centre, parallel to `candidates` (a cell on an arc
    /// follows the tangent); empty or 0: upright.
    pub candidate_angle: Vec<f32>,
    /// Each key's turn and z, parallel to `keys` (a solved page with `place … rot` or `z`); empty: every key upright,
    /// drawn in slot order.
    pub key_turns: Vec<KeyTurn>,
    /// The host's own keys breathe their Pinyin readings (iOS `KeyCapView`, 0.65 / 0.9 ↔ 1 over 4 s), so Core's do
    /// too. False: the host draws them still (Android `KeysView`, 85 % of the legend's ink, all of it when opaque),
    /// and Core draws them so, with no `ANIM_AMBIENT` that would keep the list redrawing.
    pub pinyin_breathes: bool,
}

impl LayoutState {
    /// A solved page whose request asked for no cats (MLI1 flags bits 1–2 clear): the theme's own cats are not drawn
    /// either. A page that merely has no seat on its bar (a column bar) is not this: its cats find a free seat.
    pub fn cats_hidden(&self) -> bool {
        self.cats_wanted() == [false, false]
    }

    /// Which of 米米莫 and 莫莫 the request asked for (MLI1 flags bit1 and bit2); a layout that was not solved wants both.
    pub fn cats_wanted(&self) -> [bool; 2] {
        match self.geometry.as_ref().and_then(|g| g.input.as_ref()) {
            Some(i) => [i.flags & crate::layout::mli::FLAG_MIMIMO != 0, i.flags & crate::layout::mli::FLAG_MOMO != 0],
            None => [true; 2],
        }
    }

    /// How thick the bar is: the cats scale with the glass's thickness, which is its width on a column bar.
    pub fn bar_thickness(&self) -> f32 {
        self.bar_w.min(self.bar_h)
    }
}

impl Default for LayoutState {
    fn default() -> Self {
        Self {
            view_w: 402.0,
            view_h: 297.0,
            scale: 3.0,
            bar_x: 4.0,
            bar_y: 34.0,
            bar_w: 394.0,
            bar_h: 46.0,
            grid_rows: 4,
            grid_cols: 10,
            dark: false,
            high_contrast: false,
            reduce_motion: false,
            opaque: false,
            palette_index: 0,
            glass_shape_override: 0,
            effects_tier: 1,
            glyph_scene: 0,
            keys: Vec::new(),
            candidates: Vec::new(),
            popup_key: None,
            clock_ms: 0.0,
            chevron_enabled: true,
            chevron_at: None,
            glyph_distance: 0,
            glyph_horizon: 0.0,
            sensitive: false,
            hour: 12.0,
            date: (2026, 1, 1),
            cats: [None; 2],
            platter_fade: 0.0,
            images: meowpuut_script::host::ImageSlotTable::empty(),
            geometry: None,
            candidate_label_pt: Vec::new(),
            candidate_angle: Vec::new(),
            key_turns: Vec::new(),
            pinyin_breathes: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct TonePalette {
    /// Deck gradient stops along `deck_angle_deg` (2..=8).
    deck: Vec<GradStop>,
    deck_angle_deg: f32,
    bar_bg: u32,
    ink: u32,
    ink_sec: u32,
    pill_top: u32,
    pill_bot: u32,
    pill_text: u32,
    pill_rim: u32,
    key_char: u32,
    key_char_bot: u32,
    key_util: u32,
    key_util_bot: u32,
    /// Space bar fill; `None` draws it like a character key.
    key_space: Option<u32>,
    /// Top sheen (fades out by `ThemeModel.sheen_depth`) and outer edge hairline colours.
    key_sheen: Option<u32>,
    /// Press balloon fill and outline; fill `None` = the character key colour, opaque.
    balloon: Option<u32>,
    balloon_edge: Option<u32>,
    key_edge: Option<u32>,
    key_text: u32,
    key_border: u32,
    accent: u32,
    accent_bot: u32,
    /// `None`: the theme drew its own keys without naming a pressed colour, so a pressed key is its own face
    /// dimmed (iOS UGC `KeyCapView.setPressed`: plate opacity 0.86), never the system grey.
    key_pressed: Option<u32>,
    wash: Option<u32>,
}

impl TonePalette {
    fn default_light() -> Self {
        Self {
            deck: vec![GradStop { color: 0xE2E3E8FF, t: 0.0 }, GradStop { color: 0xD9D2D4FF, t: 1.0 }],
            deck_angle_deg: 180.0,
            bar_bg: 0xF2EAEBFF,
            ink: 0x3A3334FF,
            ink_sec: 0x7A7072FF,
            pill_top: 0xAB8689FF,
            pill_bot: 0x946D71FF,
            pill_text: 0xFFFFFFFF,
            pill_rim: 0xFFFFFFFF,
            key_char: 0xFFFFFFFF,
            key_char_bot: 0xFFFFFFFF,
            key_util: 0xDDD9DFFF,
            key_util_bot: 0xDDD9DFFF,
            key_space: None,
            key_sheen: None,
            balloon: None,
            balloon_edge: None,
            key_edge: None,
            key_text: 0x000000FF,
            key_border: 0xFFFFFFCC,
            accent: 0x946D71FF,
            accent_bot: 0x946D71FF,
            key_pressed: Some(0xDCDBE3FF),
            wash: None,
        }
    }

    fn default_dark() -> Self {
        Self {
            deck: vec![GradStop { color: 0x373737FF, t: 0.0 }, GradStop { color: 0x262528FF, t: 1.0 }],
            deck_angle_deg: 180.0,
            bar_bg: 0x3A302CFF,
            ink: 0xF5EFE9FF,
            ink_sec: 0xCCC2BAFF,
            pill_top: 0xA88D8CFF,
            pill_bot: 0x8C716FFF,
            pill_text: 0xFFFFFFFF,
            pill_rim: 0xFFFFFFFF,
            key_char: 0x5E5D63FF,
            key_char_bot: 0x5E5D63FF,
            key_util: 0x3C3B40FF,
            key_util_bot: 0x3C3B40FF,
            key_space: None,
            key_sheen: None,
            balloon: None,
            balloon_edge: None,
            key_edge: None,
            key_text: 0xFFFFFFFF,
            key_border: 0xFFFFFF29,
            accent: 0x8C716FFF,
            accent_bot: 0x8C716FFF,
            key_pressed: Some(0x7B7A80FF),
            wash: None,
        }
    }
}

#[derive(Clone, Debug)]
struct CustomShader {
    opacity_u8: u8,
    msl: String,
    agsl: String,
    glsl: String,
}

impl CustomShader {
    fn from_emitted(s: Emitted, uses: &[meowpuut_script::expand::ShaderUse]) -> Self {
        let block = if s.point == ShaderPoint::Deck { BlockName::DeckShader } else { BlockName::CapShader };
        let opacity = uses.iter().find(|u| u.block == block).and_then(|u| u.opacity.as_deref());
        let opacity_u8 = opacity.map_or(255, |o| {
            let pct: f64 = o.strip_suffix('%').and_then(|p| p.parse().ok()).expect("expander prints `N%`");
            (pct.clamp(0.0, 100.0) * 2.55).round() as u8
        });
        Self { opacity_u8, msl: s.msl, agsl: s.agsl, glsl: s.glsl }
    }
}

#[derive(Clone, Debug)]
struct ThemeModel {
    material: String,
    material_strength: f32,
    /// The written strength up to 150 % (iOS `materialStrength`, default 1): the texture of
    /// `metal`, `leather` and `paper`.
    material_ms: f32,
    glass_shape: String,
    glass_strength: String,
    deck_corner: String,
    deck_radius: f32,
    glyph_scene: Option<usize>,
    glyph_deep: bool,
    /// `surface { seam: top <pt> bottom <pt> }`: how far 字景's paper thins into the host at each edge.
    glyph_seam: (f32, f32),
    /// `keycap { legend: bits <pt> }`: hand-cut pixel legends at this bit size, haloed in paper (0 = type).
    legend_bit: f32,
    /// `keycap { space: rule }`: the space bar is a rule with turned-up ends.
    space_rule: bool,
    /// `keycap { return: plate }`: the return key is a stepped plate in the accent.
    return_plate: bool,
    cat_seating: String,
    cat_art: String,
    light: TonePalette,
    dark: TonePalette,
    key_shape: ShapeKind,
    key_open: bool,
    key_rim: String,
    key_profile: String,
    /// `keycap { style: r <pt> }` (theme.json `cornerRadius`): the theme's own corner, which no layout radius
    /// overrides. `None`: the layout's radius for round keys, else [`KEY_RADIUS`].
    key_radius: Option<f32>,
    key_opacity: f32,
    key_shadow: f32,
    key_shadow_blur: f32,
    /// Fraction of the key height the palette's `sheen` fades over.
    sheen_depth: f32,
    /// Width of the palette's `edge` hairline drawn just outside the plate.
    edge_w: f32,
    key_border_w: f32,
    press_style: u8,
    sculpt_depth: f32,
    skirt_light: Option<u32>,
    skirt_dark: Option<u32>,
    bevel_light: Option<u32>,
    bevel_dark: Option<u32>,
    hallmark: Option<(String, u32, u32)>,
    sink_depth: f32,
    stiffness: f32,
    damping: f32,
    ripple: f32,
    tilt: f32,
    press_effect: u8,
    particle_kind: u8,
    particle_density: f32,
    font_family: u8,
    deck_shader_kind: u8,
    deck_shader_speed: f32,
    deck_shader_intensity: f32,
    deck_shader_scale: f32,
    /// `keycap { style: shadowDx / shadowDy / shadowColor }` (C6 #5): the shadow's offset (default 0, 1) and colour.
    key_shadow_dx: f32,
    key_shadow_dy: f32,
    key_shadow_color: Option<(u32, u32)>,
    /// `keycap { style: legendOnFace }`: legends centre on the face above the skirt, not on the whole key.
    legend_on_face: bool,
    /// `keycap { sculpt: … }` (C7b; `MODL` schema 2): legend style (0 flat, 1 debossed, 2 embossed, 3 glowing), ornament
    /// (0 none, 1 catEars, 2 cornerRivets, 3 scallop, 4 gemFacet), the light's angle in degrees and the subsurface glow.
    legend_style: u8,
    /// `keycap { artisan <target> { motif … accent … resin … } }`, at most 16 (`ugc_schema::MAX_ARTISAN_CAPS`).
    artisans: Vec<Artisan>,
    /// `keycap { spatial: … }` (C7b): the keyboard-wide gradient, zone rule, jitter and hand-drawn rim.
    spatial: Option<Spatial>,
    ornament: u8,
    light_angle: f32,
    subsurface: f32,
    /// Set by the emitter when the views it is handed (live ones, in a THM build) make the list version 3: not part of
    /// the theme, never on the wire.
    list_v3: bool,
    /// Set by `compile::snapshot()` when rendering the static `SNAP` v≤2 fallback: declarative v3 extensions
    /// (`ops`, v3 `keyLight`/`triggers`, dynamic `rigs`/`scene`) downgrade to rest geometry, while opaque `view`
    /// sub-lists still make `list_v3 = true` and trigger `ThmCompileError::SnapshotVersion` if they use v3 ops.
    v2_snapshot: bool,
    /// `view keycap` drawn for each key of the layout, in key order (C6 #2); baked with the layout.
    key_views: Vec<Vec<u8>>,
    /// `keycap { override <target> { … } }`, in declaration order (C6 #8).
    key_overrides: Vec<KeyOverride>,
    /// `surface { deckShaderLayer: overBackdrop }`: the deck shader draws above the backdrop view (C6 #14).
    deck_shader_over_backdrop: bool,
    /// `surface { overlayLayer: belowPopup }`: the overlay view draws under the cats and the press balloon (C6 #14).
    overlay_below_popup: bool,
    custom_deck_shader: Option<CustomShader>,
    /// What the deck shader reads of the page and the presses (`FIELD`); never in a THM, which is refused with it.
    deck_shader_live: Option<LiveReads>,
    custom_cap_shader: Option<CustomShader>,
    backdrop_mdl: Option<Vec<u8>>,
    overlay_mdl: Option<Vec<u8>>,
    /// `surface { barStyle }`: `capsule`, `platen`, `lcd`, `scroll` or `liquidIsland`.
    bar_style: String,
    /// `surface { barGlass: opacity … border … }`.
    bar_opacity: Option<f32>,
    bar_border: Option<f32>,
    /// `surface { shader: … #L / #D }`: the built-in shader's tint (light, dark).
    shader_tint: Option<(u32, u32)>,
    /// `keycap { popup }`.
    popup: PopupStyle,
    /// `effects { popups }`: the press balloon is shown.
    popups: bool,
    /// `effects { press }` colour (light, dark), intensity and length.
    press_color: Option<(u32, u32)>,
    press_intensity: f32,
    press_ms: f32,
    /// `effects { keyLight }`: kind (0 = none), colour, intensity and decay.
    key_light: u8,
    key_light_color: Option<(u32, u32)>,
    key_light_intensity: f32,
    key_light_ms: f32,
    /// `effects { triggers }`: `carriageSweep` on return, `wideRipple` on space.
    return_trig: u8,
    space_trig: u8,
    /// `type { font }` / `theme.json` `typography`: legend weight (`TEXT` 0..=3; `None` = regular,
    /// semibold on the accent key), case and size factors (`keyScale` on character keys, else `utilityScale`).
    font_weight: Option<u8>,
    font_case: LegendCase,
    key_scale: f32,
    utility_scale: f32,
    candidate_scale: f32,
    /// What the draw list needs from `layout {}` (C4a/C4b).
    layout: model::Layout,
    /// The MDL1 v3 ops the theme asks for (C5a/C5b).
    ops: model::Ops,
    /// Sounds, haptics and cues (C8): `FEEL`.
    feel: model::Feel,
    /// What the theme says for `HINT` (C8).
    hint: model::Hint,
    /// Tones worn by env (C8).
    env_picks: Vec<model::EnvPick>,
    /// Image, sound, font and motionBg references (C5a/C8/C9): `ASST`.
    assets: Vec<model::AssetRef>,
    /// The theme's own type (C9).
    font: Option<model::FontUse>,
    /// `layers { … }` (C7a): the deck's vector decoration.
    layers: Vec<chassis::Layer>,
    /// `motifs { … }` (C7a): the deck's parametric motifs.
    motifs: Vec<motifs::Motif>,
    /// `surface { circadian }` (C7a).
    circadian: Option<chassis::Circadian>,
    /// `surface { leftEnd / rightEnd / spaceMark }` (C7a).
    left_end: Option<chassis_assets::ImagePiece>,
    right_end: Option<chassis_assets::ImagePiece>,
    space_mark: Option<chassis_assets::ImagePiece>,
    /// `surface { motionBg }` (C7a).
    motion_bg: Option<chassis_assets::MotionBg>,
    /// `rigs { … }` (C7b): the deck's mechanical rigs.
    rigs: Vec<rigs::Rig>,
    /// `effects { scene: … }` (C7b): the deck's living scene.
    scene: Option<scenes::Scene>,
    /// `cats: … scale … offset …`: the theme's size and sideways shift for the perched cats (`emit::cats::CatTweak`).
    cat_tweak: emit::CatTweak,
    /// How the theme's own keys answer a touch. Not in a THM.
    touch: Touch,
    /// `view popover`, as `key_views`.
    popover_views: Vec<Vec<u8>>,
    /// Lines the draw list leaves out, with why (`W-KDL-002`).
    undrawn: Vec<Undrawn>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LegendCase {
    Auto,
    Upper,
    Lower,
}

/// One `keycap { artisan <target> { … } }`: a resin cap with a motif in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Artisan {
    pub target: String,
    /// Index into `motifs::MOTIF_KINDS`.
    pub motif: u8,
    pub accent: (u32, u32),
    pub resin: f32,
}

/// `keycap { spatial: … }` (`@meow 6.0` `UgcKeySpatial`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Spatial {
    /// 0 none, 1 horizontal, 2 vertical, 3 radial, 4 diagonal.
    pub mode: u8,
    pub stops_light: Vec<u32>,
    pub stops_dark: Vec<u32>,
    pub strength: f32,
    /// 0 none, 1 checkerboard, 2 splitHands, 3 homeRow, 4 vowels, 5 columnStripe, 6 outerFrame.
    pub zone: u8,
    pub zone_fill: Option<(u32, u32)>,
    pub jitter_angle: f32,
    pub jitter_radius: f32,
    /// 0 none, 1 pencilDouble, 2 inkBleed, 3 stitchStamp.
    pub hand: u8,
}

/// One `keycap { override <target> { … } }` (C6 #8): what its target's keys wear instead of the theme's.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct KeyOverride {
    pub target: String,
    pub fill: Option<(u32, u32)>,
    /// The bottom of a `fill A -> B` gradient.
    pub fill_to: Option<(u32, u32)>,
    pub text: Option<(u32, u32)>,
    pub border: Option<(u32, u32)>,
    pub glow: Option<(u32, u32)>,
    pub radius: Option<f32>,
}

/// `keycap { popup: … }`: the press balloon's own colours (light, dark).
#[derive(Clone, Debug, Default)]
struct PopupStyle {
    fill: Option<(u32, u32)>,
    text: Option<(u32, u32)>,
    border: Option<u32>,
}

/// One theme setting the keyboard draw list does not draw yet ([`Undrawn::CODE`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Undrawn {
    pub block: &'static str,
    /// The expanded line, or the block's name for a whole list block.
    pub line: String,
    pub why: &'static str,
}

impl Undrawn {
    pub const CODE: Code = Code::WKdl002;
}

/// A keyboard draw list and the theme settings it leaves out.
#[derive(Debug)]
pub struct Built {
    pub mdl: Vec<u8>,
    pub undrawn: Vec<Undrawn>,
    /// What the draw list left out to stay in its budget (C7); `None` when it drew everything it was given.
    pub over_budget: Option<String>,
}

impl Default for ThemeModel {
    fn default() -> Self {
        Self {
            material: "glass".into(),
            material_strength: 0.68,
            material_ms: 1.0,
            glass_shape: "capsule".into(),
            glass_strength: "balanced".into(),
            deck_corner: "rounded".into(),
            deck_radius: 27.0,
            glyph_scene: None,
            glyph_deep: true,
            glyph_seam: (0.0, 0.0),
            legend_bit: 0.0,
            space_rule: false,
            return_plate: false,
            cat_seating: "perched".into(),
            cat_art: "sculpted".into(),
            light: TonePalette::default_light(),
            dark: TonePalette::default_dark(),
            key_shape: ShapeKind::Squircle,
            key_open: false,
            key_rim: "hairline".into(),
            key_profile: "flat".into(),
            key_radius: None,
            key_opacity: 0.68,
            key_shadow: 0.22,
            key_shadow_blur: 1.5,
            sheen_depth: 0.0,
            edge_w: 0.0,
            key_border_w: 0.8,
            press_style: 0,
            sculpt_depth: 0.0,
            skirt_light: None,
            skirt_dark: None,
            bevel_light: None,
            bevel_dark: None,
            hallmark: None,
            sink_depth: 0.0,
            stiffness: 260.0,
            damping: 0.72,
            ripple: 0.0,
            tilt: 0.0,
            press_effect: 0,
            particle_kind: 0,
            particle_density: 1.0,
            font_family: 0,
            deck_shader_kind: 0,
            deck_shader_speed: 1.0,
            deck_shader_intensity: 1.0,
            deck_shader_scale: 1.0,
            key_shadow_dx: 0.0,
            key_shadow_dy: 1.0,
            key_shadow_color: None,
            legend_on_face: false,
            legend_style: 0,
            artisans: Vec::new(),
            spatial: None,
            ornament: 0,
            light_angle: 315.0,
            subsurface: 0.0,
            list_v3: false,
            v2_snapshot: false,
            key_views: Vec::new(),
            key_overrides: Vec::new(),
            deck_shader_over_backdrop: false,
            overlay_below_popup: false,
            custom_deck_shader: None,
            deck_shader_live: None,
            custom_cap_shader: None,
            backdrop_mdl: None,
            overlay_mdl: None,
            bar_style: "capsule".into(),
            bar_opacity: None,
            bar_border: None,
            shader_tint: None,
            popup: PopupStyle::default(),
            popups: true,
            press_color: None,
            press_intensity: 1.0,
            press_ms: 260.0,
            key_light: 0,
            key_light_color: None,
            key_light_intensity: 1.0,
            key_light_ms: 420.0,
            return_trig: 0,
            space_trig: 0,
            font_weight: None,
            font_case: LegendCase::Auto,
            key_scale: 1.0,
            utility_scale: 1.0,
            candidate_scale: 1.0,
            layout: model::Layout::default(),
            ops: model::Ops::default(),
            feel: model::Feel::default(),
            hint: model::Hint::default(),
            env_picks: Vec::new(),
            assets: Vec::new(),
            font: None,
            layers: Vec::new(),
            motifs: Vec::new(),
            circadian: None,
            left_end: None,
            right_end: None,
            space_mark: None,
            motion_bg: None,
            rigs: Vec::new(),
            scene: None,
            cat_tweak: emit::CatTweak::NONE,
            touch: Touch::default(),
            popover_views: Vec::new(),
            undrawn: Vec::new(),
        }
    }
}

/// What is wrong with one expanded `keyboard.theme` line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineProblem {
    /// The line has no `key:` prefix.
    NoKey,
    /// The key is valid Mew but the keyboard builder does not draw it.
    UnknownKey(String),
    /// A word or value the builder does not implement or cannot parse.
    UnknownValue(String),
    /// The named word needs a value after it.
    MissingValue(&'static str),
    /// A rule of the language refused the line (`E-TNT-002`, `E-ENV-001`, …): its code and why.
    Rejected(Code, String),
}

fn with_alpha(c: u32, a: f32) -> u32 {
    (c & 0xFFFF_FF00) | ((a.clamp(0.0, 1.0) * 255.0).round() as u32)
}


/// Why a keyboard draw list could not be built.
#[derive(Debug)]
pub enum BuildError {
    UnknownBuiltin(String),
    /// `MKDLayoutState.palette_index` is outside the six `CandidatePalette` values.
    BadPaletteIndex(u8),
    /// The Mew front end rejected the script; the report carries zh-Hant diagnostics.
    Script(Box<meowpuut_script::Report>),
    /// The `@meow <=6.0` `theme.json` adapter input is not valid JSON or not an object.
    ThemeJsonNotObject,
    /// An expanded `keyboard.theme` line the builder cannot draw as written.
    ThemeLine { block: &'static str, line: String, problem: LineProblem },
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownBuiltin(id) => write!(f, "unknown built-in skin `{id}`"),
            Self::BadPaletteIndex(i) => write!(f, "palette_index {i} is not a CandidatePalette (0..=5)"),
            Self::Script(r) => {
                write!(f, "Mew front end rejected the theme ({} diagnostics)", r.diagnostics.len())?;
                r.diagnostics.first().map_or(Ok(()), |d| write!(f, ": {} {}", d.code, d.message))
            }
            Self::ThemeJsonNotObject => f.write_str("theme.json root is not an object"),
            Self::ThemeLine { block, line, problem } => write!(f, "{block} line `{line}`: {problem:?}"),
        }
    }
}

impl std::error::Error for BuildError {}

impl BuildError {
    /// The diagnostic code a theme author sees (`title_zh` is its zh-Hant title); `None` for a
    /// script report (it carries its own codes) and for host-side faults.
    pub fn code(&self) -> Option<Code> {
        match self {
            Self::ThemeLine { problem: LineProblem::Rejected(code, _), .. } => Some(*code),
            Self::ThemeLine { .. } => Some(Code::EKdl001),
            Self::UnknownBuiltin(_) | Self::BadPaletteIndex(_) | Self::Script(_) | Self::ThemeJsonNotObject => None,
        }
    }
}

/// Where the theme comes from. Built-ins and imported `@meow 8.0` scripts share one path.
pub enum ThemeSource<'a> {
    Builtin(&'a str),
    Meow { source: &'a str, params: &'a ParamOverrides },
    /// Compatibility adapter for `@meow <=6.0` themes already imported to `theme.json`.
    ThemeJson(&'a serde_json::Value),
}

/// Identity of one clock-independent Mew bake: SHA-256 over the source, the params and the image slots (a copy of
/// the source would stay with every entry), and the view it was baked for.
#[derive(Clone, PartialEq)]
struct BakeKey {
    digest: [u8; 32],
    env: (u32, u32, bool, bool),
}

impl BakeKey {
    fn of(source: &str, params: &ParamOverrides, layout: &LayoutState) -> Self {
        use sha2::Digest;
        /// Feeds `Debug` text to the hash as it is written, so a build allocates no string for it.
        struct Feed(sha2::Sha256);
        impl std::fmt::Write for Feed {
            fn write_str(&mut self, s: &str) -> std::fmt::Result {
                self.0.update(s.as_bytes());
                Ok(())
            }
        }
        let mut feed = Feed(sha2::Sha256::new());
        // Each part behind its length, so no two different (source, params) run together the same.
        feed.0.update((source.len() as u64).to_le_bytes());
        feed.0.update(source.as_bytes());
        std::fmt::Write::write_fmt(&mut feed, format_args!("{params:?}\u{0}{:?}", layout.images)).expect("hashing never fails");
        // A `view keycap` is drawn for each key where it lies, so what it baked holds for that layout only.
        if layout_dependent_views(source) {
            for k in &layout.keys {
                std::fmt::Write::write_fmt(&mut feed, format_args!("{:?}", (k.x, k.y, k.w, k.h, k.row, k.col, k.role as u8, k.dimmed, k.icon_id, &k.hint, k.label.len()))).expect("hashing never fails");
            }
        }
        if source.contains("box.bar") {
            std::fmt::Write::write_fmt(&mut feed, format_args!("{:?}", (layout.bar_y, layout.bar_h))).expect("hashing never fails");
        }
        if source.contains("box.typing") || source.contains("\"typing\"") {
            feed.0.update([u8::from(glyph::has_active_candidates(layout))]);
        }
        if views_read_clock(source) {
            std::fmt::Write::write_fmt(&mut feed, format_args!("{:?}", (minute_of_day(layout.hour), layout.date))).expect("hashing never fails");
        }
        Self { digest: feed.0.finalize().into(), env: (layout.view_w.to_bits(), layout.view_h.to_bits(), layout.dark, layout.reduce_motion) }
    }
}

/// Whether the source's views read the layout's keys: a `view keycap`, or any `thisKey`. What they draw then holds for
/// that layout only, so a bake is keyed on the keys and a THM does not precompile them.
pub(crate) fn layout_dependent_views(source: &str) -> bool {
    has_keycap_view(source) || source.contains("thisKey")
}

/// Whether what the source draws holds for one minute only. As text, which is conservative: a word in a comment counts.
pub fn views_read_clock(source: &str) -> bool {
    source.contains("clock.") || source.contains("date.")
}

fn minute_of_day(hour: f32) -> u16 {
    (hour.rem_euclid(24.0) * 60.0) as u16
}

/// Whether the theme's `backdrop` or `overlay` view reads the keys: `thisKey` anywhere but inside the `view keycap`
/// item. The item is found by the real parser (its span, so a brace in a string or a `view keycap {` in a comment
/// cannot move it); everything else is searched as text, which is conservative: a `thisKey` in a comment or a string
/// outside that item counts. A source that does not parse reads the keys.
pub(crate) fn overlay_views_read_keys(source: &str) -> bool {
    let Some(file) = meowpuut_script::parse(source).file else { return true };
    let mut outside = String::with_capacity(source.len());
    let mut at = 0usize;
    let mut spans: Vec<(usize, usize)> = file
        .items
        .iter()
        .filter_map(|i| match &i.kind {
            meowpuut_script::ast::ItemKind::View(v) if v.name.as_ref().is_some_and(|n| n.name == "keycap") => Some((i.span.start as usize, i.span.end as usize)),
            _ => None,
        })
        .collect();
    spans.sort_unstable();
    for (start, end) in spans {
        let (Some(head), true) = (source.get(at..start), end >= start) else { return true };
        outside.push_str(head);
        at = end;
    }
    let Some(tail) = source.get(at..) else { return true };
    outside.push_str(tail);
    outside.contains("thisKey")
}

/// Whether the source declares `view keycap`, with any blanks between the two words: what the item lexer takes (a
/// line's own blanks, `\r` and U+00A0 among them; a newline or a comment between them is not a view head).
pub fn has_keycap_view(source: &str) -> bool {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    source.match_indices("view").any(|(at, word)| {
        let before = source[..at].chars().next_back();
        let after = &source[at + word.len()..];
        let rest = after.trim_start_matches(|c: char| c != '\n' && c.is_whitespace());
        before.is_none_or(|c| !ident(c)) && rest.len() < after.len() && rest.starts_with("keycap") && !rest["keycap".len()..].starts_with(ident)
    })
}

/// At most `cap` values by key, least recently used first: a hit moves to the end, a new key past `cap` pushes out
/// the front.
struct Lru<K, V> {
    entries: Vec<(K, V)>,
    cap: usize,
}

impl<K: PartialEq, V> Lru<K, V> {
    const fn new(cap: usize) -> Self {
        Self { entries: Vec::new(), cap }
    }

    fn get(&mut self, key: &K) -> Option<&V> {
        let i = self.entries.iter().position(|(k, _)| k == key)?;
        let entry = self.entries.remove(i);
        self.entries.push(entry);
        self.entries.last().map(|(_, v)| v)
    }

    fn put(&mut self, key: K, value: V) {
        // Two threads may bake the same theme at once: the later one replaces, never doubles.
        self.entries.retain(|(k, _)| *k != key);
        if self.entries.len() == self.cap {
            self.entries.remove(0);
        }
        self.entries.push((key, value));
    }

    fn clear(&mut self) {
        // Not `clear()` alone: the emptied capacity would stay with the process.
        self.entries = Vec::new();
    }

    fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Baked themes. A touch down/up or live clock tick keeps the key.
static BAKED: Mutex<Lru<BakeKey, Baked>> = Mutex::new(Lru::new(BAKED_CAP));
/// Light + dark of the worn theme plus the theme being previewed/imported.
const BAKED_CAP: usize = 4;

/// One bake: the model, and whether its views draw differently at another clock (`ThemeMdlBake::views_use_clock`).
#[derive(Clone)]
struct Baked {
    model: Arc<ThemeModel>,
    views_use_clock: bool,
}

fn baked() -> std::sync::MutexGuard<'static, Lru<BakeKey, Baked>> {
    // A poisoned lock only means another bake panicked; the cached models are immutable.
    BAKED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Lets every baked Mew theme, THM model and 字景 world go (`mkd_release_bakes`: the keyboard went away, memory pressure, the IME is
/// destroyed). The next build of a theme bakes it again; what it draws is the same.
pub fn release_bakes() {
    baked().clear();
    plates().clear();
    compile::release_thm_caches();
    glyph_release();
}

/// How many baked Mew themes are held (at most four), for hosts' memory probes and tests; THM models are
/// [`thm_model_count`].
#[must_use]
pub fn baked_count() -> usize {
    baked().len()
}

/// Evaluates a Mew `@meow 8.0` scene / deco / theme `view` script (`draw.field` / 字景 views
/// included) directly into validated `MDL1` bytes.
pub fn eval_view_to_mdl1(
    source: &str,
    host_override: Option<&str>,
    params: &ParamOverrides,
    view_name: Option<&str>,
    env: &ViewEnv,
) -> Result<Vec<u8>, BuildError> {
    let mut env = env.clone();
    if env.field_emitter.is_none() {
        env.field_emitter = Some(glyph_field_emitter());
    }
    meowpuut_script::bake_view_mdl(source, host_override, params, view_name, &env, BudgetCfg::KEYBOARD_THEME)
        .map(|out| out.value)
        .map_err(BuildError::Script)
}

fn view_env_for_layout(layout: &LayoutState, clock_ms: f32) -> ViewEnv {
    let minute = minute_of_day(layout.hour);
    let (year, month, day) = layout.date;
    let days = |m: u8, d: u8| meowpuut_script::drawlist::view_eval::days_since_1970(i32::from(year), i32::from(m), i32::from(d));
    ViewEnv {
        hour: (minute / 60) as u8,
        minute: (minute % 60) as u8,
        year,
        month,
        day,
        // 1970-01-01 was a Thursday; Sunday is 1.
        weekday: ((days(month, day) + 4).rem_euclid(7) + 1) as u8,
        day_of_year: (days(month, day) - days(1, 1) + 1) as u16,
        box_w: layout.view_w,
        box_h: layout.view_h,
        bar: [layout.bar_x, layout.bar_y, layout.bar_w, layout.bar_h],
        typing: glyph::has_active_candidates(layout),
        dark: layout.dark,
        reduce_motion: layout.reduce_motion,
        clock_ms,
        field_emitter: Some(glyph_field_emitter()),
        images: layout.images.clone(),
        keys: layout
            .keys
            .iter()
            .map(|k| meowpuut_script::drawlist::view_eval::ViewKey {
                x: k.x,
                y: k.y,
                w: k.w,
                h: k.h,
                row: k.row,
                col: k.col,
                role: k.role as u8,
                dimmed: k.dimmed,
                hint: !k.hint.is_empty(),
                name: key_name(k),
                head: [0.0; 4],
            })
            .collect(),
        ..ViewEnv::default()
    }
}

/// `KEY_NAME` of the box the open page's words lie in.
const PANEL_NAME: u8 = 12;

/// `thisKey.name` (`KEY_NAME`): what the key does, never what it says.
fn key_name(k: &KeyMetric) -> u8 {
    match (k.icon_id, k.role) {
        (0x80..=0x82, _) => k.icon_id as u8 - 0x80 + 3,
        (0x83, _) => 6,
        (0x84, _) | (_, KeyRole::Accent) => 2,
        (_, KeyRole::Space) => 1,
        (_, KeyRole::Tab) => 8,
        (_, KeyRole::TabOn) => 9,
        (_, KeyRole::Word) => 10,
        (_, KeyRole::WordOn) => 11,
        (_, KeyRole::Panel) => PANEL_NAME,
        // The keys with a bar to find without looking: F and J, the middle of the nine and of the digits.
        (_, KeyRole::Character) if matches!(k.label.as_str(), "f" | "j" | "F" | "J" | "JKL" | "5") => 7,
        _ => 0,
    }
}

struct ResolvedTheme {
    model: Arc<ThemeModel>,
    live_backdrop: Option<Vec<u8>>,
    live_overlay: Option<Vec<u8>>,
    plates: Plates,
}

fn bake_meow(source: &str, params: &ParamOverrides, layout: &LayoutState) -> Result<ResolvedTheme, BuildError> {
    let key = BakeKey::of(source, params, layout);
    let hit = baked().get(&key).cloned();
    let Baked { model, views_use_clock } = if let Some(hit) = hit {
        hit
    } else {
        let env = view_env_for_layout(layout, 0.0);
        let bake = bake_theme_for_kdl(source, params, &env).map_err(BuildError::Script)?.value;
        let mut model = ThemeModel::from_expanded(&bake.expanded, bake.shaders, bake.backdrop_mdl, bake.overlay_mdl)?;
        model.key_views = bake.key_views;
        if let Some(cells) = &mut model.touch.legend.cells {
            cells.size(params);
        }
        if let Some(drop) = &model.touch.popup {
            let cell = model.touch.legend.cells.as_ref().map(|c| c.cell);
            let mut env = view_env_for_layout(layout, 0.0);
            for (to, k) in env.keys.iter_mut().zip(&layout.keys) {
                to.head = drop.head(k, (layout.view_w, layout.view_h), cell);
            }
            model.popover_views = bake_key_views_for_kdl(source, params, &env, "popover").map_err(BuildError::Script)?.value;
        }
        let model = Arc::new(model);
        let baked_now = Baked { model, views_use_clock: bake.views_use_clock };
        baked().put(key.clone(), baked_now.clone());
        baked_now
    };
    // Views that never see the clock are the bake at 0 at every clock: no clock asked for, none evaluated again.
    if views_use_clock && !layout.reduce_motion {
        need_clock(VIEW_CLOCK_HZ);
    }
    let (live_backdrop, live_overlay) = if layout.clock_ms > 0.0 && views_use_clock {
        let env = view_env_for_layout(layout, layout.clock_ms);
        meowpuut_script::bake_theme_views_for_kdl(source, params, &env).map_err(BuildError::Script)?.value
    } else {
        (None, None)
    };
    let chosen = |panel| layout.candidates.iter().find(|c| c.selected && emit::in_panel(layout, c) == panel);
    let at = |name, w, h| plate_at(source, params, layout, &key, name, w, h);
    let plates = if model.touch.poses() {
        let pill = |panel| chosen(panel).map_or(Ok(None), |c| at("pill", c.w, c.h));
        Plates { bar: at("bar", layout.bar_w, layout.bar_h)?, pill: pill(false)?, panel_pill: pill(true)?, chevron: at("chevron", layout.bar_h, layout.bar_h)? }
    } else {
        Plates::default()
    };
    Ok(ResolvedTheme { model, live_backdrop, live_overlay, plates })
}

/// What the theme draws under the row of words: `view bar` in the bar's box, `view pill` in the chosen word's.
#[derive(Clone, Default)]
pub(crate) struct Plates {
    pub bar: Option<Arc<Vec<u8>>>,
    pub pill: Option<Arc<Vec<u8>>>,
    /// The same view for the chosen word of the panel over the keys.
    pub panel_pill: Option<Arc<Vec<u8>>>,
    /// `view chevron`, its origin in the middle of the key that opens the page of words.
    pub chevron: Option<Arc<Vec<u8>>>,
}

/// Plates by theme, view and size. Words of the same length share a size, so typing seldom meets a new one.
type PlateCache = Lru<(BakeKey, &'static str, u32, u32), Option<Arc<Vec<u8>>>>;
static PLATES: Mutex<PlateCache> = Mutex::new(Lru::new(PLATES_CAP));
const PLATES_CAP: usize = 16;

fn plates() -> std::sync::MutexGuard<'static, PlateCache> {
    // As [`baked`]: what is cached never changes.
    PLATES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn plate_at(source: &str, params: &ParamOverrides, layout: &LayoutState, theme: &BakeKey, name: &'static str, w: f32, h: f32) -> Result<Option<Arc<Vec<u8>>>, BuildError> {
    let key = (theme.clone(), name, w.to_bits(), h.to_bits());
    if let Some(hit) = plates().get(&key) {
        return Ok(hit.clone());
    }
    let env = ViewEnv { box_w: w, box_h: h, keys: Vec::new(), ..view_env_for_layout(layout, 0.0) };
    let plate = bake_key_views_for_kdl(source, params, &env, name).map_err(BuildError::Script)?.value.pop().map(Arc::new);
    plates().put(key, plate.clone());
    Ok(plate)
}

/// The host's 候選配色 setting is a plain parameter of the built-ins that declare `palette`;
/// index 0 (rose) is each script's default, so it adds no override.
fn builtin_layout_params(skin: &BuiltinSkin, layout: &LayoutState) -> Result<ParamOverrides, BuildError> {
    if !skin.candidate_palette || layout.palette_index == 0 {
        return Ok(ParamOverrides::default());
    }
    let slug = candidate_palette_slug(layout.palette_index).ok_or(BuildError::BadPaletteIndex(layout.palette_index))?;
    Ok(ParamOverrides { values: vec![("palette".into(), ParamValue::Choice(slug.into()))] })
}

fn resolve_theme(src: ThemeSource<'_>, layout: &LayoutState) -> Result<ResolvedTheme, BuildError> {
    match src {
        ThemeSource::Builtin(id) => {
            let skin = builtin(id).ok_or_else(|| BuildError::UnknownBuiltin(id.to_string()))?;
            bake_meow(skin.source, &builtin_layout_params(skin, layout)?, layout)
        }
        ThemeSource::Meow { source, params } => bake_meow(source, params, layout),
        ThemeSource::ThemeJson(v) => ThemeModel::from_theme_json(v)
            .map(|m| ResolvedTheme { model: Arc::new(m), live_backdrop: None, live_overlay: None, plates: Plates::default() })
            .ok_or(BuildError::ThemeJsonNotObject),
    }
}

/// Builds the keyboard `MDL1` draw list for one layout/state snapshot.
pub fn build_keyboard(src: ThemeSource<'_>, layout: &LayoutState) -> Result<Vec<u8>, BuildError> {
    build_keyboard_noting(src, layout).map(|b| b.mdl)
}

/// [`build_keyboard`] plus the theme settings the draw list does not draw yet (`W-KDL-002`),
/// for hosts that show them (the website studio, the importer).
pub fn build_keyboard_noting(src: ThemeSource<'_>, layout: &LayoutState) -> Result<Built, BuildError> {
    CLOCK_HZ.with(|c| c.set(0));
    let resolved = resolve_theme(src, layout)?;
    let (mdl, over_budget) = emit::emit_keyboard_noting(&resolved.model, layout, resolved.live_backdrop.as_deref(), resolved.live_overlay.as_deref(), &resolved.plates);
    Ok(Built { mdl, undrawn: resolved.model.undrawn.clone(), over_budget })
}

thread_local! {
    /// What the list last built on this thread needs from the host's clock ([`built_clock_hz`]).
    static CLOCK_HZ: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
}

/// A Mew theme `view` is drawn at the keyboard host's tick rate: `cart.rate`'s default for `keyboard.canvas`
/// (`docs/mew/HOSTS.md` §2.3). The legacy keyboards never ran theme views, so there is no other rate to keep.
const VIEW_CLOCK_HZ: u16 = 30;
/// The clock a clock-driven `view` reads is the host's clock modulo this (the `view` contract of Mew 8.0, `HOSTS.md`): a
/// loop of any other length jumps at the wrap once a period, and the flash gate can watch the whole of it.
const VIEW_CLOCK_PERIOD_MS: f32 = 12_000.0;
/// The depth ring's frames are 50 ms each (iOS `GlyphBackdrop.ring`, Android `GlyphRingView.FRAME_MS`).
const GLYPH_RING_CLOCK_HZ: u16 = 20;

fn need_clock(hz: u16) {
    CLOCK_HZ.with(|c| c.set(c.get().max(hz)));
}

/// How often the host must build again with a new `clock_ms` for the list last built on the calling thread to
/// stay live: 0 when nothing in it moves with the clock (the host then builds only when its input changes). List
/// animations (`ANIM_*` ops) run on the host's own display clock and are not counted here.
#[must_use]
pub fn built_clock_hz() -> u16 {
    CLOCK_HZ.with(std::cell::Cell::get)
}

/// Parses `@meow 8.0` param overrides from the same JSON shape `mpl_import_theme` accepts:
/// an object of numbers, booleans, enum strings or `[r, g, b, a]` arrays in `0..=1`.
/// `None` when the bytes are not such an object.
pub fn params_from_json(bytes: &[u8]) -> Option<ParamOverrides> {
    let mut out = ParamOverrides::default();
    if bytes.is_empty() {
        return Some(out);
    }
    let serde_json::Value::Object(map) = serde_json::from_slice(bytes).ok()? else { return None; };
    for (name, v) in map {
        let pv = match v {
            serde_json::Value::Number(n) => ParamValue::Num(n.as_f64()?),
            serde_json::Value::Bool(b) => ParamValue::Bool(b),
            serde_json::Value::String(s) => ParamValue::Choice(s),
            serde_json::Value::Array(a) if a.len() == 4 => {
                let mut c = [0.0f64; 4];
                for (dst, src) in c.iter_mut().zip(&a) {
                    *dst = src.as_f64()?;
                }
                ParamValue::Color(c)
            }
            _ => return None,
        };
        out.values.push((name, pv));
    }
    Some(out)
}

/// `theme.json` bytes (the `@meow <=6.0` import output) -> `MDL1`.
pub fn build_keyboard_from_theme_json(bytes: &[u8], layout: &LayoutState) -> Result<Vec<u8>, BuildError> {
    let v: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| BuildError::ThemeJsonNotObject)?;
    build_keyboard(ThemeSource::ThemeJson(&v), layout)
}

#[cfg(test)]
mod tests {
    use super::Lru;

    #[test]
    fn the_bake_cache_lets_the_least_recently_used_go() {
        let mut lru = Lru::new(3);
        for k in [1, 2, 3] {
            lru.put(k, k * 10);
        }
        // A hit is used anew: 1 is now the newest, 2 the oldest.
        assert_eq!(lru.get(&1), Some(&10));
        lru.put(4, 40);
        assert_eq!(lru.get(&2), None, "the least recently used went");
        for (k, v) in [(1, 10), (3, 30), (4, 40)] {
            assert_eq!(lru.get(&k), Some(&v));
        }
        // The same key again replaces, never doubles.
        lru.put(4, 41);
        assert_eq!((lru.len(), lru.get(&4)), (3, Some(&41)));
        lru.clear();
        assert_eq!((lru.len(), lru.entries.capacity()), (0, 0));
    }

    #[test]
    fn only_a_view_that_reads_the_keys_is_drawn_per_layout() {
        use super::overlay_views_read_keys as reads;
        let head = "@meow 8.0 for keyboard.theme\n\n";
        let keycap = "view keycap {\n  draw.rect(thisKey.x, thisKey.y, 4, 4, #FF0000)\n}\n";
        let backdrop_plain = "view backdrop {\n  draw.rect(0, 0, 4, 4, #FF0000)\n}\n";
        let backdrop_keys = "view backdrop {\n  draw.rect(thisKey.count, 0, 4, 4, #FF0000)\n}\n";
        assert!(!reads(&format!("{head}{keycap}")), "a keycap view reads them for itself");
        assert!(!reads(&format!("{head}{backdrop_plain}{keycap}")));
        assert!(reads(&format!("{head}{keycap}{backdrop_keys}")));
        assert!(reads(&format!("{head}{backdrop_keys}")));
        // the two ways a text count of braces was led astray
        assert!(reads(&format!("{head}// view keycap {{\n{backdrop_keys}")), "a commented head hides nothing");
        let braced = "view keycap {\n  draw.text(\"{\", 0, 0)\n  draw.rect(thisKey.x, thisKey.y, 4, 4, #FF0000)\n}\n";
        assert!(reads(&format!("{head}{braced}{backdrop_keys}")), "a brace in a string does not swallow what follows");
        assert!(!reads(&format!("{head}{braced}{backdrop_plain}")));
        assert!(reads("not a theme at all {"), "a source that does not parse reads the keys");
    }
}
