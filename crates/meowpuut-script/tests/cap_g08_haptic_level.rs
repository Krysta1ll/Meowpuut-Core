//! G-8 (`haptic.level`) acceptance tests (CANVAS-LIMITS.md G-8): byte layout, host feature gate,
//! refresh / stop cadence, the 8 changes a second cap, and the appended `HOST` fn id.

use meowpuut_script::diag::Sink;
use meowpuut_script::host::{Cap, CapSet, HostId};
use meowpuut_script::mbc::host_abi::entries_for_cap;
use meowpuut_script::mbc::{
    compile, encode_haptic_level, Policy, Vm, VmEvent, HOST_FEATURE_HAPTIC_LEVEL,
};
use meowpuut_script::{check::analyze, parse, route};

const STOP: u8 = 0x40;

fn policy() -> Policy {
    Policy {
        host: HostId::KeyboardCanvas,
        granted: CapSet::of(&[Cap::Device, Cap::Draw, Cap::Haptic, Cap::Kit, Cap::Pads, Cap::Time]),
    }
}

fn vm_for(src: &str, features: u32) -> Vm {
    let mut sink = Sink::new();
    let routing = route::classify(src, &mut sink).expect("route");
    let file = parse::parse_file(src, &routing, &mut sink).expect("parse");
    let checked = analyze(&file, src, HostId::KeyboardCanvas, &mut sink).expect("check");
    assert!(!sink.has_errors(), "{:?}", sink.finish().0);
    let bytes = compile(&checked, &policy()).expect("compile");
    let mut vm = Vm::new(&bytes, &policy(), 1).expect("vm");
    vm.host_features = features;
    vm.step(VmEvent::Start).expect("start");
    vm
}

const HOLD: &str = "@meow 8.0 for keyboard.canvas
cart { needs: draw haptic kit pads
  rate: 30 }
state { hold: num = 1 }
on press(p) { state.hold = 0 }
on tick { if state.hold > 0 { haptic.level(0.5, {sharp: 1}) } }
view { draw.clear(kit.ink) }
";

/// The level bytes (and their tick numbers) of `n` ticks.
fn ticks(vm: &mut Vm, n: usize) -> Vec<(usize, u8)> {
    let mut out = Vec::new();
    for t in 1..=n {
        let r = vm.step(VmEvent::Tick).expect("tick");
        out.extend(r.haptic[..usize::from(r.haptic_len)].iter().map(|&b| (t, b)));
    }
    out
}

#[test]
fn level_byte_layout_and_quantization() {
    // strength to 1/15 in bits 0-3, sharp to 1/3 in bits 4-5, bit 6 set, bit 7 clear.
    assert_eq!(encode_haptic_level(1.0, 1.0), 0x7F);
    assert_eq!(encode_haptic_level(0.5, 0.5), 0x40 | (2 << 4) | 8);
    assert_eq!(encode_haptic_level(0.0, 0.0), 0x40);
    assert_eq!(encode_haptic_level(7.0 / 15.0, 1.0 / 3.0), 0x40 | (1 << 4) | 7);
    assert_eq!(encode_haptic_level(9.0, -3.0), 0x4F);
    assert_eq!(encode_haptic_level(f64::NAN, f64::NAN), 0x40);
}

#[test]
fn old_hosts_never_receive_level_bytes() {
    let mut vm = vm_for(HOLD, 0);
    assert!(ticks(&mut vm, 20).is_empty());
}

#[test]
fn level_is_resent_every_100ms_then_stops_once() {
    let mut vm = vm_for(HOLD, HOST_FEATURE_HAPTIC_LEVEL);
    // rate 30: refresh every ceil(3.0) = 3 ticks.
    let sent = ticks(&mut vm, 9);
    assert_eq!(sent, vec![(1, 0x78), (4, 0x78), (7, 0x78)]);
    vm.step(VmEvent::Press { pad: 0, touch_id: 0, x: 1.0, y: 1.0 }).expect("press");
    // The program stopped calling at tick 9; it lapses after ceil(30 * 0.2) = 6 ticks, with one
    // refresh (tick 10) before that and a single stop byte, then silence.
    let after = ticks(&mut vm, 12);
    let bytes: Vec<u8> = after.iter().map(|&(_, b)| b).collect();
    assert_eq!(bytes.iter().filter(|&&b| b == STOP).count(), 1);
    assert_eq!(bytes.last(), Some(&STOP));
    assert!(after.iter().all(|&(t, _)| t <= 6), "{after:?}");
}

#[test]
fn reduce_motion_and_low_power_zero_a_running_level() {
    for flag in 0..2 {
        let mut vm = vm_for(HOLD, HOST_FEATURE_HAPTIC_LEVEL);
        assert_eq!(ticks(&mut vm, 2), vec![(1, 0x78)]);
        let mut env = vm.env().clone();
        env.reduce_motion = flag == 0;
        env.low_power = flag == 1;
        vm.set_env(env).unwrap();
        assert_eq!(ticks(&mut vm, 6), vec![(1, STOP)], "flag {flag}");
    }
}

#[test]
fn at_most_8_value_changes_a_second() {
    let src = "@meow 8.0 for keyboard.canvas
cart { needs: draw haptic kit pads
  rate: 30 }
state { n: num = 0 }
on tick { state.n += 1
  haptic.level(((state.n % 14) + 1) / 15) }
view { draw.clear(kit.ink) }
";
    let mut vm = vm_for(src, HOST_FEATURE_HAPTIC_LEVEL);
    // Ticks 1..=29 are one rate second.
    let sent = ticks(&mut vm, 29);
    let changes = sent.windows(2).filter(|w| w[0].1 != w[1].1).count() + 1;
    assert!(changes <= 8, "{changes} value changes in {sent:?}");
    assert!(sent.len() > changes, "refreshes of the held value still go out");
}

#[test]
fn level_is_appended_after_the_shipped_haptic_ids() {
    let ids: Vec<(String, u16)> = entries_for_cap(Cap::Haptic)
        .iter()
        .map(|e| match e.target {
            meowpuut_script::mbc::host_abi::HostTarget::Fn(h) => (h.display(), e.fn_id),
            _ => unreachable!("haptic has no snapshots"),
        })
        .collect();
    assert_eq!(ids, vec![("haptic.pattern".into(), 0), ("haptic.tap".into(), 1), ("haptic.level".into(), 2)]);
}
