//! G-13 (`particles.emit` / `particles.step`, CANVAS.md §8.12) acceptance
//! tests and the G-20 guards they touch.

#[path = "common/g13_golden.rs"]
mod golden;

use meowpuut_script::diag::Code;
use meowpuut_script::host::{Cap, CapSet, HostId};
use meowpuut_script::mbc::format::{abc, encode, Block, Entry, EntryKind, Func, Module, Op, COST_TABLE, LANG};
use meowpuut_script::mbc::{verify, Pcg32, Policy, Vm, VmEvent, VmTrap};
use meowpuut_script::{check, compile_mbc, ParamOverrides};

fn canvas() -> Policy {
    Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps }
}

fn vm(src: &str, seed: u64) -> Vm {
    let bytes = compile_mbc(src, &canvas(), &ParamOverrides::default()).unwrap_or_else(|r| panic!("{}", r.render(src))).value;
    Vm::new(&bytes, &canvas(), seed).unwrap()
}

fn codes(src: &str) -> Vec<Code> {
    check(src, None).diagnostics.iter().map(|d| d.code).collect()
}

fn program(body: &str) -> String {
    format!("@meow 8.0 for keyboard.canvas\n{body}\nview {{\n  draw.clear(kit.ink)\n}}\n")
}

/// Acceptance: the same bits on every target. The wasm32 run of
/// `common/g13_golden.rs` must print the same pair.
#[test]
fn pool_state_after_600_steps_is_bit_exact() {
    assert_eq!(golden::hashes(), (18420313057615207176, 18245781042533010295));
}

#[test]
fn emit_draws_from_rand_in_order_and_step_follows_the_normative_formula() {
    let mut vm = vm(
        &program(
            "state { a: list<Particle, 4> = [] }\n\
             on start { particles.emit(state.a, 1, 5, 7, {speed: vec2(10, 20), angle: vec2(0, 1), life: vec2(2, 3), size: vec2(1, 4)}) }\n\
             on tick { particles.step(state.a, {gravity: vec2(2, 30), drag: 0.5}) }",
        ),
        9,
    );
    vm.step(VmEvent::Start).unwrap();
    let mut rng = Pcg32::new(9);
    let [speed, angle, life, size] = [(10.0, 20.0), (0.0, 1.0), (2.0, 3.0), (1.0, 4.0)].map(|(lo, hi): (f64, f64)| lo + (hi - lo) * rng.next_f64());
    let [len, x, y, vx, vy, age, l, s] = vm.state()[..8] else { unreachable!() };
    assert_eq!((len, x, y, age, l, s), (1.0, 5.0, 7.0, 0.0, life, size));
    assert!((vx - speed * angle.cos()).abs() < 1e-12 && (vy - speed * angle.sin()).abs() < 1e-12);

    vm.step(VmEvent::Tick).unwrap();
    let dt = 1.0 / vm.env().rate;
    let (nvx, nvy) = ((vx + 2.0 * dt) * (1.0 - 0.5 * dt), (vy + 30.0 * dt) * (1.0 - 0.5 * dt));
    assert_eq!(vm.state()[1..8], [5.0 + nvx * dt, 7.0 + nvy * dt, nvx, nvy, dt, life, size]);
}

#[test]
fn a_full_pool_stops_emit_and_n_is_clamped() {
    let mut vm = vm(
        &program(
            "state { a: list<Particle, 100> = []\n  after: num = 0 }\n\
             on tick { particles.emit(state.a, 1000, 0, 0, {life: vec2(9, 9)})\n  state.after = rand.next() }",
        ),
        3,
    );
    let first = vm.step(VmEvent::Tick).unwrap().fuel_used;
    assert_eq!(vm.state()[0], 64.0);
    vm.step(VmEvent::Tick).unwrap();
    assert_eq!(vm.state()[0], 100.0);
    let before = vm.state()[..701].to_vec();
    let full = vm.step(VmEvent::Tick).unwrap().fuel_used;
    assert_eq!(vm.state()[..701], before[..]);
    // 12 per particle actually added (§17.1), and a full pool draws no `rand`.
    assert_eq!(first - full, 12 * 64);
    let mut rng = Pcg32::new(3);
    for _ in 0..100 * 4 + 2 {
        rng.next_f64();
    }
    assert_eq!(vm.state()[701], rng.next_f64());
}

#[test]
fn step_removes_expired_particles_and_keeps_the_order() {
    let mut vm = vm(
        &program(
            "state { a: list<Particle, 4> = [] }\n\
             on start { for i in 0..4 { state.a.push({x: i, y: 0, vx: 0, vy: 0, age: 0, life: mod(i, 2) * 9, size: 1}) } }\n\
             on tick { particles.step(state.a) }",
        ),
        1,
    );
    vm.step(VmEvent::Start).unwrap();
    vm.step(VmEvent::Tick).unwrap();
    assert_eq!((vm.state()[0], vm.state()[1], vm.state()[8]), (2.0, 1.0, 3.0));
}

#[test]
fn running_out_of_fuel_in_a_step_loop_rolls_back_pool_and_rand() {
    let mut vm = vm(
        &program(
            "state { a: list<Particle, 512> = [] }\n\
             on start { for i in 0..8 { particles.emit(state.a, 64, 0, 0, {life: vec2(999, 999)}) } }\n\
             on tick { particles.emit(state.a, 1, 0, 0)\n  for i in 0..16 { particles.step(state.a) } }",
        ),
        1,
    );
    vm.step(VmEvent::Start).unwrap();
    assert_eq!(vm.state()[0], 512.0);
    let before = vm.state().to_vec();
    assert_eq!(vm.step(VmEvent::Tick).unwrap_err(), VmTrap::OutOfFuel);
    assert_eq!(vm.state(), &before[..]);
}

#[test]
fn guard_front_end_keeps_pool_builtins_in_handlers_and_off_typing_hosts() {
    let pool = "state { a: list<Particle, 4> = [] }";
    let in_view = format!("@meow 8.0 for keyboard.canvas\n{pool}\nview {{\n  particles.step(state.a)\n}}\n");
    assert!(codes(&in_view).contains(&Code::EEff001));
    let theme = format!("@meow 8.0 for keyboard.theme\n{pool}\non tick {{ particles.step(state.a) }}\nview backdrop {{\n}}\n");
    assert!(codes(&theme).contains(&Code::ECap001));
    // A copy or a plain list is not a pool: only `state.<field>` is.
    let copy = program(&format!("{pool}\non tick {{ let p = state.a\n  particles.step(p) }}"));
    assert!(codes(&copy).contains(&Code::ETyp001));
    let plain = program("state { a: list<num, 4> = [] }\non tick { particles.emit(state.a, 1, 0, 0) }");
    assert!(codes(&plain).contains(&Code::ETyp001));
    let direct = program(&format!("{pool}\non tick {{ for p in state.a {{ particles.step(state.a) }} }}"));
    assert!(codes(&direct).contains(&Code::EMut004));
    let through = program(&format!("{pool}\nfn burst() {{ particles.emit(state.a, 1, 0, 0) }}\non tick {{ for p in state.a {{ burst() }} }}"));
    assert!(codes(&through).contains(&Code::EMut004));
}

/// One handler (or view) of `PSTEP`s over the pools `(list cell, capacity)`.
fn steps(kind: EntryKind, pools: &[(u32, u32)]) -> Vec<u8> {
    let mut code: Vec<u32> = pools.iter().flat_map(|&(list, cap)| [abc(Op::PoolStep, 0, 0, 0), list | cap << 16]).collect();
    code.push(abc(Op::Ret, 0, 0, 0));
    encode(&Module {
        lang: LANG,
        cost: COST_TABLE,
        host: HostId::ALL.iter().position(|h| *h == HostId::KeyboardCanvas).unwrap() as u16,
        caps: 0,
        state_slots: 1024,
        save_slots: 0,
        max_stack: 3,
        max_depth: 1,
        consts: vec![],
        funcs: vec![Func { start: 0, len: code.len() as u32, regs: 3, params: 0, rets: 0 }],
        entries: vec![Entry { kind, view: 0, func: 0 }],
        blocks: vec![Block { start: 0, fuel: 8 * pools.len() as u32 + 1 }],
        code,
        ext: meowpuut_script::mbc::ExtTable::default(),
        save_meta: None,
    })
}

#[test]
fn guard_verifier_bounds_pools_and_rejects_hostile_pool_operands() {
    let refused = |kind, pools: &[(u32, u32)], policy: &Policy| verify(&steps(kind, pools), policy).unwrap_err().code();
    let c = canvas();
    verify(&steps(EntryKind::Tick, &[(0, 64), (449, 64), (0, 64)]), &c).unwrap();
    assert_eq!(refused(EntryKind::View, &[(0, 4)], &c), "E-MBC-025");
    assert_eq!(refused(EntryKind::Tick, &[(0, 4), (29, 4), (58, 4)], &c), "E-MBC-015", "third pool");
    assert_eq!(refused(EntryKind::Tick, &[(0, 4), (28, 4)], &c), "E-MBC-015", "overlap");
    assert_eq!(refused(EntryKind::Tick, &[(0, 513)], &c), "E-MBC-015", "over the host cap");
    assert_eq!(refused(EntryKind::Tick, &[(1000, 4)], &c), "E-MBC-015", "past state");
    assert_eq!(refused(EntryKind::Tick, &[(0, 0)], &c), "E-MBC-015", "empty");
    let without = Policy { host: c.host, granted: c.granted.minus(CapSet::of(&[Cap::Particles])) };
    assert_eq!(refused(EntryKind::Tick, &[(0, 4)], &without), "E-MBC-024");
}
