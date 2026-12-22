//! Web 字景 scenes 13–15 (河口長卷、縱谷茶徑、晨渡) through the unified registry (see `common`).

mod common;

#[test]
fn scenes_check_validate_and_keep_moving() {
    common::scenes_check_validate_and_move(&["12_estuary_scroll", "13_rift_valley", "14_dawn_ferry"], "ZIJING_W1_RENDERS");
}

/// Regression: view evaluation drew `scheme(light, dark)` colours as transparent.
#[test]
fn scheme_colours_draw_the_active_appearance() {
    use meowpuut_kdl::eval_view_to_mdl1;
    use meowpuut_kdl::raster::rasterize_rgba;
    use meowpuut_script::drawlist::view_eval::ViewEnv;
    use meowpuut_script::drawlist::FrameState;
    use meowpuut_script::ParamOverrides;
    let src = "@meow 8.0 for deco.wallpaper\nlet cA = scheme(#FF0000, #00FF00)\nview {\n  draw.rect(0, 0, 4, 4, cA)\n}\n";
    for (dark, want) in [(false, [255, 0, 0, 255]), (true, [0, 255, 0, 255])] {
        let env = ViewEnv { box_w: 4.0, box_h: 4.0, dark, ..ViewEnv::default() };
        let mdl = eval_view_to_mdl1(src, None, &ParamOverrides::default(), None, &env).expect("eval");
        let (_, _, px) = rasterize_rgba(&mdl, &FrameState::default(), 1.0).expect("raster");
        assert_eq!(px[0..4], want, "dark={dark}");
    }
}
