//! G-06 16-mode Rust reference rasterizer golden verification (`CANVAS.md` §8.6).

use meowpuut_kdl::raster::Rasterizer;
use meowpuut_script::drawlist::{
    validate, validate_with_max_version, BlendMode, BudgetCfg, Encoder, FrameState, ValidateError,
    VERSION, VERSION_V2,
};

#[test]
fn rasterizer_replays_all_16_blend_modes_matching_normative_formula() {
    // 16 swatches side by side (16 x 8 = 128 x 8 pt @ scale 1.0).
    let mut enc = Encoder::new(128.0, 8.0, BudgetCfg::KEYBOARD_THEME);
    let dst_col = 0x6633_CCFFu32; // (0.4, 0.2, 0.8, 1.0)
    let src_col = 0x99CC_40CCu32; // straight (0.6, 0.8, ~0.251, 0.8)
    assert!(enc.clear(dst_col));
    for (i, mode) in BlendMode::ALL.iter().enumerate() {
        let x = (i as f32) * 8.0;
        assert!(enc.push());
        assert!(enc.blend_mode(*mode));
        assert!(enc.rect(x, 0.0, 8.0, 8.0, src_col, Default::default()));
        assert!(enc.pop());
    }
    let mdl = enc.finish();
    assert_eq!(validate(&mdl, 64 * 1024, 256).unwrap().version, VERSION_V2);
    assert_eq!(
        validate_with_max_version(&mdl, 64 * 1024, 256, VERSION),
        Err(ValidateError::UnsupportedVersion(VERSION_V2))
    );

    let mut rast = Rasterizer::new(128.0, 8.0, 1.0, None);
    rast.replay(&mdl, &FrameState::default()).unwrap();
    let rgba = rast.into_rgba8();

    let premul = |c: u32| -> [f32; 4] {
        let a = (c & 0xFF) as f32 / 255.0;
        [
            ((c >> 24) & 0xFF) as f32 / 255.0 * a,
            ((c >> 16) & 0xFF) as f32 / 255.0 * a,
            ((c >> 8) & 0xFF) as f32 / 255.0 * a,
            a,
        ]
    };
    let d_pre = premul(dst_col);
    let s_pre = premul(src_col);

    for (i, mode) in BlendMode::ALL.iter().enumerate() {
        let cx = i * 8 + 4;
        let cy = 4;
        let off = (cy * 128 + cx) * 4;
        let got = &rgba[off..off + 4];
        let exp_pre = mode.composite(s_pre, d_pre, 1.0);
        // Rasterizer::to_rgba8 unpremultiplies back to straight RGBA8.
        let exp_a = exp_pre[3].clamp(0.0, 1.0);
        let exp_straight = if exp_a > 1e-5 {
            [
                (exp_pre[0] / exp_a).clamp(0.0, 1.0),
                (exp_pre[1] / exp_a).clamp(0.0, 1.0),
                (exp_pre[2] / exp_a).clamp(0.0, 1.0),
                exp_a,
            ]
        } else {
            [0.0; 4]
        };
        for ch in 0..4 {
            let want = (exp_straight[ch] * 255.0).round() as i32;
            let actual = i32::from(got[ch]);
            assert!(
                (actual - want).abs() <= 1,
                "mode {} ({}) ch {ch}: got {actual}, want {want}",
                *mode as u8,
                mode.name()
            );
        }
    }
}
