//! The land of every place on one PNG, by day and by night, as the candidate window shows it and as a card of the
//! companion's road: `cargo run -p meowpuut-glyph --example vignettes -- out.png`.
use meowpuut_glyph::vignette::{draw, Act, Vignette};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const K: usize = 2;
    let path = std::env::args().nth(1).ok_or("the PNG to write")?;
    let (w, h) = (1364 * K, 12 * 88 * K);
    let mut sheet = vec![0x80_u8; w * h * 3];
    for place in 0..12 {
        for (x0, dark, hour) in [(0, false, 16.0), (684, true, 21.0)] {
            for (x1, y1, wide, tall, act, walked) in [(2, 2, 500, 50, Act::Rest, 0.0), (2, 56, 160, 30, Act::Step, 400.0), (506, 2, 168, 84, Act::Rest, 900.0)] {
                let mut out = vec![0; wide * tall];
                draw(&Vignette { place, dark, hour, time: 31.0, act, age: 0.0, walked }, &mut out, wide, tall);
                for (i, p) in out.iter().enumerate() {
                    let (x, y) = ((x0 + x1 + i % wide) * K, (place * 88 + y1 + i / wide) * K);
                    for k in 0..K * K {
                        let at = ((y + k / K) * w + x + k % K) * 3;
                        sheet[at..at + 3].copy_from_slice(&p.to_be_bytes()[1..]);
                    }
                }
            }
        }
    }
    let mut png = png::Encoder::new(std::fs::File::create(path)?, u32::try_from(w)?, u32::try_from(h)?);
    png.set_color(png::ColorType::Rgb);
    png.write_header()?.write_image_data(&sheet)?;
    Ok(())
}
