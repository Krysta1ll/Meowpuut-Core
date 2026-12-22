//! The real art both apps draw with (platform fonts, cat sprites), loaded at golden time so the
//! reference raster can be compared with device captures. Never bundled into an app.

use crate::ref_cats::RefCats;
use crate::ref_font::RefFonts;

pub struct RefAssets {
    pub fonts: RefFonts,
    pub cats: RefCats,
}
