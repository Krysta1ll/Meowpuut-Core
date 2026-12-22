//! The Mew release's version table (docs/mew/VERSIONS.md). Each format keeps
//! its constant next to its encoder; this module only names them together so a
//! release has one place to read them from.

/// `@meow 8.0`: the language version a header must name for the 8.0 front end
/// (LANGUAGE.md §2) and the `lang` field of every MBC1 module (§16.3).
pub const LANGUAGE: (u8, u8) = (8, 0);

/// The header line for [`LANGUAGE`], as written in sources and shown to users.
pub const HEADER: &str = "@meow 8.0";

pub use crate::drawlist::{VERSION as MDL1, VERSION_V2 as MDL1_V2, VERSION_V3 as MDL1_V3, VERSION_V4 as MDL1_V4};
pub use crate::mbc::format::COST_TABLE as MBC1_COST_TABLE;
pub use crate::mbc::save_msb1::MSB1_VERSION as MSB1;
pub use crate::outfit::tables::GARMENTS_VERSION as GARMENT_TABLE;

