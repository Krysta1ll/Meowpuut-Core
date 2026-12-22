//! G-07 (`draw.particles`, `PARTICLES 0x4F`) acceptance tests & G-20 hard-invariant guards.

use meowpuut_script::diag::Code;
use meowpuut_script::drawlist::{
    particle_color, validate, validate_with_max_version, BlendMode, BudgetCfg, Encoder, OpIter, Particle,
    ParticleShape, ParticlesOp, ValidateError, OP_PARTICLES, VERSION, VERSION_V2,
};
use meowpuut_script::host::{Cap, CapSet, HostId};
use meowpuut_script::mbc::format::encode;
use meowpuut_script::mbc::{decode, verify, Count, MbcError, Policy, Vm, VmEvent};
use meowpuut_script::{check, compile_mbc, ParamOverrides};

fn canvas() -> Policy {
    Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps }
}

fn compile(src: &str) -> Vec<u8> {
    compile_mbc(src, &canvas(), &ParamOverrides::default()).unwrap_or_else(|r| panic!("{}", r.render(src))).value
}

fn codes(src: &str) -> Vec<Code> {
    check(src, None).diagnostics.iter().map(|d| d.code).collect()
}

fn canvas_program(state: &str, view: &str) -> String {
    format!("@meow 8.0 for keyboard.canvas\nstate {{ {state} }}\nview {{\n  {view}\n}}\n")
}

/// 512 particles on a 32 × 16 grid; `age / life` runs over the pool.
fn full_pool(view: &str, extra: &str) -> String {
    format!(
        r#"@meow 8.0 for keyboard.canvas
state {{ sparks: list<Particle, 512> = []
  n: num = 0 }}
on start {{
  for i in 0..512 {{
    state.sparks.push({{x: mod(i, 32) * 10 + 5, y: floor(i / 32) * 10 + 5, vx: 0, vy: 0, age: mod(i, 5), life: 4, size: 14}})
  }}
}}
{extra}
view {{
  {view}
}}
"#
    )
}

#[test]
fn frontend_pools_options_and_limits() {
    let ok = r##"@meow 8.0 for keyboard.canvas
sprite pip 2x2 [kit.accent] {
  11
  11
}
state { a: list<Particle, 256> = []
  b: list<Particle, 256> = [] }
view {
  draw.particles(state.a)
  draw.particles(state.b, {shape: "square", color: kit.accent, to: kit.deck, blend: "add"})
  draw.particles(state.b, {shape: pip})
}
"##;
    let report = check(ok, None);
    assert!(!report.has_errors(), "{}", report.render(ok));

    let too_long = canvas_program("a: list<Particle, 513> = []", "draw.particles(state.a)");
    assert!(codes(&too_long).contains(&Code::ELim005));
    let too_many = canvas_program(
        "a: list<Particle, 1> = []\n  b: list<Particle, 1> = []\n  c: list<Particle, 1> = []",
        "draw.particles(state.a)",
    );
    assert!(codes(&too_many).contains(&Code::ELim004));
    let over_total =
        canvas_program("a: list<Particle, 512> = []\n  b: list<Particle, 1> = []", "draw.particles(state.a)");
    assert!(codes(&over_total).contains(&Code::ELim004));
    let live_deco = "@meow 8.0 for deco.wallpaper\nstate { a: list<Particle, 257> = [] }\nview {\n  draw.particles(state.a)\n}\n";
    assert!(codes(live_deco).contains(&Code::ELim004));
    // Only particle pools are exempt from the list length and value cell caps.
    assert!(codes(&canvas_program("a: list<num, 257> = []", "draw.clear(kit.ink)")).contains(&Code::ELim005));
    let not_pool = canvas_program("a: list<num, 4> = []", "draw.particles(state.a)");
    assert!(codes(&not_pool).contains(&Code::ETyp001));
    let redeclared = "@meow 8.0 for keyboard.canvas\nstruct Particle { x: num }\nview {\n  draw.clear(kit.ink)\n}\n";
    assert!(codes(redeclared).contains(&Code::ENam005));
    let in_tick = "@meow 8.0 for keyboard.canvas\nstate { a: list<Particle, 4> = [] }\non tick { draw.particles(state.a) }\nview {\n  draw.clear(kit.ink)\n}\n";
    assert!(codes(in_tick).contains(&Code::EEff003));
}

#[test]
fn guard_typing_hosts_never_get_particles() {
    for host in HostId::ALL {
        let p = host.profile();
        assert!(!(p.typing_signals && p.caps.contains(Cap::Particles)), "{}", p.id);
        assert_eq!(p.caps.contains(Cap::Particles), p.budgets.particles > 0, "{}", p.id);
    }
    let theme = "@meow 8.0 for keyboard.theme\nstate { a: list<Particle, 4> = [] }\nview backdrop {\n  draw.particles(state.a)\n}\n";
    assert!(codes(theme).contains(&Code::ECap001));
}

#[test]
fn guard_verifier_gates_drawpx() {
    let bytes = compile(&canvas_program("a: list<Particle, 512> = []", "draw.particles(state.a)"));
    verify(&bytes, &canvas()).unwrap();

    let without = Policy { host: HostId::KeyboardCanvas, granted: canvas().granted.minus(CapSet::of(&[Cap::Particles])) };
    assert!(matches!(
        verify(&bytes, &without),
        Err(MbcError::Count { which: Count::StateSlots, .. })
    ));
    let small = compile(&canvas_program("a: list<Particle, 4> = []", "draw.particles(state.a)"));
    assert!(matches!(verify(&small, &without), Err(MbcError::CapNotGranted { .. })));

    // A forged pool span that runs past `state` is refused before it can be read.
    let mut module = decode(&small).unwrap();
    module.state_slots -= 1;
    assert!(matches!(verify(&encode(&module), &canvas()), Err(MbcError::Slot { .. })));
}

#[test]
fn full_pool_is_one_draw_op_with_the_reference_ramp() {
    let src = full_pool("draw.particles(state.sparks, {color: rgb(1, 0, 0), to: rgb(0, 0, 1)})", "");
    let mut vm = Vm::new(&compile(&src), &canvas(), 1).unwrap();
    vm.step(VmEvent::Start).unwrap();
    let out = vm.render_view(0).unwrap();
    assert!(!out.dropped_ops && !out.dropped_area);
    // 8 per call + 2 per live particle (§17.1).
    assert!(out.fuel_used >= 8 + 2 * 512);
    let header = validate(out.mdl, 64 * 1024, 384).unwrap();
    assert_eq!((header.version, header.op_count), (VERSION_V2, 1));
    assert_eq!(
        validate_with_max_version(out.mdl, 64 * 1024, 384, VERSION),
        Err(ValidateError::UnsupportedVersion(VERSION_V2))
    );
    let (_, mut ops) = OpIter::new_checked(out.mdl, 64 * 1024, 384).unwrap();
    let op = ops.next().unwrap();
    assert_eq!(op.opcode, OP_PARTICLES);
    let parsed = ParticlesOp::parse(op.payload, 320.0, 160.0).unwrap();
    assert_eq!((parsed.shape, parsed.blend), (ParticleShape::Circle, BlendMode::SrcOver));
    assert_eq!((parsed.color0, parsed.color1), (0xFF00_00FF, 0x0000_FFFF));
    let all: Vec<Particle> = parsed.instances().collect();
    assert_eq!(all.len(), 512);
    assert_eq!(all[33], Particle { x: 15.0, y: 15.0, size: 14.0, t: 0.75 });
    // `age >= life` clamps to the end colour.
    assert_eq!(all[4].t, 1.0);
    assert_eq!(particle_color(parsed.color0, parsed.color1, all[33].t), 0x4000_BFFF);
    assert_eq!(particle_color(parsed.color0, parsed.color1, 0.0), parsed.color0);
}

fn four(size: f32) -> Vec<Particle> {
    (0..512).map(|_| Particle { x: 8.0, y: 8.0, size, t: 0.0 }).collect()
}

#[test]
fn area_is_the_sum_of_squared_sizes_doubled_by_reading_blends() {
    // 320 × 160: one unit is 800 pt². 512 × 10² = 51 200 pt² = 64 units.
    let admitted = |units: u32, blend: Option<BlendMode>| {
        let cfg = BudgetCfg { max_area_units: units, ..BudgetCfg::KEYBOARD_THEME };
        Encoder::new(320.0, 160.0, cfg).particles(ParticleShape::Square, 0, blend, 0xFF, 0xFF, &four(10.0))
    };
    assert!(admitted(64, None) && !admitted(63, None));
    assert!(admitted(128, Some(BlendMode::Multiply)) && !admitted(127, Some(BlendMode::Multiply)));
}

#[test]
fn encoder_clamps_and_validator_rejects_out_of_range_lists() {
    let mut enc = Encoder::new(320.0, 160.0, BudgetCfg::KEYBOARD_THEME);
    let wild = Particle { x: f32::NAN, y: 1e9, size: 1e9, t: 7.0 };
    assert!(enc.particles(ParticleShape::Image, 3, None, 0xFF, 0xFF, &[wild]));
    // An empty pool draws nothing.
    assert!(enc.particles(ParticleShape::Circle, 0, None, 0xFF, 0xFF, &[]));
    let mdl = enc.finish();
    assert_eq!(validate(&mdl, 4096, 8).unwrap().op_count, 1);
    let (_, mut ops) = OpIter::new_checked(&mdl, 4096, 8).unwrap();
    let parsed = ParticlesOp::parse(ops.next().unwrap().payload, 320.0, 160.0).unwrap();
    assert_eq!(parsed.instances().next().unwrap(), Particle { x: 0.0, y: 1280.0, size: 40.0, t: 1.0 });

    // Header (16) + op head (4), then the payload.
    let rejected = |at: usize, bytes: &[u8]| {
        let mut bad = mdl.clone();
        bad[at..at + bytes.len()].copy_from_slice(bytes);
        validate(&bad, 4096, 8).is_err()
    };
    assert!(rejected(4, &1u16.to_le_bytes()), "v1 header");
    assert!(rejected(20, &[4]), "shape");
    assert!(rejected(21, &[16]), "blend");
    assert!(rejected(22, &2u16.to_le_bytes()), "count does not match length");
    assert!(rejected(24, &4u16.to_le_bytes()), "image slot");
    assert!(rejected(26, &[1]), "pad");
    assert!(rejected(36, &f32::NAN.to_le_bytes()), "x");
    assert!(rejected(44, &41.0f32.to_le_bytes()), "size");
    assert!(rejected(48, &1.5f32.to_le_bytes()), "t");
}

#[test]
fn particle_strobe_is_clamped_and_clear_downgrade_reaches_the_op() {
    for (blend, dark) in [("normal", "rgb(0, 0, 0)"), ("add", "rgb(0, 0, 0)"), ("clear", "rgb(1, 1, 1)")] {
        let view = format!(
            r#"draw.clear(rgb(1, 1, 1))
  if mod(state.n, 2) >= 1 {{
    draw.particles(state.sparks, {{shape: "square", color: {dark}, blend: "{blend}"}})
  }} else {{
    draw.particles(state.sparks, {{shape: "square", color: rgb(1, 1, 1)}})
  }}"#
        );
        // `add` strobes against black, the others against white.
        let view = if blend == "add" {
            view.replacen("draw.clear(rgb(1, 1, 1))", "draw.clear(rgb(0, 0, 0))", 1)
                .replace("color: rgb(0, 0, 0), blend", "color: rgb(1, 1, 1), blend")
                .replace("{shape: \"square\", color: rgb(1, 1, 1)})", "{shape: \"square\", color: rgb(0, 0, 0)})")
        } else {
            view
        };
        let src = full_pool(&view, "on tick { state.n += 1 }");
        let mut vm = Vm::new(&compile(&src), &canvas(), 1).unwrap();
        vm.step(VmEvent::Start).unwrap();
        let mut clamped = false;
        for _ in 0..24 {
            vm.step(VmEvent::Tick).unwrap();
            let out = vm.render_view(0).unwrap();
            assert!(!out.dropped_ops && !out.dropped_area, "{blend}");
            validate(out.mdl, 64 * 1024, 384).unwrap();
            clamped |= out.flash_clamped;
        }
        assert!(clamped, "a particle `{blend}` strobe must trigger the flicker limiter");
    }
}
