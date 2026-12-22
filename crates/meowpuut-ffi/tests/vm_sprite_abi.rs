//! Program sprites (abi item 11): the compiler's `ext_table` sprite table, the verifier's bounds,
//! `mpl_vm_sprite` under two kits set through `mpl_vm_set_env`, and modules written before the table.
#![cfg(feature = "script-vm")]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::mem::size_of;
use std::ptr;

use meowpuut_ffi::vm::*;
use meowpuut_script::host::{HostId, KIT_TOKENS};
use meowpuut_script::mbc::ext::{ExtTable, SpriteInk};
use meowpuut_script::mbc::format::{decode, encode, Module};
use meowpuut_script::mbc::Policy;
use meowpuut_script::{compile_mbc_cart, ParamOverrides};

const SRC: &str = "@meow 8.0 for keyboard.canvas
sprite a 3x3 [kit.accent, kit.border] {
  1.2
  21.
  ..1
}
sprite b 1x1 [kit.ink] {
  1
}
view {
  draw.sprite(a, 20, 20, {scale: 2})
  draw.sprite(b, 40, 20)
}
";

/// The compiler's `MBC1` bytes, decoded so a test can bend one field and re-encode.
fn compiled(src: &str) -> Module {
    let policy = Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps };
    let mbc = compile_mbc_cart(src, &policy, &ParamOverrides::default()).unwrap_or_else(|r| panic!("{}", r.render(src))).value.0;
    let module = decode(&mbc).expect("compiler output decodes");
    assert_eq!(encode(&module), mbc, "decode/encode round trip");
    module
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

fn kit_index(name: &str) -> usize {
    KIT_TOKENS.iter().position(|t| t.name == name).expect("kit token")
}

fn env(kit_rgba: [u32; 14]) -> MPLVmEnv {
    MPLVmEnv {
        struct_size: size_of::<MPLVmEnv>() as u32,
        scheme: 0,
        reduce_motion: 0,
        low_power: 0,
        locale: 0,
        box_w: 320.0,
        box_h: 160.0,
        rate: 30.0,
        clock_hour: 12,
        clock_minute: 0,
        date_month: 12,
        date_day: 4,
        date_year: 2026,
        date_day_of_year: 338,
        date_weekday: 5,
        battery_charging: 0,
        pad_layout: 0,
        kit_font: 0,
        battery_level: 1.0,
        session_state: 0,
        session_kind: 0,
        session_step: 0,
        session_steps: 1,
        session_minutes: 25,
        session_started_at: 0.0,
        session_ends_at: 0.0,
        kit_rgba,
        kit_radius: 8.0,
        kit_stroke: 1.0,
        sync_pads: 0,
        sync_touches: 0,
        sync_gestures: 0,
        reserved: [0; 5],
        pads: [MPLVmPadState::default(); 26],
        touches: [MPLVmTouchState::default(); 4],
        gestures: MPLVmTouchGestures { delta_x: [0.0; 4], delta_y: [0.0; 4], pinch: 0.0, rotate: 0.0, swipe: 0, reserved: [0; 7] },
        gravity_q: [0; 3],
        motion_on: 0,
        motion_reserved: [0; 4],
        touch4: MPLVmTouchState::default(),
        delta4: [0.0; 2],
        force_q: [0; 5],
        has_force: 0,
        tail_reserved: [0; 2],
    }
}

fn sprite(vm: *const MPLVm, idx: u32, cap: usize) -> (i32, u16, u16, Vec<u8>) {
    let mut out = vec![0u8; cap];
    let (mut w, mut h) = (0xEEEE, 0xEEEE);
    let rc = unsafe { mpl_vm_sprite(vm, idx, out.as_mut_ptr(), cap, &mut w, &mut h) };
    (rc, w, h, out)
}

/// Source → compiler (table) → `MBC1` bytes → `mpl_vm_create` (decode + verify) → `mpl_vm_sprite`,
/// under two kits: the pixels follow the kit `mpl_vm_set_env` gave, the size and indices do not.
#[test]
fn sprite_table_round_trips_to_mpl_vm_sprite_under_two_kits() {
    let module = compiled(SRC);
    assert_eq!(module.ext.sprites.len(), 2);
    let vm = create(&encode(&module)).expect("verified");
    let (accent, border, ink) = (kit_index("accent"), kit_index("border"), kit_index("ink"));
    for (a, bo, i) in [(0x1122_33FF, 0xAABB_CC80, 0x0102_0304), (0xF00D_BEEF, 0x0000_00FF, 0xFFFF_FFFF)] {
        let mut kit = [0x5555_55FF; 14];
        (kit[accent], kit[border], kit[ink]) = (a, bo, i);
        assert_eq!(unsafe { mpl_vm_set_env(vm, &env(kit)) }, MPL_VM_OK);
        let (a, bo, t) = (u32::to_be_bytes(a), u32::to_be_bytes(bo), [0u8; 4]);
        let want: Vec<u8> = [a, t, bo, bo, a, t, t, t, a].concat();
        assert_eq!(sprite(vm, 0, 36), (MPL_VM_OK, 3, 3, want), "straight alpha, '.' = 0,0,0,0");
        assert_eq!(sprite(vm, 1, 4), (MPL_VM_OK, 1, 1, i.to_be_bytes().to_vec()));
    }
    let (rc, w, h, _) = sprite(vm, 0, 35);
    assert_eq!((rc, w, h), (MPL_VM_E_BUFFER, 3, 3), "the size is the need on E_BUFFER");
    let (rc, w, h, _) = sprite(vm, 2, 1024);
    assert_eq!((rc, w, h), (MPL_VM_E_ARG, 0, 0), "past the table");
    unsafe { mpl_vm_destroy(vm) };
}

/// The verifier refuses a table outside `L§9.4`: a side over 32, a non-colour kit index, 33 sprites.
#[test]
fn verifier_rejects_a_malformed_sprite_table() {
    let base = compiled(SRC);
    let mut wide = base.clone();
    let s = &mut wide.ext.sprites[0];
    (s.w, s.h, s.pixels) = (33, 1, vec![1; 33]);
    let mut kit_index = base.clone();
    kit_index.ext.sprites[1].palette[0] = SpriteInk::Kit(14); // `kit.radius`, not a colour
    let mut too_many = base.clone();
    too_many.ext.sprites = vec![base.ext.sprites[1].clone(); 33];
    for (what, m) in [("w = 33", wide), ("palette index 14", kit_index), ("33 sprites", too_many)] {
        assert_eq!(create(&encode(&m)).err(), Some(MPL_VM_E_VERIFY), "{what}");
    }
}

/// `MBC1` written before the sprite table: header byte 6 was a zero pad, so a module with an
/// `ext_table` (here a `haptic.pattern` record) and one without any both load with 0 sprites.
#[test]
fn mbc1_without_a_sprite_table_loads_with_zero_sprites() {
    let with_ext = compiled(
        "@meow 8.0 for keyboard.canvas
cart { needs: haptic pads }
let thump = [{at: 0, kind: \"tap\", strength: 1, sharp: 0.3, dur: 0}]
on press(p) {
  haptic.pattern(thump)
}
view {
  draw.clear(#000000)
}
",
    );
    assert!(with_ext.ext.sprites.is_empty() && !with_ext.ext.fx_table.is_empty());
    let bytes = encode(&with_ext);
    let ext_at = encode(&Module { ext: ExtTable::default(), save_meta: None, ..with_ext.clone() }).len();
    assert_eq!(bytes[ext_at + 6..ext_at + 8], [0, 0], "the pre-sprite pad bytes");
    let without_ext = compiled("@meow 8.0 for keyboard.canvas\nview {\n  draw.clear(#000000)\n}\n");
    assert!(without_ext.ext.is_empty());
    for mbc in [bytes, encode(&without_ext)] {
        let vm = create(&mbc).expect("old MBC1 loads");
        let (rc, w, h, _) = sprite(vm, 0, 1024);
        assert_eq!((rc, w, h), (MPL_VM_E_ARG, 0, 0));
        unsafe { mpl_vm_destroy(vm) };
    }
}
