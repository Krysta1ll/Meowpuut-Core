//! Renders one frame of 字景 with the pixel renderer and writes it as a PNG, to hold against the
//! browser prototype (`design-preview/glyph-scenes.html?scene=N&shot&level=L&pos=P[&dark][&deep]`).
//!
//! ```sh
//! cargo run -p meowpuut-glyph --example render_scene -- --scene 0 --level 2 --pos 500 --k 2 --out /tmp/s0.png
//!     [--dark] [--deep] [--points] [--legends]
//! ```
//!
//! `--points` sets the type by points ([`TypeScale::Points`]) instead of device pixels (the default);
//! `--legends` draws the letter keys' legends over it in the pixel type, cut out of the sun or moon.
//! The keyboard is the prototype's (393 × 298 points, fourteen points of sky inside it). Prints what
//! the canvas counted and the sizes the model asked the type to be.

use std::collections::BTreeMap;
use std::io::BufWriter;

use meowpuut_glyph::raster::{Canvas, DiscCut, TypeScale};
use meowpuut_glyph::{seam, Colors, DisplayList, DrawOp, Engine, Layout, Pools};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let num = |flag: &str, def: i64| arg(flag).and_then(|v| v.parse::<i64>().ok()).unwrap_or(def);
    let scene = num("--scene", 0).max(0) as usize;
    let level = num("--level", 2) as i32;
    let pos = num("--pos", 500);
    let k = num("--k", 1).clamp(1, 16) as u32;
    let dark = has("--dark");
    let out = arg("--out").unwrap_or_else(|| format!("scene{scene}-k{k}.png"));

    let layout = Layout { skyline_floor: 0.0, inset: seam::INSET, lift: seam::LIFT, ..Layout::new(393.0, 298.0, &[109.0, 163.0, 217.0, 271.0], 32.0, 57.0, 34.0, 46.0) };
    let mut e = Engine::new(Pools::default());
    e.configure(dark, level, false, false, false);
    e.set_deep(has("--deep"));
    e.set_layout(&layout);
    e.force(Some(scene));
    e.restore(pos, true);
    e.hold(Some(1.0));
    e.prime(4);

    let mut list = DisplayList::new();
    let tear = e.draw_scene(&mut list);
    if has("--deep") {
        e.draw_near(&mut list, false);
    }
    let mut canvas = Canvas::new(layout.width as u32, layout.height as u32, k);
    if has("--points") {
        canvas.type_scale = TypeScale::Points;
    }
    canvas.replay(&list);
    if let Some(t) = &tear {
        canvas.apply_tear(t);
    }
    if has("--legends") {
        let colors = Colors::of(dark);
        let crescent = e.scape.preset().sky.disc.is_some_and(|d| d.crescent);
        let cut = e.disc().and_then(|d| DiscCut::new(&d, colors, dark, crescent));
        let key = layout.width / 10.0;
        for (row, (letters, indent)) in [("qwertyuiop", 0.0), ("asdfghjkl", 0.5), ("zxcvbnm", 1.5)].iter().enumerate() {
            for (n, ch) in letters.chars().enumerate() {
                let x = (indent + n as f64 + 0.5) * key;
                canvas.key_type(ch, x, layout.row_centers[row], 24, colors.ink, Some(colors.paper), cut.as_ref());
            }
        }
    }

    let file = std::fs::File::create(&out)?;
    let mut enc = png::Encoder::new(BufWriter::new(file), canvas.width, canvas.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&canvas.to_rgba8())?;

    let mut sizes: BTreeMap<i32, u64> = BTreeMap::new();
    for op in &list.ops {
        if let DrawOp::Text { size, .. } = *op {
            *sizes.entry(size).or_default() += 1;
        }
    }
    println!("{out}: {}x{} at k={k}, place {} ({})", canvas.width, canvas.height, e.scape.scene_name(), if has("--deep") { "deep" } else { "flat" });
    println!("  {:?}", canvas.stats);
    println!("  type sizes asked (points: count): {sizes:?}");
    Ok(())
}
