//! G-07 golden images: one `PARTICLES` op per shape on the Rust reference rasterizer.
//! `MEW_BLESS=1` rewrites `tests/goldens/particles_*.png`.

use std::path::PathBuf;

use meowpuut_kdl::raster::{ParticleTexture, Rasterizer};
use meowpuut_script::drawlist::{
    particle_color, unpack_rgba, BlendMode, BudgetCfg, Encoder, FrameState, Particle, ParticleShape,
};

const COLOR0: u32 = 0xFF80_20FF;
const COLOR1: u32 = 0x2040_E0FF;
const W: u32 = 96;
const H: u32 = 32;

/// A 4 × 4 checker with a transparent corner.
fn texture() -> ParticleTexture {
    let mut rgba = Vec::new();
    for y in 0..4 {
        for x in 0..4 {
            let v = if (x + y) % 2 == 0 { 255 } else { 128 };
            let a = if x == 3 && y == 0 { 0 } else { 255 };
            rgba.extend_from_slice(&[v, v, v, a]);
        }
    }
    ParticleTexture { width: 4, height: 4, rgba }
}

fn render(shape: ParticleShape) -> Vec<u8> {
    let pool: Vec<Particle> = (0..5)
        .map(|i| Particle { x: 10.0 + 18.0 * i as f32, y: 16.0, size: 8.0, t: i as f32 / 4.0 })
        .collect();
    let mut enc = Encoder::new(W as f32, H as f32, BudgetCfg::KEYBOARD_THEME);
    assert!(enc.clear(0x1010_18FF));
    assert!(enc.particles(shape, 0, Some(BlendMode::SrcOver), COLOR0, COLOR1, &pool));
    let mdl = enc.finish();
    let mut raster = Rasterizer::new(W as f32, H as f32, 1.0, None);
    if matches!(shape, ParticleShape::Sprite | ParticleShape::Image) {
        raster.set_particle_texture(shape, 0, texture());
    }
    raster.replay(&mdl, &FrameState::default()).unwrap();
    raster.into_rgba8()
}

fn golden(name: &str, rgba: &[u8]) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/goldens/particles_{name}.png"));
    if std::env::var_os("MEW_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = std::fs::File::create(&path).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), W, H);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(rgba).unwrap();
    }
    let file = std::io::BufReader::new(std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())));
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut want = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut want).unwrap();
    assert_eq!(want.len(), rgba.len(), "{name}: size");
    let worst = want.iter().zip(rgba).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(worst <= 1, "{name}: differs from the golden by {worst}");
}

fn pixel(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let at = ((y * W + x) * 4) as usize;
    rgba[at..at + 4].try_into().unwrap()
}

#[test]
fn golden_image_per_shape_with_the_mix_srgb_ramp() {
    for (name, shape) in [
        ("circle", ParticleShape::Circle),
        ("square", ParticleShape::Square),
        ("sprite", ParticleShape::Sprite),
        ("image", ParticleShape::Image),
    ] {
        let rgba = render(shape);
        golden(name, &rgba);
        if matches!(shape, ParticleShape::Circle | ParticleShape::Square) {
            for i in 0..5 {
                let want = unpack_rgba(particle_color(COLOR0, COLOR1, i as f32 / 4.0));
                let got = pixel(&rgba, 10 + 18 * i, 16);
                assert!(got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1), "{name} {i}: {got:?} != {want:?}");
            }
        }
    }
}
