//! Mobile host ABI contracts (mew-mobile-core-abi): the caps clamp, fx by VM handle,
//! Core touch routing, pad hit test, TEXT_BOX advances and the two JNI fixes
//! (2056-byte `MSV1` load, render-view length on `MPL_VM_E_BUFFER`).
#![cfg(feature = "script-vm")]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use meowpuut_ffi::vm::*;
use meowpuut_script::host::{Cap, CapSet, HostId};
use meowpuut_script::mbc::ext::ExtTable;
use meowpuut_script::mbc::format::{abc, abx, encode, ext, Block, Entry, EntryKind, Func, Module, Op, COST_TABLE, LANG};
use meowpuut_script::mbc::{
    quantize_unit, synthesize_pcm, FxEntry, HapticPattern, HapticSeg, HapticSegKind, MbcError, Policy, SaveCellKind,
    SaveMeta, SynthPatch, SynthWave, TouchUnit,
};
use meowpuut_script::mbc::vm::PadLayout;

/// One-level modules: every entry is a leaf, so the deepest frame is the widest function.
fn module(funcs: Vec<Func>, entries: Vec<Entry>, code: Vec<u32>, blocks: Vec<Block>) -> Module {
    let max_stack = funcs.iter().map(|f| f.regs).max().unwrap_or(0);
    Module {
        lang: LANG,
        cost: COST_TABLE,
        host: 1, // keyboard.canvas
        caps: 0,
        state_slots: 0,
        save_slots: 0,
        max_stack,
        max_depth: 1,
        consts: vec![],
        funcs,
        entries,
        code,
        blocks,
        ext: ExtTable::default(),
        save_meta: None,
    }
}

fn create(mbc: &[u8]) -> Result<*mut MPLVm, i32> {
    let mut err = -99;
    let vm = unsafe { mpl_vm_create(mbc.as_ptr(), mbc.len(), 1, u32::MAX, 7, ptr::null(), &mut err) };
    if vm.is_null() {
        Err(err)
    } else {
        Ok(vm)
    }
}

/// G-20 guard: a raw `MBC1` cart under `keyboard.canvas` with every bit granted still cannot
/// reach `session` (`session.kind`, `HOST` cap 14 fn 1), because the grant is clamped to the profile.
#[test]
fn raw_mbc1_session_call_under_keyboard_canvas_is_rejected_even_with_all_caps() {
    let m = module(
        vec![Func { start: 0, len: 3, regs: 1, params: 0, rets: 0 }],
        vec![Entry { kind: EntryKind::View, view: 0, func: 0 }],
        vec![abc(Op::Host, 0, Cap::Session as u8, 0), ext(1, 1), abc(Op::Ret, 0, 0, 0)],
        vec![Block { start: 0, fuel: 5 }],
    );
    let mbc = encode(&m);
    assert_eq!(create(&mbc).err(), Some(MPL_VM_E_VERIFY));
    let all = Policy { host: HostId::KeyboardCanvas, granted: CapSet::of(&Cap::ALL) };
    assert_eq!(
        meowpuut_script::mbc::verify(&mbc, &all).err(),
        Some(MbcError::CapNotGranted { pc: 0, cap: Cap::Session as u8 }),
        "rejected for the capability, not for anything else"
    );
    // The same module under a host whose profile has `session` verifies.
    let mut island = m.clone();
    island.host = HostId::ALL.iter().position(|h| *h == HostId::DecoIsland).unwrap() as u16;
    let policy = Policy { host: HostId::DecoIsland, granted: CapSet::of(&Cap::ALL) };
    let verified = meowpuut_script::mbc::verify(&encode(&island), &policy);
    assert!(verified.is_ok(), "{:?}", verified.err());
}

// --- A minimal fake `JNIEnv`: byte[] and int[] objects are `*mut FakeArr`. ---

enum FakeArr {
    Bytes(Vec<u8>),
    Ints(Vec<i32>),
}

unsafe extern "system" fn fake_len(_env: *const c_void, arr: *mut c_void) -> i32 {
    match unsafe { &*(arr as *const FakeArr) } {
        FakeArr::Bytes(v) => v.len() as i32,
        FakeArr::Ints(v) => v.len() as i32,
    }
}

unsafe extern "system" fn fake_get_bytes(_env: *const c_void, arr: *mut c_void, at: i32, n: i32, dst: *mut i8) {
    let FakeArr::Bytes(v) = (unsafe { &*(arr as *const FakeArr) }) else { panic!("not a byte[]") };
    unsafe { ptr::copy_nonoverlapping(v[at as usize..].as_ptr().cast(), dst, n as usize) };
}

unsafe extern "system" fn fake_set_bytes(_env: *const c_void, arr: *mut c_void, at: i32, n: i32, src: *const i8) {
    let FakeArr::Bytes(v) = (unsafe { &mut *(arr as *mut FakeArr) }) else { panic!("not a byte[]") };
    unsafe { ptr::copy_nonoverlapping(src.cast(), v[at as usize..].as_mut_ptr(), n as usize) };
}

unsafe extern "system" fn fake_set_ints(_env: *const c_void, arr: *mut c_void, at: i32, n: i32, src: *const i32) {
    let FakeArr::Ints(v) = (unsafe { &mut *(arr as *mut FakeArr) }) else { panic!("not an int[]") };
    unsafe { ptr::copy_nonoverlapping(src, v[at as usize..].as_mut_ptr(), n as usize) };
}

/// Calls `f` with a `JNIEnv*` whose table has only the four slots these JNI functions use.
fn with_fake_env<R>(f: impl FnOnce(*const *const *const c_void) -> R) -> R {
    let mut table = [ptr::null::<c_void>(); 233];
    table[171] = fake_len as *const c_void;
    table[200] = fake_get_bytes as *const c_void;
    table[208] = fake_set_bytes as *const c_void;
    table[211] = fake_set_ints as *const c_void;
    let table_ptr: *const *const c_void = table.as_ptr();
    f(&table_ptr as *const *const *const c_void)
}

fn obj(a: &mut FakeArr) -> *mut c_void {
    (a as *mut FakeArr).cast()
}

/// `MSV1` at the 256-cell maximum is `8 + 256 * 8 = 2056` bytes; the JNI load used to stop at
/// 1 KiB and the slot count did not fit its byte. Both directions must carry the last cell.
#[test]
fn msv1_of_256_cells_round_trips_through_jni_load_save() {
    let mut m = module(
        vec![Func { start: 0, len: 3, regs: 1, params: 0, rets: 0 }],
        vec![Entry { kind: EntryKind::Tick, view: 0, func: 0 }],
        vec![abx(Op::LoadI, 0, 9), abx(Op::SetSv, 0, 255), abc(Op::Ret, 0, 0, 0)],
        vec![Block { start: 0, fuel: 3 }],
    );
    m.save_slots = 256;
    m.save_meta = Some(SaveMeta {
        save_fields: 1,
        schema_hash: [1; 32],
        cart_hash: [2; 32],
        defaults: vec![0.0; 256],
        cell_kinds: vec![SaveCellKind::Num; 256],
    });
    let mbc = encode(&m);
    let a = create(&mbc).expect("256-cell save module");
    let tick = MPLVmEvent { struct_size: size_of::<MPLVmEvent>() as u32, kind: 1, ..MPLVmEvent::default() };
    let mut out = MPLVmStepOut { struct_size: size_of::<MPLVmStepOut>() as u32, ..MPLVmStepOut::default() };
    assert_eq!(unsafe { mpl_vm_step(a, &tick, 1, &mut out) }, MPL_VM_OK);
    let mut blob = vec![0u8; 4096];
    let mut len = 0usize;
    assert_eq!(unsafe { mpl_vm_read_save(a, blob.as_mut_ptr(), blob.len(), &mut len) }, MPL_VM_OK);
    assert_eq!(len, 2056);
    blob.truncate(len);

    let b = create(&mbc).unwrap();
    let mut arr = FakeArr::Bytes(blob.clone());
    let rc = with_fake_env(|env| unsafe {
        Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmLoadSave(env, ptr::null_mut(), b as usize as i64, obj(&mut arr))
    });
    assert_eq!(rc, MPL_VM_OK);
    let mut back = vec![0u8; 4096];
    assert_eq!(unsafe { mpl_vm_read_save(b, back.as_mut_ptr(), back.len(), &mut len) }, MPL_VM_OK);
    assert_eq!(&back[..len], &blob[..], "cell 255 (= 9) survives the round trip");
    assert_eq!(f64::from_le_bytes(blob[2048..2056].try_into().unwrap()), 9.0);
    unsafe {
        mpl_vm_destroy(a);
        mpl_vm_destroy(b);
    }
}

fn draw_view_module() -> Vec<u8> {
    // view: draw.clear(r, g, b, a) — any non-empty MDL1 list.
    encode(&module(
        vec![Func { start: 0, len: 6, regs: 4, params: 0, rets: 0 }],
        vec![Entry { kind: EntryKind::View, view: 0, func: 0 }],
        vec![
            abx(Op::LoadI, 0, 1),
            abc(Op::Mov, 1, 0, 0),
            abc(Op::Mov, 2, 0, 0),
            abc(Op::Mov, 3, 0, 0),
            abc(Op::Draw, 0, 0x01, 0),
            abc(Op::Ret, 0, 0, 0),
        ],
        vec![Block { start: 0, fuel: 9 }],
    ))
}

/// `mplVmRenderView` reports the needed length in `lenOut` on `MPL_VM_E_BUFFER` (and on success),
/// equal to the C `out_len`.
#[test]
fn jni_render_view_reports_the_needed_length_on_buffer_error() {
    let vm = create(&draw_view_module()).expect("draw module");
    let mut c_len = 0usize;
    assert_eq!(unsafe { mpl_vm_render_view(vm, 0, ptr::null_mut(), 0, &mut c_len) }, MPL_VM_E_BUFFER);
    assert!(c_len >= 16, "{c_len}");
    let render = |cap: usize| {
        let mut mdl = FakeArr::Bytes(vec![0; cap]);
        let mut len_out = FakeArr::Ints(vec![-1]);
        let rc = with_fake_env(|env| unsafe {
            Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplVmRenderView(
                env,
                ptr::null_mut(),
                vm as usize as i64,
                0,
                obj(&mut mdl),
                obj(&mut len_out),
            )
        });
        let FakeArr::Ints(l) = len_out else { unreachable!() };
        (rc, l[0])
    };
    assert_eq!(render(4), (MPL_VM_E_BUFFER, c_len as i32));
    assert_eq!(render(c_len), (c_len as i32, c_len as i32));
    unsafe { mpl_vm_destroy(vm) };
}

/// The keyboard copies fx records off the VM by handle and synthesises elsewhere: same PCM as
/// Core's `synthesize_pcm` (the bytes `mpl_fx_pcm` returns), same haptic segments.
#[test]
fn fx_records_by_vm_handle_and_thread_free_synthesis() {
    let patch = SynthPatch {
        wave: SynthWave::Square,
        freq: 660.0,
        to: 990.0,
        attack: 0.005,
        decay: 0.02,
        sustain: 0.4,
        hold: 0.01,
        release: 0.015,
        gain: 0.8,
        cutoff: 6000.0,
        vibrato_depth: 0.25,
        vibrato_rate: 6.0,
        ..SynthPatch::default()
    };
    let seg = |at, kind, dur| HapticSeg { at, kind, strength: 0.5, sharp: 0.25, dur };
    let pattern = HapticPattern { segs: vec![seg(0.0, HapticSegKind::Tap, 0.0), seg(0.1, HapticSegKind::Buzz, 0.2)] };
    let mut m = module(
        vec![Func { start: 0, len: 2, regs: 1, params: 0, rets: 0 }],
        vec![Entry { kind: EntryKind::Tick, view: 0, func: 0 }],
        vec![abx(Op::LoadI, 0, 0), abc(Op::Ret, 0, 0, 0)],
        vec![Block { start: 0, fuel: 2 }],
    );
    m.ext.fx_table = vec![FxEntry::Haptic(pattern.clone()), FxEntry::Synth(patch)];
    let vm = create(&encode(&m)).expect("fx module");

    let mut c_patch = MPLVmSynthPatch::default();
    assert_eq!(unsafe { mpl_vm_fx_synth(vm, 0, &mut c_patch) }, MPL_VM_E_ARG, "record 0 is haptic");
    assert_eq!(unsafe { mpl_vm_fx_synth(vm, 2, &mut c_patch) }, MPL_VM_E_ARG, "no record 2");
    assert_eq!(unsafe { mpl_vm_fx_synth(vm, 1, &mut c_patch) }, MPL_VM_OK);
    let expected = synthesize_pcm(&patch, 5);
    let mut n = 0usize;
    assert_eq!(unsafe { mpl_vm_synth_pcm(&c_patch, 5, ptr::null_mut(), 0, &mut n) }, MPL_VM_E_BUFFER);
    assert_eq!(n, expected.len());
    let mut pcm = vec![0i16; n];
    assert_eq!(unsafe { mpl_vm_synth_pcm(&c_patch, 5, pcm.as_mut_ptr(), pcm.len(), &mut n) }, MPL_VM_OK);
    assert_eq!(pcm, expected);
    let bad = MPLVmSynthPatch { wave: 9, ..c_patch };
    assert_eq!(unsafe { mpl_vm_synth_pcm(&bad, 0, pcm.as_mut_ptr(), pcm.len(), &mut n) }, MPL_VM_E_ARG);
    let bad = MPLVmSynthPatch { gain: f64::NAN, ..c_patch };
    assert_eq!(unsafe { mpl_vm_synth_pcm(&bad, 0, pcm.as_mut_ptr(), pcm.len(), &mut n) }, MPL_VM_E_ARG);

    let mut segs = [MPLVmHapticSeg::default(); MPL_VM_HAPTIC_MAX_SEGS];
    assert_eq!(unsafe { mpl_vm_fx_haptic(vm, 1, segs.as_mut_ptr(), segs.len(), &mut n) }, MPL_VM_E_ARG);
    assert_eq!(unsafe { mpl_vm_fx_haptic(vm, 0, segs.as_mut_ptr(), 1, &mut n) }, MPL_VM_E_BUFFER);
    assert_eq!(n, 2);
    assert_eq!(unsafe { mpl_vm_fx_haptic(vm, 0, segs.as_mut_ptr(), segs.len(), &mut n) }, MPL_VM_OK);
    let got: Vec<(f32, f32, f32, f32, u8)> = segs[..n].iter().map(|s| (s.at_s, s.dur_s, s.strength, s.sharp, s.kind)).collect();
    assert_eq!(got, vec![(0.0, 0.0, 0.5, 0.25, 0), (0.1, 0.2, 0.5, 0.25, 1)]);
    unsafe { mpl_vm_destroy(vm) };
}

fn drain(r: *mut MPLVmRouter) -> Vec<(u8, u8, u8, u8, f64, f64)> {
    let mut out = [MPLVmEvent::default(); MPL_VM_ROUTER_MAX_EVENTS];
    let n = unsafe { mpl_vm_router_drain(r, out.as_mut_ptr(), out.len()) };
    out[..n].iter().map(|e| (e.kind, e.pad_index, e.touch_id, e.phase, e.x, e.y)).collect()
}

/// C§7.1/7.3 order through the C router: press before touch(down), one coalesced move,
/// touch(cancel) before release, a sixth pointer refused, a short buffer drains nothing.
#[test]
fn router_orders_press_down_moves_and_cancel_release() {
    let r = mpl_vm_router_create(PadLayout::One as u8);
    assert!(mpl_vm_router_create(4).is_null());
    assert_eq!(unsafe { mpl_vm_router_down(r, 1001, 41.0, 22.0) }, 0);
    let mut short = [MPLVmEvent::default(); 4];
    assert_eq!(unsafe { mpl_vm_router_drain(r, short.as_mut_ptr(), short.len()) }, 0, "kept for the next drain");
    assert_eq!(drain(r), vec![(4, 0, 0, 0, 40.0, 24.0), (6, 0, 0, 0, 40.0, 24.0)]);
    unsafe {
        mpl_vm_router_move(r, 1001, 50.0, 30.0);
        mpl_vm_router_move(r, 1001, 61.0, 33.0);
    }
    assert_eq!(drain(r), vec![(6, 0, 0, 1, 60.0, 32.0)], "one move per finger per frame, last position");
    for id in 2..=5u64 {
        assert_eq!(unsafe { mpl_vm_router_down(r, id, 100.0, 100.0) }, id as i32 - 1);
    }
    assert_eq!(unsafe { mpl_vm_router_down(r, 6, 100.0, 100.0) }, -1, "≤ 5 pointers");
    let _ = drain(r);
    unsafe { mpl_vm_router_cancel(r, 1001) };
    assert_eq!(drain(r), vec![(6, 0, 0, 3, 60.0, 32.0), (5, 0, 0, 0, 60.0, 32.0)], "cancel then release");
    unsafe { mpl_vm_router_cancel_all(r) };
    let all = drain(r);
    assert_eq!(all.len(), 8, "four cancels and four releases: {all:?}");
    assert!(all.chunks(2).all(|p| p[0].0 == 6 && p[0].3 == 3 && p[1].0 == 5));
    unsafe { mpl_vm_router_destroy(r) };
}

/// `mpl_vm_pad_at` is Core's `PadLayout::at` on the router's quantised point, so the pad a host
/// highlights is the pad a `down` presses.
#[test]
fn pad_at_agrees_with_the_router_press() {
    assert_eq!(mpl_vm_pad_at(9, 10.0, 10.0), -1);
    assert_eq!(mpl_vm_pad_at(PadLayout::None as u8, 10.0, 10.0), -1);
    assert_eq!(mpl_vm_pad_at(PadLayout::Keys as u8, -5.0, 10.0), -1);
    for (x, y) in [(5.0f32, 5.0f32), (33.0, 61.0), (161.0, 150.0), (318.0, 120.0), (31.0, 1.0)] {
        let want = PadLayout::Keys.at(quantize_unit(f64::from(x), TouchUnit::Four), quantize_unit(f64::from(y), TouchUnit::Four));
        assert_eq!(mpl_vm_pad_at(PadLayout::Keys as u8, x, y), want);
        let r = mpl_vm_router_create(PadLayout::Keys as u8);
        assert_eq!(unsafe { mpl_vm_router_down(r, 1, x, y) }, 0);
        let first = drain(r)[0];
        if want >= 0 {
            assert_eq!((first.0, i32::from(first.1)), (4, want), "press of pad {want} at ({x}, {y})");
        } else {
            assert_eq!(first.0, 6, "no pad: touch only");
        }
        unsafe { mpl_vm_router_destroy(r) };
    }
}

/// TEXT_BOX advances come from the `mkd_text_width` table: they sum to the width, `'\n'` is 0,
/// and a short buffer reports the scalar count.
#[cfg(feature = "kdl")]
#[test]
fn text_advances_sum_to_text_width() {
    use meowpuut_ffi::kdl::{mkd_text_advances, mkd_text_width};
    let text = "喵 Mew，ok\n!";
    let flat = "喵 Mew，ok!";
    let mut adv = [0.0f32; 16];
    let mut n = 0usize;
    assert_eq!(unsafe { mkd_text_advances(text.as_ptr(), text.len(), 14.0, 0, adv.as_mut_ptr(), 2, &mut n) }, -7);
    assert_eq!(n, text.chars().count());
    assert_eq!(unsafe { mkd_text_advances(text.as_ptr(), text.len(), 14.0, 4, adv.as_mut_ptr(), adv.len(), &mut n) }, -1);
    assert_eq!(unsafe { mkd_text_advances(text.as_ptr(), text.len(), 14.0, 2, adv.as_mut_ptr(), adv.len(), &mut n) }, 0);
    assert_eq!(adv[text.chars().position(|c| c == '\n').unwrap()], 0.0);
    let sum: f32 = adv[..n].iter().sum();
    // `mkd_text_width` measures one line; the TEXT_BOX newline itself advances nothing.
    let width = unsafe { mkd_text_width(flat.as_ptr(), flat.len(), 14.0) };
    assert!((sum - width).abs() < 1e-3, "{sum} vs {width}");
}
