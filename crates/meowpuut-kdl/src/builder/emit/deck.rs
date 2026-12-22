//! Region 0, the deck: its fill, texture, deck shaders, the backdrop view and the platter fade.

use super::*;

/// Region 0: the deck's fill, wash, texture or 字景 world, deck shaders and backdrop view, then the platter fade.
/// Returns what the keys need from the 字景 world: its near band and the sun or moon.
pub(crate) fn emit_deck(
    enc: &mut Encoder,
    tm: &ThemeModel,
    pal: &TonePalette,
    layout: &LayoutState,
    live_backdrop: Option<&[u8]>,
) -> (Vec<meowpuut_glyph::DrawOp>, Option<meowpuut_glyph::Eclipse>) {
    let (w, h) = (layout.view_w, layout.view_h);
    let glyph_world = tm.material == "glyph";
    let r0 = region_start(enc);
    enc.clear(0x0000_0000);
    let deck_r = deck_radius(tm, layout);
    let deck_shape = if deck_r > 0.0 { ShapeKind::TopRounded } else { ShapeKind::Rect };
    let (p0, p1) = css_gradient_axis(pal.deck_angle_deg, 0.0, 0.0, w, h);
    enc.grad_linear(0.0, 0.0, w, h, deck_r, p0, p1, deck_shape, 0.0, &pal.deck);
    if let (Some(wash), false) = (pal.wash, glyph_world) {
        let center = (w * 0.5, layout.bar_y + layout.bar_h * 0.5);
        let stops = [GradStop { color: with_alpha(wash, 0.16), t: 0.0 }, GradStop { color: with_alpha(wash, 0.0), t: 1.0 }];
        enc.grad_radial(0.0, 0.0, w, h, deck_r, center, (w * 0.75, h * 0.55), deck_shape, &stops);
    }
    let motion_bg_live = chassis_assets::emit_motion_bg(enc, tm, layout, deck_r, deck_shape);
    let animated_backdrop = glyph_world
        || tm.deck_shader_kind != 0
        || (tm.custom_deck_shader.is_some() && tm.deck_shader_live.is_none_or(|l| l.clock))
        || motion_bg_live
        || (!layout.reduce_motion && chassis::layers_animate(&tm.layers));
    // iOS `UgcKeyboardDeckBackdrop`: the vector layers lie under the material's texture.
    emit_layers(enc, tm, layout);
    emit_circadian(enc, tm, layout, deck_r, deck_shape);
    emit_deck_texture(enc, tm, layout, deck_r, deck_shape);
    // iOS order: layers, material texture, motifs, rigs, then living scene over them.
    emit_motifs(enc, tm, layout);
    let rigs_anim = rigs::emit_rigs(enc, tm, layout);
    let scene_anim = scenes::emit_scene(enc, tm, pal, layout);
    let (glyph_near, eclipse) = if glyph_world { emit_glyph_world(enc, tm, pal, layout) } else { (Vec::new(), None) };
    let backdrop = live_backdrop.or(tm.backdrop_mdl.as_deref());
    let append_backdrop = |enc: &mut Encoder| {
        if let Some(sub) = backdrop {
            enc.append_list(sub).expect("T1 view sub-list comes from our own encoder");
        }
    };
    let builtin_shader = |enc: &mut Encoder| {
        if tm.deck_shader_kind == 0 {
            return;
        }
        let tint = tm.shader_tint.map_or(pal.accent, |(l, d)| if layout.dark { d } else { l });
        enc.shader_def(1, tm.deck_shader_kind, 255, tint, tm.deck_shader_speed, tm.deck_shader_intensity, tm.deck_shader_scale, "");
        enc.shade_rect(1, deck_shape, false, 0.0, 0.0, w, h, deck_r, [0.0, 0.0, 1.0, 1.0], pal.deck[0].color);
    };
    // `deckShaderLayer: overBackdrop`: the shader tints the backdrop picture too, instead of lying under it.
    if tm.deck_shader_over_backdrop {
        append_backdrop(enc);
    }
    builtin_shader(enc);
    if let Some(cs) = &tm.custom_deck_shader {
        emit_custom_shader_defs(enc, CUSTOM_DECK_SHADER_ID, cs, pal.accent);
        enc.shade_rect(CUSTOM_DECK_SHADER_ID, deck_shape, false, 0.0, 0.0, w, h, deck_r, [0.0, 0.0, 1.0, 1.0], pal.deck[0].color);
    }
    if !tm.deck_shader_over_backdrop {
        append_backdrop(enc);
    }
    if !glyph_world {
        emit_platter_fade(enc, layout);
    }
    close_region(enc, 0, animated_backdrop || rigs_anim || scene_anim, r0, [0.0, 0.0, w, h]);
    (glyph_near, eclipse)
}

/// The radius of the deck's top corners: none when the theme squares them, or when the host's platter rounds them.
pub(crate) fn deck_radius(tm: &ThemeModel, layout: &LayoutState) -> f32 {
    if tm.deck_corner == "square" || layout.platter_fade > 0.0 {
        0.0
    } else {
        tm.deck_radius
    }
}

/// Erases the deck's top `layout.platter_fade` points from whole at the top edge to nothing, so the host's platter
/// shows through and the picture runs into it. Drawn last over what lies under the bar and the keys: those, and the
/// cats, come after it and are not touched.
pub(crate) fn emit_platter_fade(enc: &mut Encoder, layout: &LayoutState) {
    let fade = layout.platter_fade;
    if fade <= 0.0 || !enc.push() {
        return;
    }
    let w = layout.view_w;
    enc.blend_mode(BlendMode::DstOut);
    let stops = [GradStop { color: BLACK, t: 0.0 }, GradStop { color: with_alpha(BLACK, 0.0), t: 1.0 }];
    enc.grad_linear(0.0, 0.0, w, fade, 0.0, (w * 0.5, 0.0), (w * 0.5, fade), ShapeKind::Rect, 0.0, &stops);
    enc.pop();
}

/// How far the deck's rounded top corners (radius `r`) cut into a horizontal line at `y`.
pub(crate) fn deck_corner_cut(r: f32, y: f32) -> f32 {
    if y >= r {
        return 0.0;
    }
    r - (r * r - (r - y) * (r - y)).max(0.0).sqrt()
}

/// iOS `UgcDeckMaterial` for the textured materials, `× materialStrength` (0…150 %): brushed lines
/// (`metal`), grain (`leather`), fibres (`paper`), from the same LCG seeds; `matte` adds nothing.
pub(crate) fn emit_deck_texture(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState, deck_r: f32, deck_shape: ShapeKind) {
    let (w, h, dark) = (layout.view_w, layout.view_h, layout.dark);
    let ms = tm.material_ms.clamp(0.0, 1.5);
    let mut rng: u64 = match tm.material.as_str() {
        "leather" => 0x517C_C1B7_2722_0A95,
        "paper" => 0x9E37_79B9_7F4A_7C15,
        _ => 0,
    };
    let mut next = move || {
        rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        rng
    };
    let unit = |v: u64| ((v >> 33) & 0xFFFF) as f32 / 65535.0;
    let inside = |x: f32, y: f32| x >= deck_corner_cut(deck_r, y) && x <= w - deck_corner_cut(deck_r, y);
    match tm.material.as_str() {
        "metal" => {
            let line = if dark { with_alpha(WHITE, 0.018 * ms) } else { with_alpha(BLACK, 0.022 * ms) };
            let mut y = 1.5;
            while y < h {
                let cut = deck_corner_cut(deck_r, y);
                enc.line(cut, y, w - cut, y, 0.5, line);
                y += 4.0;
            }
            let stops = [
                GradStop { color: with_alpha(WHITE, if dark { 0.045 } else { 0.18 } * ms), t: 0.0 },
                GradStop { color: CLEAR, t: 0.5 },
                GradStop { color: with_alpha(BLACK, if dark { 0.22 } else { 0.05 } * ms), t: 1.0 },
            ];
            enc.grad_linear(0.0, 0.0, w, h, deck_r, (w * 0.5, 0.0), (w * 0.5, h), deck_shape, 0.0, &stops);
        }
        "leather" => {
            let dot = if dark { with_alpha(WHITE, 0.05 * ms) } else { with_alpha(BLACK, 0.055 * ms) };
            for _ in 0..200 {
                let x = unit(next()) * w;
                let y = unit(next()) * h;
                // `ellipseIn: (x, y, 1.8, 1.8)`.
                if inside(x + 0.9, y + 0.9) {
                    enc.circle(x + 0.9, y + 0.9, 0.9, dot, FillOpts::default());
                }
            }
        }
        "paper" => {
            let fibre = if dark { with_alpha(0xFEF3_C7FF, 0.06 * ms) } else { with_alpha(0x7835_0FFF, 0.07 * ms) };
            for _ in 0..90 {
                let x = unit(next()) * w;
                let y = unit(next()) * h;
                let v = next();
                let len = 5.0 + ((v >> 33) & 0xFF) as f32 / 255.0 * 14.0;
                let ang = ((v >> 41) & 0xFF) as f32 / 255.0 * std::f32::consts::PI;
                if inside(x, y) {
                    enc.line(x, y, x + ang.cos() * len, y + ang.sin() * len, 0.7, fibre);
                }
            }
        }
        _ => {}
    }
}
