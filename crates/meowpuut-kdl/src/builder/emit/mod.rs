//! [`ThemeModel`] -> `MDL1`: the four damage regions in order (deck, bar, keys, overlay) and the helpers they
//! share.

use super::*;

mod bar;
pub(crate) mod cats;
mod deck;
mod fx;
mod keys;

pub(crate) use bar::*;
pub(crate) use cats::*;
pub(crate) use deck::*;
pub(crate) use fx::*;
pub(crate) use keys::*;

pub(crate) fn css_gradient_axis(angle_deg: f32, x: f32, y: f32, w: f32, h: f32) -> ((f32, f32), (f32, f32)) {
    // CSS convention: 180deg runs top -> bottom.
    let a = angle_deg.to_radians();
    let (dx, dy) = (a.sin(), -a.cos());
    let half = 0.5 * (dx.abs() * w + dy.abs() * h);
    let (cx, cy) = (x + w * 0.5, y + h * 0.5);
    ((cx - dx * half, cy - dy * half), (cx + dx * half, cy + dy * half))
}

pub(crate) fn material_kind(name: &str) -> Option<MaterialKind> {
    match name {
        "glass" => Some(MaterialKind::Glass),
        "frosted" => Some(MaterialKind::Frosted),
        "enamel" => Some(MaterialKind::Enamel),
        "acrylic" => Some(MaterialKind::Acrylic),
        "holographic" => Some(MaterialKind::Holographic),
        _ => None,
    }
}

/// Closes a damage region: the `LAYER_REGION` marker follows the `op_span` ops it describes
/// and hashes exactly their encoded bytes.
pub(crate) fn close_region(enc: &mut Encoder, id: u8, animated: bool, start: (u16, usize), rect: [f32; 4]) {
    let span = enc.op_count() - start.0;
    let hash = enc.encoded()[start.1..].iter().fold(0x811C_9DC5u32, |h, &b| (h ^ u32::from(b)).wrapping_mul(16_777_619));
    enc.layer_region(id, animated, span, rect, hash);
}

pub(crate) fn region_start(enc: &Encoder) -> (u16, usize) {
    (enc.op_count(), enc.encoded().len())
}

pub(crate) const CUSTOM_DECK_SHADER_ID: u16 = 2;
pub(crate) const CUSTOM_CAP_SHADER_ID: u16 = 3;

pub(crate) fn emit_custom_shader_defs(enc: &mut Encoder, shader_id: u16, cs: &CustomShader, accent: u32) {
    for (target, code) in [(Target::Msl, &cs.msl), (Target::Agsl, &cs.agsl), (Target::Glsl, &cs.glsl)] {
        enc.shader_def_target(shader_id, target, cs.opacity_u8, accent, code);
    }
}

#[cfg(test)]
pub(crate) fn emit_keyboard(tm: &ThemeModel, layout: &LayoutState, live_backdrop: Option<&[u8]>, live_overlay: Option<&[u8]>) -> Vec<u8> {
    emit_keyboard_noting(tm, layout, live_backdrop, live_overlay, &Plates::default()).0
}

/// [`emit_keyboard`] and what the encoder left out to stay in its budget (C7): `Some(words)` is an error to show the
/// author, never something to degrade silently.
pub(crate) fn emit_keyboard_noting(
    tm: &ThemeModel,
    layout: &LayoutState,
    live_backdrop: Option<&[u8]>,
    live_overlay: Option<&[u8]>,
    plates: &Plates,
) -> (Vec<u8>, Option<String>) {
    // The views of a THM build arrive here, not in the model: a version-3 one makes the whole list version 3, which
    // every `ANIM_KEY` and telemetry written before it must already know.
    let live_v3 = [live_backdrop, live_overlay].into_iter().flatten().any(|b| b.len() > 5 && u16::from_le_bytes([b[4], b[5]]) >= VERSION_V3);
    let forced;
    let tm = if live_v3 && !tm.list_v3 {
        forced = ThemeModel { list_v3: true, ..tm.clone() };
        &forced
    } else {
        tm
    };
    let pal = if layout.dark { &tm.dark } else { &tm.light };
    forget_built_cats();
    let mut enc = Encoder::new(layout.view_w, layout.view_h, BudgetCfg::KEYBOARD_THEME);
    let (glyph_near, eclipse) = emit_deck(&mut enc, tm, pal, layout, live_backdrop);
    emit_candidate_bar(&mut enc, tm, pal, layout, plates);
    let shifted_tm;
    let keys_tm = if let Some(c) = &tm.circadian {
        let delta = c.at(layout.hour).2;
        if delta != 0.0 {
            shifted_tm = ThemeModel { light_angle: tm.light_angle + delta, ..tm.clone() };
            &shifted_tm
        } else {
            tm
        }
    } else {
        tm
    };
    if keys_tm.legend_bit > 0.0 {
        emit_open_keys(&mut enc, keys_tm, pal, layout, &glyph_near, eclipse.as_ref());
    } else {
        emit_keys(&mut enc, keys_tm, pal, layout);
    }
    emit_panel_words(&mut enc, tm, pal, layout, plates);
    for p in &tm.touch.puppets {
        enc.rig(&p.rig);
    }
    if let Some(reads) = tm.deck_shader_live {
        enc.field(&field_of(tm, layout, reads));
    }
    emit_overlay(&mut enc, tm, pal, layout, live_overlay);
    let over = enc.over_budget();
    let mut list = enc.finish();
    // One rule for a sensitive field, over the whole finished list: the author's sub-lists, layers, key views, rigs and the
    // v2 press particles included, whichever emitter wrote them (`drawlist::sensitive`).
    if layout.sensitive {
        meowpuut_script::drawlist::sensitive::strip_hit_following(&mut list).expect("a list our own encoder wrote walks");
    }
    (list, over)
}

/// The page as the deck shader sees it. Where the words of the bar and of a panel stand is the bar and the panel, never
/// the words themselves: how long they are, and whether there are any, says what is being typed.
fn field_of(tm: &ThemeModel, layout: &LayoutState, reads: LiveReads) -> Field {
    let mut field = Field { hits: reads.hits && !layout.reduce_motion, stir: reads.stir && !layout.reduce_motion, clock: reads.clock, ..Field::default() };
    field.words.push([layout.bar_x, layout.bar_y, layout.bar_w, layout.bar_h]);
    for k in &layout.keys {
        let rect = [k.x, k.y, k.w, k.h];
        // An open key has no cap, so nothing rounds its frame but the theme.
        let radius = tm.key_radius.unwrap_or(if tm.key_open { 0.0 } else { k.corner_radius }).max(0.0);
        // A key with several letters on it, as the nine keys have, is one for a shader; `thisKey.name` does not tell.
        let kind = match key_name(k) {
            0 | 7 if k.role == KeyRole::Character && k.label.chars().nth(1).is_some() => meowpuut_script::drawlist::KIND_LETTERS,
            name => name,
        };
        field.keys.push(FieldKey { rect, radius, kind });
        field.words.push(match k.role {
            KeyRole::Tab | KeyRole::TabOn | KeyRole::Word | KeyRole::WordOn | KeyRole::Panel => rect,
            _ => {
                let size = (if k.label_pt > 0.0 { k.label_pt } else { keys::LEGEND_UTILITY_PT }).min(k.h * 0.78) * tm.touch.legend.scale(k);
                let wide = if k.icon_id != 0 { size * 1.2 } else { meowpuut_script::drawlist::text_width(&k.label, size) };
                // Capitals and Zhuyin stand about this high in their em.
                let (w, h) = (wide.min(k.w), (size * 0.8).min(k.h));
                [k.x + (k.w - w) * 0.5, k.y + (k.h - h) * 0.5, w, h]
            }
        });
    }
    field
}

pub(crate) const WHITE: u32 = 0xFFFF_FFFF;
pub(crate) const BLACK: u32 = 0x0000_00FF;
pub(crate) const CLEAR: u32 = 0x0000_0000;

pub(crate) fn scale_alpha(c: u32, k: f32) -> u32 {
    with_alpha(c, f32::from((c & 0xFF) as u8) / 255.0 * k)
}

/// Text centred on `cy`. System- and rounded-family type carries an explicit alphabetic baseline (UIKit's
/// line box, [`system_text::centred_baseline`]) so no replayer's own font metrics move it; other families
/// and the pixel atlas keep `baseline = middle`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn centred_text(enc: &mut Encoder, text: &str, x: f32, cy: f32, size: f32, color: u32, align: u8, weight: u8, family: u8, pixel: bool) {
    if system_text::has_line_box(family) && !pixel {
        // The encoder clamps the size; the baseline is the drawn size's.
        let baseline = system_text::centred_baseline(text, weight, family, cy, size.clamp(4.0, 96.0));
        enc.text(text, x, baseline, size, color, align, 0, weight, family, false);
    } else {
        enc.text(text, x, cy, size, color, align, 1, weight, family, pixel);
    }
}
