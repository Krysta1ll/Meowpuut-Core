//! The bridge from a solved page (`MLY1` / `MLC1`, plan C3) to what the builder draws: `mkd_build_thm` takes ids, not
//! geometry, so the keys' frames, the bar and the candidate cells all come from the layout the handle solved.

use std::sync::Arc;

use super::{CandidateItem, KeyMetric, KeyRole, KeyTurn, LayoutState, ThemeModel};
use crate::layout::mlc::{CellKind, Cells};
use crate::layout::{CatSeating, HeightRule, Heights, Layout, LayoutTheme, SlotRole};
use crate::thm::Thm;

/// The text on one key (`MKDKeyFace`).
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyFace<'a> {
    pub text: &'a str,
    pub hint: &'a str,
    pub icon_id: u8,
    /// bit0 menu dot, bit1 dimmed.
    pub flags: u8,
    pub label_pt: u8,
}

/// `MKDBuildInput`, decoded and checked at the boundary.
#[derive(Clone, Debug, Default)]
pub struct BuildParams<'a> {
    /// bit0 dark, bit1 high contrast, bit2 reduce motion, bit3 reduce transparency, bit4 sensitive, bit5 chevron enabled.
    pub flags: u32,
    pub scroll: f32,
    pub clock_ms: f32,
    /// `0xFFFF` none.
    pub popup_key: u16,
    pub palette_index: u8,
    pub effects_tier: u8,
    pub glass_shape_override: u8,
    pub glyph_scene: u8,
    pub glyph_distance: i64,
    /// The host's quantized environment (`MKDBuildInput.env`): the theme's `env` picks key off it.
    pub env: super::Env,
    pub faces: Vec<KeyFace<'a>>,
    pub cell_texts: Vec<&'a str>,
}

/// What a theme says about its layout, from its model: cat seating, the glass's rim, the per-form heights. (`LAYO`
/// schema 0 carries no rules; C4a adds the `place` rules on top of this.)
#[must_use]
fn layout_theme_of(tm: &ThemeModel) -> LayoutTheme {
    let seating = match tm.cat_seating.as_str() {
        "hidden" => None,
        "edges" => Some(CatSeating::Edges),
        _ => Some(CatSeating::Perched),
    };
    let rim = match tm.glass_shape.as_str() {
        "wave" => 0.065,
        "cloud" => 0.16,
        _ => 0.0,
    };
    let rule = |r: Option<super::model::HeightRule>| r.map(|r| HeightRule { n: r.pct, min: r.min, max: r.max });
    let h = &tm.layout.heights;
    let heights = Heights {
        ime: rule(h[0]).unwrap_or(HeightRule::DEFAULT),
        nine_key: rule(h[1]),
        panel: rule(h[2]),
        handwriting: rule(h[3]),
        float: rule(h[4]),
        in_for_block: false,
    };
    LayoutTheme { seating, rim, heights, ..LayoutTheme::default() }
}

/// Why a request was refused (the FFI maps all of them to `MKD_E_LAYOUT_INPUT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeError {
    /// The solved page has no request attached (it was read from bytes, not solved here).
    NoRequest,
    /// `faces` is not one per slot.
    FaceCount,
    /// `cell_texts` is not one per request cell.
    CellTextCount,
}

/// The builder's [`LayoutState`] for a solved page, its cells and the host's texts.
pub fn layout_state(layout: &Arc<Layout>, cells: Option<&Cells>, p: &BuildParams<'_>) -> Result<LayoutState, BridgeError> {
    let input = layout.input.as_ref().ok_or(BridgeError::NoRequest)?;
    if p.faces.len() != layout.keys.len() {
        return Err(BridgeError::FaceCount);
    }
    let keys = layout
        .keys
        .iter()
        .zip(&input.slots)
        .zip(&p.faces)
        .map(|((k, s), face)| KeyMetric {
            id: format!("r{}c{}", s.row, s.col),
            label: face.text.to_owned(),
            hint: face.hint.to_owned(),
            pinyin_hint: String::new(),
            x: k.cx - k.w / 2.0,
            y: k.cy - k.h / 2.0,
            w: k.w,
            h: k.h,
            corner_radius: k.shape_param,
            row: u16::from(s.row),
            col: u16::from(s.col),
            role: match s.role {
                SlotRole::Character => KeyRole::Character,
                SlotRole::Utility => KeyRole::Utility,
                SlotRole::Accent => KeyRole::Accent,
                SlotRole::Space => KeyRole::Space,
            },
            icon_id: face.icon_id,
            has_menu_dot: face.flags & 1 != 0,
            dimmed: face.flags & 2 != 0,
            label_pt: f32::from(face.label_pt),
        })
        .collect();
    let mut candidates = Vec::new();
    let mut label_pt = Vec::new();
    let mut angles = Vec::new();
    // The index in the request of each drawn candidate: `anchor cell=n` needs a cell that is on the page.
    let mut drawn: Vec<usize> = Vec::new();
    if let Some(cells) = cells {
        if p.cell_texts.len() != cells.cells.len() {
            return Err(BridgeError::CellTextCount);
        }
        let [bx, _, bw, _] = layout.bar;
        for (i, c) in cells.cells.iter().enumerate() {
            let Some([cx, cy, w, h, angle]) = cells.cell_at(i, p.scroll) else { continue };
            // A cell scrolled off an arc or path track has no place on it (w = h = 0): nothing to draw.
            if w <= 0.0 || h <= 0.0 {
                continue;
            }
            // Cells off the bar's ends are not drawn (the apps' strip clips them; the list stays within budget). The
            // expanded panel's cells are judged against the panel's own rectangle on both axes.
            let off = match layout.cell_plan.as_ref().filter(|_| cells.panel) {
                Some(plan) => {
                    let [px, py, pw, ph] = plan.panel;
                    cx + w / 2.0 < px || cx - w / 2.0 > px + pw || cy + h / 2.0 < py || cy - h / 2.0 > py + ph
                }
                None => {
                    // A column bar scrolls vertically: cells past its top or bottom are as far off as those past a strip's ends.
                    cx + w / 2.0 < bx
                        || cx - w / 2.0 > bx + bw
                        || cells.scroll_axis == 2 && !cells.panel && (cy + h / 2.0 < layout.bar[1] || cy - h / 2.0 > layout.bar[1] + layout.bar[3])
                }
            };
            if off {
                continue;
            }
            // The drawn pill is the apps' own: 0.70 × the glass, centred in the cell, not the cell's whole band.
            let pill = layout.cell_plan.as_ref().map_or(h, |plan| plan.pill.min(h));
            candidates.push(CandidateItem {
                text: p.cell_texts[usize::from(c.src)].to_owned(),
                x: cx - w / 2.0,
                y: cy - pill / 2.0,
                w,
                h: pill,
                selected: c.flags & 2 != 0,
                secondary: cells.kinds.get(usize::from(c.src)) == Some(&CellKind::Status),
            });
            label_pt.push(c.label_pt);
            angles.push(angle);
            drawn.push(i);
        }
    }
    Ok(LayoutState {
        view_w: layout.touchable[2],
        view_h: layout.touchable[3],
        scale: input.scale,
        bar_x: layout.bar[0],
        bar_y: layout.bar[1],
        bar_w: layout.bar[2],
        bar_h: layout.bar[3],
        grid_rows: u16::from(input.rows),
        grid_cols: u16::from(input.reference_columns),
        dark: p.flags & 1 != 0,
        high_contrast: p.flags & 2 != 0,
        reduce_motion: p.flags & 4 != 0,
        opaque: p.flags & 8 != 0,
        palette_index: p.palette_index,
        // The page was solved with the user's glass shape when MLI1 carried it; that one is what is drawn.
        glass_shape_override: if input.glass_override() != 0 { input.glass_override() } else { p.glass_shape_override },
        effects_tier: p.effects_tier,
        glyph_scene: p.glyph_scene,
        keys,
        candidates,
        popup_key: (p.popup_key != 0xFFFF && usize::from(p.popup_key) < layout.keys.len()).then_some(p.popup_key),
        clock_ms: p.clock_ms,
        chevron_enabled: p.flags & 32 != 0,
        glyph_distance: p.glyph_distance,
        candidate_label_pt: label_pt,
        candidate_angle: angles,
        key_turns: key_turns(layout),
        // `MKDKeyFace` carries no Pinyin reading: a solved page draws none.
        pinyin_breathes: false,
        // MKDBuildInput.flags bit4: a password field shows no click position (no REACT, no hit-point effects).
        sensitive: p.flags & 16 != 0,
        // The seats the theme's own `cat X: place | anchor` rules gave; the others keep the theme's arrangement.
        cats: std::array::from_fn(|i| {
            let c = layout.cats[i];
            if !(layout.cat_ruled[i] && c.flags & 1 != 0) {
                return None;
            }
            // `anchor cell=n`: on the n-th candidate (counted from 1) where it is now; no such cell, no seat.
            if c.anchor == 2 {
                let n = usize::from(c.anchor_index).checked_sub(1)?;
                let [cx, cy, _, h, _] = cells.filter(|_| drawn.contains(&n)).and_then(|cs| cs.cell_at(n, p.scroll)).filter(|f| f[2] > 0.0)?;
                return Some(super::CatPlace { cx, cy: cy - h / 2.0 - c.size / 2.0 - 2.0, size: c.size, rot: 0.0 });
            }
            Some(super::CatPlace { cx: c.cx, cy: c.cy, size: c.size, rot: c.angle })
        }),
        geometry: Some(Arc::clone(layout)),
        ..LayoutState::default()
    })
}

/// The turn, z and legend mode of each key of a solved page; empty when every key is upright at z 0 (the list is then
/// the one an unsolved page draws, byte for byte).
pub fn key_turns(layout: &Layout) -> Vec<KeyTurn> {
    if layout.keys.iter().all(|k| k.angle == 0.0 && k.z == 0) {
        return Vec::new();
    }
    layout.keys.iter().map(|k| KeyTurn { angle: k.angle, z: k.z, legend_follow: k.legend_mode == 1 }).collect()
}

/// `mkd_build_thm`: the keyboard draw list of an opened THM over a solved page.
pub fn build_thm(thm: &Thm<'_>, layout: &Arc<Layout>, cells: Option<&Cells>, p: &BuildParams<'_>) -> Result<Vec<u8>, BuildThmError> {
    let state = layout_state(layout, cells, p).map_err(BuildThmError::Bridge)?;
    super::build_keyboard_thm_env(thm, &state, &p.env).map(|b| b.mdl).map_err(BuildThmError::Build)
}

#[derive(Debug)]
pub enum BuildThmError {
    Bridge(BridgeError),
    Build(super::ThmBuildError),
}

/// [`layout_theme_of`] for an opened THM (its decoded model is the cached one the builds use), plus the `layout {}`
/// rules of its `LAYO` section (schema 1). A `LAYO` of schema 0, or one this Core cannot read, is "no rules": the
/// page is the apps' own grid.
pub fn layout_theme_of_thm(thm: &Thm<'_>) -> Result<LayoutTheme, super::ThmBuildError> {
    let m = super::compile::modl_of(thm)?;
    let mut theme = layout_theme_of(&m.model);
    // A block of only the legacy host lines (`metrics`, `row`, `marks`) says nothing: the page stays the apps' own grid.
    if let Some(spec) = thm.section(crate::thm::Tag::LAYO).and_then(|(body, _)| spec_of_layo(body)).filter(|s| *s != crate::layout::spec::LayoutSpec::default()) {
        theme.heights = spec.heights;
        theme.spec = Some(spec);
    }
    Ok(theme)
}

/// `LAYO` schema 1: `u32 struct_size (8)`, `u32 schema (1)`, `u32 len`, the rules' text.
fn spec_of_layo(body: &[u8]) -> Option<crate::layout::spec::LayoutSpec> {
    let mut r = crate::thm::Reader::new(body);
    (r.u32()? == 8 && r.u32()? == 1).then_some(())?;
    let text = std::str::from_utf8(r.blob()?).ok()?;
    crate::layout::spec::LayoutSpec::parse(text).ok()
}
