//! Writes the MDL1 conformance goldens: `<name>.mdl` + `<name>.png` (Rust reference raster)
//! + `<name>.frame.json` (the `MKDFrameState` replayed) + `index.json`.
//!
//! `MEOWPUUT_IOS_DIR=<iOS app>/iOS cargo run -p meowpuut-kdl --features png-export --example kdl_goldens -- <ios-manifest.json> <out-dir>`
//!
//! Skin goldens take their key geometry from the fixed-iOS parity capture manifest so each PNG
//! is directly comparable with the matching iOS capture.

use std::fs;
use std::path::{Path, PathBuf};

use meowpuut_kdl::builder::{build_keyboard, glyph_event, glyph_event_from_wire, glyph_release, CandidateItem, LayoutState, ThemeSource};
use meowpuut_kdl::profile::{composing_bar, idle_bar, layout_from_capture};
use meowpuut_kdl::raster::{encode_rgba_png, rasterize_glyph_mask_with, rasterize_rgba_with};
use meowpuut_kdl::ref_assets::RefAssets;
use meowpuut_kdl::ref_cats::RefCats;
use meowpuut_kdl::ref_font::RefFonts;
use meowpuut_script::drawlist::*;

const SCALE: f32 = 3.0;
/// Names the iOS app's `iOS/` directory, whose asset catalogs hold the keyboard cat sprites
/// (they are not in this repository).
const IOS_DIR_ENV: &str = "MEOWPUUT_IOS_DIR";
const SKINS: [&str; 5] = ["current", "classic", "pixel", "centenary", "glyph"];
/// The composing words of the iOS `candidates` capture.
const IOS_CANDIDATES: [&str; 4] = ["喵撲", "你好", "小貓", "今天"];

struct Golden {
    name: String,
    mdl: Vec<u8>,
    frame: FrameState,
    note: String,
    ios_capture: Option<String>,
}

fn frame_press(key: u16, clock_ms: f32, released_at: Option<f32>) -> FrameState {
    let mut f = FrameState { clock_ms, ..FrameState::default() };
    f.touches[0] = TouchSlot { key_index: key, active: true, down_ms: 0.0, up_ms: released_at.unwrap_or(-1.0) };
    f
}

fn backdrop(enc: &mut Encoder, w: f32, h: f32) {
    enc.clear(0x0000_0000);
    let stops = [GradStop { color: 0xE2E3E8FF, t: 0.0 }, GradStop { color: 0xD9D2D4FF, t: 1.0 }];
    enc.grad_linear(0.0, 0.0, w, h, 0.0, (w * 0.5, 0.0), (w * 0.5, h), ShapeKind::Rect, 0.0, &stops);
    // High-frequency content behind materials so blur/refraction is visible in the golden.
    for i in 0..6 {
        let x = 8.0 + i as f32 * (w - 16.0) / 6.0;
        enc.rect(x, 0.0, (w - 16.0) / 12.0, h, [0x946D71FF, 0x5B8DB8FF, 0xE69687FF][i % 3], FillOpts::default());
    }
}

fn primitive(name: &str, note: &str, w: f32, h: f32, draw: impl FnOnce(&mut Encoder)) -> Golden {
    let mut enc = Encoder::new(w, h, BudgetCfg::KEYBOARD_THEME);
    draw(&mut enc);
    Golden { name: name.into(), mdl: enc.finish(), frame: FrameState::default(), note: note.into(), ios_capture: None }
}

fn primitives() -> Vec<Golden> {
    let mut out = Vec::new();
    out.push(primitive("m1_key_plate", "static squircle key: shadow + fill + hairline rim + label", 80.0, 70.0, |e| {
        e.clear(0xD9D2D4FF);
        e.shadow_drop(20.0, 13.0, 40.0, 43.0, 8.5, 0.0, 1.0, 1.5, 0x0000_0038, ShapeKind::Squircle, false);
        e.silhouette(20.0, 13.0, 40.0, 43.0, 8.5, 0xFBF4F3FF, 0.0, 0.0, 0.0, ShapeKind::Squircle, 0);
        e.silhouette(20.0, 13.0, 40.0, 43.0, 8.5, 0xFFFFFFCC, 0.8, 0.0, 0.0, ShapeKind::Squircle, 2);
        e.text("a", 40.0, 34.5, 22.0, 0x000000FF, 1, 1, 1, 0, false);
    }));
    for (name, kind) in [("m1_material_glass", MaterialKind::Glass), ("m1_material_enamel", MaterialKind::Enamel)] {
        out.push(primitive(name, "MATERIAL_BACKDROP over striped content", 200.0, 80.0, |e| {
            backdrop(e, 200.0, 80.0);
            e.material_backdrop(10.0, 17.0, 180.0, 46.0, 23.0, 0xF2EAEB9C, kind, ShapeKind::RRect, 24, 0x02);
            e.silhouette(10.0, 17.0, 180.0, 46.0, 23.0, 0xFFFFFFE6, 1.0, 0.0, 0.0, ShapeKind::RRect, 2);
        }));
    }
    out.push(primitive("m1_material_pixel", "stepped pixel key with skirt + pixel-atlas label", 80.0, 70.0, |e| {
        e.clear(0xE8DDF2FF);
        e.silhouette(20.0, 15.0, 40.0, 43.0, 1.5, 0x614D82FF, 0.0, 0.0, 0.0, ShapeKind::Stepped, 0);
        e.silhouette(20.0, 13.0, 40.0, 43.0, 1.5, 0xFAF5FFFF, 0.0, 0.0, 0.0, ShapeKind::Stepped, 0);
        e.silhouette(20.0, 13.0, 40.0, 43.0, 1.5, 0x614D82FF, 1.0, 0.0, 0.0, ShapeKind::Stepped, 2);
        e.text("喵", 40.0, 34.5, 24.0, 0x2B1F42FF, 1, 1, 1, 4, true);
    }));
    out.push(primitive("m1_deck_gradient", "top-rounded deck: linear + radial wash", 402.0, 297.0, |e| {
        e.clear(0x0000_0000);
        let lin = [GradStop { color: 0xE2E3E8FF, t: 0.0 }, GradStop { color: 0xD9D2D4FF, t: 1.0 }];
        e.grad_linear(0.0, 0.0, 402.0, 297.0, 28.0, (201.0, 0.0), (201.0, 297.0), ShapeKind::TopRounded, 0.0, &lin);
        let rad = [GradStop { color: 0xE6968729, t: 0.0 }, GradStop { color: 0xE6968700, t: 1.0 }];
        e.grad_radial(0.0, 0.0, 402.0, 297.0, 28.0, (201.0, 57.0), (301.5, 163.35), ShapeKind::TopRounded, &rad);
    }));
    out.push(primitive("m1_label_glyphs", "TEXT ref atlas (latin/CJK, 4 weights) + GLYPH_RUN pixel atlas", 240.0, 90.0, |e| {
        e.clear(0xFFFFFFFF);
        for (i, wt) in (0u8..4).enumerate() {
            e.text("Aa喵", 30.0 + i as f32 * 60.0, 24.0, 18.0, 0x000000FF, 1, 1, wt, 0, false);
        }
        let run: Vec<(u32, f32, f32)> = "米米莫與莫莫".chars().enumerate().map(|(i, c)| (c as u32, 30.0 + i as f32 * 36.0, 64.0)).collect();
        e.glyph_run(24.0, 0x191919FF, 0, 1, 4, 1, 0, true, 0.0, &run);
    }));
    out
}

/// A build at clock 0 is a keyboard called up for the first time (the 字景 world is made anew).
fn skin(id: &str, layout: &LayoutState) -> Vec<u8> {
    if layout.clock_ms == 0.0 {
        glyph_release();
    }
    build_keyboard(ThemeSource::Builtin(id), layout).unwrap_or_else(|e| panic!("built-in `{id}` failed: {e:?}"))
}

fn sample_candidates(l: &mut LayoutState) {
    let words = ["喵", "貓咪", "米米莫", "莫莫", "你好"];
    let mut x = l.bar_x + 10.0;
    for (i, w) in words.iter().enumerate() {
        let cw = text_width(w, 17.0) + 24.0;
        l.candidates.push(CandidateItem { text: (*w).into(), x, y: l.bar_y + 5.0, w: cw, h: l.bar_h - 10.0, selected: i == 0, secondary: false });
        x += cw + 4.0;
    }
}

fn skin_goldens(manifest: &serde_json::Value) -> Vec<Golden> {
    let caps = manifest["captures"].as_array().expect("manifest captures");
    let find = |theme: &str, state: &str, app: &str| {
        caps.iter().find(|c| c["theme"] == theme && c["state"] == state && c["appearance"] == app)
    };
    let mut out = Vec::new();
    for id in SKINS {
        for app in ["light", "dark"] {
            let cap = find(id, "idle", app).unwrap_or_else(|| panic!("no iOS idle-{app} capture for `{id}`"));
            let mut layout = layout_from_capture(cap, app == "dark");
            idle_bar(&mut layout);
            let ios = cap["path"].as_str().map(String::from);
            out.push(Golden { name: format!("skin_{id}_idle-{app}"), mdl: skin(id, &layout), frame: FrameState::default(), note: "idle".into(), ios_capture: ios });
            if app == "dark" {
                continue;
            }
            // One second in: the live picture (字景) has arrived and the cats walk; static skins are unchanged.
            if let Some(cap) = find(id, "idle_t1000", app) {
                let mut live = layout.clone();
                live.clock_ms = 1000.0;
                let frame = FrameState { clock_ms: 1000.0, ..FrameState::default() };
                let ios = cap["path"].as_str().map(String::from);
                out.push(Golden { name: format!("skin_{id}_idle_t1000-{app}"), mdl: skin(id, &live), frame, note: "idle, layout and frame clock at 1000 ms".into(), ios_capture: ios });
            }
            let a = layout.keys.iter().position(|k| k.label == "a").expect("layout has key a") as u16;
            let mut pl = layout.clone();
            pl.popup_key = Some(a);
            let mdl = skin(id, &pl);
            for (state, frame) in [
                ("press_a_t0", frame_press(a, 0.0, None)),
                ("press_a_t60", frame_press(a, 60.0, None)),
                ("press_a_t120", frame_press(a, 120.0, None)),
            ] {
                let ios = find(id, state, app).and_then(|c| c["path"].as_str()).map(String::from);
                out.push(Golden { name: format!("skin_{id}_{state}-{app}"), mdl: mdl.clone(), frame, note: "a held since 0 ms; balloon shown (popup_key)".into(), ios_capture: ios });
            }
            let cand = find(id, "candidates", app).unwrap_or_else(|| panic!("no iOS candidates-{app} capture for `{id}`"));
            let mut cl = layout_from_capture(cand, false);
            composing_bar(&mut cl, &IOS_CANDIDATES);
            let ios = cand["path"].as_str().map(String::from);
            let release = skin(id, &layout);
            out.push(Golden { name: format!("skin_{id}_release_a_t60-{app}"), mdl: release, frame: frame_press(a, 60.0, Some(0.0)), note: "a released at 0 ms, fade at 60 ms (no balloon)".into(), ios_capture: None });
            out.push(Golden { name: format!("skin_{id}_candidates-{app}"), mdl: skin(id, &cl), frame: FrameState::default(), note: "the iOS capture's composing state: 喵撲 selected, 選詞/確認 keys".into(), ios_capture: ios });
        }
    }
    out
}

/// 字景 as a host shows it: one build per tick (12 fps) from the moment it is called up, with "meow" typed at 20 s
/// (each key's popup shown for one frame). Writes the frames at 0, 1, 20 and 60 s, and the frame after the typing.
fn glyph_live_goldens(manifest: &serde_json::Value) -> Vec<Golden> {
    let caps = manifest["captures"].as_array().expect("manifest captures");
    let find = |state: &str| caps.iter().find(|c| c["theme"] == "glyph" && c["state"] == state && c["appearance"] == "light");
    let cap = find("idle").expect("no iOS glyph idle-light capture");
    let mut layout = layout_from_capture(cap, false);
    idle_bar(&mut layout);
    let key = |l: &LayoutState, label: &str| l.keys.iter().position(|k| k.label == label).map(|i| i as u16);
    let typed: Vec<u16> = ["m", "e", "o", "w"].iter().filter_map(|c| key(&layout, c)).collect();
    let mut out = Vec::new();
    let (mut total, mut builds) = (std::time::Duration::ZERO, 0u32);
    for tick in 0..=720u32 {
        let clock = (f64::from(tick) * 1000.0 / 12.0) as f32;
        let mut l = layout.clone();
        l.clock_ms = clock;
        // "meow" from tick 240 (20 s): a key every second frame, its popup up for one.
        let t = tick.wrapping_sub(240);
        if t < 8 && t % 2 == 0 {
            l.popup_key = typed.get((t / 2) as usize).copied();
        }
        let started = std::time::Instant::now();
        let mdl = skin("glyph", &l);
        total += started.elapsed();
        builds += 1;
        let at = match tick {
            0 => Some(("idle_live_t0", "idle")),
            12 => Some(("idle_live_t1000", "idle_t1000")),
            240 => Some(("idle_live_t20000", "")),
            250 => Some(("typing_meow_t20833", "")),
            720 => Some(("idle_live_t60000", "")),
            _ => None,
        };
        if let Some((name, state)) = at {
            let frame = FrameState { clock_ms: clock, ..FrameState::default() };
            let ios = find(state).and_then(|c| c["path"].as_str()).map(String::from);
            out.push(Golden { name: format!("skin_glyph_{name}-light"), mdl, frame, note: format!("built every tick from 0 ms; clock {clock} ms"), ios_capture: ios });
        }
    }
    println!("glyph live: {builds} builds, {:.3} ms per build", total.as_secs_f64() * 1000.0 / f64::from(builds));
    out
}

/// 字景 at the full effects tier, typed through the host wire (`mkd_glyph_event`): "m" pressed at 3 s shows its
/// depth ring in the same build, and "喵" committed at 4 s brings the cats' meow (frame at 4.5 s). Runs after
/// [`glyph_live_goldens`]: once a host sends events, popups no longer stand in for keys.
fn glyph_typing_goldens(manifest: &serde_json::Value) -> Vec<Golden> {
    let caps = manifest["captures"].as_array().expect("manifest captures");
    let cap = caps.iter().find(|c| c["theme"] == "glyph" && c["state"] == "idle" && c["appearance"] == "light").expect("no iOS glyph idle-light capture");
    let mut layout = layout_from_capture(cap, false);
    idle_bar(&mut layout);
    layout.effects_tier = 2;
    let m = layout.keys.iter().find(|k| k.label == "m").expect("an m key");
    let (mx, my) = (m.x + m.w * 0.5, m.y + m.h * 0.5);
    let mut out = Vec::new();
    for tick in 0..=54u32 {
        let clock = (f64::from(tick) * 1000.0 / 12.0) as f32;
        match tick {
            36 => glyph_event(glyph_event_from_wire(0, mx, my, 0, "m", 1).expect("letter")),
            48 => glyph_event(glyph_event_from_wire(5, mx, my, 0b1000, "喵", 1).expect("commit")),
            _ => {}
        }
        let mut l = layout.clone();
        l.clock_ms = clock;
        let mdl = skin("glyph", &l);
        let name = match tick {
            36 => "typing_ring_t3000",
            54 => "meow_reaction_t4500",
            _ => continue,
        };
        let frame = FrameState { clock_ms: clock, ..FrameState::default() };
        out.push(Golden { name: format!("skin_glyph_{name}-light"), mdl, frame, note: format!("full tier, built every tick; clock {clock} ms"), ios_capture: None });
    }
    out
}

fn write(out_dir: &Path, g: &Golden, assets: &RefAssets) -> serde_json::Value {
    let (w, h, rgba) = rasterize_rgba_with(&g.mdl, &g.frame, SCALE, Some(assets)).unwrap_or_else(|e| panic!("{}: invalid MDL1 {e:?}", g.name));
    let (mw, mh, mask_rgba, bboxes) = rasterize_glyph_mask_with(&g.mdl, &g.frame, SCALE, Some(assets)).unwrap_or_else(|e| panic!("{}: glyph mask {e:?}", g.name));
    assert_eq!((w, h), (mw, mh));
    let mask_file = format!("{}.glyphmask.png", g.name);
    let glyphs_file = format!("{}.glyphs.json", g.name);
    fs::write(out_dir.join(format!("{}.mdl", g.name)), &g.mdl).expect("write mdl");
    fs::write(out_dir.join(format!("{}.png", g.name)), encode_rgba_png(w, h, &rgba).expect("png")).expect("write png");
    fs::write(out_dir.join(&mask_file), encode_rgba_png(mw, mh, &mask_rgba).expect("mask png")).expect("write glyphmask");
    let glyphs_json: Vec<serde_json::Value> = bboxes.iter().map(|b| serde_json::json!({
        "kind": b.kind,
        "pixel_atlas": b.pixel_atlas,
        "key_index": b.key_index,
        "text": b.text,
        "bbox_pt": b.bbox_pt,
        "bbox_px": b.bbox_px,
    })).collect();
    fs::write(out_dir.join(&glyphs_file), serde_json::to_vec_pretty(&glyphs_json).expect("glyphs json")).expect("write glyphs");
    let f = &g.frame;
    let frame = serde_json::json!({
        "clock_ms": f.clock_ms,
        "touches": f.touches.iter().map(|t| serde_json::json!({"key_index": t.key_index, "active": t.active, "down_ms": t.down_ms, "up_ms": t.up_ms})).collect::<Vec<_>>(),
        "recent_hits": f.recent_hits.iter().map(|h| serde_json::json!({"norm_x": h.norm_x, "norm_y": h.norm_y, "age_ms": h.age_ms, "key_index": h.key_index})).collect::<Vec<_>>(),
        "energy": f.energy, "wpm": f.wpm, "combo": f.combo, "tap_count": f.tap_count,
        "return_age_ms": f.return_age_ms, "space_age_ms": f.space_age_ms,
    });
    fs::write(out_dir.join(format!("{}.frame.json", g.name)), serde_json::to_vec_pretty(&frame).expect("json")).expect("write frame");
    serde_json::json!({
        "name": g.name, "width": w, "height": h, "scale": SCALE, "bytes": g.mdl.len(),
        "glyph_mask": mask_file, "glyph_bboxes": glyphs_file, "note": g.note, "ios_capture": g.ios_capture,
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, manifest, out] = args.as_slice() else { panic!("usage: kdl_goldens <ios-manifest.json> <out-dir>") };
    let manifest: serde_json::Value = serde_json::from_slice(&fs::read(manifest).expect("read manifest")).expect("manifest json");
    let out_dir = PathBuf::from(out);
    fs::create_dir_all(&out_dir).expect("mkdir out");
    let mut goldens = primitives();
    // Candidate bar alone, through the real builder.
    let mut bar = LayoutState::default();
    sample_candidates(&mut bar);
    goldens.push(Golden { name: "m1_candidate_bar".into(), mdl: skin("current", &bar), frame: FrameState::default(), note: "current skin, no keys".into(), ios_capture: None });
    goldens.extend(skin_goldens(&manifest));
    goldens.extend(glyph_live_goldens(&manifest));
    goldens.extend(glyph_typing_goldens(&manifest));
    let ios_dir = std::env::var_os(IOS_DIR_ENV).unwrap_or_else(|| panic!("set {IOS_DIR_ENV} to the iOS app's iOS/ directory (cat sprites)"));
    let assets = RefAssets { fonts: RefFonts::load_macos().expect("iOS system fonts"), cats: RefCats::load(Path::new(&ios_dir)).expect("iOS cat sprites") };
    let index: Vec<serde_json::Value> = goldens.iter().map(|g| write(&out_dir, g, &assets)).collect();
    fs::write(out_dir.join("pixel_atlas_r8.bin"), meowpuut_kdl::atlas::pixel_atlas_r8()).expect("write atlas");
    fs::write(out_dir.join("index.json"), serde_json::to_vec_pretty(&index).expect("json")).expect("write index");
    println!("{} goldens -> {}", index.len(), out_dir.display());
}
