//! Mew `MDL1` keyboard draw lists: first-party built-in skins, the keyboard builder
//! (`@meow 8.0 for keyboard.theme` and the `@meow <=6.0` adapter), glyph atlases and the
//! reference rasterizer used for conformance goldens and posters (never for live rendering).

pub mod atlas;
pub mod builder;
pub mod builtins;
pub mod layout;
pub mod profile;
mod legends;
mod path_ex;
pub mod poster;
pub mod raster;
pub mod ref_assets;
pub mod ref_cats;
pub mod ref_font;
pub mod ref_scene;
pub mod ref_shader;
pub mod shader_proof;
pub mod safety;
pub mod shapes;
pub mod studio;
pub mod system_text;
pub mod thm;

pub use builder::eval_view_to_mdl1;
