//! End-to-end: `presets/canvas/flappy_cat.meow` → check → `MBC1` → VM, driven
//! through start, 60 ticks, a press and a touch, with every `MDL1` frame
//! accepted by `drawlist::validate`.

use meowpuut_script::drawlist::validate::validate;
use meowpuut_script::host::{Cap, CapSet, HostId};
use meowpuut_script::mbc::{Policy, Vm, VmEvent};
use meowpuut_script::{compile_mbc_cart, ParamOverrides};

const SOURCE: &str = include_str!("../presets/canvas/flappy_cat.meow");
/// `cart { needs }` of the preset plus the ambient `device` (reduceMotion).
const NEEDS: CapSet = CapSet::of(&[
    Cap::Device, Cap::Draw, Cap::Haptic, Cap::Kit, Cap::Pads, Cap::Particles, Cap::Rand, Cap::Save, Cap::Sfx, Cap::Time, Cap::Touch,
]);
const MDL_MAX_BYTES: usize = 64 * 1024;

#[test]
fn flappy_cat_compiles_runs_and_emits_valid_mdl1() {
    let policy = Policy { host: HostId::KeyboardCanvas, granted: NEEDS };
    let compiled = compile_mbc_cart(SOURCE, &policy, &ParamOverrides::default())
        .unwrap_or_else(|r| panic!("{}", r.render(SOURCE)));
    assert!(compiled.report.diagnostics.is_empty(), "{}", compiled.report.render(SOURCE));
    let mut vm = Vm::new(&compiled.value.0, &policy, 0x5EED).expect("VM accepts compiler output");
    let max_ops = vm.view_limits.max_ops;

    vm.step(VmEvent::Start).expect("start");
    let (mut sfx, mut haptic) = (0, 0);
    for tick in 1..=60 {
        let input = match tick {
            10 => Some(VmEvent::Press { pad: 0, touch_id: 0, x: 160.0, y: 80.0 }),
            30 => Some(VmEvent::Touch { id: 1, phase: 0, x: 160.0, y: 80.0 }),
            31 => Some(VmEvent::Touch { id: 1, phase: 2, x: 160.0, y: 80.0 }),
            _ => None,
        };
        if let Some(ev) = input {
            let out = vm.step(ev).unwrap_or_else(|t| panic!("input at tick {tick}: {t:?}"));
            sfx += out.sfx_len;
            haptic += out.haptic_len;
        }
        vm.step(VmEvent::Tick).unwrap_or_else(|t| panic!("tick {tick}: {t:?}"));
        let view = vm.render_view(0).unwrap_or_else(|t| panic!("view at tick {tick}: {t:?}"));
        assert!(!view.dropped_ops && !view.dropped_area, "budget drop at tick {tick}");
        validate(view.mdl, MDL_MAX_BYTES, max_ops)
            .unwrap_or_else(|e| panic!("MDL1 at tick {tick} rejected: {e:?}"));
    }
    // The press starts a run and the touch hops again: each plays synth puff+chirp (2 sfx) and a light tap.
    assert_eq!((sfx, haptic), (4, 2));
}

#[test]
fn flappy_cat_deterministic_bump_and_dark_scheme() {
    let policy = Policy { host: HostId::KeyboardCanvas, granted: NEEDS };
    let compiled = compile_mbc_cart(SOURCE, &policy, &ParamOverrides::default()).expect("compile");
    let mut vm = Vm::new(&compiled.value.0, &policy, 0xCAFE).expect("vm");
    let max_ops = vm.view_limits.max_ops;
    let mut env = vm.env().clone();
    env.scheme = 1; // night mode
    vm.set_env(env).expect("dark env");

    vm.step(VmEvent::Start).expect("start");
    // Hop once at tick 5, then let gravity carry 米米莫 into the ground: a bump, then the rustle of the box.
    let mut bump_tick = None;
    let mut rustle_seen = false;
    for tick in 1..=90 {
        if tick == 5 {
            vm.step(VmEvent::Press { pad: 0, touch_id: 0, x: 160.0, y: 80.0 }).expect("hop");
        }
        let out = vm.step(VmEvent::Tick).expect("tick");
        if out.haptic_len > 0 {
            bump_tick.get_or_insert(tick);
        } else if bump_tick.is_some() && out.sfx_len > 0 {
            rustle_seen = true;
        }
        let view = vm.render_view(0).expect("view");
        assert!(!view.dropped_ops && !view.dropped_area, "budget drop at tick {tick}");
        validate(view.mdl, MDL_MAX_BYTES, max_ops).expect("valid MDL1");
    }
    assert!(bump_tick.is_some(), "expected ground bump haptic within 90 ticks");
    assert!(rustle_seen, "expected box-peek rustle sfx after landing");
}
