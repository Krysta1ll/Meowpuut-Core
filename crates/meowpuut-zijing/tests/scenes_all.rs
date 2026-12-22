//! The unified registry: all 22 字景 scenes are registered in preset order over their `draw.field`
//! places, and the per-process parse/check/fold cache never changes a frame (cached bytes equal the
//! uncached Mew → `MDL1` path).

use meowpuut_kdl::eval_view_to_mdl1;
use meowpuut_script::drawlist::view_eval::ViewEnv;
use meowpuut_script::drawlist::{validate, BudgetCfg};
use meowpuut_script::ParamOverrides;
use meowpuut_zijing::{render_scene_idx_mdl1, render_scene_mdl1, Framing, SceneError, PROGRAMS, SCENE_PROGRAMS};

#[test]
fn twenty_two_scenes_in_preset_order() {
    let scenes = &PROGRAMS[..SCENE_PROGRAMS];
    assert_eq!(scenes.len(), 22);
    for (i, (def, (slug, _))) in scenes.iter().zip(meowpuut_glyph::FIELD_SCENES).enumerate() {
        assert!(def.id.starts_with(&format!("{i:02}_")), "{} out of order", def.id);
        assert_eq!(def.slug, slug, "{}", def.id);
        assert!(def.source.contains(&format!("draw.field(\"{slug}\"")), "{} does not draw its place", def.id);
    }
    assert!(matches!(
        render_scene_mdl1("22_nowhere", Framing::Phone, false, 0.0, &ParamOverrides::default()),
        Err(SceneError::UnknownScene(_))
    ));
}

#[test]
fn cached_frames_equal_the_uncached_path() {
    let (box_w, box_h) = Framing::KeyboardStrip.size();
    // Scenes that read neither a kit nor the clock param: the uncached call needs no extra env.
    for def in PROGRAMS[..15].iter() {
        for (dark, secs) in [(false, 0.0), (true, 3.5), (false, 600.0)] {
            let env = ViewEnv { box_w, box_h, dark, clock_ms: secs * 1000.0, ..ViewEnv::default() };
            let uncached = eval_view_to_mdl1(def.source, None, &ParamOverrides::default(), None, &env).expect("uncached");
            let cached = render_scene_mdl1(def.id, Framing::KeyboardStrip, dark, secs, &ParamOverrides::default()).expect("cached");
            assert_eq!(cached, uncached, "{} dark={dark} t={secs}s", def.id);
        }
    }
}

#[test]
fn all_twenty_two_scenes_fit_within_one_mib_mdl1_budget() {
    const MAX_LIST_BYTES: usize = 1_048_576;
    let cfg = BudgetCfg::KEYBOARD_THEME;
    let boxes = [
        ("phone_390x844", Framing::Phone, 390.0, 844.0),
        ("laptop_1440x900", Framing::Laptop, 1440.0, 900.0),
        ("large_2560x1080", Framing::Large, 2560.0, 1080.0),
        ("strip_390x260", Framing::KeyboardStrip, 390.0, 260.0),
    ];
    let mut failures = Vec::new();
    let mut max_seen: (usize, &'static str, &'static str, bool) = (0, "", "", false);
    for i in 0..SCENE_PROGRAMS {
        let id = PROGRAMS[i].id;
        for &(label, framing, w, h) in &boxes {
            for dark in [false, true] {
                match render_scene_idx_mdl1(i, framing, w, h, dark, 1.5, &ParamOverrides::default()) {
                    Ok(bytes) => {
                        if bytes.len() > max_seen.0 {
                            max_seen = (bytes.len(), id, label, dark);
                        }
                        if bytes.len() > MAX_LIST_BYTES {
                            failures.push(format!("{id} {label} dark={dark}: {} B > {MAX_LIST_BYTES}", bytes.len()));
                        } else if let Err(err) = validate(&bytes, MAX_LIST_BYTES, cfg.max_ops) {
                            failures.push(format!("{id} {label} dark={dark}: validate {err:?}"));
                        }
                    }
                    Err(err) => {
                        failures.push(format!("{id} {label} dark={dark}: {err:?}"));
                    }
                }
            }
        }
    }
    for (surface, h) in [(meowpuut_zijing::strip::Surface::CandidateStrip, 44.0), (meowpuut_zijing::strip::Surface::FullDeck, 260.0)] {
        for dark in [false, true] {
            let req = meowpuut_zijing::strip::StripRequest {
                surface,
                scene: "sea",
                width: 390.0,
                height: h,
                lane_y: h - 2.0,
                lane_x0: 214.5,
                lane_x1: 368.0,
                cat_size: 22.0,
                dark,
                reduce_motion: false,
                clock_ms: 1_500.0,
                keys: &[],
            };
            match meowpuut_zijing::strip::compose(&req) {
                Ok(frame) => {
                    if frame.mdl.len() > MAX_LIST_BYTES {
                        failures.push(format!("strip/{surface:?} 390x{h} dark={dark}: {} B > {MAX_LIST_BYTES}", frame.mdl.len()));
                    } else if let Err(err) = validate(&frame.mdl, MAX_LIST_BYTES, cfg.max_ops) {
                        failures.push(format!("strip/{surface:?} 390x{h} dark={dark}: validate {err:?}"));
                    }
                }
                Err(err) => failures.push(format!("strip/{surface:?} 390x{h} dark={dark}: {err:?}")),
            }
        }
    }
    eprintln!("max valid MDL1: {} B ({} {} dark={})", max_seen.0, max_seen.1, max_seen.2, max_seen.3);
    assert!(failures.is_empty(), "MDL1 1 MiB budget failures:\n{}", failures.join("\n"));
}
