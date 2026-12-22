#![forbid(unsafe_code)]
//! 字景 scene catalog and `MDL1` frame renderer backed by `meowpuut-zijing`'s cached registry.
//!
//! Each `.meow` preset is parsed and checked once per process inside `meowpuut-zijing::registry`;
//! per-frame calls evaluate directly into `MDL1` without re-parsing.

use meowpuut_script::ParamOverrides;
use meowpuut_zijing::{
    render_scene_idx_mdl1 as eval_scene_mdl1, Framing, PROGRAMS, SCENE_PROGRAMS, SHIPPED_SCENE_COUNT,
};
use serde::Serialize;

/// Metadata for one registered 字景 scene (indices `0..22`).
#[derive(Clone, Debug, Serialize)]
pub struct SceneMeta {
    pub index: u32,
    pub id: &'static str,
    pub slug: &'static str,
    pub label: &'static str,
    pub shipped: bool,
    pub hero_field: bool,
}

/// Number of registered 字景 scenes (`22`).
pub const fn scene_count() -> u32 {
    SCENE_PROGRAMS as u32
}

/// Metadata table for all registered 字景 scenes in registry order (`0..22`).
pub fn scene_meta() -> Vec<SceneMeta> {
    PROGRAMS[..SCENE_PROGRAMS]
        .iter()
        .enumerate()
        .map(|(i, def)| SceneMeta {
            index: i as u32,
            id: def.id,
            slug: def.slug,
            label: def.label,
            shipped: i < SHIPPED_SCENE_COUNT,
            hero_field: def.hero_field,
        })
        .collect()
}

/// Renders one frame of scene `scene_idx` (`0..22`) into validated-shape `MDL1` bytes.
///
/// `width_px` and `height_px` are physical canvas pixels; logical points are derived as
/// `(width_px / dpr, height_px / dpr)`. Returns `None` on invalid inputs or evaluation failure.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_mdl1(
    scene_idx: u32,
    framing: u32,
    width_px: u32,
    height_px: u32,
    dpr: f32,
    dark: bool,
    clock_s: f32,
    _pointer_x: f32,
    _pointer_y: f32,
    _intensity: f32,
) -> Option<Vec<u8>> {
    let framing = Framing::from_u32(framing)?;
    if width_px == 0 || height_px == 0 || !dpr.is_finite() || dpr <= 0.0 || !clock_s.is_finite() {
        return None;
    }
    let box_w = width_px as f32 / dpr;
    let box_h = height_px as f32 / dpr;
    if !box_w.is_finite() || !box_h.is_finite() || box_w <= 0.0 || box_h <= 0.0 {
        return None;
    }
    eval_scene_mdl1(scene_idx as usize, framing, box_w, box_h, dark, clock_s, &ParamOverrides::default()).ok()
}
