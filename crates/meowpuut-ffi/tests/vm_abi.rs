//! C layout lock of the Mew VM / KDL host ABI: `vm_abi.c` is compiled against
//! include/meowpuut.h with the system `cc` (skipped when none is installed),
//! `_Static_assert`s the hand-computed sizes, and prints every size and offset,
//! which must equal Rust's `size_of` / `offset_of` of the `#[repr(C)]` mirrors.
#![cfg(all(feature = "script-vm", feature = "kdl"))]

use std::collections::BTreeMap;
use std::mem::{offset_of, size_of};
use std::path::PathBuf;
use std::process::Command;

use meowpuut_ffi::kdl::MKDLayoutState;
use meowpuut_ffi::vm::*;

macro_rules! layout {
    ($map:ident, $t:ident { $($f:ident),* $(,)? }) => {
        $map.insert(stringify!($t).to_string(), size_of::<$t>());
        $($map.insert(format!("{}.{}", stringify!($t), stringify!($f)), offset_of!($t, $f));)*
    };
}

fn rust_layout() -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    layout!(m, MPLVmEnv {
        scheme, box_w, rate, clock_hour, date_year, date_day_of_year, date_weekday, kit_font, battery_level,
        session_state, session_step, session_minutes, session_started_at, session_ends_at, kit_rgba, kit_radius,
        kit_stroke, sync_pads, sync_gestures, reserved, pads, touches, gestures, gravity_q, motion_on, motion_reserved,
        touch4, delta4, force_q, has_force, tail_reserved,
    });
    layout!(m, MPLVmStepOut { status, haptic_count, fuel_used, sfx, haptic, wake_at_tick });
    layout!(m, MPLVmEvent { kind, phase, touch_id, pad_index, x, y });
    layout!(m, MPLVmTouchGestures { delta_y, pinch, rotate, swipe });
    layout!(m, MPLVmPadState { held_ticks });
    layout!(m, MPLVmTouchState { x, y });
    layout!(m, MPLVmCart { pad_layout, rate, pads_outline, needs });
    layout!(m, MPLVmLimits { fuel_view, glyphs, features });
    layout!(m, MPLVmHapticSeg { dur_s, sharp, kind });
    layout!(m, MPLVmSynthPatch { freq, sustain, cutoff, vibrato_rate });
    layout!(m, MPLVmSynthPatch2 { q, noise_decay });
    layout!(m, MPLVmMixVoice { id, pcm, len, gain });
    // Fields are private; the C side asserts its offsets, the size is compared here.
    m.insert("MKDLayoutState".into(), size_of::<MKDLayoutState>());
    m
}

#[test]
fn c_header_layouts_match_rust() {
    if Command::new("cc").arg("--version").output().is_err() {
        eprintln!("no C compiler; skipping");
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let out = exe.parent().unwrap().join("vm_abi_c_test");
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/vm_abi.c");
    let compiled = Command::new("cc")
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-o"])
        .arg(&out)
        .arg(&src)
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{}", String::from_utf8_lossy(&compiled.stderr));
    let run = Command::new(&out).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let c: BTreeMap<String, usize> = String::from_utf8(run.stdout)
        .unwrap()
        .lines()
        .map(|l| {
            let (k, v) = l.split_once(' ').unwrap();
            (k.to_string(), v.parse().unwrap())
        })
        .collect();
    assert_eq!(c, rust_layout());
}

#[test]
fn header_defines_match_the_rust_constants() {
    const HEADER: &str = include_str!("../include/meowpuut.h");
    for (define, value) in [
        ("MPL_VM_MSB1_MAX_BYTES", MPL_VM_MSB1_MAX_BYTES),
        ("MPL_VM_MBC_MAX_BYTES", MPL_VM_MBC_MAX_BYTES),
        ("MPL_VM_ROUTER_MAX_EVENTS", MPL_VM_ROUTER_MAX_EVENTS),
        ("MPL_VM_ENV_SIZE_V1", MPL_VM_ENV_SIZE_V1),
        ("MPL_VM_HAPTIC_MAX_SEGS", MPL_VM_HAPTIC_MAX_SEGS),
        ("MPL_VM_MIXER_VOICES", MPL_VM_MIXER_VOICES),
        ("MPL_CART_NEEDS_MOTION", usize::from(MPL_CART_NEEDS_MOTION)),
        ("MPL_CART_HAS_SAVE", usize::from(MPL_CART_HAS_SAVE)),
        ("MKD_MDL_VERSION_MAX", usize::from(meowpuut_script::drawlist::VERSION_V4)),
    ] {
        assert!(HEADER.contains(&format!("#define {define} {value}u")), "{define} = {value}");
    }
}
