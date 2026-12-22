//! 字景 on the keyboard: the candidate strip and the full deck as Mew compositions lowered to `MDL1`.
//!
//! A frame is three passes, in painting order:
//! 1. the backdrop: a first-party Mew view (`presets/strip/*.meow`, `draw.field`) baked through the
//!    shared field emitter, so the keyboard replays the very scene the website and the room window draw;
//! 2. the key-contrast mask: for every key slot, the backdrop is point-sampled from that same `MDL1`
//!    (what the replayers will draw, not a second model of the scene) and, where the legend ink would
//!    fall under WCAG 4.5:1, a paper plate of the least alpha that restores it is laid under the legend;
//! 3. the cat stamps: 莫莫 leads and 米米莫 trails along the lane as `CAT` ops.
//!
//! Motion is a pure function of `clock_ms`: there is no idle timeout, no typing pause and no low-power
//! stop (DECISIONS #6). Only Reduce Motion stills it.

use meowpuut_glyph::{Colors, GlyphTable};
use meowpuut_script::drawlist::view_eval::ViewEnv;
use meowpuut_script::drawlist::{
    cat_flags, validate, BudgetCfg, Encoder, FillOpts, OpIter, ValidateError, CAT_STYLE_PIXEL,
    OP_ALPHA, OP_BLEND_MODE, OP_CLEAR, OP_GLYPH_RUN, OP_PIXEL_BITS, OP_POP, OP_PUSH, OP_RECT,
    OP_XFORM,
};
use meowpuut_script::{ParamOverrides, ParamValue};

use crate::atlas::contrast_ratio;
use crate::cats::{CatId, CatPose};
use crate::fx::SHIFT;
use crate::grid::{MpzKeyContrast, MpzKeyRect};
use crate::registry::{program_index, render_view_mdl1, SceneError};
use crate::world::LayoutConfig;

/// Light-mode return plate: the vermilion deepened from `#C4402A` (4.17:1 under the paper legend) to
/// reach WCAG AA (4.67:1). Dark mode keeps `Colors::DARK.red` (paper legend already passes there).
const RETURN_PLATE_LIGHT: u32 = 0xB8_3A26;

/// The return key's plate fill (`0xRRGGBB`) under its paper legend.
pub const fn return_plate(dark: bool) -> u32 {
    if dark { Colors::DARK.red & 0xFF_FFFF } else { RETURN_PLATE_LIGHT }
}

/// WCAG AA for keycap legends, × 1000.
pub const LEGIBLE_MILLI: u32 = 4_500;
/// The keyboard host's `MDL1` budget: the composed list must validate against it.
pub const BUDGET: BudgetCfg = BudgetCfg::KEYBOARD_THEME;

/// Sample grid inside one key slot (columns × rows).
const SAMPLE_COLS: usize = 8;
const SAMPLE_ROWS: usize = 4;
/// Mask alpha steps: the plate's alpha is `k / MASK_STEPS` for the least `k` that reaches [`LEGIBLE_MILLI`].
const MASK_STEPS: u32 = 16;
/// One lap of the cats' stroll: walk out, sit, walk back, sit.
const LAP_MS: f64 = 16_000.0;
const SIT_MS: f64 = 2_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    /// The candidate bar alone (`LayoutConfig::KeyboardStrip` bar height).
    CandidateStrip,
    /// The whole keyboard: bar plus key rows.
    FullDeck,
}

/// One frame request. Coordinates are keyboard points.
#[derive(Clone, Debug)]
pub struct StripRequest<'a> {
    pub surface: Surface,
    /// A shipped `draw.field` slug (`hills` … `lunar`).
    pub scene: &'a str,
    pub width: f32,
    pub height: f32,
    /// The cats' ground line: y of their feet and the x span they stroll.
    pub lane_y: f32,
    pub lane_x0: f32,
    pub lane_x1: f32,
    pub cat_size: f32,
    pub dark: bool,
    pub reduce_motion: bool,
    pub clock_ms: f32,
    /// Key slots in this surface's coordinates (`Q24.8`).
    pub keys: &'a [MpzKeyRect],
}

impl<'a> StripRequest<'a> {
    /// The request for `surface` laid out by a `LayoutConfig::KeyboardStrip`.
    ///
    /// # Panics
    /// On a `WebHero` layout: the web hero is not a keyboard surface.
    pub fn from_layout(
        layout: &LayoutConfig,
        surface: Surface,
        scene: &'a str,
        keys: &'a [MpzKeyRect],
        dark: bool,
        reduce_motion: bool,
        clock_ms: f32,
    ) -> Self {
        let LayoutConfig::KeyboardStrip { width_milli, height_milli, bar_top_milli, bar_height_milli, .. } = *layout
        else {
            panic!("StripRequest::from_layout: {layout:?} is not a keyboard layout");
        };
        let milli = |v: i32| v as f32 / 1_000.0;
        let (w, bar_h) = (milli(width_milli), milli(bar_height_milli));
        let (height, lane_y) = match surface {
            Surface::CandidateStrip => (bar_h, bar_h - 2.0),
            Surface::FullDeck => (milli(height_milli), milli(bar_top_milli) + bar_h - 2.0),
        };
        let cat_size = (bar_h * 0.5).round();
        Self {
            surface,
            scene,
            width: w,
            height,
            lane_y,
            lane_x0: w * 0.55,
            lane_x1: w - cat_size,
            cat_size,
            dark,
            reduce_motion,
            clock_ms,
            keys,
        }
    }
}

/// A composed frame: the validated `MDL1` list and one contrast record per key slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StripFrame {
    pub mdl: Vec<u8>,
    pub contrasts: Vec<MpzKeyContrast>,
}

#[derive(Debug)]
pub enum StripError {
    /// The backdrop preset could not be evaluated for this request.
    Preset(SceneError),
    /// The composed list overran the keyboard budget; `dropped` ops were refused by the encoder.
    Budget { dropped: u32 },
    Invalid(ValidateError),
}

impl std::fmt::Display for StripError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Preset(e) => write!(f, "字景 strip preset: {e}"),
            Self::Budget { dropped } => write!(f, "字景 strip over the keyboard MDL1 budget ({dropped} ops dropped)"),
            Self::Invalid(e) => write!(f, "字景 strip MDL1 invalid: {e:?}"),
        }
    }
}

impl std::error::Error for StripError {}

/// Composes one frame of `req`.
pub fn compose(req: &StripRequest<'_>) -> Result<StripFrame, StripError> {
    let colors = if req.dark { Colors::DARK } else { Colors::LIGHT };
    let backdrop = bake_backdrop(req)?;
    let keyed: Vec<(MpzKeyContrast, u32)> = sample_backdrop(&backdrop, req.keys, colors.paper & 0xFF_FFFF)
        .into_iter()
        .zip(req.keys)
        .map(|(bg, key)| key_contrast(key, bg, colors, req.dark))
        .collect();

    let mut enc = Encoder::new(req.width, req.height, BUDGET);
    enc.append_list(&backdrop).map_err(StripError::Invalid)?;
    for (key, &(_, plate)) in req.keys.iter().zip(&keyed) {
        if key.role == 1 {
            let (x, y, w, h) = key_box(key);
            enc.rrect(x, y, w, h, (h * 0.2).min(8.0), (return_plate(req.dark) << 8) | 0xFF, FillOpts::default());
        } else if plate != 0 {
            let (x, y, w, h) = key_box(key);
            let alpha = (plate * 255 / MASK_STEPS) as u8;
            enc.rrect(x, y, w, h, (h * 0.2).min(8.0), (colors.paper << 8) | u32::from(alpha), FillOpts::default());
        }
    }
    for stamp in cat_stamps(req) {
        enc.cat(stamp.cat.mdl_who(), stamp.pose.mdl_pose(), cat_flags(CAT_STYLE_PIXEL, stamp.flip), stamp.cx, stamp.cy, req.cat_size, 0.0);
    }
    if enc.dropped_ops != 0 {
        return Err(StripError::Budget { dropped: enc.dropped_ops });
    }
    let mdl = enc.finish();
    validate(&mdl, BUDGET.max_bytes, BUDGET.max_ops).map_err(StripError::Invalid)?;
    Ok(StripFrame { mdl, contrasts: keyed.into_iter().map(|(c, _)| c).collect() })
}

fn bake_backdrop(req: &StripRequest<'_>) -> Result<Vec<u8>, StripError> {
    let id = match req.surface {
        Surface::CandidateStrip => "strip/candidate",
        Surface::FullDeck => "strip/deck",
    };
    let params = ParamOverrides { values: vec![("scene".into(), ParamValue::Choice(req.scene.into()))] };
    let env = ViewEnv {
        box_w: req.width,
        box_h: req.height,
        dark: req.dark,
        reduce_motion: req.reduce_motion,
        clock_ms: req.clock_ms,
        ..ViewEnv::default()
    };
    let i = program_index(id).expect("strip backdrops are registered");
    render_view_mdl1(i, env, &params, Some("backdrop")).map_err(StripError::Preset)
}

fn key_box(key: &MpzKeyRect) -> (f32, f32, f32, f32) {
    let q8 = |v: i32| v as f32 / 256.0;
    (q8(key.x_q8), q8(key.y_q8), q8(key.w_q8), q8(key.h_q8))
}

fn ratio_milli(a: u32, b: u32) -> u32 {
    ((i128::from(contrast_ratio(a, b)) * 1_000) >> SHIFT) as u32
}

/// `a` → `b` by `k / MASK_STEPS`, per channel, rounded (integer: identical on every host).
fn mix_rgb(a: u32, b: u32, k: u32) -> u32 {
    let ch = |s: u32| (((a >> s) & 0xFF) * (MASK_STEPS - k) + ((b >> s) & 0xFF) * k + MASK_STEPS / 2) / MASK_STEPS;
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

/// The contrast record of one key over backdrop `bg`, and the paper plate step it needs (0 = none).
/// Role 1 (accent/return) sits on its own [`return_plate`]; roles 0 and 2 read ink over the scene.
fn key_contrast(key: &MpzKeyRect, bg: u32, colors: Colors, dark: bool) -> (MpzKeyContrast, u32) {
    let (paper, ink) = (colors.paper & 0xFF_FFFF, colors.ink & 0xFF_FFFF);
    let (fg, region, effective, plate) = if key.role == 1 {
        (paper, ratio_milli(paper, bg), ratio_milli(paper, return_plate(dark)), 0)
    } else {
        let region = ratio_milli(ink, bg);
        let plate = if region >= LEGIBLE_MILLI {
            0
        } else {
            (1..=MASK_STEPS)
                .find(|&k| ratio_milli(ink, mix_rgb(bg, paper, k)) >= LEGIBLE_MILLI)
                .unwrap_or_else(|| panic!("key_contrast: ink {ink:06X} on paper {paper:06X} is below WCAG AA"))
        };
        (ink, region, ratio_milli(ink, mix_rgb(bg, paper, plate)), plate)
    };
    let c = MpzKeyContrast {
        bg_rgb: bg,
        fg_rgb: fg,
        effective_ratio_milli: effective,
        region_ratio_milli: region,
        legible: u8::from(effective >= LEGIBLE_MILLI),
        reserved: [0; 3],
    };
    (c, plate)
}

#[derive(Clone, Copy)]
struct PaintState {
    dx: f32,
    dy: f32,
    /// Group alpha, 0..=255.
    alpha: u32,
    erase: bool,
}

fn rd_f32(p: &[u8], at: usize) -> f32 {
    f32::from_le_bytes([p[at], p[at + 1], p[at + 2], p[at + 3]])
}

fn rd_u32(p: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([p[at], p[at + 1], p[at + 2], p[at + 3]])
}

/// Paints `rgb` at `alpha` (0..=255) over a sample, in integers.
fn over(dst: &mut u32, rgb: u32, alpha: u32) {
    let ch = |s: u32| ((((rgb >> s) & 0xFF) * alpha + ((*dst >> s) & 0xFF) * (255 - alpha) + 127) / 255) << s;
    *dst = ch(16) | ch(8) | ch(0);
}

/// The backdrop's colour averaged over each key slot: the list is replayed at a fixed grid of
/// points per key (the ops the backdrop presets lower to; any other op is a preset bug).
fn sample_backdrop(mdl: &[u8], keys: &[MpzKeyRect], erased: u32) -> Vec<u32> {
    let pts: Vec<(f32, f32)> = keys
        .iter()
        .flat_map(|k| {
            let (x, y, w, h) = key_box(k);
            (0..SAMPLE_ROWS).flat_map(move |r| {
                (0..SAMPLE_COLS).map(move |c| {
                    (x + w * (c as f32 + 0.5) / SAMPLE_COLS as f32, y + h * (r as f32 + 0.5) / SAMPLE_ROWS as f32)
                })
            })
        })
        .collect();
    let boxes: Vec<(f32, f32, f32, f32)> = keys
        .iter()
        .map(|k| {
            let (x, y, w, h) = key_box(k);
            (x, y, x + w, y + h)
        })
        .collect();
    let mut px = vec![erased; pts.len()];
    let (_, ops) = OpIter::new_checked(mdl, BUDGET.max_bytes, BUDGET.max_ops)
        .unwrap_or_else(|e| panic!("sample_backdrop: backdrop MDL1 failed validation: {e:?}"));
    let table = GlyphTable::builtin();
    let mut cur = PaintState { dx: 0.0, dy: 0.0, alpha: 255, erase: false };
    let mut stack = Vec::with_capacity(8);
    let paint = |px: &mut [u32], cur: &PaintState, x0: f32, y0: f32, x1: f32, y1: f32, rgba: u32, cover: u32| {
        let (x0, y0, x1, y1) = (x0 + cur.dx, y0 + cur.dy, x1 + cur.dx, y1 + cur.dy);
        let a = (rgba & 0xFF) * cur.alpha / 255 * cover / 255;
        const PER_KEY: usize = SAMPLE_COLS * SAMPLE_ROWS;
        for (k, &(kx0, ky0, kx1, ky1)) in boxes.iter().enumerate() {
            if kx1 <= x0 || kx0 >= x1 || ky1 <= y0 || ky0 >= y1 {
                continue;
            }
            for i in k * PER_KEY..(k + 1) * PER_KEY {
                let (sx, sy) = pts[i];
                if sx >= x0 && sx < x1 && sy >= y0 && sy < y1 {
                    if cur.erase {
                        px[i] = erased;
                    } else {
                        over(&mut px[i], rgba >> 8, a);
                    }
                }
            }
        }
    };
    for op in ops {
        let p = op.payload;
        match op.opcode {
            OP_CLEAR => paint(&mut px, &cur, f32::MIN, f32::MIN, f32::MAX, f32::MAX, rd_u32(p, 0), 255),
            OP_RECT => {
                assert_eq!(op.flags, 0, "sample_backdrop: RECT with fill flags {:#x} in a backdrop preset", op.flags);
                let (x, y, w, h) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_f32(p, 12));
                paint(&mut px, &cur, x, y, x + w, y + h, rd_u32(p, 16), 255);
            }
            OP_PUSH => stack.push(cur),
            OP_POP => cur = stack.pop().expect("validated MDL1 balances PUSH/POP"),
            OP_XFORM => {
                let m: [f32; 6] = std::array::from_fn(|i| rd_f32(p, 4 * i));
                assert!(m[..4] == [1.0, 0.0, 0.0, 1.0], "sample_backdrop: non-translation XFORM {m:?} in a backdrop preset");
                cur.dx += m[4];
                cur.dy += m[5];
            }
            OP_ALPHA => cur.alpha = cur.alpha * (rd_f32(p, 0).clamp(0.0, 1.0) * 255.0).round() as u32 / 255,
            OP_BLEND_MODE => {
                assert!(p[0] <= 1, "sample_backdrop: blend mode {} in a backdrop preset", p[0]);
                cur.erase = p[0] == 1;
            }
            OP_GLYPH_RUN => {
                let (size, ink, count) = (rd_f32(p, 0), rd_u32(p, 4), usize::from(u16::from_le_bytes([p[16], p[17]])));
                let half = size * 0.5;
                for g in p[24..24 + 12 * count].chunks_exact(12) {
                    let Some(glyph) = char::from_u32(rd_u32(g, 0)).and_then(|ch| table.get(ch)) else { continue };
                    // Area coverage of the glyph's ink over its 12 × 12 em box.
                    let cover = glyph.ink() * 255 / 144;
                    let (x, y) = (rd_f32(g, 4), rd_f32(g, 8));
                    paint(&mut px, &cur, x - half, y - half, x + half, y + half, ink, cover.min(255));
                }
            }
            OP_PIXEL_BITS => {
                let (x, y, s, color) = (rd_f32(p, 0), rd_f32(p, 4), rd_f32(p, 8), rd_u32(p, 12));
                let (cols, rows) = (usize::from(p[20]), usize::from(p[21]));
                for i in 0..cols * rows {
                    if p[24 + i / 8] & (0x80 >> (i % 8)) != 0 {
                        let (gx, gy) = (x + s * (i % cols) as f32, y + s * (i / cols) as f32);
                        paint(&mut px, &cur, gx, gy, gx + s, gy + s, color, 255);
                    }
                }
            }
            other => panic!("sample_backdrop: opcode {other:#04x} is not drawn by a 字景 backdrop preset"),
        }
    }
    px.chunks_exact(SAMPLE_COLS * SAMPLE_ROWS)
        .map(|s| {
            let n = s.len() as u32;
            let ch = |sh: u32| (s.iter().map(|&c| (c >> sh) & 0xFF).sum::<u32>() + n / 2) / n;
            (ch(16) << 16) | (ch(8) << 8) | ch(0)
        })
        .collect()
}

/// One `CAT` op: which cat, how it stands and where its canvas centre is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CatStamp {
    pub cat: CatId,
    pub pose: CatPose,
    pub flip: bool,
    pub cx: f32,
    pub cy: f32,
}

/// The two cats at `req.clock_ms`: 莫莫 leads the stroll out along the lane, 米米莫 keeps a step behind
/// her, and at the far end 米米莫 loafs while 莫莫 sits looking on. Reduce Motion seats them at the start.
pub fn cat_stamps(req: &StripRequest<'_>) -> [CatStamp; 2] {
    let size = req.cat_size;
    let gap = size * 1.15;
    let (start, end) = (req.lane_x0 + gap, req.lane_x1.max(req.lane_x0 + gap));
    let walk_ms = (LAP_MS - 2.0 * SIT_MS) / 2.0;
    let t = if req.reduce_motion { LAP_MS - SIT_MS } else { f64::from(req.clock_ms).rem_euclid(LAP_MS) };
    let span = f64::from(end - start);
    let (lead, walking, back, far) = if t < walk_ms {
        (span * t / walk_ms, true, false, false)
    } else if t < walk_ms + SIT_MS {
        (span, false, false, true)
    } else if t < 2.0 * walk_ms + SIT_MS {
        (span * (1.0 - (t - walk_ms - SIT_MS) / walk_ms), true, true, false)
    } else {
        (0.0, false, false, false)
    };
    let momo_x = start + lead as f32;
    let cy = req.lane_y - size * 0.5;
    let pose = |cat: CatId| match (walking, far, cat) {
        (true, _, _) => CatPose::WalkA,
        (false, true, CatId::Mimi) => CatPose::Loaf,
        _ => CatPose::Sit,
    };
    [
        CatStamp { cat: CatId::Momo, pose: pose(CatId::Momo), flip: back, cx: momo_x, cy },
        CatStamp { cat: CatId::Mimi, pose: pose(CatId::Mimi), flip: back, cx: momo_x - gap, cy },
    ]
}
