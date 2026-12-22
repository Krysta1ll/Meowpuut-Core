//! Showcase skins (`skins/showcase/*.meow`, not built-ins, meant to be imported as they are): each compiles through
//! every gate of `compile_thm` (flash, sensitive field, contrast, budgets) the way the app compiles an imported source —
//! with no asset files beside it — after the app's importer accepts it, and nothing it writes is reported undrawn.
//!
//! With `SKIN_OUT=<dir>` and `--features png-export,motion-decode` it also writes the reference raster's light and dark
//! stills and a typing sequence's frames (`<dir>/<skin>/{light,dark}/f###.png`) for review.

use std::fs;
use std::path::{Path, PathBuf};

use meowpuut_kdl::builder::{build_keyboard_thm, compile_thm, LayoutState, ThmCompileOptions};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::thm;
use meowpuut_script::fold::ParamOverrides;

/// `SKIN_DIR` points the same checks at a draft folder of `*.meow` files.
fn showcase_dir() -> PathBuf {
    std::env::var_os("SKIN_DIR").map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skins/showcase"), PathBuf::from)
}

fn skins() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = fs::read_dir(showcase_dir())
        .expect("skins/showcase")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "meow"))
        .map(|p| (p.file_stem().unwrap().to_string_lossy().into_owned(), fs::read_to_string(&p).unwrap()))
        .collect();
    out.sort();
    assert!(!out.is_empty(), "no showcase skin");
    out
}

/// What the app gives the compile of an imported source: nothing beside it (iOS `ThmBuildQueue` calls
/// `mkd_thm_compile` with no assets), so a theme naming a `motionBg` or a `feel` sound would not build there.
fn options() -> ThmCompileOptions {
    ThmCompileOptions::default()
}

fn phone(profile: &str, dark: bool) -> LayoutState {
    let mut l = layout_from_capture(&capture(profile, "idle").expect("idle capture"), dark);
    idle_bar(&mut l);
    l
}

#[test]
fn every_showcase_skin_passes_every_gate_and_draws_everything() {
    for (name, src) in skins() {
        let c = compile_thm(&src, &ParamOverrides::default(), options()).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert!(c.undrawn.is_empty(), "{name}: undrawn {:#?}", c.undrawn);
        let t = thm::open(&c.bytes).unwrap_or_else(|e| panic!("{name}: thm::open {e:?}"));
        for profile in ["iphone-17-pro-max", "android-pixel-9"] {
            for dark in [false, true] {
                let b = build_keyboard_thm(&t, &phone(profile, dark)).unwrap_or_else(|e| panic!("{name} {profile} dark {dark}: {e:?}"));
                assert!(b.over_budget.is_none(), "{name} {profile} dark {dark}: over budget {:?}", b.over_budget);
                assert!(b.undrawn.is_empty(), "{name} {profile} dark {dark}: undrawn {:#?}", b.undrawn);
            }
        }
    }
}

/// The app's import step (iOS `mpl_import_theme`, Android `ThemeNative.importThemeJson`) runs first on a pasted or
/// opened `.meow`; an error there means the file never reaches the THM compile at all.
#[test]
fn every_showcase_skin_imports_through_the_app_importer() {
    for (name, src) in skins() {
        let r = meowpuut_theme_import::import_theme(src.as_bytes(), b"");
        let errors: Vec<_> = r.diagnostics.iter().filter(|d| d.severity == "error")
            .map(|d| format!("{} {}:{} {}", d.code, d.line, d.col_utf16, d.message)).collect();
        assert!(r.ok && r.theme_json.is_some() && errors.is_empty(), "{name}: import errors {errors:#?}");
    }
}

#[cfg(feature = "png-export")]
#[test]
fn write_review_frames() {
    use meowpuut_kdl::raster::{encode_rgba_png, Rasterizer};
    use meowpuut_kdl::ref_assets::RefAssets;
    use meowpuut_kdl::ref_cats::RefCats;
    use meowpuut_kdl::ref_font::RefFonts;
    use meowpuut_kdl::ref_scene::SceneFrame;
    use meowpuut_script::drawlist::{FrameState, HitEvent, TouchSlot};

    let Ok(out) = std::env::var("SKIN_OUT") else { return };
    let ios = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../Meowpuut-iOS/iOS");
    let ios = if ios.exists() { ios } else { Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Meowpuut-iOS/iOS") };
    let refs = RefAssets { fonts: RefFonts::load_macos().expect("system fonts"), cats: RefCats::load(&ios).expect("iOS cat sprites") };
    const SCALE: f32 = 2.0;
    // A typed word, a space, more letters, a return: (ms, key label, kind) — kind 0 letter, 1 space, 2 return, 3 delete.
    let taps: &[(f32, &str, u8)] = &[
        (0.0, "m", 0), (160.0, "e", 0), (320.0, "o", 0), (480.0, "w", 0), (800.0, "space", 1),
        (1100.0, "p", 0), (1260.0, "u", 0), (1420.0, "r", 0), (1580.0, "r", 0), (1900.0, "return", 2),
    ];
    let end_ms = 3200.0f32;
    let step_ms = 50.0f32;

    for (name, src) in skins() {
        let c = compile_thm(&src, &ParamOverrides::default(), options()).unwrap();
        let t = thm::open(&c.bytes).unwrap();
        for profile in ["iphone-17-pro-max", "android-pixel-9"] {
            for dark in [false, true] {
                let layout = phone(profile, dark);
                // The captures label space and return by their role, not a letter.
                let idx = |label: &str| -> u16 {
                    let label_lc = match label {
                        "space" => "空格".to_string(),
                        "return" => "換行".to_string(),
                        l => l.to_lowercase(),
                    };
                    layout
                        .keys
                        .iter()
                        .position(|k| k.label.to_lowercase() == label_lc)
                        .unwrap_or_else(|| panic!("{profile}: no key {label} in {:?}", layout.keys.iter().map(|k| (&k.id, &k.label)).collect::<Vec<_>>())) as u16
                };
                let mdl = build_keyboard_thm(&t, &layout).unwrap().mdl;
                let dir = Path::new(&out).join(&name).join(profile).join(if dark { "dark" } else { "light" });
                fs::create_dir_all(&dir).unwrap();
                let mut n = 0;
                let mut ms = 0.0f32;
                while ms <= end_ms {
                    let done: Vec<_> = taps.iter().filter(|(at, _, _)| *at <= ms).collect();
                    let last_kind = |k: u8| done.iter().rev().find(|(_, _, kk)| *kk == k).map_or(-1.0, |(at, _, _)| ms - at);
                    let mut f = FrameState { clock_ms: 4000.0 + ms, ..FrameState::default() };
                    f.tap_count = done.len() as u32;
                    f.combo = done.len() as u32;
                    f.wpm = if done.len() > 1 { 60.0 } else { 0.0 };
                    f.return_age_ms = last_kind(2);
                    f.space_age_ms = last_kind(1);
                    for (slot, (at, label, _)) in done.iter().rev().take(f.recent_hits.len()).enumerate() {
                        let k = idx(label);
                        let km = &layout.keys[k as usize];
                        f.recent_hits[slot] = HitEvent { norm_x: (km.x + km.w / 2.0) / layout.view_w, norm_y: (km.y + km.h / 2.0) / layout.view_h, age_ms: ms - at, key_index: k };
                        if slot == 0 && ms - at < 90.0 {
                            f.touches[0] = TouchSlot { key_index: k, active: true, down_ms: 4000.0 + at, up_ms: -1.0 };
                        } else if slot == 0 {
                            f.touches[0] = TouchSlot { key_index: k, active: false, down_ms: 4000.0 + at, up_ms: 4000.0 + at + 90.0 };
                        }
                    }
                    let any = done.last().map_or(-1.0, |(at, _, _)| ms - at);
                    let scene = SceneFrame {
                        appear_age_ms: 4000.0 + ms,
                        key_age_ms: any,
                        letter_age_ms: last_kind(0),
                        space_age_ms: last_kind(1),
                        return_age_ms: last_kind(2),
                        delete_age_ms: last_kind(3),
                        pick_age_ms: -1.0,
                        mode_age_ms: -1.0,
                        dismiss_age_ms: -1.0,
                    };
                    let mut r = Rasterizer::new(layout.view_w, layout.view_h, SCALE, Some(&refs));
                    r.scene = scene;
                    r.replay(&mdl, &f).unwrap_or_else(|e| panic!("{name}: replay {e:?}"));
                    let (w, h) = ((layout.view_w * SCALE).round() as u32, (layout.view_h * SCALE).round() as u32);
                    let rgba = r.into_rgba8();
                    let w = if (w * h * 4) as usize == rgba.len() { w } else { (rgba.len() / 4) as u32 / h };
                    fs::write(dir.join(format!("f{n:03}.png")), encode_rgba_png(w, h, &rgba).unwrap()).unwrap();
                    n += 1;
                    ms += step_ms;
                }
            }
        }
    }
}
