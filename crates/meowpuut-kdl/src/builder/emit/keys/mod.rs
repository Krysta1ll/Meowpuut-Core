//! Region 2, the keys: each keycap's face, rim and legend.

use super::*;

mod fx;
mod open;
mod place;
mod sculpt;
mod spatial;
mod view;

pub(crate) use fx::*;
pub(crate) use open::*;
use sculpt::*;
use spatial::*;

/// The order a page's keys are drawn in: ascending z, slot order within one z (a page with no turns: slot order).
pub(crate) fn draw_order(layout: &LayoutState) -> Vec<usize> {
    let mut order: Vec<usize> = (0..layout.keys.len()).collect();
    if !layout.key_turns.is_empty() {
        order.sort_by_key(|&i| layout.key_turns.get(i).map_or(0, |t| t.z));
    }
    order
}

/// How far a key turned by `angle` reaches past its upright rectangle, along x and along y (the region's bounds).
pub(crate) fn turned_reach(k: &KeyMetric, angle: f32) -> (f32, f32) {
    if angle == 0.0 {
        return (0.0, 0.0);
    }
    let (sn, cs) = (angle.sin().abs(), angle.cos().abs());
    (((k.w * cs + k.h * sn) - k.w) / 2.0, ((k.w * sn + k.h * cs) - k.h) / 2.0)
}

/// What follows turns by `angle` (clockwise radians) about `(x, y)`.
pub(crate) fn turn_about(enc: &mut Encoder, (x, y): (f32, f32), angle: f32) {
    enc.translate(x, y);
    enc.rotate(angle);
    enc.translate(-x, -y);
}

/// Where `p` goes when its key turns by `angle` about `c`.
pub(crate) fn turned_point(c: (f32, f32), p: (f32, f32), angle: f32) -> (f32, f32) {
    if angle == 0.0 {
        return p;
    }
    let (sn, cs) = angle.sin_cos();
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    (c.0 + cs * dx - sn * dy, c.1 + sn * dx + cs * dy)
}

/// iOS `drawVertical3Stop`: `top -> clear -> bottom` down the key face.
pub(crate) fn fade3(top: u32, bottom: u32) -> [GradStop; 3] {
    [GradStop { color: top, t: 0.0 }, GradStop { color: CLEAR, t: 0.5 }, GradStop { color: bottom, t: 1.0 }]
}

/// iOS `UgcKeycapRenderer` steps 2c (profile) and 2d (`metal` / `leather` face) over the key plate.
pub(crate) fn face_overlays(tm: &ThemeModel, dark: bool) -> [Option<[GradStop; 3]>; 2] {
    let pick = |d: f32, l: f32| if dark { d } else { l };
    let profile = match tm.key_profile.as_str() {
        "concave" => Some(fade3(with_alpha(BLACK, pick(0.28, 0.10)), with_alpha(WHITE, pick(0.065, 0.22)))),
        "convex" => Some(fade3(with_alpha(WHITE, pick(0.16, 0.42)), with_alpha(BLACK, pick(0.24, 0.10)))),
        "pillow" => Some(fade3(with_alpha(WHITE, pick(0.07, 0.36)), with_alpha(BLACK, pick(0.18, 0.05)))),
        _ => None,
    };
    let ms = tm.material_ms.clamp(0.0, 1.5);
    let face = match tm.material.as_str() {
        "metal" => Some(fade3(with_alpha(WHITE, pick(0.06, 0.22) * ms), with_alpha(BLACK, pick(0.16, 0.06) * ms))),
        "leather" => Some(fade3(with_alpha(WHITE, pick(0.05, 0.10) * ms), with_alpha(BLACK, pick(0.20, 0.08) * ms))),
        _ => None,
    };
    [profile, face]
}

/// iOS `UgcKeycapRenderer` crafted rims: centred strokes of the face outline and of insets of it
/// (`withAlphaComponent` sets the border colour's alpha).
pub(crate) fn emit_crafted_rim(enc: &mut Encoder, tm: &ThemeModel, border: u32, dark: bool, rect: [f32; 4], r: f32) {
    let [x, y, w, h] = rect;
    let bw = tm.key_border_w;
    let mut stroke = |inset: f32, color: u32, width: f32, dash: (f32, f32)| {
        let ri = if inset == 0.0 { r } else { (r - inset).max(1.5) };
        enc.silhouette(x + inset, y + inset, w - 2.0 * inset, h - 2.0 * inset, ri, color, width, dash.0, dash.1, tm.key_shape, 1);
    };
    let solid = (0.0, 0.0);
    match tm.key_rim.as_str() {
        "chrome" => {
            stroke(0.0, with_alpha(BLACK, if dark { 0.72 } else { 0.24 }), 0.7, solid);
            stroke(0.85, if dark { 0xC7C7_C7D9 } else { 0xF0F0_F0D9 }, (bw + 0.3).clamp(1.4, 2.0), solid);
            stroke(2.1, with_alpha(BLACK, if dark { 0.82 } else { 0.28 }), 1.1, solid);
        }
        "double" => {
            stroke(0.0, with_alpha(border, 0.62), bw.clamp(0.7, 1.0), solid);
            stroke(2.4, with_alpha(border, 0.32), 0.55, solid);
        }
        "glow" => stroke(0.0, with_alpha(border, 0.70), bw.clamp(0.8, 1.15), solid),
        "stitched" => {
            stroke(0.0, with_alpha(border, 0.45), bw.clamp(0.65, 1.0), solid);
            stroke(2.6, with_alpha(border, 0.55), 0.75, (2.6, 2.2));
        }
        other => unreachable!("crafted rim `{other}`"),
    }
}

/// A dimmed key (`KeyMetric::dimmed`) draws under this alpha, in every key path.
pub(crate) const DIMMED_KEY_ALPHA: f32 = 0.45;

pub(crate) const LEGEND_LETTER_PT: f32 = 23.0;
pub(crate) const LEGEND_UTILITY_PT: f32 = 15.0;
pub(crate) const LEGEND_HINT_PT: f32 = 14.0;

/// A cap with a Pinyin reading under its Zhuyin letter (`KeyMetric::pinyin_hint`), as iOS `KeyCapView` lays it out
/// (`layoutSubviews`, `KeyMetrics.zhuyinGlyphWithHintSize` / `zhuyinPinyinHintSize`): the reading's line box at the
/// cap's foot (2 pt above its bottom edge), the letter centred in what is left above it.
pub(crate) struct PinyinBands {
    pub label_pt: f32,
    pub label_cy: f32,
    pub hint_pt: f32,
    pub hint_cy: f32,
}

impl PinyinBands {
    pub(crate) fn of(k: &KeyMetric) -> Self {
        let font_pt = 9.0f32.min(k.h * 0.33).max(1.0);
        // `UIFont.lineHeight` of the system face (the reading is Latin), capped at 36 % of the cap.
        let (above, below) = system_text::line_box(&k.pinyin_hint, 1, 0);
        let hint_h = ((above + below) * font_pt).ceil().min(k.h * 0.36);
        let split = (k.h - hint_h - 2.0).max(0.0);
        // `adjustsFontSizeToFitWidth` down to 75 % in the hint's frame, 2 pt in from each side.
        let fit = ((k.w - 4.0) / text_width(&k.pinyin_hint, font_pt).max(f32::MIN_POSITIVE)).clamp(0.75, 1.0);
        Self {
            label_pt: 21.0f32.min(k.h * 0.78).min((k.h * 0.62).floor()).max(1.0),
            label_cy: k.y + (split + 1.0) * 0.5,
            hint_pt: font_pt * fit,
            hint_cy: k.y + split + hint_h * 0.5,
        }
    }
}

/// The reading's ink on a host whose readings breathe: 90 % of the legend's (all of it in increased contrast).
pub(crate) const PINYIN_HINT_INK: f32 = 0.9;
/// The reading's ink on a host that draws it still, Android `KeysView` `hintOpacity`: 85 % of the legend's (all of it
/// when opaque or in increased contrast).
const PINYIN_HINT_STILL_INK: f32 = 0.85;
/// The breath, iOS `updatePinyinHintMotion`: the reading's opacity from 0.65 / 0.9 up to 1 and back, ease in and out,
/// 4 s a turn, every reading on the keyboard on the one phase. `ANIM_AMBIENT` kind 3 on the replayer's own clock
/// (MDL1 §6 item 3: `1 − 0.25·amp·(½ − ½·cos 3t)`, `t = clock_s·speed + phase`), so the host builds nothing per frame.
const BREATH_AMP: f32 = (1.0 - 0.65 / 0.9) / 0.25;
/// `3·speed·4 s = 2π`.
const BREATH_SPEED: f32 = std::f32::consts::PI / 6.0;
/// `cos 3t = −1` at clock 0: the dimmest, where iOS starts each turn.
const BREATH_PHASE: f32 = std::f32::consts::FRAC_PI_3;

/// Whether the readings breathe: on a host whose own keys breathe them ([`LayoutState::pinyin_breathes`]), as iOS
/// `animatesPinyinHints` does (not under Reduce Motion, Increase Contrast or the lightweight tier), on a cap that is
/// not dimmed.
pub(crate) fn pinyin_breathes(layout: &LayoutState, k: &KeyMetric) -> bool {
    layout.pinyin_breathes && !(layout.reduce_motion || layout.high_contrast || layout.effects_tier == 0 || k.dimmed)
}

/// The reading's ink from the legend's, as the host's own keys draw it.
pub(crate) fn pinyin_ink(layout: &LayoutState, ink: u32) -> u32 {
    let full = layout.high_contrast || (!layout.pinyin_breathes && layout.opaque);
    let share = if layout.pinyin_breathes { PINYIN_HINT_INK } else { PINYIN_HINT_STILL_INK };
    if full { ink } else { scale_alpha(ink, share) }
}

/// Opens the scope the reading centred at `(x, y)` breathes in, when [`pinyin_breathes`]; the caller pops it when true.
pub(crate) fn open_pinyin_breath(enc: &mut Encoder, layout: &LayoutState, k: &KeyMetric, x: f32, y: f32) -> bool {
    let open = pinyin_breathes(layout, k) && enc.push();
    if open {
        enc.anim_ambient(3, 0, [x, y, BREATH_SPEED, BREATH_AMP, BREATH_PHASE, 0.0]);
    }
    open
}

/// The Pinyin reading in type, centred at `(x, cy)`, breathing.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_pinyin_hint(enc: &mut Encoder, layout: &LayoutState, k: &KeyMetric, x: f32, cy: f32, size: f32, ink: u32, family: u8, pixel: bool) {
    let breathes = open_pinyin_breath(enc, layout, k, x, cy);
    centred_text(enc, &k.pinyin_hint, x, cy, size, pinyin_ink(layout, ink), 1, 1, family, pixel);
    if breathes {
        enc.pop();
    }
}
pub(crate) fn key_fills(pal: &TonePalette, role: KeyRole) -> (u32, u32) {
    match role {
        KeyRole::Character => (pal.key_char, pal.key_char_bot),
        KeyRole::Space => pal.key_space.map_or((pal.key_char, pal.key_char_bot), |c| (c, c)),
        KeyRole::Utility | KeyRole::Tab | KeyRole::TabOn | KeyRole::Word | KeyRole::WordOn | KeyRole::Panel => (pal.key_util, pal.key_util_bot),
        KeyRole::Accent => (pal.accent, pal.accent_bot),
    }
}

/// `view keycap`: key `i`'s own drawing, in its scope so the press moves it with the cap. True when it places the legend.
pub(crate) fn emit_key_view(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState, i: usize) -> bool {
    let (Some(sub), k) = (tm.key_views.get(i), &layout.keys[i]) else { return false };
    let drawn = enc.append_view(sub, |enc, (x, y), ink| {
        let pinyin = (!k.pinyin_hint.is_empty()).then(|| PinyinBands::of(k));
        if k.icon_id != 0 {
            enc.icon(u16::from(k.icon_id), 0, x, y, icon_pt(k), ink);
        } else if !k.label.is_empty() {
            let (size, weight) = legend_type(tm, layout, k, pinyin.as_ref());
            let dy = pinyin.map_or(0.0, |p| p.label_cy - (k.y + k.h * 0.5));
            let label = cased_label(tm, k);
            if !set_once(enc, tm, &label, x, y + dy, size, ink, weight, k.role == KeyRole::Space) {
                themed_text(enc, tm, Role::Legend, &label, x, y + dy, size, ink, 1, weight, tm.font_family, tm.font_family == 4);
            }
        }
    });
    // Bounded to 6 `PUSH` levels at bake time; a refusal now is counted in `over_budget`, never a panic.
    drawn.unwrap_or_else(|_| {
        enc.dropped_ops = enc.dropped_ops.saturating_add(1);
        false
    })
}

fn icon_pt(k: &KeyMetric) -> f32 {
    (k.h * 0.42).min(22.0)
}

/// Size and weight of a key's legend.
fn legend_type(tm: &ThemeModel, layout: &LayoutState, k: &KeyMetric, pinyin: Option<&PinyinBands>) -> (f32, u8) {
    let pixel = tm.font_family == 4;
    let letter = k.role == KeyRole::Character && k.label.chars().count() == 1;
    let scale = if k.role == KeyRole::Character { tm.key_scale } else { tm.utility_scale };
    if let Some(p) = pinyin {
        (p.label_pt * scale, if pixel { 1 } else { tm.font_weight.unwrap_or(1) })
    } else if pixel {
        (if letter { (k.h * 0.52).min(24.0) } else { (k.h * 0.36).min(16.0) }, if letter { 1 } else { 2 })
    } else {
        // iOS KeyMetrics (phone): letterFont 23 / utilityFont 15, capped at 78 % of the key height,
        // then the theme's typography scale; regular weight, semibold on the accent key.
        let base = if k.label_pt > 0.0 { k.label_pt } else if letter { LEGEND_LETTER_PT } else { LEGEND_UTILITY_PT };
        (base.min(k.h * 0.78) * scale * tm.touch.legend.scale(k), match (k.role, tm.touch.accent_weight) {
            (KeyRole::Accent, Some(w)) => w,
            _ => tm.touch.legend.weight(k, layout.dark).or(tm.font_weight).unwrap_or(if k.role == KeyRole::Accent { 3 } else { 1 }),
        })
    }
}

pub(crate) fn emit_keys(enc: &mut Encoder, tm: &ThemeModel, pal: &TonePalette, layout: &LayoutState) {
    let r2 = region_start(enc);
    if let Some(cs) = &tm.custom_cap_shader {
        emit_custom_shader_defs(enc, CUSTOM_CAP_SHADER_ID, cs, pal.accent);
    }
    let solid = layout.opaque || layout.high_contrast;
    let opacity = if solid { 1.0 } else { tm.key_opacity };
    let pixel = tm.font_family == 4;
    let shape = tm.key_shape;
    let (skirt, bevel, hallmark_col) = if layout.dark {
        (tm.skirt_dark, tm.bevel_dark, tm.hallmark.as_ref().map(|h| h.2))
    } else {
        (tm.skirt_light, tm.bevel_light, tm.hallmark.as_ref().map(|h| h.1))
    };
    let grid = (layout.keys.iter().map(|k| k.row + 1).max().unwrap_or(1), layout.keys.iter().map(|k| k.col + 1).max().unwrap_or(1));
    let (mut gx0, mut gy0, mut gx1, mut gy1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    // A solved page draws its keys in ascending z (slot order within a z), each turned about its centre.
    for i in draw_order(layout) {
        let k = &layout.keys[i];
        let turn = layout.key_turns.get(i).copied().unwrap_or_default();
        let (ex, ey) = turned_reach(k, turn.angle);
        gx0 = gx0.min(k.x - ex);
        gy0 = gy0.min(k.y - ey);
        gx1 = gx1.max(k.x + k.w + ex);
        gy1 = gy1.max(k.y + k.h + ey);
        let ov = crate::builder::ugc::overrides::key_override(&tm.key_overrides, k);
        let pick = |c: (u32, u32)| if layout.dark { c.1 } else { c.0 };
        let (top, bot) = match ov.as_ref().and_then(|o| o.fill.map(|f| (f, o.fill_to))) {
            Some((f, to)) => (pick(f), to.map_or(pick(f), pick)),
            None => key_fills(pal, k.role),
        };
        let (top, bot) = (scale_alpha(top, opacity), scale_alpha(bot, opacity));
        // `spatial`: this key's place on the page colours it, turns it a hair and changes its corner.
        let sp = resolve(tm, k, layout.dark, grid, top, bot, pal.key_text);
        let (top, bot) = sp.as_ref().map_or((top, bot), |s| (s.top, s.bot));
        let r = ov.as_ref().and_then(|o| o.radius).unwrap_or_else(|| tm.cap_radius(k)) + sp.as_ref().map_or(0.0, |s| s.radius_delta);
        let border = ov.as_ref().and_then(|o| o.border).map_or(pal.key_border, pick);
        let glow = ov.as_ref().and_then(|o| o.glow).map(pick);
        let (cx, cy) = (k.x + k.w * 0.5, k.y + k.h * 0.5);
        if !enc.push() {
            continue;
        }
        // Not a key: only what the theme draws there, and nothing moves it.
        if k.role == KeyRole::Panel {
            emit_key_view(enc, tm, layout, i);
            enc.pop();
            continue;
        }
        if turn.angle != 0.0 {
            turn_about(enc, (cx, cy), turn.angle);
        }
        if !emit_feel(enc, tm, i, k) && emit_press(enc, tm, pal, layout, i, k, top, opacity, glow) {
            emit_key_fx(enc, tm, layout, i);
        }
        if let Some(s) = &sp {
            emit_jitter(enc, k, s.jitter);
        }
        // On cells one colour covers another, so only the legend of such a key is faint.
        let cells = tm.touch.legend.cells.as_ref();
        if k.dimmed && cells.is_none() {
            enc.alpha(DIMMED_KEY_ALPHA);
        }
        if !tm.key_open {
            if tm.key_shadow > 0.0 {
                let shadow_ink = tm.key_shadow_color.map_or(0x0000_00FF, pick);
                enc.shadow_drop(k.x, k.y, k.w, k.h, r, tm.key_shadow_dx, tm.key_shadow_dy, tm.key_shadow_blur, with_alpha(shadow_ink, tm.key_shadow), shape, opacity < 1.0);
            }
            if let (true, Some(edge)) = (tm.edge_w > 0.0, pal.key_edge) {
                // Sits one hairline low, so the plate hides it along the top edge (iOS glass key outline).
                let e = tm.edge_w;
                enc.silhouette(k.x - e * 0.5, k.y + e * 0.5, k.w + e, k.h + e, r + e * 0.5, edge, e, 0.0, 0.0, shape, 2);
            }
            // The skirt fills the key and the plate stops `depth` + rim above its bottom, so the skirt
            // shows inside the key's own rect (iOS `PixelSurface`: edge fill, plate padded 3 pt at the bottom).
            // The face's layers (shader, sheen, bevel) keep to the plate, never the skirt; a plain rim outlines the
            // whole key, as the iOS edge fill does.
            let plate_h = match (tm.sculpt_depth > 0.0, skirt) {
                (true, Some(sk)) => {
                    enc.silhouette(k.x + skirt_dx(tm), k.y, k.w, k.h, r, sk, 0.0, 0.0, 0.0, shape, 0);
                    k.h - tm.sculpt_depth - tm.key_border_w
                }
                _ => k.h,
            };
            if top == bot {
                enc.silhouette(k.x, k.y, k.w, plate_h, r, top, 0.0, 0.0, 0.0, shape, 0);
            } else {
                let stops = [GradStop { color: top, t: 0.0 }, GradStop { color: bot, t: 1.0 }];
                enc.grad_linear(k.x, k.y, k.w, plate_h, r, (cx, k.y), (cx, k.y + plate_h), shape, 0.0, &stops);
            }
            for stops in face_overlays(tm, layout.dark).into_iter().flatten() {
                enc.grad_linear(k.x, k.y, k.w, plate_h, r, (cx, k.y), (cx, k.y + plate_h), shape, 0.0, &stops);
            }
            if tm.custom_cap_shader.is_some() {
                let is_util = matches!(k.role, KeyRole::Utility | KeyRole::Accent);
                let uv = [
                    k.x / layout.view_w.max(1.0),
                    k.y / layout.view_h.max(1.0),
                    (k.x + k.w) / layout.view_w.max(1.0),
                    (k.y + plate_h) / layout.view_h.max(1.0),
                ];
                enc.shade_rect(CUSTOM_CAP_SHADER_ID, shape, is_util, k.x, k.y, k.w, plate_h, r, uv, top);
            }
            emit_face_extras(enc, tm, pal, layout, k, [k.x, k.y, k.w, plate_h], r);
            if let (true, Some(sheen)) = (tm.sheen_depth > 0.0, pal.key_sheen) {
                let stops = [GradStop { color: sheen, t: 0.0 }, GradStop { color: with_alpha(sheen, 0.0), t: tm.sheen_depth }];
                enc.grad_linear(k.x, k.y, k.w, plate_h, r, (cx, k.y), (cx, k.y + plate_h), shape, 0.0, &stops);
            }
            if let Some(bv) = bevel {
                let stops = [GradStop { color: bv, t: 0.0 }, GradStop { color: with_alpha(bv, 0.0), t: 0.55 }];
                enc.grad_linear(k.x, k.y, k.w, plate_h, r, (cx, k.y), (cx, k.y + plate_h), shape, 1.0, &stops);
            }
            if matches!(tm.key_rim.as_str(), "chrome" | "double" | "glow" | "stitched") {
                emit_crafted_rim(enc, tm, border, layout.dark, [k.x, k.y, k.w, plate_h], r);
            } else if tm.key_border_w > 0.0 {
                if tm.key_rim == "glass" {
                    // Liquid-glass edge: the rim colour lights the top edge and fades out by the bottom.
                    let stops = [GradStop { color: border, t: 0.0 }, GradStop { color: with_alpha(border, 0.0), t: 1.0 }];
                    enc.grad_linear(k.x, k.y, k.w, k.h, r, (cx, k.y), (cx, k.y + k.h), shape, tm.key_border_w, &stops);
                } else if tm.key_rim == "foil" {
                    let foil = hallmark_col.unwrap_or(border);
                    let stops = [GradStop { color: border, t: 0.0 }, GradStop { color: with_alpha(foil, 0.55), t: 1.0 }];
                    enc.grad_linear(k.x, k.y, k.w, k.h, r, (cx, k.y), (cx, k.y + k.h), shape, tm.key_border_w, &stops);
                } else {
                    enc.silhouette(k.x, k.y, k.w, k.h, r, border, tm.key_border_w, 0.0, 0.0, shape, 2);
                }
            }
            emit_hand_drawn(enc, tm, border, [k.x, k.y, k.w, plate_h], r);
            emit_ornament(enc, tm, layout, top, border, [k.x, k.y, k.w, plate_h], r);
        }
        let placed = emit_key_view(enc, tm, layout, i);
        // `legendOnFace`: the legend centres on the face above the skirt, as the plate does (`sculpt depth`).
        let skirt_shown = if layout.dark { tm.skirt_dark } else { tm.skirt_light }.is_some();
        let cy = if tm.legend_on_face && tm.sculpt_depth > 0.0 && skirt_shown { k.y + (k.h - tm.sculpt_depth - tm.key_border_w) * 0.5 } else { cy };
        let pinyin = (!k.pinyin_hint.is_empty()).then(|| PinyinBands::of(k));
        let rests = tm.touch.legend.rests(k, layout);
        let ink = ov.as_ref().and_then(|o| o.text).filter(|_| !rests).map_or(
            if k.role == KeyRole::Accent && !rests || cells.is_some() && k.role == KeyRole::TabOn { pal.pill_text } else if cells.is_some() && k.role == KeyRole::Tab { pal.ink_sec } else { sp.as_ref().and_then(|s| s.text).or(tm.touch.legend.ink(k, layout.dark)).unwrap_or(pal.key_text) },
            pick,
        );
        let sunk = open_sink(enc, tm, i, k);
        // `legend: pressed`: the same legend twice, one ink giving way to the other as the key goes down.
        let down = tm.touch.legend.pressed(k, layout.dark);
        for (ink, alpha) in [(Some(ink), (1.0, 0.0)), (down, (0.0, 1.0))] {
            let Some(ink) = ink else { break };
            let toned = down.is_some() && open_tone(enc, i, alpha);
            // `legend: upright` (the default): the cap turns, its legend stays level about its own anchor, so the anchor
            // goes where the turned face takes it (on a sculpted key the face sits above the key's centre).
            let upright = turn.angle != 0.0 && !turn.legend_follow && enc.push();
            if upright {
                turn_about(enc, (cx, cy), -turn.angle);
            }
            // In the level scope a point of the cap is drawn where the turned cap takes it.
            let on_cap = |p: (f32, f32)| if upright { turned_point((cx, cy), p, turn.angle) } else { p };
            if placed || tm.touch.hides(k) {
                // `view keycap` draws it.
            } else if let Some(cells) = cells {
                let ink = if k.dimmed { scale_alpha(ink, DIMMED_KEY_ALPHA) } else { ink };
                cells.legend(enc, k, &cased_label(tm, k), ink, layout.dark);
            } else if k.icon_id != 0 {
                enc.icon(u16::from(k.icon_id), 0, cx, cy, icon_pt(k), ink);
            } else if !k.label.is_empty() {
                let label = cased_label(tm, k);
                let (size, weight) = legend_type(tm, layout, k, pinyin.as_ref());
                let (lx, ly) = on_cap((cx, pinyin.as_ref().map_or(cy, |p| p.label_cy)));
                if !set_text(enc, tm, layout.dark, &label, lx, ly, size, ink, weight, k.role == KeyRole::Accent, k.role == KeyRole::Space) {
                    emit_legend_style(enc, tm, layout, &label, lx, ly, size, ink, weight, pixel);
                    themed_text(enc, tm, Role::Legend, &label, lx, ly, size, ink, 1, weight, tm.font_family, pixel);
                }
            }
            if let Some(p) = &pinyin {
                let (hx, hy) = on_cap((cx, p.hint_cy));
                // `UIFont.systemFont`: the reading is never in the theme's face (the pixel type stays the pixel type).
                emit_pinyin_hint(enc, layout, k, hx, hy, p.hint_pt, ink, if pixel { tm.font_family } else { 0 }, pixel);
            }
            if upright {
                enc.pop();
            }
            if cells.is_some() {
                // Its marks are set with the legend.
            } else if let (false, Some((size, right, down, colour))) = (k.hint.is_empty(), tm.touch.legend.hint) {
                centred_text(enc, &k.hint, k.x + k.w - right, k.y + down * (k.h / 47.0).min(1.0), size.min(k.h * 0.265), match colour {
                    None => scale_alpha(ink, 0.68),
                    Some(_) if alpha.1 > 0.0 => ink,
                    Some(colour) => pick(colour),
                }, 1, 2, 0, false);
            } else if !k.hint.is_empty() {
                // Swipe-tone mark: a (size + 2) pt square 1 pt in from the top-right corner, 3 pt down, 68 % ink.
                let size = LEGEND_HINT_PT.min(k.h * 0.78);
                let side = (size + 2.0).ceil();
                centred_text(enc, &k.hint, k.x + k.w - 1.0 - side * 0.5, k.y + 3.0 + side * 0.5, size, scale_alpha(ink, 0.68), 1, 2, tm.font_family, pixel);
            }
            // A corner mark of the theme's own size stands where the dot would.
            if k.has_menu_dot && tm.touch.legend.cells.is_none() && (k.hint.is_empty() || tm.touch.legend.hint.is_none()) {
                // iOS `KeyboardKeysView.menuDot`: a whole-point 3 pt square 8 pt in from the right, 5 pt down,
                // in the legend ink at 70 % (full in increased contrast).
                let dot = scale_alpha(ink, if layout.high_contrast { 1.0 } else { 0.7 });
                enc.rect(k.x + k.w - 8.0, k.y + 5.0, 3.0, 3.0, dot, FillOpts::default());
            }
            if toned {
                enc.pop();
            }
        }
        // iOS `KeyboardKeysView.hallmark`: a 32 x 17 pt seal 9 pt in, corner 8.5 pt (continuous), 9 pt
        // semibold digits; hidden on a space bar narrower than 124 pt.
        if let (KeyRole::Space, Some((mark, _, _)), Some(col), true) = (k.role, tm.hallmark.as_ref(), hallmark_col, k.w >= 124.0) {
            let (sx, sw, sh) = (k.x + 9.0, 32.0, 17.0);
            enc.silhouette(sx, cy - sh * 0.5, sw, sh, 8.5, col, 0.8, 0.0, 0.0, ShapeKind::Squircle, 2);
            centred_text(enc, mark, sx + sw * 0.5, cy, 9.0, col, 1, 3, 0, false);
        }
        if sunk {
            enc.pop();
        }
        enc.pop();
    }
    if !layout.keys.is_empty() {
        close_region(enc, 2, tm.custom_cap_shader.is_some(), r2, [gx0 - 4.0, gy0 - 4.0, gx1 - gx0 + 8.0, gy1 - gy0 + 8.0]);
    }
}

/// `type { font: … alwaysUpper | alwaysLower }` on a letter key's legend.
pub(crate) fn cased_label<'k>(tm: &ThemeModel, k: &'k KeyMetric) -> std::borrow::Cow<'k, str> {
    match (tm.font_case, k.role) {
        (LegendCase::Upper, KeyRole::Character) => k.label.to_uppercase().into(),
        (LegendCase::Lower, KeyRole::Character) => k.label.to_lowercase().into(),
        _ => k.label.as_str().into(),
    }
}
