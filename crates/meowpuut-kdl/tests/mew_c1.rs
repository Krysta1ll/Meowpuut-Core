//! Mew master plan v2.1, C1: one micro golden per fix in the Mew theme pipeline (`build_keyboard` with
//! `ThemeSource::Meow`), each built on the same small theme.

use meowpuut_kdl::builder::{build_keyboard, built_clock_hz, BuildError, LayoutState, ThemeSource};
use meowpuut_script::Code;
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_script::fold::ParamOverrides;

const BASE: &str = "@meow 8.0 for keyboard.theme

surface {
  material: enamel 72%
  glass: cloud soft
}

palette light {
  deck: #EFE6DE -> #E3D9D0 @ 180deg
  bar: #F4EEE8 ink #2B2520 / #7A7068
  pill: #3E6B68 -> #2E5250 text #FFFFFF
  keys: #F6F1EC util #E4DCD4 text #2B2520 border #CFC5BB accent #3E6B68
}

palette dark {
  deck: #26221F -> #1D1A18 @ 180deg
  bar: #2F2A26 ink #F4EEE8 / #A89E95
  pill: #6E9C98 -> #4F7C78 text #FFFFFF
  keys: #3A342F util #2F2A26 text #F4EEE8 border #4A433D accent #6E9C98
}
";

fn phone(dark: bool, clock_ms: f32) -> LayoutState {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle capture"), dark);
    idle_bar(&mut l);
    l.clock_ms = clock_ms;
    l
}

fn try_build(extra: &str, layout: &LayoutState) -> Result<Vec<u8>, BuildError> {
    let src = format!("{BASE}{extra}");
    build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, layout)
}

fn build(extra: &str, layout: &LayoutState) -> Vec<u8> {
    try_build(extra, layout).unwrap_or_else(|e| match e {
        BuildError::Script(r) => panic!("build: {:?}", r.diagnostics),
        e => panic!("build: {e:?}"),
    })
}

/// The codes the front end gave for a theme it rejected.
fn rejected(extra: &str) -> Vec<Code> {
    match try_build(extra, &phone(false, 0.0)) {
        Err(BuildError::Script(r)) => r.diagnostics.iter().map(|d| d.code).collect(),
        other => panic!("expected the front end to reject it, got {:?}", other.map(|l| l.len())),
    }
}

/// mew-static-view-30hz: a view that never sees the clock asks for none and is the same list at every clock; one
/// that calls `draw.field` keeps its clock and moves with it.
#[test]
fn a_view_that_never_sees_the_clock_asks_for_none() {
    let still = "view backdrop {\n  draw.rect(0, 0, box.w, 40, #3E6B6833)\n  draw.circle(box.w * 0.8, 30, 18, #C9A96E)\n}\n";
    let at0 = build(still, &phone(false, 0.0));
    assert_eq!(built_clock_hz(), 0, "a still view needs no clock");
    let later = build(still, &phone(false, 2500.0));
    assert_eq!(built_clock_hz(), 0);
    assert_eq!(at0, later, "a still view draws the same at every clock");

    let field = "view backdrop {\n  draw.field(\"sea\", 0, 0, box.w, 120, {cell: 6, passes: 1})\n}\n";
    let at0 = build(field, &phone(false, 0.0));
    assert_eq!(built_clock_hz(), 30, "draw.field keeps its clock");
    let later = build(field, &phone(false, 2500.0));
    assert_ne!(at0, later, "the field moves with the clock");
}

/// mew-budget-silent-drop, theme-view-32k-silent-drop: a view past its budget is an E-BUD-004 error, never a view
/// drawn in part. The budget is `THEME_VIEW_BUDGET` (16f4f2d raised it to 2 048 ops, 256 KiB, 2 048 area units) and the
/// path limits of `meowpuut_script::limits` (4 096 verbs a path, 16 384 points a view). A full-view wash is 64 units,
/// so 32 washes are the whole area budget and 33 are past it; ops, path verbs and view points each.
#[test]
fn a_view_past_its_budget_is_an_error_not_a_view_drawn_in_part() {
    let washes = |n: usize| format!("view backdrop {{\n  for i in 0..{n} {{\n    draw.rect(0, 0, box.w, box.h, #3E6B6808)\n  }}\n}}\n");
    assert_eq!(rejected(&washes(33)), [Code::EBud004], "area");
    // Past the 2 048 ops of one view: 2 100 one-point dots.
    let ops = "view backdrop {\n  for i in 0..2100 {\n    draw.rect(i % 400, i / 8, 1, 1, #3E6B6808)\n  }\n}\n";
    assert_eq!(rejected(ops), [Code::EBud004], "ops");
    // 4 200 lines in one path (one loop runs at most 4 096 times, E-BND-002, so two of 2 100).
    let verbs = "view backdrop {\n  draw.path(#3E6B68, {width: 1}) {\n    path.move(0, 0)\n    for j in 0..2 {\n      for i in 0..2100 {\n        path.line(i % 400, j * 100 + i / 32)\n      }\n    }\n  }\n}\n";
    assert_eq!(rejected(verbs), [Code::EBud004], "path verbs");
    // Two paths each inside the 4 096 verbs / 12 288 points of one path, 18 002 points together.
    let curves = "  draw.path(#3E6B68, {width: 1}) {\n    path.move(0, 0)\n    for i in 0..3000 {\n      path.cubic(i % 400, 1, i % 400, 2, i % 400, i / 16)\n    }\n  }\n";
    let points = format!("view backdrop {{\n{curves}{curves}}}\n");
    assert_eq!(rejected(&points), [Code::EBud004], "view points");
    // Within the budget, all of it is drawn: the whole area budget is still a view.
    build(&washes(32), &phone(false, 0.0));
}


/// The corner of every filled key-shape silhouette in `list`, to 0.01 pt.
fn silhouette_radii(list: &[u8]) -> Vec<f32> {
    use meowpuut_script::drawlist::{OpIter, OP_SILHOUETTE};
    let (_, ops) = OpIter::new_checked(list, 1 << 22, u16::MAX).expect("valid list");
    ops.filter(|op| op.opcode == OP_SILHOUETTE && op.payload[37] == 0)
        .map(|op| (f32::from_le_bytes(op.payload[16..20].try_into().unwrap()) * 100.0).round() / 100.0)
        .collect()
}

/// mew-round-radius-overridden: a theme's own `r` is the keycap corner; the layout's radius sizes round corners
/// only when the theme gives none.
#[test]
fn a_theme_radius_wins_over_the_layout_radius() {
    let mut layout = phone(false, 0.0);
    // Neither the theme's 4 pt nor the 8.5 pt default, so each radius below has one source.
    for k in &mut layout.keys {
        k.corner_radius = 11.0;
    }
    let plain = silhouette_radii(&build("keycap {\n  style: shape rrect\n}\n", &layout));
    assert!(plain.contains(&11.0), "no theme radius: the layout's");
    let themed = silhouette_radii(&build("keycap {\n  style: shape rrect r 4pt\n}\n", &layout));
    assert!(themed.contains(&4.0), "the theme's 4 pt is drawn");
    assert!(!themed.contains(&11.0), "the layout's 11 pt no longer overrides it");
}

/// mew-capshader-covers-skirt: with a sculpted keycap, the cap shader covers the face (the key less its depth and
/// border) and leaves the skirt below it to the skirt colour.
#[test]
fn the_cap_shader_stops_at_the_face_above_the_skirt() {
    use meowpuut_script::drawlist::{OpIter, OP_SHADE_RECT};
    let layout = phone(false, 0.0);
    let theme = "keycap {\n  style: border 1pt\n  sculpt: depth 3pt skirt #614D82 / #A38AC2\n}\n\
fn glint(keyUV: vec2, time: num) -> vec4 {\n  return vec4(vec3(keyUV.y), 0.3)\n}\ncapShader @ 50% { use glint }\n";
    let list = build(theme, &layout);
    let f = |p: &[u8], i: usize| f32::from_le_bytes(p[i..i + 4].try_into().unwrap());
    let (_, ops) = OpIter::new_checked(&list, 1 << 22, u16::MAX).expect("valid list");
    let shaded: Vec<_> = ops.filter(|op| op.opcode == OP_SHADE_RECT).map(|op| (f(op.payload, 4), f(op.payload, 8), f(op.payload, 16))).collect();
    assert_eq!(shaded.len(), layout.keys.len(), "one shaded face per key");
    for (x, y, h) in shaded {
        let k = layout.keys.iter().find(|k| k.x == x && k.y == y).expect("a shaded face sits on a key");
        assert_eq!(h, k.h - 4.0, "key {}: the face is the key less 3 pt depth and 1 pt border", k.id);
    }
}

/// theme-path-scheme-color-dropped: a `draw.path` colour and its gradient `to` written as `scheme(light, dark)` are
/// drawn in the appearance's colour, as every other `draw.*` is, not as transparent.
#[test]
fn a_path_takes_its_scheme_colour_like_every_draw() {
    use meowpuut_script::drawlist::{OpIter, OP_PATH_EX};
    let view = "view backdrop {\n  draw.path(scheme(#C04030, #3060C0), {width: 2, to: scheme(#E0B040, #40C0A0), angle: 0}) {\n    path.move(10, 10)\n    path.line(200, 60)\n  }\n}\n";
    for (dark, from, to) in [(false, 0xC040_30FF_u32, 0xE0B0_40FF_u32), (true, 0x3060_C0FF, 0x40C0_A0FF)] {
        let list = build(view, &phone(dark, 0.0));
        let (_, ops) = OpIter::new_checked(&list, 1 << 22, u16::MAX).expect("valid list");
        let paths: Vec<_> = ops.filter(|op| op.opcode == OP_PATH_EX).map(|op| op.payload.to_vec()).collect();
        assert_eq!(paths.len(), 1, "the path is drawn");
        let p = &paths[0];
        let u = |i: usize| u32::from_le_bytes(p[i..i + 4].try_into().unwrap());
        assert_eq!((u(0), u(p.len() - 8)), (from, to), "dark {dark}: the colour and `to` take this appearance's side");
    }
}

/// mew-gradient-angle-mismatch (the view's half): `draw.linearGrad` at 45deg runs at 45° on screen on a long, flat
/// box, its axis spanning the box corner to corner, instead of being squashed toward the horizontal by the box's shape.
#[test]
fn a_view_gradient_angle_is_the_angle_on_screen() {
    use meowpuut_script::drawlist::{OpIter, OP_GRAD_LINEAR};
    let view = "view backdrop {\n  draw.linearGrad(20, 10, 200, 20, #3E6B68, #F6F1EC, {angle: 45deg})\n}\n";
    let list = build(view, &phone(false, 0.0));
    let (_, ops) = OpIter::new_checked(&list, 1 << 22, u16::MAX).expect("valid list");
    let f = |p: &[u8], i: usize| f32::from_le_bytes(p[4 * i..4 * i + 4].try_into().unwrap());
    // Payload: x, y, w, h, r, then the axis p0, p1.
    let axes: Vec<[f32; 4]> = ops
        .filter(|op| op.opcode == OP_GRAD_LINEAR && [0, 1, 2, 3].map(|i| f(op.payload, i)) == [20.0, 10.0, 200.0, 20.0])
        .map(|op| [5, 6, 7, 8].map(|i| f(op.payload, i)))
        .collect();
    assert_eq!(axes.len(), 1, "the view's one gradient: {axes:?}");
    let [x0, y0, x1, y1] = axes[0];
    assert!(((x1 - x0) - (y1 - y0)).abs() < 1.0e-3, "45° on screen, not squashed by the 10:1 box: {:?}", axes[0]);
    // Projected extent of a 200 × 20 box on the 45° axis: (200 + 20) / √2.
    let len = (x1 - x0).hypot(y1 - y0);
    assert!((len - 220.0 / std::f32::consts::SQRT_2).abs() < 1.0e-2, "corner to corner: {len}");
}

/// core-balloon-top-unclamped: a key too near the top of the view for the 54 pt balloon keeps the balloon's head
/// inside the view, as its sides already are.
#[test]
fn the_press_balloon_stays_inside_the_top_of_the_view() {
    use meowpuut_script::drawlist::{OpIter, OP_PATH_BEZIER};
    let mut layout = phone(false, 0.0);
    layout.keys[0].y = 20.0;
    layout.popup_key = Some(0);
    let list = build("", &layout);
    let (_, ops) = OpIter::new_checked(&list, 1 << 22, u16::MAX).expect("valid list");
    // The balloon outline: 13 verbs (padded to 16) after colour, width and the two counts.
    let tops: Vec<f32> = ops
        .filter(|op| op.opcode == OP_PATH_BEZIER && u16::from_le_bytes([op.payload[8], op.payload[9]]) == 13)
        .map(|op| op.payload[28..].as_chunks::<8>().0.iter().map(|p| f32::from_le_bytes([p[4], p[5], p[6], p[7]])).fold(f32::MAX, f32::min))
        .collect();
    assert!(!tops.is_empty(), "the balloon is drawn");
    for top in tops {
        assert_eq!(top, 0.0, "the head's top sits on the view's top edge, not 32 pt above it");
    }
}

/// Reduce Motion (and the lite tier) under `kinematics`: a pressed key keeps its pressed colour and its sink but does
/// not spring, and its neighbours do not ripple; with motion the same press bounces and ripples.
#[test]
fn reduce_motion_keeps_the_press_and_drops_the_spring() {
    use meowpuut_script::drawlist::{eval_anim_key, FrameState, HitEvent, OpIter, TouchSlot, OP_ANIM_KEY};
    let theme = "effects {\n  kinematics: stiffness 210 damping 0.52 sink 2.8pt ripple 58% tilt 3.5deg\n}\n";
    // Over the 850 ms a hit rings: the pressed key's lowest and highest sink, the neighbours' widest move, and
    // whether the pressed key showed its press throughout.
    let ring = |reduce: bool, tier: u8| {
        let mut layout = phone(false, 0.0);
        (layout.reduce_motion, layout.effects_tier) = (reduce, tier);
        let list = build(theme, &layout);
        let (_, ops) = OpIter::new_checked(&list, 1 << 22, u16::MAX).expect("valid list");
        let keys: Vec<_> = ops.filter(|op| op.opcode == OP_ANIM_KEY).map(|op| (op.flags, op.payload.to_vec())).collect();
        let at = |p: &[u8], i: usize| f32::from_le_bytes(p[i..i + 4].try_into().unwrap());
        let (nx, ny) = (at(&keys[0].1, 20), at(&keys[0].1, 24));
        let (mut lo, mut hi, mut neighbours, mut pressed) = (f32::MAX, f32::MIN, 0.0f32, true);
        for age in (0..850).step_by(10) {
            let mut f = FrameState { clock_ms: 1000.0, ..FrameState::default() };
            f.touches[0] = TouchSlot { key_index: 0, active: true, down_ms: 1000.0 - age as f32, up_ms: -1.0 };
            f.recent_hits[0] = HitEvent { norm_x: nx, norm_y: ny, age_ms: age as f32, key_index: 0 };
            for (flags, p) in &keys {
                let t = eval_anim_key(p, *flags, &f).expect("68-byte ANIM_KEY");
                if p[..2] == [0, 0] {
                    (lo, hi) = (lo.min(t.dy), hi.max(t.dy));
                    pressed &= t.press_t == 1.0;
                } else {
                    neighbours = neighbours.max(t.dy.abs());
                }
            }
        }
        (lo, hi, neighbours, pressed)
    };
    let (lo, hi, neighbours, pressed) = ring(false, 1);
    assert!(hi - lo > 0.5 && neighbours > 0.05 && pressed, "with motion the press springs and ripples: {lo}..{hi}, {neighbours}");
    for (reduce, tier) in [(true, 1), (false, 0)] {
        let (lo, hi, neighbours, pressed) = ring(reduce, tier);
        assert_eq!((lo, hi), (2.8, 2.8), "reduce {reduce} tier {tier}: the key holds its 2.8 pt sink, no spring");
        assert_eq!(neighbours, 0.0, "reduce {reduce} tier {tier}: no ripple");
        assert!(pressed, "reduce {reduce} tier {tier}: the press still shows");
    }
}

/// C1s, core-reduce-motion-balloon-rise: the press balloon rises 2.5 pt into place only with motion; under Reduce
/// Motion or the lite tier it appears in place (iOS `show(animated: false)`), and is drawn the same otherwise.
#[test]
fn reduce_motion_shows_the_balloon_in_place() {
    use meowpuut_script::drawlist::{OpIter, OP_ANIM_ENTRY, OP_ANIM_KEY, OP_LAYER_REGION};
    let balloon = |reduce: bool, tier: u8| {
        let mut layout = phone(false, 0.0);
        (layout.reduce_motion, layout.effects_tier, layout.popup_key) = (reduce, tier, Some(0));
        let list = build("", &layout);
        let (_, ops) = OpIter::new_checked(&list, 1 << 22, u16::MAX).expect("valid list");
        let (rises, drawn): (Vec<_>, Vec<_>) =
            ops.map(|op| (op.opcode, op.payload.to_vec())).partition(|(opcode, _)| *opcode == OP_ANIM_ENTRY);
        (rises.len(), drawn)
    };
    let (rises, moving) = balloon(false, 1);
    assert_eq!(rises, 1, "with motion the balloon rises");
    for (reduce, tier) in [(true, 1), (false, 0)] {
        let (rises, still) = balloon(reduce, tier);
        assert_eq!(rises, 0, "reduce {reduce} tier {tier}: no rise");
        // Region headers carry op counts and content hashes, and ANIM_KEY its (stilled) spring: neither is drawn.
        let anim_free = |ops: &[(u8, Vec<u8>)]| -> Vec<(u8, Vec<u8>)> {
            ops.iter().filter(|(opcode, _)| ![OP_ANIM_KEY, OP_LAYER_REGION].contains(opcode)).cloned().collect()
        };
        assert_eq!(anim_free(&still), anim_free(&moving), "reduce {reduce} tier {tier}: the balloon itself is unchanged");
    }
}

/// core-press-grey: a theme that colours its own keys but names no pressed colour presses to its own face dimmed
/// to 0.86 (iOS UGC plate), not to the system grey #DCDBE3 / #7B7A80; a named `pressed` is used as written.
#[test]
fn a_pressed_key_is_its_own_face_dimmed_not_the_system_grey() {
    use meowpuut_script::drawlist::{OpIter, OP_ANIM_KEY};
    let pressed_fills = |extra: &str, dark: bool| {
        let list = build(extra, &phone(dark, 0.0));
        let (_, ops) = OpIter::new_checked(&list, 1 << 22, u16::MAX).expect("valid list");
        // ANIM_KEY colours: rest fill at 56, pressed fill at 60.
        let u = |p: &[u8], i: usize| u32::from_le_bytes(p[i..i + 4].try_into().unwrap());
        ops.filter(|op| op.opcode == OP_ANIM_KEY).map(|op| (u(op.payload, 56), u(op.payload, 60))).collect::<Vec<_>>()
    };
    for dark in [false, true] {
        let fills = pressed_fills("", dark);
        assert!(!fills.is_empty());
        for (rest, pressed) in fills {
            assert_ne!(pressed & 0xFFFF_FF00, if dark { 0x7B7A_8000 } else { 0xDCDB_E300 }, "dark {dark}: not the system grey");
            assert_eq!(pressed & 0xFFFF_FF00, rest & 0xFFFF_FF00, "dark {dark}: the key's own face");
            assert_eq!(pressed & 0xFF, ((rest & 0xFF) as f32 * 0.86).round() as u32, "dark {dark}: dimmed to 0.86");
        }
    }
    let named = "palette light {\n  keys: #F6F1EC util #E4DCD4 text #2B2520 pressed #D0C4B8\n}\n";
    let named = pressed_fills(named, false);
    assert!(named.iter().all(|&(_, p)| p >> 8 == 0xD0C4B8), "a named pressed colour is used as written: {named:08X?}");
}

/// shader-helper-param-named-hituv: a deck shader may pass `hitUV` down to its own helper, whatever the helper names
/// its parameter (§10.3: tainted values flow into pure functions); the shader entry itself still cannot be called.
#[test]
fn a_helper_may_name_its_parameter_hituv() {
    let shader = "fn fly(p: vec2, hitUV: vec2, t: num) -> num {\n  return clamp(1.0 - distance(p, hitUV) * 4.0 + 0.1 * sin(t), 0.0, 1.0)\n}\n\
fn sky(uv: vec2, time: num, hitUV: vec2) -> vec4 {\n  return vec4(vec3(0.2, 0.6, 0.3) * fly(uv, hitUV, time), 0.5)\n}\ndeckShader @ 40% { use sky }\n";
    build(shader, &phone(true, 0.0));
    let called = format!("{shader}let a = sky(vec2(0), 0, vec2(0)).x\n");
    assert_eq!(rejected(&called), [Code::ETnt001], "the entry is still bound by `use` only");
}

/// theme-view-sprite-blank: a sprite drawn in a keyboard theme's view reaches the screen. The keyboard's hosts have
/// no sprite table, so the list carries the sprite's own pixels; drawn at scale 4 it covers what a 12 pt rect in the
/// same `kit` colour covers, in the same colour, turned and flipped about its centre like a sprite from a table.
#[test]
fn a_sprite_in_a_theme_view_is_drawn_with_its_own_pixels() {
    use meowpuut_kdl::raster::rasterize_rgba;
    use meowpuut_script::drawlist::FrameState;
    let px = |extra: &str, at: &[(u32, u32)]| {
        let list = build(extra, &phone(false, 0.0));
        let (w, _, rgba) = rasterize_rgba(&list, &FrameState::default(), 1.0).expect("valid list");
        at.iter().map(|&(x, y)| rgba[((y * w + x) * 4) as usize..((y * w + x) * 4 + 4) as usize].to_vec()).collect::<Vec<_>>()
    };
    // A 3 × 2 sprite: accent across the top row, ink at the bottom right.
    let sprite = "sprite tag 3x2 [kit.accent, kit.ink] {\n  111\n  ..2\n}\n";
    // Scale 4 at (100, 120): the top row is y 116..120, the bottom row 120..124; columns x 94..98, 98..102, 102..106.
    let probes = [(96, 118), (104, 122), (96, 122)];
    let drawn = px(&format!("{sprite}view overlay {{\n  draw.sprite(tag, 100, 120, {{scale: 4}})\n}}\n"), &probes);
    let rects = px("view overlay {\n  draw.rect(94, 116, 12, 4, kit.accent)\n  draw.rect(102, 120, 4, 4, kit.ink)\n}\n", &probes);
    let bare = px("view overlay {\n}\n", &probes);
    assert_eq!(drawn[..2], rects[..2], "the sprite's cells are its palette's colours");
    assert_ne!(drawn[0], bare[0], "and they reach the screen");
    assert_eq!(drawn[2], bare[2], "a `.` cell stays clear");
    // Flipped, the ink cell moves to the bottom left.
    let flipped = px(&format!("{sprite}view overlay {{\n  draw.sprite(tag, 100, 120, {{scale: 4, flipX: true}})\n}}\n"), &probes);
    assert_eq!((&flipped[1], &flipped[2]), (&bare[1], &rects[1]), "flipX mirrors the sprite in its own frame");
}
