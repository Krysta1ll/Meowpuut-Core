//! C ABI of the activity ledger, tracker and presence builder: the header's
//! defines and declarations against the constants, struct layouts, a round
//! trip through the ABI from Rust, and the C test (`activity_abi.c`) compiled
//! with the system `cc` against the static library (skipped without `cc`).
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::ffi::{c_char, CStr};
use std::mem::{offset_of, size_of};
use std::path::PathBuf;
use std::process::Command;
use std::ptr::{null, null_mut};

use meowpuut_activity::Category;
use meowpuut_ffi::*;

const HEADER: &str = include_str!("../include/meowpuut.h");

#[test]
fn header_defines_and_enums_match_the_constants() {
    for (define, value) in [
        ("MP_ACTIVITY_STATE_BYTES", MP_ACTIVITY_STATE_BYTES),
        ("MP_ACTIVITY_DELTA_BYTES", MP_ACTIVITY_DELTA_BYTES),
        ("MP_ACTIVITY_DAYS", MP_ACTIVITY_DAYS),
        ("MP_ACTIVITY_CATEGORIES", MP_ACTIVITY_CATEGORIES),
        ("MP_ACTIVITY_MAX_RULES", MP_ACTIVITY_MAX_RULES),
        ("MP_ACTIVITY_TEXT_BYTES", MP_ACTIVITY_TEXT_BYTES),
        ("MP_ACTIVITY_KEY_BYTES", MP_ACTIVITY_KEY_BYTES),
        ("MP_ACTIVITY_INPUT_BYTES", MP_ACTIVITY_INPUT_BYTES),
        ("MP_ACTIVITY_STEP_OUT_BYTES", MP_ACTIVITY_STEP_OUT_BYTES),
        ("MP_ACTIVITY_CURRENT_BYTES", MP_ACTIVITY_CURRENT_BYTES),
        ("MP_ACTIVITY_PRESENCE_BYTES", MP_ACTIVITY_PRESENCE_BYTES),
    ] {
        assert!(HEADER.contains(&format!("#define {define} {value}\n")), "{define}");
    }
    for c in Category::ALL {
        let code = unsafe { CStr::from_ptr(mp_activity_category_code(c as u32)) }.to_str().unwrap();
        assert_eq!(code, c.code());
        let line = format!("MP_ACTIVITY_CAT_{} = {}", code.to_uppercase(), c as u32);
        assert!(HEADER.contains(&line), "header lacks `{line}`");
    }
    assert!(mp_activity_category_code(10).is_null());
    for (name, value) in [
        ("MP_ACTIVITY_HIDDEN", MP_ACTIVITY_HIDDEN as i64),
        ("MP_ACTIVITY_NO_CATEGORY", MP_ACTIVITY_NO_CATEGORY as i64),
        ("MP_ACTIVITY_OK", MP_ACTIVITY_OK as i64),
        ("MP_ACTIVITY_FRESH", MP_ACTIVITY_FRESH as i64),
        ("MP_ACTIVITY_CORRUPT", MP_ACTIVITY_CORRUPT as i64),
        ("MP_ACTIVITY_UNKNOWN_VERSION", MP_ACTIVITY_UNKNOWN_VERSION as i64),
        ("MP_ACTIVITY_E_NULL", MP_ACTIVITY_E_NULL as i64),
        ("MP_ACTIVITY_E_SIZE", MP_ACTIVITY_E_SIZE as i64),
        ("MP_ACTIVITY_E_ARG", MP_ACTIVITY_E_ARG as i64),
        ("MP_ACTIVITY_E_PANIC", MP_ACTIVITY_E_PANIC as i64),
        ("MP_ACTIVITY_RECORDING", MP_ACTIVITY_RECORDING as i64),
        ("MP_ACTIVITY_FULLSCREEN", MP_ACTIVITY_FULLSCREEN as i64),
        ("MP_ACTIVITY_PAUSED", MP_ACTIVITY_PAUSED as i64),
        ("MP_ACTIVITY_NOW_OFF", MP_ACTIVITY_NOW_OFF as i64),
        ("MP_ACTIVITY_NOW_PAUSED", MP_ACTIVITY_NOW_PAUSED as i64),
        ("MP_ACTIVITY_NOW_IDLE", MP_ACTIVITY_NOW_IDLE as i64),
        ("MP_ACTIVITY_NOW_HIDDEN", MP_ACTIVITY_NOW_HIDDEN as i64),
        ("MP_ACTIVITY_NOW_ACTIVE", MP_ACTIVITY_NOW_ACTIVE as i64),
        ("MP_ACTIVITY_SHARE", MP_ACTIVITY_SHARE as i64),
        ("MP_ACTIVITY_SHOW_APP", MP_ACTIVITY_SHOW_APP as i64),
        ("MP_ACTIVITY_SHOW_TRACK", MP_ACTIVITY_SHOW_TRACK as i64),
        ("MP_ACTIVITY_UNTIL_TURNED_OFF", MP_ACTIVITY_UNTIL_TURNED_OFF as i64),
        ("MP_ACTIVITY_UNTIL_MONO", MP_ACTIVITY_UNTIL_MONO as i64),
        ("MP_ACTIVITY_UNTIL_DAY", MP_ACTIVITY_UNTIL_DAY as i64),
        ("MP_ACTIVITY_PRESENCE_CLEAR", MP_ACTIVITY_PRESENCE_CLEAR as i64),
        ("MP_ACTIVITY_PRESENCE_SET", MP_ACTIVITY_PRESENCE_SET as i64),
    ] {
        assert!(HEADER.contains(&format!("{name} = {value}")), "{name} = {value}");
    }
    for decl in [
        "typedef struct MPActivity MPActivity;",
        "MPActivity *mp_activity_from_bytes(const uint8_t *data, size_t size, int *status);",
        "void mp_activity_free(MPActivity *activity);",
        "size_t mp_activity_to_bytes(const MPActivity *activity, uint8_t *out, size_t capacity);",
        "size_t mp_activity_take_delta(MPActivity *activity, uint8_t *out, size_t capacity);",
        "int mp_activity_apply_delta(MPActivity *activity, const uint8_t *data, size_t size);",
        "int mp_activity_merge(MPActivity *activity, const uint8_t *data, size_t size);",
        "void mp_activity_clear(MPActivity *activity);",
        "int mp_activity_set_keep_days(MPActivity *activity, uint32_t days, uint32_t today);",
        "uint32_t mp_activity_keep_days(const MPActivity *activity);",
        "size_t mp_activity_days(const MPActivity *activity, MPActivityDay *out, size_t capacity);",
        "int mp_activity_set_rules(MPActivity *activity, const MPActivityRule *rules, size_t count);",
        "int mp_activity_classify(const char *id, const MPActivityRule *rules, size_t count);",
        "const char *mp_activity_category_code(uint32_t category);",
        "int mp_activity_step(MPActivity *activity, const MPActivityInput *input,",
        "int mp_activity_current(const MPActivity *activity, MPActivityCurrent *out, size_t out_size);",
        "int mp_activity_presence(const MPActivityCurrent *current, const MPActivityShare *share,",
    ] {
        assert!(HEADER.contains(decl), "missing in the header: {decl}");
    }
    // The section sits before the optional skin block.
    let (activity, skin) = (HEADER.find("mp_activity_from_bytes").unwrap(), HEADER.find("#ifdef MEOWPUUT_SKIN").unwrap());
    assert!(activity < skin);
}

#[test]
fn struct_layouts_have_no_surprises() {
    assert_eq!(size_of::<MPActivityStepOut>(), 16);
    assert_eq!(size_of::<MPActivityCurrent>(), 272);
    assert_eq!(offset_of!(MPActivityCurrent, app), 16);
    assert_eq!(size_of::<MPActivityPresence>(), 1096);
    assert_eq!(offset_of!(MPActivityPresence, keys), 8);
    assert_eq!(offset_of!(MPActivityPresence, values), 72);
    assert_eq!(size_of::<MPActivityDay>(), 36);
    assert_eq!(offset_of!(MPActivityDay, minutes), 4);
    assert_eq!(offset_of!(MPActivityDay, parts), 24);
    #[cfg(target_pointer_width = "64")]
    {
        assert_eq!(size_of::<MPActivityInput>(), 48);
        assert_eq!(offset_of!(MPActivityInput, clock), 8);
        assert_eq!(offset_of!(MPActivityInput, app_id), 24);
        assert_eq!(offset_of!(MPActivityInput, idle_seconds), 40);
        assert_eq!(size_of::<MPActivityRule>(), 16);
        assert_eq!(size_of::<MPActivityShare>(), 24);
        assert_eq!(offset_of!(MPActivityShare, track), 16);
    }
}

fn input(ms: u64, id: &CStr, name: Option<&CStr>, idle: u32, flags: u32) -> MPActivityInput {
    MPActivityInput {
        struct_size: size_of::<MPActivityInput>(),
        clock: MPPetsClock { mono_ms: ms, day: 20_416, minute: 600 + (ms / 60_000) as u32 },
        app_id: id.as_ptr(),
        app_name: name.map_or(null(), CStr::as_ptr),
        idle_seconds: idle,
        flags,
    }
}

fn text(buf: &[u8]) -> &str {
    CStr::from_bytes_until_nul(buf).unwrap().to_str().unwrap()
}

#[test]
fn round_trip_through_the_abi() {
    unsafe {
        let mut status = 99;
        let a = mp_activity_from_bytes(null(), 0, &mut status);
        assert_eq!(status, MP_ACTIVITY_FRESH);
        let rules = [MPActivityRule { id: c"com.example.Diary".as_ptr(), target: MP_ACTIVITY_HIDDEN, reserved: 0 }];
        assert_eq!(mp_activity_set_rules(a, rules.as_ptr(), 1), MP_ACTIVITY_OK);
        let mut out = MPActivityStepOut::default();
        // Thirty minutes in VS Code, one step a minute.
        let mut total = 0;
        for m in 0..=30u64 {
            let i = input(m * 60_000, c"com.microsoft.VSCode", Some(c"Visual Studio Code"), 0, MP_ACTIVITY_RECORDING);
            assert_eq!(mp_activity_step(a, &i, &mut out, size_of::<MPActivityStepOut>()), MP_ACTIVITY_OK);
            total += out.minutes;
        }
        assert_eq!(total, 30);
        assert_eq!((out.state, out.category, out.wake_after_ms), (MP_ACTIVITY_NOW_ACTIVE, MP_ACTIVITY_CAT_CODE, 60_000));
        let mut cur = MPActivityCurrent::default();
        assert_eq!(mp_activity_current(a, &mut cur, size_of::<MPActivityCurrent>()), MP_ACTIVITY_OK);
        assert_eq!((cur.state, cur.category, text(&cur.app)), (MP_ACTIVITY_NOW_ACTIVE, MP_ACTIVITY_CAT_CODE, "Visual Studio Code"));

        // The hidden app counts nothing and is never named.
        let i = input(31 * 60_000, c"COM.EXAMPLE.DIARY", Some(c"Diary"), 0, MP_ACTIVITY_RECORDING);
        assert_eq!(mp_activity_step(a, &i, &mut out, size_of::<MPActivityStepOut>()), MP_ACTIVITY_OK);
        assert_eq!(out.minutes, 1, "the minute before the switch is VS Code's");
        let i = input(40 * 60_000, c"COM.EXAMPLE.DIARY", Some(c"Diary"), 0, MP_ACTIVITY_RECORDING);
        assert_eq!(mp_activity_step(a, &i, &mut out, size_of::<MPActivityStepOut>()), MP_ACTIVITY_OK);
        assert_eq!((out.state, out.category, out.minutes, out.wake_after_ms), (MP_ACTIVITY_NOW_HIDDEN, MP_ACTIVITY_NO_CATEGORY, 0, 0));
        assert_eq!(mp_activity_current(a, &mut cur, size_of::<MPActivityCurrent>()), MP_ACTIVITY_OK);
        assert_eq!(text(&cur.app), "");

        // The ledger round-trips and holds no names.
        let mut bytes = vec![0u8; mp_activity_to_bytes(a, null_mut(), 0)];
        assert_eq!(bytes.len(), MP_ACTIVITY_STATE_BYTES);
        assert_eq!(mp_activity_to_bytes(a, bytes.as_mut_ptr(), bytes.len()), MP_ACTIVITY_STATE_BYTES);
        for needle in [&b"VSCode"[..], b"vscode", b"Visual", b"Diary", b"diary", b"microsoft"] {
            assert!(!bytes.windows(needle.len()).any(|w| w == needle));
        }
        let b = mp_activity_from_bytes(bytes.as_ptr(), bytes.len(), &mut status);
        assert_eq!(status, MP_ACTIVITY_OK);
        let mut days = [MPActivityDay::default(); 4];
        assert_eq!(mp_activity_days(b, days.as_mut_ptr(), days.len()), 1);
        assert_eq!((days[0].day, days[0].minutes[1]), (20_416, 31));
        assert_eq!(days[0].parts[1], 2, "the day part (08:00-16:59)");

        // A delta from `a` adds to a third copy; merging is idempotent.
        let mut delta = [0u8; MP_ACTIVITY_DELTA_BYTES];
        assert_eq!(mp_activity_take_delta(a, delta.as_mut_ptr(), delta.len()), MP_ACTIVITY_DELTA_BYTES);
        let c = mp_activity_from_bytes(null(), 0, null_mut());
        assert_eq!(mp_activity_apply_delta(c, delta.as_ptr(), delta.len()), 1);
        assert_eq!(mp_activity_apply_delta(c, delta.as_ptr(), delta.len()), 1);
        assert_eq!(mp_activity_days(c, days.as_mut_ptr(), 1), 1);
        assert_eq!(days[0].minutes[1], 62, "deltas add");
        assert_eq!(mp_activity_merge(b, bytes.as_ptr(), bytes.len()), 1);
        assert_eq!(mp_activity_days(b, days.as_mut_ptr(), 1), 1);
        assert_eq!(days[0].minutes[1], 31, "merge is idempotent");
        assert_eq!(mp_activity_apply_delta(c, bytes.as_ptr(), bytes.len()), 0, "a state is not a delta");
        assert_eq!(mp_activity_merge(c, delta.as_ptr(), delta.len()), 0, "a delta is not a state");

        // Damaged and other-version data load fresh.
        let mut bad = bytes.clone();
        bad[100] ^= 1;
        mp_activity_free(mp_activity_from_bytes(bad.as_ptr(), bad.len(), &mut status));
        assert_eq!(status, MP_ACTIVITY_CORRUPT);
        bad = bytes.clone();
        bad[2] = 9;
        mp_activity_free(mp_activity_from_bytes(bad.as_ptr(), bad.len(), &mut status));
        assert_eq!(status, MP_ACTIVITY_UNKNOWN_VERSION);

        // Keep 90 days and clear.
        assert_eq!(mp_activity_set_keep_days(b, 90, 20_600), MP_ACTIVITY_OK);
        assert_eq!(mp_activity_keep_days(b), 90);
        assert_eq!(mp_activity_days(b, null_mut(), 0), 0, "20,416 is more than 90 days before 20,600");
        assert_eq!(mp_activity_set_keep_days(b, 401, 20_600), MP_ACTIVITY_E_ARG);
        assert_eq!(mp_activity_set_keep_days(b, 70_000, 20_600), MP_ACTIVITY_E_ARG);
        mp_activity_clear(a);
        assert_eq!(mp_activity_days(a, null_mut(), 0), 0);
        let mut empty = [1u8; MP_ACTIVITY_DELTA_BYTES];
        mp_activity_take_delta(a, empty.as_mut_ptr(), empty.len());
        assert_eq!(mp_activity_apply_delta(c, empty.as_ptr(), empty.len()), 1);

        for h in [a, b, c] {
            mp_activity_free(h);
        }
    }
}

#[test]
fn presence_through_the_abi() {
    unsafe {
        let mut cur = MPActivityCurrent { state: MP_ACTIVITY_NOW_ACTIVE, category: MP_ACTIVITY_CAT_CODE, ..MPActivityCurrent::default() };
        cur.app[..7].copy_from_slice(b"VS Code");
        let clock = MPPetsClock { mono_ms: 5_000, day: 20_416, minute: 600 };
        let share = MPActivityShare {
            flags: MP_ACTIVITY_SHARE | MP_ACTIVITY_SHOW_APP | MP_ACTIVITY_SHOW_TRACK,
            until: MP_ACTIVITY_UNTIL_MONO,
            until_value: 3_600_000,
            track: c"Lemon\u{202E}".as_ptr(),
        };
        let mut p = MPActivityPresence::default();
        assert_eq!(mp_activity_presence(&cur, &share, &clock, &mut p, size_of::<MPActivityPresence>()), MP_ACTIVITY_OK);
        assert_eq!((p.action, p.pair_count), (MP_ACTIVITY_PRESENCE_SET, 4));
        let pairs: Vec<(&str, &str)> = (0..4).map(|n| (text(&p.keys[n]), text(&p.values[n]))).collect();
        assert_eq!(pairs, [("steam_display", "#Status_code_app_track"), ("kind", "code"), ("app", "VS Code"), ("track", "Lemon")]);

        // Switch off the app: its key is set to "" (deleted).
        let s = MPActivityShare { flags: MP_ACTIVITY_SHARE, ..share };
        assert_eq!(mp_activity_presence(&cur, &s, &clock, &mut p, size_of::<MPActivityPresence>()), MP_ACTIVITY_OK);
        assert_eq!((text(&p.values[0]), text(&p.values[2]), text(&p.values[3])), ("#Status_code", "", ""));
        // Full screen: focus.
        let full = MPActivityCurrent { flags: MP_ACTIVITY_FULLSCREEN, ..cur };
        assert_eq!(mp_activity_presence(&full, &share, &clock, &mut p, size_of::<MPActivityPresence>()), MP_ACTIVITY_OK);
        assert_eq!((text(&p.values[0]), text(&p.values[1]), text(&p.values[2])), ("#Status_focus", "focus", ""));
        // Past the hour: clear.
        let late = MPPetsClock { mono_ms: 3_600_000, ..clock };
        assert_eq!(mp_activity_presence(&cur, &share, &late, &mut p, size_of::<MPActivityPresence>()), MP_ACTIVITY_OK);
        assert_eq!((p.action, p.pair_count, p.keys[0][0]), (MP_ACTIVITY_PRESENCE_CLEAR, 0, 0));

        // Errors leave *out alone.
        let mut untouched = MPActivityPresence { action: 77, ..MPActivityPresence::default() };
        let n = size_of::<MPActivityPresence>();
        assert_eq!(mp_activity_presence(null(), &share, &clock, &mut untouched, n), MP_ACTIVITY_E_NULL);
        assert_eq!(mp_activity_presence(&cur, &share, &clock, &mut untouched, n - 1), MP_ACTIVITY_E_SIZE);
        let bad_state = MPActivityCurrent { state: 9, ..cur };
        assert_eq!(mp_activity_presence(&bad_state, &share, &clock, &mut untouched, n), MP_ACTIVITY_E_ARG);
        let bad_cat = MPActivityCurrent { category: 10, ..cur };
        assert_eq!(mp_activity_presence(&bad_cat, &share, &clock, &mut untouched, n), MP_ACTIVITY_E_ARG);
        let no_nul = MPActivityCurrent { app: [b'a'; MP_ACTIVITY_TEXT_BYTES], ..cur };
        assert_eq!(mp_activity_presence(&no_nul, &share, &clock, &mut untouched, n), MP_ACTIVITY_E_ARG);
        let bad_until = MPActivityShare { until: 7, ..share };
        assert_eq!(mp_activity_presence(&cur, &bad_until, &clock, &mut untouched, n), MP_ACTIVITY_E_ARG);
        let bad_utf8 = [0xFFu8, 0xFE, 0];
        let bad_track = MPActivityShare { track: bad_utf8.as_ptr().cast::<c_char>(), ..share };
        assert_eq!(mp_activity_presence(&cur, &bad_track, &clock, &mut untouched, n), MP_ACTIVITY_E_ARG);
        assert_eq!(untouched.action, 77);
    }
}

#[test]
fn classify_and_edges() {
    unsafe {
        assert_eq!(mp_activity_classify(c"Code.exe".as_ptr(), null(), 0), MP_ACTIVITY_CAT_CODE as i32);
        assert_eq!(mp_activity_classify(c"cloudmusic.exe".as_ptr(), null(), 0), MP_ACTIVITY_CAT_MEDIA as i32);
        assert_eq!(mp_activity_classify(c"unknown.exe".as_ptr(), null(), 0), MP_ACTIVITY_CAT_OTHER as i32);
        assert_eq!(mp_activity_classify(null(), null(), 0), MP_ACTIVITY_CAT_OTHER as i32);
        let rules = [
            MPActivityRule { id: c"code.EXE".as_ptr(), target: MP_ACTIVITY_CAT_LEARN, reserved: 0 },
            MPActivityRule { id: c"chrome.exe".as_ptr(), target: MP_ACTIVITY_HIDDEN, reserved: 0 },
        ];
        assert_eq!(mp_activity_classify(c"Code.exe".as_ptr(), rules.as_ptr(), 2), MP_ACTIVITY_CAT_LEARN as i32);
        assert_eq!(mp_activity_classify(c"chrome.exe".as_ptr(), rules.as_ptr(), 2), MP_ACTIVITY_HIDDEN as i32);
        assert_eq!(mp_activity_classify(c"x".as_ptr(), null(), 1), MP_ACTIVITY_E_ARG);
        assert_eq!(mp_activity_classify(c"x".as_ptr(), rules.as_ptr(), MP_ACTIVITY_MAX_RULES + 1), MP_ACTIVITY_E_ARG);
        let bad = [MPActivityRule { id: c"x".as_ptr(), target: 10, reserved: 0 }];
        assert_eq!(mp_activity_classify(c"x".as_ptr(), bad.as_ptr(), 1), MP_ACTIVITY_E_ARG);
        let null_id = [MPActivityRule { id: null(), target: 1, reserved: 0 }];
        assert_eq!(mp_activity_classify(c"x".as_ptr(), null_id.as_ptr(), 1), MP_ACTIVITY_E_ARG);

        // NULL everywhere is tolerated.
        mp_activity_free(null_mut());
        mp_activity_clear(null_mut());
        assert_eq!(mp_activity_to_bytes(null(), null_mut(), 0), 0);
        assert_eq!(mp_activity_take_delta(null_mut(), null_mut(), 0), 0);
        assert_eq!(mp_activity_apply_delta(null_mut(), null(), 0), 0);
        assert_eq!(mp_activity_merge(null_mut(), null(), 0), 0);
        assert_eq!(mp_activity_days(null(), null_mut(), 0), 0);
        assert_eq!(mp_activity_keep_days(null()), 0);
        assert_eq!(mp_activity_set_keep_days(null_mut(), 0, 1), MP_ACTIVITY_E_NULL);
        assert_eq!(mp_activity_set_rules(null_mut(), null(), 0), MP_ACTIVITY_E_NULL);
        let a = mp_activity_from_bytes(null(), 0, null_mut());
        let mut out = MPActivityStepOut { state: 7, ..MPActivityStepOut::default() };
        let i = input(0, c"code.exe", None, 0, MP_ACTIVITY_RECORDING);
        let n = size_of::<MPActivityStepOut>();
        assert_eq!(mp_activity_step(null_mut(), &i, &mut out, n), MP_ACTIVITY_E_NULL);
        assert_eq!(mp_activity_step(a, null(), &mut out, n), MP_ACTIVITY_E_NULL);
        assert_eq!(mp_activity_step(a, &i, null_mut(), n), MP_ACTIVITY_E_NULL);
        assert_eq!(mp_activity_step(a, &i, &mut out, n - 1), MP_ACTIVITY_E_SIZE);
        let small = MPActivityInput { struct_size: 8, ..i };
        assert_eq!(mp_activity_step(a, &small, &mut out, n), MP_ACTIVITY_E_SIZE);
        let bad_utf8 = [0xC3u8, 0x28, 0];
        let bad = MPActivityInput { app_id: bad_utf8.as_ptr().cast::<c_char>(), ..i };
        assert_eq!(mp_activity_step(a, &bad, &mut out, n), MP_ACTIVITY_E_ARG);
        assert_eq!(out.state, 7, "*out untouched on error");
        let none = MPActivityInput { app_id: null(), ..i };
        assert_eq!(mp_activity_step(a, &none, &mut out, n), MP_ACTIVITY_OK);
        assert_eq!(out.state, MP_ACTIVITY_NOW_IDLE);
        let off = MPActivityInput { flags: 0, ..i };
        assert_eq!(mp_activity_step(a, &off, &mut out, n), MP_ACTIVITY_OK);
        assert_eq!(out.state, MP_ACTIVITY_NOW_OFF);
        let mut cur = MPActivityCurrent::default();
        assert_eq!(mp_activity_current(null(), &mut cur, size_of::<MPActivityCurrent>()), MP_ACTIVITY_E_NULL);
        assert_eq!(mp_activity_current(a, &mut cur, 10), MP_ACTIVITY_E_SIZE);
        assert_eq!(mp_activity_set_rules(a, null(), 3), MP_ACTIVITY_E_ARG);
        mp_activity_free(a);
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
    let out = profile.join("activity_abi_c_test");
    let compiled = Command::new(cc)
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-Wno-unused-function", "-o"])
        .arg(&out)
        .arg(dir.join("tests/activity_abi.c"))
        .arg(&lib)
        .args(["-lm", "-lpthread"])
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{}", String::from_utf8_lossy(&compiled.stderr));
    let run = Command::new(&out).output().unwrap();
    assert!(run.status.success(), "{}\n{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
}
