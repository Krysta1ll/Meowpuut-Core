//! Draws the 字景 candidate strip ([`meowpuut_glyph::strip`]) as PNGs, to hold against the PC prototype's shots
//! (`design-preview/pc/c-porch/shots/cand-current-{light,dark}@1x.png`, `pixel-current-light@1x.png`), and times
//! each layer.
//!
//! ```sh
//! cargo run --release -p meowpuut-glyph --example bake_glyphs -- --all /tmp/all.bin     # the candidates' type
//! cargo run --release -p meowpuut-glyph --example render_strip -- --out /tmp/strip --text /tmp/all.bin [--level 2]
//! ```
//!
//! The words are the platform's to draw; here they stand in for it, set from a glyph table that has them (`--text`, a
//! table `bake_glyphs --all` writes; without it, the crate's own table, which lacks most of them) at the pens and in
//! the colours [`Strip::cells`] gives. Release builds print the time each layer takes.

use std::io::BufWriter;
use std::path::PathBuf;
use std::time::Instant;

use meowpuut_glyph::glyphs::GlyphTable;
use meowpuut_glyph::raster::Canvas;
use meowpuut_glyph::strip::{self, CellIn, Strip};
use meowpuut_glyph::{Key, Pools};

const NIHAO: [&str; 7] = ["你好", "妳好", "你好呀", "擬好", "你", "妳", "泥"];
const NIHAO_MORE: [&str; 12] = ["你好", "妳好", "你好呀", "擬好", "你", "妳", "泥", "尼", "擬", "逆", "倪", "膩"];
const SUSHI: [&str; 7] = ["蘇軾", "素食", "寿司*", "速食", "俗世", "宿世", "蘇"];

/// How wide the platform measures `text` at 12 px: the sum of its advances.
fn measure(t: &GlyphTable, text: &str) -> f64 {
    text.chars().map(|ch| t.get(ch).map_or(12.0, |g| f64::from(g.advance))).sum()
}

fn cells_of(t: &GlyphTable, words: &[&str]) -> Vec<CellIn> {
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let jp = w.ends_with('*');
            CellIn { number: measure(t, &(i + 1).to_string()), text: measure(t, w.trim_end_matches('*')), paw: if jp { strip::PAW_W } else { 0.0 } }
        })
        .collect()
}

/// What the platform does: its text on top, at the cells' pens and in their colours.
fn words(c: &mut Canvas, s: &Strip, words: &[&str]) {
    for (i, cell) in s.cells().iter().enumerate() {
        let mut put = |text: &str, x: f64, ink: u32| {
            let mut pen = x;
            for ch in text.chars() {
                let adv = c.glyphs().get(ch).map_or(12.0, |g| f64::from(g.advance));
                c.key_type(ch, pen + adv / 2.0, cell.y, 12, ink, cell.halo, None);
                pen += adv;
            }
        };
        put(&(i + 1).to_string(), cell.number_x, cell.number_color);
        put(words.get(i).map_or("", |w| w.trim_end_matches('*')), cell.text_x, cell.text_color);
    }
}

fn save(c: &Canvas, path: &PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(BufWriter::new(file), c.width, c.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&c.to_rgba8())?;
    println!("{}", path.display());
    Ok(())
}

#[derive(Clone, Copy, Default)]
struct Shot {
    dark: bool,
    safe: bool,
    expanded: bool,
    zhuyin: bool,
    game: bool,
    bird: bool,
    step: bool,
    sel: usize,
    k: u32,
    level: i32,
}

fn strip_for(t: &GlyphTable, list: &[&str], o: Shot) -> Strip {
    let mut s = Strip::new(Pools::default());
    s.set_theme(o.dark, o.level, false, o.safe);
    s.set_scale(f64::from(o.k));
    s.set_place(Some(1)); // 海, at the prototype's boot (`journey.forced = 1; world.pos = world.target = 60`)
    s.set_distance(60);
    s.set_zhuyin(o.zhuyin);
    s.set_game(o.game);
    s.set_cells(&cells_of(t, list));
    s.expand(o.expanded);
    s.select(o.sel);
    // the shots run six seconds (the type turns twelve times) with the cats just stopped mid-stride
    for _ in 0..66 {
        s.step();
    }
    s.key(Key::Other);
    for _ in 0..if o.bird { 40 } else { 6 } {
        s.step();
    }
    if o.step {
        s.key(Key::Letter); // the cats' step is in the air: the ground has not moved yet
    }
    s
}

fn render(t: &GlyphTable<'static>, list: &[&str], o: Shot) -> Canvas<'static> {
    let mut s = strip_for(t, list, o);
    let (w, h) = s.size();
    let mut c = Canvas::with_table(w as u32, h as u32, s.k(), *t);
    s.draw(strip::ALL_LAYERS, &mut c);
    words(&mut c, &s, list);
    c
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn time(label: &str, n: usize, mut f: impl FnMut()) {
    let runs: Vec<f64> = (0..n)
        .map(|_| {
            let t0 = Instant::now();
            f();
            t0.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    println!("  {label:<44} {:>7.3} ms (median of {n})", median(runs));
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let out = PathBuf::from(arg("--out").unwrap_or_else(|| "strip-shots".into()));
    std::fs::create_dir_all(&out)?;
    let data: &'static [u8] = match arg("--text") {
        Some(p) => Box::leak(std::fs::read(p)?.into_boxed_slice()),
        None => meowpuut_glyph::glyphs::BUILTIN,
    };
    let t = GlyphTable::parse(data)?;
    // the prototype's shots are at its default level, 完整 (2)
    let level = arg("--level").and_then(|v| v.parse().ok()).unwrap_or(2);

    for k in [1, 2] {
        let base = Shot { k, level, ..Shot::default() };
        save(&render(&t, &NIHAO, base), &out.join(format!("strip-light-k{k}.png")))?;
        save(&render(&t, &NIHAO, Shot { dark: true, ..base }), &out.join(format!("strip-dark-k{k}.png")))?;
        save(&render(&t, &NIHAO, Shot { safe: true, ..base }), &out.join(format!("strip-safe-k{k}.png")))?;
        save(&render(&t, &NIHAO_MORE, Shot { expanded: true, sel: 5, ..base }), &out.join(format!("strip-expanded-light-k{k}.png")))?;
        save(&render(&t, &NIHAO_MORE, Shot { expanded: true, sel: 5, dark: true, ..base }), &out.join(format!("strip-expanded-dark-k{k}.png")))?;
        save(&render(&t, &NIHAO, Shot { game: true, ..base }), &out.join(format!("strip-game-light-k{k}.png")))?;
        save(&render(&t, &NIHAO, Shot { game: true, dark: true, ..base }), &out.join(format!("strip-game-dark-k{k}.png")))?;
    }
    save(&render(&t, &SUSHI, Shot { k: 1, sel: 2, level, ..Shot::default() }), &out.join("strip-sushi-k1.png"))?;
    save(&render(&t, &SUSHI, Shot { k: 2, sel: 3, bird: true, level, ..Shot::default() }), &out.join("strip-bird-k2.png"))?;
    save(&render(&t, &NIHAO, Shot { k: 1, zhuyin: true, level, ..Shot::default() }), &out.join("strip-zhuyin-k1.png"))?;
    save(&render(&t, &NIHAO, Shot { k: 2, step: true, level, ..Shot::default() }), &out.join("strip-step-k2.png"))?;
    save(&render(&t, &[], Shot { k: 1, level, ..Shot::default() }), &out.join("strip-empty-k1.png"))?;

    // What each moment costs (meaningful in a release build).
    for k in [1u32, 2] {
        let mut s = strip_for(&t, &NIHAO, Shot { k, level, ..Shot::default() });
        let (w, h) = s.size();
        let (pw, ph) = s.pixel_size();
        println!("{w}x{h} pt, k = {k} ({pw}x{ph} px), {} words:", s.cells().len());
        let mut c = s.canvas();
        time("LAND (the picture)", 41, || {
            c.clear(0);
            s.draw(strip::LAND, &mut c);
        });
        time("OVER (block, light, arrow, frame)", 201, || {
            c.clear(0);
            s.draw(strip::OVER, &mut c);
        });
        time("CATS (two cats, shadows)", 201, || {
            c.clear(0);
            s.draw(strip::CATS, &mut c);
        });
        time("all three", 41, || {
            c.clear(0);
            s.draw(strip::ALL_LAYERS, &mut c);
        });
        time("a key that types: key + dirty + CATS", 201, || {
            s.key(Key::Letter);
            let d = s.dirty();
            c.clear(0);
            s.draw(d & strip::CATS, &mut c);
            s.land(); // (outside the key's path: the foot comes down later)
        });
        time("the foot comes down: key + land + dirty + LAND", 41, || {
            s.key(Key::Letter);
            s.land();
            let d = s.dirty();
            c.clear(0);
            s.draw(d & strip::LAND, &mut c);
        });
        let n = s.cells().len();
        time("← →: select + dirty + OVER + CATS", 201, || {
            let next = (s.selected() + 1) % n;
            s.select(next);
            let d = s.dirty();
            c.clear(0);
            s.draw(d & (strip::OVER | strip::CATS), &mut c);
        });
        let mut atlas = s.canvas();
        time("one frame of the long strip (draw_land_frame)", 41, || {
            atlas.clear(0);
            s.draw_land_frame(3, &mut atlas);
        });
        time("a tick at rest: step + dirty", 201, || {
            let _ = s.step();
        });
    }
    Ok(())
}
