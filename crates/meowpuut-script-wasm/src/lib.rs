#![deny(unsafe_code)]
//! `mew.wasm`: the front end of 喵嗚 / Mew (`meowpuut-script`) behind a C ABI
//! for the browser playground (meowpuut.com `/play/`).
//!
//! The wrapper adds no language logic. [`run()`] calls the public pipeline of
//! `meowpuut-script` and puts what it returns into one serialisable result
//! document; [`describe()`] copies the crate's static tables into one
//! reference document. [`abi`] is the only place with `unsafe` code. For
//! keyboard imports, the separate
//! `mew_import_theme` export uses the same product bake as the mobile apps.
//!
//! The same two functions are a plain Rust API for `mew-sitegen`, so the
//! documentation checks its examples with exactly what the playground shows.
//!
//! Stack: no minimum stack is required beyond what any WASM module gets.
//! Every recursive walk of `meowpuut-script` carries a depth budget
//! (LANGUAGE.md §3.4, `limits::EVAL_DEPTH`) and the whole pipeline is tested on a 256 KiB
//! thread in optimised builds; an over-deep input is a diagnostic, never a
//! trap. Unoptimised builds need about 512 KiB.

pub mod abi;
pub mod describe;
pub mod kdl;
#[cfg(feature = "garment")]
pub mod garment;
pub mod outfit;
pub mod run;
pub mod studio;
pub mod thm;
pub mod studio_api;
pub mod vm;
#[cfg(feature = "zijing")]
pub mod zijing;

pub use describe::{describe, Reference};
#[cfg(feature = "garment")]
pub use garment::{garment, GarmentResult};
pub use outfit::{outfit, OutfitResult};
pub use run::{run, RunResult};
#[cfg(feature = "zijing")]
pub use zijing::{render_scene_mdl1 as zijing_render_scene, scene_count as zijing_count, scene_meta as zijing_meta, SceneMeta};
