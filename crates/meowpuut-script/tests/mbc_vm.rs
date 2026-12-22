//! Focused `MBC1` runtime VM, `HOST` ABI, `MSV1` save blob, `MDL1` draw-list
//! emission, and non-freezing WCAG 2.3.1 flicker-clamp tests.

use meowpuut_script::check::sig::host::Ns;
use meowpuut_script::host::{Cap, CapSet, HostId};
use meowpuut_script::mbc::ext::ExtTable;
use meowpuut_script::mbc::flicker::{MDL_HEADER_BYTES, MDL_MAGIC, MDL_VERSION};
use meowpuut_script::mbc::format::{
    abc, abx, ext, Block, Const, Entry, EntryKind, Func, Module, Op, COST_TABLE, LANG,
};
use meowpuut_script::mbc::host_abi::{
    lookup_kit, lookup_phrase, lookup_snap, resolve_host, PHRASE_FN_BASE,
};
use meowpuut_script::mbc::vm::{
    PadLayout, SaveError, Vm, VmError, VmEvent, VmTrap, SAVE_MAGIC,
};
use meowpuut_script::mbc::{encode, Policy, SaveCellKind, SaveMeta};

const ALL_CANVAS_CAPS: CapSet = CapSet::of(&[
    Cap::Cats,
    Cap::Clock,
    Cap::Date,
    Cap::Device,
    Cap::Draw,
    Cap::Haptic,
    Cap::Kit,
    Cap::Pads,
    Cap::Rand,
    Cap::Save,
    Cap::Sfx,
    Cap::Time,
    Cap::Touch,
]);

fn canvas_policy() -> Policy {
    Policy {
        host: HostId::KeyboardCanvas,
        granted: ALL_CANVAS_CAPS,
    }
}

/// `ext_table` save record for a hand-built module with `n` zeroed `num` cells.
fn num_save(n: u16) -> SaveMeta {
    SaveMeta {
        save_fields: n,
        schema_hash: [1; 32],
        cart_hash: [2; 32],
        defaults: vec![0.0; usize::from(n)],
        cell_kinds: vec![SaveCellKind::Num; usize::from(n)],
    }
}

fn canvas_host_idx() -> u16 {
    HostId::ALL
        .iter()
        .position(|&h| h == HostId::KeyboardCanvas)
        .unwrap() as u16
}

fn host_fn_id(cap: Cap, display: &str) -> u16 {
    (0u16..64)
        .find_map(|id| {
            let e = resolve_host(cap, id)?;
            match e.target {
                meowpuut_script::mbc::HostTarget::Fn(h) if h.display() == display => Some(id),
                _ => None,
            }
        })
        .unwrap_or_else(|| panic!("missing host fn {display}"))
}

#[test]
fn host_abi_ordering_and_create_validation() {
    assert_eq!(host_fn_id(Cap::Rand, "rand.chance"), 0);
    assert_eq!(host_fn_id(Cap::Rand, "rand.int"), 1);
    assert_eq!(host_fn_id(Cap::Rand, "rand.next"), 2);
    assert_eq!(host_fn_id(Cap::Rand, "rand.range"), 3);

    assert_eq!(host_fn_id(Cap::Sfx, "sfx.note"), 0);
    assert_eq!(host_fn_id(Cap::Sfx, "sfx.play"), 1);

    assert_eq!(host_fn_id(Cap::Draw, "draw.textWidth"), 0);
    assert_eq!(lookup_snap(Ns::Box, "h").unwrap().fn_id, 1);
    assert_eq!(lookup_snap(Ns::Box, "w").unwrap().fn_id, 2);
    assert_eq!(lookup_phrase("score").unwrap().fn_id, PHRASE_FN_BASE + 14);
    assert_eq!(lookup_kit("deck").unwrap().rets, 4);
    assert_eq!(lookup_kit("radius").unwrap().rets, 1);

    let mut m = Module {
        lang: LANG,
        cost: COST_TABLE,
        host: canvas_host_idx(),
        caps: 0,
        state_slots: 0,
        save_slots: 0,
        max_stack: 2,
        max_depth: 1,
        consts: vec![],
        funcs: vec![Func { start: 0, len: 3, regs: 2, params: 0, rets: 0 }],
        entries: vec![Entry { kind: EntryKind::Tick, view: 0, func: 0 }],
        code: vec![
            abc(Op::Host, 0, Cap::Rand as u8, 0),
            ext(99, 1),
            abc(Op::Ret, 0, 0, 0),
        ],
        blocks: vec![Block { start: 0, fuel: 5 }],
        ext: ExtTable::default(),
        save_meta: None,
    };
    let err = Vm::new(&encode(&m), &canvas_policy(), 1).unwrap_err();
    assert_eq!(
        err,
        VmError::UnknownHostFn { pc: 0, cap: Cap::Rand, fn_id: 99 }
    );

    // Valid fn_id (rand.range = 3), wrong arg count (1 instead of 2).
    m.code[0] = abc(Op::Host, 0, Cap::Rand as u8, 1);
    m.code[1] = ext(3, 1);
    let err = Vm::new(&encode(&m), &canvas_policy(), 1).unwrap_err();
    assert!(matches!(err, VmError::HostArity { pc: 0, cap: Cap::Rand, fn_id: 3, .. }));
}

#[test]
fn arithmetic_bounds_fuel_trap_and_transactional_rollback() {
    // f0 start: tests 1/0=0, sqrt(-4)=0, ln(0)=-1e15, 1e14*100=1e15, OOB GETGX/SETGX/GETRX/SETRX.
    // f1 tick: mutates state[0], save[0], calls rand.next + sfx.play, then runs a counted loop of r[0]=state[4] iters.
    let start_code = vec![
        abx(Op::LoadI, 0, 1),
        abx(Op::LoadI, 1, 0),
        abc(Op::Div, 2, 0, 1),       // r2 = 1 / 0 -> 0
        abx(Op::SetG, 2, 0),
        abx(Op::LoadI, 3, -4i16 as u16),
        abc(Op::Math, 3, 3, 4),      // sqrt(-4) -> 0
        abx(Op::SetG, 3, 1),
        abc(Op::Math, 4, 1, 9),      // ln(0) -> -1e15
        abx(Op::SetG, 4, 2),
        abx(Op::LoadK, 5, 0),        // 1e14
        abx(Op::LoadI, 6, 100),
        abc(Op::Mul, 5, 5, 6),       // 1e16 -> saturated 1e15
        abx(Op::SetG, 5, 3),
        // Bounds-checked GETGX/SETGX on state[5..7] (len 2): write valid idx 0, ignore idx -1 and idx 2.
        abx(Op::LoadI, 0, 42),
        abx(Op::LoadI, 1, 0),
        abc(Op::SetGx, 0, 1, 0),
        ext(5, 2),
        abx(Op::LoadI, 0, 99),
        abx(Op::LoadI, 1, (-1i16) as u16),
        abc(Op::SetGx, 0, 1, 0),
        ext(5, 2),
        abx(Op::LoadI, 1, 2),
        abc(Op::GetGx, 2, 1, 0),     // OOB read -> 0
        ext(5, 2),
        abx(Op::SetG, 2, 7),
        // Bounds-checked GETRX/SETRX on r[6..8]: OOB idx 5 -> 0
        abx(Op::LoadI, 1, 5),
        abc(Op::GetRx, 2, 1, 0),
        ext(6, 2),
        abx(Op::SetG, 2, 6),
        // Set loop count state[4] = 2 for first tick
        abx(Op::LoadI, 0, 2),
        abx(Op::SetG, 0, 4),
        abc(Op::Ret, 0, 0, 0),
    ];
    let tick_start = start_code.len() as u32;
    let rand_next = host_fn_id(Cap::Rand, "rand.next");
    let sfx_play = host_fn_id(Cap::Sfx, "sfx.play");
    let mut code = start_code;
    code.extend_from_slice(&[
        // block @tick_start (len 10 words, fuel: 4 + 1 + 1 + 1 + 4 + 1 + 1 = 13)
        abc(Op::Host, 0, Cap::Rand as u8, 0),
        ext(rand_next, 1),
        abx(Op::SetG, 0, 0),
        abx(Op::LoadI, 1, 77),
        abx(Op::SetSv, 1, 0),
        abx(Op::LoadI, 2, 0),
        abx(Op::LoadI, 3, 1),
        abc(Op::Host, 2, Cap::Sfx as u8, 2),
        ext(sfx_play, 0),
        abx(Op::GetG, 4, 4),
        // loop body block @tick_start+10 (fuel 2: Nop + Loop)
        abc(Op::Nop, 0, 0, 0),
        abx(Op::Loop, 4, 10),
        // exit block @tick_start+12 (fuel 1: Ret)
        abc(Op::Ret, 0, 0, 0),
    ]);

    let m = Module {
        lang: LANG,
        cost: COST_TABLE,
        host: canvas_host_idx(),
        caps: 0,
        state_slots: 8,
        save_slots: 1,
        max_stack: 8,
        max_depth: 1,
        consts: vec![Const::Num(1e14)],
        funcs: vec![
            Func { start: 0, len: tick_start, regs: 8, params: 0, rets: 0 },
            Func { start: tick_start, len: 13, regs: 5, params: 0, rets: 0 },
        ],
        entries: vec![
            Entry { kind: EntryKind::Start, view: 0, func: 0 },
            Entry { kind: EntryKind::Tick, view: 0, func: 1 },
        ],
        blocks: vec![
            Block { start: 0, fuel: 34 },
            Block { start: tick_start, fuel: 14 },
            Block { start: tick_start + 10, fuel: 2 },
            Block { start: tick_start + 12, fuel: 1 },
        ],
        code,
        ext: ExtTable::default(),
        save_meta: Some(num_save(1)),
    };

    let mut vm = Vm::new(&encode(&m), &canvas_policy(), 0xCAFE_BABE).unwrap();
    let cap_before = vm.stack_capacity();
    assert_eq!(cap_before, 8);

    vm.step(VmEvent::Start).unwrap();
    assert_eq!(vm.state()[0], 0.0);
    assert_eq!(vm.state()[1], 0.0);
    assert_eq!(vm.state()[2], -1e15);
    assert_eq!(vm.state()[3], 1e15);
    assert_eq!(vm.state()[5], 42.0);
    assert_eq!(vm.state()[6], 0.0);
    assert_eq!(vm.state()[7], 0.0);

    // Tick 1 succeeds: fuel = 14 + 2*2 + 1 = 19.
    let res1 = vm.step(VmEvent::Tick).unwrap();
    assert_eq!(res1.fuel_used, 19);
    assert_eq!(res1.sfx_len, 1);
    assert!(res1.save_dirty);
    assert_eq!(vm.save_slots()[0], 77.0);
    let saved_rng_val = vm.state()[0];
    vm.clear_save_dirty();

    // Force tight tick budget (16 < 19) -> OutOfFuel before 2nd loop iter; state, save_dirty & PRNG roll back!
    vm.budgets.tick = 16;
    assert_eq!(vm.step(VmEvent::Tick), Err(VmTrap::OutOfFuel));
    assert_eq!(vm.state()[0], saved_rng_val);
    assert!(!vm.is_save_dirty());
    assert_eq!(vm.tick_count(), 2); // tick_count advances even on rollback (§6.6 rule 4)

    // Restore budget -> next tick gets the exact PRNG value that was rolled back!
    vm.budgets.tick = 40_000;
    let mut reference_vm = Vm::new(&encode(&m), &canvas_policy(), 0xCAFE_BABE).unwrap();
    reference_vm.step(VmEvent::Start).unwrap();
    reference_vm.step(VmEvent::Tick).unwrap();
    reference_vm.step(VmEvent::Tick).unwrap();

    vm.step(VmEvent::Tick).unwrap();
    assert_eq!(vm.state()[0].to_bits(), reference_vm.state()[0].to_bits());
    assert_eq!(vm.stack_capacity(), cap_before);
}

#[test]
fn determinism_pads_touches_queues_and_save_blob_validation() {
    let pad_rect = host_fn_id(Cap::Pads, "pad.rect");
    let pad_held = host_fn_id(Cap::Pads, "pad.held");
    let touch_pos = host_fn_id(Cap::Touch, "touch.pos");
    let sfx_note = host_fn_id(Cap::Sfx, "sfx.note");
    let haptic_tap = host_fn_id(Cap::Haptic, "haptic.tap");
    let rand_int = host_fn_id(Cap::Rand, "rand.int");

    // f0 press(7): saves p.index + rand.int(1, 10) into save[0], emits 10 sfx.note & 10 haptic.tap (bounded to 8).
    let press_code = vec![
        abx(Op::LoadI, 7, 1),
        abx(Op::LoadI, 8, 10),
        abc(Op::Host, 7, Cap::Rand as u8, 2),
        ext(rand_int, 1),
        abc(Op::Add, 7, 0, 7),
        abx(Op::SetSv, 7, 0),
        abx(Op::SetSv, 4, 1), // quantized x
        abx(Op::LoadI, 8, 10),
        // loop @10 (fuel: 5 LoadI + Host(4) + LoadI(1) + Host(4) + Loop(1) = 15)
        abx(Op::LoadI, 9, 2),
        abx(Op::LoadI, 10, 1),
        abx(Op::LoadI, 11, 2),
        abx(Op::LoadI, 12, 0),
        abx(Op::LoadI, 13, 1),
        abc(Op::Host, 9, Cap::Sfx as u8, 5),
        ext(sfx_note, 0),
        abx(Op::LoadI, 9, 2), // heavy
        abc(Op::Host, 9, Cap::Haptic as u8, 1),
        ext(haptic_tap, 0),
        abx(Op::Loop, 8, 8),
        abc(Op::Ret, 0, 0, 0),
    ];
    let tick_start = press_code.len() as u32;
    let mut code = press_code;
    code.extend_from_slice(&[
        // f1 tick: queries pad.rect(10), pad.held(10), touch.pos(1) -> state[0..7]
        abx(Op::LoadI, 0, 10),
        abc(Op::Host, 0, Cap::Pads as u8, 1),
        ext(pad_rect, 4),
        abx(Op::SetG, 0, 0),
        abx(Op::SetG, 1, 1),
        abx(Op::LoadI, 0, 10),
        abc(Op::Host, 0, Cap::Pads as u8, 1),
        ext(pad_held, 1),
        abx(Op::SetG, 0, 2),
        abx(Op::LoadI, 0, 1),
        abc(Op::Host, 0, Cap::Touch as u8, 1),
        ext(touch_pos, 2),
        abx(Op::SetG, 0, 3),
        abx(Op::SetG, 1, 4),
        abc(Op::Ret, 0, 0, 0),
    ]);

    let m = Module {
        lang: LANG,
        cost: COST_TABLE,
        host: canvas_host_idx(),
        caps: 0,
        state_slots: 5,
        save_slots: 2,
        max_stack: 14,
        max_depth: 1,
        consts: vec![],
        funcs: vec![
            Func { start: 0, len: tick_start, regs: 14, params: 7, rets: 0 },
            Func { start: tick_start, len: 15, regs: 4, params: 0, rets: 0 },
        ],
        entries: vec![
            Entry { kind: EntryKind::Press, view: 0, func: 0 },
            Entry { kind: EntryKind::Tick, view: 0, func: 1 },
        ],
        blocks: vec![
            Block { start: 0, fuel: 10 },
            Block { start: 8, fuel: 15 },
            Block { start: 19, fuel: 1 },
            Block { start: tick_start, fuel: 21 },
        ],
        code,
        ext: ExtTable::default(),
        save_meta: Some(num_save(2)),
    };
    let bytes = encode(&m);
    let mut vm_a = Vm::new(&bytes, &canvas_policy(), 12345).unwrap();
    let mut vm_b = Vm::new(&bytes, &canvas_policy(), 12345).unwrap();
    for vm in [&mut vm_a, &mut vm_b] {
        let mut env = vm.env().clone();
        env.pad_layout = PadLayout::Keys;
        vm.set_env(env).unwrap();
    }

    let step_a = vm_a
        .step(VmEvent::Press { pad: 10, touch_id: 1, x: 33.9, y: 70.1 })
        .unwrap();
    let step_b = vm_b
        .step(VmEvent::Press { pad: 10, touch_id: 1, x: 33.9, y: 70.1 })
        .unwrap();
    assert_eq!(step_a, step_b);
    assert_eq!(step_a.sfx_len, 8);
    assert_eq!(step_a.haptic_len, 8);
    assert_eq!(step_a.sfx[0] >> 30, 1);

    vm_a.step(VmEvent::Touch { id: 1, phase: 0, x: 33.9, y: 70.1 }).unwrap();
    vm_a.step(VmEvent::Tick).unwrap();
    vm_a.step(VmEvent::Tick).unwrap();
    // Pad 10 in Keys layout = row 1, col 0 -> x=18, y=56; held 2 ticks at 30 Hz = 2/30s; touch quantized to (34, 70): keyboard.canvas has a 1-unit grid (CANVAS-LIMITS G-9)
    assert_eq!(vm_a.state()[0], 18.0);
    assert_eq!(vm_a.state()[1], 56.0);
    assert!((vm_a.state()[2] - (2.0 / 30.0)).abs() < 1e-12);
    assert_eq!(vm_a.state()[3], 34.0);
    assert_eq!(vm_a.state()[4], 70.0);

    // Save blob round-trip & strict validation
    let blob = vm_a.dump_save();
    assert_eq!(&blob[0..4], &SAVE_MAGIC);
    assert_eq!(blob.len(), 8 + 2 * 8);

    let mut vm_loaded = Vm::new(&bytes, &canvas_policy(), 999).unwrap();
    vm_loaded.load_save(&blob).unwrap();
    assert_eq!(vm_loaded.save_slots(), vm_a.save_slots());

    let mut bad = blob.clone();
    bad[0] = b'X';
    assert_eq!(vm_loaded.load_save(&bad), Err(SaveError::BadMagic));

    let mut bad_ver = blob.clone();
    bad_ver[4] = 2;
    assert_eq!(vm_loaded.load_save(&bad_ver), Err(SaveError::UnsupportedVersion(2)));

    let mut bad_slots = blob.clone();
    bad_slots[5] = 1;
    assert!(matches!(vm_loaded.load_save(&bad_slots), Err(SaveError::SlotCountMismatch { .. })));

    let mut bad_nan = blob.clone();
    bad_nan[8..16].copy_from_slice(&f64::NAN.to_le_bytes());
    assert_eq!(vm_loaded.load_save(&bad_nan), Err(SaveError::NonFinite { slot: 0 }));
    // Atomic: prior save values remain intact after rejected loads.
    assert_eq!(vm_loaded.save_slots(), vm_a.save_slots());
}

#[test]
fn mdl1_emission_fmt_and_non_freezing_flicker_limiter() {
    let phrase_score = lookup_phrase("score").unwrap();
    // f0 tick: toggles state[0] between 0 and 1 (15 Hz strobe) and advances state[1] += 4.0 (moving x).
    // f1 view: CLEAR(state[0]..), PUSH, XFORM, RECT(x=state[1], y=20, w=30, h=30, red), TEXT(fmt "{:04} {:.1}"), A11Y(L.score) — intentionally omits POP to verify auto-POP!
    let tick_code = vec![
        abx(Op::GetG, 0, 0),
        abc(Op::Not, 0, 0, 0),
        abx(Op::SetG, 0, 0),
        abx(Op::GetG, 1, 1),
        abx(Op::LoadI, 2, 4),
        abc(Op::Add, 1, 1, 2),
        abx(Op::SetG, 1, 1),
        abc(Op::Ret, 0, 0, 0),
    ];
    let view_start = tick_code.len() as u32;
    let mut code = tick_code;
    code.extend_from_slice(&[
        // CLEAR(c, c, c, 1)
        abx(Op::GetG, 0, 0),
        abc(Op::Mov, 1, 0, 0),
        abc(Op::Mov, 2, 0, 0),
        abx(Op::LoadI, 3, 1),
        abc(Op::Draw, 0, 0x01, 0),
        // PUSH (unclosed -> auto-closed by builder)
        abc(Op::Draw, 0, 0x10, 0),
        // RECT(x=state[1], y=20, w=40, h=40, color=(1,0,0,1))
        abx(Op::GetG, 0, 1),
        abx(Op::LoadI, 1, 20),
        abx(Op::LoadI, 2, 40),
        abx(Op::LoadI, 3, 40),
        abx(Op::LoadI, 4, 1),
        abx(Op::LoadI, 5, 0),
        abx(Op::LoadI, 6, 0),
        abx(Op::LoadI, 7, 1),
        abc(Op::Draw, 0, 0x02, 0),
        // TEXT(x=10, y=14, size=12, color=(1,1,1,1), align=1, weight=0, tpl=const 0, args=[7, 3.25, 0, 0])
        abx(Op::LoadI, 0, 10),
        abx(Op::LoadI, 1, 14),
        abx(Op::LoadI, 2, 12),
        abx(Op::LoadI, 3, 1),
        abx(Op::LoadI, 4, 1),
        abx(Op::LoadI, 5, 1),
        abx(Op::LoadI, 6, 1),
        abx(Op::LoadI, 7, 1),
        abx(Op::LoadI, 8, 0),
        abx(Op::LoadS, 9, 0),
        abx(Op::LoadI, 10, 7),
        abx(Op::LoadK, 11, 1),
        abx(Op::LoadI, 12, 0),
        abx(Op::LoadI, 13, 0),
        abc(Op::Draw, 0, 0x0A, 1),
        // A11Y(L.score, has_value=1, value=7)
        abc(Op::Host, 0, Cap::Draw as u8, 0),
        ext(phrase_score.fn_id, 1),
        abx(Op::LoadI, 1, 0),
        abx(Op::LoadI, 2, 0),
        abx(Op::LoadI, 3, 0),
        abx(Op::LoadI, 4, 0),
        abx(Op::LoadI, 5, 1),
        abx(Op::LoadI, 6, 7),
        abc(Op::Draw, 0, 0x30, 0),
        abc(Op::Ret, 0, 0, 0),
    ]);

    let view_len = (code.len() as u32) - view_start;
    let m = Module {
        lang: LANG,
        cost: COST_TABLE,
        host: canvas_host_idx(),
        caps: 0,
        state_slots: 2,
        save_slots: 0,
        max_stack: 14,
        max_depth: 1,
        consts: vec![Const::Str("{:04}/{:.1}".into()), Const::Num(3.25)],
        funcs: vec![
            Func { start: 0, len: view_start, regs: 3, params: 0, rets: 0 },
            Func { start: view_start, len: view_len, regs: 14, params: 0, rets: 0 },
        ],
        entries: vec![
            Entry { kind: EntryKind::Tick, view: 0, func: 0 },
            Entry { kind: EntryKind::View, view: 0, func: 1 },
        ],
        blocks: vec![
            Block { start: 0, fuel: 8 },
            Block { start: view_start, fuel: 57 },
        ],
        code,
        ext: ExtTable::default(),
        save_meta: None,
    };

    let mut vm = Vm::new(&encode(&m), &canvas_policy(), 7).unwrap();
    let mut saw_clamped = false;
    let mut prev_rect_x = 0.0f32;

    for step_idx in 1..=20 {
        vm.step(VmEvent::Tick).unwrap();
        let out = vm.render_view(0).unwrap();
        let mdl = out.mdl;
        assert_eq!(&mdl[0..4], &MDL_MAGIC);
        assert_eq!(u16::from_le_bytes([mdl[4], mdl[5]]), MDL_VERSION);
        let op_count = u16::from_le_bytes([mdl[6], mdl[7]]);
        let byte_len = u32::from_le_bytes([mdl[8], mdl[9], mdl[10], mdl[11]]) as usize;
        assert_eq!(byte_len, mdl.len());
        assert_eq!(byte_len % 4, 0);
        // CLEAR + PUSH + RECT + TEXT + A11Y + auto-POP = 6 ops
        assert_eq!(op_count, 6);

        // Walk ops: verify alignment, extract RECT.x, formatted TEXT, A11Y("分數"), and trailing POP.
        let mut cursor = MDL_HEADER_BYTES;
        let mut push_depth = 0i32;
        let mut rect_x = 0.0f32;
        let mut text_str = String::new();
        let mut a11y_str = String::new();
        for _ in 0..op_count {
            let op = mdl[cursor];
            let sz = u16::from_le_bytes([mdl[cursor + 2], mdl[cursor + 3]]) as usize;
            assert!(sz >= 4 && sz % 4 == 0 && cursor + sz <= byte_len);
            let p = &mdl[cursor + 4..cursor + sz];
            match op {
                0x10 => push_depth += 1,
                0x11 => push_depth -= 1,
                0x02 => rect_x = f32::from_le_bytes([p[0], p[1], p[2], p[3]]),
                0x0A => {
                    let len = u16::from_le_bytes([p[18], p[19]]) as usize;
                    text_str = std::str::from_utf8(&p[20..20 + len]).unwrap().to_owned();
                }
                0x30 => {
                    let len = u16::from_le_bytes([p[0], p[1]]) as usize;
                    a11y_str = std::str::from_utf8(&p[8..8 + len]).unwrap().to_owned();
                }
                _ => {}
            }
            cursor += sz;
        }
        assert_eq!(cursor, byte_len);
        assert_eq!(push_depth, 0, "auto-POP must balance PUSH");
        assert_eq!(text_str, "0007/3.3");
        assert_eq!(a11y_str, "分數");

        // Animation NEVER freezes even when flash delta clamping activates!
        assert_eq!(rect_x, (step_idx as f32) * 4.0);
        assert!(rect_x > prev_rect_x);
        prev_rect_x = rect_x;

        if out.flash_clamped {
            saw_clamped = true;
            // CLEAR colour at offset 16+4..16+8 must NOT be pure 0x00 or pure 0xFF when clamped!
            let clear_r = mdl[MDL_HEADER_BYTES + 7]; // LE byte 3 = R of 0xRRGGBBAA
            assert!(
                (1..=254).contains(&clear_r),
                "clamped CLEAR R={clear_r} should be damped between extremes"
            );
        }
    }
    assert!(saw_clamped, "15 Hz full-canvas strobe must trigger flash clamping");
}

fn compile_canvas(src: &str) -> Vm {
    let policy = canvas_policy();
    let compiled = meowpuut_script::compile_mbc(src, &policy, &meowpuut_script::ParamOverrides::default())
        .unwrap_or_else(|r| panic!("{}", r.render(src)));
    assert!(!compiled.report.has_errors(), "{}", compiled.report.render(src));
    let mut vm = Vm::new(&compiled.value, &policy, 0x1234).expect("VM accepts compiled module");
    let mut env = vm.env().clone();
    env.pad_layout = PadLayout::Keys;
    vm.set_env(env).expect("set_env");
    vm
}

#[test]
fn g11_while_fuel_rollback_and_view_recovery() {
    let src = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit pads }
state {
  sum: num = 0
  mode: num = 0
}
on press(p) {
  state.mode = p.index + 1
}
on tick {
  if state.mode == 1 {
    state.sum = 999
    while true {}
  }
  var i = 0
  while i < 6 {
    i = i + 1
    if i == 3 { continue }
    if i == 5 { break }
    state.sum = state.sum + i
  }
}
view {
  if state.mode == 2 {
    while true {}
  }
  draw.clear(kit.deck)
  draw.rect(state.sum, 0, 10, 10, kit.ink)
}
"#;
    let mut vm = compile_canvas(src);

    // Tick 1: bounded while (1 + 2 + 4 = 7) commits and renders valid MDL1.
    vm.step(VmEvent::Tick).expect("tick 1");
    assert_eq!(vm.state()[0], 7.0);
    let prev_mdl = vm.render_view(0).expect("view 1").mdl.to_vec();
    assert_eq!(&prev_mdl[0..4], &MDL_MAGIC);

    // Trigger infinite while in on tick -> OutOfFuel rollback (sum stays 7, not 999).
    vm.step(VmEvent::Press { pad: 0, touch_id: 0, x: 0.0, y: 0.0 }).expect("press 0");
    assert_eq!(vm.step(VmEvent::Tick), Err(VmTrap::OutOfFuel));
    assert_eq!(vm.state()[0], 7.0);

    // Clear trap mode -> next tick runs cleanly (sum = 14).
    vm.step(VmEvent::Press { pad: 2, touch_id: 0, x: 0.0, y: 0.0 }).expect("press 2");
    vm.step(VmEvent::Tick).expect("tick after rollback");
    assert_eq!(vm.state()[0], 14.0);

    // Trigger infinite while in view -> OutOfFuel without freezing or corrupting VM state.
    vm.step(VmEvent::Press { pad: 1, touch_id: 0, x: 0.0, y: 0.0 }).expect("press 1");
    assert_eq!(vm.render_view(0).unwrap_err(), VmTrap::OutOfFuel);
    vm.step(VmEvent::Press { pad: 2, touch_id: 0, x: 0.0, y: 0.0 }).expect("press 2");
    assert!(vm.render_view(0).is_ok());
}

#[test]
fn g12_timers_order_rearm_rollback_and_wake_at_tick() {
    // Part 1: dispatch order (input -> timers slot 0..7 -> tick), same-tag re-arm resets slot,
    // periodic e.count, and R-FUEL inside on timer restores timer + state changes.
    let src = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit pads }
state {
  trace: [num; 16]
  n: num = 0
  p_count: num = 0
  p_active: num = 0
  extra_active: num = 0
  trap_tag: num = 0
}
fn push_code(code: num) {
  if state.n < 16 {
    state.trace[state.n] = code
    state.n = state.n + 1
  }
}
on start {
  // Source order assigns slots: "a" -> 0, "b" -> 1, "p" -> 2, "extra" -> 3.
  timer.after("a", 0.1)
  timer.after("b", 0.2)
  timer.every("p", 0.1)
  timer.cancel("extra")
}
on press(p) {
  if p.index == 0 {
    // Re-arm "a" to 0.2s (same tick as "b"): resets slot 0 instead of stacking.
    timer.after("a", 0.2)
  } else if p.index == 1 {
    push_code(10)
  } else if p.index == 2 {
    state.trap_tag = 1
    timer.after("a", 0.1)
  }
}
on timer(e) {
  if e.tag == "a" {
    if state.trap_tag == 1 {
      push_code(99)
      timer.after("extra", 1.0)
      timer.cancel("p")
      while true {}
    }
    push_code(20)
  } else if e.tag == "b" {
    push_code(21)
  } else if e.tag == "p" {
    state.p_count = e.count
  }
}
on tick {
  push_code(30)
  state.p_active = timer.active("p") ? 1 : 0
  state.extra_active = timer.active("extra") ? 1 : 0
}
view {
  draw.clear(kit.deck)
}
"#;
    let mut vm = compile_canvas(src);
    // Rate 10 Hz -> 0.1s = 1 tick, 0.2s = 2 ticks.
    let mut env = vm.env().clone();
    env.rate = 10.0;
    vm.set_env(env).expect("set_env");

    vm.step(VmEvent::Start).expect("start");
    // Re-arm "a" to 0.2s (tick 2), same due tick as "b".
    vm.step(VmEvent::Press { pad: 0, touch_id: 0, x: 0.0, y: 0.0 }).expect("re-arm a");

    // Tick 1: "a" must NOT fire (was reset to tick 2); "p" fires (count 1); tick logs 30.
    vm.step(VmEvent::Tick).expect("tick 1");
    assert_eq!(vm.state()[16], 1.0); // n == 1 (only tick 30)
    assert_eq!(vm.state()[0], 30.0);
    assert_eq!(vm.state()[17], 1.0); // p_count == 1

    // Frame 2: input (10) -> timers slot 0 ("a" = 20) -> slot 1 ("b" = 21) -> tick (30).
    vm.step(VmEvent::Press { pad: 1, touch_id: 0, x: 0.0, y: 0.0 }).expect("press 1");
    vm.step(VmEvent::Tick).expect("tick 2");
    let slots = vm.state();
    assert_eq!(slots[16], 5.0);
    assert_eq!(&slots[0..5], &[30.0, 10.0, 20.0, 21.0, 30.0]);
    assert_eq!(slots[17], 2.0); // p_count == 2

    // Frame 3: arm "a" to trap with OutOfFuel inside on timer after mutating trace, arming "extra", cancelling "p".
    vm.step(VmEvent::Press { pad: 2, touch_id: 0, x: 0.0, y: 0.0 }).expect("arm trapping a");
    let res = vm.step(VmEvent::Tick).expect("tick 3 continues after timer trap");
    assert_eq!(res.timer_traps, 1);
    let slots = vm.state();
    // 99 was rolled back, "extra" was NOT armed, "p" stayed active and fired (count 3), and on tick ran (30).
    assert_eq!(slots[16], 6.0);
    assert_eq!(slots[5], 30.0);
    assert_eq!(slots[17], 3.0);
    assert_eq!(slots[18], 1.0); // p_active == 1
    assert_eq!(slots[19], 0.0); // extra_active == 0

    // Part 2: program without `on tick` wakes at earliest armed timer, not every frame,
    // even when `on timer` reads `time.tick`.
    let idle_src = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit time }
state { fired_at: num = 0 }
on start { timer.after("wake", 0.5) }
on timer(e) {
  if e.tag == "wake" { state.fired_at = time.tick }
}
view {
  draw.clear(kit.deck)
  if timer.active("wake") {
    draw.rect(0, 0, 10, 10, kit.ink)
  }
}
"#;
    let mut idle_vm = compile_canvas(idle_src);
    assert_eq!(idle_vm.wake_at_tick(), 0);
    idle_vm.step(VmEvent::Start).expect("idle start");
    assert_eq!(idle_vm.wake_at_tick(), 15); // 0.5s * 30Hz
    assert_eq!(idle_vm.skip_idle_ticks(100), 14); // never skips onto due tick
    idle_vm.step(VmEvent::Tick).expect("due tick 15");
    assert_eq!(idle_vm.state()[0], 15.0);
    assert_eq!(idle_vm.wake_at_tick(), 0);
}
