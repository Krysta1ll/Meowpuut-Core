//! How a key answers a press: its `ANIM_KEY` press description and the press balloon.

use super::*;

/// Key `index`'s `ANIM_KEY`: its fill on a press (the theme's `pressed`, else its own `top` face dimmed), sink,
/// spring, ripple, tilt and press particles.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_press(enc: &mut Encoder, tm: &ThemeModel, pal: &TonePalette, layout: &LayoutState, index: usize, k: &KeyMetric, top: u32, opacity: f32, glow: Option<u32>) -> bool {
    let pressed = match pal.key_pressed {
        Some(p) => scale_alpha(p, opacity.max(0.9)),
        None => scale_alpha(top, 0.86),
    };
    let (cx, cy) = (k.x + k.w * 0.5, k.y + k.h * 0.5);
    let press_scale = if tm.press_style == 1 { 0.94 } else { 1.0 };
    // Reduce Motion and the lite tier keep the press (its colour and its sink) but no spring, ripple or tilt.
    // A sensitive field shows no click position either: the spring and the neighbours' ripple answer the recent hits.
    let [stiffness, ripple, tilt] = if still(layout) || layout.sensitive { [0.0; 3] } else { [tm.stiffness, tm.ripple, tm.tilt] };
    enc.anim_key(
        anim_key_particle_flags(tm),
        index as u16,
        tm.press_style,
        tm.press_effect,
        [cx, cy, k.w, k.h, cx / layout.view_w, cy / layout.view_h],
        [KEY_RELEASE_MS, press_scale, tm.sink_depth, stiffness, tm.damping, ripple, tilt],
        [top, pressed, glow.unwrap_or(pal.accent)],
    )
}

/// Reduce Motion or the lite effects tier: iOS `animatesFeedback` is false, which stills the key kinematics and the
/// balloon's rise alike.
fn still(layout: &LayoutState) -> bool {
    layout.reduce_motion || layout.effects_tier == 0
}

/// iOS `KeyBalloonView` `previewRise`: `transform.translation.y` 2.5 -> 0 over 0.06 s.
pub(crate) const BALLOON_RISE_PT: f32 = 2.5;
pub(crate) const BALLOON_RISE_MS: f32 = 60.0;

/// Press release fade shared by every replayer (`ANIM_KEY.release_ms`).
pub(crate) const KEY_RELEASE_MS: f32 = 90.0;

/// iOS `KeyboardKeyTheme.balloonOutline`: the balloon's material edge when the theme names none.
pub(crate) fn balloon_outline(material: &str, layout: &LayoutState) -> u32 {
    let hairline = if layout.dark { 0xFFFF_FF1A } else { 0x0000_000F };
    match material {
        "pixel" => if layout.dark { 0xA38A_C2FF } else { 0x614D_82FF },
        "enamel" if !layout.high_contrast => if layout.dark { 0xDFBD_7A73 } else { 0xA67C_3D5C },
        "glyph" => if layout.dark { 0xE6E6_D6FF } else { 0x1919_19FF },
        _ => hairline,
    }
}

/// The press balloon, iOS `KeyBalloonGeometry` (phone): a 54 pt head flaring 12 pt past the key,
/// joined to the key-sized stem by a curved neck; `KeyBalloonView`'s shadow (0, +1.5) r 2.5 and 0.5 pt outline.
/// It rises into place as `KeyBalloonView.show`'s `previewRise` does: 2.5 pt up over 60 ms, ease-out; under Reduce
/// Motion or the lite tier it appears in place, as `show(animated: false)` does.
pub(crate) fn emit_popup(enc: &mut Encoder, tm: &ThemeModel, pal: &TonePalette, layout: &LayoutState, key_index: u16, k: &KeyMetric) {
    const FLARE: f32 = 12.0;
    const HEAD_H: f32 = 54.0;
    let bw = (layout.view_w - 4.0).min(k.w + 2.0 * FLARE);
    let bx = (k.x + k.w * 0.5 - bw * 0.5).clamp(2.0, layout.view_w - 2.0 - bw);
    // Held inside the view's top edge as `bx` is held inside its sides; iOS's top row has the bar above it, but a
    // key near the top of a bar-less layout would otherwise lose the balloon's head.
    let (by, bh) = ((k.y - HEAD_H + 2.0).max(0.0), HEAD_H);
    let (kx1, ky1, bx1, by1) = (k.x + k.w, k.y + k.h, bx + bw, by + bh);
    let neck = (k.h * 0.34).min(14.0);
    let r = (bw / 4.0).min(12.0);
    let kr = tm.cap_radius(k).min(k.w / 3.0);
    let shadow = with_alpha(0x0000_00FF, if layout.dark { 0.5 } else { 0.22 });
    let pushed = enc.push();
    if pushed && !still(layout) {
        // Head and stem with the shadow's reach (1.5 + 2.5 pt).
        let (x0, x1) = (bx.min(k.x) - 4.0, bx1.max(kx1) + 4.0);
        enc.anim_entry(key_index, BALLOON_RISE_MS, (0.0, BALLOON_RISE_PT), [x0, by - 4.0, x1 - x0, ky1 - by + 8.0]);
    }
    enc.shadow_drop(bx, by, bw, bh, r, 0.0, 1.5, 2.5, shadow, ShapeKind::RRect, false);
    enc.shadow_drop(k.x, k.y, k.w, k.h, kr, 0.0, 1.5, 2.5, shadow, ShapeKind::RRect, false);
    let (m, l, q, c, z) = (0u8, 1u8, 2u8, 3u8, 4u8);
    let verbs = [m, q, l, c, l, q, l, q, l, c, l, q, z];
    let points = [
        (k.x + kr, ky1),
        (k.x, ky1), (k.x, ky1 - kr),
        (k.x, k.y + neck * 0.3),
        (k.x, k.y - neck * 0.35), (bx, by1 + neck * 0.1), (bx, by1 - neck * 0.25),
        (bx, by + r),
        (bx, by), (bx + r, by),
        (bx1 - r, by),
        (bx1, by), (bx1, by + r),
        (bx1, by1 - neck * 0.25),
        (bx1, by1 + neck * 0.1), (kx1, k.y - neck * 0.35), (kx1, k.y + neck * 0.3),
        (kx1, ky1 - kr),
        (kx1, ky1), (kx1 - kr, ky1),
    ];
    let tone = |c: Option<(u32, u32)>| c.map(|(l, d)| if layout.dark { d } else { l });
    let fill = tone(tm.popup.fill).or(pal.balloon).unwrap_or(with_alpha(pal.key_char, 1.0));
    enc.path_bezier(fill, 0.0, false, &verbs, &points);
    let edge = tm.popup.border.or(pal.balloon_edge).unwrap_or_else(|| balloon_outline(&tm.material, layout));
    enc.path_bezier(edge, 0.5, false, &verbs, &points);
    let single = k.label.chars().count() == 1;
    let size = if single { 34.0 } else { 24.0f32 }.min((bh - 12.0).max(12.0));
    let ink = tone(tm.popup.text).unwrap_or(pal.key_text);
    let weight = tm.font_weight.unwrap_or(1);
    themed_text(enc, tm, Role::Legend, &cased_label(tm, k), bx + bw * 0.5, by + bh * 0.5, size, ink, 1, weight, tm.font_family, tm.font_family == 4);
    if pushed {
        enc.pop();
    }
}

/// `keycap { style: press … }` that the reference preview cannot show yet (`mew-press-style-no-warning`): Core's
/// raster reads only the `ANIM_KEY` tint and scale, so glow, stepped and open are carried in the list but not drawn
/// there. The builder reports it as undrawn rather than keep quiet.
pub(crate) fn press_style_undrawn(press_style: u8) -> Option<&'static str> {
    (press_style >= 2).then_some("keycap press glow/stepped/open: the reference preview draws only the tint and scale presses")
}

fn tone(pair: model::Pair, layout: &LayoutState) -> u32 {
    if layout.dark { pair.1 } else { pair.0 }
}

/// `SHADE_KEYS`: the theme's cap shader over the face of every key of `layout` in one op per 64 keys, in place of a
/// `SHADE_RECT` per key. The face stops above the skirt as `emit_keys`' plate does. Nothing without a cap shader, and
/// nothing for open keys (`key_open`), which draw no plate for it to cover. A dimmed key (`emit_keys` draws it under
/// `ALPHA` of [`DIMMED_KEY_ALPHA`]) goes in its own ops inside that same alpha scope.
#[cfg_attr(not(test), expect(dead_code, reason = "C7b moves the keys region from SHADE_RECT to it"))]
pub(crate) fn emit_shade_keys(enc: &mut Encoder, tm: &ThemeModel, pal: &TonePalette, layout: &LayoutState) -> bool {
    if tm.custom_cap_shader.is_none() || tm.key_open || layout.keys.is_empty() {
        return true;
    }
    let opacity = if layout.opaque || layout.high_contrast { 1.0 } else { tm.key_opacity };
    let skirt = if layout.dark { tm.skirt_dark } else { tm.skirt_light };
    let below_face = if tm.sculpt_depth > 0.0 && skirt.is_some() { tm.sculpt_depth + tm.key_border_w } else { 0.0 };
    let key = |(i, k): (usize, &KeyMetric)| {
        let face_h = (k.h - below_face).max(0.0);
        ShadeKey {
            cx: k.x + k.w * 0.5,
            cy: k.y + face_h * 0.5,
            w: k.w,
            h: face_h,
            angle: 0.0,
            param: tm.cap_radius(k),
            shape: tm.key_shape,
            role: k.role as u8,
            row: u8::try_from(k.row).unwrap_or(u8::MAX),
            col: u8::try_from(k.col).unwrap_or(u8::MAX),
            key_index: i as u16,
            is_util: matches!(k.role, KeyRole::Utility | KeyRole::Accent),
            key_color: scale_alpha(key_fills(pal, k.role).0, opacity),
        }
    };
    let (dimmed, lit): (Vec<_>, Vec<_>) = layout.keys.iter().enumerate().partition(|(_, k)| k.dimmed);
    let lit: Vec<ShadeKey> = lit.into_iter().map(key).collect();
    let dimmed: Vec<ShadeKey> = dimmed.into_iter().map(key).collect();
    let mut all = enc.shade_keys(CUSTOM_CAP_SHADER_ID, &lit);
    if !dimmed.is_empty() {
        if enc.push() {
            all &= enc.alpha(DIMMED_KEY_ALPHA);
            all &= enc.shade_keys(CUSTOM_CAP_SHADER_ID, &dimmed);
            enc.pop();
        } else {
            all = false;
        }
    }
    all
}

/// `KEY_FX` for key `index` from `ThemeModel.ops.key_fx`, right after its [`emit_press`] in the key's scope.
/// Nothing when the theme names none.
pub(crate) fn emit_key_fx(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState, index: usize) -> bool {
    let Some(fx) = &tm.ops.key_fx else {
        return true;
    };
    enc.key_fx(&KeyFx {
        key_index: index as u16,
        press_style: tm.press_style,
        face_only: fx.flags & 0x01 != 0,
        legend_glow: fx.flags & 0x02 != 0,
        scale: (fx.scale_x, fx.scale_y),
        pressed_text: fx.pressed_text.map(|p| tone(p, layout)),
        glow_color: fx.glow.map_or(0, |p| tone(p, layout)),
        glow_radius: fx.glow_radius,
    })
}

/// `POPOVER_STYLE` for each popover of `ThemeModel.ops.popovers`. Under Reduce Motion or the lite tier a popover
/// appears in place, as the balloon does. Returns whether every one was written.
#[cfg_attr(not(test), expect(dead_code, reason = "C7b writes it with the overlay region"))]
pub(crate) fn emit_popover_styles(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState) -> bool {
    let mut all = true;
    for p in &tm.ops.popovers {
        let target = PopoverTarget::from_u8(p.target).unwrap_or_else(|| panic!("ops.popovers: target {}", p.target));
        let shape = ShapeKind::from_u8(p.shape).unwrap_or_else(|| panic!("ops.popovers: shape {}", p.shape));
        all &= enc.popover_style(&PopoverStyle {
            target,
            shape,
            rise_curve: p.rise_curve,
            tail_joins_key: p.flags & 0x01 != 0,
            follow_key_angle: p.flags & 0x02 != 0,
            param: p.param,
            fill: tone(p.fill, layout),
            fill_to: tone(p.fill_to, layout),
            text_color: tone(p.text, layout),
            highlight_fill: tone(p.highlight, layout),
            shadow_color: tone(p.shadow, layout),
            shadow_offset: (p.shadow_dx, p.shadow_dy),
            shadow_blur: p.shadow_blur,
            rise_ms: if still(layout) { 0.0 } else { p.rise_ms },
            shader_id: p.shader_id,
        });
    }
    all
}

/// `model::Ambient.target`: the region whose scope an ambient moves.
#[allow(dead_code, reason = "the region emitters of C7a/C7b name them")]
pub(crate) const AMBIENT_DECK: u8 = 0;
#[allow(dead_code, reason = "the region emitters of C7a/C7b name them")]
pub(crate) const AMBIENT_BAR: u8 = 1;
#[allow(dead_code, reason = "the region emitters of C7a/C7b name them")]
pub(crate) const AMBIENT_KEYS: u8 = 2;
pub(crate) const AMBIENT_OVERLAY: u8 = 3;

/// The `ANIM_AMBIENT`s of `ThemeModel.ops.ambients` aimed at `target`, into the scope the caller has open (kinds
/// 7..14 and binds 5..7 make the list version 3). Reduce Motion stills ambient motion, as the overlay telemetry is.
#[cfg_attr(not(test), expect(dead_code, reason = "C7a/C7b open the region scopes it writes into"))]
pub(crate) fn emit_ambients(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState, target: u8) -> bool {
    assert!(target <= AMBIENT_OVERLAY, "ambient target {target}");
    if layout.reduce_motion {
        return true;
    }
    let mut all = true;
    for a in tm.ops.ambients.iter().filter(|a| a.target == target) {
        let mut params = a.params;
        // A sensitive field shows no click position: `near` (13/14 read the newest hit) holds its rest level `lo` (`hi = lo`).
        if layout.sensitive && (a.kind == 14 || (a.kind == 13 && a.bind == 7)) {
            params[3] = params[2];
        }
        // `aim` (12) turns toward the newest hit whatever its bind: amplitude 0 clamps the angle to 0, the rest pose.
        if layout.sensitive && a.kind == 12 {
            params[3] = 0.0;
        }
        all &= enc.anim_ambient(a.kind, a.bind, params);
    }
    all
}

#[cfg(test)]
mod tests {
    //! Emit goldens of the C5a ops from a `ThemeModel`: `Tests/mdl1-v3-keys/emit/*.mdl1`, `MEW_BLESS=1` rewrites
    //! them. Core's reference raster draws none of these ops (it validates at version 2).

    use super::*;

    fn layout(reduce_motion: bool) -> LayoutState {
        let roles = [KeyRole::Character, KeyRole::Character, KeyRole::Utility, KeyRole::Space, KeyRole::Accent];
        let keys = (0..30u16)
            .map(|i| {
                let (row, col) = (i / 10, i % 10);
                KeyMetric {
                    id: format!("r{row}c{col}"),
                    label: String::new(),
                    hint: String::new(),
                    pinyin_hint: String::new(),
                    x: 3.0 + 39.9 * f32::from(col),
                    y: 88.0 + 54.0 * f32::from(row),
                    w: 34.0,
                    h: 43.0,
                    corner_radius: 8.5,
                    row,
                    col,
                    role: roles[usize::from(i) % roles.len()],
                    icon_id: 0,
                    has_menu_dot: false,
                    dimmed: false,
                    label_pt: 0.0,
                }
            })
            .collect();
        LayoutState { keys, reduce_motion, ..LayoutState::default() }
    }

    fn popover(target: u8) -> model::Popover {
        model::Popover {
            target,
            shape: ShapeKind::Squircle as u8,
            rise_curve: 2,
            flags: 0x03,
            param: 12.0,
            fill: (0xFAFA_F5FF, 0x2A2A_2EFF),
            fill_to: (0xEDE6_DAFF, 0x1E1E_22FF),
            text: (0x1919_19FF, 0xF0F0_F0FF),
            highlight: (0x3D7E_F2FF, 0x5A95_FFFF),
            shadow: (0x0000_0038, 0x0000_0080),
            shadow_dx: 0.0,
            shadow_dy: 1.5,
            shadow_blur: 2.5,
            rise_ms: BALLOON_RISE_MS,
            shader_id: 0,
        }
    }

    /// A v3 list carries no `ANIM_KEY` particle bits (particles are `EMITTER`, C5b), so this model has none.
    fn model() -> ThemeModel {
        let mut tm = ThemeModel { particle_kind: 0, particle_density: 0.0, ..ThemeModel::default() };
        tm.custom_cap_shader = Some(CustomShader { opacity_u8: 255, msl: String::new(), agsl: String::new(), glsl: String::new() });
        tm.sculpt_depth = 3.0;
        tm.skirt_light = Some(0x8080_80FF);
        tm.ops.popovers = (0..3).map(popover).collect();
        tm.ops.ambients = vec![
            model::Ambient { target: AMBIENT_KEYS, kind: 9, bind: 5, params: [201.0, 148.0, 1.0, 0.5, 0.0, 1.0] },
            model::Ambient { target: AMBIENT_DECK, kind: 2, bind: 0, params: [0.0; 6] },
        ];
        tm
    }

    #[test]
    fn a_sensitive_field_holds_hit_following_ambients_at_rest() {
        let mut tm = ThemeModel::default();
        tm.ops.ambients = vec![
            model::Ambient { target: AMBIENT_KEYS, kind: 14, bind: 0, params: [50.0, 90.0, 0.2, 1.0, 40.0, 4.0] },
            model::Ambient { target: AMBIENT_KEYS, kind: 13, bind: 7, params: [0.0, 0.0, -1.0, 1.0, 0.0, 1.0] },
            model::Ambient { target: AMBIENT_KEYS, kind: 13, bind: 4, params: [0.0, 0.0, -1.0, 1.0, 0.0, 1.0] },
        ];
        let written = |tm: &ThemeModel, sensitive: bool| {
            let mut l = layout(false);
            l.sensitive = sensitive;
            let mut enc = Encoder::new(l.view_w, l.view_h, BudgetCfg::KEYBOARD_THEME);
            assert!(enc.push());
            assert!(emit_ambients(&mut enc, tm, &l, AMBIENT_KEYS));
            assert!(enc.pop());
            crate::builder::gates::list_ambients(&enc.finish())
        };
        let open = written(&tm, false);
        assert_eq!((open[0].params[3], open[1].params[3], open[2].params[3]), (1.0, 1.0, 1.0));
        let shut = written(&tm, true);
        assert_eq!((shut[0].params[3], shut[1].params[3]), (0.2, -1.0), "near and the lastHit dial rest at lo");
        assert_eq!(shut[2].params[3], 1.0, "a dial on energy shows no click position");

        // Regression: `aim` points at the newest hit; in a sensitive field it holds still, in any other it turns.
        tm.ops.ambients = vec![model::Ambient { target: AMBIENT_KEYS, kind: 12, bind: 7, params: [50.0, 90.0, 0.0, 1.0, 0.0, 0.0] }];
        assert_eq!(written(&tm, false)[0].params[3], 1.0);
        assert_eq!(written(&tm, true)[0].params[3], 0.0);
    }

    fn goldens() -> Vec<(&'static str, Vec<u8>)> {
        let tm = model();
        let pal = TonePalette::default_light();
        let mut out = Vec::new();

        let l = layout(false);
        let mut enc = Encoder::new(l.view_w, l.view_h, BudgetCfg::KEYBOARD_THEME);
        assert!(emit_shade_keys(&mut enc, &tm, &pal, &l));
        out.push(("emit_shade_keys", enc.finish()));

        let mut enc = Encoder::new(l.view_w, l.view_h, BudgetCfg::KEYBOARD_THEME);
        for (i, k) in l.keys.iter().enumerate().take(5) {
            let style = i as u8;
            let mut tm = model();
            tm.press_style = style;
            tm.ops.key_fx = Some(model::KeyFx {
                press_style: style,
                flags: match style { 2 => 0x02, 3 => 0x01, _ => 0 },
                scale_x: if style == 1 { 0.94 } else { 1.0 },
                scale_y: if style == 1 { 0.94 } else { 1.0 },
                pressed_text: (style == 2).then_some((0xFFFF_FFFF, 0xFFFF_FFFF)),
                glow: (style == 2).then_some((pal.accent, pal.accent)),
                glow_radius: if style == 2 { 10.0 } else { 0.0 },
            });
            assert!(enc.push());
            emit_press(&mut enc, &tm, &pal, &l, i, k, pal.key_char, 1.0, None);
            assert!(emit_key_fx(&mut enc, &tm, &l, i));
            enc.pop();
        }
        out.push(("emit_key_fx_presses", enc.finish()));

        for (name, reduce) in [("emit_popovers", false), ("emit_popovers_reduce_motion", true)] {
            let l = layout(reduce);
            let mut enc = Encoder::new(l.view_w, l.view_h, BudgetCfg::KEYBOARD_THEME);
            assert!(emit_popover_styles(&mut enc, &tm, &l));
            out.push((name, enc.finish()));
        }

        let mut enc = Encoder::new(l.view_w, l.view_h, BudgetCfg::KEYBOARD_THEME);
        assert!(enc.push());
        assert!(emit_ambients(&mut enc, &tm, &l, AMBIENT_KEYS));
        assert!(enc.rect(10.0, 10.0, 20.0, 20.0, pal.accent, FillOpts::default()));
        enc.pop();
        out.push(("emit_ambient_keys", enc.finish()));
        out
    }

    #[test]
    fn emit_goldens_validate_and_match_the_committed_files() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Tests/mdl1-v3-keys/emit");
        let bless = std::env::var_os("MEW_BLESS").is_some();
        let mut stale = Vec::new();
        for (name, bytes) in goldens() {
            assert_eq!(validate_with_max_version(&bytes, 1 << 20, 65_535, VERSION_V3).map(|_| ()), Ok(()), "{name}");
            assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), VERSION_V3, "{name}");
            let path = dir.join(format!("{name}.mdl1"));
            if std::fs::read(&path).ok().as_deref() == Some(bytes.as_slice()) {
                continue;
            }
            if bless {
                std::fs::create_dir_all(&dir).expect("mkdir");
                std::fs::write(&path, &bytes).expect("write");
            } else {
                stale.push(name);
            }
        }
        assert!(stale.is_empty(), "differs (MEW_BLESS=1 rewrites): {stale:?}");
    }

    #[test]
    fn reduce_motion_drops_only_the_rise() {
        let gs = goldens();
        let find = |n: &str| gs.iter().find(|(name, _)| *name == n).map(|(_, b)| b.clone()).expect("golden");
        let (moving, still) = (find("emit_popovers"), find("emit_popovers_reduce_motion"));
        let diff: Vec<usize> = (0..moving.len()).filter(|&i| moving[i] != still[i]).collect();
        // rise_ms of each of the three ops (op +44..+48), nothing else
        assert_eq!(moving.len(), still.len());
        assert!(!diff.is_empty() && diff.iter().all(|&i| (i - 16) % 52 >= 44 && (i - 16) % 52 < 48), "{diff:?}");
    }

    #[test]
    fn open_keys_get_no_shader_face_and_dimmed_keys_keep_their_alpha() {
        let pal = TonePalette::default_light();
        let ops_of = |tm: &ThemeModel, l: &LayoutState| {
            let mut enc = Encoder::new(l.view_w, l.view_h, BudgetCfg::KEYBOARD_THEME);
            assert!(emit_shade_keys(&mut enc, tm, &pal, l));
            enc.finish()
        };
        let mut tm = model();
        let mut l = layout(false);
        l.keys[3].dimmed = true;
        l.keys[4].dimmed = true;
        let bytes = ops_of(&tm, &l);
        assert_eq!(validate_with_max_version(&bytes, 1 << 20, 65_535, VERSION_V3).map(|_| ()), Ok(()));
        // SHADE_KEYS(28 lit) PUSH ALPHA(0.45) SHADE_KEYS(2 dimmed) POP
        let mut at = HEADER_LEN;
        let mut seen = Vec::new();
        while at < bytes.len() {
            let size = usize::from(u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]));
            seen.push((bytes[at], if bytes[at] == OP_SHADE_KEYS { u16::from_le_bytes([bytes[at + 6], bytes[at + 7]]) } else { 0 }));
            at += size;
        }
        assert_eq!(seen, [(OP_SHADE_KEYS, 28), (OP_PUSH, 0), (OP_ALPHA, 0), (OP_SHADE_KEYS, 2), (OP_POP, 0)]);
        tm.key_open = true;
        assert_eq!(ops_of(&tm, &l).len(), HEADER_LEN, "open keys draw no plate for the shader");
    }

    #[test]
    fn the_reference_raster_takes_the_lists_but_draws_none_of_the_key_ops() {
        let frame = FrameState::default();
        let blank = |l: &LayoutState| {
            let enc = Encoder::new(l.view_w, l.view_h, BudgetCfg::KEYBOARD_THEME);
            crate::raster::rasterize_rgba(&enc.finish(), &frame, 1.0).expect("empty list")
        };
        let l = layout(false);
        let (w, h, empty) = blank(&l);
        for name in ["emit_shade_keys", "emit_popovers"] {
            let (_, bytes) = goldens().into_iter().find(|(n, _)| *n == name).expect("golden");
            let (rw, rh, px) = crate::raster::rasterize_rgba(&bytes, &frame, 1.0).expect("a v3 list validates");
            assert_eq!((rw, rh), (w, h), "{name}");
            assert_eq!(px, empty, "{name}: the reference raster has no drawing for it yet");
        }
    }

    #[test]
    fn a_theme_without_these_ops_writes_nothing() {
        let tm = ThemeModel::default();
        let (l, pal) = (layout(false), TonePalette::default_light());
        let mut enc = Encoder::new(l.view_w, l.view_h, BudgetCfg::KEYBOARD_THEME);
        assert!(enc.push());
        assert!(emit_shade_keys(&mut enc, &tm, &pal, &l));
        assert!(emit_key_fx(&mut enc, &tm, &l, 0));
        assert!(emit_popover_styles(&mut enc, &tm, &l));
        assert!(emit_ambients(&mut enc, &tm, &l, AMBIENT_KEYS));
        assert_eq!(enc.op_count(), 1);
    }

    #[test]
    fn glow_stepped_and_open_presses_are_reported_undrawn() {
        assert_eq!(press_style_undrawn(0), None);
        assert_eq!(press_style_undrawn(1), None);
        for style in 2..=4 {
            assert!(press_style_undrawn(style).is_some());
        }
    }
}
