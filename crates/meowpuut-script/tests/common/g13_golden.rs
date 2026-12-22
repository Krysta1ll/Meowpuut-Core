//! The G-13 determinism program (LANGUAGE.md §18 test 5): two pools filled
//! from `rand`, stepped under gravity and drag, and hashed bit for bit. Self
//! contained so a wasm32 harness can include the same source.

use meowpuut_script::host::HostId;
use meowpuut_script::mbc::{Policy, Vm, VmEvent};
use meowpuut_script::{compile_mbc, ParamOverrides};

pub const SRC: &str = r#"@meow 8.0 for keyboard.canvas
state { a: list<Particle, 256> = []
  b: list<Particle, 256> = [] }
on tick {
  particles.emit(state.a, 5, 160, 80, {speed: vec2(20, 120), angle: vec2(0, 6.2832), life: vec2(0.2, 2), size: vec2(1, 6)})
  particles.emit(state.b, 3, 10, 10)
  particles.step(state.a, {gravity: vec2(3, 98), drag: 0.7})
  particles.step(state.b)
}
view {
  draw.particles(state.a)
  draw.particles(state.b, {shape: "square"})
}
"#;

pub const TICKS: u32 = 600;

/// FNV-1a over every state cell's bits after [`TICKS`] ticks, then over the
/// last view's `MDL1` bytes.
pub fn hashes() -> (u64, u64) {
    let policy = Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps };
    let bytes = compile_mbc(SRC, &policy, &ParamOverrides::default()).unwrap_or_else(|r| panic!("{}", r.render(SRC))).value;
    let mut vm = Vm::new(&bytes, &policy, 0x006d_6577).unwrap();
    vm.step(VmEvent::Start).unwrap();
    for _ in 0..TICKS {
        vm.step(VmEvent::Tick).unwrap();
    }
    let fnv = |bytes: &mut dyn Iterator<Item = u8>| {
        bytes.fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
    };
    let state = fnv(&mut vm.state().iter().flat_map(|v| v.to_bits().to_le_bytes()));
    let view = fnv(&mut vm.render_view(0).unwrap().mdl.iter().copied());
    (state, view)
}
