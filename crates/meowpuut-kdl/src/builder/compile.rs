//! Mew source → `THM1` (the main app's `mkd_thm_compile`) and `THM1` → `MDL1` (the keyboard's build). The keyboard
//! side never runs the Mew front end: it decodes `MODL` once per theme and draws from the model; only a theme with
//! `view` blocks still has its views evaluated into the box the keyboard has.

use meowpuut_glyph::font::FontAtlas;

use super::font::{self, compile_font, FontCompileError, ThmFont};
use super::model::*;
use super::modl::{self, Modl};
use super::*;
use crate::thm::{self, Out, Tag, Thm, Writer};

/// What a compile is for.
/// The caller's way to stop a compile: polled between replays of the flash gate; `true` = stop. A native host passes its
/// cancel token and, for an interactive preview only, a monotonic deadline (`MKDThmCompileOptions`); the wasm build the
/// page's `performance.now` test. A stopped compile returns `E-BUD-002`: the theme was not judged, which is not the same
/// as passing.
#[derive(Clone)]
pub struct CancelCheck(pub std::sync::Arc<dyn Fn() -> bool + Send + Sync>);

impl std::fmt::Debug for CancelCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CancelCheck")
    }
}

#[derive(Clone, Debug, Default)]
pub struct ThmCompileOptions {
    /// See [`CancelCheck`].
    pub cancel: Option<CancelCheck>,
    /// A first-party skin (`THM1` header bit0).
    pub builtin: bool,
    /// Boxes (`view_w`, `view_h` in pt) to precompile views for besides [`VIEW_BOXES`]: the ones an extension
    /// reported through [`take_view_misses`].
    pub extra_boxes: Vec<(f32, f32)>,
    /// The sizes in bytes of the sound files a `feel` block names (`snd:<sha-256>`), as the host measured them.
    pub sounds: Vec<([u8; 32], u32)>,
    /// What the compile measured of each `motionBg` asset it was given, by the asset's hash (see
    /// [`gates::MotionMeasure`]). A `motionBg` with no measurement is refused: the flicker gate no longer takes the
    /// author's word.
    pub motion_bg: Vec<([u8; 32], gates::MotionMeasure)>,
    /// The files of the theme's `motionBg` asset, by the `img:` id they hash to (the main app has them; the compile
    /// reads them, with the `motion-decode` feature): the flicker gate then judges the file's own frames, and its rest
    /// frame is made into a still image ([`CompiledThm::stills`]). Wins over `motion_bg` for the same asset.
    pub motion_bg_files: Vec<([u8; 32], Vec<u8>)>,
}

/// Reads the theme's `motionBg` file when the compile was given it: returns what it measured of the frames, makes the rest
/// frame a still image of the theme (an `ASST` kind 0 entry and `stills`) and records it on the model.
#[cfg(feature = "motion-decode")]
fn decode_motion_bg(model: &mut ThemeModel, opts: &ThmCompileOptions, stills: &mut Vec<([u8; 32], Vec<u8>)>) -> Result<Option<gates::MotionMeasure>, ThmCompileError> {
    let Some(bg) = model.motion_bg.clone() else { return Ok(None) };
    let Some((_, bytes)) = opts.motion_bg_files.iter().find(|(sha, _)| *sha == bg.sha256) else { return Ok(None) };
    let motion = super::motion_decode::decode_motion(bytes, bg.sha256, (bg.w_px, bg.h_px), bg.rest_frame).map_err(|e| ThmCompileError::MotionBg(format!("{}: {e}", e.code())))?;
    let (id, png) = super::motion_decode::still_asset(motion.width, motion.height, &motion.rest_rgba).map_err(|e| ThmCompileError::MotionBg(format!("{}: {e}", e.code())))?;
    model.register_image_asset(id, motion.width, motion.height).map_err(|e| ThmCompileError::MotionBg(format!("the rest frame has no image slot left: {e:?}")))?;
    if let Some(slot) = model.assets.iter_mut().find(|a| a.kind == 0 && a.sha256 == id) {
        slot.byte_len = png.len() as u32;
    }
    if let Some(m) = &mut model.motion_bg {
        m.rest_still = Some(super::chassis_assets::RestStill { sha256: id, w_px: motion.width, h_px: motion.height });
    }
    stills.push((id, png));
    Ok(Some(motion.measure))
}

/// Without `motion-decode` a file cannot be read: the compile refuses it rather than judge nothing.
#[cfg(not(feature = "motion-decode"))]
fn decode_motion_bg(model: &mut ThemeModel, opts: &ThmCompileOptions, _stills: &mut Vec<([u8; 32], Vec<u8>)>) -> Result<Option<gates::MotionMeasure>, ThmCompileError> {
    match &model.motion_bg {
        Some(bg) if opts.motion_bg_files.iter().any(|(sha, _)| *sha == bg.sha256) => {
            Err(ThmCompileError::MotionBg("this Core was built without `motion-decode`: it cannot read the file".into()))
        }
        _ => Ok(None),
    }
}

/// The keyboard boxes a theme's views are precompiled for: portrait phones, landscape phones and pads, each at the
/// heights the modes give (`LAYOUT.md` §2.5: 80–140 % of the default). A box not listed here is evaluated once in
/// the extension and reported ([`take_view_misses`]) so the main app adds it on its next compile.
pub const VIEW_BOXES: [(f32, f32); 12] = [
    (375.0, 260.0), (375.0, 297.0), (393.0, 297.0), (402.0, 297.0), (402.0, 340.0), (440.0, 297.0),
    (440.0, 340.0), (667.0, 200.0), (956.0, 230.0), (744.0, 380.0), (1032.0, 400.0), (1376.0, 440.0),
];

/// The precompiled view fragments of one THM stay under this; past it the remaining boxes are left to the
/// extension and DIAG says how many.
const VIEW_FRAGMENT_BUDGET: usize = 512 * 1024;

/// A compiled theme and what the studio shows beside it.
#[derive(Debug)]
pub struct CompiledThm {
    pub bytes: Vec<u8>,
    pub undrawn: Vec<Undrawn>,
    /// Codepoints of the theme's font subset that the font has no glyph for (C9).
    pub font_missing: Vec<u32>,
    /// Still images the compile made for the theme, by their id (the `ASST` kind 0 entry that names them), as PNG: the
    /// `motionBg` rest frame. The main app keeps them beside the THM like any other image of it.
    pub stills: Vec<([u8; 32], Vec<u8>)>,
}

#[derive(Debug)]
pub enum ThmCompileError {
    /// The Mew front end rejected the source.
    Script(Box<meowpuut_script::Report>),
    /// An expanded line the builder cannot draw (`E-KDL-001`).
    Build(BuildError),
    /// A `params {}` entry of a type `PRMS` has no code for.
    ParamType(String),
    /// THM.md §6: the THM without assets is over 1 MiB (`E-BUD`), with the largest section.
    TooLarge { bytes: usize, section: Tag },
    /// The theme's `layout { }` block does not parse (`line` is the line of the source file).
    Layout { line: u32, what: String },
    /// The draw list left something out to stay in its budget (C7, `E-BUD`): the author must cut, Core does not drop.
    OverBudget(String),
    /// The static snapshot came out past MDL1 v2, which an old replayer cannot draw.
    SnapshotVersion(u16),
    /// A compile-time gate refused the theme (`E-FLK-001`, `E-ENV-002`).
    Gate(Gate),
    /// A `feel` sound whose size the host did not give (`ThmCompileOptions::sounds`).
    UnknownSound([u8; 32]),
    /// The theme's `motionBg` file could not be used (it does not decode, is over a limit, or is not the id's file).
    MotionBg(String),
    /// The theme's font could not be cut into the `FONT` atlas (C9).
    Font(FontCompileError),
}

impl std::fmt::Display for ThmCompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Script(r) => write!(f, "Mew front end rejected the theme ({} diagnostics)", r.diagnostics.len()),
            Self::Build(e) => write!(f, "{e}"),
            Self::ParamType(name) => write!(f, "param `{name}` has a type THM1 cannot carry"),
            Self::TooLarge { bytes, section } => write!(f, "THM1 is {bytes} bytes; over 1 MiB, largest section {}", section.as_str()),
            Self::OverBudget(what) => write!(f, "E-BUD: the theme does not fit the draw list's budget: {what}"),
            Self::Layout { line, what } => write!(f, "layout: line {line}: {what}"),
            Self::SnapshotVersion(v) => write!(f, "static snapshot is MDL1 v{v}; it must be v2 or older"),
            Self::Gate(g) => write!(f, "{}: {}", g.code, g.why),
            Self::UnknownSound(sha) => write!(f, "no size for sound snd:{}", sha.iter().map(|b| format!("{b:02x}")).collect::<String>()),
            Self::Font(e) => write!(f, "{e}"),
            Self::MotionBg(e) => write!(f, "motionBg: {e}"),
        }
    }
}

impl std::error::Error for ThmCompileError {}

/// One failure of a THM compile that is not a script diagnostic: the code and message the apps' and the
/// website's diagnostics reports carry (`mkd_thm_compile`, `mew_thm_build`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThmFailure {
    pub code: String,
    pub message: String,
    /// The line of the source file, when the failure names one (`E-LAY-SYNTAX`; E-FLK-002's refused shader `fn`).
    pub line: Option<u32>,
}

impl ThmCompileError {
    /// The failure as one coded line; `None` for [`Self::Script`], whose diagnostics carry spans. The one
    /// place that maps a variant to its code: an added variant fails to compile here until it has one.
    pub fn failure(&self) -> Option<ThmFailure> {
        let (code, line) = match self {
            Self::Script(_) => return None,
            Self::Build(b) => (b.code().map_or_else(|| "E-KDL-001".to_string(), |c| c.to_string()), None),
            Self::Gate(g) => (g.code.to_string(), g.line),
            // No E-LAY code names a syntax error yet (LAYOUT.md lists solve/validate codes only): say where it is.
            Self::Layout { line, .. } => ("E-LAY-SYNTAX".to_string(), Some(*line)),
            Self::Font(_) => ("E-FONT".to_string(), None),
            Self::MotionBg(_) => ("E-MOTION-ASSET".to_string(), None),
            Self::TooLarge { .. } | Self::OverBudget(_) | Self::SnapshotVersion(_) => ("E-BUD".to_string(), None),
            // Not budget failures: the theme's own `params` type and a `feel` sound the host did not measure.
            Self::ParamType(_) => ("E-PARAM-TYPE".to_string(), None),
            Self::UnknownSound(_) => ("E-SOUND-SIZE".to_string(), None),
        };
        let message = match self {
            Self::Gate(g) => g.why.to_string(),
            Self::Layout { what, .. } => what.clone(),
            other => other.to_string(),
        };
        Some(ThmFailure { code, message, line })
    }
}

/// Why a THM could not be drawn.
#[derive(Debug)]
pub enum ThmBuildError {
    /// `MODL` is not a schema this Core reads (`MKD_E_THM_VERSION`: the host falls back to the static snapshot).
    ModlSchema,
    /// Evaluating the theme's views failed.
    Build(BuildError),
}

impl std::fmt::Display for ThmBuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ModlSchema => f.write_str("MODL schema not readable"),
            Self::Build(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ThmBuildError {}

/// The static snapshot's layout: the iPhone idle capture, Core's default grid (LAYOUT.md: the snapshot is the
/// theme's colours on the default grid).
pub(super) fn snapshot_layout(dark: bool) -> LayoutState {
    let cap = crate::profile::capture("iphone-17-pro-max", "idle").expect("the bundled iPhone idle capture");
    let mut l = crate::profile::layout_from_capture(&cap, dark);
    crate::profile::idle_bar(&mut l);
    l
}

fn hint_section(m: &ThemeModel, motion: &Motion) -> Vec<u8> {
    let mut o = Out::default();
    o.u32(thm::HINT_SIZE);
    o.u8(u8::from(motion.live));
    o.u8(if motion.live { m.hint.rate_hz } else { 0 });
    o.u16(motion.field_clock_hz);
    for t in [HeightType::Ime, HeightType::Ime, HeightType::NineKey, HeightType::Ime, HeightType::Ime, HeightType::Ime, HeightType::Ime, HeightType::Float] {
        let q = m.layout.heights[t as usize].map_or(0, |h| (h.pct * 2.56).round().clamp(205.0, 358.0) as u16);
        o.u16(q);
    }
    o.u32(m.hint.env_axes);
    o.u32(0);
    o.0
}

fn feel_section(f: &Feel) -> Vec<u8> {
    let mut o = Out::default();
    o.u32(16);
    o.u8(f.sounds.len() as u8);
    o.u8(f.haptics.len() as u8);
    o.u8(f.cues.len() as u8);
    o.u8(0);
    let off_sounds = 16 + 8 * f.cues.len();
    o.u32(off_sounds as u32);
    o.u32((off_sounds + 8 * f.sounds.len()) as u32);
    for c in &f.cues {
        for b in [c.event, c.role, c.sound, c.haptic, c.volume, c.pitch] {
            o.u8(b);
        }
        o.u16(0);
    }
    for s in &f.sounds {
        o.u16(s.asset);
        o.u16(0);
        o.f32(s.gain);
    }
    for h in &f.haptics {
        o.u8(h.len() as u8);
        o.bytes(&[0; 3]);
        for s in h {
            o.f32(s.at);
            o.u8(s.kind);
            o.bytes(&[0; 3]);
            o.f32(s.strength);
            o.f32(s.sharp);
            o.f32(s.dur);
        }
    }
    o.0
}

fn asst_section(a: &[AssetRef]) -> Vec<u8> {
    let mut o = Out::default();
    o.u32(8);
    o.u16(a.len() as u16);
    o.u16(thm::ASSET_SIZE as u16);
    for e in a {
        o.u8(e.kind);
        o.u8(e.slot);
        o.u16(0);
        o.u32(e.byte_len);
        o.u16(e.w_px);
        o.u16(e.h_px);
        o.bytes(&e.sha256);
    }
    o.0
}

/// SHDR (THM.md §5.5): the theme's own functions, byte-identical to the `SHADER_DEF` sources in its lists.
fn shdr_section(m: &ThemeModel) -> Option<Vec<u8>> {
    let fns: Vec<(u16, &CustomShader)> = [(CUSTOM_DECK_SHADER_ID, &m.custom_deck_shader), (CUSTOM_CAP_SHADER_ID, &m.custom_cap_shader)]
        .into_iter()
        .filter_map(|(id, s)| s.as_ref().map(|s| (id, s)))
        .collect();
    if fns.is_empty() {
        return None;
    }
    let entries = fns.len() * usize::from(thm::SHADER_DIALECTS);
    let mut head = Out::default();
    head.u32(12);
    head.u8(fns.len() as u8);
    head.u8(thm::SHADER_DIALECTS);
    head.u16(0);
    head.u32(12);
    let mut text = Vec::new();
    let base = 12 + entries * 12;
    for (id, s) in &fns {
        for (dialect, src) in [(0u8, &s.msl), (1, &s.agsl), (2, &s.glsl)] {
            head.u16(*id);
            head.u8(dialect);
            head.u8(16);
            head.u32((base + text.len()) as u32);
            head.u32(src.len() as u32);
            text.extend_from_slice(src.as_bytes());
        }
    }
    head.bytes(&text);
    Some(head.0)
}

fn prms_section(params: &[meowpuut_script::ParamMeta]) -> Result<Vec<u8>, ThmCompileError> {
    use meowpuut_script::ty::Type;
    use modl::Wire;
    let mut body = Out::default();
    body.u16(params.len() as u16);
    for p in params {
        p.name.put(&mut body);
        let members: &[String] = match &p.ty {
            Type::Num => {
                body.u8(0);
                &[]
            }
            Type::Bool => {
                body.u8(1);
                &[]
            }
            Type::Color => {
                body.u8(2);
                &[]
            }
            Type::Enum(m) => {
                body.u8(3);
                m
            }
            _ => return Err(ThmCompileError::ParamType(p.name.clone())),
        };
        members.to_vec().put(&mut body);
        p.default.put(&mut body);
        p.range.put(&mut body);
        p.step.put(&mut body);
    }
    let mut o = Out::default();
    o.u32(8);
    o.u32(1);
    o.bytes(&body.0);
    Ok(o.0)
}

/// LAYO schema 0: no layout rules, Core's default grid. Schema 1: `u32 8, u32 1`, then the text between the
/// theme's `layout {` and `}` as a length-prefixed blob; Core re-parses it with `LayoutSpec::parse` when the theme is
/// opened (the text is the one source of truth, so a THM and the source it came from give the same page).
fn layo_section(layout: Option<&str>) -> Vec<u8> {
    let mut o = Out::default();
    o.u32(8);
    match layout {
        None => o.u32(0),
        Some(text) => {
            o.u32(1);
            o.blob(text.as_bytes());
        }
    }
    o.0
}

/// The body of the theme's `layout { }` block, checked with the layout parser, and the source line of its first line.
pub(crate) fn layout_body(source: &str) -> Result<Option<String>, ThmCompileError> {
    use meowpuut_script::ast::{BlockName, ItemKind};
    let Some(file) = meowpuut_script::parse(source).file else { return Ok(None) };
    let mut body: Option<String> = None;
    for item in &file.items {
        let ItemKind::Decl(b) = &item.kind else { continue };
        if b.name.node != BlockName::Layout {
            continue;
        }
        let text = item.span.slice(source);
        let (Some(open), Some(close)) = (text.find('{'), text.rfind('}')) else { continue };
        let first_line = source[..item.span.start as usize + open].matches('\n').count() as u32 + 1;
        let inner = &text[open + 1..close];
        match crate::layout::spec::LayoutSpec::parse(inner) {
            Err(e) => return Err(ThmCompileError::Layout { line: first_line + e.line as u32 - 1, what: e.what }),
            // E-LAY-015 at compile time: heights within 80–140 % with min ≤ N ≤ max, and only at the top level.
            Ok(spec) => spec.heights.check().map_err(|c| ThmCompileError::Layout {
                line: first_line,
                what: format!("{}: a height outside 80–140 %, min ≤ N ≤ max broken, or inside a `for` block", c.as_str()),
            })?,
        }
        // Several `layout {}` blocks add up, in source order.
        match &mut body {
            Some(b) => {
                b.push('\n');
                b.push_str(inner);
            }
            None => body = Some(inner.to_string()),
        }
    }
    Ok(body)
}

/// The source line of the shader the flash gate refused: the `fn` its block binds with `use`, or the block itself when
/// it holds the shader's text. `None` when no written shader is refused (a built-in one; its proof is per kind).
fn refused_shader_line(source: &str, model: &ThemeModel) -> Option<u32> {
    use meowpuut_script::ast::{BlockName, DeclBody, DeclNode, ItemKind};
    let refused = |s: &Option<CustomShader>| {
        s.as_ref().is_some_and(|s| crate::ref_shader::Program::parse(&s.glsl).map_or(true, |p| crate::shader_proof::prove(&p).is_err()))
    };
    let block = [(BlockName::DeckShader, &model.custom_deck_shader), (BlockName::CapShader, &model.custom_cap_shader)]
        .into_iter()
        .find(|(_, s)| refused(s))?
        .0;
    let file = meowpuut_script::parse(source).file?;
    let line_of = |at: u32| source[..at as usize].matches('\n').count() as u32 + 1;
    let item = file.items.iter().find(|i| matches!(&i.kind, ItemKind::Decl(b) if b.name.node == block))?;
    let ItemKind::Decl(b) = &item.kind else { unreachable!("found as a block") };
    let used = match &b.body {
        DeclBody::Lines(nodes) => nodes.iter().find_map(|n| if let DeclNode::Use(id) = n { Some(id.name.as_str()) } else { None }),
        DeclBody::LegacyShader(_) => None,
    };
    let Some(used) = used else { return Some(line_of(item.span.start)) };
    let f = file.items.iter().find(|i| matches!(&i.kind, ItemKind::Fn(f) if f.name.name == used));
    Some(line_of(f.map_or(item.span.start, |f| f.span.start)))
}

fn diag_section(undrawn: &[Undrawn], m: &Modl, boxes_omitted: usize) -> Vec<u8> {
    let undrawn: Vec<serde_json::Value> =
        undrawn.iter().map(|u| serde_json::json!({"block": u.block, "line": u.line, "why": u.why})).collect();
    let json = serde_json::json!({
        "core_build": env!("CARGO_PKG_VERSION"),
        "compiled_at_ms": 0,
        "warnings": [],
        "undrawn": undrawn,
        "view_boxes": m.boxes.iter().map(|b| [f32::from_bits(b.w_bits), f32::from_bits(b.h_bits)]).collect::<Vec<_>>(),
        "view_boxes_omitted": boxes_omitted,
    })
    .to_string();
    let mut o = Out::default();
    o.u32(8);
    o.u32(json.len() as u32);
    o.bytes(json.as_bytes());
    o.0
}

/// Compiles `@meow 8.0 for keyboard.theme` source with its params into a `THM1`.
pub fn compile_thm(source: &str, params: &ParamOverrides, opts: ThmCompileOptions) -> Result<CompiledThm, ThmCompileError> {
    compile_thm_with_font(source, params, opts, None)
}

/// [`compile_thm`] for a theme set in its own type: `font` is cut to the keyboard's characters into the `FONT` section,
/// its file referenced from `ASST` by hash, and the legends and candidates it names are drawn from the atlas. The static
/// snapshot stays in the system's type (a list the old replayers draw has no atlas 2). The characters the font lacks
/// come back in [`CompiledThm::font_missing`]; a run holding one is drawn in the system's type.
pub fn compile_thm_with_font(source: &str, params: &ParamOverrides, opts: ThmCompileOptions, font: Option<&ThmFont>) -> Result<CompiledThm, ThmCompileError> {
    let layout = layout_body(source)?;
    let light = snapshot_layout(false);
    let out = bake_theme_for_kdl(source, params, &view_env_for_layout(&light, 0.0)).map_err(ThmCompileError::Script)?;
    let declared = out.report.checked.as_ref().map(|c| c.params.clone()).unwrap_or_default();
    let bake = out.value;
    let has_views = bake.backdrop_mdl.is_some() || bake.overlay_mdl.is_some();
    let mut model = ThemeModel::from_expanded(&bake.expanded, bake.shaders, None, None).map_err(ThmCompileError::Build)?;
    if model.deck_shader_live.is_some() {
        return Err(ThmCompileError::Gate(gates::Gate {
            code: Code::EShd006,
            why: "a compiled theme's deckShader has none of deckSize, wordGap, keyEdge, keyKind, keySeed, hits, hitKeys and stir".into(),
            line: None,
        }));
    }
    gates::check(&model, &[]).map_err(ThmCompileError::Gate)?;
    let mut stills = Vec::new();
    let from_file = decode_motion_bg(&mut model, &opts, &mut stills)?;
    let given = model.motion_bg.as_ref().and_then(|bg| opts.motion_bg.iter().find(|(sha, _)| *sha == bg.sha256)).map(|(_, m)| m);
    gates::motion_bg(&model, from_file.as_ref().or(given)).map_err(ThmCompileError::Gate)?;
    for a in model.assets.iter_mut().filter(|a| a.kind == 1) {
        a.byte_len = opts.sounds.iter().find(|(sha, _)| *sha == a.sha256).ok_or(ThmCompileError::UnknownSound(a.sha256))?.1;
    }
    // A THM holds no per-key views: they are baked for a layout's keys, which the THM does not have (C2's view section).
    if has_keycap_view(source) {
        model.undrawn.push(Undrawn { block: "view", line: "keycap".into(), why: "a THM carries no per-key views yet: `view keycap` is baked per layout, so it is not drawn from a THM" });
    }
    let font_parts = font.map(compile_font).transpose().map_err(ThmCompileError::Font)?;
    if let (Some(f), Some((_, asset, _))) = (font, &font_parts) {
        model.font = Some(FontUse { asset: model.assets.len() as u16, legends: f.legends, candidates: f.candidates });
        model.assets.push(asset.clone());
        // Its press particles ride on `ANIM_KEY` bits a version-3 list (every list set from the atlas) cannot carry, and
        // nothing turns them into `EMITTER`s yet (C7b): say so, never drop them quietly.
        if model.particle_kind != 0 && model.ops.emitters.is_empty() {
            model.undrawn.push(Undrawn { block: "effects", line: "particles".into(), why: "press particles are not drawn in a theme's own type until they go through EMITTER (C7b)" });
        }
    }
    let undrawn = model.undrawn.clone();
    let views = has_views.then(|| (source.to_string(), params.clone()));
    let mut m = Modl { model, views, views_use_clock: bake.views_use_clock, boxes: Vec::new(), blobs: Vec::new() };
    let omitted = precompile_views(&mut m, &opts.extra_boxes).map_err(ThmCompileError::Build)?;
    gate_views(&m, &opts.extra_boxes)?;
    let cancel = opts.cancel.clone();
    let poll = move || cancel.as_ref().is_some_and(|c| (c.0)());
    // A `motionBg`'s replay costs what its file says, whatever the scene is; the scene's replays fit themselves into what
    // they are given. The file's part is set aside first, or a busy scene would spend it on a finer picture and the same
    // file would be refused over one theme and pass over a plain one.
    #[cfg(feature = "motion-decode")]
    let motion = from_file.as_ref().and_then(|f| MotionPlan::new(&m.model, f));
    #[cfg(feature = "motion-decode")]
    let for_motion = motion.as_ref().map_or(0, |p| p.work);
    #[cfg(not(feature = "motion-decode"))]
    let for_motion = 0;
    let for_scene = flash::WORK_CAP.checked_sub(for_motion).ok_or_else(|| ThmCompileError::Gate(gates::meter_error(&flash::MeterError::Budget)))?;
    let mut budget = flash::Budget::new(for_scene, Some(&poll));
    let keyboard = gate_scene(&m, &opts.extra_boxes, &mut budget).map_err(|e| match e {
        ThmCompileError::Gate(g) if g.code == Code::EFlk002 => ThmCompileError::Gate(gates::Gate { line: refused_shader_line(source, &m.model), ..g }),
        other => other,
    })?;
    #[cfg(feature = "motion-decode")]
    if let Some(plan) = &motion {
        watch_motion_bg(&m.model, &opts, plan, &mut flash::Budget::new(for_motion, Some(&poll)), keyboard)?;
    }
    #[cfg(not(feature = "motion-decode"))]
    let _ = keyboard;
    check_day(source, params)?;
    CLOCK_HZ.with(|c| c.set(0));
    let (snap_light, snap_dark) = (snapshot(&m, &light)?, snapshot(&m, &snapshot_layout(true))?);
    let motion = motion::derive(&m.model, m.views_use_clock, built_clock_hz(), &[&snap_light, &snap_dark]);
    let snap = snap_section(&snap_light, &snap_dark);

    let mut w = Writer::default();
    let hint = hint_section(&m.model, &motion);
    w.section(Tag::MODL, true, modl::encode(&m));
    w.section(Tag::LAYO, true, layo_section(layout.as_deref()));
    w.section(Tag::HINT, true, hint);
    let f = &m.model.feel;
    if !(f.cues.is_empty() && f.sounds.is_empty() && f.haptics.is_empty()) {
        w.section(Tag::FEEL, false, feel_section(f));
    }
    if !m.model.assets.is_empty() {
        w.section(Tag::ASST, false, asst_section(&m.model.assets));
    }
    if let Some((section, _, _)) = &font_parts {
        w.section(Tag::FONT, false, section.clone());
    }
    if let Some(s) = shdr_section(&m.model) {
        w.section(Tag::SHDR, false, s);
    }
    if !declared.is_empty() {
        w.section(Tag::PRMS, false, prms_section(&declared)?);
    }
    w.section(Tag::SNAP, false, snap);
    w.section(Tag::DIAG, false, diag_section(&undrawn, &m, omitted));
    let flags = thm::FLAG_SNAPSHOT | if opts.builtin { thm::FLAG_BUILTIN } else { 0 };
    let bytes = w.finish(flags);
    if bytes.len() > thm::MAX_BYTES {
        let index = thm::index(&bytes);
        let section = index.ok().and_then(|i| i.sections.iter().max_by_key(|s| s.len).map(|s| s.tag)).unwrap_or(Tag::MODL);
        return Err(ThmCompileError::TooLarge { bytes: bytes.len(), section });
    }
    Ok(CompiledThm { bytes, undrawn, font_missing: font_parts.map(|(_, _, missing)| missing).unwrap_or_default(), stills })
}

/// The static snapshot: the theme at rest on the default grid, no clock (an `MDL1` list of version ≤ 2).
/// Declarative v3 extensions (`ops`, v3 telemetry, dynamic rigs/scenes) downgrade to rest via `v2_snapshot`,
/// whereas opaque v3 `view` sub-lists keep `list_v3` and are rejected with `SnapshotVersion`.
fn snapshot(m: &Modl, layout: &LayoutState) -> Result<Vec<u8>, ThmCompileError> {
    let (backdrop, overlay) = views_at(m, layout, 0.0).map_err(ThmCompileError::Build)?;
    let mut still = m.model.clone();
    still.v2_snapshot = true;
    still.ops = Ops::default();
    let (list, over) = emit::emit_keyboard_noting(&still, layout, backdrop.as_deref(), overlay.as_deref(), &Plates::default());
    if let Some(what) = over {
        return Err(ThmCompileError::OverBudget(what));
    }
    let version = u16::from_le_bytes([list[4], list[5]]);
    if version > 2 {
        return Err(ThmCompileError::SnapshotVersion(version));
    }
    Ok(list)
}

fn snap_section(light: &[u8], dark: &[u8]) -> Vec<u8> {
    let mut o = Out::default();
    o.u32(thm::SNAP_SIZE);
    o.u32(light.len() as u32);
    o.u32(dark.len() as u32);
    o.u32(0);
    o.bytes(light);
    o.pad_to(4);
    o.bytes(dark);
    o.pad_to(4);
    o.0
}

/// Draws the theme's views into every box the main app knows (`VIEW_BOXES` and `extra`) in each tone and motion
/// setting, at clock 0 and without images, and keeps each distinct fragment once. Returns how many boxes the
/// budget left out.
fn precompile_views(m: &mut Modl, extra: &[(f32, f32)]) -> Result<usize, BuildError> {
    // A view with `draw.field` moves with the clock (PLAN §1): the extension evaluates it at its clock, so there is
    // no box to precompile it for.
    if m.views.is_none() || m.views_use_clock || m.views.as_ref().is_some_and(|(source, _)| overlay_views_read_keys(source)) {
        return Ok(0);
    }
    let mut spent = 0;
    let mut boxes: Vec<(f32, f32)> = VIEW_BOXES.to_vec();
    for &b in extra {
        if !boxes.contains(&b) {
            boxes.push(b);
        }
    }
    for (i, &(w, h)) in boxes.iter().enumerate() {
        let mut fresh = Vec::new();
        for (dark, reduce_motion) in [(false, false), (true, false), (false, true), (true, true)] {
            let layout = LayoutState { view_w: w, view_h: h, dark, reduce_motion, ..LayoutState::default() };
            let views = views_at(m, &layout, 0.0)?;
            fresh.push((layout, views));
        }
        // Count only distinct blobs that `m.blobs` does not yet hold, matching deduplicated storage.
        let mut new_blobs: Vec<&[u8]> = Vec::new();
        let mut size = 0usize;
        for (_, (b, o)) in &fresh {
            for blob in [b.as_deref(), o.as_deref()].into_iter().flatten() {
                if !m.blobs.iter().any(|x| x.0.as_slice() == blob) && !new_blobs.contains(&blob) {
                    new_blobs.push(blob);
                    size += blob.len();
                }
            }
        }
        if spent + size > VIEW_FRAGMENT_BUDGET {
            return Ok(boxes.len() - i);
        }
        spent += size;
        for (layout, (backdrop, overlay)) in fresh {
            let (w_bits, h_bits, flags) = modl::ViewBox::key(w, h, layout.dark, layout.reduce_motion);
            let mut put = |blob: Option<Vec<u8>>| match blob {
                None => 0,
                Some(b) => {
                    let at = m.blobs.iter().position(|x| x.0 == b).unwrap_or_else(|| {
                        m.blobs.push(modl::Blob(b));
                        m.blobs.len() - 1
                    });
                    at as u32 + 1
                }
            };
            let (backdrop, overlay) = (put(backdrop), put(overlay));
            m.boxes.push(modl::ViewBox { w_bits, h_bits, flags, backdrop, overlay });
        }
    }
    Ok(0)
}

fn apply_env_pick(worn: &mut ThemeModel, pick: &EnvPick) {
    for &g in &pick.groups {
        worn.light.take_group(&pick.light, g);
        worn.dark.take_group(&pick.dark, g);
    }
}

fn palette_delta(base: &ThemeModel, candidate: &ThemeModel) -> u64 {
    let chan_diff = |a: u32, b: u32| -> u64 {
        let [ar, ag, ab, aa] = a.to_be_bytes();
        let [br, bg, bb, ba] = b.to_be_bytes();
        u64::from(ar.abs_diff(br)) + u64::from(ag.abs_diff(bg)) + u64::from(ab.abs_diff(bb)) + u64::from(aa.abs_diff(ba))
    };
    let tone_diff = |a: &TonePalette, b: &TonePalette| -> u64 {
        let deck_diff: u64 = a.deck.iter().zip(&b.deck).map(|(x, y)| chan_diff(x.color, y.color)).sum();
        deck_diff
            + chan_diff(a.bar_bg, b.bar_bg)
            + chan_diff(a.ink, b.ink)
            + chan_diff(a.ink_sec, b.ink_sec)
            + chan_diff(a.pill_top, b.pill_top)
            + chan_diff(a.pill_bot, b.pill_bot)
            + chan_diff(a.pill_text, b.pill_text)
            + chan_diff(a.pill_rim, b.pill_rim)
            + chan_diff(a.key_char, b.key_char)
            + chan_diff(a.key_char_bot, b.key_char_bot)
            + chan_diff(a.key_util, b.key_util)
            + chan_diff(a.key_util_bot, b.key_util_bot)
            + chan_diff(a.key_space.unwrap_or(0), b.key_space.unwrap_or(0))
            + chan_diff(a.key_pressed.unwrap_or(0), b.key_pressed.unwrap_or(0))
            + chan_diff(a.key_text, b.key_text)
            + chan_diff(a.key_border, b.key_border)
            + chan_diff(a.accent, b.accent)
            + chan_diff(a.accent_bot, b.accent_bot)
            + chan_diff(a.wash.unwrap_or(0), b.wash.unwrap_or(0))
    };
    tone_diff(&base.light, &candidate.light) + tone_diff(&base.dark, &candidate.dark)
}

/// Deduplicated palette variants on `VIEW_BOXES[0]`: base, singles, distinct-axis pairs, and combined max-contrast pick.
fn palette_variants(model: &ThemeModel) -> Vec<(Option<String>, ThemeModel)> {
    let mut variants: Vec<(Option<String>, ThemeModel)> = Vec::new();
    let mut push_unique = |label: Option<String>, worn: ThemeModel| {
        if !variants.iter().any(|(_, existing)| existing.light == worn.light && existing.dark == worn.dark) {
            variants.push((label, worn));
        }
    };
    push_unique(None, model.clone());
    let picks = &model.env_picks;
    for p in picks {
        let mut worn = model.clone();
        apply_env_pick(&mut worn, p);
        push_unique(Some(format!(" under env axis {} = {}", p.axis, p.value)), worn);
    }
    for (i, pi) in picks.iter().enumerate() {
        for pj in picks.iter().skip(i + 1) {
            if pi.axis == pj.axis {
                continue;
            }
            let mut worn = model.clone();
            apply_env_pick(&mut worn, pi);
            apply_env_pick(&mut worn, pj);
            push_unique(Some(format!(" under env axes {} = {} + {} = {}", pi.axis, pi.value, pj.axis, pj.value)), worn);
        }
    }
    let mut by_axis: std::collections::BTreeMap<u8, Vec<&EnvPick>> = std::collections::BTreeMap::new();
    for p in picks {
        by_axis.entry(p.axis).or_default().push(p);
    }
    if by_axis.len() >= 2 {
        let mut combined = model.clone();
        for axis_picks in by_axis.values() {
            if let Some(&best) = axis_picks.iter().max_by_key(|&&p| {
                let mut w = model.clone();
                apply_env_pick(&mut w, p);
                palette_delta(model, &w)
            }) {
                apply_env_pick(&mut combined, best);
            }
        }
        push_unique(Some(" under combined env picks".into()), combined);
    }
    variants
}

/// What the watching of a `motionBg` file takes: the decks it is laid under (the smallest and the largest box in both
/// tones, plus distinct env palette variants on the smallest box), the laps it is played and the work units of it all.
#[cfg(feature = "motion-decode")]
struct MotionPlan {
    /// Label, keyboard list and view box.
    decks: Vec<(String, Vec<u8>, (f32, f32))>,
    laps: u32,
    work: u64,
}

#[cfg(feature = "motion-decode")]
impl MotionPlan {
    /// `None` when the model has no `motionBg`.
    fn new(model: &ThemeModel, file: &gates::MotionMeasure) -> Option<Self> {
        let bg = model.motion_bg.as_ref()?;
        let variants = palette_variants(model);
        let mut decks: Vec<(String, Vec<u8>, (f32, f32))> = Vec::new();
        for (w, h) in [VIEW_BOXES[0], VIEW_BOXES[VIEW_BOXES.len() - 1]] {
            let picks = if (w, h) == VIEW_BOXES[0] { &variants[..] } else { &variants[..1] };
            for dark in [false, true] {
                let layout = LayoutState { view_w: w, view_h: h, ..snapshot_layout(dark) };
                let tone = if dark { "dark" } else { "light" };
                for (on, worn) in picks {
                    let (list, _) = emit::emit_keyboard_noting(worn, &layout, None, None, &Plates::default());
                    if decks.iter().any(|(_, existing, dims)| *dims == (w, h) && *existing == list) {
                        continue;
                    }
                    decks.push((format!("{w:.0}x{h:.0} {tone}{}", on.as_deref().unwrap_or("")), list, (w, h)));
                }
            }
        }
        let laps = flash::motion_laps(file.frames.iter().map(|f| f.delay_ms).sum());
        let frame: u64 = decks.iter().map(|(_, _, view)| flash::motion_frame_work(*view, (bg.w_px, bg.h_px))).sum();
        let work = frame.saturating_mul(file.frames.len() as u64).saturating_mul(u64::from(laps));
        Some(Self { decks, laps, work })
    }
}

/// The flicker gate over a `motionBg` file: its frames, cropped into `plan`'s boxes, laid under the deck as it rests
/// (scrim included) and watched pixel by pixel at the file's own resolution, for at least [`flash::motion_laps`] laps so
/// the loop's seam is seen. The keyboard's own worst (`keyboard`) is added: the file's flashes and the keyboard effects' in
/// one second are counted together (each at its own worst, whatever their phase), as WCAG counts the whole picture.
#[cfg(feature = "motion-decode")]
fn watch_motion_bg(model: &ThemeModel, opts: &ThmCompileOptions, plan: &MotionPlan, budget: &mut flash::Budget<'_>, keyboard: flash::FlashReport) -> Result<(), ThmCompileError> {
    let Some(bg) = &model.motion_bg else { return Ok(()) };
    let Some((_, bytes)) = opts.motion_bg_files.iter().find(|(sha, _)| *sha == bg.sha256) else { return Ok(()) };
    let refs: Vec<(String, &[u8], (f32, f32))> = plan.decks.iter().map(|(l, list, b)| (l.clone(), list.as_slice(), *b)).collect();
    let gate = |e: flash::MeterError| ThmCompileError::Gate(gates::meter_error(&e));
    let mut watch = flash::MotionWatch::new(&refs, (bg.w_px, bg.h_px)).map_err(gate)?;
    for _ in 0..plan.laps {
        let mut failed = None;
        super::motion_decode::decode_motion_frames(bytes, bg.sha256, (bg.w_px, bg.h_px), |f| {
            failed = watch.frame(f.delay_ms, f.width, f.height, f.rgba, budget).err();
            if failed.is_some() { std::ops::ControlFlow::Break(()) } else { std::ops::ControlFlow::Continue(()) }
        })
        .map_err(|e| ThmCompileError::MotionBg(e.to_string()))?;
        if let Some(e) = failed {
            return Err(gate(e));
        }
    }
    let (report, label) = watch.finish();
    let together = keyboard.general_per_s > 0.0 || keyboard.red_per_s > 0.0;
    let report = report.plus(keyboard);
    let when = if together { "while its motionBg plays and its effects play with it" } else { "while its motionBg plays" };
    let verdict = flash::Verdict { report, when: when.into(), work: 0, scale: 0.0 };
    gates::verdict(&verdict, &label).map_err(ThmCompileError::Gate)
}

/// How many ticks a clock-driven view has in its period: the clock it reads is `mod VIEW_CLOCK_PERIOD_MS` at
/// `VIEW_CLOCK_HZ`.
const VIEW_TICKS: usize = (VIEW_CLOCK_PERIOD_MS as usize / 1000) * VIEW_CLOCK_HZ as usize;
/// What baking and emitting one tick of a view costs the budget (units; calibrated against `WORK_CAP = 320_000_000` with
/// full `stride = 1` across every checked `(box, dark)` pair).
const VIEW_TICK_WORK: u64 = 25_000;

/// The flash gate over everything the host can draw: for each variant (the smallest and the largest of [`VIEW_BOXES`] and
/// the first two boxes the main app was told of × both tones × the deduplicated base/single/pair/combined env palette
/// variants on the smallest box) the *final* list, views included, is replayed by the flash meter (`flash.rs`). A view
/// that reads the clock contributes one list per tick (`stride = 1`) on every checked `(box, dark)` pair. Returns the
/// worst report found, for a `motionBg` to add itself to.
fn gate_scene(m: &Modl, extra: &[(f32, f32)], budget: &mut flash::Budget<'_>) -> Result<flash::FlashReport, ThmCompileError> {
    let model = &m.model;
    let variants = palette_variants(model);
    let boxes: Vec<(f32, f32)> = [VIEW_BOXES[0], VIEW_BOXES[VIEW_BOXES.len() - 1]].into_iter().chain(extra.iter().copied().take(2)).collect();
    let gate = |e: flash::MeterError| ThmCompileError::Gate(gates::meter_error(&e));
    let mut worst = flash::FlashReport::default();
    let total_variants = (boxes.len() - 1) * 2 + 2 * variants.len();
    let mut left = total_variants;
    let mut any_measured = false;
    for (w, h) in boxes {
        let picks = if (w, h) == VIEW_BOXES[0] { &variants[..] } else { &variants[..1] };
        for dark in [false, true] {
            let layout = LayoutState { view_w: w, view_h: h, ..snapshot_layout(dark) };
            let mut base_lists: Option<Vec<Vec<u8>>> = None;
            // The views of a box and tone are the same under every env pick: baked once per tick.
            let mut baked: std::collections::HashMap<usize, Views> = std::collections::HashMap::new();
            for (idx, (on, worn)) in picks.iter().enumerate() {
                // One list, or one per tick of a clock-driven view; consecutive equal ticks are kept once.
                let clocked = m.views.is_some() && m.views_use_clock;
                let ticks = if clocked { VIEW_TICKS } else { 1 };
                let mut unique: Vec<Vec<u8>> = Vec::new();
                let mut order: Vec<usize> = Vec::with_capacity(ticks);
                for tick in 0..ticks {
                    if !baked.contains_key(&tick) {
                        budget.spend(VIEW_TICK_WORK).map_err(gate)?;
                        let clock = tick as f32 * 1000.0 / f32::from(VIEW_CLOCK_HZ);
                        baked.insert(tick, views_at(m, &layout, clock).map_err(ThmCompileError::Build)?);
                    }
                    let (backdrop, overlay) = baked[&tick].clone();
                    let (list, _) = emit::emit_keyboard_noting(worn, &layout, backdrop.as_deref(), overlay.as_deref(), &Plates::default());
                    match unique.iter().position(|u| *u == list) {
                        Some(i) => order.push(i),
                        None => {
                            order.push(unique.len());
                            unique.push(list);
                        }
                    }
                }
                left -= 1;
                // A pick that changes nothing in the picture is the theme again.
                if idx > 0 && base_lists.as_ref() == Some(&unique) {
                    continue;
                }
                if idx == 0 {
                    base_lists = Some(unique.clone());
                }
                let refs: Vec<&[u8]> = order.iter().map(|&i| unique[i].as_slice()).collect();
                // An even share of what is left among the variants still to watch (what a static one does not spend moves on).
                let cap = budget.left() / (left as u64 + 1);
                let thorough = ((w, h) == VIEW_BOXES[0] && idx == 0) || !any_measured;
                let r = flash::measure_lists_tone_cached(&refs, budget, cap, thorough, dark);
                let v = r.map_err(gate)?;
                if v.scale > 0.0 {
                    any_measured = true;
                }
                let tone = if dark { "dark" } else { "light" };
                gates::verdict(&v, &format!("{w:.0}x{h:.0} {tone}{}", on.as_deref().unwrap_or(""))).map_err(ThmCompileError::Gate)?;
                worst.merge_max(v.report);
            }
        }
    }
    Ok(worst)
}

/// The flicker gate over every variant of the views the theme ships: each precompiled box in each tone and motion
/// setting (the views can branch on the tone, the box and the motion setting), and for a view that moves with the
/// clock (not precompiled) a spread of boxes, tones and clock readings.
fn gate_views(m: &Modl, extra: &[(f32, f32)]) -> Result<(), ThmCompileError> {
    if m.views.is_none() {
        return Ok(());
    }
    // Views that read the keys are drawn per layout, so they have no fragments to gate: draw them here for the phone's
    // keys, and twice as many, in a spread of boxes, tones and motion settings, as the clock path does.
    if m.views.as_ref().is_some_and(|(source, _)| overlay_views_read_keys(source)) && !m.views_use_clock {
        let boxes = [VIEW_BOXES[0], VIEW_BOXES[VIEW_BOXES.len() / 2], VIEW_BOXES[VIEW_BOXES.len() - 1]];
        for (w, h) in boxes {
            for (dark, reduce_motion) in [(false, false), (true, false), (false, true), (true, true)] {
                for doubled in [false, true] {
                    let mut layout = snapshot_layout(dark);
                    (layout.view_w, layout.view_h, layout.reduce_motion) = (w, h, reduce_motion);
                    if doubled {
                        let more = layout.keys.clone();
                        layout.keys.extend(more);
                    }
                    let (backdrop, overlay) = views_at(m, &layout, 0.0).map_err(ThmCompileError::Build)?;
                    let lists: Vec<&[u8]> = [backdrop.as_deref(), overlay.as_deref()].into_iter().flatten().collect();
                    gates::flicker(&m.model.ops, &lists).map_err(ThmCompileError::Gate)?;
                }
            }
        }
    }
    if !m.views_use_clock {
        for b in &m.boxes {
            let blob = |i: u32| (i != 0).then(|| &m.blobs[i as usize - 1].0[..]);
            let lists: Vec<&[u8]> = [blob(b.backdrop), blob(b.overlay)].into_iter().flatten().collect();
            gates::flicker(&m.model.ops, &lists).map_err(ThmCompileError::Gate)?;
        }
        return Ok(());
    }
    let mut boxes = vec![VIEW_BOXES[0], VIEW_BOXES[VIEW_BOXES.len() / 2], VIEW_BOXES[VIEW_BOXES.len() - 1]];
    boxes.extend(extra.first());
    for (w, h) in boxes {
        for (dark, reduce_motion) in [(false, false), (true, false), (false, true), (true, true)] {
            for clock_ms in [0.0, 250.0, 600.0, 1000.0] {
                let layout = LayoutState { view_w: w, view_h: h, dark, reduce_motion, clock_ms, ..LayoutState::default() };
                let (backdrop, overlay) = views_at(m, &layout, clock_ms).map_err(ThmCompileError::Build)?;
                let lists: Vec<&[u8]> = [backdrop.as_deref(), overlay.as_deref()].into_iter().flatten().collect();
                gates::flicker(&m.model.ops, &lists).map_err(ThmCompileError::Gate)?;
            }
        }
    }
    Ok(())
}

/// The keyboard's own check of views it evaluates itself (a box the main app did not compile, a clock tick): over
/// the limit, the views are left out and the theme draws without them, never the flicker.
fn guarded(m: &Modl, views: Views) -> Views {
    let lists: Vec<&[u8]> = [views.0.as_deref(), views.1.as_deref()].into_iter().flatten().collect();
    if gates::flicker(&m.model.ops, &lists).is_err() { (None, None) } else { views }
}

/// A theme's backdrop and overlay views as drawn into one box.
type Views = (Option<Vec<u8>>, Option<Vec<u8>>);
/// A THM, the box its views were drawn into ([`BakeKey`]'s env) and the images bound then.
type ViewKey = ([u8; 32], (u32, u32, bool, bool), [u8; 32]);

fn views_at(m: &Modl, layout: &LayoutState, clock_ms: f32) -> Result<Views, BuildError> {
    let Some((source, params)) = &m.views else { return Ok((None, None)) };
    // The contract of `view`: the clock a view reads is the host's clock modulo `VIEW_CLOCK_PERIOD_MS`, so everything a
    // clock-driven view can draw is seen by one pass over the period (the flash gate does that pass).
    let clock_ms = if m.views_use_clock { clock_ms.rem_euclid(VIEW_CLOCK_PERIOD_MS) } else { clock_ms };
    let env = view_env_for_layout(layout, clock_ms);
    meowpuut_script::bake_theme_views_for_kdl(source, params, &env).map(|o| o.value).map_err(BuildError::Script)
}

/// The built-in skin with the host's 候選配色 applied: one THM per (skin, palette) (plan §1 "palette 是 build 輸入軸").
pub fn compile_builtin_thm(skin_id: &str, palette_index: u8) -> Result<CompiledThm, ThmCompileError> {
    let skin = builtin(skin_id).ok_or_else(|| ThmCompileError::Build(BuildError::UnknownBuiltin(skin_id.into())))?;
    let layout = LayoutState { palette_index, ..LayoutState::default() };
    let params = builtin_layout_params(skin, &layout).map_err(ThmCompileError::Build)?;
    compile_thm(skin.source, &params, ThmCompileOptions { builtin: true, ..ThmCompileOptions::default() })
}

/// The precompiled built-in THMs (`skins/builtin/thm/`), built from `skins/builtin/*.meow` by
/// `MEW_WRITE_THM=1 cargo test -p meowpuut-kdl --test thm_builtin`; the same test fails when one is stale.
pub fn builtin_thm(skin_id: &str, palette_index: u8) -> Option<&'static [u8]> {
    if palette_index > 5 {
        return None;
    }
    let skin = builtin(skin_id)?;
    let p = if skin.candidate_palette { usize::from(palette_index) } else { 0 };
    let i = crate::builtins::BUILTINS.iter().position(|b| b.id == skin.id)?;
    Some(BUILTIN_THM[i][p])
}

macro_rules! thm_file {
    ($id:literal, $p:literal) => {
        include_bytes!(concat!("../../../../skins/builtin/thm/", $id, "-", $p, ".thm")) as &'static [u8]
    };
}

macro_rules! palettes {
    ($id:literal) => {
        [thm_file!($id, "0"), thm_file!($id, "1"), thm_file!($id, "2"), thm_file!($id, "3"), thm_file!($id, "4"), thm_file!($id, "5")]
    };
}

/// In `BUILTINS` order; skins without a palette param have one THM, repeated.
static BUILTIN_THM: [[&[u8]; 6]; 5] = [
    palettes!("current"),
    palettes!("classic"),
    palettes!("pixel"),
    [thm_file!("centenary", "0"); 6],
    [thm_file!("glyph", "0"); 6],
];

/// The decoded `MODL` of the theme worn: one copy (`thm.model`, plan §5).
static THM_MODELS: Mutex<Lru<[u8; 32], Arc<Modl>>> = Mutex::new(Lru::new(THM_MODEL_CAP));
const THM_MODEL_CAP: usize = 1;
/// The parsed `FONT` atlas of the theme worn, by THM.
static THM_FONTS: Mutex<Lru<[u8; 32], Arc<FontAtlas>>> = Mutex::new(Lru::new(THM_MODEL_CAP));
/// Views drawn into a box, for themes with views: by THM and box, like [`BakeKey`]'s env.
static THM_VIEWS: Mutex<Lru<ViewKey, ViewBake>> = Mutex::new(Lru::new(BAKED_CAP));

type ViewBake = Arc<Views>;

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    // A poisoned lock only means another build panicked; the cached values are immutable.
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Boxes whose views the extension had to evaluate itself; the host hands them to the main app's next compile.
/// A report queue, not a cache: at most [`VIEW_MISS_CAP`] boxes (128 bytes), kept until the host drains it, so
/// neither the view cache's eviction nor `release_bakes` loses a report.
static VIEW_MISSES: Mutex<Vec<(f32, f32)>> = Mutex::new(Vec::new());
const VIEW_MISS_CAP: usize = 16;

/// The boxes (`view_w`, `view_h`) a built THM had no precompiled views for, each once; empties the list. Hand them
/// back as [`ThmCompileOptions::extra_boxes`]. A box is evaluated here once while it stays among the four views
/// kept; if memory pressure or other boxes evict it, it is evaluated again, and reported again only after a drain.
pub fn take_view_misses() -> Vec<(f32, f32)> {
    std::mem::take(&mut *lock(&VIEW_MISSES))
}

pub(crate) fn release_thm_caches() {
    lock(&THM_MODELS).clear();
    lock(&THM_FONTS).clear();
    lock(&THM_VIEWS).clear();
}

/// SHA-256 of the image slots as `Debug` text, streamed ([`BakeKey::of`] does the same): two tables alike hash alike.
fn images_digest(images: &meowpuut_script::host::ImageSlotTable, keys_of: Option<&LayoutState>) -> [u8; 32] {
    use sha2::Digest;
    struct Feed(sha2::Sha256);
    impl std::fmt::Write for Feed {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0.update(s.as_bytes());
            Ok(())
        }
    }
    let mut feed = Feed(sha2::Sha256::new());
    std::fmt::Write::write_fmt(&mut feed, format_args!("{images:?}")).expect("hashing never fails");
    if let Some(layout) = keys_of {
        for k in &layout.keys {
            std::fmt::Write::write_fmt(&mut feed, format_args!("{:?}", (k.x, k.y, k.w, k.h, k.row, k.col, k.role as u8, k.dimmed))).expect("hashing never fails");
        }
    }
    feed.0.finalize().into()
}

/// Decoded THM models and view bakes held, for memory probes and tests.
#[must_use]
pub fn thm_model_count() -> usize {
    lock(&THM_MODELS).len() + lock(&THM_VIEWS).len() + lock(&THM_FONTS).len()
}

pub(crate) fn modl_of(thm: &Thm<'_>) -> Result<Arc<Modl>, ThmBuildError> {
    let hash = thm.content_hash();
    if let Some(m) = lock(&THM_MODELS).get(&hash).cloned() {
        return Ok(m);
    }
    let (bytes, _) = thm.section(Tag::MODL).expect("open() requires MODL");
    let m = Arc::new(modl::decode(bytes).ok_or(ThmBuildError::ModlSchema)?);
    lock(&THM_MODELS).put(hash, Arc::clone(&m));
    Ok(m)
}

/// The views at clock 0 for this box: the main app's fragment when it compiled the box (and no image is bound, which
/// a fragment was not drawn with), else evaluated once here, kept, and the box reported.
fn views_for_box(thm: &Thm<'_>, m: &Modl, layout: &LayoutState) -> Result<Views, ThmBuildError> {
    let (w_bits, h_bits, flags) = modl::ViewBox::key(layout.view_w, layout.view_h, layout.dark, layout.reduce_motion);
    // Views that read the keys are drawn for these keys: no precompiled fragment, and the cache holds per layout.
    let by_keys = m.views.as_ref().is_some_and(|(source, _)| overlay_views_read_keys(source));
    let plain = layout.images == meowpuut_script::host::ImageSlotTable::empty() && !by_keys;
    if plain {
        if let Some((backdrop, overlay)) = m.fragment((w_bits, h_bits, flags)) {
            return Ok((backdrop.map(<[u8]>::to_vec), overlay.map(<[u8]>::to_vec)));
        }
    }
    let key = (thm.content_hash(), (w_bits, h_bits, layout.dark, layout.reduce_motion), images_digest(&layout.images, by_keys.then_some(layout)));
    if let Some(v) = lock(&THM_VIEWS).get(&key).cloned() {
        return Ok((*v).clone());
    }
    let v = Arc::new(guarded(m, views_at(m, layout, 0.0).map_err(ThmBuildError::Build)?));
    lock(&THM_VIEWS).put(key, Arc::clone(&v));
    if plain && !m.views_use_clock {
        let mut misses = lock(&VIEW_MISSES);
        let b = (layout.view_w, layout.view_h);
        if misses.len() < VIEW_MISS_CAP && !misses.contains(&b) {
            misses.push(b);
        }
    }
    Ok((*v).clone())
}

/// The theme's `FONT` glyph table when its model sets type from it. A THM whose `FONT` is absent or not one this Core
/// reads (a later version, left out by `thm::index`; a table that does not parse) draws in the host's own type:
/// the theme is whole without it (THM.md §4).
fn font_of(thm: &Thm<'_>, model: &ThemeModel) -> Option<Arc<FontAtlas>> {
    model.font.as_ref()?;
    let hash = thm.content_hash();
    if let Some(a) = lock(&THM_FONTS).get(&hash).cloned() {
        return Some(a);
    }
    let (bytes, _) = thm.section(Tag::FONT)?;
    // The table only: the pages are the host's to upload from the mapped section.
    let atlas = Arc::new(FontAtlas::parse_table(bytes).ok()?);
    lock(&THM_FONTS).put(hash, Arc::clone(&atlas));
    Some(atlas)
}

/// Builds the keyboard `MDL1` from an opened THM. Draws the very bytes [`build_keyboard`] draws from the source the
/// THM was compiled from, with the same layout.
pub fn build_keyboard_thm(thm: &Thm<'_>, layout: &LayoutState) -> Result<Built, ThmBuildError> {
    build_keyboard_thm_env(thm, layout, &Env::default())
}

/// [`build_keyboard_thm`] under the host's quantized environment: the theme's `env` picks that match `env` replace
/// the palette groups they name (value 0, "unknown", matches none).
pub fn build_keyboard_thm_env(thm: &Thm<'_>, layout: &LayoutState, env: &Env) -> Result<Built, ThmBuildError> {
    CLOCK_HZ.with(|c| c.set(0));
    let m = modl_of(thm)?;
    let (backdrop, overlay) = if m.views.is_some() {
        if m.views_use_clock && !layout.reduce_motion {
            need_clock(VIEW_CLOCK_HZ);
        }
        if layout.clock_ms > 0.0 && m.views_use_clock {
            // `draw.field` keeps its clock (PLAN §1): the one view the extension evaluates per tick.
            guarded(&m, views_at(&m, layout, layout.clock_ms).map_err(ThmBuildError::Build)?)
        } else {
            views_for_box(thm, &m, layout)?
        }
    } else {
        (None, None)
    };
    let _font = font::enter(font_of(thm, &m.model));
    let picked: Vec<&EnvPick> = m.model.env_picks.iter().filter(|p| env.value_on(p.axis) == p.value).collect();
    let (mdl, over_budget) = if picked.is_empty() {
        emit::emit_keyboard_noting(&m.model, layout, backdrop.as_deref(), overlay.as_deref(), &Plates::default())
    } else {
        let mut worn = m.model.clone();
        for p in picked {
            for &g in &p.groups {
                worn.light.take_group(&p.light, g);
                worn.dark.take_group(&p.dark, g);
            }
        }
        emit::emit_keyboard_noting(&worn, layout, backdrop.as_deref(), overlay.as_deref(), &Plates::default())
    };
    Ok(Built { mdl, undrawn: m.model.undrawn.clone(), over_budget })
}

/// The static snapshot a THM carries, light or dark (`None` when it has none).
pub fn thm_snapshot(thm: &Thm<'_>, dark: bool) -> Option<Vec<u8>> {
    thm::snapshot(thm.bytes(), dark).ok().flatten().map(<[u8]>::to_vec)
}

/// The model bytes a THM decodes to and the ones its source bakes to (tests: the round trip loses nothing).
#[doc(hidden)]
pub fn model_round_trip(thm: &Thm<'_>, source: &str, params: &ParamOverrides) -> (Vec<u8>, Vec<u8>) {
    let (bytes, _) = thm.section(Tag::MODL).expect("MODL");
    let decoded = modl::decode(bytes).expect("schema");
    let env = view_env_for_layout(&snapshot_layout(false), 0.0);
    let bake = bake_theme_for_kdl(source, params, &env).expect("compiles").value;
    let fresh = ThemeModel::from_expanded(&bake.expanded, bake.shaders, None, None).expect("builds");
    (modl::model_bytes(&decoded.model), modl::model_bytes(&fresh))
}
