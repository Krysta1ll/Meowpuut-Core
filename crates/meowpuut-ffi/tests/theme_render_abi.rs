//! Spatial layout ABI against the iOS resolver's expected key styles.
#![cfg(feature = "theme-render")]

use meowpuut_ffi::theme_render::{
    mp_theme_resolve_spatial, MPThemeSpatialKey, MPThemeSpatialResult, MPThemeSpatialStyle,
};

#[test]
#[allow(unsafe_code)]
fn spatial_batch_matches_the_ios_split_hands_reference() {
    let style = MPThemeSpatialStyle {
        gradient_mode: 3,
        zone_rule: 2,
        hand_drawn: 2,
        light_count: 2,
        dark_count: 2,
        light_stops: [0x101010, 0xEFEFEF, 0, 0],
        dark_stops: [0x101028, 0x90A0B0, 0, 0],
        light_zone_fill: 0xFF7010,
        dark_zone_fill: 0x201010,
        gradient_strength: -1.0,
        jitter_angle: 1.8,
        jitter_radius: 3.0,
    };
    let mut keys = [
        (b"a".as_slice(), 0, 0, 0.05, 0.125, 1),
        (b"p".as_slice(), 0, 9, 0.95, 0.125, 1),
        (b"space".as_slice(), 3, 3, 0.50, 0.875, 0),
    ]
    .map(|(id, row, col, norm_x, norm_y, is_character)| MPThemeSpatialKey {
        id: id.as_ptr(),
        id_len: id.len(),
        norm_x,
        norm_y,
        row,
        col,
        base_fill: 0xFFFFFF,
        base_text: 0xA0A0A0,
        is_character,
    });
    let mut output: [MPThemeSpatialResult; 3] = std::array::from_fn(|_| Default::default());
    for (dark, expected) in [
        (0, [(0xDF7025, 0xFAF9FC), (0xC3C3C3, 0x6A6A6C), (0xD9D9D9, 0x777779)]),
        (1, [(0x302427, 0xA0A0A0), (0x9BA1AE, 0xFAF9FC), (0xC1C5CD, 0x6A6A6C)]),
    ] {
        // SAFETY: both arrays have the given length, the key IDs are static,
        // and the output array does not overlap the inputs.
        let rc = unsafe {
            mp_theme_resolve_spatial(&style, dark, keys.as_ptr(), keys.len(), output.as_mut_ptr())
        };
        assert_eq!(rc, 0);
        assert_eq!(output.each_ref().map(|style| (style.fill, style.text)), expected);
        for (key, (angle, radius)) in output.iter().zip([
            (0.29528953994048995, 0.38265049210345614),
            (1.6269626916914623, -0.40526436255436016),
            (-0.2313239642938888, -0.9085374227512018),
        ]) {
            assert!((key.jitter_degrees - angle).abs() < 1e-12);
            assert!((key.radius_delta - radius).abs() < 1e-12);
            assert_eq!(key.hand_drawn, 2);
        }
    }

    keys[1].norm_x = f64::NAN;
    output[0].fill = 0x123456;
    // SAFETY: as above, all pointers and lengths are valid and disjoint.
    let rc = unsafe {
        mp_theme_resolve_spatial(&style, 1, keys.as_ptr(), keys.len(), output.as_mut_ptr())
    };
    assert_eq!(rc, -1);
    assert_eq!(output[0].fill, 0x123456);
}
