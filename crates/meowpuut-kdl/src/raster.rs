//! Reference `MDL1` rasterizer (tests, conformance goldens, posters, and widget fallbacks).
//!
//! Never used for live keyboard rendering on iOS or Android (which replay on Metal / AGSL / GLES3).

use std::collections::BTreeMap;

use meowpuut_script::drawlist::*;
use meowpuut_script::host::MISSING_IMAGE_PLACEHOLDER_RGBA;
use meowpuut_script::mbc::SpriteDef;
use meowpuut_script::text::{char_advance, justify_line_positions};

use crate::ref_assets::RefAssets;
use crate::ref_font::{PixelFaces, RefFonts};
use crate::ref_scene::{self, SceneFrame};
use crate::ref_shader::{Program, V};
use crate::atlas::{icon_coverage, lookup_pixel_glyph, pixel_atlas_r8, ref_glyph, sample_cat, sample_glyph, PIXEL_ATLAS_SIDE};
use crate::path_ex;
use crate::shapes::{flatten_bezier, polygon_sdf, shadow_coverage, shape_sdf};

/// G-07: a straight-alpha `RGBA8` texture a `PARTICLES` op can name (a
/// compiled sprite or a decoded local image).
#[derive(Clone, Debug)]
pub struct ParticleTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// `TEXT_BOX` span decorations, in multiples of `size` (`CANVAS.md` §8.10 leaves them to the
/// replayer): oblique slant (x per y, about 11.3°), bar thickness, and bar centres from the
/// baseline (underline below, strike at half the MPGT x-height above).
const ITALIC_SHEAR: f32 = 0.2;
const DECORATION_T: f32 = 0.07;
const UNDERLINE_Y: f32 = 0.11;
const STRIKE_Y: f32 = -0.25;

/// What a texture particle shows when its image is not on this device
/// (`LANGUAGE.md` §9.5).
const MISSING_TEXEL: [f32; 4] = [0.5, 0.5, 0.5, 1.0];

#[derive(Clone, Debug)]
struct ShaderSpec {
    kind: u8,
    /// `kind = 16`: the GLSL ES 3.00 text of the author's function, parsed; `None` when it did not parse (the box is
    /// left undrawn and the id is listed in [`Rasterizer::undrawn_shaders`], never replaced by a look-alike). With it, the
    /// SHA-256 of the `SHADER_DEF` after its id: what [`ShaderCache`] knows the shader by across rasterizers.
    custom: Option<(std::rc::Rc<Program>, [u8; 32])>,
    opacity: f32,
    accent: u32,
    speed: f32,
    intensity: f32,
    scale: f32,
}

/// A `CLIP` made under a rotating or skewing transform: pixel centres are tested in the clip's
/// own space (`inv` maps view points there), against the half-open `rect` `[x0, x1) × [y0, y1)`.
#[derive(Clone, Copy, Debug, Default)]
struct ClipShape {
    inv: [f32; 6],
    rect: [f32; 4],
}

#[derive(Clone, Copy, Debug)]
struct State {
    xform: [f32; 6],
    inv: [f32; 6],
    alpha: f32,
    /// Pixel bounds `[x0, y0, x1, y1)` of the clip; exact for axis-aligned clips.
    clip_px: [i32; 4],
    /// Clips that are not axis-aligned in device space; the validator allows at most 4 live clips.
    clip_shapes: [ClipShape; 4],
    clip_shape_count: u8,
    blend: BlendMode,
    /// `ANIM_KEY` tint: fills whose colour equals `rest_fill` (the plate) draw `now` instead.
    fill_override: Option<(u32, u32)>,
    /// A `TIMELINE` tint: straight `[r, g, b, mix]`; every fill in the scope moves that far toward `rgb`.
    tint: Option<[f32; 4]>,
    /// A `TIMELINE` `catPose` / `imageFrame` for the scope's `CAT` / `IMAGE` ops.
    cat_pose: Option<u8>,
    image_frame: u8,
    /// `CLIP_PATH` masks live in this scope chain (indices into [`Rasterizer::masks`]).
    masks: [u32; 4],
    mask_n: u8,
    /// `ANIM_KEY` key index in the active scope, for `capShader`'s `mew_pressAge`.
    key_index: Option<u16>,
    /// Set once a frame-reading op (`ANIM_*`, an active `TIMELINE`, an emitter, a shader) has shaped this scope: what is
    /// drawn from here to the `POP` depends on the frame, so its bounds are the pixels that can change ([`Rasterizer::dirty`]).
    scoped: bool,
}

/// The pixel coverage of a `CLIP_PATH`: inside `bbox` (`[x0, y0, x1, y1)`) the stored coverage, outside none.
struct Mask {
    bbox: [i32; 4],
    cov: Vec<f32>,
}

pub struct Rasterizer<'a> {
    /// Real fonts and cat sprites; `None` draws the asset-free `MPGT`/silhouette reference.
    assets: Option<&'a RefAssets>,
    pub width_px: u32,
    pub height_px: u32,
    pub scale: f32,
    /// Premultiplied sRGB in `[0.0..=1.0]`, 4 floats per pixel (`r_pre, g_pre, b_pre, a`).
    buf: Vec<[f32; 4]>,
    stack: Vec<State>,
    cur: State,
    shaders: BTreeMap<u16, ShaderSpec>,
    textures: BTreeMap<(u8, u16), ParticleTexture>,
    /// `IMAGE_DEF` pixel size per slot, as this list declared it.
    image_defs: [Option<(u32, u32)>; IMAGE_SLOTS_V3],
    masks: Vec<Mask>,
    /// Event ages for the v3 scene ops (`MKDFrameState2`); everything "has not happened" until set.
    pub scene: SceneFrame,
    /// One per `POSE` of the list, from the caller's [`Scene`]; empty = the list at rest.
    pub poses: Vec<PoseOut>,
    /// Per replay: the list's key centres, the bar's centre and the `REACT` table's verdict.
    key_centres: Vec<(u16, (f32, f32))>,
    bar_centre: Option<(f32, f32)>,
    react: ref_scene::ReactEval,
    timeline_react_ord: usize,
    emitter_react_ord: usize,
    /// Version-3 ops this raster has no drawing for (C5a's key ops, `BLUR_GROUP`), by opcode, once each.
    pub undrawn_ops: Vec<u8>,
    /// `EMITTER`s of kernel 16 (the author's GPU `pos`/`look`), which the raster does not run.
    pub undrawn_emitters: u32,
    /// The host's tone (`dark` uniform of the author's shaders); `false` = light.
    pub dark: bool,
    /// Pixel fonts for codepoints the `MPGT` table lacks (`MDL1.md` §5.1); without them such glyphs are left out and
    /// counted in [`Rasterizer::missing_pixel_glyphs`].
    pixel_faces: Option<std::rc::Rc<PixelFaces>>,
    /// Codepoints a pixel `TEXT` or `GLYPH_RUN` could not draw, in first-seen order.
    pub missing_pixel_glyphs: Vec<u32>,
    /// Custom shaders (`kind = 16`) this replay could not run, by `shader_id`.
    pub undrawn_shaders: Vec<u16>,
    /// Union of the bounds of everything drawn in a frame-dependent scope, `[x0, y0, x1, y1)`, empty when `x0 >= x1`.
    dirty: std::cell::Cell<[i32; 4]>,
    /// Pixels the drawing ops looped over (their bounds clipped to the window): the compile's measure of cost, the same on
    /// every platform.
    work: std::cell::Cell<u64>,
    /// Actual shader interpreter steps executed during this replay (used to bill dry scans accurately).
    dry_steps: std::cell::Cell<u64>,
    /// The bounds the last `screen_bounds` found, as a real replay would loop over them (a dry one is handed an empty box).
    last_bounds: std::cell::Cell<[i32; 4]>,
    /// A dry replay walks the list and keeps the state, the dirty bounds and the work, and writes no pixel.
    pub dry: bool,
    /// Author shaders are drawn at the clock 0 with no tap in play, and what they gave is kept in [`Rasterizer::shader_cache`]
    /// for the next replay: for a shader proven slow that answers no tap, the picture it adds is the same at every instant
    /// the flash gate replays, and running the interpreter again would only cost.
    pub freeze_shaders: bool,
    /// When `true` (flash gate replays), sample custom shaders on block grids with spatial hashing instead of per pixel.
    pub block_shaders: bool,
    /// Shared between the replays of one scenario (clone the `Rc`).
    pub shader_cache: std::rc::Rc<std::cell::RefCell<ShaderCache>>,
}

/// What a frozen shader gave for one box: its colour at each pixel of the box's bounds.
#[derive(Default)]
pub struct ShaderCache {
    colours: std::collections::HashMap<ShaderKey, std::rc::Rc<Vec<[f32; 4]>>>,
    charged: std::collections::HashSet<ShaderKey>,
}

/// Most evaluations of an author's live/tap shader for one box.
const SHADER_EVALS: f32 = 4096.0;
/// ... and for a box under a fifth of the view (a key's).
const SHADER_EVALS_SMALL: f32 = 64.0;
/// Grid sizes for clock-only frozen shaders (only rendered once at clock 0).
const SHADER_EVALS_FROZEN: f32 = 1024.0;
const SHADER_EVALS_SMALL_FROZEN: f32 = 36.0;

/// The shader by its content ([`ShaderSpec::custom`]), never by where its parse sits in memory: each replay parses it
/// anew, and an address the allocator may or may not hand out again made what a measuring was charged depend on the
/// process's other allocations (a work-budget verdict that changed with whatever else the app was doing).
type ShaderKey = ([u8; 32], [u32; 9], u32, u32, bool, [i32; 4], [u32; 6], u32);

/// The centre of the first op that has a position in the open scope (up to its `POP`): what a `TIMELINE` turns,
/// scales and tints about (`MDL1.md` §6 item 8).
fn scope_centre(rest: &[RawOp<'_>]) -> Option<(f32, f32)> {
    let mut depth = 0u32;
    for op in rest {
        let p = op.payload;
        let boxed = |at: usize| (rd_f32(p, at) + rd_f32(p, at + 8) * 0.5, rd_f32(p, at + 4) + rd_f32(p, at + 12) * 0.5);
        match op.opcode {
            OP_PUSH => depth += 1,
            OP_POP if depth == 0 => return None,
            OP_POP => depth -= 1,
            OP_RECT | OP_RRECT | OP_GRAD_LINEAR | OP_GRAD_RADIAL | OP_SILHOUETTE | OP_SHADOW_DROP | OP_MATERIAL_BACKDROP | OP_GRAD_CONIC => {
                return Some(boxed(0));
            }
            OP_SHADE | OP_SHADE_RECT | OP_IMAGE => return Some(boxed(4)),
            OP_CIRCLE | OP_ELLIPSE => return Some((rd_f32(p, 0), rd_f32(p, 4))),
            OP_CAT | OP_SPRITE => return Some((rd_f32(p, 4), rd_f32(p, 8))),
            _ => {}
        }
    }
    None
}

/// Validates `mdl` up to version 4 (a version-5 list is refused whole) and lists its ops.
fn checked_ops(mdl: &[u8]) -> Result<(Header, Vec<RawOp<'_>>), ValidateError> {
    let header = validate_with_max_version(mdl, 1024 * 1024, 65_535, VERSION_V4)?;
    let mut ops = Vec::with_capacity(usize::from(header.op_count));
    let mut at = HEADER_LEN;
    while at < mdl.len() {
        let size = usize::from(u16::from_le_bytes([mdl[at + 2], mdl[at + 3]]));
        ops.push(RawOp { opcode: mdl[at], flags: mdl[at + 1], payload: &mdl[at + 4..at + size] });
        at += size;
    }
    Ok((header, ops))
}

fn invert_affine(m: [f32; 6]) -> [f32; 6] {
    let [a, b, c, d, tx, ty] = m;
    let det = a * d - b * c;
    if det.abs() < 1.0e-7 {
        return [1.0, 0.0, 0.0, 1.0, -tx, -ty];
    }
    let inv_d = 1.0 / det;
    let ia = d * inv_d;
    let ib = -b * inv_d;
    let ic = -c * inv_d;
    let id = a * inv_d;
    [ia, ib, ic, id, -(ia * tx + ic * ty), -(ib * tx + id * ty)]
}

fn mul_affine(m0: [f32; 6], m1: [f32; 6]) -> [f32; 6] {
    let [a0, b0, c0, d0, tx0, ty0] = m0;
    let [a1, b1, c1, d1, tx1, ty1] = m1;
    [
        a0 * a1 + c0 * b1,
        b0 * a1 + d0 * b1,
        a0 * c1 + c0 * d1,
        b0 * c1 + d0 * d1,
        a0 * tx1 + c0 * ty1 + tx0,
        b0 * tx1 + d0 * ty1 + ty0,
    ]
}

fn premul(c: u32, alpha_mul: f32) -> [f32; 4] {
    let [r, g, b, a] = unpack_rgba(c);
    let af = (f32::from(a) / 255.0) * alpha_mul.clamp(0.0, 1.0);
    [(f32::from(r) / 255.0) * af, (f32::from(g) / 255.0) * af, (f32::from(b) / 255.0) * af, af]
}

/// Premultiplied sample at `(u, v)` of the unit square, clamped to the edge:
/// nearest for sprites, bilinear for images.
fn sample_texture(t: &ParticleTexture, u: f32, v: f32, linear: bool) -> [f32; 4] {
    let at = |x: i64, y: i64| {
        let x = x.clamp(0, i64::from(t.width) - 1) as usize;
        let y = y.clamp(0, i64::from(t.height) - 1) as usize;
        let i = (y * t.width as usize + x) * 4;
        let a = f32::from(t.rgba[i + 3]) / 255.0;
        [f32::from(t.rgba[i]) / 255.0 * a, f32::from(t.rgba[i + 1]) / 255.0 * a, f32::from(t.rgba[i + 2]) / 255.0 * a, a]
    };
    let (x, y) = (u * t.width as f32, v * t.height as f32);
    if !linear {
        return at(x.floor() as i64, y.floor() as i64);
    }
    let (x, y) = (x - 0.5, y - 0.5);
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ix, iy) = (ix as i64, iy as i64);
    let (a, b, c, d) = (at(ix, iy), at(ix + 1, iy), at(ix, iy + 1), at(ix + 1, iy + 1));
    std::array::from_fn(|k| {
        let top = a[k] + (b[k] - a[k]) * fx;
        let bottom = c[k] + (d[k] - c[k]) * fx;
        top + (bottom - top) * fy
    })
}

fn rd_f32(p: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([p[off], p[off + 1], p[off + 2], p[off + 3]])
}

fn rd_u32(p: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([p[off], p[off + 1], p[off + 2], p[off + 3]])
}

fn rd_u16(p: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([p[off], p[off + 1]])
}

impl<'a> Rasterizer<'a> {
    /// The raster's size for a view drawn at `scale` (the `width_px`, `height_px` [`Self::new`] gives).
    pub(crate) fn size_px(view_w: f32, view_h: f32, scale: f32) -> (u32, u32) {
        let sc = scale.clamp(0.05, 8.0);
        (((view_w * sc).round() as u32).clamp(1, 4096), ((view_h * sc).round() as u32).clamp(1, 4096))
    }

    pub fn new(view_w: f32, view_h: f32, scale: f32, assets: Option<&'a RefAssets>) -> Self {
        let sc = scale.clamp(0.05, 8.0);
        let (w, h) = Self::size_px(view_w, view_h, scale);
        let cur = State {
            xform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            inv: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            alpha: 1.0,
            clip_px: [0, 0, w as i32, h as i32],
            clip_shapes: [ClipShape::default(); 4],
            clip_shape_count: 0,
            blend: BlendMode::SrcOver,
            fill_override: None,
            tint: None,
            cat_pose: None,
            image_frame: 0,
            masks: [0; 4],
            mask_n: 0,
            key_index: None,
            scoped: false,
        };
        Self {
            assets,
            width_px: w,
            height_px: h,
            scale: sc,
            buf: vec![[0.0; 4]; (w * h) as usize],
            stack: Vec::with_capacity(8),
            cur,
            shaders: BTreeMap::new(),
            textures: BTreeMap::new(),
            image_defs: [None; IMAGE_SLOTS_V3],
            masks: Vec::new(),
            scene: SceneFrame::default(),
            poses: Vec::new(),
            key_centres: Vec::new(),
            bar_centre: None,
            react: ref_scene::ReactEval::default(),
            timeline_react_ord: 0,
            emitter_react_ord: 0,
            undrawn_ops: Vec::new(),
            undrawn_emitters: 0,
            dark: false,
            pixel_faces: None,
            missing_pixel_glyphs: Vec::new(),
            undrawn_shaders: Vec::new(),
            dirty: std::cell::Cell::new([i32::MAX, i32::MAX, i32::MIN, i32::MIN]),
            work: std::cell::Cell::new(0),
            dry_steps: std::cell::Cell::new(0),
            last_bounds: std::cell::Cell::new([0; 4]),
            dry: false,
            freeze_shaders: false,
            block_shaders: false,
            shader_cache: std::rc::Rc::default(),
        }
    }

    /// Draws only inside `window` (`[x0, y0, x1, y1)` in raster pixels): what lies outside is left empty.
    pub fn set_window(&mut self, window: [i32; 4]) {
        let [a, b, c, d] = self.cur.clip_px;
        self.cur.clip_px = [a.max(window[0]), b.max(window[1]), c.min(window[2]), d.min(window[3])];
    }

    /// Where the picture can change with the frame: the union of the bounds of everything drawn after a frame-reading op
    /// shaped its scope, or `None` when nothing depends on the frame.
    #[must_use]
    pub fn dirty(&self) -> Option<[i32; 4]> {
        let d = self.dirty.get();
        (d[0] < d[2] && d[1] < d[3]).then_some(d)
    }

    /// Pixels looped over so far (see the field).
    #[must_use]
    pub fn work(&self) -> u64 {
        self.work.get()
    }

    /// Shader interpreter steps actually evaluated during this replay (excluding unexecuted hypothetical blocks).
    #[must_use]
    pub fn dry_steps(&self) -> u64 {
        self.dry_steps.get()
    }

    /// Charges `n` units of work that are not pixel loops (an author shader's interpreter steps).
    pub fn charge(&self, n: u64) {
        self.work.set(self.work.get().saturating_add(n));
    }

    /// The bundled pixel fonts that draw what the `MPGT` table lacks.
    pub fn set_pixel_faces(&mut self, faces: std::rc::Rc<PixelFaces>) {
        self.pixel_faces = Some(faces);
    }

    /// Supplies the texture of sprite or image-slot `ref_id` (image slots serve `PARTICLES` and `IMAGE`).
    pub fn set_particle_texture(&mut self, shape: ParticleShape, ref_id: u16, texture: ParticleTexture) {
        assert_eq!(texture.rgba.len(), (texture.width * texture.height * 4) as usize, "particle texture size");
        self.textures.insert((shape as u8, ref_id), texture);
    }

    /// The program's own sprites (`MBC1` `ext_table` sprite table) for `SPRITE` and sprite
    /// particles, resolved with `kit_colors` by the same `SpriteDef::write_rgba` as `mpl_vm_sprite`.
    pub fn set_program_sprites(&mut self, sprites: &[SpriteDef], kit_colors: &[[f64; 4]; 14]) {
        for (i, s) in sprites.iter().enumerate() {
            let mut rgba = vec![0; s.rgba_len()];
            s.write_rgba(kit_colors, &mut rgba);
            let texture = ParticleTexture { width: u32::from(s.w), height: u32::from(s.h), rgba };
            self.set_particle_texture(ParticleShape::Sprite, i as u16, texture);
        }
    }

    /// The picture as it stands: premultiplied sRGB, four floats a pixel (`r_pre, g_pre, b_pre, a`), row by row. The
    /// flash meter reads it frame after frame without taking the raster apart.
    #[must_use]
    pub fn pixels(&self) -> &[[f32; 4]] {
        &self.buf
    }

    pub fn into_rgba8(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.buf.len() * 4);
        for [rp, gp, bp, a] in self.buf {
            if a <= 1.0e-5 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let inv = 1.0 / a;
                let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                out.extend_from_slice(&[q(rp * inv), q(gp * inv), q(bp * inv), q(a)]);
            }
        }
        out
    }

    fn tinted(&self, col: u32) -> u32 {
        match self.cur.fill_override {
            Some((rest, now)) if rest == col => now,
            _ => col,
        }
    }

    #[inline]
    fn blend_px(&mut self, ix: i32, iy: i32, mut src_pre: [f32; 4], mut cov: f32) {
        if cov <= 0.0 || !self.inside_clip_shapes(ix, iy) {
            return;
        }
        for &m in &self.cur.masks[..usize::from(self.cur.mask_n)] {
            let mask = &self.masks[m as usize];
            let [x0, y0, x1, y1] = mask.bbox;
            if ix < x0 || iy < y0 || ix >= x1 || iy >= y1 {
                return;
            }
            cov *= mask.cov[(iy - y0) as usize * (x1 - x0) as usize + (ix - x0) as usize];
        }
        if let Some([tr, tg, tb, k]) = self.cur.tint {
            let a = src_pre[3];
            src_pre = [src_pre[0] * (1.0 - k) + tr * k * a, src_pre[1] * (1.0 - k) + tg * k * a, src_pre[2] * (1.0 - k) + tb * k * a, a];
        }
        if cov <= 0.0 {
            return;
        }
        let idx = (iy as usize) * (self.width_px as usize) + (ix as usize);
        self.buf[idx] = self.cur.blend.composite(src_pre, self.buf[idx], cov);
    }

    /// The pixel-centre test of the non-axis-aligned clips (`clip_px` already bounds the rest).
    #[inline]
    fn inside_clip_shapes(&self, ix: i32, iy: i32) -> bool {
        let n = self.cur.clip_shape_count as usize;
        if n == 0 {
            return true;
        }
        let vx = (ix as f32 + 0.5) / self.scale;
        let vy = (iy as f32 + 0.5) / self.scale;
        self.cur.clip_shapes[..n].iter().all(|s| {
            let [ia, ib, ic, id, itx, ity] = s.inv;
            let (lx, ly) = (ia * vx + ic * vy + itx, ib * vx + id * vy + ity);
            let [x0, y0, x1, y1] = s.rect;
            x0 <= lx && lx < x1 && y0 <= ly && ly < y1
        })
    }

    /// `CLIP` (`CANVAS.md` §8.5): a pixel is inside iff its centre is inside the transformed rect,
    /// half-open like the GPU fill rule (a centre on the left/top edge is in, on the right/bottom
    /// edge out). Axis-aligned clips become the exact pixel rect `ceil(edge − 0.5)` (what a GPU
    /// scissor gets); rotated/skewed ones bound `clip_px` and add a centre test in their own space.
    fn apply_clip(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let [a, b, c, d, tx, ty] = self.cur.xform;
        let (lx0, lx1) = (x.min(x + w), x.max(x + w));
        let (ly0, ly1) = (y.min(y + h), y.max(y + h));
        let (mut sx0, mut sy0, mut sx1, mut sy1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for (px, py) in [(lx0, ly0), (lx1, ly0), (lx0, ly1), (lx1, ly1)] {
            let qx = (a * px + c * py + tx) * self.scale;
            let qy = (b * px + d * py + ty) * self.scale;
            sx0 = sx0.min(qx);
            sy0 = sy0.min(qy);
            sx1 = sx1.max(qx);
            sy1 = sy1.max(qy);
        }
        let axis_aligned = (b == 0.0 && c == 0.0) || (a == 0.0 && d == 0.0);
        let det = a * d - b * c;
        let lo = |v: f32| (v - 0.5).ceil() as i32;
        // A shape's AABB edge is touched only at a vertex, which may be inside: keep centres == max.
        let hi = |v: f32| if axis_aligned { (v - 0.5).ceil() as i32 } else { (v - 0.5).floor() as i32 + 1 };
        let [cx0, cy0, cx1, cy1] = self.cur.clip_px;
        self.cur.clip_px = [cx0.max(lo(sx0)), cy0.max(lo(sy0)), cx1.min(hi(sx1)), cy1.min(hi(sy1))];
        if axis_aligned {
            return;
        }
        if det == 0.0 {
            // The rect collapses to a segment: no pixel centre is inside.
            self.cur.clip_px[2] = self.cur.clip_px[0];
            return;
        }
        let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
        let inv = [ia, ib, ic, id, -(ia * tx + ic * ty), -(ib * tx + id * ty)];
        let n = self.cur.clip_shape_count as usize;
        self.cur.clip_shapes[n] = ClipShape { inv, rect: [lx0, ly0, lx1, ly1] };
        self.cur.clip_shape_count += 1;
    }

    fn local_pt(&self, ix: i32, iy: i32) -> (f32, f32) {
        let vx = (ix as f32 + 0.5) / self.scale;
        let vy = (iy as f32 + 0.5) / self.scale;
        let [ia, ib, ic, id, itx, ity] = self.cur.inv;
        (ia * vx + ic * vy + itx, ib * vx + id * vy + ity)
    }

    fn screen_bounds(&self, x: f32, y: f32, w: f32, h: f32, pad_pt: f32) -> [i32; 4] {
        let [a, b, c, d, tx, ty] = self.cur.xform;
        let (x0, y0, x1, y1) = (x - pad_pt, y - pad_pt, x + w + pad_pt, y + h + pad_pt);
        let mut sx0 = f32::INFINITY;
        let mut sy0 = f32::INFINITY;
        let mut sx1 = f32::NEG_INFINITY;
        let mut sy1 = f32::NEG_INFINITY;
        for (px, py) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
            let qx = (a * px + c * py + tx) * self.scale;
            let qy = (b * px + d * py + ty) * self.scale;
            sx0 = sx0.min(qx);
            sy0 = sy0.min(qy);
            sx1 = sx1.max(qx);
            sy1 = sy1.max(qy);
        }
        let [cx0, cy0, cx1, cy1] = self.cur.clip_px;
        let b = [
            (sx0.floor() as i32 - 1).max(cx0).max(0),
            (sy0.floor() as i32 - 1).max(cy0).max(0),
            (sx1.ceil() as i32 + 1).min(cx1).min(self.width_px as i32),
            (sy1.ceil() as i32 + 1).min(cy1).min(self.height_px as i32),
        ];
        self.last_bounds.set(b);
        if b[0] >= b[2] || b[1] >= b[3] {
            return b;
        }
        self.work.set(self.work.get().saturating_add(((b[2] - b[0]) as u64) * ((b[3] - b[1]) as u64)));
        if self.cur.scoped {
            let d = self.dirty.get();
            self.dirty.set([d[0].min(b[0]), d[1].min(b[1]), d[2].max(b[2]), d[3].max(b[3])]);
        }
        if self.dry { [b[0], b[1], b[0], b[1]] } else { b }
    }

    pub fn replay(&mut self, mdl: &[u8], frame: &FrameState) -> Result<(), ValidateError> {
        let (_, ops) = checked_ops(mdl)?;
        let mut poses = self.poses.clone();
        if poses.is_empty() {
            let mut rest = Scene::default();
            rest.load(mdl, 0.0);
            rest.frame(0.0, &mut poses);
        }
        let mut poses = poses.into_iter();
        self.prescan(&ops);
        let mut transitions = Vec::new();
        for (i, op) in ops.iter().enumerate() {
            match op.opcode {
                OP_TIMELINE => self.apply_timeline(op.payload, &ops[i + 1..], frame),
                OP_EMITTER => self.draw_emitter(op.payload, frame),
                OP_CLIP_PATH => self.apply_clip_path(op.payload),
                OP_GRAD_CONIC => self.draw_grad_conic(op.payload),
                OP_ANIM_TELEMETRY => {
                    let was = std::mem::replace(&mut self.cur.scoped, true);
                    self.draw_telemetry(op.payload, frame);
                    self.cur.scoped = was;
                }
                OP_TRANSITION => transitions.extend(ref_scene::eval_transition(op.payload, &self.scene)),
                OP_REACT | OP_RIG | OP_FIELD => {}
                OP_POSE => {
                    let pose = poses.next().unwrap_or(PoseOut::REST);
                    self.cur.scoped |= pose != PoseOut::REST;
                    self.cur.xform = mul_affine(self.cur.xform, pose.m);
                    self.cur.inv = invert_affine(self.cur.xform);
                    self.cur.alpha *= pose.alpha;
                }
                OP_SHADE_KEYS | OP_KEY_FX | OP_POPOVER_STYLE | OP_BLUR_GROUP => {
                    if !self.undrawn_ops.contains(&op.opcode) {
                        self.undrawn_ops.push(op.opcode);
                    }
                }
                _ => self.exec_op(RawOp { opcode: op.opcode, flags: op.flags, payload: op.payload }, frame),
            }
        }
        for t in transitions {
            self.apply_transition(t);
        }
        Ok(())
    }

    /// What the scene ops need from the whole list before replaying it: the keys' centres (`ANIM_KEY`), the bar's
    /// region and the `REACT` table's verdict at `self.scene`.
    fn prescan(&mut self, ops: &[RawOp<'_>]) {
        self.key_centres.clear();
        self.bar_centre = None;
        self.react = ref_scene::ReactEval::default();
        (self.timeline_react_ord, self.emitter_react_ord) = (0, 0);
        for op in ops {
            let p = op.payload;
            match op.opcode {
                OP_ANIM_KEY => self.key_centres.push((rd_u16(p, 0), (rd_f32(p, 4), rd_f32(p, 8)))),
                OP_LAYER_REGION if p[0] == 1 => {
                    self.bar_centre = Some((rd_f32(p, 4) + rd_f32(p, 12) * 0.5, rd_f32(p, 8) + rd_f32(p, 16) * 0.5));
                }
                OP_REACT => self.react = ref_scene::eval_react(p, &self.scene),
                _ => {}
            }
        }
    }

    fn exec_op(&mut self, op: RawOp<'_>, frame: &FrameState) {
        let p = op.payload;
        match op.opcode {
            OP_CLEAR => {
                let c = premul(rd_u32(p, 0), self.cur.alpha);
                let [cx0, cy0, cx1, cy1] = self.cur.clip_px;
                for iy in cy0..cy1 {
                    for ix in cx0..cx1 {
                        if self.inside_clip_shapes(ix, iy) {
                            self.buf[(iy as usize) * (self.width_px as usize) + (ix as usize)] = c;
                        }
                    }
                }
            }
            OP_PARTICLES => {
                let (vw, vh) = (self.width_px as f32 / self.scale, self.height_px as f32 / self.scale);
                let parsed = ParticlesOp::parse(p, vw, vh).expect("validated PARTICLES payload");
                self.draw_particles(&parsed);
            }
            OP_PUSH => self.stack.push(self.cur),
            OP_POP => {
                if let Some(prev) = self.stack.pop() {
                    self.cur = prev;
                    self.drop_dead_masks();
                }
            }
            OP_XFORM => {
                let m = [rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12), rd_f32(p, 16), rd_f32(p, 20)];
                self.cur.xform = mul_affine(self.cur.xform, m);
                self.cur.inv = invert_affine(self.cur.xform);
            }
            OP_ALPHA => {
                self.cur.alpha = (self.cur.alpha * rd_f32(p, 0).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            }
            OP_CLIP => self.apply_clip(rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12)),
            OP_BLEND_MODE => {
                if let Some(bm) = BlendMode::from_u8(p[0]) {
                    self.cur.blend = bm;
                }
            }
            OP_ANIM_KEY => {
                self.cur.key_index = Some(rd_u16(p, 0));
                if let Some(ev) = eval_anim_key(p, op.flags, frame) {
                    // A key at rest evaluates to the identity: it is not what changes.
                    self.cur.scoped |= ev != EvalTransform::default();
                    let cx = rd_f32(p, 4);
                    let cy = rd_f32(p, 8);
                    let m = mul_affine(
                        [1.0, 0.0, 0.0, 1.0, cx + ev.dx, cy + ev.dy],
                        mul_affine([ev.scale_x, 0.0, 0.0, ev.scale_y, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0, -cx, -cy]),
                    );
                    self.cur.xform = mul_affine(self.cur.xform, m);
                    self.cur.inv = invert_affine(self.cur.xform);
                    if ev.fill_color != 0 {
                        self.cur.fill_override = Some((rd_u32(p, 56), ev.fill_color));
                    }
                }
            }
            OP_ANIM_ENTRY => {
                if let Some(ev) = eval_anim_entry(p, frame) {
                    self.cur.scoped |= ev != EvalTransform::default();
                    self.cur.xform = mul_affine(self.cur.xform, [1.0, 0.0, 0.0, 1.0, ev.dx, ev.dy]);
                    self.cur.inv = invert_affine(self.cur.xform);
                }
            }
            OP_ANIM_AMBIENT => {
                let (view_w, view_h) = (self.width_px as f32 / self.scale, self.height_px as f32 / self.scale);
                let ctx = AmbientCtx { view_w, view_h, idle_age_ms: self.scene.idle_age_ms(), key_age_ms: self.scene.key_age_ms };
                // Kinds 13/14 are drawn at their target pose: the host's smoothing (`phase` ms) is time state a still frame has not got.
                if let Some(ev) = eval_anim_ambient_hit(p, frame, &ctx).or_else(|| eval_anim_ambient(p, frame)) {
                    self.cur.scoped = true;
                    let px = rd_f32(p, 4);
                    let py = rd_f32(p, 8);
                    let (s, c) = ev.rotation_rad.sin_cos();
                    let rs = [c * ev.scale_x, s * ev.scale_x, -s * ev.scale_y, c * ev.scale_y, 0.0, 0.0];
                    let m = mul_affine([1.0, 0.0, 0.0, 1.0, px + ev.dx, py + ev.dy], mul_affine(rs, [1.0, 0.0, 0.0, 1.0, -px, -py]));
                    self.cur.xform = mul_affine(self.cur.xform, m);
                    self.cur.inv = invert_affine(self.cur.xform);
                    self.cur.alpha = (self.cur.alpha * ev.alpha_mul).clamp(0.0, 1.0);
                }
            }
            OP_RECT => {
                let (x, y, w, h) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12));
                self.draw_core_shape(ShapeKind::Rect, x, y, w, h, 0.0, op.flags, &p[16..]);
            }
            OP_RRECT => {
                let (x, y, w, h, r) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12), rd_f32(p, 16));
                let sk = if (op.flags & FLAG_SQUIRCLE) != 0 { ShapeKind::Squircle } else { ShapeKind::RRect };
                self.draw_core_shape(sk, x, y, w, h, r, op.flags, &p[20..]);
            }
            OP_CIRCLE => {
                let (cx, cy, r) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8));
                self.draw_core_shape(ShapeKind::RRect, cx - r, cy - r, r * 2.0, r * 2.0, r, op.flags, &p[12..]);
            }
            OP_ELLIPSE => {
                let (cx, cy, rx, ry) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12));
                self.draw_ellipse(cx, cy, rx, ry, op.flags, &p[16..]);
            }
            OP_LINE => {
                let (x0, y0, x1, y1, w, col) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12), rd_f32(p, 16), rd_u32(p, 20));
                self.draw_segment(x0, y0, x1, y1, w, col);
            }
            OP_ARC => {
                let (cx, cy, r, a0, a1, w, col) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12), rd_f32(p, 16), rd_f32(p, 20), rd_u32(p, 24));
                self.draw_arc(cx, cy, r, a0, a1, w, col);
            }
            OP_TRI => {
                let pts = [(rd_f32(p, 0), rd_f32(p, 4)), (rd_f32(p, 8), rd_f32(p, 12)), (rd_f32(p, 16), rd_f32(p, 20))];
                self.draw_poly(&pts, op.flags, &p[24..]);
            }
            OP_POLY => {
                let n = rd_u16(p, 0) as usize;
                let mut pts = Vec::with_capacity(n);
                for i in 0..n {
                    pts.push((rd_f32(p, 4 + i * 8), rd_f32(p, 8 + i * 8)));
                }
                self.draw_poly(&pts, op.flags, &p[4 + n * 8..]);
            }
            OP_GRAD_LINEAR => self.draw_grad_linear(p),
            OP_GRAD_RADIAL => self.draw_grad_radial(p),
            OP_SILHOUETTE => self.draw_silhouette(p),
            OP_SHADOW_DROP => self.draw_shadow(p),
            OP_MATERIAL_BACKDROP => self.draw_backdrop(p),
            OP_TEXT => self.draw_text_op(op.flags, p),
            OP_GLYPH_RUN => self.draw_glyph_run(p),
            OP_PIXEL_BITS => self.draw_pixel_bits(p),
            OP_ICON => self.draw_icon(p),
            OP_CAT => self.draw_cat(p),
            OP_SPRITE => self.draw_sprite(p),
            OP_SHADER_DEF => {
                let id = rd_u16(p, 0);
                let kind = p[2];
                // A Mew shader travels once per target (`flags` bits 0..1); the reference raster runs the GLSL one.
                if kind == 16 && op.flags & 3 != 2 {
                    return;
                }
                let custom = (kind == 16)
                    .then(|| {
                        let len = usize::from(rd_u16(p, 14));
                        let parsed = p.get(16..16 + len).and_then(|b| core::str::from_utf8(b).ok()).ok_or_else(|| "not UTF-8".to_owned());
                        parsed.and_then(Program::parse).map(|prog| {
                            use sha2::Digest;
                            (std::rc::Rc::new(prog), sha2::Sha256::digest(&p[2..]).into())
                        })
                    })
                    .and_then(|r| r.map_err(|_| self.undrawn_shaders.push(id)).ok());
                self.shaders.insert(id, ShaderSpec {
                    kind,
                    custom,
                    opacity: f32::from(p[3]) / 255.0,
                    accent: rd_u32(p, 4),
                    speed: f32::from(rd_u16(p, 8)) / 256.0,
                    intensity: f32::from(rd_u16(p, 10)) / 256.0,
                    scale: f32::from(rd_u16(p, 12)) / 256.0,
                });
            }
            OP_SHADE => {
                let id = rd_u16(p, 0);
                let (x, y, w, h) = (rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12), rd_f32(p, 16));
                self.draw_shader_box(id, ShapeKind::Rect, x, y, w, h, 0.0, [0.0; 4], 0xFFFFFFFF, frame);
            }
            OP_SHADE_RECT => {
                let id = rd_u16(p, 0);
                let sk = ShapeKind::from_u8(p[2]).unwrap_or(ShapeKind::Squircle);
                let (x, y, w, h, param) = (rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12), rd_f32(p, 16), rd_f32(p, 20));
                let key_col = self.tinted(rd_u32(p, 40));
                let data = [24, 28, 32, 36].map(|at| rd_f32(p, at));
                self.draw_shader_box(id, sk, x, y, w, h, param, data, key_col, frame);
            }
            OP_PATH_BEZIER => self.draw_path_bezier(op.flags, p),
            OP_PATH_EX => self.draw_path_ex(op.flags, p),
            OP_IMAGE_DEF => self.image_defs[usize::from(rd_u16(p, 0))] = Some((u32::from(rd_u16(p, 2)), u32::from(rd_u16(p, 4)))),
            OP_IMAGE => self.draw_image(p),
            OP_TEXT_BOX => self.draw_text_box(p),
            OP_LIVE_PROGRESS => {
                let (x, y, w, h, col) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12), rd_u32(p, 16));
                self.draw_core_shape(ShapeKind::RRect, x, y, w, h, h * 0.5, 0, &col.to_le_bytes());
            }
            OP_LIVE_CLOCK | OP_LIVE_TIMER => {
                let (x, y, sz, col) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_u32(p, 12));
                self.draw_text_str("12:00", x, y, sz, col, p[17], 0, p[18], false);
            }
            _ => {}
        }
    }

    /// G-07: every instance composites with the op's own mode, tinted with
    /// the ramp colour at its `t`.
    fn draw_particles(&mut self, op: &ParticlesOp<'_>) {
        let scope = self.cur.blend;
        self.cur.blend = op.blend;
        for q in op.instances() {
            let tint = premul(particle_color(op.color0, op.color1, q.t), self.cur.alpha);
            self.stamp_particle(op.shape, op.ref_id, (q.x, q.y), q.size, tint, 0.0);
        }
        self.cur.blend = scope;
    }

    /// One particle of `size` centred at `at`, `tint` premultiplied; shared by `PARTICLES` and `EMITTER` (one drawer,
    /// plan §1). `spin` turns a square about its centre.
    fn stamp_particle(&mut self, shape: ParticleShape, ref_id: u16, at: (f32, f32), size: f32, tint: [f32; 4], spin: f32) {
        let texture = self.textures.get(&(shape as u8, ref_id)).cloned();
        let h = size * 0.5;
        let (x, y) = (at.0 - h, at.1 - h);
        let (sin, cos) = spin.sin_cos();
        let reach = if spin == 0.0 { 1.0 } else { size * 0.42 + 1.0 };
        let [x0, y0, x1, y1] = self.screen_bounds(x - reach + 1.0, y - reach + 1.0, size + 2.0 * reach - 2.0, size + 2.0 * reach - 2.0, 1.0);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let (rx, ry) = ((px - at.0) * cos + (py - at.1) * sin, (py - at.1) * cos - (px - at.0) * sin);
                let sd = match shape {
                    ParticleShape::Circle => rx.hypot(ry) - h,
                    _ => rx.abs().max(ry.abs()) - h,
                };
                let cov = (0.5 - sd * self.scale).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let src = match shape {
                    ParticleShape::Circle | ParticleShape::Square => tint,
                    ParticleShape::Sprite | ParticleShape::Image => {
                        let texel = texture.as_ref().map_or(MISSING_TEXEL, |t| {
                            sample_texture(t, (rx + h) / size, (ry + h) / size, shape == ParticleShape::Image)
                        });
                        // Both premultiplied: the particle colour modulates the texel.
                        [tint[0] * texel[0], tint[1] * texel[1], tint[2] * texel[2], tint[3] * texel[3]]
                    }
                };
                self.blend_px(ix, iy, src, cov);
            }
        }
    }

    /// `EMITTER 0x57` (`MDL1.md` §6 item 11): its particles at the frame, through the same drawer as `PARTICLES`.
    fn draw_emitter(&mut self, p: &[u8], frame: &FrameState) {
        let head = ref_scene::emitter_head(p);
        let trigger_age_ms = match head.trigger {
            0 => None,
            10 => {
                let ord = self.emitter_react_ord;
                self.emitter_react_ord += 1;
                self.react.emitter_age.get(ord).copied().flatten()
            }
            t => self.scene.event_age(t),
        };
        let view = (self.width_px as f32 / self.scale, self.height_px as f32 / self.scale);
        let ctx = ref_scene::EmitterCtx { view, frame, keys: &self.key_centres, bar_centre: self.bar_centre, trigger_age_ms };
        let Some(particles) = ref_scene::emit_particles(p, &ctx) else {
            self.undrawn_emitters += 1;
            return;
        };
        let (Some(shape), Some(blend)) = (ParticleShape::from_u8(head.shape), BlendMode::from_u8(head.blend)) else { return };
        let (scope, was_scoped) = (self.cur.blend, self.cur.scoped);
        (self.cur.blend, self.cur.scoped) = (blend, true);
        for q in particles {
            let tint = premul(q.color, self.cur.alpha * q.alpha.clamp(0.0, 1.0));
            self.stamp_particle(shape, u16::from(head.reference), (q.x, q.y), q.size, tint, q.spin);
        }
        (self.cur.blend, self.cur.scoped) = (scope, was_scoped);
    }

    /// `TIMELINE 0x58`: the scope's remaining ops move, fade, tint, change cat pose or image frame as it says,
    /// about the centre of the scope's first drawing op.
    fn apply_timeline(&mut self, p: &[u8], rest: &[RawOp<'_>], frame: &FrameState) {
        let trigger = ref_scene::timeline_trigger(p);
        let age = match trigger {
            0 => None,
            10 => {
                let ord = self.timeline_react_ord;
                self.timeline_react_ord += 1;
                self.react.timeline_age.get(ord).copied().flatten()
            }
            t => self.scene.event_age(t),
        };
        let ev = ref_scene::eval_timeline(p, age, frame.clock_ms);
        self.cur.scoped |= trigger == 0 || age.is_some();
        let (view_w, view_h) = (self.width_px as f32 / self.scale, self.height_px as f32 / self.scale);
        let (cx, cy) = scope_centre(rest).unwrap_or((view_w * 0.5, view_h * 0.5));
        // origin 1 = the newest hit, 2 = its x with the scope centre's y, 3 = the scope's centre moved onto the hit;
        // no hit inside 1000 ms keeps the scope centre. `(ox, oy)` is where the centre ends up, `(cx, cy)` the one turned about.
        let (mut ox, mut oy, mut cx, mut cy) = (cx, cy, cx, cy);
        if let Some(h) = newest_hit(frame).filter(|_| p[3] != 0) {
            ox = h.norm_x * view_w;
            if p[3] != 2 {
                oy = h.norm_y * view_h;
            }
            if p[3] != 3 {
                (cx, cy) = (ox, oy);
            }
        }
        let (sin, cos) = ev.rot.sin_cos();
        let linear = [cos * ev.sx, sin * ev.sx, -sin * ev.sy, cos * ev.sy, 0.0, 0.0];
        let m = mul_affine([1.0, 0.0, 0.0, 1.0, ox + ev.tx, oy + ev.ty], mul_affine(linear, [1.0, 0.0, 0.0, 1.0, -cx, -cy]));
        self.cur.xform = mul_affine(self.cur.xform, m);
        self.cur.inv = invert_affine(self.cur.xform);
        self.cur.alpha = (self.cur.alpha * ev.alpha).clamp(0.0, 1.0);
        if let Some(c) = ev.tint {
            let [r, g, b, a] = unpack_rgba(c);
            self.cur.tint = Some([f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, f32::from(a) / 255.0]);
        }
        self.cur.cat_pose = ev.cat_pose.or(self.cur.cat_pose);
        self.cur.image_frame = ev.image_frame.unwrap_or(self.cur.image_frame);
    }

    /// `CLIP_PATH 0x5C`: what follows in the scope is drawn only inside the path (anti-aliased coverage).
    fn apply_clip_path(&mut self, p: &[u8]) {
        let (vc, pc) = (usize::from(rd_u16(p, 4)), usize::from(rd_u16(p, 6)));
        let pts_at = 8 + ((vc + 3) & !3);
        let pts: Vec<(f32, f32)> = (0..pc).map(|i| (rd_f32(p, pts_at + 8 * i), rd_f32(p, pts_at + 8 * i + 4))).collect();
        let [a, b, c, d, tx, ty] = self.cur.xform;
        let tol = 0.25 / (a.hypot(b).max(c.hypot(d)) * self.scale);
        let sc = self.scale;
        let device: Vec<Vec<(f32, f32)>> = path_ex::flatten(&p[8..8 + vc], &pts, tol)
            .into_iter()
            .map(|l| l.pts.iter().map(|&(x, y)| ((a * x + c * y + tx) * sc, (b * x + d * y + ty) * sc)).collect())
            .collect();
        let mask = match path_ex::coverage(&device, p[0] == 1, self.cur.clip_px) {
            Some((bbox, cov)) => Mask { bbox, cov: cov.into_iter().map(|v| v.min(1.0)).collect() },
            // Nothing of the path is on screen: everything it clips is gone.
            None => Mask { bbox: [0, 0, 0, 0], cov: Vec::new() },
        };
        let n = usize::from(self.cur.mask_n);
        if n < 4 {
            self.cur.masks[n] = self.masks.len() as u32;
            self.cur.mask_n += 1;
            self.masks.push(mask);
        }
    }

    /// After a `POP`: the `CLIP_PATH` masks of the scope that ended are dead. Masks are pushed in list order, so every
    /// one newer than the newest of the restored scope's chain goes (a mask is a coverage plane of the whole clip).
    fn drop_dead_masks(&mut self) {
        let alive = self.cur.masks[..usize::from(self.cur.mask_n)].iter().max().map_or(0, |&m| m as usize + 1);
        self.masks.truncate(alive);
    }

    /// `GRAD_CONIC 0x5D`: colour stops swept clockwise from `start_angle` over `span`; past the span the last stop.
    fn draw_grad_conic(&mut self, p: &[u8]) {
        let (x, y, w, h, param) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12), rd_f32(p, 16));
        let (cx, cy, start) = (rd_f32(p, 20), rd_f32(p, 24), rd_f32(p, 28));
        let shape = ShapeKind::from_u8(p[32]).unwrap_or(ShapeKind::RRect);
        let n = usize::from(p[33]);
        let stroke = f32::from(rd_u16(p, 34)) / 64.0;
        let span = rd_f32(p, 36);
        let stops: Vec<([f32; 4], f32)> = (0..n).map(|i| (premul(rd_u32(p, 40 + i * 8), self.cur.alpha), rd_f32(p, 44 + i * 8))).collect();
        let [x0, y0, x1, y1] = self.screen_bounds(x, y, w, h, 1.0);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let sd = shape_sdf(shape, x, y, w, h, param, px, py);
                let mut cov = (0.5 - sd * self.scale).clamp(0.0, 1.0);
                if stroke > 0.0 {
                    cov *= (0.5 + (sd + stroke) * self.scale).clamp(0.0, 1.0);
                }
                if cov <= 0.0 {
                    continue;
                }
                let swept = (py - cy).atan2(px - cx) - start;
                // Past the span the last stop carries on (CSS `conic-gradient`; the iOS replayer does the same):
                // MDL1.md leaves it open, so this is what the three replayers must agree on.
                let along = swept.rem_euclid(core::f32::consts::TAU);
                self.blend_px(ix, iy, Self::sample_stops_pre(&stops, (along / span).min(1.0)), cov);
            }
        }
    }

    /// `ANIM_TELEMETRY 0x52`, as the iOS Metal replayer draws it (`emitAnimTelemetry`): a ring at the newest hit
    /// (`keyLight`), a sweep across the view after Return, an ellipse ring after Space; added over the scene.
    fn draw_telemetry(&mut self, p: &[u8], frame: &FrameState) {
        let (key_light, return_trig, space_trig) = (p[0], p[1], p[2]);
        let (effect, secondary) = (rd_u32(p, 4), rd_u32(p, 8));
        let (intensity, duration) = (rd_f32(p, 12), rd_f32(p, 16));
        let (vw, vh) = (self.width_px as f32 / self.scale, self.height_px as f32 / self.scale);
        let dur = if duration > 0.0 { duration } else { 420.0 }.max(100.0);
        let scope = self.cur.blend;
        self.cur.blend = BlendMode::PlusLighter;
        let hit = frame.recent_hits.iter().filter(|h| (0.0..=1000.0).contains(&h.age_ms)).min_by(|a, b| a.age_ms.total_cmp(&b.age_ms));
        if let (true, Some(h)) = (key_light > 0, hit) {
            if h.age_ms < dur {
                let t = (h.age_ms / dur).clamp(0.0, 1.0);
                let rad = (t * vw.max(vh) * 0.55).max(12.0);
                let width = 3.0 + (1.0 - t) * 5.0;
                let src = premul(effect, (1.0 - t) * intensity * self.cur.alpha);
                self.ring(h.norm_x * vw, h.norm_y * vh, rad, rad, width, src);
            }
        }
        if return_trig > 0 && (0.0..450.0).contains(&frame.return_age_ms) {
            let t = (frame.return_age_ms / 450.0).clamp(0.0, 1.0);
            let fade = (1.0 - t) * intensity * self.cur.alpha * 0.65;
            let (c0, c1) = (premul(secondary, fade), premul(effect, fade));
            let x = t * vw;
            let [x0, y0, x1, y1] = self.screen_bounds(x - 24.0, 0.0, 48.0, vh, 0.0);
            for iy in y0..y1 {
                for ix in x0..x1 {
                    let (px, py) = self.local_pt(ix, iy);
                    if (px - (x - 24.0)).abs() > 48.0 || !(0.0..=vh).contains(&py) || px < x - 24.0 || px >= x + 24.0 {
                        continue;
                    }
                    let k = ((px - (x - 24.0)) / 48.0).clamp(0.0, 1.0);
                    self.blend_px(ix, iy, std::array::from_fn(|i| c0[i] + (c1[i] - c0[i]) * k), 1.0);
                }
            }
        }
        if space_trig > 0 && (0.0..420.0).contains(&frame.space_age_ms) {
            let t = (frame.space_age_ms / 420.0).clamp(0.0, 1.0);
            let src = premul(effect, (1.0 - t) * intensity * self.cur.alpha);
            self.ring(vw * 0.5, vh * 0.85, (t * vw * 0.55).max(16.0), (t * vh * 0.35).max(8.0), 3.5, src);
        }
        self.cur.blend = scope;
    }

    /// An outline of `width` centred on the ellipse `(rx, ry)` at `(cx, cy)` (a circle when `rx == ry`).
    fn ring(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, width: f32, src: [f32; 4]) {
        let ext = rx.max(ry) + width;
        let [x0, y0, x1, y1] = self.screen_bounds(cx - ext, cy - ext, ext * 2.0, ext * 2.0, 1.0);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let (qx, qy) = ((px - cx) / rx, (py - cy) / ry);
                // First-order distance to the ellipse: (|q| - 1) / |grad|.
                let k0 = qx.hypot(qy);
                let k1 = (qx / rx).hypot(qy / ry);
                let d = if k1 > 0.0 { k0 * (k0 - 1.0) / k1 } else { -rx.min(ry) };
                let cov = (0.5 - (d.abs() - width * 0.5) * self.scale).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_px(ix, iy, src, cov);
                }
            }
        }
    }

    /// `TRANSITION 0x5A` on the finished frame (`MDL1.md` §6 item 10): the whole keyboard fades, slides, scales or
    /// is revealed through an iris or a wipe.
    fn apply_transition(&mut self, t: ref_scene::TransitionEval) {
        let (w, h, sc) = (self.width_px as i32, self.height_px as i32, self.scale);
        let (vw, vh) = (w as f32 / sc, h as f32 / sc);
        let src = std::mem::take(&mut self.buf);
        let at = |x: i32, y: i32| if x < 0 || y < 0 || x >= w || y >= h { [0.0; 4] } else { src[(y * w + x) as usize] };
        let mut out = vec![[0.0f32; 4]; src.len()];
        for y in 0..h {
            for x in 0..w {
                let (vx, vy) = ((x as f32 + 0.5) / sc, (y as f32 + 0.5) / sc);
                let px = match t.style {
                    0 => at(x, y).map(|c| c * t.p),
                    // The shift is held to the view's own size first: past it nothing is on screen anyway, and an
                    // `i32::MIN` shift would overflow the subtraction.
                    1 => {
                        let (sx, sy) = ((t.dx * (1.0 - t.p) * sc).round().clamp(-(w as f32), w as f32), (t.dy * (1.0 - t.p) * sc).round().clamp(-(h as f32), h as f32));
                        at(x - sx as i32, y - sy as i32)
                    }
                    2 => {
                        let (k, c) = (0.92 + 0.08 * t.p, (vw * 0.5 + t.dx, vh * 0.5 + t.dy));
                        at(((c.0 + (vx - c.0) / k) * sc).floor() as i32, ((c.1 + (vy - c.1) / k) * sc).floor() as i32)
                    }
                    3 => {
                        let c = (vw * 0.5 + t.dx, vh * 0.5 + t.dy);
                        if (vx - c.0).hypot(vy - c.1) <= t.p * vw.hypot(vh) { at(x, y) } else { [0.0; 4] }
                    }
                    _ => {
                        let inside = if t.dx < 0.0 { vx >= vw * (1.0 - t.p) } else { vx <= t.p * vw };
                        if inside { at(x, y) } else { [0.0; 4] }
                    }
                };
                out[(y * w + x) as usize] = px;
            }
        }
        self.buf = out;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_core_shape(&mut self, shape: ShapeKind, x: f32, y: f32, w: f32, h: f32, param: f32, flags: u8, tail: &[u8]) {
        let base_col = if (flags & FLAG_OUTLINE) == 0 {
            self.tinted(rd_u32(tail, 0))
        } else {
            rd_u32(tail, 0)
        };
        let mut off = 4usize;
        let outline_w = if (flags & FLAG_OUTLINE) != 0 {
            let ow = rd_f32(tail, off);
            off += 4;
            Some(ow)
        } else {
            None
        };
        let grad = if (flags & FLAG_LINEAR_GRAD) != 0 {
            Some((rd_u32(tail, off), rd_f32(tail, off + 4)))
        } else {
            None
        };
        let pad = outline_w.unwrap_or(0.0) + 1.0;
        let [x0, y0, x1, y1] = self.screen_bounds(x, y, w, h, pad);
        let c0 = premul(base_col, self.cur.alpha);
        let c1 = grad.map(|(to, ang)| (premul(to, self.cur.alpha), ang.cos(), ang.sin()));
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let sd = shape_sdf(shape, x, y, w, h, param, px, py);
                let d = match outline_w {
                    Some(sw) => sd.abs() - sw * 0.5,
                    None => sd,
                };
                let cov = (0.5 - d * self.scale).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let src = if let Some((to_pre, dx, dy)) = c1 {
                    let u = if w > 0.0 { (px - x) / w - 0.5 } else { 0.0 };
                    let v = if h > 0.0 { (py - y) / h - 0.5 } else { 0.0 };
                    let t = (u * dx + v * dy + 0.5).clamp(0.0, 1.0);
                    [
                        c0[0] + (to_pre[0] - c0[0]) * t,
                        c0[1] + (to_pre[1] - c0[1]) * t,
                        c0[2] + (to_pre[2] - c0[2]) * t,
                        c0[3] + (to_pre[3] - c0[3]) * t,
                    ]
                } else {
                    c0
                };
                self.blend_px(ix, iy, src, cov);
            }
        }
    }

    fn draw_ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, flags: u8, tail: &[u8]) {
        if rx <= 0.1 || ry <= 0.1 {
            return;
        }
        let col = rd_u32(tail, 0);
        let outline_w = if (flags & FLAG_OUTLINE) != 0 { Some(rd_f32(tail, 4)) } else { None };
        let [x0, y0, x1, y1] = self.screen_bounds(cx - rx, cy - ry, rx * 2.0, ry * 2.0, outline_w.unwrap_or(0.0) + 1.0);
        let src = premul(col, self.cur.alpha);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let u = (px - cx) / rx;
                let v = (py - cy) / ry;
                let r_norm = u.hypot(v);
                let sd = (r_norm - 1.0) * rx.min(ry);
                let d = outline_w.map_or(sd, |sw| sd.abs() - sw * 0.5);
                let cov = (0.5 - d * self.scale).clamp(0.0, 1.0);
                self.blend_px(ix, iy, src, cov);
            }
        }
    }

    fn draw_segment(&mut self, ax: f32, ay: f32, bx: f32, by: f32, width: f32, col: u32) {
        let min_x = ax.min(bx);
        let min_y = ay.min(by);
        let w = (ax - bx).abs();
        let h = (ay - by).abs();
        let hw = width * 0.5;
        let [x0, y0, x1, y1] = self.screen_bounds(min_x, min_y, w, h, hw + 1.0);
        let src = premul(col, self.cur.alpha);
        let ex = bx - ax;
        let ey = by - ay;
        let denom = (ex * ex + ey * ey).max(1.0e-6);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let t = (((px - ax) * ex + (py - ay) * ey) / denom).clamp(0.0, 1.0);
                let d = (px - ax - ex * t).hypot(py - ay - ey * t) - hw;
                let cov = (0.5 - d * self.scale).clamp(0.0, 1.0);
                self.blend_px(ix, iy, src, cov);
            }
        }
    }

    fn draw_arc(&mut self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32, width: f32, col: u32) {
        let steps = (((a1 - a0).abs() * r).ceil() as usize).clamp(8, 96);
        for i in 0..steps {
            let t0 = a0 + (a1 - a0) * (i as f32 / steps as f32);
            let t1 = a0 + (a1 - a0) * ((i + 1) as f32 / steps as f32);
            self.draw_segment(cx + r * t0.cos(), cy + r * t0.sin(), cx + r * t1.cos(), cy + r * t1.sin(), width, col);
        }
    }

    fn draw_poly(&mut self, pts: &[(f32, f32)], flags: u8, tail: &[u8]) {
        if pts.len() < 3 {
            return;
        }
        let col = rd_u32(tail, 0);
        let outline_w = if (flags & FLAG_OUTLINE) != 0 { Some(rd_f32(tail, 4)) } else { None };
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for &(x, y) in pts {
            min_x = min_x.min(x); min_y = min_y.min(y); max_x = max_x.max(x); max_y = max_y.max(y);
        }
        let [x0, y0, x1, y1] = self.screen_bounds(min_x, min_y, max_x - min_x, max_y - min_y, outline_w.unwrap_or(0.0) + 1.0);
        let src = premul(col, self.cur.alpha);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let sd = polygon_sdf(pts, px, py);
                let d = outline_w.map_or(sd, |sw| sd.abs() - sw * 0.5);
                let cov = (0.5 - d * self.scale).clamp(0.0, 1.0);
                self.blend_px(ix, iy, src, cov);
            }
        }
    }

    fn sample_stops_pre(stops: &[([f32; 4], f32)], t: f32) -> [f32; 4] {
        let u = t.clamp(0.0, 1.0);
        if u <= stops[0].1 {
            return stops[0].0;
        }
        for w in stops.windows(2) {
            let (c0, t0) = w[0];
            let (c1, t1) = w[1];
            if u <= t1 {
                let f = ((u - t0) / (t1 - t0).max(1.0e-5)).clamp(0.0, 1.0);
                return [
                    c0[0] + (c1[0] - c0[0]) * f,
                    c0[1] + (c1[1] - c0[1]) * f,
                    c0[2] + (c1[2] - c0[2]) * f,
                    c0[3] + (c1[3] - c0[3]) * f,
                ];
            }
        }
        stops[stops.len() - 1].0
    }

    fn draw_grad_linear(&mut self, p: &[u8]) {
        let (x, y, w, h, param) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12), rd_f32(p, 16));
        let (gx0, gy0, gx1, gy1) = (rd_f32(p, 20), rd_f32(p, 24), rd_f32(p, 28), rd_f32(p, 32));
        let shape = ShapeKind::from_u8(p[36]).unwrap_or(ShapeKind::RRect);
        let n = p[37] as usize;
        let sw = f32::from(rd_u16(p, 38)) / 64.0;
        let mut stops = Vec::with_capacity(n);
        for i in 0..n {
            let col = if i == 0 && sw == 0.0 {
                self.tinted(rd_u32(p, 40 + i * 8))
            } else {
                rd_u32(p, 40 + i * 8)
            };
            stops.push((premul(col, self.cur.alpha), rd_f32(p, 44 + i * 8)));
        }
        let dx = gx1 - gx0;
        let dy = gy1 - gy0;
        let denom = (dx * dx + dy * dy).max(1.0e-5);
        let [x0, y0, x1, y1] = self.screen_bounds(x, y, w, h, sw + 1.0);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let sd = shape_sdf(shape, x, y, w, h, param, px, py);
                let d = if sw > 0.0 { (sd + sw * 0.5).abs() - sw * 0.5 } else { sd };
                let cov = (0.5 - d * self.scale).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let t = ((px - gx0) * dx + (py - gy0) * dy) / denom;
                self.blend_px(ix, iy, Self::sample_stops_pre(&stops, t), cov);
            }
        }
    }

    fn draw_grad_radial(&mut self, p: &[u8]) {
        let (x, y, w, h, param) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12), rd_f32(p, 16));
        let (cx, cy, rx, ry) = (rd_f32(p, 20), rd_f32(p, 24), rd_f32(p, 28).max(0.5), rd_f32(p, 32).max(0.5));
        let shape = ShapeKind::from_u8(p[36]).unwrap_or(ShapeKind::RRect);
        let n = p[37] as usize;
        let mut stops = Vec::with_capacity(n);
        for i in 0..n {
            stops.push((premul(rd_u32(p, 40 + i * 8), self.cur.alpha), rd_f32(p, 44 + i * 8)));
        }
        let [x0, y0, x1, y1] = self.screen_bounds(x, y, w, h, 1.0);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let sd = shape_sdf(shape, x, y, w, h, param, px, py);
                let cov = (0.5 - sd * self.scale).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let t = ((px - cx) / rx).hypot((py - cy) / ry);
                self.blend_px(ix, iy, Self::sample_stops_pre(&stops, t), cov);
            }
        }
    }

    fn draw_silhouette(&mut self, p: &[u8]) {
        let (x, y, w, h, param) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12), rd_f32(p, 16));
        let mode = p[37];
        let col = if mode == 0 {
            self.tinted(rd_u32(p, 20))
        } else {
            rd_u32(p, 20)
        };
        let sw = rd_f32(p, 24);
        let dash_on = rd_f32(p, 28);
        let dash_off = rd_f32(p, 32);
        let shape = ShapeKind::from_u8(p[36]).unwrap_or(ShapeKind::RRect);
        let src = premul(col, self.cur.alpha);
        let [x0, y0, x1, y1] = self.screen_bounds(x, y, w, h, sw + 1.0);
        let period = dash_on + dash_off;
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let sd = shape_sdf(shape, x, y, w, h, param, px, py);
                let d = match mode {
                    1 => sd.abs() - sw * 0.5,
                    2 => (sd + sw * 0.5).abs() - sw * 0.5,
                    _ => sd,
                };
                let mut cov = (0.5 - d * self.scale).clamp(0.0, 1.0);
                if cov > 0.0 && mode != 0 && dash_on > 0.0 && dash_off > 0.0 {
                    let s = ((px - x).max(0.0) + (py - y).max(0.0)) % period.max(1.0);
                    if s > dash_on {
                        cov = 0.0;
                    }
                }
                self.blend_px(ix, iy, src, cov);
            }
        }
    }

    fn draw_shadow(&mut self, p: &[u8]) {
        let (x, y, w, h, param) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12), rd_f32(p, 16));
        let (dx, dy, blur) = (rd_f32(p, 20), rd_f32(p, 24), rd_f32(p, 28));
        let col = rd_u32(p, 32);
        let shape = ShapeKind::from_u8(p[36]).unwrap_or(ShapeKind::Squircle);
        let pad = blur * 2.2 + dx.abs().max(dy.abs()) + 1.5;
        let [x0, y0, x1, y1] = self.screen_bounds(x, y, w, h, pad);
        let src = premul(col, self.cur.alpha);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let cov = shadow_coverage(shape, x, y, w, h, param, dx, dy, blur, p[37], self.scale, px, py);
                self.blend_px(ix, iy, src, cov);
            }
        }
    }

    fn draw_backdrop(&mut self, p: &[u8]) {
        let (x, y, w, h, param) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12), rd_f32(p, 16));
        let tint = self.tinted(rd_u32(p, 20));
        let mat_kind = p[24];
        let shape = ShapeKind::from_u8(p[25]).unwrap_or(ShapeKind::Squircle);
        let dark = (p[27] & 4) != 0;
        let [x0, y0, x1, y1] = self.screen_bounds(x, y, w, h, 1.0);
        let tint_pre = premul(tint, self.cur.alpha);
        let glint_a = if dark { 0.18 } else { 0.48 } * self.cur.alpha;
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let sd = shape_sdf(shape, x, y, w, h, param, px, py);
                let cov = (0.5 - sd * self.scale).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                self.blend_px(ix, iy, tint_pre, cov);
                // Specular top-edge refraction rim characteristic of Liquid Glass / enamel.
                if mat_kind == 0 || mat_kind == 2 {
                    let rim_d = (sd + 0.55).abs() - 0.45;
                    let v_fac = (1.0 - ((py - y) / h.max(1.0)) * 1.8).clamp(0.0, 1.0);
                    let rim_cov = (0.5 - rim_d * self.scale).clamp(0.0, 1.0) * v_fac * cov;
                    if rim_cov > 0.0 {
                        let rim_rgb = if mat_kind == 2 && dark { [0.90, 0.78, 0.52] } else { [1.0, 1.0, 1.0] };
                        self.blend_px(ix, iy, [rim_rgb[0] * glint_a, rim_rgb[1] * glint_a, rim_rgb[2] * glint_a, glint_a], rim_cov);
                    }
                }
            }
        }
    }

    fn draw_text_op(&mut self, flags: u8, p: &[u8]) {
        let (x, y, size, col) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_u32(p, 12));
        let align = p[16];
        let weight = p[17];
        let len = rd_u16(p, 18) as usize;
        let Ok(s) = core::str::from_utf8(&p[20..20 + len]) else { return; };
        let baseline = flags & 0x03;
        let family = (flags >> 2) & 0x07;
        let pixel = (flags & TEXT_FLAG_PIXEL_ATLAS) != 0 || family == 4;
        let spacing = if flags & TEXT_FLAG_SPACED != 0 { rd_f32(p, 20 + ((len + 3) & !3)) } else { 0.0 };
        match self.assets {
            Some(assets) if !pixel => self.draw_text_outline(&assets.fonts, s, x, y, size, col, align, baseline, weight, family, spacing),
            _ => self.draw_text_str(s, x, y, size, col, align, baseline, weight, pixel),
        }
    }

    /// `TEXT` with the platform faces, laid out like a UILabel: the line box (ascender +
    /// descender of the primary face) centred for `baseline = middle`.
    #[allow(clippy::too_many_arguments)]
    fn draw_text_outline(&mut self, fonts: &RefFonts, s: &str, x: f32, y: f32, size: f32, col: u32, align: u8, baseline: u8, weight: u8, family: u8, spacing: f32) {
        let total_w = fonts.width(family, weight, s, size) + spacing * s.chars().count() as f32;
        let pen_x = match align {
            1 => x - total_w * 0.5,
            2 => x - total_w,
            _ => x,
        };
        let (asc, desc) = fonts.line_metrics(family, weight, s, size);
        let base_y = match baseline {
            1 => y - (asc + desc) * 0.5 + asc,
            2 => y + asc,
            _ => y,
        };
        let [a, b, c, d, tx, ty] = self.cur.xform;
        let sc = self.scale;
        let glyphs = fonts.outlines(family, weight, s, size, (pen_x, base_y, spacing), |px, py| ((a * px + c * py + tx) * sc, (b * px + d * py + ty) * sc));
        let lines: Vec<_> = glyphs.into_iter().flat_map(|g| g.lines).collect();
        self.fill_lines(&lines, premul(col, self.cur.alpha));
    }

    /// Non-zero area coverage of device-space line segments (exact per-pixel area, the
    /// accumulation method of font-rs), blended inside the current clip.
    fn fill_lines(&mut self, lines: &[((f32, f32), (f32, f32))], src: [f32; 4]) {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &((ax, ay), (bx, by)) in lines {
            x0 = x0.min(ax).min(bx);
            y0 = y0.min(ay).min(by);
            x1 = x1.max(ax).max(bx);
            y1 = y1.max(ay).max(by);
        }
        if lines.is_empty() || x1 <= x0 || y1 <= y0 {
            return;
        }
        let (ox, oy) = (x0.floor() - 1.0, y0.floor());
        let w = (x1 - ox).ceil() as usize + 2;
        let h = (y1 - oy).ceil() as usize;
        let stride = w + 2;
        let mut acc = vec![0.0f32; stride * h];
        for &((ax, ay), (bx, by)) in lines {
            accumulate_line(&mut acc, stride, h, (ax - ox, ay - oy), (bx - ox, by - oy));
        }
        let [cx0, cy0, cx1, cy1] = self.cur.clip_px;
        let (cx0, cy0) = (cx0.max(0), cy0.max(0));
        let (cx1, cy1) = (cx1.min(self.width_px as i32), cy1.min(self.height_px as i32));
        for row in 0..h {
            let iy = oy as i32 + row as i32;
            if iy < cy0 || iy >= cy1 {
                continue;
            }
            let mut sum = 0.0f32;
            for col in 0..stride {
                sum += acc[row * stride + col];
                let ix = ox as i32 + col as i32;
                if ix >= cx0 && ix < cx1 {
                    self.blend_px(ix, iy, src, sum.abs().min(1.0));
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_str(&mut self, s: &str, x: f32, y: f32, size: f32, col: u32, align: u8, baseline: u8, weight: u8, pixel: bool) {
        let total_w = text_width(s, size);
        let mut pen_x = match align {
            1 => x - total_w * 0.5,
            2 => x - total_w,
            _ => x,
        };
        let top_y = match baseline {
            1 => y - size * 0.50,
            2 => y,
            _ => y - size * 0.78,
        };
        let bold = weight >= 2;
        for ch in s.chars() {
            let cw = char_em_width(ch) * size;
            if ch != ' ' {
                if pixel {
                    self.stamp_pixel_char(ch as u32, pen_x, top_y, size, col, 0, false);
                } else {
                    self.stamp_ref_char(ch, pen_x, top_y, cw, size, col, bold, 0.0);
                }
            }
            pen_x += cw;
        }
    }

    /// `shear` > 0 slants the cell (synthetic oblique) about the MPGT baseline, 0.75 of the
    /// cell height down; 0 is the upright v1 cell.
    #[allow(clippy::too_many_arguments)]
    fn stamp_ref_char(&mut self, ch: char, gx: f32, gy: f32, cw: f32, ch_h: f32, col: u32, bold: bool, shear: f32) {
        let base = gy + ch_h * 0.75;
        let slant = shear * ch_h;
        let [x0, y0, x1, y1] = self.screen_bounds(gx - slant, gy, cw + 2.0 * slant, ch_h, 1.0);
        let src = premul(col, self.cur.alpha);
        let Some(glyph) = ref_glyph(ch) else { return };
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let u = (px - (base - py) * shear - gx) / cw.max(0.5);
                let v = (py - gy) / ch_h.max(0.5);
                if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                    continue;
                }
                let cov = sample_glyph(&glyph, u, v, bold);
                self.blend_px(ix, iy, src, cov);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stamp_pixel_char(&mut self, cp: u32, gx: f32, gy: f32, size: f32, ink: u32, halo: u32, centered: bool) {
        let (entry, own_bits) = match lookup_pixel_glyph(cp) {
            Some(e) => (e, None),
            None => match char::from_u32(cp).and_then(|c| self.pixel_faces.as_ref().and_then(|f| f.glyph(c))) {
                Some(g) => (
                    crate::atlas::PixelGlyphEntry { u_px: u16::MAX, v_px: u16::MAX, w_px: g.w, h_px: g.h, x_offset: g.x_off, y_offset: g.y_off, advance_px: g.advance },
                    Some(g.bits),
                ),
                None => {
                    if !self.missing_pixel_glyphs.contains(&cp) {
                        self.missing_pixel_glyphs.push(cp);
                    }
                    return;
                }
            },
        };
        let bit_pt = (size / 12.0).max(0.25);
        let ox = if centered {
            gx - (f32::from(entry.advance_px) * 0.5 - f32::from(entry.x_offset)) * bit_pt
        } else {
            gx + f32::from(entry.x_offset) * bit_pt
        };
        let oy = if centered {
            gy - (5.5 - (9.0 - f32::from(entry.y0_compat()))) * bit_pt
        } else {
            gy + (9.0 - f32::from(entry.y_offset)) * bit_pt
        };
        let gw_pt = f32::from(entry.w_px) * bit_pt;
        let gh_pt = f32::from(entry.h_px) * bit_pt;
        let atlas = pixel_atlas_r8();
        let fallback_g = (entry.u_px == u16::MAX)
            .then(|| char::from_u32(cp).and_then(|c| meowpuut_glyph::GlyphTable::builtin().get(c)))
            .flatten();
        let read_bit = |bx: i32, by: i32| -> bool {
            if bx < 0 || by < 0 || bx >= i32::from(entry.w_px) || by >= i32::from(entry.h_px) {
                return false;
            }
            if let Some(bits) = &own_bits {
                bits[by as usize * usize::from(entry.w_px) + bx as usize]
            } else if let Some(fg) = fallback_g {
                fg.bit(bx as u32, by as u32)
            } else {
                let ax = usize::from(entry.u_px) + bx as usize;
                let ay = usize::from(entry.v_px) + by as usize;
                atlas[ay * PIXEL_ATLAS_SIDE + ax] > 127
            }
        };

        if halo != 0 {
            let h_src = premul(halo, self.cur.alpha);
            let [x0, y0, x1, y1] = self.screen_bounds(ox - bit_pt, oy - bit_pt, gw_pt + bit_pt * 2.0, gh_pt + bit_pt * 2.0, 0.5);
            for iy in y0..y1 {
                for ix in x0..x1 {
                    let (px, py) = self.local_pt(ix, iy);
                    let bx = ((px - ox) / bit_pt).floor() as i32;
                    let by = ((py - oy) / bit_pt).floor() as i32;
                    if read_bit(bx, by) {
                        continue;
                    }
                    let mut near = false;
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            if (dx != 0 || dy != 0) && read_bit(bx + dx, by + dy) {
                                near = true;
                                break;
                            }
                        }
                    }
                    if near {
                        self.blend_px(ix, iy, h_src, 1.0);
                    }
                }
            }
        }
        let i_src = premul(ink, self.cur.alpha);
        let [x0, y0, x1, y1] = self.screen_bounds(ox, oy, gw_pt, gh_pt, 0.5);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let bx = ((px - ox) / bit_pt).floor() as i32;
                let by = ((py - oy) / bit_pt).floor() as i32;
                if read_bit(bx, by) {
                    self.blend_px(ix, iy, i_src, 1.0);
                }
            }
        }
    }

    fn draw_glyph_run(&mut self, p: &[u8]) {
        let size = rd_f32(p, 0);
        let ink = rd_u32(p, 4);
        let halo = rd_u32(p, 8);
        let atlas_id = p[12];
        let weight = p[14];
        let halo_mode = p[15];
        let count = rd_u16(p, 16) as usize;
        let centered = (rd_u16(p, 18) & 1) != 0;
        let use_halo = if halo_mode != 0 { halo } else { 0 };
        for i in 0..count {
            let base = 24 + i * 12;
            let cp = rd_u32(p, base);
            let gx = rd_f32(p, base + 4);
            let gy = rd_f32(p, base + 8);
            if atlas_id == 1 {
                self.stamp_pixel_char(cp, gx, gy, size, ink, use_halo, centered);
            } else if let Some(ch) = char::from_u32(cp) {
                let cw = char_em_width(ch) * size;
                let ox = if centered { gx - cw * 0.5 } else { gx };
                let oy = if centered { gy - size * 0.5 } else { gy };
                self.stamp_ref_char(ch, ox, oy, cw, size, ink, weight >= 2, 0.0);
            }
        }
    }

    fn draw_pixel_bits(&mut self, p: &[u8]) {
        let (x, y, bs) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8));
        let (ink, halo) = (rd_u32(p, 12), rd_u32(p, 16));
        let (cols, rows, halo_bits) = (p[20] as i32, p[21] as i32, p[22] as i32);
        let bits = &p[24..];
        let bit_on = |cx: i32, cy: i32| -> bool {
            if cx < 0 || cy < 0 || cx >= cols || cy >= rows {
                return false;
            }
            let idx = (cy * cols + cx) as usize;
            bits.get(idx / 8).is_some_and(|b| (b & (0x80 >> (idx % 8))) != 0)
        };
        let pad = halo_bits.max(0) as f32 * bs;
        let [x0, y0, x1, y1] = self.screen_bounds(x - pad, y - pad, cols as f32 * bs + pad * 2.0, rows as f32 * bs + pad * 2.0, 0.5);
        let ink_pre = premul(ink, self.cur.alpha);
        let halo_pre = premul(halo, self.cur.alpha);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let bx = ((px - x) / bs).floor() as i32;
                let by = ((py - y) / bs).floor() as i32;
                if bit_on(bx, by) {
                    self.blend_px(ix, iy, ink_pre, 1.0);
                } else if halo_bits > 0 && halo != 0 {
                    let mut hit = false;
                    for dy in -halo_bits..=halo_bits {
                        for dx in -halo_bits..=halo_bits {
                            if bit_on(bx + dx, by + dy) { hit = true; break; }
                        }
                        if hit { break; }
                    }
                    if hit {
                        self.blend_px(ix, iy, halo_pre, 1.0);
                    }
                }
            }
        }
    }

    fn draw_icon(&mut self, p: &[u8]) {
        let icon_id = rd_u16(p, 0);
        let (cx, cy, size, col) = (rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12), rd_u32(p, 16));
        let (ox, oy) = (cx - size * 0.5, cy - size * 0.5);
        let [x0, y0, x1, y1] = self.screen_bounds(ox, oy, size, size, 1.0);
        let src = premul(col, self.cur.alpha);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let cov = icon_coverage(icon_id, px - ox, py - oy, size, self.scale);
                self.blend_px(ix, iy, src, cov);
            }
        }
    }

    fn draw_cat(&mut self, p: &[u8]) {
        let who = p[0];
        // `REACT` holds a pose over the theme's own; a `TIMELINE`'s `catPose` over the op's.
        let pose = self.react.cat_pose.get(usize::from(who.min(1))).copied().flatten().or(self.cur.cat_pose).unwrap_or(p[1]);
        let cat_flags = rd_u16(p, 2);
        let flip = (cat_flags & 1) != 0;
        let (cx, cy, size) = (rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12));
        // `size` is the canvas height; the art table sets its width (HOSTS.md §3.1).
        let w = size * cat_aspect(who, pose, cat_flags);
        let (ox, oy) = (cx - w * 0.5, cy - size * 0.5);
        let cats = self.assets.map(|a| &a.cats);
        // Real art is minified with an n x n box of bilinear taps (iOS draws it trilinear).
        let taps = match cats.map(|c| c.art_size(who, pose, cat_flags)) {
            Some(None) => return,
            Some(Some((tw, _))) => (tw as f32 / (w * self.scale).max(1.0)).ceil().clamp(1.0, 4.0) as i32,
            None => 1,
        };
        let [x0, y0, x1, y1] = self.screen_bounds(ox, oy, w, size, 1.0);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let mut acc = [0.0f32; 4];
                for sy in 0..taps {
                    for sx in 0..taps {
                        let (fx, fy) = ((sx as f32 + 0.5) / taps as f32 - 0.5, (sy as f32 + 0.5) / taps as f32 - 0.5);
                        let (px, py) = self.local_pt_sub(ix, iy, fx, fy);
                        let mut u = (px - ox) / w.max(1.0);
                        let v = (py - oy) / size.max(1.0);
                        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                            continue;
                        }
                        if flip { u = 1.0 - u; }
                        let c = match cats {
                            Some(c) => c.sample(who, pose, cat_flags, u, v),
                            None => sample_cat(who, pose, u, v),
                        };
                        let s = premul(c, self.cur.alpha);
                        for k in 0..4 { acc[k] += s[k]; }
                    }
                }
                if acc[3] > 0.0 {
                    let n = (taps * taps) as f32;
                    self.blend_px(ix, iy, [acc[0] / n, acc[1] / n, acc[2] / n, acc[3] / n], 1.0);
                }
            }
        }
    }

    /// `C§8.3` `draw.sprite`: sprite `id` centred on `(cx, cy)`, `scale` units per sprite pixel,
    /// mirrored by `flipX` (flags bit 0), turned `rot` radians about its centre; nearest sampled
    /// with hard pixel edges. Without a texture for `id` (keyboard-theme sprites, which keep
    /// their own path) nothing is drawn, as before.
    fn draw_sprite(&mut self, p: &[u8]) {
        let id = rd_u16(p, 0);
        let flip = (rd_u16(p, 2) & 1) != 0;
        let (cx, cy, scale, rot) = (rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12), rd_f32(p, 16));
        let Some(t) = self.textures.get(&(ParticleShape::Sprite as u8, id)).cloned() else {
            return;
        };
        let (w, h) = (t.width as f32 * scale, t.height as f32 * scale);
        let (sin, cos) = rot.sin_cos();
        let r = w.hypot(h) * 0.5;
        let [x0, y0, x1, y1] = self.screen_bounds(cx - r, cy - r, 2.0 * r, 2.0 * r, 1.0);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let (dx, dy) = (px - cx, py - cy);
                let mut u = (dx * cos + dy * sin) / w + 0.5;
                let v = (dy * cos - dx * sin) / h + 0.5;
                if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                    continue;
                }
                if flip {
                    u = 1.0 - u;
                }
                let texel = sample_texture(&t, u, v, false);
                if texel[3] > 0.0 {
                    let a = self.cur.alpha;
                    self.blend_px(ix, iy, texel.map(|c| c * a), 1.0);
                }
            }
        }
    }

    /// `local_pt` at an offset `(fx, fy)` in device pixels from the pixel centre.
    fn local_pt_sub(&self, ix: i32, iy: i32, fx: f32, fy: f32) -> (f32, f32) {
        let vx = (ix as f32 + 0.5 + fx) / self.scale;
        let vy = (iy as f32 + 0.5 + fy) / self.scale;
        let [ia, ib, ic, id, itx, ity] = self.cur.inv;
        (ia * vx + ic * vy + itx, ib * vx + id * vy + ity)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_shader_box(&mut self, id: u16, shape: ShapeKind, x: f32, y: f32, w: f32, h: f32, param: f32, data: [f32; 4], key_col: u32, frame: &FrameState) {
        let was = std::mem::replace(&mut self.cur.scoped, true);
        self.draw_shader_box_in(id, shape, x, y, w, h, param, data, key_col, frame);
        self.cur.scoped = was;
    }

    fn draw_shader_box_in(&mut self, id: u16, shape: ShapeKind, x: f32, y: f32, w: f32, h: f32, param: f32, data: [f32; 4], key_col: u32, frame: &FrameState) {
        let spec = self.shaders.get(&id).cloned().unwrap_or(ShaderSpec {
            kind: 1, custom: None, opacity: 0.35, accent: 0x7892ADFF, speed: 1.0, intensity: 1.0, scale: 1.0,
        });
        if spec.kind == 16 {
            self.draw_custom_shader(&spec, shape, x, y, w, h, param, data, key_col, frame);
            return;
        }
        let [x0, y0, x1, y1] = self.screen_bounds(x, y, w, h, 1.0);
        let [ar, ag, ab, _] = unpack_rgba(spec.accent);
        let [kr, kg, kb, ka] = unpack_rgba(key_col);
        let acc = [f32::from(ar) / 255.0, f32::from(ag) / 255.0, f32::from(ab) / 255.0];
        let kc = [f32::from(kr) / 255.0, f32::from(kg) / 255.0, f32::from(kb) / 255.0];
        let base_a = (f32::from(ka) / 255.0) * spec.opacity * self.cur.alpha;
        let t = frame.clock_ms * 0.001 * spec.speed;
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let sd = shape_sdf(shape, x, y, w, h, param, px, py);
                let cov = (0.5 - sd * self.scale).clamp(0.0, 1.0);
                if cov <= 0.0 { continue; }
                let u = ((px - x) / w.max(1.0)).clamp(0.0, 1.0);
                let v = ((py - y) / h.max(1.0)).clamp(0.0, 1.0);
                let rgb = match spec.kind {
                    2 => {
                        let wv = 0.5 + 0.5 * ((u - 0.5).hypot(v - 0.5) * 18.0 * spec.scale - t * 2.6).sin();
                        [kc[0] * (1.0 - 0.3 * wv) + acc[0] * 0.3 * wv, kc[1] * (1.0 - 0.3 * wv) + acc[1] * 0.3 * wv, kc[2] * (1.0 - 0.3 * wv) + acc[2] * 0.3 * wv]
                    }
                    5 => {
                        let ph = core::f32::consts::TAU * (spec.scale * (u * 0.8 + v * 0.5) + 0.18 * (t + v * 4.0).sin());
                        [0.5 + 0.5 * ph.cos(), 0.5 + 0.5 * (ph + 2.094).cos(), 0.5 + 0.5 * (ph + 4.188).cos()]
                    }
                    _ => {
                        let c_band = 0.5 + 0.5 * ((u * 5.2 + v * 3.4) * spec.scale + t * 1.4 + 0.6 * (v * 6.0 * spec.scale - t).sin()).sin();
                        let k = (c_band * 0.45 * spec.intensity).clamp(0.0, 1.0);
                        [kc[0] * (1.0 - k) + acc[0] * k, kc[1] * (1.0 - k) + acc[1] * k, kc[2] * (1.0 - k) + acc[2] * k]
                    }
                };
                self.blend_px(ix, iy, [rgb[0] * base_a, rgb[1] * base_a, rgb[2] * base_a, base_a], cov);
            }
        }
    }

    /// A `kind = 16` shader: the author's lowered function run per pixel on the CPU (`ref_shader`). Same inputs and
    /// units as the GPU replayers: pixels for `mew_size` / `mew_rect` / `mew_deckSize`, seconds for times, the
    /// hit and press inputs zeroed after 1000 ms (`LANGUAGE.md` §8.6 rule 5). The result is the shader's
    /// premultiplied colour, scaled by `SHADER_DEF.opacity` and the scope's alpha.
    #[allow(clippy::too_many_arguments)]
    fn draw_custom_shader(&mut self, spec: &ShaderSpec, shape: ShapeKind, x: f32, y: f32, w: f32, h: f32, param: f32, data: [f32; 4], key_col: u32, frame: &FrameState) {
        let Some((prog, content)) = &spec.custom else { return };
        // Frozen: the clock at 0 and no tap in play.
        let rest = FrameState::default();
        let frame = if self.freeze_shaders { &rest } else { frame };
        let sc = self.scale;
        let (vw_px, vh_px) = (self.width_px as f32, self.height_px as f32);
        let mut run = prog.runner();
        let [ar, ag, ab, _] = unpack_rgba(spec.accent);
        let [kr, kg, kb, ka] = unpack_rgba(key_col);
        let c3 = |r: u8, g: u8, b: u8| V::v3(f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0);
        let hit = frame.recent_hits.iter().filter(|h| (0.0..1000.0).contains(&h.age_ms)).min_by(|a, b| a.age_ms.total_cmp(&b.age_ms));
        let (hit_uv, hit_age) = hit.map_or((V::v2(-10.0, -10.0), 1.0e6), |h| (V::v2(h.norm_x, h.norm_y), h.age_ms * 0.001));
        let press_age = self
            .cur
            .key_index
            .and_then(|ki| {
                frame
                    .touches
                    .iter()
                    .filter(|t| t.active && t.key_index == ki && t.down_ms >= 0.0)
                    .map(|t| frame.clock_ms - t.down_ms)
                    .filter(|age| (0.0..1000.0).contains(age))
                    .min_by(f32::total_cmp)
            })
            .map_or(1.0e6, |age| age * 0.001);
        for (name, v) in [
            ("mew_time", V::f(frame.clock_ms * 0.001)),
            ("mew_accent", c3(ar, ag, ab)),
            ("mew_keyColor", c3(kr, kg, kb)),
            ("mew_data", V::v4(data[0], data[1], data[2], data[3])),
            ("mew_tint", V::v4(f32::from(kr) / 255.0, f32::from(kg) / 255.0, f32::from(kb) / 255.0, f32::from(ka) / 255.0)),
            ("mew_dark", V::f(f32::from(u8::from(self.dark)))),
            ("mew_energy", V::f(frame.energy)),
            ("mew_hitUV", hit_uv),
            ("mew_hitAge", V::f(hit_age)),
            ("mew_pressAge", V::f(press_age)),
            ("mew_wpm", V::f(frame.wpm)),
            ("mew_combo", V::f(frame.combo as f32)),
            ("mew_tapCount", V::f(frame.tap_count as f32)),
            ("mew_isUtil", V::f(0.0)),
            ("mew_idleAge", V::f(0.0)),
            ("mew_transitionAge", V::f(1.0e6)),
            ("mew_size", V::v2(w * sc, h * sc)),
            ("mew_deckSize", V::v2(vw_px, vh_px)),
            ("mew_rect", V::v4(x * sc, y * sc, w * sc, h * sc)),
        ] {
            run.set(name, v);
        }
        // A key (`SHADE_RECT`) shades in the view's pixels; a deck or `draw.shade` box in its own.
        let keyed = prog.declares("mew_rect");
        let height = if keyed { vh_px } else { h * sc };
        let opacity = spec.opacity * self.cur.alpha;
        let drawn = self.screen_bounds(x, y, w, h, 1.0);
        // A dry replay is handed an empty box; what the real one would loop over is what costs.
        let [x0, y0, x1, y1] = if self.dry { self.last_bounds.get() } else { drawn };
        let cacheable = self.freeze_shaders
            || !["mew_time", "mew_idleAge", "mew_transitionAge", "mew_energy", "mew_hitUV", "mew_hitAge", "mew_wpm", "mew_combo", "mew_tapCount"]
                .iter()
                .any(|n| prog.reads(n));
        let press_bits = if !self.freeze_shaders && prog.reads("mew_pressAge") { press_age.to_bits() } else { 0 };
        let key: Option<ShaderKey> = cacheable.then(|| {
            (
                *content,
                [x, y, w, h, param, data[0], data[1], data[2], data[3]].map(f32::to_bits),
                sc.to_bits(),
                key_col,
                self.dark,
                [x0, y0, x1, y1],
                self.cur.xform.map(f32::to_bits),
                press_bits,
            )
        });
        let cached = key.as_ref().and_then(|k| self.shader_cache.borrow().colours.get(k).cloned());
        // The interpreter's steps are the dear part. One run at the middle of the box says what a pixel costs; the shader is
        // evaluated on a grid of blocks, once for a frozen/cacheable shader (a dry replay charges the hypothetical estimate and skips the pixel loop).
        let (bw_px, bh_px) = ((x1 - x0).max(0), (y1 - y0).max(0));
        let (ev_large, ev_small) = if self.freeze_shaders {
            (SHADER_EVALS_FROZEN, SHADER_EVALS_SMALL_FROZEN)
        } else {
            ((SHADER_EVALS * sc * sc).max(256.0), (SHADER_EVALS_SMALL * sc * sc).max(8.0))
        };
        let evals = if w * h > 0.2 * (vw_px / sc) * (vh_px / sc) { ev_large } else { ev_small };
        let stride = if !self.block_shaders { 1 } else { (((bw_px * bh_px) as f32 / evals).sqrt().ceil() as i32).max(1) };
        let (blocks_x, blocks_y) = ((bw_px + stride - 1) / stride, (bh_px + stride - 1) / stride);
        let first = key.as_ref().is_none_or(|k| self.shader_cache.borrow_mut().charged.insert(*k));
        if first {
            let before = run.steps();
            run.run(((x + w * 0.5) * sc, (y + h * 0.5) * sc));
            let per_pixel = run.steps() - before;
            self.dry_steps.set(self.dry_steps.get().saturating_add(per_pixel));
            self.charge((blocks_x * blocks_y).max(0) as u64 * per_pixel);
        }
        if self.dry {
            return;
        }
        let width = bw_px as usize;
        let mut fresh = (key.is_some() && cached.is_none()).then(|| vec![[0.0f32; 4]; width * bh_px as usize]);
        let mut blocks: Vec<Option<[f32; 4]>> = vec![None; (blocks_x * blocks_y).max(0) as usize];
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let cov = (0.5 - shape_sdf(shape, x, y, w, h, param, px, py) * sc).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let at = (iy - y0) as usize * width + (ix - x0) as usize;
                let [r, g, b, a] = match &cached {
                    Some(c) => c[at],
                    None => {
                        let (bx, by) = ((ix - x0) / stride, (iy - y0) / stride);
                        let slot = (by * blocks_x + bx) as usize;
                        let c = match blocks[slot] {
                            Some(c) => c,
                            None => {
                                // Deterministic spatial hash inside each block avoids periodic lattice aliasing at fixed centres.
                                let (cx, cy) = if stride == 1 {
                                    (ix, iy)
                                } else {
                                    let rx0 = x0 + bx * stride;
                                    let rx1 = (rx0 + stride).min(x1);
                                    let ry0 = y0 + by * stride;
                                    let ry1 = (ry0 + stride).min(y1);
                                    // Avoid sampling the 1 px `screen_bounds` padding halo when interior pixels exist.
                                    let sx0 = if bw_px > 2 { rx0.max(x0 + 1).min(x1 - 2) } else { rx0 };
                                    let sx1 = if bw_px > 2 { rx1.min(x1 - 1).max(sx0 + 1) } else { rx1 };
                                    let sy0 = if bh_px > 2 { ry0.max(y0 + 1).min(y1 - 2) } else { ry0 };
                                    let sy1 = if bh_px > 2 { ry1.min(y1 - 1).max(sy0 + 1) } else { ry1 };
                                    let rw = (sx1 - sx0).max(1) as u32;
                                    let rh = (sy1 - sy0).max(1) as u32;
                                    let mut h = ((bx as u32) ^ 0xA5A5_5A5A).wrapping_mul(0x9E37_79B1)
                                        ^ ((by as u32) ^ 0x5A5A_A5A5).wrapping_mul(0x85EB_CA6B);
                                    h ^= h >> 15;
                                    h = h.wrapping_mul(0x2C1B_3C6D);
                                    (sx0 + (h % rw) as i32, sy0 + ((h >> 16) % rh) as i32)
                                };
                                let (qx, qy) = self.local_pt(cx, cy);
                                let fc = if keyed { (qx * sc, qy * sc) } else { ((qx - x) * sc, (qy - y) * sc) };
                                let c = run.run((fc.0, height - fc.1));
                                blocks[slot] = Some(c);
                                c
                            }
                        };
                        if let Some(f) = &mut fresh {
                            f[at] = c;
                        }
                        c
                    }
                };
                self.blend_px(ix, iy, [r * opacity, g * opacity, b * opacity, a * opacity], cov);
            }
        }
        if let (Some(k), Some(f)) = (key, fresh) {
            self.shader_cache.borrow_mut().colours.insert(k, std::rc::Rc::new(f));
        }
    }

    fn draw_path_bezier(&mut self, flags: u8, p: &[u8]) {
        let col = rd_u32(p, 0);
        let sw = rd_f32(p, 4);
        let vc = rd_u16(p, 8) as usize;
        let pc = rd_u16(p, 10) as usize;
        let vpad = (vc + 3) & !3;
        let verbs = &p[12..12 + vc];
        let mut pts = Vec::with_capacity(pc);
        for i in 0..pc {
            let off = 12 + vpad + i * 8;
            pts.push((rd_f32(p, off), rd_f32(p, off + 4)));
        }
        for (poly, closed) in flatten_bezier(verbs, &pts) {
            if sw > 0.0 || !closed {
                let width = if sw > 0.0 { sw } else { 1.0 };
                for seg in poly.windows(2) {
                    self.draw_segment(seg[0].0, seg[0].1, seg[1].0, seg[1].1, width, col);
                }
                if closed && poly.len() >= 3 {
                    let last = poly[poly.len() - 1];
                    self.draw_segment(last.0, last.1, poly[0].0, poly[0].1, width, col);
                }
            } else {
                let _ = flags;
                self.draw_poly(&poly, 0, &col.to_le_bytes());
            }
        }
    }

    /// G-09 `IMAGE` (`CANVAS.md` §8.11): the `src` rectangle fitted into the box (`fill` stretches,
    /// `contain` letterboxes, `cover` crops, both centred), clipped to the box rounded by `radius`,
    /// times `alpha`. A slot whose texture is absent or not the `IMAGE_DEF` size draws neutral grey
    /// over the box (`LANGUAGE.md` §9.5).
    fn draw_image(&mut self, p: &[u8]) {
        let slot = rd_u16(p, 0);
        let (fit, linear) = (p[2], p[3] == 0);
        let [x, y, w, h, mut u0, mut v0, mut u1, mut v1, alpha, radius] = std::array::from_fn(|i| rd_f32(p, 4 + 4 * i));
        // `imageFrame k` moves the source window k frames, left to right then down (`MDL1.md` §6 item 8).
        let (du, dv) = (u1 - u0, v1 - v0);
        let per_row = (1.0 / du.abs().max(1.0e-4)).floor().max(1.0) as u32;
        let k = u32::from(self.cur.image_frame);
        let (fx_, fy_) = ((k % per_row) as f32 * du, (k / per_row) as f32 * dv);
        (u0, u1, v0, v1) = (u0 + fx_, u1 + fx_, v0 + fy_, v1 + fy_);
        let size = self.image_defs.get(usize::from(slot)).copied().flatten();
        let texture = self.textures.get(&(ParticleShape::Image as u8, slot)).filter(|t| Some((t.width, t.height)) == size).cloned();
        let a = self.cur.alpha * alpha;
        let (sw, sh) = texture.as_ref().map_or((0.0, 0.0), |t| ((u1 - u0).abs() * t.width as f32, (v1 - v0).abs() * t.height as f32));
        let (fx, fy, fw, fh) = match fit {
            1 | 2 if sw > 0.0 && sh > 0.0 => {
                let k = if fit == 1 { (w / sw).min(h / sh) } else { (w / sw).max(h / sh) };
                let (fw, fh) = (sw * k, sh * k);
                (x + (w - fw) * 0.5, y + (h - fh) * 0.5, fw, fh)
            }
            _ => (x, y, w, h),
        };
        let grey = premul(MISSING_IMAGE_PLACEHOLDER_RGBA, a);
        let [x0, y0, x1, y1] = self.screen_bounds(x, y, w, h, 1.0);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let mut sd = shape_sdf(ShapeKind::RRect, x, y, w, h, radius, px, py);
                if fit == 1 {
                    sd = sd.max(shape_sdf(ShapeKind::Rect, fx, fy, fw, fh, 0.0, px, py));
                }
                let cov = (0.5 - sd * self.scale).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let src = match &texture {
                    Some(t) => {
                        let u = u0 + (px - fx) / fw * (u1 - u0);
                        let v = v0 + (py - fy) / fh * (v1 - v0);
                        sample_texture(t, u, v, linear).map(|c| c * a)
                    }
                    None => grey,
                };
                self.blend_px(ix, iy, src, cov);
            }
        }
    }

    /// G-10 `TEXT_BOX`: the encoder's lines (`line_start`, never re-broken) set as the asset-free
    /// `TEXT` cells (the MPGT glyph scaled to advance × size) at the `mkd_text_width` advances.
    /// Lines stack by `line_h` from the box top, the block shifted by `valign`; each cell sits
    /// centred in its line (half-leading) with the baseline 0.75·size below the cell top.
    /// Trailing spaces and `\n` hang; `align` places the rest of the line, `justify` uses
    /// [`justify_line_positions`] (a paragraph's last line stays left). Each glyph takes the last
    /// span covering its first byte, else the op's colour and weight; bold = weight >= 2 (as
    /// `TEXT`), italic shears by [`ITALIC_SHEAR`], underline / strike are one bar per run of
    /// consecutive glyphs sharing the bit and colour. `family` 4 (pixel) stamps the pixel atlas.
    /// A glyph the MPGT table lacks draws a hollow box (tofu) in its cell, so the corpus shows
    /// every pen position without asking a system font.
    fn draw_text_box(&mut self, p: &[u8]) {
        let tb = decode_text_box(p).expect("TEXT_BOX passed mkd_validate");
        let size = tb.size;
        let block = tb.line_starts.len() as f32 * tb.line_h;
        let top = tb.y + match tb.valign {
            1 => (tb.h - block) * 0.5,
            2 => tb.h - block,
            _ => 0.0,
        };
        for (i, &start) in tb.line_starts.iter().enumerate() {
            let start = usize::from(start);
            let end = tb.line_starts.get(i + 1).map_or(tb.text.len(), |&e| usize::from(e));
            let line = &tb.text[start..end];
            let glyphs: Vec<(usize, char)> =
                line.trim_end_matches([' ', '\n']).char_indices().map(|(at, ch)| (start + at, ch)).collect();
            let Some(&(_, last)) = glyphs.last() else { continue };
            let xs: Vec<f32> = if tb.align == 3 {
                justify_line_positions(line, tb.w, size, i + 1 == tb.line_starts.len() || line.ends_with('\n'))
            } else {
                glyphs
                    .iter()
                    .scan(0.0, |pen, &(_, ch)| {
                        let x = *pen;
                        *pen += char_advance(ch, size);
                        Some(x)
                    })
                    .collect()
            };
            let line_w = xs[xs.len() - 1] + char_advance(last, size);
            let x0 = tb.x + match tb.align {
                1 => (tb.w - line_w) * 0.5,
                2 => tb.w - line_w,
                _ => 0.0,
            };
            let cell_top = top + i as f32 * tb.line_h + (tb.line_h - size) * 0.5;
            let baseline = cell_top + size * 0.75;
            let styles: Vec<(u32, u8, u8)> = glyphs
                .iter()
                .map(|&(at, _)| {
                    tb.spans
                        .iter()
                        .rev()
                        .find(|s| usize::from(s.start) <= at && at < usize::from(s.end))
                        .map_or((tb.color, tb.weight, 0), |s| (s.color, s.weight, s.style))
                })
                .collect();
            for (k, &(_, ch)) in glyphs.iter().enumerate() {
                let (col, weight, style) = styles[k];
                if ch == ' ' {
                    continue;
                }
                let cw = char_advance(ch, size);
                if meowpuut_glyph::GlyphTable::builtin().get(ch).is_none() {
                    let t = DECORATION_T * size;
                    let box_ = [x0 + xs[k] + 0.1 * cw, cell_top + 0.08 * size, 0.8 * cw, 0.84 * size];
                    self.fill_rect(box_, Some(t), premul(col, self.cur.alpha));
                } else if tb.family == 4 {
                    self.stamp_pixel_char(ch as u32, x0 + xs[k], cell_top, size, col, 0, false);
                } else {
                    let shear = if style & 1 != 0 { ITALIC_SHEAR } else { 0.0 };
                    self.stamp_ref_char(ch, x0 + xs[k], cell_top, cw, size, col, weight >= 2, shear);
                }
            }
            for (bit, centre) in [(2u8, UNDERLINE_Y), (4u8, STRIKE_Y)] {
                let mut k = 0;
                while k < glyphs.len() {
                    let col = styles[k].0;
                    if styles[k].2 & bit == 0 {
                        k += 1;
                        continue;
                    }
                    let mut e = k + 1;
                    while e < glyphs.len() && styles[e].2 & bit != 0 && styles[e].0 == col {
                        e += 1;
                    }
                    let (xa, xb) = (x0 + xs[k], x0 + xs[e - 1] + char_advance(glyphs[e - 1].1, size));
                    let t = DECORATION_T * size;
                    self.fill_rect([xa, baseline + centre * size - t * 0.5, xb - xa, t], None, premul(col, self.cur.alpha));
                    k = e;
                }
            }
        }
    }

    /// A rectangle in local units, filled or (`outline` = stroke width) stroked on its edge.
    fn fill_rect(&mut self, [x, y, w, h]: [f32; 4], outline: Option<f32>, src: [f32; 4]) {
        let [x0, y0, x1, y1] = self.screen_bounds(x, y, w, h, outline.unwrap_or(0.0) + 1.0);
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (px, py) = self.local_pt(ix, iy);
                let sd = shape_sdf(ShapeKind::Rect, x, y, w, h, 0.0, px, py);
                let d = outline.map_or(sd, |sw| sd.abs() - sw * 0.5);
                let cov = (0.5 - d * self.scale).clamp(0.0, 1.0);
                self.blend_px(ix, iy, src, cov);
            }
        }
    }

    /// G-08 `PATH_EX`: flattened to 0.25 device px, filled (nonzero / evenodd) or stroked (caps,
    /// joins, miter limit, dashes), optionally with the two-colour linear gradient across the
    /// bounding box of the op's points (the same `t` as the shapes' `FLAG_LINEAR_GRAD`).
    fn draw_path_ex(&mut self, flags: u8, p: &[u8]) {
        let (color, width) = (rd_u32(p, 0), rd_f32(p, 4));
        let (evenodd, cap, join, dashed) = (p[8] == 1, p[9], p[10], p[11] == 1);
        let (miter_limit, dash_on, dash_off) = (rd_f32(p, 12), rd_f32(p, 16), rd_f32(p, 20));
        let (vc, pc) = (rd_u16(p, 24) as usize, rd_u16(p, 26) as usize);
        let pts_at = 28 + ((vc + 3) & !3);
        let pts: Vec<(f32, f32)> = (0..pc).map(|i| (rd_f32(p, pts_at + 8 * i), rd_f32(p, pts_at + 8 * i + 4))).collect();
        let verbs = &p[28..28 + vc];
        // The tail, in flag order (`MDL1.md` §3.8): two-stop gradient, feather, path shadow, per-subpath gradients.
        let mut at = pts_at + 8 * pc;
        let grad = ((flags & FLAG_LINEAR_GRAD) != 0).then(|| {
            let g = (rd_u32(p, at), rd_f32(p, at + 4));
            at += 8;
            g
        });
        let feather = ((flags & 0x04) != 0).then(|| {
            at += 4;
            rd_f32(p, at - 4)
        });
        let shadow = ((flags & 0x08) != 0).then(|| {
            at += 16;
            (rd_u32(p, at - 16), rd_f32(p, at - 12), rd_f32(p, at - 8), rd_f32(p, at - 4))
        });
        let sub_grads: Option<Vec<(u32, u32, f32)>> = ((flags & 0x10) != 0).then(|| {
            let n = verbs.iter().filter(|&&v| v == PATH_VERB_MOVE).count();
            (0..n).map(|i| (rd_u32(p, at + 12 * i), rd_u32(p, at + 12 * i + 4), rd_f32(p, at + 12 * i + 8))).collect()
        });

        let [a, b, c, d, tx, ty] = self.cur.xform;
        let sc = self.scale;
        let tol = 0.25 / (a.hypot(b).max(c.hypot(d)) * sc);
        let mut lines = path_ex::flatten(verbs, &pts, tol);
        if width > 0.0 && dashed {
            lines = path_ex::dash(lines, dash_on, dash_off);
        }
        let to_device = |poly: &[(f32, f32)], dx: f32, dy: f32| -> Vec<(f32, f32)> {
            poly.iter().map(|&(x, y)| ((a * x + c * y + tx + dx) * sc, (b * x + d * y + ty + dy) * sc)).collect()
        };
        let stroke = path_ex::Stroke { width, cap, join, miter_limit };
        let contours = |group: &[path_ex::Polyline], dx: f32, dy: f32| -> Vec<Vec<(f32, f32)>> {
            let local: Vec<Vec<(f32, f32)>> =
                if width > 0.0 { path_ex::stroke(group, &stroke, tol) } else { group.iter().map(|l| l.pts.clone()).collect() };
            local.iter().map(|poly| to_device(poly, dx, dy)).collect()
        };
        let fill_even = evenodd && width <= 0.0;
        let blur_px = |pt: f32| (pt * 0.5 * sc).max(0.0);
        // Room for the soft edges beyond the clip (the blur reads past it).
        let pad = |sigma: f32| (sigma * 3.0).ceil() as i32;
        let (clip, view_px) = (self.cur.clip_px, (self.width_px as i32, self.height_px as i32));
        let region = move |extra: i32| {
            let [x0, y0, x1, y1] = clip;
            [(x0 - extra).max(0), (y0 - extra).max(0), (x1 + extra).min(view_px.0), (y1 + extra).min(view_px.1)]
        };

        // The shadow goes under: the same shape moved by (dx, dy), blurred.
        if let Some((col, dx, dy, blur)) = shadow {
            let sigma = blur_px(blur);
            if let Some((bx, cov)) = path_ex::coverage(&contours(&lines, dx, dy), fill_even, region(pad(sigma))) {
                let (bx, cov) = blur_coverage(bx, cov, sigma, region(pad(sigma)));
                let src = premul(col, self.cur.alpha);
                if flags & 0x20 == 0 {
                    self.blend_coverage(bx, &cov, |_, _| src);
                } else if let Some((body_bx, mut body)) = path_ex::coverage(&contours(&lines, 0.0, 0.0), fill_even, region(0)) {
                    // Inside: the path less its own moved and blurred self.
                    let (w, body_w) = ((bx[2] - bx[0]) as usize, (body_bx[2] - body_bx[0]) as usize);
                    for (i, k) in body.iter_mut().enumerate() {
                        let (ix, iy) = (body_bx[0] + (i % body_w) as i32, body_bx[1] + (i / body_w) as i32);
                        let thrown = (bx[0]..bx[2]).contains(&ix) && (bx[1]..bx[3]).contains(&iy);
                        *k *= 1.0 - if thrown { cov[(iy - bx[1]) as usize * w + (ix - bx[0]) as usize].min(1.0) } else { 0.0 };
                    }
                    self.blend_coverage(body_bx, &body, |_, _| src);
                }
            }
        }

        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(x, y) in &pts {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let gradient = |from: u32, to: u32, ang: f32, bbox: [f32; 4], alpha: f32| {
            (premul(from, alpha), premul(to, alpha), ang.cos(), ang.sin(), bbox)
        };
        // One group of contours painted with one colour or gradient: the whole path, or each subpath in turn.
        let sigma = feather.map_or(0.0, blur_px);
        let mut groups: Vec<(Vec<Vec<(f32, f32)>>, _)> = Vec::new();
        let solid = grad.map_or_else(|| gradient(color, color, 0.0, [x0, y0, x1, y1], self.cur.alpha), |(to, ang)| gradient(color, to, ang, [x0, y0, x1, y1], self.cur.alpha));
        let usable = |sub: &[(f32, f32)]| sub.len() >= 2;
        let subpaths = {
            let (mut out, mut at) = (Vec::<Vec<(f32, f32)>>::new(), 0);
            for &v in verbs {
                if v == PATH_VERB_MOVE {
                    out.push(Vec::new());
                }
                let n = path_verb_points(v).unwrap_or(0);
                if let Some(cur) = out.last_mut() {
                    cur.extend_from_slice(&pts[at..at + n]);
                }
                at += n;
            }
            out
        };
        match &sub_grads {
            Some(grads) => {
                let drawn: Vec<usize> = (0..subpaths.len()).filter(|&i| usable(&subpaths[i])).collect();
                if drawn.len() == lines.len() {
                    for (line, &i) in lines.iter().zip(&drawn) {
                        let bb = subpaths[i].iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |m, &(x, y)| [m[0].min(x), m[1].min(y), m[2].max(x), m[3].max(y)]);
                        let (from, to, ang) = grads[i];
                        groups.push((contours(std::slice::from_ref(line), 0.0, 0.0), gradient(from, to, ang, bb, self.cur.alpha)));
                    }
                } else {
                    groups.push((contours(&lines, 0.0, 0.0), solid));
                }
            }
            None => groups.push((contours(&lines, 0.0, 0.0), solid)),
        }
        for (contours, (c0, c1, gx, gy, bb)) in groups {
            let Some((bx, cov)) = path_ex::coverage(&contours, fill_even, region(pad(sigma))) else { continue };
            let (bx, cov) = blur_coverage(bx, cov, sigma, region(pad(sigma)));
            let has_grad = c0 != c1;
            let me = &*self;
            let colours: Vec<[f32; 4]> = if has_grad {
                let w = (bx[2] - bx[0]) as usize;
                (0..cov.len())
                    .map(|k| {
                        let (ix, iy) = (bx[0] + (k % w) as i32, bx[1] + (k / w) as i32);
                        let (px, py) = me.local_pt(ix, iy);
                        let u = if bb[2] > bb[0] { (px - bb[0]) / (bb[2] - bb[0]) - 0.5 } else { 0.0 };
                        let v = if bb[3] > bb[1] { (py - bb[1]) / (bb[3] - bb[1]) - 0.5 } else { 0.0 };
                        let t = (u * gx + v * gy + 0.5).clamp(0.0, 1.0);
                        std::array::from_fn(|i| c0[i] + (c1[i] - c0[i]) * t)
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let w = (bx[2] - bx[0]) as usize;
            self.blend_coverage(bx, &cov, |ix, iy| if has_grad { colours[(iy - bx[1]) as usize * w + (ix - bx[0]) as usize] } else { c0 });
        }
    }

    /// Blends `colour(x, y)` through `cov` (one value per pixel of `bx`), inside the current clip.
    fn blend_coverage(&mut self, bx: [i32; 4], cov: &[f32], colour: impl Fn(i32, i32) -> [f32; 4]) {
        let w = (bx[2] - bx[0]) as usize;
        let [cx0, cy0, cx1, cy1] = self.cur.clip_px;
        for iy in bx[1].max(cy0)..bx[3].min(cy1) {
            for ix in bx[0].max(cx0)..bx[2].min(cx1) {
                let k = cov[(iy - bx[1]) as usize * w + (ix - bx[0]) as usize].min(1.0);
                if k > 0.0 {
                    self.blend_px(ix, iy, colour(ix, iy), k);
                }
            }
        }
    }
}

/// Gaussian blur (separable) of a coverage grid; `sigma` in pixels, `0` = unchanged. The grid grows by the kernel's
/// reach on every side, up to `limit`, so the soft edge extends past the shape.
fn blur_coverage(bx: [i32; 4], cov: Vec<f32>, sigma: f32, limit: [i32; 4]) -> ([i32; 4], Vec<f32>) {
    if sigma < 0.05 {
        return (bx, cov);
    }
    let reach = (sigma * 3.0).ceil() as i32;
    let grown = [(bx[0] - reach).max(limit[0]), (bx[1] - reach).max(limit[1]), (bx[2] + reach).min(limit[2]), (bx[3] + reach).min(limit[3])];
    let (old_w, new_w) = ((bx[2] - bx[0]) as usize, (grown[2] - grown[0]).max(0) as usize);
    let mut padded = vec![0.0f32; new_w * (grown[3] - grown[1]).max(0) as usize];
    for iy in bx[1].max(grown[1])..bx[3].min(grown[3]) {
        for ix in bx[0].max(grown[0])..bx[2].min(grown[2]) {
            padded[(iy - grown[1]) as usize * new_w + (ix - grown[0]) as usize] = cov[(iy - bx[1]) as usize * old_w + (ix - bx[0]) as usize];
        }
    }
    let (bx, cov) = (grown, padded);
    let (w, h) = ((bx[2] - bx[0]) as usize, (bx[3] - bx[1]) as usize);
    let r = (sigma * 3.0).ceil() as i32;
    let kernel: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let norm: f32 = kernel.iter().sum();
    let pass = |src: &[f32], horizontal: bool| {
        let mut out = vec![0.0f32; src.len()];
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let mut acc = 0.0;
                for (k, wgt) in kernel.iter().enumerate() {
                    let o = k as i32 - r;
                    let (sx, sy) = if horizontal { (x + o, y) } else { (x, y + o) };
                    if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                        acc += src[sy as usize * w + sx as usize] * wgt;
                    }
                }
                out[y as usize * w + x as usize] = acc / norm;
            }
        }
        out
    };
    (bx, pass(&pass(&cov, true), false))
}

/// Adds one segment's signed area to the accumulation rows (`stride` floats per row, the
/// segment already shifted so every x lies in `[1, stride - 3]`).
fn accumulate_line(acc: &mut [f32], stride: usize, h: usize, p0: (f32, f32), p1: (f32, f32)) {
    if (p0.1 - p1.1).abs() <= f32::EPSILON {
        return;
    }
    let (dir, p0, p1) = if p0.1 < p1.1 { (1.0, p0, p1) } else { (-1.0, p1, p0) };
    let dxdy = (p1.0 - p0.0) / (p1.1 - p0.1);
    let (ys, ye) = (p0.1.max(0.0), p1.1.min(h as f32));
    if ys >= ye {
        return;
    }
    let mut x = p0.0 + (ys - p0.1) * dxdy;
    for y in (ys as usize)..(ye.ceil() as usize) {
        let row = y * stride;
        let dy = ((y + 1) as f32).min(ye) - (y as f32).max(ys);
        let xnext = x + dxdy * dy;
        let d = dy * dir;
        let (xa, xb) = if x < xnext { (x, xnext) } else { (xnext, x) };
        let xa_floor = xa.floor();
        let xai = xa_floor as usize;
        let xb_ceil = xb.ceil();
        let xbi = xb_ceil as usize;
        if xbi <= xai + 1 {
            let xmf = 0.5 * (x + xnext) - xa_floor;
            acc[row + xai] += d - d * xmf;
            acc[row + xai + 1] += d * xmf;
        } else {
            let s = (xb - xa).recip();
            let xa_frac = xa - xa_floor;
            let a0 = 0.5 * s * (1.0 - xa_frac) * (1.0 - xa_frac);
            let xb_frac = xb - xb_ceil + 1.0;
            let am = 0.5 * s * xb_frac * xb_frac;
            acc[row + xai] += d * a0;
            if xbi == xai + 2 {
                acc[row + xai + 1] += d * (1.0 - a0 - am);
            } else {
                let a1 = s * (1.5 - xa_frac);
                acc[row + xai + 1] += d * (a1 - a0);
                for xi in xai + 2..xbi - 1 {
                    acc[row + xi] += d * s;
                }
                let a2 = a1 + (xbi - xai - 3) as f32 * s;
                acc[row + xbi - 1] += d * (1.0 - a2 - am);
            }
            acc[row + xbi] += d * am;
        }
        x = xnext;
    }
}

impl crate::atlas::PixelGlyphEntry {
    fn y0_compat(self) -> i8 {
        self.y_offset
    }
}

/// Validates and rasterizes an `MDL1` draw list into straight-alpha `RGBA8` (`width * height * 4`).
pub fn rasterize_rgba(mdl: &[u8], frame: &FrameState, scale: f32) -> Result<(u32, u32, Vec<u8>), ValidateError> {
    rasterize_rgba_with(mdl, frame, scale, None)
}

/// [`rasterize_rgba`] drawing text and cats with the real platform art in `assets`.
pub fn rasterize_rgba_with(mdl: &[u8], frame: &FrameState, scale: f32, assets: Option<&RefAssets>) -> Result<(u32, u32, Vec<u8>), ValidateError> {
    let (hdr, _) = checked_ops(mdl)?;
    let mut rast = Rasterizer::new(hdr.view_w(), hdr.view_h(), scale, assets);
    rast.replay(mdl, frame)?;
    let (w, h) = (rast.width_px, rast.height_px);
    Ok((w, h, rast.into_rgba8()))
}

/// Metadata and transformed pixel bounding box of one text or glyph-run op in a golden draw list.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphBbox {
    pub kind: &'static str,
    pub pixel_atlas: bool,
    pub key_index: Option<u16>,
    pub text: String,
    pub bbox_pt: [f32; 4],
    pub bbox_px: [i32; 4],
}

/// Validates an `MDL1` draw list and produces:
/// 1. A binary white-on-black `RGBA8` glyph coverage mask (`[255,255,255,255]` on system-font
///    `TEXT` / `atlas_id=0` `GLYPH_RUN` / live-clock ink, `[0,0,0,255]` elsewhere) for `diff.py`.
/// 2. Exact transformed bounding boxes (`GlyphBbox`) for every text and glyph-run op in the list.
pub fn rasterize_glyph_mask_with(
    mdl: &[u8],
    frame: &FrameState,
    scale: f32,
    assets: Option<&RefAssets>,
) -> Result<(u32, u32, Vec<u8>, Vec<GlyphBbox>), ValidateError> {
    let (hdr, ops) = checked_ops(mdl)?;
    let mut rast = Rasterizer::new(hdr.view_w(), hdr.view_h(), scale, assets);
    let iter = ops.into_iter();
    let mut key_stack: Vec<Option<u16>> = Vec::with_capacity(8);
    let mut cur_key: Option<u16> = None;
    let mut bboxes: Vec<GlyphBbox> = Vec::new();

    for op in iter {
        let p = op.payload;
        match op.opcode {
            OP_PUSH => {
                rast.stack.push(rast.cur);
                key_stack.push(cur_key);
            }
            OP_POP => {
                if let Some(prev) = rast.stack.pop() {
                    rast.cur = prev;
                    rast.drop_dead_masks();
                }
                cur_key = key_stack.pop().flatten();
            }
            OP_XFORM | OP_CLIP | OP_ANIM_KEY | OP_ANIM_AMBIENT | OP_ANIM_ENTRY => {
                if op.opcode == OP_ANIM_KEY {
                    cur_key = Some(rd_u16(p, 0));
                }
                rast.exec_op(op, frame);
                rast.cur.alpha = 1.0;
                rast.cur.blend = BlendMode::SrcOver;
            }
            OP_TEXT => {
                let (x, y, size) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8));
                let (align, weight, len) = (p[16], p[17], rd_u16(p, 18) as usize);
                let Ok(s) = core::str::from_utf8(&p[20..20 + len]) else { continue; };
                if s.is_empty() {
                    continue;
                }
                let baseline = op.flags & 0x03;
                let family = (op.flags >> 2) & 0x07;
                let pixel = (op.flags & TEXT_FLAG_PIXEL_ATLAS) != 0 || family == 4;
                let (total_w, box_h, top_y) = match rast.assets {
                    Some(a) if !pixel => {
                        let tw = a.fonts.width(family, weight, s, size);
                        let (asc, desc) = a.fonts.line_metrics(family, weight, s, size);
                        let base_y = match baseline {
                            1 => y - (asc + desc) * 0.5 + asc,
                            2 => y + asc,
                            _ => y,
                        };
                        (tw, asc + desc, base_y - asc)
                    }
                    _ => {
                        let tw = text_width(s, size);
                        let ty = match baseline { 1 => y - size * 0.5, 2 => y, _ => y - size * 0.78 };
                        (tw, size, ty)
                    }
                };
                let pen_x = match align { 1 => x - total_w * 0.5, 2 => x - total_w, _ => x };
                let sb = rast.screen_bounds(pen_x, top_y, total_w.max(1.0), box_h.max(1.0), 1.0);
                bboxes.push(GlyphBbox {
                    kind: "text",
                    pixel_atlas: pixel,
                    key_index: cur_key,
                    text: s.to_owned(),
                    bbox_pt: [pen_x, top_y, total_w, box_h],
                    bbox_px: [sb[0], sb[1], (sb[2] - sb[0]).max(0), (sb[3] - sb[1]).max(0)],
                });
                if !pixel {
                    let mut white = p.to_vec();
                    white[12..16].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
                    rast.draw_text_op(op.flags, &white);
                }
            }
            OP_GLYPH_RUN => {
                let size = rd_f32(p, 0);
                let atlas_id = p[12];
                let count = rd_u16(p, 16) as usize;
                let centered = (rd_u16(p, 18) & 1) != 0;
                let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
                let mut text = String::with_capacity(count);
                for i in 0..count {
                    let base = 24 + i * 12;
                    let cp = rd_u32(p, base);
                    let (gx, gy) = (rd_f32(p, base + 4), rd_f32(p, base + 8));
                    let ch = char::from_u32(cp).unwrap_or('\u{FFFD}');
                    text.push(ch);
                    let cw = char_em_width(ch) * size;
                    let ox = if centered { gx - cw * 0.5 } else { gx };
                    let oy = if centered { gy - size * 0.5 } else { gy };
                    x0 = x0.min(ox);
                    y0 = y0.min(oy);
                    x1 = x1.max(ox + cw);
                    y1 = y1.max(oy + size);
                }
                if x1 > x0 && y1 > y0 {
                    let sb = rast.screen_bounds(x0, y0, x1 - x0, y1 - y0, 1.0);
                    bboxes.push(GlyphBbox {
                        kind: "glyph_run",
                        pixel_atlas: atlas_id == 1,
                        key_index: cur_key,
                        text,
                        bbox_pt: [x0, y0, x1 - x0, y1 - y0],
                        bbox_px: [sb[0], sb[1], (sb[2] - sb[0]).max(0), (sb[3] - sb[1]).max(0)],
                    });
                }
                if atlas_id == 0 {
                    let mut white = p.to_vec();
                    white[4..8].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
                    white[8..12].copy_from_slice(&0u32.to_le_bytes());
                    rast.draw_glyph_run(&white);
                }
            }
            OP_LIVE_CLOCK | OP_LIVE_TIMER => {
                let (x, y, sz) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8));
                rast.draw_text_str("12:00", x, y, sz, 0xFFFF_FFFF, p[17], 0, p[18], false);
            }
            _ => {}
        }
    }

    let (w, h) = (rast.width_px, rast.height_px);
    let mut mask = Vec::with_capacity(rast.buf.len() * 4);
    for [_, _, _, a] in rast.buf {
        let v = if a > 0.05 { 255u8 } else { 0u8 };
        mask.extend_from_slice(&[v, v, v, 255]);
    }
    Ok((w, h, mask, bboxes))
}

#[cfg(feature = "png-export")]
pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod w2_fix_tests {
    use super::*;

    /// A `CLIP_PATH` scope that ended frees its coverage plane: a list of many scopes holds none at the end, and never
    /// more than the open chain on the way (shared-theme thumbnails rasterize whole lists).
    #[test]
    fn clip_path_masks_go_with_their_scope() {
        let mut rast = Rasterizer::new(100.0, 100.0, 1.0, None);
        let square = [(0.0, 0.0), (80.0, 0.0), (80.0, 80.0), (0.0, 80.0)];
        let verbs = [PATH_VERB_MOVE, PATH_VERB_LINE, PATH_VERB_LINE, PATH_VERB_LINE, PATH_VERB_CLOSE];
        let mut enc = Encoder::new(100.0, 100.0, BudgetCfg::KEYBOARD_THEME);
        for _ in 0..60 {
            assert!(enc.push());
            assert!(enc.clip_path(0, &verbs, &square));
            assert!(enc.rect(0.0, 0.0, 100.0, 100.0, 0xFF00_00FF, FillOpts::default()));
            assert!(enc.pop());
        }
        rast.replay(&enc.finish(), &FrameState::default()).expect("replays");
        assert!(rast.masks.is_empty(), "{} masks kept", rast.masks.len());
        // two nested scopes: the outer one's mask stays while the inner one ends
        let mut enc = Encoder::new(100.0, 100.0, BudgetCfg::KEYBOARD_THEME);
        enc.push();
        enc.clip_path(0, &verbs, &square);
        enc.push();
        enc.clip_path(0, &verbs, &square);
        enc.pop();
        enc.rect(0.0, 0.0, 10.0, 10.0, 0xFF00_00FF, FillOpts::default());
        let list = enc.finish();
        let mut rast = Rasterizer::new(100.0, 100.0, 1.0, None);
        rast.replay(&list, &FrameState::default()).expect("replays");
        // `finish` closes the open scope, so everything is gone again
        assert!(rast.masks.is_empty());
    }

    /// An extreme `TRANSITION` slide offset no longer overflows the pixel shift.
    #[test]
    fn a_huge_slide_offset_does_not_overflow() {
        for dx in [-3.0e38f32, 3.0e38] {
            let mut rast = Rasterizer::new(40.0, 20.0, 2.0, None);
            rast.apply_transition(ref_scene::TransitionEval { style: 1, p: 0.5, dx, dy: dx });
        }
    }
}

#[cfg(test)]
mod stream_image_tests {
    use super::*;

    /// A streamed `IMAGE_DEF` (kind 1, a high slot) replays like any image: the reference raster has no
    /// decoder, so with no pixels bound it draws the neutral placeholder where the first frame would be.
    #[test]
    fn a_streamed_image_replays_without_a_decoder() {
        {
            let mut e = Encoder::new(60.0, 40.0, BudgetCfg::KEYBOARD_THEME);
            assert!(e.image_def_stream(19, 48, 30, [9; 32]));
            assert!(e.image(19, ImageFit::Cover, ImageSampling::Linear, 0.0, 0.0, 60.0, 40.0, [0.0, 0.0, 1.0, 1.0], 1.0, 0.0));
            let (w, h, px) = rasterize_rgba(&e.finish(), &FrameState::default(), 1.0).expect("replays");
            assert_eq!((w, h), (60, 40));
            assert_eq!(px.len(), 60 * 40 * 4);
        }
    }
}
