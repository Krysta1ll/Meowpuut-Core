//! Shared acceptance for a slice of the 字景 registry: every script checks clean, and every framing ×
//! appearance × clock evaluates through the cached registry to a valid `MDL1` list that moves between
//! t = 0 s and t = 2 s (a visible scene never pauses). With `<render_env>=<dir>` the frames are also
//! written as PNGs through the reference raster (structure only, not a pixel standard); that also
//! needs `MEOWPUUT_IOS_DIR` (the cat sprites).

use std::path::{Path, PathBuf};

use meowpuut_kdl::raster::{encode_rgba_png, rasterize_rgba_with};
use meowpuut_kdl::ref_assets::RefAssets;
use meowpuut_kdl::ref_cats::RefCats;
use meowpuut_kdl::ref_font::RefFonts;
use meowpuut_script::drawlist::{validate, BudgetCfg, FrameState};
use meowpuut_script::ParamOverrides;
use meowpuut_zijing::{render_scene_mdl1, Framing, PROGRAMS};

/// Names the iOS app's `iOS/` directory, whose asset catalogs hold the keyboard cat sprites
/// (they are not in this repository); needed only when rendering.
const IOS_DIR_ENV: &str = "MEOWPUUT_IOS_DIR";

pub fn scenes_check_validate_and_move(ids: &[&str], render_env: &str) {
    let out = std::env::var_os(render_env).map(PathBuf::from);
    let assets = out.as_ref().map(|dir| {
        std::fs::create_dir_all(dir).expect("render dir");
        let ios_dir = std::env::var_os(IOS_DIR_ENV).unwrap_or_else(|| panic!("set {IOS_DIR_ENV} to the iOS app's iOS/ directory (cat sprites)"));
        RefAssets { fonts: RefFonts::load_macos().expect("system fonts"), cats: RefCats::load(Path::new(&ios_dir)).expect("iOS cat sprites") }
    });
    let cfg = BudgetCfg::KEYBOARD_THEME;
    for &id in ids {
        let def = PROGRAMS.iter().find(|d| d.id == id).unwrap_or_else(|| panic!("{id} not registered"));
        let report = meowpuut_script::check(def.source, None);
        assert!(!report.has_errors() && report.checked.is_some(), "{id}:\n{}", report.render(def.source));
        for framing in Framing::ALL {
            for dark in [false, true] {
                let frames: Vec<Vec<u8>> = [0.0, 2.0]
                    .map(|secs| {
                        let mdl = render_scene_mdl1(id, framing, dark, secs, &ParamOverrides::default())
                            .unwrap_or_else(|e| panic!("{id} {framing:?} dark={dark} t={secs}s: {e:?}"));
                        let hdr = validate(&mdl, cfg.max_bytes, cfg.max_ops)
                            .unwrap_or_else(|e| panic!("{id} {framing:?} dark={dark} t={secs}s: {e:?}"));
                        assert!(hdr.op_count > 8, "{id} {framing:?} drew almost nothing");
                        if let (Some(dir), Some(assets)) = (&out, &assets) {
                            let scale = if framing.size().0 > 1000.0 { 0.5 } else { 2.0 };
                            let frame = FrameState { clock_ms: secs * 1000.0, ..FrameState::default() };
                            let (w, h, rgba) = rasterize_rgba_with(&mdl, &frame, scale, Some(assets)).expect("raster");
                            let name = format!("{id}_{}_{}_t{secs}.png", framing.slug(), if dark { "dark" } else { "light" });
                            std::fs::write(dir.join(name), encode_rgba_png(w, h, &rgba).expect("png")).expect("write png");
                        }
                        mdl
                    })
                    .to_vec();
                assert_ne!(frames[0], frames[1], "{id} {framing:?} dark={dark}: picture paused between t=0 and t=2s");
            }
        }
    }
}
