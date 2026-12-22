//! G-14 (`MSB1` structured save, LANGUAGE.md §16.5a, CANVAS.md §10)
//! acceptance tests and G-20 hard-invariant negative guards.

use meowpuut_script::check::analyze;
use meowpuut_script::diag::{Code, Sink};
use meowpuut_script::host::{Cap, HostId, Tier, PROFILES};
use meowpuut_script::mbc::format::{
    abc, abx, encode, ext, Block, Entry, EntryKind, Func, Module, Op, COST_TABLE, LANG,
};
use meowpuut_script::mbc::{
    compile, hmac_sha256, verify, Policy, SaveCellKind, SaveError, SaveMeta, Vm, VmEvent, VmTrap, MSB1_HEADER_BYTES,
    MSB1_MAC_BYTES, MSB1_MAGIC, MSB1_MAX_BYTES, MSB1_VERSION,
};
use meowpuut_script::share::share_forms;
use meowpuut_script::{check, parse};

const KEY_A: [u8; 32] = [0x42; 32];
const KEY_B: [u8; 32] = [0x99; 32];

fn canvas_policy() -> Policy {
    Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps }
}

fn compile_canvas(src: &str) -> Vec<u8> {
    let parsed = parse(src);
    let file = parsed.file.unwrap_or_else(|| panic!("parse failed: {:?}", parsed.report));
    let mut sink = Sink::new();
    let checked = analyze(&file, src, HostId::KeyboardCanvas, &mut sink)
        .unwrap_or_else(|| panic!("check failed: {:?}", sink.finish().0));
    compile(&checked, &canvas_policy()).expect("compile succeeds")
}

/// Builds a properly MAC-authenticated `MSB1` blob with caller-chosen payload bytes,
/// used to test boundary domain validation independent of MAC tampering.
fn forge_signed_msb1(
    key: &[u8; 32],
    schema_hash: &[u8; 32],
    cart_hash: &[u8; 32],
    cells: &[f64],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(MSB1_HEADER_BYTES + cells.len() * 8 + MSB1_MAC_BYTES);
    out.extend_from_slice(&MSB1_MAGIC);
    out.extend_from_slice(&MSB1_VERSION.to_le_bytes());
    out.extend_from_slice(&(cells.len() as u16).to_le_bytes());
    out.extend_from_slice(schema_hash);
    out.extend_from_slice(cart_hash);
    for &v in cells {
        out.extend_from_slice(&v.to_le_bytes());
    }
    let mac = hmac_sha256(key, &out);
    out.extend_from_slice(&mac);
    out
}

const RICH_SAVE_SRC: &str = r#"@meow 8.0 for keyboard.canvas
struct Progress { stage: num, mode: "easy" | "hard" }
save {
  best: num = 7
  unlocked: [bool; 4] = [true, false, false, false]
  last: Progress = {stage: 2, mode: "easy"}
  tint: color = #4080C0
  align: "left" | "right" = "left"
  pos: vec2 = vec2(10, 20)
}
state {
  idx: num = 2
}
on tick {
  save.best = 99
  save.unlocked[state.idx] = true
  save.last.stage = 5
  save.last.mode = "hard"
  save.tint = #FF0080
  save.align = "right"
  save.pos = vec2(33, 44)
}
view {
  draw.clear(save.tint)
  draw.number(save.best, save.pos.x, save.pos.y)
}
"#;

#[test]
fn hmac_sha256_matches_rfc4231_vector() {
    // RFC 4231 Test Case 2: key = "Jefe" (zero-padded to 32 bytes is identical to 64-byte block),
    // data = "what do ya want for nothing?".
    let mut key = [0u8; 32];
    key[..4].copy_from_slice(b"Jefe");
    let mac = hmac_sha256(&key, b"what do ya want for nothing?");
    let hex: String = mac.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
}

#[test]
fn structured_save_round_trip_and_every_single_byte_flip_resets() {
    let mbc = compile_canvas(RICH_SAVE_SRC);
    let mut vm = Vm::new(&mbc, &canvas_policy(), 1).expect("vm creates");

    // 1 + 4 + 2 + 4 + 1 + 2 = 14 flattened cells, initialized to declared defaults (not zero!).
    assert_eq!(vm.save_slots().len(), 14);
    let defaults = vm.save_defaults().to_vec();
    assert_eq!(vm.save_slots(), defaults.as_slice());
    assert_eq!(defaults[0], 7.0); // best
    assert_eq!(defaults[1], 1.0); // unlocked[0] = true
    assert_eq!(defaults[5], 2.0); // last.stage = 2
    assert_eq!(defaults[6], 1.0); // last.mode = "easy" (user enum ordinal 1)
    assert_eq!(defaults[11], 0.0); // align = "left" (ALIGN ordinal 0)
    assert_eq!(defaults[12], 10.0); // pos.x

    // Run tick: mutates static fields, nested record, and dynamically indexed array element.
    vm.step(VmEvent::Start).unwrap();
    let step = vm.step(VmEvent::Tick).unwrap();
    assert!(step.save_dirty);
    let mutated = vm.save_slots().to_vec();
    assert_eq!(mutated[0], 99.0);
    assert_eq!(mutated[3], 1.0); // unlocked[2] = true via SetSvx
    assert_eq!(mutated[5], 5.0);
    assert_eq!(mutated[6], 2.0); // "hard"
    assert_eq!(mutated[11], 2.0); // "right" (ALIGN ordinal 2)
    assert_eq!(mutated[12], 33.0);
    assert_eq!(mutated[13], 44.0);

    // Encode MSB1 and verify exact wire layout.
    let blob = vm.save_msb1(&KEY_A).expect("encode MSB1");
    assert!(!vm.is_save_dirty());
    assert_eq!(blob.len(), MSB1_HEADER_BYTES + 14 * 8 + MSB1_MAC_BYTES);
    assert!(blob.len() <= 2160);
    assert_eq!(&blob[0..4], &MSB1_MAGIC);
    assert_eq!(u16::from_le_bytes([blob[4], blob[5]]), MSB1_VERSION);
    assert_eq!(u16::from_le_bytes([blob[6], blob[7]]), 14);
    assert_eq!(&blob[8..40], &vm.save_schema_hash());
    assert_eq!(&blob[40..72], &vm.cart_hash());

    // Fresh VM loads the MSB1 blob and restores all 14 cells.
    let mut vm2 = Vm::new(&mbc, &canvas_policy(), 99).unwrap();
    vm2.load_msb1(&KEY_A, &blob).expect("valid MSB1 loads");
    assert_eq!(vm2.save_slots(), mutated.as_slice());

    // Wrong key → E-SAV-002 + reset to declared defaults.
    let err = vm2.load_msb1(&KEY_B, &blob).unwrap_err();
    assert_eq!(err, SaveError::BadMac);
    assert_eq!(err.code(), Code::ESav002.as_str());
    assert_eq!(Code::ESav002.title_zh(), "存檔已重置");
    assert_eq!(vm2.save_slots(), defaults.as_slice());

    // Flip EVERY single byte in the blob → E-SAV-002 + reset to declared defaults.
    for pos in 0..blob.len() {
        vm2.load_msb1(&KEY_A, &blob).unwrap();
        assert_eq!(vm2.save_slots(), mutated.as_slice());
        let mut flipped = blob.clone();
        flipped[pos] ^= 0x01;
        let err = vm2.load_msb1(&KEY_A, &flipped).unwrap_err();
        assert_eq!(err.code(), "E-SAV-002", "byte {pos} flip must yield E-SAV-002");
        assert_eq!(vm2.save_slots(), defaults.as_slice(), "byte {pos} flip must reset save");
        assert!(!vm2.is_save_dirty());
    }
}

#[test]
fn other_cart_hash_and_schema_mismatch_are_rejected_and_reset() {
    let mbc_a = compile_canvas(RICH_SAVE_SRC);
    // Same save schema, different code in `on tick` → identical schema_hash, different cart_hash.
    let other_cart_src = RICH_SAVE_SRC.replace("save.best = 99", "save.best = 100");
    let mbc_b = compile_canvas(&other_cart_src);

    let mut vm_a = Vm::new(&mbc_a, &canvas_policy(), 1).unwrap();
    vm_a.step(VmEvent::Start).unwrap();
    vm_a.step(VmEvent::Tick).unwrap();
    let blob_a = vm_a.save_msb1(&KEY_A).unwrap();

    let mut vm_b = Vm::new(&mbc_b, &canvas_policy(), 1).unwrap();
    assert_eq!(vm_a.save_schema_hash(), vm_b.save_schema_hash());
    assert_ne!(vm_a.cart_hash(), vm_b.cart_hash());
    vm_b.step(VmEvent::Start).unwrap();
    vm_b.step(VmEvent::Tick).unwrap();
    assert_eq!(vm_b.save_slots()[0], 100.0);

    // Loading Cart A's blob into Cart B fails with CartMismatch (E-SAV-002) and resets to defaults.
    let err = vm_b.load_msb1(&KEY_A, &blob_a).unwrap_err();
    assert_eq!(err, SaveError::CartMismatch);
    assert_eq!(err.code(), "E-SAV-002");
    assert_eq!(vm_b.save_slots(), vm_b.save_defaults());

    // A built-in program takes the save of its earlier version, but nothing else that is wrong with a blob.
    vm_b.load_msb1_update(&KEY_A, &blob_a).unwrap();
    assert_eq!(vm_b.save_slots(), vm_a.save_slots());
    assert_eq!(vm_b.load_msb1_update(&KEY_B, &blob_a).unwrap_err(), SaveError::BadMac);

    // Forged blob with Cart B's cart_hash but a different schema_hash → SchemaMismatch + reset.
    let wrong_schema = [0xAA; 32];
    let bad_schema_blob = forge_signed_msb1(&KEY_A, &wrong_schema, &vm_b.cart_hash(), vm_b.save_defaults());
    let err = vm_b.load_msb1(&KEY_A, &bad_schema_blob).unwrap_err();
    assert_eq!(err, SaveError::SchemaMismatch);
    assert_eq!(err.code(), "E-SAV-002");
}

#[test]
fn nan_inf_and_out_of_domain_cells_are_rejected_even_with_valid_mac() {
    let mbc = compile_canvas(RICH_SAVE_SRC);
    let mut vm = Vm::new(&mbc, &canvas_policy(), 1).unwrap();
    let defaults = vm.save_defaults().to_vec();
    let schema = vm.save_schema_hash();
    let cart = vm.cart_hash();

    // Mutate first so we verify every rejection resets back to defaults.
    let mutate = |vm: &mut Vm| {
        vm.step(VmEvent::Start).unwrap();
        vm.step(VmEvent::Tick).unwrap();
        assert_ne!(vm.save_slots(), defaults.as_slice());
    };

    let cases: &[(&str, usize, f64, SaveError)] = &[
        ("NaN in num", 0, f64::NAN, SaveError::NonFinite { slot: 0 }),
        ("+Inf in num", 0, f64::INFINITY, SaveError::NonFinite { slot: 0 }),
        ("-Inf in vec2", 12, f64::NEG_INFINITY, SaveError::NonFinite { slot: 12 }),
        ("bool = 2", 1, 2.0, SaveError::OutOfRange { slot: 1 }),
        ("bool = 0.5", 2, 0.5, SaveError::OutOfRange { slot: 2 }),
        ("user enum = 0", 6, 0.0, SaveError::OutOfRange { slot: 6 }),
        ("user enum = 3", 6, 3.0, SaveError::OutOfRange { slot: 6 }),
        ("user enum = 1.5", 6, 1.5, SaveError::OutOfRange { slot: 6 }),
        ("color < 0", 7, -0.01, SaveError::OutOfRange { slot: 7 }),
        ("color > 1", 10, 1.01, SaveError::OutOfRange { slot: 10 }),
        ("host enum subset hole (1 not in {0,2})", 11, 1.0, SaveError::OutOfRange { slot: 11 }),
        ("host enum subset out of range", 11, 3.0, SaveError::OutOfRange { slot: 11 }),
    ];

    for &(label, slot, bad_val, expected) in cases {
        mutate(&mut vm);
        let mut cells = defaults.clone();
        cells[slot] = bad_val;
        let blob = forge_signed_msb1(&KEY_A, &schema, &cart, &cells);
        let err = vm.load_msb1(&KEY_A, &blob).unwrap_err();
        assert_eq!(err, expected, "{label}");
        assert_eq!(vm.save_slots(), defaults.as_slice(), "{label} must reset");
    }
}

#[test]
fn max_256_cell_save_fits_msb1_limit_and_rolls_back_on_out_of_fuel() {
    let zeros = vec!["0"; 255].join(", ");
    let src = format!(
        "@meow 8.0 for keyboard.canvas\nsave {{\n  arr: [num; 255] = [{zeros}]\n  tail: num = 42\n}}\non tick {{\n  save.tail = 999\n  for i in 0..255 {{\n    save.arr[i] = i\n  }}\n}}\nview {{ }}\n"
    );
    let mbc = compile_canvas(&src);
    let mut vm = Vm::new(&mbc, &canvas_policy(), 1).unwrap();
    assert_eq!(vm.save_slots().len(), 256);
    assert_eq!(vm.save_slots()[255], 42.0);

    // Tight tick budget forces OutOfFuel mid-loop: both SetSv and SetSvx mutations roll back.
    vm.budgets.tick = 100;
    assert_eq!(vm.step(VmEvent::Tick), Err(VmTrap::OutOfFuel));
    assert_eq!(vm.save_slots()[255], 42.0);
    assert_eq!(vm.save_slots()[0], 0.0);
    assert!(!vm.is_save_dirty());

    // Normal budget succeeds and encodes to exactly 2152 bytes (<= 2160).
    vm.budgets.tick = 40_000;
    vm.step(VmEvent::Tick).unwrap();
    let blob = vm.save_msb1(&KEY_A).unwrap();
    assert_eq!(blob.len(), MSB1_MAX_BYTES);
    assert!(blob.len() <= 2160);
    let mut vm2 = Vm::new(&mbc, &canvas_policy(), 2).unwrap();
    vm2.load_msb1(&KEY_A, &blob).unwrap();
    assert_eq!(vm2.save_slots()[254], 254.0);
    assert_eq!(vm2.save_slots()[255], 999.0);
}

#[test]
fn save_data_never_leaks_into_share_poster_or_report_payloads() {
    let mbc = compile_canvas(RICH_SAVE_SRC);
    let mut live_vm = Vm::new(&mbc, &canvas_policy(), 1).unwrap();
    live_vm.step(VmEvent::Start).unwrap();
    live_vm.step(VmEvent::Tick).unwrap();
    let blob = live_vm.save_msb1(&KEY_A).unwrap();

    // 1. Share forms only include canonical source + AST structure (never MSB1 / runtime save).
    let forms = share_forms(RICH_SAVE_SRC).expect("share_forms succeeds");
    assert!(!forms.canonical.contains("MSB1"));
    assert!(!forms.canonical.as_bytes().windows(4).any(|w| w == MSB1_MAGIC));
    if let Some(struct_bytes) = &forms.structure {
        assert!(!struct_bytes.windows(4).any(|w| w == MSB1_MAGIC));
    }

    // 2. Poster VM uses a fresh VM with declared defaults — never loads saved MSB1.
    let mut poster_vm = Vm::new(&mbc, &canvas_policy(), 0x1234).unwrap();
    let poster_mdl = poster_vm.render_view(0).unwrap().mdl.to_vec();
    let live_mdl = live_vm.render_view(0).unwrap().mdl.to_vec();
    assert_ne!(poster_mdl, live_mdl, "poster must draw default save values, not live save");
    assert!(!poster_mdl.windows(4).any(|w| w == MSB1_MAGIC));

    // 3. Diagnostic report contains zero MSB1 bytes or runtime save data.
    let report = check(RICH_SAVE_SRC, None);
    let rendered = report.render(RICH_SAVE_SRC);
    assert!(!rendered.contains("MSB1"));
    assert!(!blob.is_empty());
}

#[test]
fn g20_hard_invariants_for_save_and_vm_verifier() {
    // Invariant 1: no `typing_signals` host grants `Cap::Save` or exceeds Tier::T1.
    for p in &PROFILES {
        if p.typing_signals {
            assert!(!p.caps.contains(Cap::Save), "{} must not grant save", p.id);
            assert!(p.max_tier as u8 <= Tier::T1 as u8);
        }
    }

    // Invariant 3: verifier rejects GetSvx/SetSvx without Cap::Save (E-MBC-024),
    // rejects out-of-range save span (E-MBC-015), and rejects view-reachable SetSvx (E-MBC-025).
    let base_module = |in_view: bool, base: u16, len: u16| Module {
        lang: LANG,
        cost: COST_TABLE,
        host: 1, // KeyboardCanvas
        caps: 0,
        state_slots: 0,
        save_slots: 4,
        max_stack: 2,
        max_depth: 1,
        consts: vec![],
        funcs: vec![Func { start: 0, len: 5, regs: 2, params: 0, rets: 0 }],
        entries: vec![Entry {
            kind: if in_view { EntryKind::View } else { EntryKind::Tick },
            view: 0,
            func: 0,
        }],
        code: vec![
            abx(Op::LoadI, 0, 1),
            abx(Op::LoadI, 1, 0),
            abc(Op::SetSvx, 0, 1, 0),
            ext(base, len),
            abc(Op::Ret, 0, 0, 0),
        ],
        blocks: vec![Block { start: 0, fuel: 5 }],
        ext: meowpuut_script::mbc::ExtTable::default(),
        save_meta: Some(SaveMeta {
            save_fields: 1,
            schema_hash: [1; 32],
            cart_hash: [2; 32],
            defaults: vec![0.0; 4],
            cell_kinds: vec![SaveCellKind::Num; 4],
        }),
    };

    let no_save_policy = Policy {
        host: HostId::KeyboardCanvas,
        granted: HostId::KeyboardCanvas.profile().caps.minus(meowpuut_script::host::CapSet::of(&[Cap::Save])),
    };
    assert_eq!(verify(&encode(&base_module(false, 0, 4)), &no_save_policy).unwrap_err().code(), "E-MBC-024");
    assert_eq!(verify(&encode(&base_module(false, 2, 3)), &canvas_policy()).unwrap_err().code(), "E-MBC-015");
    assert_eq!(verify(&encode(&base_module(true, 0, 4)), &canvas_policy()).unwrap_err().code(), "E-MBC-025");
    assert!(verify(&encode(&base_module(false, 0, 4)), &canvas_policy()).is_ok());

    // Save slots without an `ext_table`, or a corrupted one, are rejected (E-MBC-028).
    let missing = Module { save_meta: None, ..base_module(false, 0, 4) };
    assert_eq!(verify(&encode(&missing), &canvas_policy()).unwrap_err().code(), "E-MBC-028");
    let mut corrupt = compile_canvas(RICH_SAVE_SRC);
    let last = corrupt.len() - 1;
    corrupt[last] = 0xFF; // invalid cell domain tag
    assert_eq!(verify(&corrupt, &canvas_policy()).unwrap_err().code(), "E-MBC-028");
}
