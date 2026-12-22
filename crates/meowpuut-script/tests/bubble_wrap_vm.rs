//! `presets/canvas/bubble_wrap.meow` played through the VM: what pops, what springs back, and the view's budgets at the
//! box sizes the hosts give it.

use meowpuut_script::drawlist::validate::validate;
use meowpuut_script::host::HostId;
use meowpuut_script::mbc::{Policy, Vm, VmEvent};
use meowpuut_script::{compile_mbc_cart, ParamOverrides};

const SOURCE: &str = include_str!("../presets/canvas/bubble_wrap.meow");
const DOWN: u8 = 0;
const MOVE: u8 = 1;
const UP: u8 = 2;

fn sheet(w: f64, h: f64) -> Vm {
    let policy = Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps };
    // With its shaders lowered, as the hosts load it.
    let (module, ..) = compile_mbc_cart(SOURCE, &policy, &ParamOverrides::default()).unwrap_or_else(|r| panic!("{}", r.render(SOURCE))).value;
    let mut vm = Vm::new(&module, &policy, 0xB0BB1E).expect("VM accepts compiler output");
    let mut env = vm.env().clone();
    (env.box_w, env.box_h, env.rate) = (w, h, 60.0);
    vm.set_env(env).expect("env");
    vm.step(VmEvent::Start).expect("start");
    vm
}

/// Steps, draws and returns how many pops were heard (and felt).
fn step(vm: &mut Vm, ev: VmEvent) -> usize {
    let out = vm.step(ev).expect("step");
    let pops = usize::from(out.haptic_len);
    assert!(usize::from(out.sfx_len) >= pops, "a pop is heard in the step it is felt");
    let max_ops = vm.view_limits.max_ops;
    let box_q = ((vm.env().box_w * 8.0) as u16, (vm.env().box_h * 8.0) as u16);
    let view = vm.render_view(0).expect("view");
    assert!(!view.dropped_ops && !view.dropped_area, "budget drop");
    let header = validate(view.mdl, 64 * 1024, max_ops).expect("valid MDL1");
    assert_eq!((header.view_w_q, header.view_h_q), box_q, "the list is as large as the box");
    pops
}

#[test]
fn a_touch_springs_back_a_press_pops_once_and_a_drag_pops_its_row() {
    let (w, h) = (390.0, 216.0);
    let mut vm = sheet(w, h);
    let at = |id, phase, x, y| VmEvent::Touch { id, phase, x, y };
    let mut pops = step(&mut vm, at(0, DOWN, 195.0, 108.0)) + step(&mut vm, at(0, UP, 195.0, 108.0));
    for _ in 0..30 {
        pops += step(&mut vm, VmEvent::Tick);
    }
    assert_eq!(pops, 0, "a brush springs back");

    step(&mut vm, at(0, DOWN, 195.0, 108.0));
    for _ in 0..40 {
        pops += step(&mut vm, VmEvent::Tick);
    }
    step(&mut vm, at(0, UP, 195.0, 108.0));
    assert_eq!(pops, 1, "a held press pops its bubble once");

    let mut row = step(&mut vm, at(1, DOWN, 10.0, 40.0));
    for i in 1..=38 {
        row += step(&mut vm, at(1, MOVE, 10.0 + 10.0 * f64::from(i), 40.0)) + step(&mut vm, VmEvent::Tick);
    }
    assert!((7..=10).contains(&row), "a drag pops the row under it, got {row}");

    // The same drag with late frames: 120 units between two reports.
    let mut vm = sheet(w, h);
    let mut late = step(&mut vm, at(1, DOWN, 10.0, 40.0));
    for x in [130.0, 250.0, 370.0, 390.0] {
        late += step(&mut vm, at(1, MOVE, x, 40.0)) + step(&mut vm, VmEvent::Tick);
    }
    assert!(late >= row, "late frames miss no bubble, got {late} of {row}");
}

#[test]
fn a_popped_sheet_makes_way_for_a_whole_one_at_every_size() {
    // iPhone upright and on its side, iPad, an Android phone and a wide tablet on their sides.
    for (w, h) in [(390.0, 216.0), (1060.0, 160.0), (690.0, 200.0), (867.0, 188.0), (1024.0, 200.0)] {
        let mut vm = sheet(w, h);
        // Fingers press every spot of the sheet until a sound comes without a tap: the next sheet slides in.
        let slid = (0..10_000).find(|i| {
            let at = f64::from(*i % 2400) * 9.0;
            let (x, y) = (at % w, (at / w).floor() * 9.0 % h);
            let pressed = vm.step(VmEvent::Touch { id: 0, phase: if i % 2400 == 0 { DOWN } else { MOVE }, x, y }).expect("touch").haptic_len;
            let out = vm.step(VmEvent::Tick).expect("tick");
            let view = vm.render_view(0).expect("view");
            assert!(!view.dropped_ops && !view.dropped_area, "{w}x{h}: budget drop, ops {}, area {}, step {i}", view.dropped_ops, view.dropped_area);
            pressed == 0 && out.haptic_len == 0 && out.sfx_len > 0
        });
        assert!(slid.is_some(), "{w}x{h}: no next sheet");
    }
}
