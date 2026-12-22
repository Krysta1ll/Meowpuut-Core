//! G-15 (`haptic.pattern`) acceptance tests and G-20 hard-invariant negative tests
//! (CANVAS.md §9.2–§9.4, LANGUAGE.md §16.3 rule 8, CAPABILITY_GAPS.md G-15 / G-20).

use meowpuut_script::check::analyze;
use meowpuut_script::diag::{Code, Sink};
use meowpuut_script::host::{Cap, CapSet, HostId};
use meowpuut_script::mbc::ext::{ExtTable, FxEntry, HapticPattern, HapticSeg, HapticSegKind};
use meowpuut_script::mbc::format::{
    abc, abx, ext, Block, Entry, EntryKind, Func, Module, Op, COST_TABLE, LANG,
};
use meowpuut_script::mbc::host_abi::haptic_pattern_fn_id;
use meowpuut_script::mbc::{compile, decode, encode, verify, Policy, Vm, VmEvent, VmTrap};
use meowpuut_script::{check, parse, route};

const CANVAS_CAPS: CapSet = CapSet::of(&[
    Cap::Device,
    Cap::Draw,
    Cap::Haptic,
    Cap::Kit,
    Cap::Pads,
    Cap::Time,
]);

fn canvas_policy() -> Policy {
    Policy { host: HostId::KeyboardCanvas, granted: CANVAS_CAPS }
}

fn compile_canvas(src: &str) -> Vec<u8> {
    let mut sink = Sink::new();
    let routing = route::classify(src, &mut sink).expect("route");
    let file = parse::parse_file(src, &routing, &mut sink).expect("parse");
    let checked = analyze(&file, src, HostId::KeyboardCanvas, &mut sink).expect("check");
    assert!(!sink.has_errors(), "unexpected check diagnostics: {:?}", sink.finish().0);
    compile(&checked, &canvas_policy()).expect("compile")
}

fn check_codes(src: &str) -> Vec<Code> {
    let report = check(src, None);
    report.diagnostics.into_iter().map(|d| d.code).collect()
}

#[test]
fn g15_compile_time_validation_and_limits() {
    // > 16 segments -> compile error (E-LIM-004).
    let segs17 = (0..17)
        .map(|i| format!("{{at: {:.2}, kind: \"tap\", strength: 0.5, sharp: 0.5, dur: 0}}", f64::from(i) * 0.05))
        .collect::<Vec<_>>()
        .join(", ");
    let over_segs = format!(
        "@meow 8.0 for keyboard.canvas\ncart {{ needs: draw haptic kit }}\nlet p = [{segs17}]\non tick {{ haptic.pattern(p) }}\nview {{ draw.clear(kit.ink) }}\n"
    );
    assert!(check_codes(&over_segs).contains(&Code::ELim004), "expected E-LIM-004 for 17 segments");

    // > 2 s end time (at + dur = 2.1 s) -> compile error (E-TYP-005).
    let over_dur = "@meow 8.0 for keyboard.canvas
cart { needs: draw haptic kit }
let p = [{at: 1.7, kind: \"buzz\", strength: 0.5, sharp: 0.2, dur: 0.4}]
on tick { haptic.pattern(p) }
view { draw.clear(kit.ink) }
";
    assert!(check_codes(over_dur).contains(&Code::ETyp005), "expected E-TYP-005 for at+dur > 2s");

    // Non-decreasing `at` violated -> E-TYP-005.
    let back_at = "@meow 8.0 for keyboard.canvas
cart { needs: draw haptic kit }
let p = [{at: 0.5, kind: \"tap\", strength: 0.5, sharp: 0.2, dur: 0},
         {at: 0.2, kind: \"tap\", strength: 0.5, sharp: 0.2, dur: 0}]
on tick { haptic.pattern(p) }
view { draw.clear(kit.ink) }
";
    assert!(check_codes(back_at).contains(&Code::ETyp005));

    // `tap` with non-zero dur, and `buzz` with dur < 0.01 -> E-TYP-005.
    let bad_tap = "@meow 8.0 for keyboard.canvas
cart { needs: draw haptic kit }
let p = [{at: 0, kind: \"tap\", strength: 1, sharp: 0.3, dur: 0.1}]
on tick { haptic.pattern(p) }
view { draw.clear(kit.ink) }
";
    assert!(check_codes(bad_tap).contains(&Code::ETyp005));

    let short_buzz = "@meow 8.0 for keyboard.canvas
cart { needs: draw haptic kit }
let p = [{at: 0, kind: \"buzz\", strength: 0.5, sharp: 0.1, dur: 0.005}]
on tick { haptic.pattern(p) }
view { draw.clear(kit.ink) }
";
    assert!(check_codes(short_buzz).contains(&Code::ETyp005));

    // Non-constant (uses state) -> E-EFF-004.
    let non_const = "@meow 8.0 for keyboard.canvas
cart { needs: draw haptic kit }
state { s: num = 0.5 }
on tick { haptic.pattern([{at: 0, kind: \"tap\", strength: state.s, sharp: 0.3, dur: 0}]) }
view { draw.clear(kit.ink) }
";
    assert!(check_codes(non_const).contains(&Code::EEff004));

    // > 64 distinct patterns -> E-LIM-004.
    let mut body = String::from("@meow 8.0 for keyboard.canvas\ncart { needs: draw haptic kit }\non tick {\n");
    for i in 0..65 {
        let s = f64::from(i) / 100.0;
        body.push_str(&format!(
            "  haptic.pattern([{{at: 0, kind: \"tap\", strength: {s:.2}, sharp: 0.5, dur: 0}}])\n"
        ));
    }
    body.push_str("}\nview { draw.clear(kit.ink) }\n");
    assert!(check_codes(&body).contains(&Code::ELim004), "expected E-LIM-004 for 65 fx_table entries");
}

#[test]
fn g15_runtime_encoding_rate_low_power_reduce_motion_and_replace() {
    let src = "@meow 8.0 for keyboard.canvas
cart { needs: draw haptic kit pads time }
let thump = [{at: 0, kind: \"tap\", strength: 1, sharp: 0.3, dur: 0},
             {at: 0.08, kind: \"buzz\", strength: 0.5, sharp: 0.1, dur: 0.15}]
let rumble = [{at: 0, kind: \"buzz\", strength: 0.8, sharp: 0.4, dur: 0.5}]
state { mode: num = 0 }
on press(p) {
  if state.mode == 0 {
    haptic.pattern(thump)
  } else if state.mode == 1 {
    haptic.pattern(rumble)
  } else if state.mode == 2 {
    // Two patterns in the same step: second replaces first (no stacking).
    haptic.pattern(thump)
    haptic.pattern(rumble)
  } else {
    haptic.tap(\"heavy\")
  }
  state.mode = (state.mode + 1) % 4
}
on tick {
  let _ = time.tick
}
view { draw.clear(kit.ink) }
";
    let bytes = compile_canvas(src);
    let m = decode(&bytes).expect("decode");
    assert_eq!(m.ext.fx_table.len(), 2, "deduplicated to 2 patterns");
    assert_eq!(encode(&m), bytes, "canonical round-trip with ext_table");

    let mut vm = Vm::new(&bytes, &canvas_policy(), 42).unwrap();
    let pat0 = vm.haptic_pattern(0).expect("pat0");
    assert_eq!(pat0.segs.len(), 2);
    assert_eq!(pat0.segs[0].kind, HapticSegKind::Tap);
    assert_eq!(pat0.segs[1].kind, HapticSegKind::Buzz);

    let press = VmEvent::Press { pad: 0, touch_id: 0, x: 160.0, y: 80.0 };

    // 1st press (mode 0): emits pattern 0 -> 0x80 | 0; active pattern = Some(0).
    let s1 = vm.step(press).unwrap();
    assert_eq!(&s1.haptic[..usize::from(s1.haptic_len)], &[0x80]);
    assert_eq!(vm.active_haptic_pattern(), Some(0));

    // 2nd press in same second (mode 1): replaces running pattern 0 with pattern 1 -> 0x80 | 1.
    let s2 = vm.step(press).unwrap();
    assert_eq!(&s2.haptic[..usize::from(s2.haptic_len)], &[0x81]);
    assert_eq!(vm.active_haptic_pattern(), Some(1));

    // 3rd press in same second (mode 2): 2/s limit already reached -> dropped silently.
    let s3 = vm.step(press).unwrap();
    assert_eq!(s3.haptic_len, 0);

    // 4th press (mode 3): haptic.tap("heavy") uses its own 8/s cap, emits 2 (bit 7 == 0).
    let s4 = vm.step(press).unwrap();
    assert_eq!(&s4.haptic[..usize::from(s4.haptic_len)], &[2]);

    // Advance 30 ticks (1 full second at 30 Hz): pattern 1 (0.5 s) expires and 2/s bucket resets.
    for _ in 0..30 {
        vm.step(VmEvent::Tick).unwrap();
    }
    assert_eq!(vm.active_haptic_pattern(), None);

    // Next second: advance mode 0 -> 1 -> 2, test same-step replacement (mode 2).
    // First test low_power suppresses BOTH haptic.pattern and haptic.tap.
    let mut env = vm.env().clone();
    env.low_power = true;
    vm.set_env(env).unwrap();
    let lp_pat = vm.step(press).unwrap(); // mode 0 (pattern)
    assert_eq!(lp_pat.haptic_len, 0, "low_power suppresses haptic.pattern");
    let _ = vm.step(press).unwrap(); // mode 1 (pattern, suppressed)
    let _ = vm.step(press).unwrap(); // mode 2 (pattern, suppressed)
    let lp_tap = vm.step(press).unwrap(); // mode 3 (tap, suppressed)
    assert_eq!(lp_tap.haptic_len, 0, "low_power suppresses haptic.tap");

    // Disable low_power, enable reduce_motion: pattern downgrades to single "light" tap (0x00).
    let mut env = vm.env().clone();
    env.low_power = false;
    env.reduce_motion = true;
    vm.set_env(env).unwrap();
    let rm_pat = vm.step(press).unwrap(); // mode 0 -> downgraded to 0x00
    assert_eq!(&rm_pat.haptic[..usize::from(rm_pat.haptic_len)], &[0x00]);
    assert_eq!(vm.active_haptic_pattern(), None);

    // Next second with normal env: test same-step replacement (mode 2 calls thump then rumble).
    let mut env = vm.env().clone();
    env.reduce_motion = false;
    vm.set_env(env).unwrap();
    for _ in 0..30 {
        vm.step(VmEvent::Tick).unwrap();
    }
    // Current mode is 1; step once to reach mode 2, then advance another second so bucket is fresh.
    let _ = vm.step(press).unwrap(); // mode 1 -> mode 2
    for _ in 0..30 {
        vm.step(VmEvent::Tick).unwrap();
    }
    let same_step = vm.step(press).unwrap(); // mode 2: thump then rumble
    assert_eq!(&same_step.haptic[..usize::from(same_step.haptic_len)], &[0x81], "same-step new pattern replaces earlier");
    assert_eq!(vm.active_haptic_pattern(), Some(1));
}

#[test]
fn g20_hard_invariants_and_verifier_negative_cases() {
    // Hard invariant 1: typing_signals host (keyboard.theme) cannot use haptic.pattern.
    let theme_src = "@meow 8.0 for keyboard.theme
let p = [{at: 0, kind: \"tap\", strength: 1, sharp: 0.3, dur: 0}]
fn bad() { haptic.pattern(p) }
";
    let codes = check_codes(theme_src);
    assert!(
        codes.contains(&Code::ECap001) || codes.contains(&Code::ETir001),
        "keyboard.theme must reject haptic.pattern, got {codes:?}"
    );

    // View purity: haptic.pattern in view -> E-EFF-001.
    let view_src = "@meow 8.0 for keyboard.canvas
cart { needs: draw haptic kit }
let p = [{at: 0, kind: \"tap\", strength: 1, sharp: 0.3, dur: 0}]
view {
  haptic.pattern(p)
  draw.clear(kit.ink)
}
";
    assert!(check_codes(view_src).contains(&Code::EEff001));

    // Verifier negative tests: E-MBC-024 (cap not granted), E-MBC-028 (bad ext_table / bad fx_index / no LOADI).
    let valid_pat = HapticPattern {
        segs: vec![HapticSeg { at: 0.0, kind: HapticSegKind::Tap, strength: 1.0, sharp: 0.3, dur: 0.0 }],
    };
    let pat_fn = haptic_pattern_fn_id();
    let host_idx = HostId::ALL.iter().position(|&h| h == HostId::KeyboardCanvas).unwrap() as u16;
    let base_module = |fx_idx: u16, ext_table: ExtTable| Module {
        lang: LANG,
        cost: COST_TABLE,
        host: host_idx,
        caps: 0,
        state_slots: 0,
        save_slots: 0,
        max_stack: 2,
        max_depth: 1,
        consts: vec![],
        funcs: vec![Func { start: 0, len: 4, regs: 2, params: 0, rets: 0 }],
        entries: vec![Entry { kind: EntryKind::Tick, view: 0, func: 0 }],
        code: vec![
            abx(Op::LoadI, 0, fx_idx),
            abc(Op::Host, 0, Cap::Haptic as u8, 1),
            ext(pat_fn, 0),
            abc(Op::Ret, 0, 0, 0),
        ],
        blocks: vec![Block { start: 0, fuel: 6 }],
        ext: ext_table,
        save_meta: None,
    };

    let good = base_module(0, ExtTable { fx_table: vec![FxEntry::Haptic(valid_pat.clone())], ..ExtTable::default() });
    let good_bytes = encode(&good);
    assert!(verify(&good_bytes, &canvas_policy()).is_ok());

    // Without Cap::Haptic in policy -> E-MBC-024.
    let no_haptic = Policy { granted: CANVAS_CAPS.minus(CapSet::of(&[Cap::Haptic])), ..canvas_policy() };
    assert_eq!(verify(&good_bytes, &no_haptic).unwrap_err().code(), "E-MBC-024");

    // Out-of-range fx_index (1 when fx_table has 1 entry) -> E-MBC-028.
    let bad_idx = base_module(1, ExtTable { fx_table: vec![FxEntry::Haptic(valid_pat.clone())], ..ExtTable::default() });
    assert_eq!(verify(&encode(&bad_idx), &canvas_policy()).unwrap_err().code(), "E-MBC-028");

    // Missing LOADI before HOST (e.g. NOP instead of LOADI) -> E-MBC-028.
    let mut no_loadi = good.clone();
    no_loadi.code[0] = abc(Op::Nop, 0, 0, 0);
    assert_eq!(verify(&encode(&no_loadi), &canvas_policy()).unwrap_err().code(), "E-MBC-028");

    // Corrupted ext_table (buzz dur = 0.9 > 0.5) -> E-MBC-028.
    let bad_pat = HapticPattern {
        segs: vec![HapticSeg { at: 0.0, kind: HapticSegKind::Buzz, strength: 0.5, sharp: 0.5, dur: 0.9 }],
    };
    let bad_ext = base_module(0, ExtTable { fx_table: vec![FxEntry::Haptic(bad_pat)], ..ExtTable::default() });
    assert_eq!(verify(&encode(&bad_ext), &canvas_policy()).unwrap_err().code(), "E-MBC-028");

    // R-FUEL rollback discards staged haptic.pattern and restores rate budget.
    let fuel_src = "@meow 8.0 for keyboard.canvas
cart { needs: draw haptic kit }
let thump = [{at: 0, kind: \"tap\", strength: 1, sharp: 0.3, dur: 0}]
state { n: num = 0 }
on tick {
  haptic.pattern(thump)
  for i in 0..100 {
    state.n = state.n + 1
  }
}
view { draw.clear(kit.ink) }
";
    let fuel_bytes = compile_canvas(fuel_src);
    let mut vm = Vm::new(&fuel_bytes, &canvas_policy(), 1).unwrap();
    vm.budgets.tick = 20; // enough to run haptic.pattern, too small for the loop
    assert_eq!(vm.step(VmEvent::Tick).unwrap_err(), VmTrap::OutOfFuel);
    assert_eq!(vm.active_haptic_pattern(), None);
    // Restore budget: pattern still succeeds (rate budget was rolled back too).
    vm.budgets.tick = 40_000;
    let ok = vm.step(VmEvent::Tick).unwrap();
    assert_eq!(&ok.haptic[..usize::from(ok.haptic_len)], &[0x80]);
    assert_eq!(vm.active_haptic_pattern(), Some(0));
}
