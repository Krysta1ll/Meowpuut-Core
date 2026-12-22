//! `ref-raster-custom-shader-standin`: the reference raster runs an author's `deckShader` / `capShader` (`kind = 16`)
//! on the CPU from the GLSL text of the draw list, instead of drawing a built-in look-alike.

use meowpuut_kdl::builder::{build_keyboard, LayoutState, ThemeSource};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::raster::Rasterizer;
use meowpuut_script::drawlist::FrameState;
use meowpuut_script::ParamOverrides;

fn phone() -> LayoutState {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle capture"), false);
    idle_bar(&mut l);
    l
}

/// The GLSL text the keyboard builder wrote for the theme's function with `shader_id`.
fn glsl_of(src: &str, id: u16) -> String {
    use meowpuut_script::drawlist::{OpIter, OP_SHADER_DEF};
    let mdl = build_keyboard(ThemeSource::Meow { source: src, params: &ParamOverrides::default() }, &phone()).expect("builds");
    let (_, it) = OpIter::new_checked(&mdl, 1 << 20, u16::MAX).expect("valid");
    it.filter(|op| op.opcode == OP_SHADER_DEF && op.flags == 2 && u16::from_le_bytes([op.payload[0], op.payload[1]]) == id)
        .map(|op| {
            let len = usize::from(u16::from_le_bytes([op.payload[14], op.payload[15]]));
            String::from_utf8(op.payload[16..16 + len].to_vec()).expect("utf8")
        })
        .next()
        .expect("a GLSL SHADER_DEF")
}

/// A 402 x 297 black view with `glsl` bound to id 2 over all of it, replayed at `frame`.
fn replay(glsl: &str, frame: &FrameState) -> (Rasterizer<'static>, u32, u32) {
    use meowpuut_script::drawlist::{BudgetCfg, Encoder};
    use meowpuut_script::shade::Target;
    let mut e = Encoder::new(402.0, 297.0, BudgetCfg::KEYBOARD_THEME);
    e.clear(0x0000_00FF);
    assert!(e.shader_def_target(2, Target::Glsl, 255, 0x3E6B_68FF, glsl));
    assert!(e.shade(2, 0.0, 0.0, 402.0, 297.0));
    let mut r = Rasterizer::new(402.0, 297.0, 1.0, None);
    r.replay(&e.finish(), frame).expect("valid list");
    let (w, h) = (r.width_px, r.height_px);
    (r, w, h)
}

fn px(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * w + x) * 4) as usize;
    [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
}

const DECK: &str = "@meow 8.0 for keyboard.theme
palette light {
  deck: #000000
  keys: #F3F6FA text #1B2733
  accent: #3E6B68
}
fn ramp(uv: vec2, time: num) -> vec4 { return vec4(uv.x, uv.y, 0.0, 1.0) }
deckShader @ 100% { use ramp }
";

#[test]
fn a_deck_shader_runs_its_own_function_with_the_top_left_origin() {
    let (r, w, h) = replay(&glsl_of(DECK, 2), &FrameState::default());
    assert!(r.undrawn_shaders.is_empty());
    let rgba = r.into_rgba8();
    // Between keys at the very top of the view: red follows x, green follows y (uv.y = 0 at the top).
    let (left, right) = (px(&rgba, w, w / 10, 4), px(&rgba, w, w * 9 / 10, 4));
    let (left_u, right_u) = ((w / 10) as f32 + 0.5, (w * 9 / 10) as f32 + 0.5);
    assert!(right[0] > left[0] + 100, "red grows to the right: {left:?} {right:?}");
    let (top, low) = (px(&rgba, w, w / 2, 3), px(&rgba, w, w / 2, h / 8));
    assert!(low[1] > top[1] + 10, "green grows downward: {top:?} {low:?}");
    // The deck's alpha is capped at 0.92 by the wrapper (§10.4): over black it is 0.92 * the ramp.
    for (got, u) in [(left, left_u), (right, right_u)] {
        let expect = (0.92 * u / w as f32 * 255.0).round() as i32;
        assert!((i32::from(got[0]) - expect).abs() <= 2, "{got:?} vs {expect}");
    }
}

#[test]
fn a_shader_that_does_not_parse_is_listed_not_replaced() {
    use meowpuut_script::drawlist::{BudgetCfg, Encoder, FrameState};
    use meowpuut_script::shade::{shader_def_op, Target};
    // Hand-framed list: one SHADER_DEF (GLSL, text the interpreter does not understand) and a SHADE over the view.
    let mut e = Encoder::new(64.0, 64.0, BudgetCfg::KEYBOARD_THEME);
    e.clear(0x2040_80FF);
    assert!(e.shader_def_target(7, Target::Glsl, 255, 0xFFFF_FFFF, "void main() { discard; }"));
    assert!(e.shade(7, 0.0, 0.0, 64.0, 64.0));
    let mdl = e.finish();
    let mut r = Rasterizer::new(64.0, 64.0, 1.0, None);
    r.replay(&mdl, &FrameState::default()).expect("valid list");
    assert_eq!(r.undrawn_shaders, [7]);
    let _ = shader_def_op;
    let rgba = r.into_rgba8();
    assert_eq!(px(&rgba, 64, 32, 32), [0x20, 0x40, 0x80, 0xFF], "the base is untouched: no look-alike band");
}

const CAP: &str = "@meow 8.0 for keyboard.theme
palette light {
  deck: #000000
  keys: #F3F6FA text #1B2733
  accent: #3E6B68
}
fn glint(keyUV: vec2, deckUV: vec2) -> vec4 { return vec4(keyUV.x, deckUV.y, 0.0, 1.0) }
capShader @ 100% { use glint }
";

#[test]
fn a_cap_shader_gets_the_key_and_deck_coordinates_in_view_pixels() {
    use meowpuut_script::drawlist::{BudgetCfg, Encoder, ShapeKind};
    use meowpuut_script::shade::Target;
    let mut e = Encoder::new(402.0, 297.0, BudgetCfg::KEYBOARD_THEME);
    e.clear(0x0000_00FF);
    assert!(e.shader_def_target(3, Target::Glsl, 255, 0x3E6B_68FF, &glsl_of(CAP, 3)));
    assert!(e.shade_rect(3, ShapeKind::Rect, false, 100.0, 200.0, 80.0, 40.0, 0.0, [0.0, 0.0, 1.0, 1.0], 0xF3F6_FAFF));
    let mut r = Rasterizer::new(402.0, 297.0, 1.0, None);
    r.replay(&e.finish(), &FrameState::default()).expect("valid list");
    let w = r.width_px;
    let rgba = r.into_rgba8();
    // keyUV.x runs 0..1 across the key; deckUV.y is the pixel row over the whole view; a cap is not alpha-capped.
    for (x, y) in [(105u32, 205u32), (170, 205), (140, 235)] {
        let got = px(&rgba, w, x, y);
        let want = [(x as f32 + 0.5 - 100.0) / 80.0, (y as f32 + 0.5) / 297.0].map(|v| (v * 255.0).round() as i32);
        assert!((i32::from(got[0]) - want[0]).abs() <= 2 && (i32::from(got[1]) - want[1]).abs() <= 2, "({x},{y}) {got:?} vs {want:?}");
    }
    assert_eq!(px(&rgba, w, 50, 50), [0, 0, 0, 255], "outside the key nothing is drawn");
}
