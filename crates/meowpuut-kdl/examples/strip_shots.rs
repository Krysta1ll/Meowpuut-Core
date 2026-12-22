//! A theme's candidate-window pictures as PNG files, and what drawing them costs:
//! `cargo run --release --features strip,png-export --example strip_shots -- <theme.meow> <assets> <out>`.

use std::path::{Path, PathBuf};
use std::time::Instant;

use meowpuut_kdl::builder::strip::{Look, Picture, Plate, StripTheme};
use meowpuut_script::drawlist::SceneEvent;

fn save(p: &Picture, path: &Path) {
    let mut out = Vec::new();
    for v in &p.pixels {
        let a = v >> 24;
        let c = |s: u32| ((v >> s & 255) * 255 + a / 2).checked_div(a).unwrap_or(0) as u8;
        out.extend([c(16), c(8), c(0), a as u8]);
    }
    let mut e = png::Encoder::new(std::fs::File::create(path).expect("out"), p.width, p.height);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().expect("header").write_image_data(&out).expect("pixels");
}

fn timed<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let v = f();
    println!("{what}: {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
    v
}

fn main() {
    let [theme, assets, out] = std::env::args().skip(1).map(PathBuf::from).collect::<Vec<_>>().try_into().expect("theme assets out");
    let source = std::fs::read_to_string(theme).expect("theme");
    let theme = timed("read", || StripTheme::new(&source, |id| std::fs::read(assets.join(id.strip_prefix("img:")?).with_extension("webp")).ok())).expect("theme");
    for dark in [false, true] {
        let look = Look { dark, hour: 12.0, date: (2026, 12, 20), scale: 2.0 };
        let name = |s: &str| out.join(format!("{s}-{}.png", if dark { "dark" } else { "light" }));
        for (plate, w, h, file) in [(Plate::Bar, 420.0, 44.0, "bar"), (Plate::Panel, 412.0, 170.0, "panel"), (Plate::Pill, 62.0, 34.0, "pill"), (Plate::Pill, 98.0, 34.0, "pill-long")] {
            let (picture, stretches) = timed(file, || theme.plate(plate, w, h, look)).expect("plate").expect("drawn");
            println!("{file} stretches: {stretches}");
            save(&picture, &name(file));
        }
        let mut cats = timed("cats", || theme.cats(44.0, look, 0.0)).expect("cats").expect("a cat");
        println!("place {:?}", cats.place);
        save(&timed("cat", || cats.frame(&theme, 0.0)).0, &name("cat"));
        cats.tell(SceneEvent::Down { key: 0, x: 0.0 }, 1000.0);
        cats.tell(SceneEvent::Up { key: 0 }, 1000.0);
        save(&timed("cat typing", || cats.frame(&theme, 1300.0)).0, &name("cat-look"));
        let mut t = 1300.0;
        let mut frames = 0;
        while let Some(wait) = cats.frame(&theme, t).1 {
            t += f64::from(wait).max(33.0);
            frames += 1;
            assert!(t < 120_000.0, "never falls still");
        }
        println!("still after {:.1} s, {frames} frames", t / 1e3);
        save(&cats.frame(&theme, t).0, &name("cat-asleep"));
    }
}
