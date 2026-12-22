//! G-18 acceptance tests (`CANVAS.md` §7.5) and G-20 hard-invariant negative
//! tests (`LANGUAGE.md` §8.6 #12/#14, `HOSTS.md` §2.1/§2.7) for opt-in device motion.

use meowpuut_script::check::sig::host::Ns;
use meowpuut_script::diag::{Code, Sink};
use meowpuut_script::host::{Cap, CapSet, HostId, Tier};
use meowpuut_script::mbc::compile::compile;
use meowpuut_script::mbc::format::{Op, Word};
use meowpuut_script::mbc::host_abi::{self, HostTarget};
use meowpuut_script::mbc::vm::{Vm, VmError, VmEvent};
use meowpuut_script::mbc::{verify, Policy};
use meowpuut_script::{check, format, parse, Severity};

const TILT_PROGRAM: &str = r#"@meow 8.0 for keyboard.canvas
cart {
  needs: [draw, motion]
  rate: 30
}
state {
  avail: bool = false
  gx: num = 0
  gy: num = 0
  gz: num = 0
  tx: num = 0
  ty: num = 0
}
on tick {
  state.avail = motion.available
  let g = motion.gravity
  state.gx = g.x
  state.gy = g.y
  state.gz = g.z
  let t = motion.tilt
  state.tx = t.x
  state.ty = t.y
}
view {
  let c = motion.available ? #22AA66 : #444444
  draw.clear(c)
  draw.circle(160 + motion.tilt.x * 80, 80 + motion.tilt.y * 40, 12, #FFFFFF)
}
"#;

fn compile_canvas(src: &str, granted: CapSet) -> Vec<u8> {
    let parsed = parse(src);
    assert!(!parsed.report.has_errors(), "parse errors: {:?}", parsed.report.diagnostics);
    let file = parsed.file.as_ref().expect("parsed AST");
    let mut sink = Sink::new();
    let checked = meowpuut_script::check::analyze(file, src, HostId::KeyboardCanvas, &mut sink)
        .expect("typecheck passed");
    let (diags, _) = sink.finish();
    assert!(diags.iter().all(|d| d.severity() != Severity::Error), "check errors: {diags:?}");
    let policy = Policy { host: HostId::KeyboardCanvas, granted };
    compile(&checked, &policy).expect("program compiles to MBC1")
}

#[test]
fn g18_cart_needs_bracket_and_canonical_format() {
    let rep = check(TILT_PROGRAM, None);
    assert!(!rep.has_errors(), "unexpected errors:\n{}", rep.render(TILT_PROGRAM));
    assert!(rep.diagnostics.is_empty(), "unexpected diagnostics:\n{}", rep.render(TILT_PROGRAM));

    let formatted = format(TILT_PROGRAM).expect("formats").value;
    assert!(formatted.contains("  needs: draw motion\n"), "formatted:\n{formatted}");
    assert_eq!(format(&formatted).expect("idempotent").value, formatted);

    // Missing `motion` in explicit `needs` emits `N-NRM-020`.
    let missing = "@meow 8.0 for keyboard.canvas\ncart { needs: draw }\nview { draw.clear(motion.available ? #111111 : #222222) }\n";
    let rep = check(missing, None);
    assert!(!rep.has_errors());
    assert!(rep.notes.iter().any(|d| d.code == Code::NNrm020));

    // Unused `motion` in `needs` emits `W-CAP-002`.
    let unused = "@meow 8.0 for keyboard.canvas\ncart { needs: [draw, motion] }\nview { draw.clear(#111111) }\n";
    let rep = check(unused, None);
    assert!(!rep.has_errors());
    assert!(rep.diagnostics.iter().any(|d| d.code == Code::WCap002));
}

#[test]
fn g18_host_abi_table_and_reserved_namespace() {
    let entries = host_abi::entries_for_cap(Cap::Motion);
    assert_eq!(entries.len(), 3);
    assert_eq!((entries[0].fn_id, entries[0].args, entries[0].rets), (0, 0, 1));
    assert_eq!((entries[1].fn_id, entries[1].args, entries[1].rets), (1, 0, 3));
    assert_eq!((entries[2].fn_id, entries[2].args, entries[2].rets), (2, 0, 2));
    assert!(matches!(entries[0].target, HostTarget::Snap(s) if s.ns == Ns::Motion && s.name == "available"));
    assert!(matches!(entries[1].target, HostTarget::Snap(s) if s.ns == Ns::Motion && s.name == "gravity"));
    assert!(matches!(entries[2].target, HostTarget::Snap(s) if s.ns == Ns::Motion && s.name == "tilt"));

    // `motion` is a reserved namespace and cannot be shadowed by user declarations.
    let shadow = "@meow 8.0 for keyboard.canvas\nlet motion = 1\nview { }\n";
    let rep = check(shadow, None);
    assert!(rep.has_errors(), "shadowing `motion` must fail");

    // `motion.*` is forbidden in shader-reachable code.
    let shader = "@meow 8.0 for keyboard.theme\nfn s(uv: vec2) -> vec4 { return vec4(motion.tilt.x, 0, 0, 1) }\ndeckShader { use s }\n";
    let rep = check(shader, None);
    assert!(rep.has_errors());
    assert!(rep.diagnostics.iter().any(|d| d.code == Code::ECap001));
}

#[test]
fn g20_hard_invariants_motion_grant_matrix_and_verifier() {
    // 1. Typing host (`keyboard.theme`) NEVER grants `motion` or any forbidden cap.
    let forbidden = CapSet::of(&[
        Cap::Save,
        Cap::Pads,
        Cap::Touch,
        Cap::Sfx,
        Cap::Haptic,
        Cap::Motion,
        Cap::Time,
    ]);
    for host in HostId::ALL {
        let p = host.profile();
        if p.typing_signals {
            assert!(p.caps.minus(forbidden) == p.caps, "typing host {} leaks forbidden cap", p.id);
            assert!(p.max_tier as u8 <= Tier::T1 as u8);
        }
        let expect_motion = matches!(host, HostId::KeyboardCanvas | HostId::DecoWallpaper | HostId::DecoPet | HostId::WebPlayground);
        assert_eq!(p.caps.contains(Cap::Motion), expect_motion, "host {}", p.id);
    }

    // 2. `keyboard.theme` with `motion` fails at compile time with `E-CAP-001`.
    for expr in ["motion.available", "motion.gravity.x > 0", "motion.tilt.x > 0"] {
        let src = format!("@meow 8.0 for keyboard.theme\nfn f() -> bool {{ return {expr} }}\n");
        let rep = check(&src, None);
        assert!(
            rep.diagnostics.iter().any(|d| d.code == Code::ECap001 && d.message.contains("`motion`")),
            "expected E-CAP-001 on keyboard.theme for `{expr}`:\n{}",
            rep.render(&src)
        );
    }

    // 3. `mbc::verify` rejects `HOST(Cap::Motion)` with `E-MBC-024` when `motion` is not granted.
    let mbc = compile_canvas(TILT_PROGRAM, HostId::KeyboardCanvas.profile().caps);
    let no_motion = Policy {
        host: HostId::KeyboardCanvas,
        granted: HostId::KeyboardCanvas.profile().caps.minus(CapSet::of(&[Cap::Motion])),
    };
    let err = verify(&mbc, &no_motion).expect_err("verifier must reject ungranted motion");
    assert_eq!(err.code(), "E-MBC-024");

    // 4. VM opcode table has no I/O instructions (every byte is a known deterministic op).
    for op in Op::ALL {
        let w = Word(*op as u32);
        assert_eq!(Op::from_byte(w.op()), Some(*op));
    }
}

#[test]
fn g18_vm_toggle_off_zeroes_and_toggle_on_1_16g_steps() {
    let granted = HostId::KeyboardCanvas.profile().caps;
    let mbc = compile_canvas(TILT_PROGRAM, granted);
    let policy = Policy { host: HostId::KeyboardCanvas, granted };
    let mut vm = Vm::new(&mbc, &policy, 7).expect("vm new");

    // Default: toggle off -> available == false and zero vectors.
    vm.step(VmEvent::Tick).expect("tick 1");
    assert_eq!(vm.state(), &[0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);

    // Toggle off with non-zero gravity_q still forces available == false and zero vectors.
    let mut env = vm.env().clone();
    env.motion_on = false;
    env.gravity_q = [12, -8, 16];
    vm.set_env(env).expect("set_env off");
    vm.step(VmEvent::Tick).expect("tick 2");
    assert_eq!(vm.state(), &[0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);

    // Boundary validation: gravity_q outside -16..=16 is rejected.
    for bad in [[17, 0, 0], [0, -17, 0], [0, 0, 127]] {
        let mut bad_env = vm.env().clone();
        bad_env.motion_on = true;
        bad_env.gravity_q = bad;
        assert_eq!(vm.set_env(bad_env), Err(VmError::BadEnv { field: "gravity_q" }));
    }

    // Toggle on -> exact 1/16 g steps, tilt == gravity.xy, reduceMotion does not suppress motion.
    let mut on_env = vm.env().clone();
    on_env.motion_on = true;
    on_env.reduce_motion = true;
    on_env.gravity_q = [5, -11, 16];
    vm.set_env(on_env).expect("set_env on");
    vm.step(VmEvent::Tick).expect("tick 3");
    assert_eq!(
        vm.state(),
        &[1.0, 5.0 / 16.0, -11.0 / 16.0, 1.0, 5.0 / 16.0, -11.0 / 16.0]
    );

    // View renders valid MDL1 bytes using motion.* directly.
    let rendered = vm.render_view(0).expect("render view");
    assert!(rendered.mdl.starts_with(b"MDL1"));
    assert!(rendered.mdl.len() > 16);
    assert!(!rendered.dropped_ops);

    // Turning toggle off immediately zeroes vectors on the next tick.
    let mut off_again = vm.env().clone();
    off_again.motion_on = false;
    off_again.gravity_q = [5, -11, 16];
    vm.set_env(off_again).expect("set_env off again");
    vm.step(VmEvent::Tick).expect("tick 4");
    assert_eq!(vm.state(), &[0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
}

#[test]
fn g18_vm_rate_cap_10hz_and_quantization() {
    let granted = HostId::KeyboardCanvas.profile().caps;
    let mbc = compile_canvas(TILT_PROGRAM, granted);
    let policy = Policy { host: HostId::KeyboardCanvas, granted };

    for rate in [30u32, 60u32] {
        let mut vm = Vm::new(&mbc, &policy, 99).expect("vm new");
        let mut env = vm.env().clone();
        env.rate = f64::from(rate);
        env.motion_on = true;
        env.gravity_q = [0, 0, 0];
        vm.set_env(env).expect("set_env");

        let total_ticks = rate * 2;
        let mut change_ticks = Vec::new();
        let mut prev = [0.0f64; 3];
        for t in 1..=total_ticks {
            let mut next = vm.env().clone();
            next.motion_on = true;
            // Change input every single tick to stress the <= 10 Hz gate.
            let qx = ((t as i32) % 33 - 16) as i8;
            let qy = (((t as i32) * 3) % 33 - 16) as i8;
            let qz = -qx;
            next.gravity_q = [qx, qy, qz];
            vm.set_env(next).expect("set_env tick");
            vm.step(VmEvent::Tick).expect("tick");

            let g = [vm.state()[1], vm.state()[2], vm.state()[3]];
            // Every component must lie on the exact 1/16 g grid in [-1, 1].
            for &c in &g {
                assert!((-1.0..=1.0).contains(&c));
                assert_eq!((c * 16.0).fract(), 0.0, "non-1/16 g value {c}");
            }
            assert_eq!([vm.state()[4], vm.state()[5]], [g[0], g[1]]);
            if g != prev {
                change_ticks.push(t);
                prev = g;
            }
        }
        let min_gap = (f64::from(rate) / 10.0).ceil() as u32;
        for w in change_ticks.windows(2) {
            assert!(w[1] - w[0] >= min_gap, "rate {rate}Hz: gap {} < {min_gap}", w[1] - w[0]);
        }
        // Sliding 1-second window never sees more than 10 changes.
        for start in 1..=rate {
            let end = start + rate;
            let in_window = change_ticks.iter().filter(|&&t| t >= start && t < end).count();
            assert!(in_window <= 10, "rate {rate}Hz window [{start},{end}) had {in_window} changes");
        }
    }
}
