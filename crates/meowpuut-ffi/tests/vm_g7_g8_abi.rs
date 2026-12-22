//! G-7 / G-8 host ABI (CANVAS-LIMITS.md): `MPLVmSynthPatch2` and its functions leave the old ones
//! alone, and `MPLVmLimits` takes both sizes with `features` gating `haptic.level` bytes.
#![cfg(feature = "script-vm")]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::mem::size_of;
use std::ptr;

use meowpuut_ffi::vm::*;
use meowpuut_script::mbc::ext::ExtTable;
use meowpuut_script::mbc::format::{abc, abx, encode, Block, Entry, EntryKind, Func, Module, Op, COST_TABLE, LANG};
use meowpuut_script::mbc::{synthesize_pcm, synthesize_pcm_seeded, FxEntry, SynthFilter, SynthPatch, SynthWave};

fn module_with(fx: Vec<FxEntry>) -> Vec<u8> {
    encode(&Module {
        lang: LANG,
        cost: COST_TABLE,
        host: 1,
        caps: 0,
        state_slots: 0,
        save_slots: 0,
        max_stack: 1,
        max_depth: 1,
        consts: vec![],
        funcs: vec![Func { start: 0, len: 2, regs: 1, params: 0, rets: 0 }],
        entries: vec![Entry { kind: EntryKind::Tick, view: 0, func: 0 }],
        code: vec![abx(Op::LoadI, 0, 0), abc(Op::Ret, 0, 0, 0)],
        blocks: vec![Block { start: 0, fuel: 2 }],
        ext: ExtTable { fx_table: fx, ..ExtTable::default() },
        save_meta: None,
    })
}

fn create(bytes: &[u8]) -> *mut MPLVm {
    let mut err = -99;
    let vm = unsafe { mpl_vm_create(bytes.as_ptr(), bytes.len(), 1, u32::MAX, 7, ptr::null(), &mut err) };
    assert!(!vm.is_null(), "create: {err}");
    vm
}

#[test]
fn synth_patch2_round_trips_and_old_calls_refuse_tag2() {
    let rich = SynthPatch { wave: SynthWave::Noise, filter: SynthFilter::Band, q: 3.0, noise: 0.4, noise_decay: 0.1, hold: 0.05, decay: 0.0, ..SynthPatch::default() };
    let plain = SynthPatch { wave: SynthWave::Square, ..SynthPatch::default() };
    let bytes = module_with(vec![FxEntry::Synth(rich), FxEntry::Synth(plain)]);
    let vm = create(&bytes);

    let mut old = MPLVmSynthPatch::default();
    assert_eq!(unsafe { mpl_vm_fx_synth(vm, 0, &mut old) }, MPL_VM_E_ARG, "tag 2 stays out of the old copy");
    assert_eq!(unsafe { mpl_vm_fx_synth(vm, 1, &mut old) }, MPL_VM_OK);
    let mut n = 0usize;
    assert_eq!(unsafe { mpl_fx_pcm(bytes.as_ptr(), bytes.len(), 0, 0, ptr::null_mut(), 0, &mut n) }, MPL_VM_E_ARG);

    let mut p2 = MPLVmSynthPatch2 { struct_size: size_of::<MPLVmSynthPatch2>() as u32, ..MPLVmSynthPatch2::default() };
    assert_eq!(unsafe { mpl_vm_fx_synth2(vm, 0, &mut p2) }, MPL_VM_OK);
    assert_eq!((p2.filter, p2.q, p2.noise_decay), (1, 3.0, 0.1));
    let mut bad_size = MPLVmSynthPatch2::default();
    assert_eq!(unsafe { mpl_vm_fx_synth2(vm, 0, &mut bad_size) }, MPL_VM_E_ARG);

    for seed in [0u32, 6, 15] {
        let expected = synthesize_pcm_seeded(&rich, 2, seed as u8);
        let mut pcm = vec![0i16; expected.len()];
        assert_eq!(unsafe { mpl_vm_synth_pcm2(&p2, 2, seed, pcm.as_mut_ptr(), pcm.len(), &mut n) }, MPL_VM_OK);
        assert_eq!(pcm, expected);
        let mut by_mbc = vec![0i16; expected.len()];
        assert_eq!(unsafe { mpl_fx_pcm2(bytes.as_ptr(), bytes.len(), 0, 2, seed, by_mbc.as_mut_ptr(), by_mbc.len(), &mut n) }, MPL_VM_OK);
        assert_eq!(by_mbc, expected, "mpl_fx_pcm2 and mpl_vm_synth_pcm2 share one byte stream");
    }
    let mut pcm = vec![0i16; 48_000];
    assert_eq!(unsafe { mpl_vm_synth_pcm2(&p2, 0, 16, pcm.as_mut_ptr(), pcm.len(), &mut n) }, MPL_VM_E_ARG, "seed > 15");

    // The old entry point on a tag 0 patch is the seed-0 sound it always was.
    let mut p0 = MPLVmSynthPatch::default();
    assert_eq!(unsafe { mpl_vm_fx_synth(vm, 1, &mut p0) }, MPL_VM_OK);
    let expected = synthesize_pcm(&plain, 0);
    let mut pcm = vec![0i16; expected.len()];
    assert_eq!(unsafe { mpl_vm_synth_pcm(&p0, 0, pcm.as_mut_ptr(), pcm.len(), &mut n) }, MPL_VM_OK);
    assert_eq!(pcm, expected);
    unsafe { mpl_vm_destroy(vm) };
}

#[repr(C)]
struct LimitsV0 {
    struct_size: u32,
    rest: [u32; 7],
}

const LEVEL_SRC: &str = "@meow 8.0 for keyboard.canvas
cart { needs: draw haptic kit
  rate: 30 }
on tick { haptic.level(1, {sharp: 0}) }
view { draw.clear(kit.ink) }
";

fn level_bytes(limits: *const MPLVmLimits) -> Option<Vec<u8>> {
    let mut err = -99;
    let vm = unsafe { mpl_vm_create_from_source(LEVEL_SRC.as_ptr(), LEVEL_SRC.len(), u32::MAX, 3, limits, &mut err, ptr::null_mut()) };
    if vm.is_null() {
        assert_eq!(err, MPL_VM_E_ARG);
        return None;
    }
    let tick = MPLVmEvent { struct_size: size_of::<MPLVmEvent>() as u32, kind: 1, ..MPLVmEvent::default() };
    let mut out = MPLVmStepOut { struct_size: size_of::<MPLVmStepOut>() as u32, ..MPLVmStepOut::default() };
    assert_eq!(unsafe { mpl_vm_step(vm, &tick, 1, &mut out) }, MPL_VM_OK);
    unsafe { mpl_vm_destroy(vm) };
    Some(out.haptic[..usize::from(out.haptic_count)].to_vec())
}

fn limits() -> MPLVmLimits {
    MPLVmLimits { struct_size: 36, fuel_start: 0, fuel_tick: 0, fuel_event: 0, fuel_view: 0, draw_ops: 0, area_units: 0, glyphs: 0, features: 0 }
}

#[test]
fn limits_take_both_sizes_and_features_gate_level_bytes() {
    assert_eq!(size_of::<MPLVmLimits>(), 36);
    // No limits, or the 32-byte struct of older hosts: no features, no level byte.
    assert_eq!(level_bytes(ptr::null()), Some(vec![]));
    let v0 = LimitsV0 { struct_size: 32, rest: [0; 7] };
    assert_eq!(level_bytes((&v0 as *const LimitsV0).cast()), Some(vec![]));
    // The 36-byte struct with bit 0: strength 15, sharp 0.
    let v1 = MPLVmLimits { features: MPL_VM_FEATURE_HAPTIC_LEVEL, ..limits() };
    assert_eq!(level_bytes(&v1), Some(vec![0x4F]));
    // Any other size is refused.
    let bad = MPLVmLimits { struct_size: 33, ..limits() };
    assert_eq!(level_bytes(&bad), None);
}
