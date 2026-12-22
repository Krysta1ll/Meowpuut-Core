//! The kdl half of the studio API (S0, CORE_API C17/C18 and the glue for
//! C1): templates as Mew source, a draft compiled to `THM1`, and the host
//! seam of `meowpuut_script::studio::bridge` where geometry, cost and feel
//! answers will plug in as C4a/C4b/C7/C8 land.
//!
//! Source edits themselves live in `meowpuut_script::studio` (pure text);
//! this module is what needs the builder.

use crate::builder::{compile_thm, CompiledThm, ThmCompileError, ThmCompileOptions};
use crate::builtins::BUILTINS;
use crate::builder::layout_theme_of_thm;
use crate::layout::check::validate;
use crate::layout::mli::{DeckPlan, FLAG_MIMIMO, FLAG_MOMO};
use crate::layout::{resolve, Idiom, LayoutInput, RowAlign, Slot, SlotClass, SlotRole};
use crate::builder::{build_keyboard_thm, LayoutState};
use crate::layout::matrix::{self, Matrix};
use crate::thm::{self, Reader, Tag};
use meowpuut_script::studio::bridge::{Arranged, Hit, CostLine, FeelCue, FeelTable, Pending, PreviewHint, Signals, StudioHost};
use meowpuut_script::studio::layout_check::{BoxRole, KeyBox, Level, LayoutIssue};
use meowpuut_script::drawlist::FrameState;
use meowpuut_script::ParamOverrides;

/// One "start from a template" entry (C18): the embedded first-party source,
/// so the app keeps no second copy.
#[derive(Clone, Copy, Debug)]
pub struct Template {
    pub id: &'static str,
    pub source: &'static str,
}

/// The built-in skins' Mew source, in catalogue order. Style templates of
/// the gallery join this list when their package merges.
pub fn templates() -> Vec<Template> {
    BUILTINS.iter().map(|b| Template { id: b.id, source: b.source }).collect()
}

/// The draft as a `THM1` (not marked built-in). Two compiles of the same
/// source and params give the same bytes.
pub fn compile_draft(source: &str, params: &ParamOverrides) -> Result<CompiledThm, ThmCompileError> {
    compile_thm(source, params, ThmCompileOptions::default())
}

/// The letters page the studio draws and checks: 10 / 9 / shift + 7 + delete / symbols, language, space, return.
pub fn letters_page(view_w: f32, idiom: Idiom) -> LayoutInput {
    let slot = |row: u8, col: u8, units: f32, align: RowAlign, role: SlotRole, class: SlotClass| Slot {
        row,
        col,
        role,
        class,
        required: true,
        enabled: true,
        has_menu: false,
        align,
        units,
    };
    let chr = (SlotRole::Character, SlotClass::Plain);
    let mut slots = Vec::new();
    for col in 0..10 {
        slots.push(slot(0, col, 1.0, RowAlign::Centered, chr.0, chr.1));
    }
    for col in 0..9 {
        slots.push(slot(1, col, 1.0, RowAlign::Centered, chr.0, chr.1));
    }
    for col in 0..9u8 {
        let (u, role, class) = match col {
            0 => (1.32, SlotRole::Utility, SlotClass::Shift),
            8 => (1.32, SlotRole::Utility, SlotClass::Delete),
            _ => (1.0, chr.0, chr.1),
        };
        slots.push(slot(2, col, u, RowAlign::SplitEdges, role, class));
    }
    let bottom = [(1.25, SlotRole::Utility, SlotClass::Page), (1.25, SlotRole::Utility, SlotClass::Lang), (0.0, SlotRole::Space, SlotClass::Space), (2.25, SlotRole::Accent, SlotClass::Return)];
    for (col, (u, role, class)) in bottom.into_iter().enumerate() {
        slots.push(slot(3, col as u8, u, RowAlign::Justified, role, class));
    }
    LayoutInput {
        host: None,
        view_w,
        avail_h: 600.0,
        scale: 3.0,
        text_scale: 1.0,
        height_pref: 1.0,
        safe_left: 0.0,
        safe_right: 0.0,
        safe_bottom: 0.0,
        page_id: 0,
        idiom,
        deck_plan: DeckPlan::Default,
        rows: 4,
        base_rows: 4,
        reference_columns: 10,
        flags: FLAG_MIMIMO | FLAG_MOMO,
        slots,
    }
}

/// The draft's `layout { }` solved on `page`.
fn solve_draft(source: &str, params: &ParamOverrides, page: &LayoutInput) -> Result<crate::layout::Layout, String> {
    let bytes = compile_draft(source, params).map_err(|e| e.to_string())?.bytes;
    let opened = thm::open(&bytes).map_err(|e| format!("{e:?}"))?;
    let theme = layout_theme_of_thm(&opened).map_err(|e| e.to_string())?;
    resolve(&page.encode(), &theme).map_err(|e| format!("{e:?}"))
}

/// C3: the parts under `(x, y)` on `page`, top first: keys whose own hit shape holds the point (highest `z`, then
/// the later slot, as the keyboard's own hit test orders them), then the chevron and idle items, the cats, the
/// candidate bar and the deck. A part under another is reachable by taking the next entry (long-press cycling).
pub fn pick_page(source: &str, params: &ParamOverrides, page: &LayoutInput, x: f32, y: f32) -> Result<Vec<Hit>, String> {
    let layout = solve_draft(source, params, page)?;
    let inside = |r: [f32; 4]| r[2] > 0.0 && x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3];
    let mut keys: Vec<(usize, &crate::layout::KeyBox)> = layout.keys.iter().enumerate().filter(|(_, k)| crate::layout::hit::key_contains(&layout, k, x, y)).collect();
    keys.sort_by(|a, b| b.1.z.cmp(&a.1.z).then(b.0.cmp(&a.0)));
    let mut out = Vec::new();
    for (_, k) in keys {
        let Some(s) = page.slots.get(usize::from(k.slot)) else { continue };
        let role = match (s.role, s.class) {
            (SlotRole::Space, _) => "space",
            (SlotRole::Accent, _) | (_, SlotClass::Return) => "accent",
            (SlotRole::Utility, _) => "util",
            _ => "keys",
        };
        out.push(Hit { part_id: format!("key:{}.{}", s.row, s.col), role: Some(role.into()), z: k.z });
    }
    if let Some(i) = crate::layout::hit::hit_item(&layout, x, y) {
        out.push(Hit { part_id: if i == 0 { "chevron".into() } else { "idle".into() }, role: None, z: 0 });
    }
    // One part for both cats (`cats` in `parts()`), as the part catalogue names it.
    if layout.cats.iter().any(|c| c.flags & 1 != 0 && (x - c.cx).hypot(y - c.cy) <= c.size / 2.0) {
        out.push(Hit { part_id: "cats".into(), role: None, z: 0 });
    }
    // The cells sit on the bar's glass: the cells first, the glass under them (take the next entry to reach it).
    if inside(layout.bar) {
        out.push(Hit { part_id: "candidates".into(), role: None, z: 0 });
        out.push(Hit { part_id: "bar".into(), role: None, z: 0 });
    }
    if inside(layout.deck) {
        out.push(Hit { part_id: "deck".into(), role: None, z: 0 });
    }
    Ok(out)
}

/// C9: the theme's `layout { }` solved on `page`: every key's frame, hit shape and z as the studio draws its handles,
/// with the engine's own findings placed on `key:<row>.<col>`.
pub fn arrange_page(source: &str, params: &ParamOverrides, page: &LayoutInput) -> Result<Arranged, String> {
    let layout = solve_draft(source, params, page)?;
    let part = |slot: u16| page.slots.get(usize::from(slot)).map_or_else(|| format!("slot:{slot}"), |s| format!("key:{}.{}", s.row, s.col));
    let keys = layout
        .keys
        .iter()
        .map(|k| {
            let s = page.slots.get(usize::from(k.slot));
            let role = match s.map(|s| (s.role, s.class)) {
                Some((SlotRole::Space, _)) => BoxRole::Space,
                Some((_, SlotClass::Return)) => BoxRole::Return,
                Some((_, SlotClass::Delete)) => BoxRole::Delete,
                Some((SlotRole::Character, _)) => BoxRole::Character,
                _ => BoxRole::Other,
            };
            let [l, t, r, b] = k.hit;
            let (sin, cos) = k.angle.sin_cos();
            let hit = [(l, t), (r, t), (r, b), (l, b)].iter().map(|&(x, y)| (k.cx + x * cos - y * sin, k.cy + x * sin + y * cos)).collect();
            KeyBox { part: part(k.slot), role, cx: k.cx, cy: k.cy, w: k.w, h: k.h, angle: k.angle, hit, z: k.z }
        })
        .collect();
    let issues = validate(&layout, page)
        .into_iter()
        .map(|f| LayoutIssue {
            code: f.code.as_str(),
            level: if f.code.is_error() { Level::Error } else { Level::Warning },
            parts: f.slot.map(|s| vec![part(s)]).unwrap_or_default(),
            measured: f32::NAN,
            required: f32::NAN,
            fix: String::new(),
            detail: f.detail,
        })
        .collect();
    Ok(Arranged { keys, dropped_cells: 0, issues })
}

/// The host the studio runs against: arranging is the engine's; pick, cost and feel are still pending their packages.
#[derive(Clone, Debug)]
pub struct KdlStudio {
    pub page: LayoutInput,
}

impl Default for KdlStudio {
    fn default() -> Self {
        KdlStudio { page: letters_page(393.0, Idiom::Phone) }
    }
}

impl StudioHost for KdlStudio {
    fn arrange(&self, src: &str, view: (f32, f32)) -> Result<Arranged, Pending> {
        let mut page = self.page.clone();
        page.view_w = view.0;
        arrange_page(src, &ParamOverrides::default(), &page).map_err(|_| Pending("C6: the draft does not compile"))
    }
    fn pick(&self, src: &str, view: (f32, f32), x: f32, y: f32) -> Result<Vec<Hit>, Pending> {
        let mut page = self.page.clone();
        page.view_w = view.0;
        pick_page(src, &ParamOverrides::default(), &page, x, y).map_err(|_| Pending("the draft does not compile"))
    }
    fn cost(&self, src: &str) -> Result<Vec<CostLine>, Pending> {
        cost_lines(src, &ParamOverrides::default()).map_err(|_| Pending("the draft does not compile"))
    }
    fn feel(&self, src: &str) -> Result<FeelTable, Pending> {
        open_draft(src).ok().and_then(|b| feel_of(&b)).ok_or(Pending("the draft does not compile"))
    }
    fn hint(&self, src: &str) -> Result<PreviewHint, Pending> {
        open_draft(src).ok().and_then(|b| hint_of(&b)).ok_or(Pending("the draft does not compile"))
    }
    fn preview(&self, src: &str, dark: bool, signals: &Signals, scale: f32) -> Result<(u32, u32, Vec<u8>), Pending> {
        preview_rgba(src, dark, signals, scale).map_err(|_| Pending("the draft does not compile"))
    }
}

/// The draft compiled with default params: the bytes `feel_of`, `hint_of` and the builders read.
pub fn draft_thm(src: &str) -> Result<Vec<u8>, String> {
    open_draft(src).map_err(|e| e.to_string())
}

fn open_draft(src: &str) -> Result<Vec<u8>, ThmCompileError> {
    compile_draft(src, &ParamOverrides::default()).map(|c| c.bytes)
}

/// The draft built at the studio's phone view; the encoder's own account of what it left out comes with it.
fn built_draft(bytes: &[u8], dark: bool) -> Result<crate::builder::Built, String> {
    let t = thm::open(bytes).map_err(|e| format!("{e:?}"))?;
    let layout = LayoutState { view_w: 393.0, view_h: 260.0, dark, ..LayoutState::default() };
    build_keyboard_thm(&t, &layout).map_err(|e| e.to_string())
}

/// C7: what the draft costs against each budget it is held to. A draft that does not fit is not degraded: the line
/// is over its limit and says so (the compiler also refuses to write such a THM, `E-BUD`).
pub fn cost_lines(src: &str, params: &ParamOverrides) -> Result<Vec<CostLine>, String> {
    let line = |what: &str, used: u64, limit: u64| CostLine { what: what.into(), part: None, used, limit, corner: None };
    let bytes = match compile_draft(src, params) {
        Ok(c) => c.bytes,
        Err(ThmCompileError::OverBudget(what)) => return Ok(vec![line(&format!("draw list: {what}"), 1, 0)]),
        Err(ThmCompileError::TooLarge { bytes, .. }) => return Ok(vec![line("THM bytes", bytes as u64, thm::MAX_BYTES as u64)]),
        // A draft that does not compile has no cost to report; the caller must not read that as "free".
        Err(e) => return Err(e.to_string()),
    };
    let mut out = vec![line("THM bytes", bytes.len() as u64, thm::MAX_BYTES as u64)];
    for dark in [false, true] {
        let Ok(built) = built_draft(&bytes, dark) else { continue };
        let mdl = &built.mdl;
        let ops = u64::from(u16::from_le_bytes([mdl[6], mdl[7]]));
        let len = u64::from(u32::from_le_bytes([mdl[8], mdl[9], mdl[10], mdl[11]]));
        let side = if dark { "dark" } else { "light" };
        out.push(CostLine { what: format!("draw ops ({side})"), part: None, used: ops, limit: 65_535, corner: None });
        out.push(CostLine { what: format!("draw list bytes ({side})"), part: None, used: len, limit: 1024 * 1024, corner: None });
        if let Some(what) = built.over_budget {
            out.push(CostLine { what: format!("left out ({side}): {what}"), part: None, used: 1, limit: 0, corner: None });
        }
    }
    Ok(out)
}

/// C8 on the matrix (LAYOUT.md §8, quick form) for the studio's letters page: E-LAY-007 (cell order) and E-LAY-009
/// (op budget) join the arranger's own findings. Findings are what the theme adds to the plain grid.
pub fn matrix_issues(src: &str, page: &LayoutInput) -> Result<Vec<LayoutIssue>, String> {
    let bytes = open_draft(src).map_err(|e| e.to_string())?;
    let opened = thm::open(&bytes).map_err(|e| format!("{e:?}"))?;
    let theme = layout_theme_of_thm(&opened).map_err(|e| e.to_string())?;
    let part = |slot: u16| page.slots.get(usize::from(slot)).map_or_else(|| format!("slot:{slot}"), |s| format!("key:{}.{}", s.row, s.col));
    Ok(matrix::run(&theme, std::slice::from_ref(page), &Matrix::quick())
        .into_iter()
        .map(|f| LayoutIssue {
            code: f.code.as_str(),
            level: if f.code.is_error() { Level::Error } else { Level::Warning },
            parts: f.slot.map(|s| vec![part(s)]).unwrap_or_default(),
            measured: f32::NAN,
            required: f32::NAN,
            fix: String::new(),
            detail: format!("{} ({} cases)", f.detail, f.cases),
        })
        .collect())
}

/// C13: the `FEEL` section of a compiled theme (empty when the theme has none).
pub fn feel_of(bytes: &[u8]) -> Option<FeelTable> {
    let t = thm::open(bytes).ok()?;
    let Some((body, _)) = t.section(Tag::FEEL) else { return Some(FeelTable::default()) };
    let mut r = Reader::new(body);
    let _size = r.u32()?;
    let (sounds, haptics, n) = (r.u8()?, r.u8()?, r.u8()?);
    r.u8()?;
    let (_, _) = (r.u32()?, r.u32()?);
    let mut cues = Vec::new();
    for _ in 0..n {
        cues.push(FeelCue { event: r.u8()?, role: r.u8()?, sound: r.u8()?, haptic: r.u8()?, volume: r.u8()?, pitch: r.u8()? });
        r.u16()?;
    }
    Some(FeelTable { sounds, haptics, cues })
}

/// C10: the `HINT` section (idle redraw rate, env axes the theme reads).
pub fn hint_of(bytes: &[u8]) -> Option<PreviewHint> {
    let t = thm::open(bytes).ok()?;
    let (body, _) = t.section(Tag::HINT)?;
    let mut r = Reader::new(body);
    r.u32()?;
    let live = r.u8()?;
    let rate = r.u8()?;
    let field_clock_hz = r.u16()?;
    for _ in 0..8 {
        r.u16()?;
    }
    let env_axes = r.u32()?;
    Some(PreviewHint { idle_hz: if live != 0 { rate } else { 0 }, env_axes, field_clock_hz })
}

/// C10/C17: the draft drawn at `signals` by the reference rasterizer. A thumbnail is the same call at rest
/// (`Signals` of an empty script) and a small `scale`; the reference raster is not a pixel standard (CORE_API C17).
pub fn preview_rgba(src: &str, dark: bool, signals: &Signals, scale: f32) -> Result<(u32, u32, Vec<u8>), String> {
    let bytes = open_draft(src).map_err(|e| e.to_string())?;
    let built = built_draft(&bytes, dark)?;
    let frame = FrameState {
        clock_ms: signals.clock_ms,
        energy: signals.energy,
        wpm: signals.wpm,
        combo: signals.combo,
        tap_count: signals.tap_count,
        return_age_ms: signals.return_age_ms,
        space_age_ms: signals.space_age_ms,
        ..FrameState::default()
    };
    crate::raster::rasterize_rgba(&built.mdl, &frame, scale).map_err(|e| format!("{e:?}"))
}
