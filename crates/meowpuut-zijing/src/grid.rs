//! `#[repr(C)]` POD output types shared across Rust, WASM linear memory, and the `mpz_*` C ABI.

/// Quad kind / flag bits on [`MpzQuad::flags`].
pub const MPZ_QUAD_SOLID: u16 = 0;
pub const MPZ_QUAD_GLYPH: u16 = 1 << 0;
pub const MPZ_QUAD_EARTH: u16 = 1 << 1;
pub const MPZ_QUAD_PIXEL_TEXT: u16 = 1 << 2;
pub const MPZ_QUAD_HALO: u16 = 1 << 3;
pub const MPZ_QUAD_CENTRE: u16 = 1 << 4;
pub const MPZ_QUAD_WEIGHT_500: u16 = 1 << 5;
pub const MPZ_QUAD_WEIGHT_700: u16 = 1 << 6;
pub const MPZ_QUAD_HEAVY_BOLD: u16 = 1 << 7;
pub const MPZ_QUAD_TEAR: u16 = 1 << 8;

/// Cell flag bits on [`MpzCell::flags`].
pub const MPZ_CELL_ACTIVE: u8 = 1 << 0;
pub const MPZ_CELL_COVER: u8 = 1 << 1;
pub const MPZ_CELL_BODY: u8 = 1 << 2;
pub const MPZ_CELL_SHADE: u8 = 1 << 3;
pub const MPZ_CELL_SOLID: u8 = 1 << 4;

/// One cell of a scene plane or ground row (`#[repr(C)]`, 44 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct MpzCell {
    /// Shared `AtlasCatalog` glyph ID (`0` when the cell carries no glyph).
    pub glyph_id: u16,
    /// Owning layer index into `Engine::layers()`.
    pub layer: u8,
    /// Bitmask of `MPZ_CELL_*` flags.
    pub flags: u8,
    /// `m × m` sub-block bitmask (`m <= 4`) covered in `paper_rgb`.
    pub cover_mask: u16,
    /// `m × m` sub-block bitmask covered in `body_rgb` (night plane body).
    pub body_mask: u16,
    /// `m × m` sub-block bitmask covered in `shade_rgb` (flank dither screen).
    pub shade_mask: u16,
    /// `m × m` sub-block bitmask (`m <= 4`) covered in `ink_rgb` (solid outlines / heavy screen).
    pub solid_mask: u16,
    /// Cell size in whole points.
    pub cell_px: u8,
    /// Sub-blocks per cell side (`m`: `2`, `3`, or `4`).
    pub sub_div: u8,
    /// Rendered font size in whole points (`round(cell * face_scale)` or heavy patch size).
    pub font_px: u8,
    /// Weight code (`0` = 400, `1` = 500, `2` = 700, `3` = heavy 2-pass).
    pub weight_code: u8,
    /// Cell top-left X in 1/256 points (`Q24.8`).
    pub cell_x_q8: i32,
    /// Cell top-left Y in 1/256 points (`Q24.8`).
    pub cell_y_q8: i32,
    /// Glyph centre X in 1/256 points (`Q24.8`).
    pub glyph_x_q8: i32,
    /// Glyph centre Y in 1/256 points (`Q24.8`).
    pub glyph_y_q8: i32,
    /// Horizontal world cell offset (`off`) for this layer / ground row.
    pub motion_step: i32,
    pub paper_rgb: u32,
    pub body_rgb: u32,
    pub shade_rgb: u32,
    pub ink_rgb: u32,
    /// Deterministic 32-bit visual signature of this cell (used for dirty-cell detection).
    pub signature: u32,
}

impl MpzCell {
    pub fn compute_signature(&self) -> u32 {
        let mut h: u32 = 2_166_136_261;
        let mut mix = |v: u32| {
            h = (h ^ v).wrapping_mul(16_777_619);
        };
        mix((self.glyph_id as u32) | ((self.flags as u32) << 16) | ((self.weight_code as u32) << 24));
        mix((self.cover_mask as u32) | ((self.body_mask as u32) << 16));
        mix((self.shade_mask as u32) | ((self.solid_mask as u32) << 16));
        mix(self.cell_x_q8 as u32);
        mix(self.cell_y_q8 as u32);
        mix((self.cell_px as u32) | ((self.sub_div as u32) << 8) | ((self.font_px as u32) << 16));
        if self.glyph_id != 0 {
            mix((self.glyph_x_q8 >> 5) as u32);
            mix((self.glyph_y_q8 >> 5) as u32);
            mix(self.ink_rgb);
        } else if self.solid_mask != 0 {
            mix(self.ink_rgb);
        }
        if self.cover_mask != 0 {
            mix(self.paper_rgb);
        }
        if self.body_mask != 0 {
            mix(self.body_rgb);
        }
        if self.shade_mask != 0 {
            mix(self.shade_rgb);
        }
        h
    }
}

/// Metadata for one cell plane (`0` = sky, back layers, ground, front layers).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct MpzLayerMeta {
    pub kind: u8, // 0 = sky, 1 = land, 2 = skyline, 3 = stems, 4 = ground
    pub cover: u8,
    pub cell_px: u8,
    pub sub_div: u8,
    pub y0: i16,
    pub y1: i16,
    pub cell_start: u32,
    pub cell_count: u32,
    pub row_start: u32,
    pub row_count: u32,
    pub motion_step: i32,
    pub slip_q4: i32,
}

/// Metadata for one row within a cell plane (needed because ground rows can vary `cell_px` / `motion_step`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct MpzRowMeta {
    pub layer: u8,
    pub cell_px: u8,
    pub sub_div: u8,
    pub weight_code: u8,
    pub y: i16,
    pub r_index: i16,
    pub cols: u16,
    pub reserved: u16,
    pub cell_start: u32,
    pub motion_step: i32,
}

/// Per-frame motion and world state snapshot (`#[repr(C)]`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct MpzMotionState {
    pub scene_id: u8,
    pub dark: u8,
    pub resting: u8,
    pub cats_dirty: u8,
    pub tick: i32,
    pub epoch: i32,
    pub epoch_milli: i32,
    pub pos_milli: i64,
    pub target_milli: i64,
    pub distance: u64,
    pub fog_milli: i32,
    pub form_milli: i32,
    pub fore_x_q4: i32,
    pub earth_spin_milli: i32,
}

/// GPU instanced quad / draw primitive (`#[repr(C)]`, 24 bytes, coordinates in `Q24.8` = 1/256 pt).
///
/// - When `(flags & MPZ_QUAD_GLYPH) != 0`: `glyph_id` is an `AtlasCatalog` ID,
///   `(x_q8, y_q8)` is the glyph centre in 1/256 pt, `w_q8` is `font_px << 8`.
/// - When `(flags & MPZ_QUAD_PIXEL_TEXT) != 0`: `glyph_id` is an `AtlasCatalog` ID
///   rendered as 1-bit pixel text at `size = w_q8 >> 8`, `scale = h_q8 >> 8`.
/// - When `(flags & MPZ_QUAD_EARTH) != 0`: `(x_q8, y_q8, w_q8, h_q8)` bounds the Earth disc.
/// - Otherwise (`MPZ_QUAD_SOLID`): axis-aligned rectangle `(x_q8, y_q8, w_q8, h_q8)` in 1/256 pt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct MpzQuad {
    pub x_q8: i32,
    pub y_q8: i32,
    pub w_q8: i32,
    pub h_q8: i32,
    /// `0xRRGGBBAA` unpremultiplied sRGB + alpha.
    pub rgba: u32,
    pub glyph_id: u16,
    pub flags: u16,
}

/// Named sub-slices inside the engine's quad buffer for layered WebGL2 / Metal compositors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct MpzPassRange {
    pub kind: u8,
    pub layer_index: u8,
    pub y0: i16,
    pub y1: i16,
    pub x0: i16,
    pub x1: i16,
    pub quad_start: u32,
    pub quad_count: u32,
}

/// Key slot rectangle in keyboard points (`1/256 pt`, `Q24.8`) for key-region legibility checks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct MpzKeyRect {
    pub x_q8: i32,
    pub y_q8: i32,
    pub w_q8: i32,
    pub h_q8: i32,
    /// `0` = open regular/function key, `1` = accent/return solid vermilion key, `2` = space bar rule.
    pub role: u8,
    pub reserved: [u8; 3],
}

/// Contrast evaluation for one key region (`#[repr(C)]`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct MpzKeyContrast {
    pub bg_rgb: u32,
    pub fg_rgb: u32,
    /// Effective WCAG contrast ratio × 1000 (accounts for open-key paper halo, accent plate, or disc cutout).
    pub effective_ratio_milli: u32,
    /// Raw WCAG contrast ratio × 1000 between `fg_rgb` and area-averaged scene background inside the key slot.
    pub region_ratio_milli: u32,
    pub legible: u8,
    pub reserved: [u8; 3],
}

/// Cat state snapshot (`#[repr(C)]`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct MpzCatView {
    pub cat_id: u8,
    pub pose: u8,
    pub face: u8,
    pub flags: u8, // bit0=eyes_only, bit1=suit, bit2=hop, bit3=z, bit4=on_lane
    pub x_q4: i32,
    pub top_q4: i32,
    pub px_q4: i32,
}
