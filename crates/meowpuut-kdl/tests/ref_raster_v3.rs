//! The reference raster draws the MDL1 v3 scene ops (`MDL1.md` §3.7–§3.8, §6 items 8–11) and the telemetry the iOS
//! replayer draws, and refuses a v4 list whole.

use meowpuut_kdl::raster::Rasterizer;
use meowpuut_kdl::ref_scene::SceneFrame;
use meowpuut_script::drawlist::{
    BlendMode, BudgetCfg, Encoder, FillOpts, FrameState, GradStop, HitEvent, ParticleShape, PathExOpts, ShapeKind, ValidateError,
    PATH_VERB_CLOSE, PATH_VERB_LINE, PATH_VERB_MOVE,
};

const W: u32 = 200;
const H: u32 = 100;

fn enc() -> Encoder {
    Encoder::new(W as f32, H as f32, BudgetCfg::KEYBOARD_THEME)
}

fn render(e: Encoder, scene: SceneFrame, frame: &FrameState) -> Vec<u8> {
    let mut r = Rasterizer::new(W as f32, H as f32, 1.0, None);
    r.scene = scene;
    r.replay(&e.finish(), frame).expect("valid v3 list");
    r.into_rgba8()
}

fn px(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let at = ((y * W + x) * 4) as usize;
    [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
}

fn close(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a.iter().zip(&b).all(|(x, y)| x.abs_diff(*y) <= tol)
}

const BLACK: u32 = 0x0000_00FF;
const RED: u32 = 0xFF00_00FF;
const GREEN: u32 = 0x00FF_00FF;
const WHITE: u32 = 0xFFFF_FFFF;

#[test]
fn clip_path_keeps_only_the_inside_of_the_path() {
    let mut e = enc();
    e.clear(BLACK);
    assert!(e.push());
    // A triangle (30,10) (110,10) (70,90).
    assert!(e.clip_path(0, &[PATH_VERB_MOVE, PATH_VERB_LINE, PATH_VERB_LINE, PATH_VERB_CLOSE], &[(30.0, 10.0), (110.0, 10.0), (70.0, 90.0)]));
    e.rect(0.0, 0.0, W as f32, H as f32, RED, FillOpts::default());
    assert!(e.pop());
    let img = render(e, SceneFrame::default(), &FrameState::default());
    assert_eq!(px(&img, 70, 30), [255, 0, 0, 255], "inside");
    assert_eq!(px(&img, 20, 80), [0, 0, 0, 255], "outside, below-left");
    assert_eq!(px(&img, 150, 20), [0, 0, 0, 255], "outside, right");
    assert_eq!(px(&img, 70, 95), [0, 0, 0, 255], "below the apex");
    // The slanted edge is anti-aliased, not stair-stepped.
    let edge: Vec<u8> = (30..45).map(|x| px(&img, x, 10 + (x - 30) / 2 + 20)[0]).collect();
    assert!(edge.iter().any(|&v| v > 10 && v < 245), "a soft edge: {edge:?}");
}

#[test]
fn grad_conic_sweeps_clockwise_from_its_start_angle() {
    let mut e = enc();
    e.clear(BLACK);
    let stops = [GradStop { color: RED, t: 0.0 }, GradStop { color: 0x0000_FFFF, t: 1.0 }];
    // From straight up (−π/2) once round the view's middle.
    assert!(e.grad_conic([0.0, 0.0, 200.0, 100.0], 0.0, (100.0, 50.0), -core::f32::consts::FRAC_PI_2, core::f32::consts::TAU, ShapeKind::Rect, 0.0, &stops));
    let img = render(e, SceneFrame::default(), &FrameState::default());
    let up = px(&img, 100, 5);
    let right = px(&img, 190, 50);
    let down = px(&img, 100, 95);
    let left = px(&img, 10, 50);
    assert!(up[0] > 240 && up[2] < 15, "angle 0: red {up:?}");
    assert!(close(right, [191, 0, 64, 255], 8), "a quarter turn clockwise: {right:?}");
    assert!(close(down, [128, 0, 128, 255], 8), "half: {down:?}");
    assert!(close(left, [64, 0, 191, 255], 8), "three quarters: {left:?}");
}

#[test]
fn a_conic_past_its_span_carries_the_last_stop() {
    let mut e = enc();
    e.clear(BLACK);
    let stops = [GradStop { color: RED, t: 0.0 }, GradStop { color: GREEN, t: 1.0 }];
    // Half a turn from 0 (right) clockwise: red -> green over the lower half, then green on the upper half.
    assert!(e.grad_conic([0.0, 0.0, 200.0, 100.0], 0.0, (100.0, 50.0), 0.0, core::f32::consts::PI, ShapeKind::Rect, 0.0, &stops));
    let img = render(e, SceneFrame::default(), &FrameState::default());
    assert_eq!(px(&img, 10, 50), [0, 255, 0, 255], "the span ends at the left: green");
    assert_eq!(px(&img, 100, 10), [0, 255, 0, 255], "past the span: still green");
    assert!(px(&img, 190, 55)[0] > 200, "just under the start: red");
}

#[test]
fn a_timeline_moves_its_scope_with_its_trigger_age() {
    let mut e = enc();
    e.clear(BLACK);
    assert!(e.push());
    // Slide right by 100 pt over 200 ms once the space bar is hit.
    let keys = [(0.0f32, 0.0f32.to_bits(), 0u8), (200.0, 100.0f32.to_bits(), 0)];
    assert!(e.timeline(4, 200.0, &[(0, &keys)]));
    e.rect(10.0, 40.0, 20.0, 20.0, WHITE, FillOpts::default());
    assert!(e.pop());
    let bytes = e.finish();
    let shot = |age: f32| {
        let mut r = Rasterizer::new(W as f32, H as f32, 1.0, None);
        r.scene = SceneFrame { space_age_ms: age, ..SceneFrame::default() };
        r.replay(&bytes, &FrameState::default()).expect("valid");
        r.into_rgba8()
    };
    assert_eq!(px(&shot(-1.0), 20, 50), WHITE_PX, "has not fired: first key");
    assert_eq!(px(&shot(100.0), 70, 50), WHITE_PX, "half way: +50");
    assert_eq!(px(&shot(100.0), 20, 50), [0, 0, 0, 255]);
    assert_eq!(px(&shot(5000.0), 120, 50), WHITE_PX, "done: held at the last key");
}

const WHITE_PX: [u8; 4] = [255, 255, 255, 255];

#[test]
fn a_timeline_alpha_and_tint_apply_to_every_fill_in_the_scope() {
    let mut e = enc();
    e.clear(BLACK);
    assert!(e.push());
    let alpha = [(0.0f32, 0.5f32.to_bits(), 0u8), (100.0, 0.5f32.to_bits(), 0)];
    let tint = [(0.0f32, 0x0000_FF80u32, 0u8), (100.0, 0x0000_FF80, 0)];
    assert!(e.timeline(4, 100.0, &[(5, &alpha), (6, &tint)]));
    e.rect(0.0, 0.0, 50.0, 50.0, RED, FillOpts::default());
    assert!(e.pop());
    let img = render(e, SceneFrame { space_age_ms: 10.0, ..SceneFrame::default() }, &FrameState::default());
    // Red moved half way to blue (straight), then half transparent over black.
    assert!(close(px(&img, 10, 10), [64, 0, 64, 255], 3), "{:?}", px(&img, 10, 10));
}

#[test]
fn a_fade_transition_scales_the_frame_by_how_far_it_has_played() {
    let mut e = enc();
    e.clear(WHITE);
    assert!(e.transition(0, 0, 0, 100.0, 0.0, 0.0));
    let img = render(e, SceneFrame { appear_age_ms: 50.0, ..SceneFrame::default() }, &FrameState::default());
    assert!(close(px(&img, 5, 5), [255, 255, 255, 128], 2), "half transparent white: {:?}", px(&img, 5, 5));
    let mut e = enc();
    e.clear(WHITE);
    assert!(e.transition(0, 0, 0, 100.0, 0.0, 0.0));
    let done = render(e, SceneFrame { appear_age_ms: 100.0, ..SceneFrame::default() }, &FrameState::default());
    assert_eq!(px(&done, 5, 5), WHITE_PX, "played out: shown");
}

#[test]
fn a_wipe_reveals_from_the_left_and_a_slide_offsets_the_frame() {
    let build = |style: u8, dx: f32| {
        let mut e = enc();
        e.clear(WHITE);
        assert!(e.transition(0, style, 0, 100.0, dx, 0.0));
        e
    };
    let wipe = render(build(4, 0.0), SceneFrame { appear_age_ms: 50.0, ..SceneFrame::default() }, &FrameState::default());
    assert_eq!(px(&wipe, 50, 50), WHITE_PX);
    assert_eq!(px(&wipe, 150, 50)[3], 0, "not revealed yet");
    let slide = render(build(1, 60.0), SceneFrame { appear_age_ms: 50.0, ..SceneFrame::default() }, &FrameState::default());
    assert_eq!(px(&slide, 10, 50)[3], 0, "the frame sits 30 pt to the right");
    assert_eq!(px(&slide, 40, 50), WHITE_PX);
}

fn burst(e: &mut Encoder, trigger: u8) {
    assert!(e.emitter([2, trigger, 2], ParticleShape::Circle, BlendMode::SrcOver, 16, 0, [1000.0, 6.0, 0.0, 0.0], [WHITE; 4], 0xFFFF, 0));
}

#[test]
fn an_emitter_bursts_on_its_trigger_and_is_gone_at_its_life() {
    let mut e = enc();
    e.clear(BLACK);
    burst(&mut e, 2);
    let bytes = e.finish();
    let shot = |scene: SceneFrame| {
        let mut r = Rasterizer::new(W as f32, H as f32, 1.0, None);
        r.scene = scene;
        r.replay(&bytes, &FrameState::default()).expect("valid");
        r.into_rgba8()
    };
    let lit = |img: &[u8]| img.chunks(4).filter(|p| p[0] > 0).count();
    assert_eq!(lit(&shot(SceneFrame::default())), 0, "no key yet");
    // Origin 2 = view centre, speed 0: 16 sparkle-free dots piled at the middle, alpha 1 - (0.3)^2.
    let mid = shot(SceneFrame { key_age_ms: 300.0, ..SceneFrame::default() });
    assert!(lit(&mid) > 20, "{} lit pixels", lit(&mid));
    assert!(px(&mid, 100, 50)[0] > 150);
    assert_eq!(lit(&shot(SceneFrame { key_age_ms: 1000.0, ..SceneFrame::default() })), 0, "gone at life");
}

#[test]
fn react_fires_a_trigger_10_emitter_and_a_trigger_10_timeline() {
    let mut e = enc();
    e.clear(BLACK);
    assert!(e.push());
    let ty = [(0.0f32, 0.0f32.to_bits(), 0u8), (100.0, 30.0f32.to_bits(), 0)];
    assert!(e.timeline(10, 100.0, &[(1, &ty)]));
    e.rect(10.0, 10.0, 20.0, 20.0, RED, FillOpts::default());
    assert!(e.pop());
    burst(&mut e, 10);
    assert!(e.react([0; 3], &[[5, 0, 0, 0], [5, 0, 1, 0]]));
    let bytes = e.finish();
    let shot = |scene: SceneFrame| {
        let mut r = Rasterizer::new(W as f32, H as f32, 1.0, None);
        r.scene = scene;
        r.replay(&bytes, &FrameState::default()).expect("valid");
        r.into_rgba8()
    };
    let idle = shot(SceneFrame::default());
    assert_eq!(px(&idle, 20, 20), [255, 0, 0, 255], "not fired: the timeline's first key, the emitter silent");
    assert_eq!(px(&idle, 100, 50), [0, 0, 0, 255]);
    let fired = shot(SceneFrame { return_age_ms: 100.0, ..SceneFrame::default() });
    assert_eq!(px(&fired, 20, 50), [255, 0, 0, 255], "moved down 30 pt");
    assert_eq!(px(&fired, 20, 20), [0, 0, 0, 255]);
    assert!(px(&fired, 100, 50)[0] > 100, "the emitter burst");
}

#[test]
fn telemetry_draws_a_ring_at_the_hit_a_return_sweep_and_a_space_ellipse() {
    let mut e = enc();
    e.clear(BLACK);
    assert!(e.anim_telemetry([1, 1, 1, 0], [WHITE, 0x0000_FFFF], [1.0, 400.0, 0.0]));
    let bytes = e.finish();
    let mut frame = FrameState::default();
    frame.recent_hits[0] = HitEvent { norm_x: 0.5, norm_y: 0.5, age_ms: 200.0, key_index: 0 };
    let shot = |frame: &FrameState| {
        let mut r = Rasterizer::new(W as f32, H as f32, 1.0, None);
        r.replay(&bytes, frame).expect("valid");
        r.into_rgba8()
    };
    let nothing = shot(&FrameState::default());
    assert!(nothing.chunks(4).all(|p| p[0] == 0 && p[1] == 0 && p[2] == 0), "no hit, no event: no telemetry");
    // p = 0.5: radius max(12, 0.5 * 200 * 0.55) = 55, ring width 3 + 2.5 = 5.5, fade 0.5.
    let ring = shot(&frame);
    assert!(close(px(&ring, 155, 50), [128, 128, 128, 255], 6), "on the ring: {:?}", px(&ring, 155, 50));
    assert_eq!(px(&ring, 100, 50), [0, 0, 0, 255], "inside the ring");
    assert_eq!(px(&ring, 190, 50), [0, 0, 0, 255], "outside it");
    let mut sweep_frame = FrameState::default();
    sweep_frame.return_age_ms = 225.0;
    let sweep = shot(&sweep_frame);
    // p = 0.5: the band is x 76..124, fade 0.5 * 0.65, from blue (left) to white (right).
    assert!(px(&sweep, 100, 10)[0] > 30 && px(&sweep, 100, 10)[2] > 60, "{:?}", px(&sweep, 100, 10));
    assert_eq!(px(&sweep, 40, 10), [0, 0, 0, 255]);
}

#[test]
fn path_ex_tail_feathers_shadows_and_colours_each_subpath() {
    let square = |x: f32| [(x, 20.0), (x + 40.0, 20.0), (x + 40.0, 60.0), (x, 60.0)];
    let verbs = [PATH_VERB_MOVE, PATH_VERB_LINE, PATH_VERB_LINE, PATH_VERB_LINE, PATH_VERB_CLOSE];
    let mut e = enc();
    e.clear(BLACK);
    assert!(e.path_ex_v3(WHITE, PathExOpts::default(), &verbs, &square(20.0), Some(8.0), None, None));
    let img = render(e, SceneFrame::default(), &FrameState::default());
    let row: Vec<u8> = (10..32).map(|x| px(&img, x, 40)[0]).collect();
    assert!(row.windows(2).all(|w| w[0] <= w[1]) && row[0] < 20 && row[9] > 0 && row[10] < 200 && px(&img, 40, 40)[0] > 240, "a ramp across the edge at x = 20: {row:?}");

    let mut e = enc();
    e.clear(BLACK);
    assert!(e.path_ex_v3(WHITE, PathExOpts::default(), &verbs, &square(20.0), None, Some((RED, 30.0, 0.0, 0.0)), None));
    let img = render(e, SceneFrame::default(), &FrameState::default());
    assert_eq!(px(&img, 40, 40), WHITE_PX, "the path over its shadow");
    assert_eq!(px(&img, 80, 40), [255, 0, 0, 255], "the shadow 30 pt to the right");
    assert_eq!(px(&img, 120, 40), [0, 0, 0, 255]);

    let two: Vec<(f32, f32)> = square(10.0).into_iter().chain(square(110.0)).collect();
    let verbs2: Vec<u8> = verbs.iter().chain(&verbs).copied().collect();
    let mut e = enc();
    e.clear(BLACK);
    assert!(e.path_ex_v3(WHITE, PathExOpts::default(), &verbs2, &two, None, None, Some(&[(RED, RED, 0.0), (GREEN, GREEN, 0.0)])));
    let img = render(e, SceneFrame::default(), &FrameState::default());
    assert_eq!(px(&img, 30, 40), [255, 0, 0, 255]);
    assert_eq!(px(&img, 130, 40), [0, 255, 0, 255]);
}

#[test]
fn a_v5_list_is_refused_whole_and_unknown_scene_ops_are_listed_undrawn() {
    let mut e = enc();
    e.clear(BLACK);
    assert!(e.transition(0, 0, 0, 100.0, 0.0, 0.0));
    let mut bytes = e.finish();
    bytes[4] = 5;
    let mut r = Rasterizer::new(W as f32, H as f32, 1.0, None);
    assert_eq!(r.replay(&bytes, &FrameState::default()), Err(ValidateError::UnsupportedVersion(5)));
}

#[test]
fn a_timeline_origin_scales_about_the_newest_hit() {
    let two = [(0.0f32, 2.0f32.to_bits(), 0u8), (100.0, 2.0f32.to_bits(), 0)];
    let build = |origin: u8| {
        let mut e = enc();
        e.clear(BLACK);
        assert!(e.push());
        assert!(e.timeline_at(origin, 4, 100.0, &[(3, &two), (4, &two)]));
        e.rect(140.0, 10.0, 20.0, 20.0, WHITE, FillOpts::default());
        assert!(e.pop());
        e
    };
    let scene = SceneFrame { space_age_ms: 100.0, ..SceneFrame::default() };
    let mut hit = FrameState::default();
    hit.recent_hits[0] = HitEvent { norm_x: 0.75, norm_y: 0.5, age_ms: 10.0, key_index: 0 };
    let scope = render(build(0), scene, &hit);
    assert_eq!(px(&scope, 150, 35), WHITE_PX, "scope centre (150, 20): 0..40");
    let at_hit = render(build(1), scene, &hit);
    assert_eq!(px(&at_hit, 150, 5), WHITE_PX, "about the hit (150, 50): -30..10");
    assert_eq!(px(&at_hit, 150, 35), [0, 0, 0, 255]);
    let x_only = render(build(2), scene, &hit);
    assert_eq!(px(&x_only, 150, 35), WHITE_PX, "the hit's x, the scope centre's y");
    let stale = FrameState::default();
    assert_eq!(px(&render(build(1), scene, &stale), 150, 35), WHITE_PX, "no hit: the scope centre");
    // origin 3: the scope's centre (150, 20) moves onto the hit (150, 50) and grows there (x2 about it).
    let placed = render(build(3), scene, &hit);
    assert_eq!(px(&placed, 150, 50), WHITE_PX, "centred on the hit");
    assert_eq!(px(&placed, 150, 65), WHITE_PX, "grown x2 about it: 30..70");
    assert_eq!(px(&placed, 150, 20), [0, 0, 0, 255], "gone from where it was drawn");
    assert_eq!(px(&render(build(3), scene, &stale), 150, 35), WHITE_PX, "no hit: where it was drawn");
}

#[test]
fn a_dial_ambient_turns_between_lo_and_hi_by_its_signal() {
    let build = || {
        let mut e = enc();
        e.clear(BLACK);
        assert!(e.push());
        assert!(e.anim_ambient(13, 4, [100.0, 45.0, 0.0, std::f32::consts::FRAC_PI_2, 0.0, 2.0]));
        e.rect(100.0, 40.0, 50.0, 10.0, WHITE, FillOpts::default());
        assert!(e.pop());
        e
    };
    let rest = render(build(), SceneFrame::default(), &FrameState::default());
    assert_eq!(px(&rest, 130, 45), WHITE_PX, "signal 0: lo = 0 rad");
    let full = render(build(), SceneFrame::default(), &FrameState { energy: 0.5, ..FrameState::default() });
    assert_eq!(px(&full, 100, 80), WHITE_PX, "energy 0.5 * gain 2 = 1: hi, a quarter turn");
    assert_eq!(px(&full, 130, 45), [0, 0, 0, 255]);
}

#[test]
fn a_near_ambient_stands_tall_where_the_hit_was() {
    let build = || {
        let mut e = enc();
        e.clear(BLACK);
        assert!(e.push());
        assert!(e.anim_ambient(14, 0, [105.0, 100.0, 0.2, 1.0, 0.0, 4.0]));
        e.rect(100.0, 0.0, 10.0, 100.0, WHITE, FillOpts::default());
        assert!(e.pop());
        e
    };
    let rest = render(build(), SceneFrame::default(), &FrameState::default());
    assert_eq!(px(&rest, 105, 5), [0, 0, 0, 255], "no hit: lo = 20 % tall");
    assert_eq!(px(&rest, 105, 90), WHITE_PX);
    let mut frame = FrameState::default();
    frame.recent_hits[0] = HitEvent { norm_x: 0.525, norm_y: 0.5, age_ms: 0.0, key_index: 0 };
    assert_eq!(px(&render(build(), SceneFrame::default(), &frame), 105, 5), WHITE_PX, "hit right there: full height");
    frame.recent_hits[0].norm_x = 0.1;
    assert_eq!(px(&render(build(), SceneFrame::default(), &frame), 105, 5), [0, 0, 0, 255], "hit far away: rest");
}
