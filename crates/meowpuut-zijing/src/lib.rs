#![forbid(unsafe_code)]
//! Shared deterministic fixed-point 字景 scene core for Web, iOS keyboard, and Android keyboard.

pub mod atlas;
pub mod cats;
pub mod fx;
pub mod grid;
pub mod registry;
pub mod scenes;
pub mod strip;
pub mod world;

pub use atlas::{AtlasCatalog, AtlasGlyph, GlyphFace, Hue, Palette, PaletteMode, PoolId};
pub use cats::{CatFace, CatId, CatPose, CatState, StampId};
pub use grid::{
    MpzCatView, MpzCell, MpzKeyContrast, MpzKeyRect, MpzLayerMeta, MpzMotionState, MpzPassRange,
    MpzQuad, MpzRowMeta, MPZ_CELL_ACTIVE, MPZ_CELL_BODY, MPZ_CELL_COVER, MPZ_CELL_SHADE,
    MPZ_CELL_SOLID, MPZ_QUAD_CENTRE, MPZ_QUAD_EARTH, MPZ_QUAD_GLYPH, MPZ_QUAD_HALO,
    MPZ_QUAD_HEAVY_BOLD, MPZ_QUAD_PIXEL_TEXT, MPZ_QUAD_SOLID, MPZ_QUAD_TEAR, MPZ_QUAD_WEIGHT_500,
    MPZ_QUAD_WEIGHT_700,
};
pub use scenes::{
    DeviceClass, GroundKind, JourneyLeg, JourneyPool, JourneyWalk, SceneId, SCENE_COUNT,
    SHIPPED_SCENE_COUNT,
};
pub use registry::{
    render_scene_idx_mdl1, render_scene_mdl1, Framing, SceneDef, SceneError, PROGRAMS, SCENE_PROGRAMS,
};
pub use world::{Appearance, Engine, GroundMode, LayoutConfig, FINE, FORM_TICKS, FPS};
