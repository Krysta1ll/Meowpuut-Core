//! C ABI of the desk-pet core, pulse and achievements: the header's enum
//! tables against the core's names, struct layouts, the Rust-side edges and
//! the C test (`desk_abi.c`) compiled with the system `cc` against the static
//! library (skipped when no `cc` is installed).
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::ffi::CStr;
use std::mem::{offset_of, size_of};
use std::path::PathBuf;
use std::process::Command;

use meowpuut_ffi::*;

const HEADER: &str = include_str!("../include/meowpuut.h");

#[test]
fn header_enum_tables_match_the_core_names() {
    let groups = [
        (MP_DESK_GROUP_ACT, "ACT", 24),
        (MP_DESK_GROUP_BODY, "BODY", 5),
        (MP_DESK_GROUP_POSE, "POSE", 22),
        (MP_DESK_GROUP_FACE, "FACE", 7),
        (MP_DESK_GROUP_SEAT, "SEAT", 3),
        (MP_DESK_GROUP_REACT, "REACT", 10),
    ];
    for (group, tag, count) in groups {
        for value in 0..count {
            let name = mp_desk_enum_name(group, value);
            assert!(!name.is_null(), "{tag} {value}");
            let name = unsafe { CStr::from_ptr(name) }.to_str().unwrap().to_uppercase();
            let line = format!("MP_DESK_{tag}_{name} = {value}");
            assert!(HEADER.contains(&line), "header lacks `{line}`");
        }
        assert!(mp_desk_enum_name(group, count).is_null());
    }
    assert!(mp_desk_enum_name(99, 0).is_null());
}

#[test]
fn header_defines_match_the_constants() {
    for (define, value) in [
        ("MP_PULSE_BYTES", MP_PULSE_BYTES),
        ("MP_DESK_INPUT_BYTES", MP_DESK_INPUT_BYTES),
        ("MP_DESK_OUTPUT_BYTES", MP_DESK_OUTPUT_BYTES),
        ("MP_DESK_MAX_GROUNDS", MP_DESK_MAX_GROUNDS),
        ("MP_DESK_MAX_SIDES", MP_DESK_MAX_SIDES),
        ("MP_DESK_MAX_PULSES", MP_DESK_MAX_PULSES),
        ("MP_DESK_MAX_EVENTS", MP_DESK_MAX_EVENTS),
        ("MP_ACH_MAX_ALREADY", MP_ACH_MAX_ALREADY),
    ] {
        assert!(HEADER.contains(&format!("#define {define} {value}\n")), "{define}");
    }
    #[cfg(target_pointer_width = "64")]
    assert_eq!(MP_DESK_INPUT_BYTES, 160);
    for decl in [
        "int mp_pulse_origin_measure(double x, double y, double line_height, MPPulseOrigin *out);",
        "size_t mp_pulse_encode(const MPPulse *pulse, uint8_t *out, size_t capacity);",
        "int mp_pulse_decode(const uint8_t *data, size_t size, MPPulse *out);",
        "MPDesk *mp_desk_create(const MPDeskSettings *settings, uint32_t seed);",
        "void mp_desk_free(MPDesk *desk);",
        "int mp_desk_set_settings(MPDesk *desk, const MPPetsClock *clock, const MPDeskSettings *settings);",
        "int mp_desk_adopt(MPDesk *desk, const uint8_t *data, size_t size);",
        "int mp_desk_step(MPDesk *desk, const MPPetsClock *clock, const MPDeskInput *input,",
        "const char *mp_desk_enum_name(uint32_t group, uint32_t value);",
        "size_t mp_achievements_count(void);",
        "int mp_achievements_get(size_t index, MPAchievement *out, size_t info_size);",
        "size_t mp_achievements_evaluate(const MPPets *state, const MPAchievementProgress *progress,",
    ] {
        assert!(HEADER.contains(decl), "missing in the header: {decl}");
    }
}

#[test]
fn struct_layouts_have_no_surprises() {
    assert_eq!(size_of::<MPDeskCat>(), 64);
    assert_eq!(size_of::<MPDeskOutput>(), 168);
    assert_eq!(offset_of!(MPDeskOutput, wake_at_ms), 128);
    assert_eq!(offset_of!(MPDeskCat, x), 16);
    assert_eq!(offset_of!(MPDeskEvent, x), 16);
    assert_eq!(offset_of!(MPDeskPulse, caret_owner), 36);
    assert_eq!(offset_of!(MPPulse, origin_x), 24);
    assert_eq!(size_of::<MPAchievementProgress>(), 72);
}

#[test]
fn the_table_through_the_abi_matches_the_core() {
    let n = mp_achievements_count();
    assert_eq!(n, meowpuut_pets::achievements::TABLE.len());
    for i in 0..n {
        let mut a = unsafe { std::mem::zeroed::<MPAchievement>() };
        assert_eq!(unsafe { mp_achievements_get(i, &mut a, size_of::<MPAchievement>()) }, 1);
        let d = &meowpuut_pets::achievements::TABLE[i];
        let s = |p: *const std::ffi::c_char| unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_owned();
        assert_eq!(s(a.api), d.api);
        assert_eq!(s(a.zh_hant), d.zh_hant);
        assert_eq!(s(a.desc_hans), d.desc_hans);
        assert_eq!(a.flags & MP_ACH_HIDDEN != 0, d.hidden);
        assert_eq!(a.flags & MP_ACH_STEAM != 0, d.steam);
        assert_eq!(a.flags & MP_ACH_ENABLED != 0, d.enabled);
    }
}

#[test]
fn the_c_test_passes() {
    let cc = if Command::new("cc").arg("--version").output().is_ok() {
        "cc"
    } else {
        eprintln!("no C compiler; skipping");
        return;
    };
    let exe = std::env::current_exe().unwrap();
    let profile = exe.parent().unwrap().parent().unwrap().to_path_buf();
    // Make sure the static library of this profile is current.
    let mut build = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    build.args(["build", "-p", "meowpuut-ffi"]);
    if profile.file_name().is_some_and(|p| p == "release") {
        build.arg("--release");
    }
    assert!(build.status().unwrap().success());
    let lib = profile.join("libmeowpuut_ffi.a");
    assert!(lib.exists(), "{lib:?}");
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let out = profile.join("desk_abi_c_test");
    let compiled = Command::new(cc)
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-Wno-unused-function", "-o"])
        .arg(&out)
        .arg(dir.join("tests/desk_abi.c"))
        .arg(&lib)
        .args(["-lm", "-lpthread"])
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{}", String::from_utf8_lossy(&compiled.stderr));
    let run = Command::new(&out).output().unwrap();
    assert!(run.status.success(), "{}\n{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
    eprintln!("{}", String::from_utf8_lossy(&run.stderr));
}
