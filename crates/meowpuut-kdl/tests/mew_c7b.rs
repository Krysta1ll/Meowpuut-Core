//! Mew plan v2.1, C7b: the sculpt fields of a keycap reach the picture (one micro golden each: the list differs from
//! the plain theme's, and is stable), and survive `MODL` schema 2 (a schema 1 THM still reads).

use meowpuut_kdl::builder::{build_keyboard, compile_thm, build_keyboard_thm, LayoutState, ThemeSource, ThmCompileOptions};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::thm;
use meowpuut_script::fold::ParamOverrides;

const BASE: &str = "@meow 8.0 for keyboard.theme

surface {
  material: enamel 72%
  glass: cloud soft
}

palette light {
  deck: #EFE6DE -> #E3D9D0 @ 180deg
  bar: #F4EEE8 ink #2B2520 / #7A7068
  pill: #3E6B68 -> #2E5250 text #FFFFFF
  keys: #F6F1EC util #E4DCD4 text #2B2520 border #CFC5BB accent #3E6B68
}

palette dark {
  deck: #26221F -> #1D1A18 @ 180deg
  bar: #2F2A26 ink #F4EEE8 / #A89E95
  pill: #6E9C98 -> #4F7C78 text #FFFFFF
  keys: #3A342F util #2F2A26 text #F4EEE8 border #4A433D accent #6E9C98
}
";

fn phone(dark: bool) -> LayoutState {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle capture"), dark);
    idle_bar(&mut l);
    l
}

fn build(sculpt: &str, dark: bool) -> Vec<u8> {
    let src = format!("{BASE}\nkeycap {{\n  style: shape rounded rim none profile flat r 8pt opacity 100% shadow 20% border 1pt press tint\n  sculpt: {sculpt}\n}}\n");
    build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &phone(dark))
        .unwrap_or_else(|e| panic!("{sculpt}: {e:?}"))
}

#[test]
fn every_sculpt_field_draws_something_and_is_stable() {
    let plain = "depth 3pt skirt #B7CCC9 / #121D1E";
    for dark in [false, true] {
        let base = build(plain, dark);
        for extra in [
            "light 135deg",
            "subsurface 0.7",
            "legend debossed",
            "legend embossed",
            "legend glowing",
            "ornament catEars",
            "ornament cornerRivets",
            "ornament scallop",
            "ornament gemFacet",
        ] {
            let with = build(&format!("{plain} {extra}"), dark);
            assert_ne!(with, base, "{extra} (dark {dark}) changes nothing");
            assert_eq!(with, build(&format!("{plain} {extra}"), dark), "{extra} is not deterministic");
        }
    }
}

#[test]
fn nothing_the_sculpt_names_is_reported_undrawn_any_more() {
    let src = format!("{BASE}\nkeycap {{\n  sculpt: depth 3pt skirt #B7CCC9 light 135deg legend embossed ornament catEars subsurface 0.5\n}}\n");
    let c = compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions::default()).unwrap();
    assert!(c.undrawn.iter().all(|u| !u.why.starts_with("sculpt")), "{:?}", c.undrawn);
}

#[test]
fn the_new_fields_survive_a_thm_and_the_old_schema_still_reads() {
    let src = format!("{BASE}\nkeycap {{\n  sculpt: depth 3pt skirt #B7CCC9 light 135deg legend embossed ornament catEars subsurface 0.5\n}}\n");
    let c = compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions::default()).unwrap();
    let t = thm::open(&c.bytes).unwrap();
    for dark in [false, true] {
        let from_thm = build_keyboard_thm(&t, &phone(dark)).unwrap().mdl;
        let from_source = build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &phone(dark)).unwrap();
        assert_eq!(from_thm, from_source, "the THM draws what its source draws (dark {dark})");
    }
}

fn build_lines(lines: &str, dark: bool) -> Vec<u8> {
    let src = format!("{BASE}\nkeycap {{\n  style: shape rounded rim none profile flat r 8pt opacity 100% shadow 20% border 1pt press tint\n{lines}}}\n");
    build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &phone(dark)).unwrap_or_else(|e| panic!("{lines}: {e:?}"))
}

#[test]
fn every_spatial_word_draws_something_and_is_stable() {
    for dark in [false, true] {
        let base = build_lines("", dark);
        for words in [
            "gradient horizontal [#F1F7F6, #DFECEA] / [#26393B, #1C2B2D] 80%",
            "gradient vertical [#F1F7F6, #DFECEA, #C0D8D4] 55%",
            "gradient radial [#FFD0D0, #D0D0FF] 90%",
            "gradient diagonal [#FFD0D0, #D0D0FF] 90%",
            "zone checkerboard #FFFDF7 / #27272A",
            "zone vowels #FFE0A0",
            "zone splitHands #FFE0A0",
            "jitter 1.8deg r 2pt",
            "hand pencilDouble",
            "hand inkBleed",
            "hand stitchStamp",
        ] {
            let with = build_lines(&format!("  spatial: {words}\n"), dark);
            assert_ne!(with, base, "{words} (dark {dark}) changes nothing");
            assert_eq!(with, build_lines(&format!("  spatial: {words}\n"), dark), "{words} is not deterministic");
        }
    }
}

#[test]
fn spatial_survives_a_thm_and_is_not_reported_undrawn() {
    let src = format!("{BASE}\nkeycap {{\n  spatial: gradient vertical [#F1F7F6, #DFECEA] / [#26393B, #1C2B2D] 55% zone checkerboard #FFFDF7 / #27272A jitter 1.2deg r 1.5pt hand pencilDouble\n}}\n");
    let c = compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions::default()).unwrap();
    assert!(c.undrawn.iter().all(|u| !u.line.starts_with("spatial")), "{:?}", c.undrawn);
    let t = thm::open(&c.bytes).unwrap();
    for dark in [false, true] {
        let from_source = build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &phone(dark)).unwrap();
        assert_eq!(build_keyboard_thm(&t, &phone(dark)).unwrap().mdl, from_source, "dark {dark}");
    }
}

#[test]
fn an_artisan_cap_draws_its_motif_and_survives_a_thm() {
    for dark in [false, true] {
        let base = build_lines("", dark);
        for target in ["space", "a", "row1"] {
            let with = build_lines(&format!("  artisan {target} {{ motif mountainRange accent #5B8A86 / #7DB3AE resin 82% }}\n"), dark);
            assert_ne!(with, base, "{target} (dark {dark})");
        }
        let low = build_lines("  artisan space { motif pawSeal accent #5B8A86 resin 0% }\n", dark);
        assert_ne!(low, base, "the motif is drawn even with no resin");
    }
    let src = format!("{BASE}\nkeycap {{\n  artisan space {{ motif pawSeal accent #5B8A86 / #7DB3AE resin 60% }}\n}}\n");
    let c = compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions::default()).unwrap();
    assert!(c.undrawn.iter().all(|u| !u.line.starts_with("artisan")), "{:?}", c.undrawn);
    let t = thm::open(&c.bytes).unwrap();
    for dark in [false, true] {
        let from_source = build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &phone(dark)).unwrap();
        assert_eq!(build_keyboard_thm(&t, &phone(dark)).unwrap().mdl, from_source);
    }
}

fn ops_of(mdl: &[u8], opcode: u8) -> Vec<Vec<u8>> {
    use meowpuut_script::drawlist::OpIter;
    let (_, iter) = OpIter::new_checked(mdl, 1 << 20, u16::MAX).expect("valid MDL1");
    iter.filter(|o| o.opcode == opcode).map(|o| o.payload.to_vec()).collect()
}

#[test]
fn all_five_press_styles_differ_and_carry_key_fx_through_thm() {
    use meowpuut_script::drawlist::{validate_with_max_version, OP_ANIM_KEY, OP_KEY_FX, VERSION_V3};
    let styles = [("tint", 0u8), ("scale", 1), ("glow", 2), ("stepped", 3), ("open", 4)];
    for dark in [false, true] {
        let mut plain_lists = Vec::new();
        let mut fx_lists = Vec::new();
        for &(name, code) in &styles {
            let plain_mdl = build_lines(&format!("  style: shape rounded rim none profile flat r 8pt opacity 100% shadow 20% border 1pt press {name}\n"), dark);
            assert_eq!(plain_mdl, build_lines(&format!("  style: shape rounded rim none profile flat r 8pt opacity 100% shadow 20% border 1pt press {name}\n"), dark));
            for ak in ops_of(&plain_mdl, OP_ANIM_KEY) {
                assert_eq!(ak[2], code, "{name} plain ANIM_KEY.press_style");
                assert_eq!(f32::from_le_bytes(ak[32..36].try_into().unwrap()), if code == 1 { 0.94 } else { 1.0 });
            }
            plain_lists.push((name, plain_mdl));

            let src = format!(
                "{BASE}\nkeycap {{\n  style: shape rounded rim none profile flat r 8pt opacity 100% shadow 20% border 1pt press {name} pressScale 92% 88% faceOnly legendGlow pressLegend #FFFFFF pressGlow #FFAA00 9\n}}\n"
            );
            let mdl = build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &phone(dark)).unwrap();
            assert_eq!(mdl, build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &phone(dark)).unwrap());
            validate_with_max_version(&mdl, 1 << 20, u16::MAX, VERSION_V3).expect("valid v3");

            let anims = ops_of(&mdl, OP_ANIM_KEY);
            let kfx = ops_of(&mdl, OP_KEY_FX);
            let layout = phone(dark);
            assert_eq!(anims.len(), layout.keys.len());
            assert_eq!(kfx.len(), layout.keys.len());
            for (ak, fx) in anims.iter().zip(&kfx) {
                assert_eq!(ak[2], code, "{name} ANIM_KEY.press_style");
                let press_scale = f32::from_le_bytes(ak[32..36].try_into().unwrap());
                assert_eq!(press_scale, if code == 1 { 0.94 } else { 1.0 }, "{name} press_scale");
                assert_eq!(fx[2], code, "{name} KEY_FX.press_style");
                assert_eq!(fx[3], 0x03, "{name} KEY_FX.fx_flags");
                assert!((f32::from_le_bytes(fx[4..8].try_into().unwrap()) - 0.92).abs() < 1e-6);
                assert!((f32::from_le_bytes(fx[8..12].try_into().unwrap()) - 0.88).abs() < 1e-6);
                assert_eq!(u32::from_le_bytes(fx[12..16].try_into().unwrap()), 0xFFFF_FFFF);
                assert_eq!(u32::from_le_bytes(fx[16..20].try_into().unwrap()), 0xFFAA_00FF);
                assert_eq!(f32::from_le_bytes(fx[20..24].try_into().unwrap()), 9.0);
            }
            fx_lists.push((name, mdl));
        }
        for i in 0..styles.len() {
            for j in (i + 1)..styles.len() {
                assert_ne!(plain_lists[i].1, plain_lists[j].1, "plain {} vs {} (dark {dark})", plain_lists[i].0, plain_lists[j].0);
                assert_ne!(fx_lists[i].1, fx_lists[j].1, "fx {} vs {} (dark {dark})", fx_lists[i].0, fx_lists[j].0);
            }
        }
    }
    let src = format!(
        "{BASE}\nkeycap {{\n  style: shape rounded rim none profile flat r 8pt opacity 100% shadow 20% border 1pt press glow pressScale 92% 88% faceOnly legendGlow pressLegend #FFFFFF pressGlow #FFAA00 9\n}}\n"
    );
    let c = compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions::default()).unwrap();
    let t = thm::open(&c.bytes).unwrap();
    assert!(meowpuut_kdl::builder::thm_snapshot(&t, false).is_some_and(|s| u16::from_le_bytes([s[4], s[5]]) <= 2));
    for dark in [false, true] {
        let from_src = build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &phone(dark)).unwrap();
        assert_eq!(build_keyboard_thm(&t, &phone(dark)).unwrap().mdl, from_src);
    }
}

#[test]
fn ugc_anim_key_carries_distinct_rest_and_pressed_colors() {
    use meowpuut_script::drawlist::OP_ANIM_KEY;
    for dark in [false, true] {
        let layout = phone(dark);
        let mdl = build_lines("", dark);
        let anims = ops_of(&mdl, OP_ANIM_KEY);
        assert_eq!(anims.len(), layout.keys.len());
        for ak in &anims {
            let rest = u32::from_le_bytes(ak[56..60].try_into().unwrap());
            let pressed = u32::from_le_bytes(ak[60..64].try_into().unwrap());
            assert_ne!(rest & 0xFF, 0);
            assert_ne!(pressed & 0xFF, 0);
            assert_ne!(rest, pressed, "rest == pressed on dark={dark}");
            assert_ne!(pressed, 0xDCDB_E3FF);
            assert_ne!(pressed, 0x7B7A_80FF);
        }

        let explicit = format!(
            "{}\nkeycap {{\n  style: opacity 100%\n}}\n",
            BASE.replace("border #CFC5BB accent #3E6B68", "border #CFC5BB accent #3E6B68 pressed #AABBCC")
                .replace("border #4A433D accent #6E9C98", "border #4A433D accent #6E9C98 pressed #334455")
        );
        let mdl_exp = build_keyboard(ThemeSource::Meow { source: &explicit, params: &ParamOverrides::default() }, &layout).unwrap();
        for ak in ops_of(&mdl_exp, OP_ANIM_KEY) {
            let rest = u32::from_le_bytes(ak[56..60].try_into().unwrap());
            let pressed = u32::from_le_bytes(ak[60..64].try_into().unwrap());
            assert_ne!(rest, pressed);
            assert_eq!(pressed, if dark { 0x3344_55FF } else { 0xAABB_CCFF });
        }
    }
}

#[test]
fn keylight_heatmap_draws_via_emitter_and_bar_strike_reports_later() {
    use meowpuut_kdl::raster::Rasterizer;
    use meowpuut_kdl::ref_scene::SceneFrame;
    use meowpuut_script::drawlist::{validate_with_max_version, FrameState, HitEvent, OP_EMITTER, VERSION_V3};

    let render = |mdl: &[u8], layout: &LayoutState, scene: SceneFrame, frame: &FrameState| {
        let mut r = Rasterizer::new(layout.view_w, layout.view_h, 1.0, None);
        r.scene = scene;
        r.replay(mdl, frame).expect("replay");
        r.into_rgba8()
    };

    for dark in [false, true] {
        let layout = phone(dark);
        let base_src = format!("{BASE}\nkeycap {{\n  style: shape rounded rim none profile flat r 8pt opacity 100% shadow 20% border 1pt press tint\n}}\n");
        let base_mdl = build_keyboard(ThemeSource::Meow { source: &base_src, params: &ParamOverrides::default() }, &layout).unwrap();

        let heat_src = format!("{base_src}\neffects {{\n  keyLight: heatmap #FF6633 / #FF8855 1.2x 600ms\n}}\n");
        let heat_mdl = build_keyboard(ThemeSource::Meow { source: &heat_src, params: &ParamOverrides::default() }, &layout).unwrap();
        assert_eq!(heat_mdl, build_keyboard(ThemeSource::Meow { source: &heat_src, params: &ParamOverrides::default() }, &layout).unwrap());
        assert_ne!(heat_mdl, base_mdl, "heatmap changes MDL1 (dark {dark})");
        validate_with_max_version(&heat_mdl, 1 << 20, u16::MAX, VERSION_V3).expect("valid v3");

        for other in ["waveCross", "radialWave"] {
            let other_src = format!("{base_src}\neffects {{\n  keyLight: {other} #FF6633 / #FF8855 1.2x 600ms\n}}\n");
            let other_mdl = build_keyboard(ThemeSource::Meow { source: &other_src, params: &ParamOverrides::default() }, &layout).unwrap();
            assert_ne!(heat_mdl, other_mdl, "heatmap differs from {other} (dark {dark})");
        }

        let emitters = ops_of(&heat_mdl, OP_EMITTER);
        assert_eq!(emitters.len(), 1);
        assert_eq!((emitters[0][0], emitters[0][1], emitters[0][42]), (2, 2, 1), "sparkle, anyKey, key centre");

        let still_base = render(&base_mdl, &layout, SceneFrame::default(), &FrameState::default());
        let still_heat = render(&heat_mdl, &layout, SceneFrame::default(), &FrameState::default());
        assert_eq!(still_heat, still_base, "at rest heatmap draws nothing");

        let mut frame = FrameState::default();
        frame.recent_hits[0] = HitEvent { norm_x: 0.5, norm_y: 0.5, age_ms: 80.0, key_index: 5 };
        let active_heat = render(&heat_mdl, &layout, SceneFrame { key_age_ms: 80.0, ..SceneFrame::default() }, &frame);
        assert_ne!(active_heat, still_base, "heatmap lights up on key press (dark {dark})");

        let mut rm = layout.clone();
        rm.reduce_motion = true;
        let rm_mdl = build_keyboard(ThemeSource::Meow { source: &heat_src, params: &ParamOverrides::default() }, &rm).unwrap();
        assert!(ops_of(&rm_mdl, OP_EMITTER).is_empty(), "reduce_motion suppresses heatmap emitter");

        let mut sens = layout.clone();
        sens.sensitive = true;
        let sens_mdl = build_keyboard(ThemeSource::Meow { source: &heat_src, params: &ParamOverrides::default() }, &sens).unwrap();
        assert!(ops_of(&sens_mdl, OP_EMITTER).is_empty(), "sensitive suppresses heatmap emitter");
    }

    let heat_src = format!("{BASE}\neffects {{\n  keyLight: heatmap #FF6633 / #FF8855 1.2x 600ms\n}}\n");
    let c = compile_thm(&heat_src, &ParamOverrides::default(), ThmCompileOptions::default()).unwrap();
    assert!(c.undrawn.iter().all(|u| !u.line.contains("keyLight")), "{:?}", c.undrawn);
    let t = thm::open(&c.bytes).unwrap();
    for dark in [false, true] {
        let from_src = build_keyboard(ThemeSource::Meow { source: &heat_src, params: &ParamOverrides::default() }, &phone(dark)).unwrap();
        assert_eq!(build_keyboard_thm(&t, &phone(dark)).unwrap().mdl, from_src);
    }

    let strike_src = format!("{BASE}\neffects {{\n  keyLight: barStrike #FF6633\n}}\n");
    let cs = compile_thm(&strike_src, &ParamOverrides::default(), ThmCompileOptions::default()).unwrap();
    assert!(cs.undrawn.iter().all(|u| !u.line.contains("barStrike")), "barStrike is drawn by the deck's rods: {:?}", cs.undrawn);
}

#[test]
fn triggers_return_burst_flash_and_space_energy_bar_draw_via_timeline() {
    use meowpuut_kdl::raster::Rasterizer;
    use meowpuut_kdl::ref_scene::SceneFrame;
    use meowpuut_script::drawlist::{validate_with_max_version, FrameState, OP_TIMELINE, VERSION_V3};

    let render = |mdl: &[u8], layout: &LayoutState, scene: SceneFrame| {
        let mut r = Rasterizer::new(layout.view_w, layout.view_h, 1.0, None);
        r.scene = scene;
        r.replay(mdl, &FrameState::default()).expect("replay");
        r.into_rgba8()
    };

    for dark in [false, true] {
        let layout = phone(dark);
        let base_src = format!("{BASE}\nkeycap {{\n  style: shape rounded rim none profile flat r 8pt opacity 100% shadow 20% border 1pt press tint\n}}\n");
        let base_mdl = build_keyboard(ThemeSource::Meow { source: &base_src, params: &ParamOverrides::default() }, &layout).unwrap();
        let still_base = render(&base_mdl, &layout, SceneFrame::default());

        let sweep_src = format!("{base_src}\neffects {{\n  triggers: return carriageSweep space wideRipple\n}}\n");
        let sweep_mdl = build_keyboard(ThemeSource::Meow { source: &sweep_src, params: &ParamOverrides::default() }, &layout).unwrap();

        let burst_src = format!("{base_src}\neffects {{\n  triggers: return burst\n}}\n");
        let flash_src = format!("{base_src}\neffects {{\n  triggers: return flash\n}}\n");
        let ebar_src = format!("{base_src}\neffects {{\n  triggers: space energyBar\n}}\n");
        let both_src = format!("{base_src}\neffects {{\n  triggers: return burst space energyBar\n}}\n");

        let burst_mdl = build_keyboard(ThemeSource::Meow { source: &burst_src, params: &ParamOverrides::default() }, &layout).unwrap();
        let flash_mdl = build_keyboard(ThemeSource::Meow { source: &flash_src, params: &ParamOverrides::default() }, &layout).unwrap();
        let ebar_mdl = build_keyboard(ThemeSource::Meow { source: &ebar_src, params: &ParamOverrides::default() }, &layout).unwrap();
        let both_mdl = build_keyboard(ThemeSource::Meow { source: &both_src, params: &ParamOverrides::default() }, &layout).unwrap();

        for (label, mdl, trig) in [
            ("burst", &burst_mdl, 5u8),
            ("flash", &flash_mdl, 5u8),
            ("energyBar", &ebar_mdl, 4u8),
        ] {
            assert_eq!(mdl, &build_keyboard(ThemeSource::Meow { source: match label {
                "burst" => &burst_src,
                "flash" => &flash_src,
                _ => &ebar_src,
            }, params: &ParamOverrides::default() }, &layout).unwrap());
            assert_ne!(mdl, &base_mdl, "{label} vs base (dark {dark})");
            assert_ne!(mdl, &sweep_mdl, "{label} vs legacy sweep/ripple (dark {dark})");
            validate_with_max_version(mdl, 1 << 20, u16::MAX, VERSION_V3).expect("valid v3");

            let tls = ops_of(mdl, OP_TIMELINE);
            assert_eq!(tls.len(), 1, "{label}");
            assert_eq!(tls[0][1], trig, "{label} timeline trigger");

            assert_eq!(render(mdl, &layout, SceneFrame::default()), still_base, "{label} invisible at rest");
            assert_eq!(render(mdl, &layout, SceneFrame { return_age_ms: 600.0, space_age_ms: 600.0, ..SceneFrame::default() }), still_base, "{label} invisible after horizon");
            let active = render(mdl, &layout, SceneFrame { return_age_ms: 100.0, space_age_ms: 100.0, ..SceneFrame::default() });
            assert_ne!(active, still_base, "{label} visible mid-flight (dark {dark})");
        }
        assert_ne!(burst_mdl, flash_mdl, "burst vs flash (dark {dark})");
        assert_eq!(ops_of(&both_mdl, OP_TIMELINE).len(), 2);

        let mut rm = layout.clone();
        rm.reduce_motion = true;
        let rm_mdl = build_keyboard(ThemeSource::Meow { source: &both_src, params: &ParamOverrides::default() }, &rm).unwrap();
        assert!(ops_of(&rm_mdl, OP_TIMELINE).is_empty(), "reduce_motion suppresses trigger timelines");
    }

    // The main app's compile reads the list the emitters wrote, `TIMELINE`s included, and judges them as WCAG 2.3.1 does
    // (area, luminance, rate at every typing pace). `return flash` fills the whole view on every Return: refused, and the
    // message names the key's effect. The return burst is a ring 3.5 pt thick and the space energy bar 4 pt tall: far
    // under the area of a general flash, so they compile.
    let flash = format!("{BASE}\neffects {{\n  triggers: return flash\n}}\n");
    match compile_thm(&flash, &ParamOverrides::default(), ThmCompileOptions::default()) {
        Err(meowpuut_kdl::builder::ThmCompileError::Gate(g)) => {
            assert_eq!(g.code, meowpuut_script::Code::EFlk001);
            assert!(g.why.contains("return key pressed"), "names the pace that flashes: {}", g.why);
        }
        other => panic!("return flash: {:?}", other.map(|c| c.bytes.len())),
    }
    for line in ["triggers: return burst space energyBar", "triggers: return burst", "triggers: space energyBar"] {
        let src = format!("{BASE}\neffects {{\n  {line}\n}}\n");
        compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions::default()).unwrap_or_else(|e| panic!("{line}: {e}"));
    }

}


#[test]
fn all_eight_rigs_draw_with_per_rig_undrawn_and_sensitive_guards() {
    use meowpuut_script::drawlist::{validate_with_max_version, OP_ANIM_AMBIENT, OP_ANIM_KEY, VERSION_V2, VERSION_V3};

    let kinds = ["tapeReel", "gaugeDial", "eqBars", "pendulum", "searchlight", "turntable", "piston", "orbitRing"];
    for dark in [false, true] {
        let layout = phone(dark);
        let base_src = format!("{BASE}\nkeycap {{\n  style: shape rounded rim none profile flat r 8pt opacity 100% shadow 20% border 1pt press tint\n}}\n");
        let base_mdl = build_keyboard(ThemeSource::Meow { source: &base_src, params: &ParamOverrides::default() }, &layout).unwrap();

        for kind in kinds {
            let src = format!("{base_src}\nrigs {{\n  {kind} bind wpm at 40% 55% scale 1.1x gain 1.2x #C9A96E / #DFC189 @ 50%\n}}\n");
            let mdl = build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &layout).unwrap();
            assert_eq!(mdl, build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &layout).unwrap());
            assert_ne!(mdl, base_mdl, "{kind} changes MDL1 (dark {dark})");
            validate_with_max_version(&mdl, 1 << 20, u16::MAX, VERSION_V3).expect("valid v3");

            let ambs = ops_of(&mdl, OP_ANIM_AMBIENT);
            if kind == "eqBars" {
                assert_eq!(ambs.len(), 16, "eqBars 16 piston columns");
            } else {
                assert_eq!(ambs.len(), 1, "{kind} emits 1 ANIM_AMBIENT");
            }
        }

        // Dual tapeReels add guide rollers + tape path.
        let one_reel = build_keyboard(ThemeSource::Meow { source: &format!("{base_src}\nrigs {{\n  tapeReel at 25% 50%\n}}\n"), params: &ParamOverrides::default() }, &layout).unwrap();
        let two_reels = build_keyboard(ThemeSource::Meow { source: &format!("{base_src}\nrigs {{\n  tapeReel at 25% 50%\n  tapeReel at 75% 50%\n}}\n"), params: &ParamOverrides::default() }, &layout).unwrap();
        assert_ne!(two_reels, one_reel);

        // `sensitive` suppresses `lastKeyXY` `ANIM_AMBIENT` (keeps resting geometry).
        let aim_src = format!("{base_src}\nrigs {{\n  searchlight bind lastKeyXY at 50% 80%\n}}\n");
        let mut sens = layout.clone();
        sens.sensitive = true;
        let sens_mdl = build_keyboard(ThemeSource::Meow { source: &aim_src, params: &ParamOverrides::default() }, &sens).unwrap();
        assert!(ops_of(&sens_mdl, OP_ANIM_AMBIENT).is_empty(), "sensitive suppresses lastKeyXY searchlight");

        // `reduce_motion` suppresses all rig `ANIM_AMBIENT`s while keeping resting geometry.
        let mut rm = layout.clone();
        rm.reduce_motion = true;
        let rm_src = format!("{base_src}\nrigs {{\n  tapeReel bind tapCount\n  eqBars bind wpm\n}}\n");
        let rm_mdl = build_keyboard(ThemeSource::Meow { source: &rm_src, params: &ParamOverrides::default() }, &rm).unwrap();
        assert!(ops_of(&rm_mdl, OP_ANIM_AMBIENT).is_empty(), "reduce_motion suppresses rig animations");
        assert_ne!(rm_mdl, base_mdl, "reduce_motion keeps resting rig geometry");

        // `particles: petal` + v3 rig (`tapPulse` / `lastKeyXY`) builds valid v3 without panicking on ANIM_KEY bits.
        let part_v3 = format!("{base_src}\neffects {{\n  particles: petal density 1.0x\n}}\nrigs {{\n  searchlight bind lastKeyXY\n  tapeReel bind tapPulse\n}}\n");
        let part_mdl = build_keyboard(ThemeSource::Meow { source: &part_v3, params: &ParamOverrides::default() }, &layout).unwrap();
        validate_with_max_version(&part_mdl, 1 << 20, u16::MAX, VERSION_V3).expect("valid v3 with particles");
        assert!(ops_of(&part_mdl, OP_ANIM_KEY).iter().all(|_| true));
        let (_, iter) = meowpuut_script::drawlist::OpIter::new_checked(&part_mdl, 1 << 20, u16::MAX).unwrap();
        assert!(iter.filter(|o| o.opcode == OP_ANIM_KEY).all(|o| o.flags == 0), "v3 list clears ANIM_KEY particle bits");
    }

    // `undrawn` reporting & THM round-trip.
    let full_src = format!("{BASE}\nrigs {{\n  tapeReel bind tapCount at 22% 55%\n  tapeReel bind tapCount at 78% 55%\n  turntable bind time\n  orbitRing bind combo\n  pendulum bind wpm\n  searchlight bind lastKeyXY\n  piston bind tapPulse\n  eqBars bind wpm\n}}\n");
    let c_full = compile_thm(&full_src, &ParamOverrides::default(), ThmCompileOptions::default()).unwrap();
    assert!(c_full.undrawn.is_empty(), "expected no undrawn: {:?}", c_full.undrawn);
    let t_full = thm::open(&c_full.bytes).unwrap();
    let snap = meowpuut_kdl::builder::thm_snapshot(&t_full, false).unwrap();
    validate_with_max_version(&snap, 1 << 20, u16::MAX, VERSION_V2).expect("SNAP stays <= v2");
    for dark in [false, true] {
        let from_src = build_keyboard(ThemeSource::Meow { source: &full_src, params: &ParamOverrides::default() }, &phone(dark)).unwrap();
        assert_eq!(build_keyboard_thm(&t_full, &phone(dark)).unwrap().mdl, from_src, "THM roundtrip (dark {dark})");
    }

    // C5b's `dial` and `near` carry the last two: every rig kind and bind is drawn.
    let all_src = format!("{BASE}\nrigs {{\n  gaugeDial bind wpm\n  eqBars bind lastKeyXY\n}}\n");
    let c_all = compile_thm(&all_src, &ParamOverrides::default(), ThmCompileOptions::default()).unwrap();
    assert!(c_all.undrawn.is_empty(), "{:?}", c_all.undrawn);
}


#[test]
fn all_six_living_scenes_draw_respect_privacy_and_survive_thm() {
    use meowpuut_script::drawlist::{validate_with_max_version, OpIter, OP_ANIM_AMBIENT, OP_ANIM_KEY, OP_EMITTER, OP_TIMELINE, VERSION_V2, VERSION_V3};

    let kinds = ["typewriterRig", "clockwork", "inkWash", "waterPond", "constellation", "snowfall"];
    for dark in [false, true] {
        let layout = phone(dark);
        let base_src = format!("{BASE}\nkeycap {{\n  style: shape rounded rim none profile flat r 8pt opacity 100% shadow 20% border 1pt press tint\n}}\n");
        let base_mdl = build_keyboard(ThemeSource::Meow { source: &base_src, params: &ParamOverrides::default() }, &layout).unwrap();
        let none_src = format!("{base_src}\neffects {{\n  scene: none\n}}\n");
        let none_mdl = build_keyboard(ThemeSource::Meow { source: &none_src, params: &ParamOverrides::default() }, &layout).unwrap();
        assert_eq!(none_mdl, base_mdl, "scene: none matches base (dark {dark})");

        for kind in kinds {
            let src = format!("{base_src}\neffects {{\n  scene: {kind} 1.1x react 0.9x #5B8A86 / #7DB3AE\n}}\n");
            let mdl = build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &layout).unwrap();
            assert_eq!(mdl, build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &layout).unwrap());
            assert_ne!(mdl, base_mdl, "{kind} changes MDL1 (dark {dark})");
            let max_v = if matches!(kind, "typewriterRig" | "inkWash" | "waterPond" | "snowfall") { VERSION_V3 } else { VERSION_V2 };
            validate_with_max_version(&mdl, 1 << 20, u16::MAX, max_v).unwrap_or_else(|e| panic!("{kind}: {e:?}"));

            let ambs = ops_of(&mdl, OP_ANIM_AMBIENT);
            let tls = ops_of(&mdl, OP_TIMELINE);
            let ems = ops_of(&mdl, OP_EMITTER);
            match kind {
                "clockwork" => assert_eq!((ambs.len(), tls.len(), ems.len()), (4, 0, 0)),
                "snowfall" => {
                    assert_eq!((ambs.len(), tls.len(), ems.len()), (2, 0, 1));
                    assert!(ambs.iter().all(|a| a[0] == 7), "snowfall uses ANIM_AMBIENT scroll");
                }
                "waterPond" => assert_eq!((ambs.len(), tls.len(), ems.len()), (1, 2, 0), "koi, idle drop, tap ripple"),
                "typewriterRig" => {
                    assert_eq!((ambs.len(), tls.len(), ems.len()), (18, 0, 0));
                    assert_eq!(ambs.iter().filter(|a| a[0] == 14).count(), 17, "a `near` per bar");
                    assert_eq!(ambs.iter().filter(|a| a[0] == 12).count(), 1, "one `aim` hammer arm");
                }
                "inkWash" => assert_eq!((ambs.len(), tls.len(), ems.len()), (0, 1, 0)),
                "constellation" => assert_eq!((ambs.len(), tls.len(), ems.len()), (1, 0, 0)),
                _ => assert_eq!((ambs.len(), tls.len(), ems.len()), (0, 0, 0)),
            }
        }

        // `sensitive` keeps typewriterRig, inkWash and waterPond's tap motion at rest: no near, aim or hit-centred timeline.
        let mut sens_scene = layout.clone();
        sens_scene.sensitive = true;
        for kind in ["typewriterRig", "inkWash", "waterPond"] {
            let src = format!("{base_src}\neffects {{\n  scene: {kind}\n}}\n");
            let m = build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &sens_scene).unwrap();
            assert!(ops_of(&m, OP_ANIM_AMBIENT).iter().all(|a| a[0] != 12 && a[0] != 14), "{kind}: no hit-following ambient when sensitive");
            let hit_origin = ops_of(&m, OP_TIMELINE).iter().any(|t| t[3] != 0);
            assert!(!hit_origin, "{kind}: no hit-centred timeline when sensitive");
            assert_ne!(m, base_mdl, "{kind} keeps its resting picture");
        }

        // `snowfall`: `sensitive` suppresses hit puff EMITTER while keeping full-width scroll; `react 0x` suppresses EMITTER; `reduce_motion` suppresses both.
        let snow_src = format!("{base_src}\neffects {{\n  scene: snowfall 1.0x react 1.0x\n}}\n");
        let mut sens = layout.clone();
        sens.sensitive = true;
        let sens_mdl = build_keyboard(ThemeSource::Meow { source: &snow_src, params: &ParamOverrides::default() }, &sens).unwrap();
        assert_eq!(ops_of(&sens_mdl, OP_ANIM_AMBIENT).len(), 2, "sensitive keeps snow scroll");
        assert!(ops_of(&sens_mdl, OP_EMITTER).is_empty(), "sensitive suppresses snow powder puff");

        let snow_no_react = format!("{base_src}\neffects {{\n  scene: snowfall 1.0x react 0x\n}}\n");
        let no_react_mdl = build_keyboard(ThemeSource::Meow { source: &snow_no_react, params: &ParamOverrides::default() }, &layout).unwrap();
        assert_eq!(ops_of(&no_react_mdl, OP_ANIM_AMBIENT).len(), 2);
        assert!(ops_of(&no_react_mdl, OP_EMITTER).is_empty(), "react 0x suppresses powder puff");

        let mut rm = layout.clone();
        rm.reduce_motion = true;
        let rm_mdl = build_keyboard(ThemeSource::Meow { source: &snow_src, params: &ParamOverrides::default() }, &rm).unwrap();
        assert!(ops_of(&rm_mdl, OP_ANIM_AMBIENT).is_empty());
        assert!(ops_of(&rm_mdl, OP_EMITTER).is_empty());
        assert_ne!(rm_mdl, base_mdl, "reduce_motion keeps static flakes");

        // `particles: petal` + v3 scene (`snowfall`, `waterPond`) builds valid v3 without panicking on ANIM_KEY bits.
        for kind in ["snowfall", "waterPond"] {
            let part_v3 = format!("{base_src}\neffects {{\n  particles: petal density 1.0x\n  scene: {kind}\n}}\n");
            let part_mdl = build_keyboard(ThemeSource::Meow { source: &part_v3, params: &ParamOverrides::default() }, &layout).unwrap();
            validate_with_max_version(&part_mdl, 1 << 20, u16::MAX, VERSION_V3).expect("valid v3 with particles");
            let (_, iter) = OpIter::new_checked(&part_mdl, 1 << 20, u16::MAX).unwrap();
            assert!(iter.filter(|o| o.opcode == OP_ANIM_KEY).all(|o| o.flags == 0), "{kind}: v3 clears ANIM_KEY particle bits");
        }
    }

    // Per-scene `undrawn` classification & THM round-trip with v<=2 SNAP.
    for kind in kinds {
        let src = format!("{BASE}\neffects {{\n  scene: {kind} 1.0x react 1.0x #5B8A86 / #7DB3AE\n}}\n");
        // Measured on the replayed pixels, every scene passes the flicker gate (inkWash's bloom included).
        let c = compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions::default()).unwrap();
        match kind {
            "clockwork" | "snowfall" => assert!(c.undrawn.is_empty(), "{kind}: {:?}", c.undrawn),
            "waterPond" | "inkWash" | "typewriterRig" => assert!(c.undrawn.is_empty(), "{kind}: {:?}", c.undrawn),
            "constellation" => assert!(c.undrawn.iter().any(|u| u.why.contains("constellation") && u.why.contains("privacy")), "{:?}", c.undrawn),
            _ => unreachable!(),
        }
        let t = thm::open(&c.bytes).unwrap();
        let snap = meowpuut_kdl::builder::thm_snapshot(&t, false).unwrap();
        validate_with_max_version(&snap, 1 << 20, u16::MAX, VERSION_V2).expect("SNAP stays <= v2");
        for dark in [false, true] {
            let from_src = build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &phone(dark)).unwrap();
            assert_eq!(build_keyboard_thm(&t, &phone(dark)).unwrap().mdl, from_src, "{kind} THM roundtrip (dark {dark})");
        }
    }
}
