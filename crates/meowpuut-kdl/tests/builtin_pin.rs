//! The built-in skins' lists, pinned to their bytes: light and dark at rest, and 字景 over one second at 12 Hz. A fix
//! that is meant to change a built-in skin changes its pin in the same commit, with the reason.

use meowpuut_kdl::builder::{build_keyboard, LayoutState, ThemeSource};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};

fn fnv(h: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(h, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn phone(dark: bool, clock_ms: f32) -> LayoutState {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle capture"), dark);
    idle_bar(&mut l);
    l.clock_ms = clock_ms;
    l
}

#[test]
fn the_built_in_skins_are_byte_for_byte_as_before() {
    let mut now = Vec::new();
    for skin in ["current", "classic", "centenary", "pixel"] {
        let mut h = 0xcbf2_9ce4_8422_2325;
        for dark in [false, true] {
            h = fnv(h, &build_keyboard(ThemeSource::Builtin(skin), &phone(dark, 0.0)).expect("build"));
        }
        now.push((skin, h));
    }
    let mut h = 0xcbf2_9ce4_8422_2325;
    for dark in [false, true] {
        for tick in 0..=12 {
            h = fnv(h, &build_keyboard(ThemeSource::Builtin("glyph"), &phone(dark, tick as f32 * 1000.0 / 12.0)).expect("build"));
        }
    }
    now.push(("glyph", h));
    // Recorded after merging feature/mew-skin-showcase (MDL1 v3 wire header) + feature/mew-c7c. `current` and
    // `centenary` again after perched cats are judged by what shows of them, not their canvas: on this phone the room
    // above the glass sizes them down, so their canvases' clear tops were past the view's edge and Core moved both cats
    // to free seats at the view's top (米米莫 over the middle of the bar); they sit on the glass's ends again. `classic`
    // again after edge cats are judged by what shows of them: 莫莫's seat was over the status cell running under his
    // chin, so he sat on a free seat; he is at the glass's right end again, and 米米莫's head is drawn with the cats.
    let pinned: [(&str, u64); 5] = [
        ("current", 0xdf45_1d6c_951d_a18d),
        ("classic", 0x023b_ec38_bff7_6034),
        ("centenary", 0xfef7_581f_1f0f_d8ba),
        ("pixel", 0xcbed_f876_b958_c169),
        ("glyph", 0xf806_9d6f_8cde_32e1),
    ];
    assert_eq!(now, pinned, "a built-in skin moved: {now:#x?}");
}
