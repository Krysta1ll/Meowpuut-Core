#![forbid(unsafe_code)]
//! The visual studio's wasm surface (S0, CORE_API C16): the DTOs and every op live in `meowpuut-studio-api`, shared
//! with the C and JNI entries; this module is the name the wasm ABI and its tests have always used.

pub use meowpuut_studio_api::studio;
