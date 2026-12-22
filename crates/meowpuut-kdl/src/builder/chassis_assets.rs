//! Surface image assets (`leftEnd`, `rightEnd`, `spaceMark` in Segment C; `motionBg` in Segment D).
//!
//! References live in `ThemeModel.assets` (THM `ASST`) and draw via `IMAGE_DEF (0x4E)` + `IMAGE (0x4D)`.

use meowpuut_script::host::HostId;
use meowpuut_script::limits;

use super::ugc::Words;
use super::*;

const MAX_END_PT: f32 = 64.0;
const MAX_MARK_PT: f32 = 32.0;
const FIRST_PIECE_SLOT: u8 = 4;

/// A sized image decoration (`leftEnd`, `rightEnd`, `spaceMark`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ImagePiece {
    pub sha256: [u8; 32],
    pub w_pt: f32,
    pub h_pt: f32,
    pub w_px: u16,
    pub h_px: u16,
    /// Fallback MDL1 image slot (`4..20`) when not bound in `layout.images`.
    pub slot: u8,
}

/// Animated deck background (`surface { motionBg }`): a `gif` or `webp` the host decodes as a stream, two frames resident
/// at most (M0 `ANDROID.md` §5: +1.3-1.8 MiB where an unrolled atlas is 8). Core names the asset (its hash, in `ASST`),
/// where it is drawn, the scrim over it, and the frame it rests on; it never unrolls the frames into a sheet.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MotionBg {
    pub sha256: [u8; 32],
    pub kind: String,
    pub scrim_opacity: f32,
    /// The frame it holds on under Reduce Motion, the lite tier and a sensitive field.
    pub rest_frame: u8,
    /// The author's declared frames a second and the largest luminance step between two frames (0..1): shown to the
    /// author beside what the compiler measured, never judged (a stranger's theme can say anything).
    pub fps: Option<f32>,
    pub delta: Option<f32>,
    /// One decoded frame.
    pub w_px: u16,
    pub h_px: u16,
    /// The `rest_frame`, decoded when the main app compiled the theme and stored as an ordinary still image (an `ASST`
    /// kind 0 entry): what a theme that must stand still (Reduce Motion, the lite tier, a sensitive field) draws, so
    /// no host ever has to pick a frame out of an animation. `None` before a compile has decoded the asset.
    pub rest_still: Option<RestStill>,
}

/// The still image of a `motionBg`'s rest frame: its id (`host::pixel_id` of the decoded pixels) and size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RestStill {
    pub sha256: [u8; 32],
    pub w_px: u16,
    pub h_px: u16,
}

/// Parses `img:<64 lowercase hex>` into its 32-byte digest.
pub(crate) fn parse_img_sha(tok: &str) -> Option<[u8; 32]> {
    let hex = tok.strip_prefix("img:")?;
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

fn parse_dim_u16(w: &mut Words<'_>, what: &'static str) -> Result<u16, LineProblem> {
    let tok = w.value(what)?;
    let v: u32 = tok.parse().map_err(|_| LineProblem::UnknownValue(tok.into()))?;
    if v == 0 || v > limits::IMAGE_MAX_SIDE {
        return Err(LineProblem::UnknownValue(tok.into()));
    }
    Ok(v as u16)
}

fn parse_pt(w: &mut Words<'_>, what: &'static str, max_pt: f32) -> Result<f32, LineProblem> {
    let tok = w.value(what)?;
    let s = tok.trim().strip_suffix("pt").or_else(|| tok.trim().strip_suffix("px")).unwrap_or(tok.trim());
    let v: f32 = s.parse().map_err(|_| LineProblem::UnknownValue(tok.into()))?;
    if !v.is_finite() || v < 1.0 || v > max_pt {
        return Err(LineProblem::UnknownValue(tok.into()));
    }
    Ok(v)
}

impl ThemeModel {
    /// Allocates or reuses an `ASST` `kind = 0` image entry for `sha256`.
    pub(crate) fn register_image_asset(&mut self, sha256: [u8; 32], w_px: u16, h_px: u16) -> Result<u8, LineProblem> {
        if let Some(existing) = self.assets.iter_mut().find(|a| a.kind == 0 && a.sha256 == sha256) {
            if existing.w_px == 0 && w_px > 0 {
                existing.w_px = w_px;
                existing.h_px = h_px;
            }
            return Ok(existing.slot);
        }
        let used: u32 = self.assets.iter().filter(|a| a.kind == 0).fold(0u32, |m, a| m | (1u32 << a.slot));
        let slot = (FIRST_PIECE_SLOT..IMAGE_SLOTS_V3 as u8)
            .find(|&s| used & (1u32 << s) == 0)
            .ok_or_else(|| LineProblem::UnknownValue("more than 16 image assets".into()))?;
        self.assets.push(model::AssetRef { kind: 0, slot, byte_len: 0, w_px, h_px, sha256 });
        Ok(slot)
    }

    /// Parses `img:<64hex> size <w> <h> [px <w_px> <h_px>]` (or `none`).
    pub(crate) fn apply_image_piece(&mut self, w: &mut Words<'_>, what: &'static str, max_pt: f32) -> Result<Option<ImagePiece>, LineProblem> {
        let first = w.value(what)?;
        if matches!(first, "none" | "off") {
            return Ok(None);
        }
        let sha256 = parse_img_sha(first).ok_or_else(|| LineProblem::UnknownValue(first.into()))?;
        let (mut size, mut px) = (None, (0u16, 0u16));
        while let Some(word) = w.next() {
            match word {
                "size" => size = Some((parse_pt(w, "size", max_pt)?, parse_pt(w, "size", max_pt)?)),
                "px" => px = (parse_dim_u16(w, "px")?, parse_dim_u16(w, "px")?),
                other => return Err(LineProblem::UnknownValue(other.into())),
            }
        }
        let (w_pt, h_pt) = size.ok_or(LineProblem::MissingValue("size"))?;
        let slot = self.register_image_asset(sha256, px.0, px.1)?;
        Ok(Some(ImagePiece { sha256, w_pt, h_pt, w_px: px.0, h_px: px.1, slot }))
    }

    /// Parses `motionBg: img:<64hex> [gif|webp] [scrim <0..85%>] [rest <frame>] [fps <1..60>] [delta <0..100%>] px <W> <H>`
/// (or `none` / `off`). `px` is one decoded frame (longest side 480).
    pub(crate) fn apply_motion_bg(&mut self, w: &mut Words<'_>, later: &mut Vec<&'static str>) -> Result<(), LineProblem> {
        let first = w.value("motionBg")?;
        if matches!(first, "none" | "off") {
            self.motion_bg = None;
            return Ok(());
        }
        let sha256 = parse_img_sha(first).ok_or_else(|| LineProblem::UnknownValue(first.into()))?;
        let (mut kind, mut scrim_opacity, mut rest_frame) = ("gif".to_string(), 0.25f32, 0u8);
        let (mut fps, mut delta, mut px) = (None, None, (0u16, 0u16));
        while let Some(word) = w.next() {
            match word {
                "gif" | "webp" => kind = word.to_string(),
                "scrim" => scrim_opacity = parse_pct_or_frac_clamped(w.value("scrim")?, 0.85)?,
                "rest" => rest_frame = w.value("rest")?.parse().map_err(|_| LineProblem::UnknownValue("rest".into()))?,
                "fps" => {
                    let tok = w.value("fps")?;
                    let v: f32 = tok.parse().map_err(|_| LineProblem::UnknownValue(tok.into()))?;
                    if !v.is_finite() || !(1.0..=60.0).contains(&v) {
                        return Err(LineProblem::UnknownValue(tok.into()));
                    }
                    fps = Some(v);
                }
                "delta" => delta = Some(parse_pct_or_frac_clamped(w.value("delta")?, 1.0)?),
                "px" => px = (parse_dim_raw(w.value("px")?)?, parse_dim_raw(w.value("px")?)?),
                other => return Err(LineProblem::UnknownValue(other.into())),
            }
        }
        if px.0 == 0 || px.1 == 0 {
            return Err(LineProblem::MissingValue("px"));
        }
        if u32::from(px.0).max(u32::from(px.1)) > limits::STREAM_IMAGE_MAX_SIDE {
            later.push("motionBg frame is longer than 480 px: the host keeps two decoded frames and will not stream it");
        }
        if !self.assets.iter().any(|a| a.kind == 3 && a.sha256 == sha256) {
            self.assets.push(model::AssetRef { kind: 3, slot: 0, byte_len: 0, w_px: px.0, h_px: px.1, sha256 });
        }
        self.motion_bg = Some(MotionBg { sha256, kind, scrim_opacity, rest_frame, fps, delta, w_px: px.0, h_px: px.1, rest_still: None });
        Ok(())
    }
}

fn parse_pct_or_frac_clamped(tok: &str, max: f32) -> Result<f32, LineProblem> {
    // `f32::parse` takes `nan` and `inf`: a NaN clamps to NaN and passes every comparison the gates make
    let v = super::ugc::parse_pct_or_frac(tok).filter(|v| v.is_finite()).ok_or_else(|| LineProblem::UnknownValue(tok.into()))?;
    Ok(v.clamp(0.0, max))
}

fn parse_dim_raw(tok: &str) -> Result<u16, LineProblem> {
    let v: u16 = tok.parse().map_err(|_| LineProblem::UnknownValue(tok.into()))?;
    if v == 0 {
        return Err(LineProblem::UnknownValue(tok.into()));
    }
    Ok(v)
}

pub(crate) fn assets_use_v3(tm: &ThemeModel) -> bool {
    tm.motion_bg.is_some()
        || [&tm.left_end, &tm.right_end, &tm.space_mark]
            .into_iter()
            .flatten()
            .any(|p| p.slot >= FIRST_PIECE_SLOT && p.w_px > 0 && p.h_px > 0)
}

fn resolve_piece_slot(piece: &ImagePiece, layout: &LayoutState, extra_decoded: &mut u64) -> Option<(u16, u16, u16)> {
    let budget = u64::from(HostId::KeyboardTheme.profile().budgets.image_bytes);
    if let Some(s) = layout.images.slots().iter().find(|s| s.sha256 == piece.sha256) {
        return (s.present && s.width_px > 0 && s.height_px > 0).then_some((s.slot, s.width_px, s.height_px));
    }
    if piece.w_px == 0 || piece.h_px == 0 {
        return None;
    }
    if u32::from(piece.w_px) > limits::IMAGE_MAX_SIDE || u32::from(piece.h_px) > limits::IMAGE_MAX_SIDE {
        return None;
    }
    let bytes = u64::from(piece.w_px) * u64::from(piece.h_px) * 4;
    if layout.images.total_decoded_bytes().saturating_add(*extra_decoded).saturating_add(bytes) > budget {
        return None;
    }
    *extra_decoded += bytes;
    Some((u16::from(piece.slot), piece.w_px, piece.h_px))
}

/// Candidate-bar end ornaments (`leftEnd` / `rightEnd`), matching iOS `FestivalEndsLayout.place`.
pub(crate) fn emit_bar_ends(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState, chev_x: f32) {
    // The static snapshot is MDL1 v2, and `IMAGE_DEF` / `IMAGE` are version 3: it has no ends, as it has no motionBg.
    if layout.opaque || layout.high_contrast || tm.v2_snapshot || (tm.left_end.is_none() && tm.right_end.is_none()) {
        return;
    }
    let (bx, by, bw, bh) = (layout.bar_x, layout.bar_y, layout.bar_w, layout.bar_h);
    let (band_top, band_bottom) = match glass_shape_name(tm, layout) {
        "wave" => (0.065 * bh, bh * 0.935),
        "cloud" => (0.16 * bh, bh),
        _ => (0.0, bh),
    };
    let tallest = band_bottom - band_top;
    if tallest <= 0.0 {
        return;
    }
    let bottom = by + band_bottom + 1.0;
    let left_bound = layout.candidates.iter().map(|c| c.x).fold(f32::INFINITY, f32::min);
    let left_bound = if left_bound.is_finite() { left_bound } else { bx + bw * 0.5 };
    let right_bound = chev_x + 17.5 * 0.5;
    let mut extra_decoded = 0u64;

    if let Some(piece) = &tm.left_end {
        let start = (bx - 10.0).max(1.0);
        let k = (tallest / piece.h_pt).min((left_bound - 2.0 - start) / piece.w_pt);
        if k > 0.0 && piece.h_pt * k >= 0.6 * tallest {
            if let Some((slot, w_px, h_px)) = resolve_piece_slot(piece, layout, &mut extra_decoded) {
                let (w, h) = (piece.w_pt * k, piece.h_pt * k);
                if enc.image_def(slot, w_px, h_px, piece.sha256) {
                    enc.image(slot, ImageFit::Contain, ImageSampling::Linear, start, bottom - h, w, h, [0.0, 0.0, 1.0, 1.0], 1.0, 0.0);
                }
            }
        }
    }
    if let Some(piece) = &tm.right_end {
        let end = (bx + bw + 4.0).min(layout.view_w - 1.0);
        let k = (tallest / piece.h_pt).min((end - right_bound - 2.0) / piece.w_pt);
        if k > 0.0 && piece.h_pt * k >= 0.6 * tallest {
            if let Some((slot, w_px, h_px)) = resolve_piece_slot(piece, layout, &mut extra_decoded) {
                let (w, h) = (piece.w_pt * k, piece.h_pt * k);
                if enc.image_def(slot, w_px, h_px, piece.sha256) {
                    enc.image(slot, ImageFit::Contain, ImageSampling::Linear, end - w, bottom - h, w, h, [0.0, 0.0, 1.0, 1.0], 1.0, 0.0);
                }
            }
        }
    }
}

fn prior_piece_decoded_bytes(tm: &ThemeModel, layout: &LayoutState, target_sha: [u8; 32]) -> u64 {
    let mut total = 0u64;
    let mut seen = Vec::new();
    for piece in [&tm.left_end, &tm.right_end].into_iter().flatten() {
        if piece.sha256 == target_sha || seen.contains(&piece.sha256) {
            continue;
        }
        seen.push(piece.sha256);
        if layout.images.slots().iter().any(|s| s.sha256 == piece.sha256) {
            continue;
        }
        if piece.w_px > 0 && piece.h_px > 0 {
            total = total.saturating_add(u64::from(piece.w_px) * u64::from(piece.h_px) * 4);
        }
    }
    total
}

/// Space-bar badge (`spaceMark`), matching iOS `KeyboardKeysView` (`x + 9`, centred vertically, hidden when `< 124 pt`
/// or when the badge would collide with the space legend).
pub(crate) fn emit_space_mark(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState) -> bool {
    // Not in the static snapshot (MDL1 v2), as [`emit_bar_ends`].
    let Some(piece) = tm.space_mark.as_ref().filter(|_| !tm.v2_snapshot) else { return false };
    let mut extra_decoded = prior_piece_decoded_bytes(tm, layout, piece.sha256);
    let Some((slot, w_px, h_px)) = resolve_piece_slot(piece, layout, &mut extra_decoded) else {
        return false;
    };
    let mut drawn = false;
    let alpha = if layout.opaque { 1.0 } else { 0.92 };
    for k in layout.keys.iter().filter(|k| k.role == KeyRole::Space) {
        if k.w < 124.0 || k.h < 22.0 {
            continue;
        }
        let label_pt = if k.label_pt > 0.0 { k.label_pt } else { 15.0 } * tm.utility_scale;
        let label_w = k.label.chars().count() as f32 * label_pt * 0.65;
        if (k.w - label_w) * 0.5 < 9.0 + piece.w_pt + 4.0 {
            continue;
        }
        let cy = k.y + k.h * 0.5;
        if enc.image_def(slot, w_px, h_px, piece.sha256)
            && enc.image(slot, ImageFit::Contain, ImageSampling::Linear, k.x + 9.0, cy - piece.h_pt * 0.5, piece.w_pt, piece.h_pt, [0.0, 0.0, 1.0, 1.0], alpha, 0.0)
        {
            drawn = true;
        }
    }
    drawn
}

fn free_motion_slot(tm: &ThemeModel, layout: &LayoutState) -> Option<u16> {
    let mut used = 0u32;
    for s in layout.images.slots() {
        used |= 1u32 << s.slot;
    }
    for a in tm.assets.iter().filter(|a| a.kind == 0) {
        used |= 1u32 << a.slot;
    }
    (FIRST_PIECE_SLOT..IMAGE_SLOTS_V3 as u8).rev().find(|&s| used & (1u32 << s) == 0).map(u16::from)
}

/// `motionBg`: one `IMAGE` over the deck and the dark scrim. Playing, it is an `IMAGE_DEF` of kind 1: the host streams the
/// frames, two resident at most, and nothing is unrolled here. A theme that must stand still (Reduce Motion, the lite tier,
/// a sensitive field) names the rest frame's own still image instead (an ordinary kind 0 `IMAGE_DEF`, decoded when the
/// main app compiled the theme): no host ever has to pick a frame out of an animation. Before a compile has made that
/// still (a build straight from source), a theme that must stand still draws no background image.
/// Returns `true` when it plays.
pub(crate) fn emit_motion_bg(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState, deck_r: f32, deck_shape: ShapeKind) -> bool {
    // The static snapshot is a list the old replayers draw (MDL1 v2): a streamed image is version 3, so it has none.
    if layout.opaque || tm.v2_snapshot {
        return false;
    }
    let Some(m) = &tm.motion_bg else { return false };
    if u32::from(m.w_px).max(u32::from(m.h_px)) > limits::STREAM_IMAGE_MAX_SIDE {
        return false;
    }
    let held = layout.reduce_motion || layout.effects_tier == 0 || layout.sensitive;
    let (w, h) = (layout.view_w, layout.view_h);
    let drawn = if held {
        let Some(still) = m.rest_still else { return false };
        let slot = match layout.images.slots().iter().find(|s| s.sha256 == still.sha256) {
            Some(s) if s.present => u16::from(s.slot),
            Some(_) => return false,
            None => match tm.assets.iter().find(|a| a.kind == 0 && a.sha256 == still.sha256) {
                Some(a) => u16::from(a.slot),
                None => return false,
            },
        };
        enc.image_def(slot, still.w_px, still.h_px, still.sha256)
            && enc.image(slot, ImageFit::Cover, ImageSampling::Linear, 0.0, 0.0, w, h, [0.0, 0.0, 1.0, 1.0], 1.0, deck_r)
    } else {
        let slot = match layout.images.slots().iter().find(|s| s.sha256 == m.sha256) {
            Some(s) if s.present => u16::from(s.slot),
            Some(_) => return false,
            None => match free_motion_slot(tm, layout) {
                Some(slot) => slot,
                None => return false,
            },
        };
        enc.image_def_stream(slot, m.w_px, m.h_px, m.sha256)
            && enc.image(slot, ImageFit::Cover, ImageSampling::Linear, 0.0, 0.0, w, h, [0.0, 0.0, 1.0, 1.0], 1.0, deck_r)
    };
    if drawn && m.scrim_opacity > 0.0 {
        enc.silhouette(0.0, 0.0, w, h, deck_r, with_alpha(BLACK, m.scrim_opacity), 0.0, 0.0, 0.0, deck_shape, 0);
    }
    drawn && !held
}

pub(crate) fn max_end_pt() -> f32 {
    MAX_END_PT
}

pub(crate) fn max_mark_pt() -> f32 {
    MAX_MARK_PT
}

#[cfg(test)]
mod tests {
    use super::*;
    use meowpuut_script::drawlist::{OpIter, OP_IMAGE, OP_IMAGE_DEF};
    use meowpuut_script::host::{ImageMeta, ImageSlotTable};
    use meowpuut_script::ParamOverrides;

    const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const SHA_C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

    fn space_key(w: f32) -> KeyMetric {
        KeyMetric {
            id: "space".into(),
            label: "Space".into(),
            hint: String::new(),
            pinyin_hint: String::new(),
            x: 60.0,
            y: 220.0,
            w,
            h: 44.0,
            corner_radius: 8.5,
            row: 3,
            col: 2,
            role: KeyRole::Space,
            icon_id: 0,
            has_menu_dot: false,
            dimmed: false,
            label_pt: 0.0,
        }
    }

    fn theme_src(px_suffix: &str) -> String {
        format!(
            "@meow 8.0 for keyboard.theme
surface {{
  cats: hidden
  leftEnd: img:{SHA_A} size 20 36{px_suffix}
  rightEnd: img:{SHA_B} size 12 36{px_suffix}
  spaceMark: img:{SHA_C} size 18 18{px_suffix}
}}
palette light {{
  deck: #102040
  keys: #F3F6FA text #1B2733
}}
"
        )
    }

    #[test]
    fn missing_images_draw_nothing_and_do_not_fail() {
        let layout = LayoutState {
            view_w: 402.0,
            view_h: 297.0,
            keys: vec![space_key(200.0)],
            candidates: vec![CandidateItem { text: "a".into(), x: 80.0, y: 40.0, w: 40.0, h: 32.0, selected: true, secondary: false }],
            ..LayoutState::default()
        };
        let bytes = build_keyboard(ThemeSource::Meow { source: &theme_src(""), params: &ParamOverrides::default() }, &layout).expect("builds");
        let (_, ops) = OpIter::new_checked(&bytes, 1 << 20, u16::MAX).expect("valid");
        assert!(!ops.into_iter().any(|op| matches!(op.opcode, OP_IMAGE | OP_IMAGE_DEF)));
    }

    #[test]
    fn px_pieces_emit_image_def_before_image_in_v3_and_respect_space_and_budget() {
        let mut layout = LayoutState {
            view_w: 402.0,
            view_h: 297.0,
            keys: vec![space_key(200.0)],
            candidates: vec![CandidateItem { text: "a".into(), x: 40.0, y: 40.0, w: 40.0, h: 32.0, selected: true, secondary: false }],
            ..LayoutState::default()
        };
        let bytes = build_keyboard(ThemeSource::Meow { source: &theme_src(" px 64 64"), params: &ParamOverrides::default() }, &layout).expect("builds");
        validate_with_max_version(&bytes, 1 << 20, u16::MAX, VERSION_V3).expect("v3 valid");
        let (_, ops) = OpIter::new_checked(&bytes, 1 << 20, u16::MAX).expect("valid");
        let mut defs = 0usize;
        let mut imgs = 0usize;
        for op in ops {
            if op.opcode == OP_IMAGE_DEF {
                defs += 1;
            } else if op.opcode == OP_IMAGE {
                imgs += 1;
                assert!(defs >= imgs, "IMAGE_DEF must precede IMAGE");
            }
        }
        assert_eq!((defs, imgs), (3, 3));

        // Narrow space bar (< 124 pt) hides spaceMark.
        layout.keys = vec![space_key(100.0)];
        let narrow = build_keyboard(ThemeSource::Meow { source: &theme_src(" px 64 64"), params: &ParamOverrides::default() }, &layout).expect("builds");
        let (_, ops) = OpIter::new_checked(&narrow, 1 << 20, u16::MAX).expect("valid");
        assert_eq!(ops.into_iter().filter(|op| op.opcode == OP_IMAGE).count(), 2);

        // Wide rightEnd (24x38 in ~16 pt trailing gap) scales below 60% bar height and is omitted.
        let wide_end = theme_src(" px 64 64").replace("size 12 36", "size 24 38");
        let skipped_end = build_keyboard(ThemeSource::Meow { source: &wide_end, params: &ParamOverrides::default() }, &layout).expect("builds");
        let (_, ops) = OpIter::new_checked(&skipped_end, 1 << 20, u16::MAX).expect("valid");
        assert_eq!(ops.into_iter().filter(|op| op.opcode == OP_IMAGE).count(), 1);

        // Over 6 MiB image budget skips oversized piece cleanly.
        let huge = theme_src(" px 1500 1500");
        let over = build_keyboard(ThemeSource::Meow { source: &huge, params: &ParamOverrides::default() }, &layout).expect("builds");
        let (_, ops) = OpIter::new_checked(&over, 1 << 20, u16::MAX).expect("valid");
        assert_eq!(ops.into_iter().filter(|op| op.opcode == OP_IMAGE).count(), 0);
    }

    #[test]
    fn host_bound_image_slots_draw_without_px_in_source() {
        let ids = [format!("img:{SHA_A}"), format!("img:{SHA_B}"), format!("img:{SHA_C}")];
        let table = ImageSlotTable::resolve(HostId::KeyboardTheme, &ids, |id| {
            let sha256 = parse_img_sha(id)?;
            Some(ImageMeta { width_px: 48, height_px: 48, sha256 })
        })
        .expect("resolves");
        let layout = LayoutState {
            view_w: 402.0,
            view_h: 297.0,
            keys: vec![space_key(200.0)],
            candidates: vec![CandidateItem { text: "a".into(), x: 40.0, y: 40.0, w: 40.0, h: 32.0, selected: true, secondary: false }],
            images: table,
            ..LayoutState::default()
        };
        let bytes = build_keyboard(ThemeSource::Meow { source: &theme_src(""), params: &ParamOverrides::default() }, &layout).expect("builds");
        let (_, ops) = OpIter::new_checked(&bytes, 1 << 20, u16::MAX).expect("valid");
        assert_eq!(ops.into_iter().filter(|op| op.opcode == OP_IMAGE).count(), 3);
    }

    #[test]
    fn pieces_register_asst_entries_and_round_trip_through_modl() {
        let src = theme_src(" px 48 48");
        let env = meowpuut_script::drawlist::view_eval::ViewEnv::default();
        let bake = meowpuut_script::bake_theme_for_kdl(&src, &ParamOverrides::default(), &env).expect("bakes").value;
        let tm = ThemeModel::from_expanded(&bake.expanded, bake.shaders, bake.backdrop_mdl, bake.overlay_mdl).expect("builds model");
        assert_eq!(tm.assets.iter().filter(|a| a.kind == 0).count(), 3);
        let encoded = crate::builder::modl::encode(&crate::builder::modl::Modl {
            model: tm.clone(),
            views: None,
            views_use_clock: false,
            boxes: Vec::new(),
            blobs: Vec::new(),
        });
        let decoded = crate::builder::modl::decode(&encoded).expect("decodes");
        assert_eq!((&decoded.model.left_end, &decoded.model.right_end, &decoded.model.space_mark), (&tm.left_end, &tm.right_end, &tm.space_mark));
    }

    const MOTION: &str = "surface {
  cats: hidden
  motionBg: img:AAAA webp scrim 35% rest 2 fps 12 delta 4% px 480 300
}
palette light {
  deck: #102040
  keys: #F3F6FA text #1B2733
}
";

    fn motion_src(line_tail: &str) -> String {
        format!("@meow 8.0 for keyboard.theme\n{}", MOTION.replace("img:AAAA", &format!("img:{SHA_A}")).replace("webp scrim 35% rest 2 fps 12 delta 4% px 480 300", line_tail))
    }

    fn stream_ops(layout: &LayoutState, src: &str) -> (Vec<u8>, Vec<(u8, Vec<u8>)>) {
        use meowpuut_script::drawlist::OpIter;
        let mdl = build_keyboard(ThemeSource::Meow { source: src, params: &ParamOverrides::default() }, layout).expect("builds");
        let (_, it) = OpIter::new_checked(&mdl, 1 << 20, u16::MAX).expect("valid");
        let ops = it.map(|o| (o.opcode, o.payload.to_vec())).collect();
        (mdl, ops)
    }

    /// `motionBg` is one streamed `IMAGE_DEF` (kind 1), one `IMAGE` of the whole frame and the scrim: no atlas, no
    /// `TIMELINE`. A theme that must stand still names the rest frame's own still image (kind 0) instead, and before a
    /// compile has made that still it draws no background image.
    #[test]
    fn motion_bg_is_a_streamed_image_and_stands_still_on_a_still_image() {
        use meowpuut_script::drawlist::{OP_SILHOUETTE, OP_TIMELINE};
        let src = motion_src("webp scrim 35% rest 2 fps 12 delta 4% px 480 300");
        let def = |ops: &[(u8, Vec<u8>)]| {
            let d = ops.iter().find(|(op, _)| *op == OP_IMAGE_DEF).expect("IMAGE_DEF");
            (u16::from_le_bytes([d.1[0], d.1[1]]), u16::from_le_bytes([d.1[2], d.1[3]]), u16::from_le_bytes([d.1[4], d.1[5]]), u16::from_le_bytes([d.1[6], d.1[7]]), d.1[8..40].to_vec())
        };
        let (mdl, ops) = stream_ops(&LayoutState { effects_tier: 2, ..LayoutState::default() }, &src);
        validate_with_max_version(&mdl, 1 << 20, u16::MAX, VERSION_V3).expect("v3 valid");
        assert_eq!(ops.iter().filter(|(op, _)| *op == OP_IMAGE_DEF).count(), 1);
        assert_eq!(ops.iter().filter(|(op, _)| *op == OP_IMAGE).count(), 1);
        assert!(!ops.iter().any(|(op, _)| *op == OP_TIMELINE), "no imageFrame timeline over an atlas");
        let (_, w, h, kind, _) = def(&ops);
        assert_eq!((w, h, kind), (480, 300, 1));
        let img = ops.iter().find(|(op, _)| *op == OP_IMAGE).unwrap();
        let f = |at: usize| f32::from_le_bytes(img.1[at..at + 4].try_into().unwrap());
        assert_eq!([f(20), f(24), f(28), f(32)], [0.0, 0.0, 1.0, 1.0], "the whole frame");
        let img_pos = ops.iter().position(|(op, _)| *op == OP_IMAGE).unwrap();
        assert!(ops[img_pos + 1..].iter().any(|(op, _)| *op == OP_SILHOUETTE), "the scrim");

        let held = [
            LayoutState { reduce_motion: true, ..LayoutState::default() },
            LayoutState { effects_tier: 0, ..LayoutState::default() },
            LayoutState { sensitive: true, effects_tier: 2, ..LayoutState::default() },
        ];
        // from source alone there is no still yet: nothing streams and no image is drawn
        for layout in &held {
            let (_, ops) = stream_ops(layout, &src);
            assert!(!ops.iter().any(|(op, _)| *op == OP_IMAGE_DEF || *op == OP_IMAGE));
        }
        // with the still a compile made, every held layout draws it as a kind 0 image of its own id and size
        let env = meowpuut_script::drawlist::view_eval::ViewEnv::default();
        let bake = meowpuut_script::bake_theme_for_kdl(&src, &ParamOverrides::default(), &env).expect("bakes").value;
        let mut tm = ThemeModel::from_expanded(&bake.expanded, bake.shaders, bake.backdrop_mdl, bake.overlay_mdl).expect("model");
        let still = RestStill { sha256: [0x5E; 32], w_px: 240, h_px: 150 };
        let slot = tm.register_image_asset(still.sha256, still.w_px, still.h_px).expect("a slot");
        tm.motion_bg.as_mut().expect("motionBg").rest_still = Some(still);
        for layout in &held {
            let mdl = crate::builder::emit::emit_keyboard(&tm, layout, None, None);
            let (_, it) = meowpuut_script::drawlist::OpIter::new_checked(&mdl, 1 << 20, u16::MAX).expect("valid");
            let ops: Vec<(u8, Vec<u8>)> = it.map(|o| (o.opcode, o.payload.to_vec())).collect();
            let (s, w, h, kind, sha) = def(&ops);
            assert_eq!((s, w, h, kind, sha.as_slice()), (u16::from(slot), 240, 150, 0, &[0x5E; 32][..]), "a still image, not a frame of the stream");
            assert_eq!(ops.iter().filter(|(op, _)| *op == OP_IMAGE).count(), 1);
        }
    }

    /// A frame past 480 px is refused as undrawn (the host keeps two decoded frames): no `IMAGE_DEF`.
    #[test]
    fn a_motion_bg_frame_past_480_px_is_not_streamed() {
        let src = motion_src("webp fps 12 delta 4% px 960 600");
        let built = build_keyboard_noting(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &LayoutState::default()).expect("builds");
        assert!(built.undrawn.iter().any(|u| u.why.contains("480 px")), "{:?}", built.undrawn);
        let (_, it) = OpIter::new_checked(&built.mdl, 1 << 20, u16::MAX).expect("valid");
        assert!(!it.into_iter().any(|o| o.opcode == OP_IMAGE_DEF));
    }

    #[test]
    fn motion_bg_round_trips_through_modl_and_asst() {
        let src = motion_src("gif fps 8 delta 5% px 320 200");
        let env = meowpuut_script::drawlist::view_eval::ViewEnv::default();
        let bake = meowpuut_script::bake_theme_for_kdl(&src, &ParamOverrides::default(), &env).expect("bakes").value;
        let tm = ThemeModel::from_expanded(&bake.expanded, bake.shaders, bake.backdrop_mdl, bake.overlay_mdl).expect("model");
        assert!(tm.assets.iter().any(|a| a.kind == 3 && a.slot == 0 && a.w_px == 320 && a.h_px == 200));
        let enc_m = crate::builder::modl::encode(&crate::builder::modl::Modl { model: tm.clone(), views: None, views_use_clock: false, boxes: Vec::new(), blobs: Vec::new() });
        let dec_m = crate::builder::modl::decode(&enc_m).expect("decodes");
        assert_eq!(dec_m.model.motion_bg, tm.motion_bg);
    }
}
