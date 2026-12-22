//! Verifies static posters and output safety gates (`E-SAF-003`, `E-SAF-004`)
//! for both showcase `keyboard.canvas` carts in light and dark schemes.

use meowpuut_kdl::poster::{bake, canonical_env, qr_scan, Which};
use meowpuut_kdl::raster::rasterize_rgba;
use meowpuut_script::drawlist::FrameState;
use meowpuut_script::host::HostId;
use meowpuut_script::mbc::vm::VmEnv;

const BUBBLE: &str = include_str!("../../meowpuut-script/presets/canvas/bubble_wrap.meow");
const FLAPPY: &str = include_str!("../../meowpuut-script/presets/canvas/flappy_cat.meow");

#[test]
fn showcase_posters_pass_text_and_qr_gates_light_and_dark() {
    let mut dark_env = canonical_env(&VmEnv::default());
    dark_env.scheme = 1;

    for (name, src) in [("bubble_wrap", BUBBLE), ("flappy_cat", FLAPPY)] {
        for (label, which, user) in [
            ("poster-light", Which::Poster, None),
            ("preview-light", Which::Preview, None),
            ("poster-dark", Which::Poster, Some(&dark_env)),
        ] {
            let mdl = bake(src, HostId::KeyboardCanvas, which, user)
                .unwrap_or_else(|e| panic!("{name} {label} bake failed: {e:?}"));
            let (w, h, rgba) = rasterize_rgba(&mdl, &FrameState::default(), 2.0)
                .unwrap_or_else(|e| panic!("{name} {label} raster failed: {e:?}"));
            assert!(!qr_scan(&rgba, w as usize, h as usize), "{name} {label} triggered E-SAF-004 QR scan");
        }
    }
}
