//! What `keycap { sculpt: … }` adds to a key beyond depth, skirt and bevel (C7b): the subsurface glow, the ornaments
//! and the legend's emboss, each as iOS `UgcKeyboardLoader.renderKeycap` / `KeyboardKeysView` draw it.

use super::*;

/// The skirt's sideways offset from the light's angle (iOS: `-cos(light) * min(1.4, depth * 0.2)`).
pub(crate) fn skirt_dx(tm: &ThemeModel) -> f32 {
    -tm.light_angle.to_radians().cos() * (tm.sculpt_depth * 0.2).min(1.4)
}

/// Over the face: the subsurface glow, then the gem facet.
pub(crate) fn emit_face_extras(enc: &mut Encoder, tm: &ThemeModel, pal: &TonePalette, layout: &LayoutState, key: &KeyMetric, plate: [f32; 4], r: f32) {
    let [x, y, w, h] = plate;
    if tm.subsurface > 0.02 {
        let s = tm.subsurface;
        let stops = [
            GradStop { color: with_alpha(WHITE, (if layout.dark { 0.18 } else { 0.55 }) * s), t: 0.0 },
            GradStop { color: with_alpha(pal.accent, (if layout.dark { 0.14 } else { 0.08 }) * s), t: 0.48 },
            GradStop { color: CLEAR, t: 1.0 },
        ];
        let radius = (h * 0.95).max(4.0);
        enc.grad_radial(x, y, w, h, r, (x + w * 0.5, y + h * 0.76), (0.5, radius), tm.key_shape, &stops);
    }
    if let Some(a) = tm.artisans.iter().rev().find(|a| super::super::super::ugc::overrides::matches_key(&a.target, key)) {
        emit_artisan(enc, tm, layout, a, plate, r);
    }
    if tm.ornament == 4 {
        let at = |fx: f32, fy: f32| (x + w * fx, y + h * fy);
        let trap = [at(0.14, 0.16), at(0.86, 0.16), at(0.72, 0.34), at(0.28, 0.34)];
        let top = with_alpha(WHITE, if layout.dark { 0.10 } else { 0.24 });
        enc.path_bezier(top, 0.0, false, &[PATH_VERB_MOVE, PATH_VERB_LINE, PATH_VERB_LINE, PATH_VERB_LINE, PATH_VERB_CLOSE], &trap);
        let edge = with_alpha(WHITE, if layout.dark { 0.18 } else { 0.42 });
        let lines = [at(0.10, 0.12), at(0.26, 0.34), at(0.90, 0.12), at(0.74, 0.34)];
        enc.path_bezier(edge, 0.6, false, &[PATH_VERB_MOVE, PATH_VERB_LINE, PATH_VERB_MOVE, PATH_VERB_LINE], &lines);
    }
}

/// On the outline, after the face: cat ears, corner rivets, the scallop's dashes.
pub(crate) fn emit_ornament(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState, fill: u32, border: u32, plate: [f32; 4], r: f32) {
    let [x, y, w, h] = plate;
    match tm.ornament {
        1 => {
            let (ear_w, ear_h, base) = (6.2f32, 4.6f32, y + 0.8);
            for lx in [x + 4.5, x + w - 4.5 - ear_w] {
                let tri = [(lx, base), (lx + ear_w * 0.5, base - ear_h), (lx + ear_w, base)];
                let verbs = [PATH_VERB_MOVE, PATH_VERB_LINE, PATH_VERB_LINE, PATH_VERB_CLOSE];
                enc.path_bezier(fill, 0.0, false, &verbs, &tri);
                enc.path_bezier(with_alpha(border, 0.65), 0.6, false, &verbs, &tri);
            }
        }
        2 => {
            let (inset, d) = (4.2f32, 2.0f32);
            for (cx, cy) in [(x + inset, y + inset), (x + w - inset, y + inset), (x + inset, y + h - inset), (x + w - inset, y + h - inset)] {
                enc.silhouette(cx - d * 0.5, cy - d * 0.5, d, d, d * 0.5, with_alpha(border, 0.75), 0.0, 0.0, 0.0, ShapeKind::RRect, 0);
                enc.silhouette(cx - d * 0.5, cy - d * 0.5, d, d, d * 0.5, with_alpha(BLACK, 0.45), 0.4, 0.0, 0.0, ShapeKind::RRect, 1);
            }
        }
        3 => {
            let ri = (r - 1.6).max(1.5);
            enc.silhouette(x + 1.6, y + 1.6, w - 3.2, h - 3.2, ri, with_alpha(border, 0.40), 1.05, 1.5, 3.2, tm.key_shape, 1);
        }
        _ => {}
    }
    let _ = layout;
}

/// Behind the legend: the emboss, deboss or glow iOS gives the label as a layer shadow, as copies of the text under it.
/// Returns whether any were drawn.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_legend_style(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState, text: &str, x: f32, cy: f32, size: f32, ink: u32, weight: u8, pixel: bool) {
    if tm.legend_style == 0 || layout.opaque {
        return;
    }
    let copy = |enc: &mut Encoder, dx: f32, dy: f32, color: u32| {
        centred_text(enc, text, x + dx, cy + dy, size, color, 1, weight, tm.font_family, pixel);
    };
    let dark = layout.dark;
    match tm.legend_style {
        // Shadow below the glyph: black, 0.9 pt down.
        2 => copy(enc, 0.0, 0.9, with_alpha(BLACK, if dark { 0.72 } else { 0.26 })),
        // The lip catches light below (light) or lies in shadow above (dark).
        1 => copy(enc, 0.0, if dark { -0.8 } else { 0.8 }, with_alpha(if dark { BLACK } else { WHITE }, 0.82)),
        // A halo of the ink about 3 pt wide: four soft copies.
        _ => {
            let a = if dark { 0.70 } else { 0.35 } * 0.25;
            for (dx, dy) in [(-1.5, 0.0), (1.5, 0.0), (0.0, -1.5), (0.0, 1.5)] {
                copy(enc, dx, dy, with_alpha(ink, a));
            }
        }
    }
}

/// An artisan resin cap (iOS step 2f): a diagonal resin wash in the accent, the motif in the middle and a lit inner rim.
fn emit_artisan(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState, a: &Artisan, plate: [f32; 4], r: f32) {
    let [x, y, w, h] = plate;
    let accent = if layout.dark { a.accent.1 } else { a.accent.0 };
    let resin = a.resin.clamp(0.0, 1.0);
    if resin > 0.05 {
        let stops = [
            GradStop { color: with_alpha(accent, 0.24 * resin), t: 0.0 },
            GradStop { color: with_alpha(accent, 0.06 * resin), t: 0.52 },
            GradStop { color: with_alpha(WHITE, (if layout.dark { 0.14 } else { 0.34 }) * resin), t: 1.0 },
        ];
        enc.grad_linear(x, y, w, h, r, (x, y), (x + w, y + h), tm.key_shape, 0.0, &stops);
    }
    let radius = (w * 0.38).min(h * 0.42);
    super::super::super::motifs::draw_motif(enc, a.motif, (x + w * 0.5, y + h * 0.5), radius, 0.0, accent, 0.42 + resin * 0.32);
    if resin > 0.12 {
        let ri = (r - 1.3).max(2.0);
        enc.silhouette(x + 1.3, y + 1.3, w - 2.6, h - 2.6, ri, with_alpha(WHITE, (if layout.dark { 0.30 } else { 0.58 }) * resin), 1.05, 0.0, 0.0, tm.key_shape, 1);
    }
}
