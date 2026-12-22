use meowpuut_kdl::builder::{build_keyboard, LayoutState, ThemeSource};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::raster::Rasterizer;
use meowpuut_script::drawlist::FrameState;

fn main() {
    let mut l: LayoutState = layout_from_capture(&capture("iphone-17-pro-max", "idle").unwrap(), false);
    idle_bar(&mut l);
    for (sc, skin) in [0.12f32, 0.5, 1.0].into_iter().flat_map(|s| ["current", "pixel", "classic"].map(move |k| (s, k))) {
        let mdl = build_keyboard(ThemeSource::Builtin(skin), &l).unwrap();
        let t = std::time::Instant::now();
        for _ in 0..10 {
            let mut r = Rasterizer::new(l.view_w, l.view_h, sc, None);
            r.replay(&mdl, &FrameState::default()).unwrap();
        }
        let mut r = Rasterizer::new(l.view_w, l.view_h, sc, None);
        r.replay(&mdl, &FrameState::default()).unwrap();
        println!("scale {sc} {skin}: {} bytes, {:?} per frame, {} work units", mdl.len(), t.elapsed() / 10, r.work());
    }
}
