//! Mew plan v2.1, C2: the built-in skins precompiled to `THM1`, one per (skin, 候選配色), draw the very bytes the
//! `.meow` path draws. The precompiled files are rewritten with `MEW_WRITE_THM=1`; without it a stale one fails.

use meowpuut_kdl::builder::{build_keyboard, build_keyboard_thm, builtin_thm, built_clock_hz, compile_builtin_thm, LayoutState, ThemeSource};
use meowpuut_kdl::builtins::BUILTINS;
use meowpuut_kdl::profile::{capture, composing_bar, idle_bar, layout_from_capture};
use meowpuut_kdl::thm;

/// 字景's worlds are one store per process and shape the list a build draws (the journey it has walked): the tests of this
/// file take turns and start from an empty store, as a keyboard that has just appeared does.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn fresh() -> std::sync::MutexGuard<'static, ()> {
    let turn = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    meowpuut_kdl::builder::release_bakes();
    turn
}

fn layouts(palette: u8) -> Vec<LayoutState> {
    let mut out = Vec::new();
    for (device, state) in [("iphone-17-pro-max", "idle"), ("android-pixel-9", "idle")] {
        for dark in [false, true] {
            let mut l = layout_from_capture(&capture(device, state).expect("capture"), dark);
            idle_bar(&mut l);
            l.palette_index = palette;
            out.push(l.clone());
            let mut composing = l.clone();
            composing.candidates.clear();
            composing_bar(&mut composing, &["喵", "撲", "輸入", "法"]);
            composing.popup_key = Some(3);
            out.push(composing);
            let mut wide = l;
            wide.view_w = 956.0;
            wide.reduce_motion = true;
            out.push(wide);
        }
    }
    out
}

#[test]
fn the_precompiled_built_ins_are_current() {
    let _turn = fresh();
    let write = std::env::var_os("MEW_WRITE_THM").is_some();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skins/builtin/thm");
    let mut stale = Vec::new();
    for skin in BUILTINS {
        let palettes = if skin.candidate_palette { 0..=5u8 } else { 0..=0 };
        for p in palettes {
            let fresh = compile_builtin_thm(skin.id, p).expect("built-in compiles").bytes;
            if write {
                std::fs::write(dir.join(format!("{}-{p}.thm", skin.id)), &fresh).expect("write THM");
            } else if builtin_thm(skin.id, p) != Some(&fresh[..]) {
                stale.push(format!("{}-{p}", skin.id));
            }
        }
    }
    assert!(stale.is_empty(), "stale precompiled built-ins (MEW_WRITE_THM=1 to rewrite): {stale:?}");
}

#[test]
fn five_skins_times_six_palettes_draw_the_same_bytes_from_thm() {
    let _turn = fresh();
    let mut compared = 0;
    for skin in BUILTINS {
        for p in 0..=5u8 {
            let bytes = builtin_thm(skin.id, p).expect("built-in THM");
            let opened = thm::open(bytes).expect("built-in THM opens");
            assert_eq!(opened.index().flags, thm::FLAG_BUILTIN | thm::FLAG_SNAPSHOT);
            for l in layouts(p) {
                let clocks: &[f32] = if skin.id == "glyph" { &[0.0, 83.0, 500.0, 1000.0] } else { &[0.0] };
                for &clock in clocks {
                    let mut l = l.clone();
                    l.clock_ms = clock;
                    let want = build_keyboard(ThemeSource::Builtin(skin.id), &l).expect("source build");
                    let want_hz = built_clock_hz();
                    let got = build_keyboard_thm(&opened, &l).expect("THM build").mdl;
                    assert_eq!(built_clock_hz(), want_hz, "{} palette {p}: clock", skin.id);
                    assert!(got == want, "{} palette {p} dark {} w {} clock {clock}: THM list differs", skin.id, l.dark, l.view_w);
                    compared += 1;
                }
            }
        }
    }
    // layouts() gives 12; four skins at one clock = 4 × 6 × 12 = 288, 字景 at four clocks = 6 × 12 × 4 = 288.
    assert_eq!(layouts(0).len(), 12);
    assert_eq!(compared, 576);
}

#[test]
fn the_built_in_snapshots_are_mdl1_v2_lists() {
    let _turn = fresh();
    use meowpuut_script::drawlist::{validate, BudgetCfg};
    for skin in BUILTINS {
        let opened = thm::open(builtin_thm(skin.id, 0).expect("THM")).expect("opens");
        for dark in [false, true] {
            let s = meowpuut_kdl::builder::thm_snapshot(&opened, dark).expect("snapshot");
            assert_eq!(thm::snapshot(builtin_thm(skin.id, 0).expect("THM"), dark).expect("container"), Some(&s[..]));
            let h = validate(&s, BudgetCfg::KEYBOARD_THEME.max_bytes, BudgetCfg::KEYBOARD_THEME.max_ops).expect("valid list");
            assert!(h.version <= 2, "{}: snapshot v{}", skin.id, h.version);
        }
    }
}
