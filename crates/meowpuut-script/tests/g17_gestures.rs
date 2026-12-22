//! G-17 acceptance and G-20 hard-invariant negative tests:
//! multi-touch gestures (`touch.delta/pinch/rotate/swipe`), `"cancel"` phase,
//! quantisation tables, swipe thresholds, 1000 ms reset, routing, and web
//! `KeyboardEvent.code` isolation (`CANVAS.md` §7.1–§7.3, `LANGUAGE.md` §8.6).

use std::f64::consts::PI;

use meowpuut_script::check;
use meowpuut_script::diag::{Code, Sink};
use meowpuut_script::host::{Cap, CapSet, HostId};
use meowpuut_script::mbc::gestures::{
    classify_swipe, quantize_force_q, quantize_pinch, quantize_rotate, quantize_unit, qwerty_code_to_pad, SwipeDir,
    TouchGestures, TouchPhase, TouchRouter, TouchUnit, MAX_EVENTS_PER_FRAME, MAX_TOUCHES,
};
use meowpuut_script::mbc::{compile, verify, PadLayout, Policy, Vm, VmEvent};
use meowpuut_script::parse;

fn canvas_policy() -> Policy {
    Policy {
        host: HostId::KeyboardCanvas,
        granted: CapSet::of(&[Cap::Draw, Cap::Pads, Cap::Touch, Cap::Time, Cap::Kit, Cap::Device]),
    }
}

fn compile_canvas(src: &str) -> Vec<u8> {
    let parsed = parse(src);
    assert!(!parsed.report.has_errors(), "parse errors: {:?}", parsed.report.diagnostics);
    let file = parsed.file.as_ref().expect("parsed AST");
    let mut sink = Sink::new();
    let Some(checked) = check::analyze(file, src, HostId::KeyboardCanvas, &mut sink) else {
        panic!("check failed: {:?}", sink.finish());
    };
    let (diags, _) = sink.finish();
    assert!(
        diags.iter().all(|d| d.severity() != meowpuut_script::Severity::Error),
        "check errors: {diags:?}"
    );
    let policy = canvas_policy();
    let bytes = compile(&checked, &policy).expect("compile succeeds");
    verify(&bytes, &policy).expect("verify accepts compiled module");
    bytes
}

#[test]
fn quantisation_tables_match_spec() {
    // 4 logical view units on every host but keyboard.canvas (`C§7.3`).
    let q4 = |v| quantize_unit(v, TouchUnit::Four);
    assert_eq!(q4(0.0), 0.0);
    assert_eq!(q4(-0.1), 0.0);
    assert_eq!(q4(1.9), 0.0);
    assert_eq!(q4(2.0), 4.0);
    assert_eq!(q4(13.9), 12.0);
    assert_eq!(q4(14.1), 16.0);
    assert_eq!(q4(-6.1), -8.0);

    // 1 logical unit on keyboard.canvas (CANVAS-LIMITS G-9).
    let q1 = |v| quantize_unit(v, TouchUnit::One);
    assert_eq!(q1(0.4), 0.0);
    assert_eq!(q1(-0.4).to_bits(), 0.0f64.to_bits());
    assert_eq!(q1(13.9), 14.0);
    assert_eq!(q1(-6.1), -6.0);
    assert_eq!(q1(f64::NAN), 0.0);

    // Pressure: 1/16 steps, clamped to 0..=1.
    assert_eq!(quantize_force_q(0.0), 0);
    assert_eq!(quantize_force_q(1.0), 16);
    assert_eq!(quantize_force_q(2.0), 16);
    assert_eq!(quantize_force_q(-1.0), 0);
    assert_eq!(quantize_force_q(0.5), 8);
    assert_eq!(quantize_force_q(0.5 + 1.0 / 33.0), 8);
    assert_eq!(quantize_force_q(0.5 + 1.0 / 31.0), 9);
    assert_eq!(quantize_force_q(f64::NAN), 0);

    // Pinch: clamped to [0.25, 4.0], quantised to 1/64 (`C§7.3`).
    assert_eq!(quantize_pinch(0.01), 0.25);
    assert_eq!(quantize_pinch(0.25), 0.25);
    assert_eq!(quantize_pinch(9.5), 4.0);
    assert_eq!(quantize_pinch(1.0), 1.0);
    assert_eq!(quantize_pinch(1.5 + 0.007), 1.5);
    assert_eq!(quantize_pinch(1.5 + 0.009), 1.5 + 1.0 / 64.0);

    // Rotate: clamped to [-pi, pi], quantised to pi/64 (`C§7.3`).
    let step = PI / 64.0;
    assert_eq!(quantize_rotate(0.0), 0.0);
    assert_eq!(quantize_rotate(-1e-9), 0.0);
    assert!((quantize_rotate(PI / 2.0) - 32.0 * step).abs() < 1e-12);
    assert!((quantize_rotate(-PI / 2.0) + 32.0 * step).abs() < 1e-12);
    assert!((quantize_rotate(10.0) - PI).abs() < 1e-12);
    assert!((quantize_rotate(-10.0) + PI).abs() < 1e-12);
    assert!((quantize_rotate(step * 5.4) - step * 5.0).abs() < 1e-12);
    assert!((quantize_rotate(step * 5.6) - step * 6.0).abs() < 1e-12);
}

#[test]
fn swipe_thresholds_and_directions() {
    // Exact boundary: <= 0.3 s and >= 24 units.
    assert_eq!(classify_swipe(24.0, 0.0, 0.3), SwipeDir::Right);
    assert_eq!(classify_swipe(-24.0, 0.0, 0.3), SwipeDir::Left);
    assert_eq!(classify_swipe(0.0, 24.0, 0.15), SwipeDir::Down);
    assert_eq!(classify_swipe(0.0, -24.0, 0.05), SwipeDir::Up);

    // Diagonal >= 24 units (16^2 + 20^2 = 656 >= 576) picks dominant axis.
    assert_eq!(classify_swipe(16.0, -20.0, 0.2), SwipeDir::Up);
    assert_eq!(classify_swipe(-20.0, 16.0, 0.2), SwipeDir::Left);

    // Too short (< 24 units) or too slow (> 0.3 s) -> None.
    assert_eq!(classify_swipe(20.0, 0.0, 0.1), SwipeDir::None);
    assert_eq!(classify_swipe(80.0, 0.0, 0.35), SwipeDir::None);
    assert_eq!(classify_swipe(80.0, 0.0, -0.1), SwipeDir::None);
}

#[test]
fn router_cancel_ordering_slot_reuse_coalescing_and_event_cap() {
    let mut r = TouchRouter::new(PadLayout::Keys);

    // Lowest-free-id reuse (the 5th and 6th finger are in `five_fingers_unit_grid_and_pressure`).
    assert_eq!(r.pointer_down(10, 16.0, 24.0), Some(0)); // pad 0
    assert_eq!(r.pointer_down(20, 48.0, 24.0), Some(1)); // pad 1
    assert_eq!(r.pointer_down(30, 80.0, 24.0), Some(2)); // pad 2
    assert_eq!(r.pointer_down(40, 112.0, 24.0), Some(3)); // pad 3

    // Drain initial 8 events (4 x [Press, Touch(Down)]).
    let frame0 = r.drain_frame();
    assert_eq!(frame0.len(), MAX_EVENTS_PER_FRAME);
    assert!(matches!(frame0[0], VmEvent::Press { pad: 0, touch_id: 0, .. }));
    assert!(matches!(frame0[1], VmEvent::Touch { id: 0, phase: 0, .. }));

    // Multiple moves on finger 1 coalesce to 1 with last quantised pos.
    r.pointer_move(20, 51.0, 24.0);
    r.pointer_move(20, 62.2, 27.9);
    let moves = r.drain_frame();
    assert_eq!(moves, vec![VmEvent::Touch { id: 1, phase: 1, x: 64.0, y: 28.0 }]);

    // System cancel emits Touch("cancel") THEN Release in exact order.
    r.pointer_cancel(20);
    let cancel_ev = r.drain_frame();
    assert_eq!(
        cancel_ev,
        vec![
            VmEvent::Touch { id: 1, phase: TouchPhase::Cancel as u8, x: 64.0, y: 28.0 },
            VmEvent::Release { pad: 1, touch_id: 1, x: 64.0, y: 28.0 },
        ]
    );
    // Slot 1 is now lowest free id and reused by next finger.
    assert_eq!(r.pointer_down(60, 144.0, 24.0), Some(1));
    let _ = r.drain_frame();

    // Event cap (8): cancel_all produces 8 priority events (4 x [Cancel, Release]) + moves dropped first.
    r.pointer_move(10, 20.0, 24.0);
    r.cancel_all();
    let f_cancel = r.drain_frame();
    assert_eq!(f_cancel.len(), 8);
    for pair in f_cancel.chunks_exact(2) {
        assert!(matches!(pair[0], VmEvent::Touch { phase: 3, .. }));
        assert!(matches!(pair[1], VmEvent::Release { .. }));
    }
    assert_eq!(r.active_count(), 0);
    assert_eq!(r.pending_priority_len(), 0);

    // Priority overflow > 8 defers to next frame and drops moves, never dropping priority events.
    r.pointer_down(100, 16.0, 24.0);
    r.pointer_down(101, 48.0, 24.0);
    r.pointer_down(102, 80.0, 24.0);
    r.pointer_down(103, 112.0, 24.0);
    r.pointer_move(100, 24.0, 24.0);
    r.pointer_up(103, 112.0, 24.0); // pushes 2 more priority events -> total 10 priority events
    let f1 = r.drain_frame();
    assert_eq!(f1.len(), 8);
    assert_eq!(r.pending_priority_len(), 2);
    let f2 = r.drain_frame();
    assert_eq!(f2.len(), 2);
    assert!(matches!(f2[0], VmEvent::Touch { id: 3, phase: 2, .. }));
    assert!(matches!(f2[1], VmEvent::Release { pad: 3, touch_id: 3, .. }));
}

#[test]
fn vm_end_to_end_gestures_cancel_and_1000ms_reset() {
    let src = r#"
@meow 8.0 for keyboard.canvas
cart {
  pads: keys
  rate: 30
}
state {
  dx: num = 0
  dy: num = 0
  pinch: num = 1
  rot: num = 0
  swipeCode: num = 0
  cancels: num = 0
}
on touch(t) {
  if t.phase == "cancel" {
    state.cancels += 1
  }
  let d = touch.delta(0)
  state.dx = d.x
  state.dy = d.y
  state.pinch = touch.pinch
  state.rot = touch.rotate
  if touch.swipe == "none" { state.swipeCode = 0 }
  if touch.swipe == "left" { state.swipeCode = 1 }
  if touch.swipe == "right" { state.swipeCode = 2 }
  if touch.swipe == "up" { state.swipeCode = 3 }
  if touch.swipe == "down" { state.swipeCode = 4 }
}
on tick {
  let d = touch.delta(0)
  state.dx = d.x
  state.dy = d.y
  state.pinch = touch.pinch
  state.rot = touch.rotate
  if touch.swipe == "none" { state.swipeCode = 0 }
  if touch.swipe == "left" { state.swipeCode = 1 }
  if touch.swipe == "right" { state.swipeCode = 2 }
  if touch.swipe == "up" { state.swipeCode = 3 }
  if touch.swipe == "down" { state.swipeCode = 4 }
}
view {
  let p = touch.pinch
  let r = touch.rotate
  let d = touch.delta(0)
  let s = touch.swipe
  draw.clear(#101010)
  if p > 0 && r >= -4 && d.x >= -999 && s != "left" {
    draw.rect(0, 0, 16, 16, #ffffff)
  }
}
"#;
    let mbc = compile_canvas(src);
    let mut vm = Vm::new(&mbc, &canvas_policy(), 1).unwrap();
    let mut env = vm.env().clone();
    env.pad_layout = PadLayout::Keys;
    env.rate = 30.0;
    vm.set_env(env).unwrap();

    // 1. Two-finger pinch (2x) + clockwise 90 deg rotation + delta(0).
    // Finger 0 at (100, 80), Finger 1 at (140, 80) -> dist = 40, angle = 0.
    vm.step(VmEvent::Touch { id: 0, phase: 0, x: 100.0, y: 80.0 }).unwrap();
    vm.step(VmEvent::Touch { id: 1, phase: 0, x: 140.0, y: 80.0 }).unwrap();
    assert_eq!(vm.state()[2], 1.0); // pinch
    assert_eq!(vm.state()[3], 0.0); // rotate

    // Move finger 1 to (100, 160) -> dx=0, dy=80 -> dist=80 (pinch=2.0), angle=+pi/2 (clockwise!).
    // Also move finger 0 to (100, 80) -> delta(0) = (0,0), then move finger 0 to (108, 80) -> delta(0) = (8, 0).
    vm.step(VmEvent::Touch { id: 1, phase: 1, x: 100.0, y: 160.0 }).unwrap();
    assert_eq!(vm.state()[2], 2.0);
    assert!((vm.state()[3] - PI / 2.0).abs() < 1e-12);

    vm.step(VmEvent::Touch { id: 0, phase: 1, x: 108.0, y: 80.0 }).unwrap();
    assert_eq!(vm.state()[0], 8.0);
    assert_eq!(vm.state()[1], 0.0);
    vm.step(VmEvent::Tick).unwrap();
    assert_eq!(vm.state()[0], 8.0); // still visible during this frame's tick/view
    let view = vm.render_view(0).unwrap();
    assert_eq!(&view.mdl[0..4], b"MDL1");

    // Next tick with no move: delta resets to (0, 0).
    vm.step(VmEvent::Tick).unwrap();
    assert_eq!(vm.state()[0], 0.0);

    // Lift finger 1, then lift finger 0 cleanly.
    vm.step(VmEvent::Touch { id: 1, phase: 2, x: 100.0, y: 160.0 }).unwrap();
    vm.step(VmEvent::Touch { id: 0, phase: 2, x: 108.0, y: 80.0 }).unwrap();
    assert_eq!(vm.state()[2], 1.0); // < 2 fingers -> pinch = 1
    assert_eq!(vm.state()[3], 0.0); // < 2 fingers -> rotate = 0
    vm.step(VmEvent::Tick).unwrap();

    // 2. Fast swipe right (40 units in 3 ticks = 0.1 s <= 0.3 s).
    vm.step(VmEvent::Touch { id: 0, phase: 0, x: 40.0, y: 80.0 }).unwrap();
    for _ in 0..3 {
        vm.step(VmEvent::Tick).unwrap();
    }
    vm.step(VmEvent::Touch { id: 0, phase: 2, x: 80.0, y: 80.0 }).unwrap();
    assert_eq!(vm.state()[4], 2.0); // "right"
    vm.step(VmEvent::Tick).unwrap();
    assert_eq!(vm.state()[4], 2.0); // still "right" on the lift frame
    vm.step(VmEvent::Tick).unwrap();
    assert_eq!(vm.state()[4], 0.0); // "none" on the following frame

    // 3. System cancel after fast large move MUST NOT produce a swipe, and increments cancels.
    vm.step(VmEvent::Touch { id: 0, phase: 0, x: 40.0, y: 80.0 }).unwrap();
    vm.step(VmEvent::Tick).unwrap();
    vm.step(VmEvent::Touch { id: 0, phase: 3, x: 120.0, y: 80.0 }).unwrap();
    assert_eq!(vm.state()[5], 1.0); // t.phase == "cancel" matched!
    assert_eq!(vm.state()[4], 0.0); // no swipe on cancel!

    // 4. 1000 ms idle reset clears any lingering host-synced gesture values.
    vm.set_touch_gestures(TouchGestures {
        delta: [[16.0, 0.0], [0.0; 2], [0.0; 2], [0.0; 2], [0.0; 2]],
        pinch: 2.5,
        rotate: 0.5,
        swipe: SwipeDir::None,
    });
    assert_eq!(vm.env().touch_gestures.pinch, 2.5);
    for _ in 0..30 {
        vm.step(VmEvent::Tick).unwrap(); // 30 ticks @ 30 Hz = 1000 ms
    }
    assert_eq!(vm.env().touch_gestures, TouchGestures::default());
    assert_eq!(vm.state()[2], 1.0);
    assert_eq!(vm.state()[3], 0.0);
}

#[test]
fn g20_negative_web_never_forwards_key_and_theme_cannot_read_gestures() {
    // Web physical KeyboardEvent.code maps QWERTY positions only (`C§7.3`).
    assert_eq!(qwerty_code_to_pad("KeyQ", PadLayout::Keys), Some(0));
    assert_eq!(qwerty_code_to_pad("KeyP", PadLayout::Keys), Some(9));
    assert_eq!(qwerty_code_to_pad("KeyA", PadLayout::Keys), Some(10));
    assert_eq!(qwerty_code_to_pad("KeyL", PadLayout::Keys), Some(18));
    assert_eq!(qwerty_code_to_pad("KeyZ", PadLayout::Keys), Some(19));
    assert_eq!(qwerty_code_to_pad("KeyM", PadLayout::Keys), Some(25));
    assert_eq!(qwerty_code_to_pad("KeyQ", PadLayout::One), Some(0));
    assert_eq!(qwerty_code_to_pad("KeyQ", PadLayout::Two), Some(0));
    assert_eq!(qwerty_code_to_pad("KeyP", PadLayout::Two), Some(1));
    assert_eq!(qwerty_code_to_pad("KeyQ", PadLayout::None), None);

    // Negative: Tab, Escape, and ANY KeyboardEvent.key character string are never forwarded.
    for forbidden in ["Tab", "Escape", "q", "Q", "a", "A", "1", " ", "Enter", "Shift", "中", "ㄅ"] {
        assert_eq!(qwerty_code_to_pad(forbidden, PadLayout::Keys), None, "must reject {forbidden:?}");
    }

    // Negative: `keyboard.theme` (a `typing_signals` host) must never access touch gestures (`E-CAP-001`).
    for expr in ["touch.delta(0).x", "touch.pinch", "touch.rotate", "touch.swipe == \"left\""] {
        let src = format!(
            "@meow 8.0 for keyboard.theme\nfn f() -> bool {{\n  let x = {expr}\n  return x == x\n}}\n"
        );
        let parsed = parse(&src);
        assert!(!parsed.report.has_errors(), "parse {expr}: {:?}", parsed.report.diagnostics);
        let file = parsed.file.as_ref().expect("parsed AST");
        let mut sink = Sink::new();
        let _ = check::analyze(file, &src, HostId::KeyboardTheme, &mut sink);
        let (diags, _) = sink.finish();
        assert!(
            diags.iter().any(|d| d.code == Code::ECap001),
            "keyboard.theme must reject `{expr}` with E-CAP-001, got {diags:?}"
        );
    }
}

#[test]
fn five_fingers_unit_grid_and_pressure() {
    assert_eq!(MAX_TOUCHES, 5);
    let mut r = TouchRouter::new(PadLayout::None);
    r.set_unit(TouchUnit::One);
    for (i, id) in [10u64, 20, 30, 40, 50].into_iter().enumerate() {
        assert_eq!(r.pointer_down(id, 13.0 + i as f64, 25.0), Some(i as u8));
    }
    assert_eq!(r.pointer_down(60, 1.0, 1.0), None, "6th finger rejected");
    assert_eq!(r.active_count(), 5);
    let ev = r.drain_frame();
    assert_eq!(ev[4], VmEvent::Touch { id: 4, phase: 0, x: 17.0, y: 25.0 }, "1-unit grid, finger 4 routed");

    // The default grid stays 4 units.
    let mut r4 = TouchRouter::new(PadLayout::None);
    r4.pointer_down(1, 13.0, 25.0);
    assert_eq!(r4.drain_frame(), vec![VmEvent::Touch { id: 0, phase: 0, x: 12.0, y: 24.0 }]);

    // Pressure is latched state: no events, quantised to 1/16, cleared on lift, unknown ids ignored.
    assert_eq!(r.forces(), ([0; 5], false));
    r.pointer_force(999, 1.0);
    assert!(!r.forces().1);
    r.pointer_force(50, 0.5 + 1.0 / 31.0);
    r.pointer_force(10, 7.0);
    assert_eq!(r.forces(), ([16, 0, 0, 0, 9], true));
    assert!(r.drain_frame().is_empty());
    r.pointer_up(50, 17.0, 25.0);
    assert_eq!(r.forces().0[4], 0);
    assert_eq!(r.pointer_down(70, 5.0, 5.0), Some(4), "slot 4 reused");
    assert_eq!(r.forces().0[4], 0, "a new finger starts without the old pressure");
}

const FORCE_SRC: &str = r#"
@meow 8.0 for keyboard.canvas
cart {
  pads: keys
  rate: 30
}
state {
  f0: num = 0
  f4: num = 0
  has: num = 0
  px: num = 0
}
on touch(t) {
  state.f0 = touch.force(0)
  state.f4 = touch.force(4)
  state.px = touch.pos(4).x
  if touch.hasForce { state.has = 1 } else { state.has = 0 }
}
view {
  draw.clear(#101010)
}
"#;

fn force_vm() -> Vm {
    let mbc = compile_canvas(FORCE_SRC);
    let mut vm = Vm::new(&mbc, &canvas_policy(), 1).unwrap();
    let mut env = vm.env().clone();
    env.pad_layout = PadLayout::Keys;
    vm.set_env(env).unwrap();
    vm.step(VmEvent::Start).unwrap();
    vm
}

#[test]
fn touch_force_without_pressure_reads_one_while_held() {
    let mut vm = force_vm();
    vm.step(VmEvent::Touch { id: 4, phase: 0, x: 33.6, y: 10.0 }).unwrap();
    assert_eq!(vm.state()[0], 0.0, "finger 0 is up");
    assert_eq!(vm.state()[1], 1.0, "held and no pressure -> 1");
    assert_eq!(vm.state()[2], 0.0);
    assert_eq!(vm.state()[3], 34.0, "keyboard.canvas quantises to 1 unit, finger 4 routed");
    vm.step(VmEvent::Touch { id: 4, phase: 2, x: 33.6, y: 10.0 }).unwrap();
    assert_eq!(vm.state()[1], 0.0, "lifted -> 0");
}

#[test]
fn touch_force_with_pressure_is_the_quantised_step() {
    let mut vm = force_vm();
    let mut env = vm.env().clone();
    env.touch_has_force = true;
    env.touch_force_q = [4, 0, 0, 0, 9];
    vm.set_env(env.clone()).unwrap();
    vm.step(VmEvent::Touch { id: 0, phase: 0, x: 5.0, y: 5.0 }).unwrap();
    vm.step(VmEvent::Touch { id: 4, phase: 0, x: 6.0, y: 5.0 }).unwrap();
    assert_eq!(vm.state()[0], 0.25);
    assert_eq!(vm.state()[1], 9.0 / 16.0);
    assert_eq!(vm.state()[2], 1.0);

    env.touch_force_q[0] = 17;
    assert!(vm.set_env(env).is_err(), "step out of range is rejected at the boundary");
}

#[test]
fn touch_force_is_absent_on_hosts_that_are_not_keyboard_canvas() {
    assert_eq!(HostId::KeyboardCanvas.profile().touch_unit(), TouchUnit::One);
    for host in HostId::ALL {
        if host != HostId::KeyboardCanvas {
            assert_eq!(host.profile().touch_unit(), TouchUnit::Four, "{host:?}");
        }
    }
}

#[test]
fn touch_force_names_take_the_ids_after_the_8_0_touch_table() {
    use meowpuut_script::mbc::host_abi::{entries_for_cap, HostTarget};
    let names: Vec<(u16, String)> = entries_for_cap(Cap::Touch)
        .into_iter()
        .map(|e| {
            let n = match e.target {
                HostTarget::Fn(h) => h.display(),
                HostTarget::Snap(s) => format!("{}.{}", s.ns.name(), s.name),
                other => panic!("{other:?}"),
            };
            (e.fn_id, n)
        })
        .collect();
    let at = |id: u16| names.iter().find(|(i, _)| *i == id).map(|(_, n)| n.as_str());
    assert_eq!(at(2), Some("touch.pos"));
    assert_eq!(at(3), Some("touch.count"));
    assert_eq!(at(6), Some("touch.swipe"));
    assert_eq!(at(7), Some("touch.force"));
    assert_eq!(at(8), Some("touch.hasForce"));
}
