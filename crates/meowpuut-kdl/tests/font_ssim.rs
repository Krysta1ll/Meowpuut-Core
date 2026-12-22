//! C9 acceptance: the zhuyin page and the symbol page at 3×, set from the baked SDF atlas, against CoreText's own
//! drawing of the same font at the same pen positions: SSIM ≥ 0.98. Runs on a Mac with the downloadable PingFang TC
//! (the font `ref_font` reads) and `swift`; elsewhere it says so and passes nothing it did not run.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use meowpuut_glyph::font::{BakeOptions, FontAtlas};
use meowpuut_kdl::builder::{bake_face, standard_codepoints};

const SIZE_PX: f32 = 51.0; // a 17 pt legend at 3×
const CELL_W: usize = 66;
const CELL_H: usize = 80;
const COLS: usize = 10;

fn pingfang() -> Option<PathBuf> {
    for family in std::fs::read_dir("/System/Library/AssetsV2").ok()?.flatten() {
        if !family.file_name().to_string_lossy().starts_with("com_apple_MobileAsset_Font") {
            continue;
        }
        for asset in std::fs::read_dir(family.path()).ok()?.flatten() {
            let candidate = asset.path().join("AssetData/PingFang.ttc");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn face_index(data: &[u8], wanted: &str) -> u32 {
    let count = ttf_parser::fonts_in_collection(data).unwrap_or(1);
    (0..count)
        .find(|&i| {
            ttf_parser::Face::parse(data, i).is_ok_and(|f| {
                f.names().into_iter().any(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME && n.is_unicode() && n.to_string().as_deref() == Some(wanted))
            })
        })
        .unwrap_or_else(|| panic!("no face {wanted}"))
}

/// Mean SSIM over 7×7 windows (stride 1) of two 8-bit images; `ink_only` keeps the windows where either has ink.
fn ssim(a: &[u8], b: &[u8], w: usize, h: usize, ink_only: bool) -> f64 {
    const N: f64 = 49.0;
    let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
    let (mut sum, mut count) = (0.0, 0usize);
    for y in 0..=h - 7 {
        for x in 0..=w - 7 {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for j in 0..7 {
                for i in 0..7 {
                    let (p, q) = (f64::from(a[(y + j) * w + x + i]), f64::from(b[(y + j) * w + x + i]));
                    sa += p;
                    sb += q;
                    saa += p * p;
                    sbb += q * q;
                    sab += p * q;
                }
            }
            if ink_only && sa == 0.0 && sb == 0.0 {
                continue;
            }
            let (ma, mb) = (sa / N, sb / N);
            let (va, vb, cov) = (saa / N - ma * ma, sbb / N - mb * mb, sab / N - ma * mb);
            sum += ((2.0 * ma * mb + c1) * (2.0 * cov + c2)) / ((ma * ma + mb * mb + c1) * (va + vb + c2));
            count += 1;
        }
    }
    sum / count as f64
}

fn page(name: &str, text: &[char], atlas: &FontAtlas, font_path: &Path, ps_name: &str) -> (f64, f64) {
    let rows = text.len().div_ceil(COLS);
    let (w, h) = (COLS * CELL_W, rows * CELL_H);
    let mut ours = vec![0u8; w * h];
    let mut spec = String::new();
    for (n, &c) in text.iter().enumerate() {
        let (col, row) = (n % COLS, n / COLS);
        let s = c.to_string();
        let x = (col * CELL_W) as f32 + (CELL_W as f32 - atlas.width(&s, SIZE_PX)) / 2.0;
        let baseline = (row * CELL_H + 58) as f32;
        atlas.draw(&mut ours, w, h, &s, SIZE_PX, x, baseline);
        spec.push_str(&format!("{} {x} {baseline}\n", u32::from(c)));
    }
    let dir = std::env::temp_dir().join(format!("mew-font-ssim-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (spec_path, out_path) = (dir.join("spec.txt"), dir.join("ref.raw"));
    std::fs::write(&spec_path, spec).unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/font/coretext_ref.swift");
    let status = Command::new("swift")
        .arg(&script)
        .args([font_path.to_str().unwrap(), ps_name, &SIZE_PX.to_string(), &w.to_string(), &h.to_string(), spec_path.to_str().unwrap(), out_path.to_str().unwrap()])
        .status()
        .expect("swift runs");
    assert!(status.success(), "the CoreText reference did not render");
    let reference = std::fs::read(&out_path).unwrap();
    assert_eq!(reference.len(), w * h);
    if std::env::var_os("MEW_FONT_SSIM_DUMP").is_some() {
        let both: Vec<u8> = ours.iter().zip(&reference).flat_map(|(&a, &b)| [a, b, 0]).collect();
        std::fs::write(std::env::temp_dir().join(format!("mew-font-ssim-{name}.rgb")), both).unwrap();
    }
    (ssim(&ours, &reference, w, h, false), ssim(&ours, &reference, w, h, true))
}

#[test]
fn zhuyin_and_symbol_pages_match_coretext() {
    let Some(path) = pingfang().filter(|_| cfg!(target_os = "macos")) else {
        eprintln!("not run: needs macOS with the downloadable PingFang TC");
        return;
    };
    let data = std::fs::read(&path).unwrap();
    let ps_name = "PingFangTC-Regular";
    let index = face_index(&data, ps_name);
    let (baked, missing) = bake_face(&data, index, &standard_codepoints(), BakeOptions::default()).unwrap();
    println!("baked {} glyphs on {} page(s), {} KiB; font lacks {:?}", baked.atlas.glyphs.len(), baked.atlas.pages.len(), baked.section.len() / 1024, missing);
    let atlas = FontAtlas::parse(&baked.section).unwrap();

    let zhuyin: Vec<char> = (0x3105u32..=0x3129).chain([0x02C9, 0x02CA, 0x02C7, 0x02CB, 0x02D9]).filter_map(char::from_u32).collect();
    let symbols_set: BTreeSet<u32> = standard_codepoints().into_iter().filter(|c| !(0x3105..=0x312F).contains(c) && !(0x41..=0x5A).contains(c) && !(0x61..=0x7A).contains(c)).collect();
    let symbols: Vec<char> = symbols_set.into_iter().filter(|&c| c > 0x20 && !missing.contains(&c)).filter_map(char::from_u32).collect();

    for (name, text) in [("zhuyin", zhuyin), ("symbols", symbols)] {
        let text: Vec<char> = text.into_iter().filter(|&c| atlas.glyph(u32::from(c)).is_some()).collect();
        let (whole, ink) = page(name, &text, &atlas, &path, ps_name);
        println!("{name}: {} glyphs, SSIM {whole:.4} (windows with ink {ink:.4})", text.len());
        assert!(whole >= 0.98, "{name}: SSIM {whole:.4} < 0.98 (ink windows {ink:.4})");
    }
}
