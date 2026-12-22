//! Every 字景 Mew program in one registry: the 12 shipped places (`00_hills` … `11_lunar`), the 10 web
//! scenes (`12_estuary_scroll` … `21_first_line`) and the keyboard strip backdrops, all evaluated
//! Mew → `MDL1` through [`render_scene_mdl1`] / [`render_view_mdl1`].
//!
//! A host redraws every frame (a visible scene never pauses), so each program is parsed and checked
//! once per process and kept; a frame only folds params (skipped when they cannot change) and
//! evaluates the view.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use meowpuut_kdl::builder::glyph_field_emitter;
use meowpuut_script::ast::{CartValue, ItemKind};
use meowpuut_script::drawlist::view_eval::{FieldEmitter, FieldFrame, ViewEnv};
use meowpuut_script::drawlist::BudgetCfg;
use meowpuut_script::lex::Rgba;
use meowpuut_script::{parse_view, CheckedView, FoldedView, ParamOverrides, ParamValue, Report, ViewProgram};

/// The host-supplied kit a scene reads (`kit.*` names the script does not declare itself).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostKit {
    None,
    /// The web edition's ink, soft ink, accent and paper (scenes 18–21).
    Web,
}

/// One registered Mew program.
#[derive(Clone, Copy, Debug)]
pub struct SceneDef {
    /// Registry id: the preset file stem (`01_sea`) or `strip/candidate`, `strip/deck`.
    pub id: &'static str,
    /// The `draw.field` place the program draws.
    pub slug: &'static str,
    pub label: &'static str,
    pub source: &'static str,
    pub host_kit: HostKit,
    /// The program is a bare place: web framings draw it as a picture of its own ([`FieldFrame::Hero`]).
    /// Web scenes compose their own art against the keyboard-framed horizon and keep that framing.
    pub hero_field: bool,
}

const fn shipped(id: &'static str, slug: &'static str, label: &'static str, source: &'static str) -> SceneDef {
    SceneDef { id, slug, label, source, host_kit: HostKit::None, hero_field: true }
}

const fn web(id: &'static str, slug: &'static str, label: &'static str, source: &'static str, host_kit: HostKit) -> SceneDef {
    SceneDef { id, slug, label, source, host_kit, hero_field: false }
}

/// Number of 字景 scenes (shipped + web), in [`PROGRAMS`] order before the strip backdrops.
pub const SCENE_PROGRAMS: usize = 22;

/// Every program: scenes `00`–`21`, then the two keyboard strip backdrops.
pub const PROGRAMS: [SceneDef; SCENE_PROGRAMS + 2] = [
    shipped("00_hills", "hills", "山野", include_str!("../presets/scenes/00_hills.meow")),
    shipped("01_sea", "sea", "海", include_str!("../presets/scenes/01_sea.meow")),
    shipped("02_street", "street", "街", include_str!("../presets/scenes/02_street.meow")),
    shipped("03_bamboo", "bamboo", "竹林", include_str!("../presets/scenes/03_bamboo.meow")),
    shipped("04_snow", "snow", "雪山", include_str!("../presets/scenes/04_snow.meow")),
    shipped("05_moon", "moon", "月", include_str!("../presets/scenes/05_moon.meow")),
    shipped("06_fuji", "fuji", "富士", include_str!("../presets/scenes/06_fuji.meow")),
    shipped("07_hong_kong", "hong-kong", "香港", include_str!("../presets/scenes/07_hong_kong.meow")),
    shipped("08_volcano", "volcano", "火山", include_str!("../presets/scenes/08_volcano.meow")),
    shipped("09_desert", "desert", "沙漠", include_str!("../presets/scenes/09_desert.meow")),
    shipped("10_maple", "maple", "紅葉", include_str!("../presets/scenes/10_maple.meow")),
    shipped("11_lunar", "lunar", "月球", include_str!("../presets/scenes/11_lunar.meow")),
    web("12_estuary_scroll", "estuary-scroll", "河口長卷", include_str!("../presets/scenes/12_estuary_scroll.meow"), HostKit::None),
    web("13_rift_valley", "rift-valley", "縱谷茶徑", include_str!("../presets/scenes/13_rift_valley.meow"), HostKit::None),
    web("14_dawn_ferry", "dawn-ferry", "晨渡", include_str!("../presets/scenes/14_dawn_ferry.meow"), HostKit::None),
    web("15_dusk_bridge", "dusk-bridge", "暮橋", include_str!("../presets/scenes/15_dusk_bridge.meow"), HostKit::None),
    web("16_rain_window", "rain-window", "聽雨窗", include_str!("../presets/scenes/16_rain_window.meow"), HostKit::None),
    web("17_winter_platform", "winter-platform", "雪站", include_str!("../presets/scenes/17_winter_platform.meow"), HostKit::None),
    web("18_glyph_galaxy", "glyph-galaxy", "喵撲宇宙", include_str!("../presets/scenes/18_glyph_galaxy.meow"), HostKit::Web),
    web("19_day_poster", "day-poster", "海上日出", include_str!("../presets/scenes/19_day_poster.meow"), HostKit::Web),
    web("20_night_poster", "night-poster", "月下雙貓", include_str!("../presets/scenes/20_night_poster.meow"), HostKit::Web),
    web("21_first_line", "first-line", "第一行", include_str!("../presets/scenes/21_first_line.meow"), HostKit::Web),
    SceneDef { id: "strip/candidate", slug: "", label: "候選列", source: include_str!("../presets/strip/candidate.meow"), host_kit: HostKit::None, hero_field: false },
    SceneDef { id: "strip/deck", slug: "", label: "整個鍵盤", source: include_str!("../presets/strip/deck.meow"), host_kit: HostKit::None, hero_field: false },
];

/// Where a scene is shown: the web hero's three device classes and the iOS keyboard view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Framing {
    Phone,
    Laptop,
    Large,
    KeyboardStrip,
}

impl Framing {
    pub const ALL: [Self; 4] = [Self::Phone, Self::Laptop, Self::Large, Self::KeyboardStrip];

    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Phone),
            1 => Some(Self::Laptop),
            2 => Some(Self::Large),
            3 => Some(Self::KeyboardStrip),
            _ => None,
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Phone => "phone",
            Self::Laptop => "laptop",
            Self::Large => "large",
            Self::KeyboardStrip => "strip",
        }
    }

    /// The view box in points (CSS px on the web, pt on the keyboard).
    pub const fn size(self) -> (f32, f32) {
        match self {
            Self::Phone => (390.0, 760.0),
            Self::Laptop => (1440.0, 900.0),
            Self::Large => (2560.0, 1080.0),
            Self::KeyboardStrip => (402.0, 297.0),
        }
    }

    pub const fn is_keyboard(self) -> bool {
        matches!(self, Self::KeyboardStrip)
    }
}

/// Why a frame could not be produced.
#[derive(Debug)]
pub enum SceneError {
    /// The host asked for an id the registry does not hold (a host/bridge bug).
    UnknownScene(String),
    /// Folding or evaluation rejected the frame (params out of range, budget); zh-Hant diagnostics.
    Script(Box<Report>),
}

impl std::fmt::Display for SceneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownScene(id) => write!(f, "unknown 字景 scene `{id}`"),
            Self::Script(r) => write!(f, "字景 Mew evaluation failed ({} diagnostics)", r.diagnostics.len()),
        }
    }
}

impl std::error::Error for SceneError {}

/// The param a scene reads the clock from (seconds) when its view must animate its own Mew art:
/// a baked view may not read `time`, so the host hands the clock in and re-folds each frame.
const CLOCK_PARAM: &str = "secs";

/// The web edition's kit for [`HostKit::Web`]: (name, light, dark) as `0xRRGGBB`.
const WEB_KIT: [(&str, u32, u32); 4] = [
    ("ink", 0x46443F, 0xBBB8AE),
    ("inkSoft", 0x70818A, 0x8597B8),
    ("accent", 0xC4402A, 0xE2573A),
    ("deck", 0xECE8DC, 0x151413),
];

struct Prepared {
    view: CheckedView<'static>,
    /// Folded with no overrides; `None` when the program takes [`CLOCK_PARAM`] (folded every frame).
    folded: Option<FoldedView>,
    takes_clock: bool,
    /// Kit colours by appearance: `[light, dark]`.
    kit: [BTreeMap<String, [f64; 4]>; 2],
}

const N: usize = PROGRAMS.len();
static PARSED: [OnceLock<ViewProgram<'static>>; N] = [const { OnceLock::new() }; N];
static PREPARED: [OnceLock<Prepared>; N] = [const { OnceLock::new() }; N];
static EMITTER: OnceLock<FieldEmitter> = OnceLock::new();

/// Registry index of `id` (scenes and strip backdrops).
pub fn program_index(id: &str) -> Option<usize> {
    PROGRAMS.iter().position(|d| d.id == id)
}

fn prepared(i: usize) -> &'static Prepared {
    PREPARED[i].get_or_init(|| {
        let def = &PROGRAMS[i];
        // First-party presets: a parse/check failure is a build bug the scene tests catch.
        let bug = |stage: &str, r: Box<Report>| -> ! { panic!("字景 preset {} failed {stage}:\n{}", def.id, r.render(def.source)) };
        let program = PARSED[i].get_or_init(|| parse_view(def.source, None).unwrap_or_else(|r| bug("parse", r)));
        let view = program.check().unwrap_or_else(|r| bug("check", r));
        let takes_clock = view.summary().params.iter().any(|p| p.name == CLOCK_PARAM);
        let folded = (!takes_clock).then(|| view.fold(&ParamOverrides::default()).unwrap_or_else(|r| bug("fold", r)));
        let kit = [false, true].map(|dark| kit_colors(def, program, dark));
        Prepared { view, folded, takes_clock, kit }
    })
}

/// The host kit, then the program's own `kit { }` pairs on top, for one appearance
/// (a pair without a dark side is used for both).
fn kit_colors(def: &SceneDef, program: &ViewProgram<'_>, dark: bool) -> BTreeMap<String, [f64; 4]> {
    let ch = |v: u32, shift: u32| f64::from((v >> shift) & 0xFF) / 255.0;
    let mut out = BTreeMap::new();
    if def.host_kit == HostKit::Web {
        for (name, light, night) in WEB_KIT {
            let c = if dark { night } else { light };
            out.insert(name.to_string(), [ch(c, 16), ch(c, 8), ch(c, 0), 1.0]);
        }
    }
    for item in &program.file().items {
        let ItemKind::Kit(block) = &item.kind else { continue };
        for entry in &block.entries {
            if let CartValue::Colors { light, dark: dark_side } = &entry.parsed {
                let Rgba(v) = if dark { dark_side.unwrap_or(*light) } else { *light };
                out.insert(entry.key.name.clone(), [ch(v, 24), ch(v, 16), ch(v, 8), ch(v, 0)]);
            }
        }
    }
    out
}

/// One frame of program `i` (see [`PROGRAMS`]) in `env` (box, appearance, clock, field frame) as `MDL1`
/// bytes within the keyboard budget. The parsed/checked program, its kit and (when params cannot change)
/// its folded constants come from the per-process cache.
pub fn render_view_mdl1(i: usize, mut env: ViewEnv, params: &ParamOverrides, view_name: Option<&str>) -> Result<Vec<u8>, SceneError> {
    let p = prepared(i);
    env.kit_colors.extend(p.kit[usize::from(env.dark)].iter().map(|(k, v)| (k.clone(), *v)));
    env.field_emitter = Some(EMITTER.get_or_init(glyph_field_emitter).clone());
    let refolded;
    let folded = match &p.folded {
        Some(f) if params.values.is_empty() => f,
        _ => {
            let mut params = params.clone();
            if p.takes_clock {
                params.values.push((CLOCK_PARAM.into(), ParamValue::Num(f64::from(env.clock_ms) / 1000.0)));
            }
            refolded = p.view.fold(&params).map_err(SceneError::Script)?;
            &refolded
        }
    };
    p.view.eval_mdl(folded, view_name, &env, BudgetCfg::KEYBOARD_THEME).map_err(SceneError::Script)
}

/// One frame of 字景 scene `scene_idx` (`0..SCENE_PROGRAMS`) in `framing` and explicit logical view box
/// `(box_w, box_h)` (points / CSS px), `clock_s` seconds into the scene, as validated-shape `MDL1`.
pub fn render_scene_idx_mdl1(
    scene_idx: usize,
    framing: Framing,
    box_w: f32,
    box_h: f32,
    dark: bool,
    clock_s: f32,
    params: &ParamOverrides,
) -> Result<Vec<u8>, SceneError> {
    let def = PROGRAMS[..SCENE_PROGRAMS]
        .get(scene_idx)
        .ok_or_else(|| SceneError::UnknownScene(format!("#{scene_idx}")))?;
    let field_frame = if def.hero_field && !framing.is_keyboard() { FieldFrame::Hero } else { FieldFrame::Keyboard };
    let env = ViewEnv { box_w, box_h, dark, clock_ms: clock_s * 1000.0, field_frame, ..ViewEnv::default() };
    render_view_mdl1(scene_idx, env, params, None)
}

/// One frame of 字景 scene `scene_id` (`00_hills` … `21_first_line`) in `framing`, `clock_s` seconds into
/// the scene (the host's running clock; a visible scene never holds a frame), as validated-shape `MDL1`.
pub fn render_scene_mdl1(scene_id: &str, framing: Framing, dark: bool, clock_s: f32, params: &ParamOverrides) -> Result<Vec<u8>, SceneError> {
    let i = PROGRAMS[..SCENE_PROGRAMS]
        .iter()
        .position(|d| d.id == scene_id)
        .ok_or_else(|| SceneError::UnknownScene(scene_id.to_string()))?;
    let (box_w, box_h) = framing.size();
    render_scene_idx_mdl1(i, framing, box_w, box_h, dark, clock_s, params)
}
