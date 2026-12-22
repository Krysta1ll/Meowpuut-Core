//! `ref-raster-pixel-legend-missing-glyphs`: a pixel-font `TEXT` draws the codepoints the `MPGT` table lacks from the
//! bundled pixel fonts (1-bit, 12 px) instead of skipping them; and `TEXT.family` 2 is the serif face.

use std::rc::Rc;

use meowpuut_kdl::raster::Rasterizer;
use meowpuut_kdl::ref_font::{PixelFaces, RefFonts};
use meowpuut_script::drawlist::{BudgetCfg, Encoder, FrameState};

fn faces() -> Option<PixelFaces> {
    match PixelFaces::load_default() {
        Ok(f) => Some(f),
        Err(e) => {
            eprintln!("SKIPPED: {e}");
            None
        }
    }
}

/// Ink pixels of `text` (pixel font, 24 pt, white on black) in a 120 x 40 view, and what the raster reports missing.
fn draw(text: &str, faces: Option<&Rc<PixelFaces>>) -> (usize, Vec<u32>) {
    let mut e = Encoder::new(120.0, 40.0, BudgetCfg::KEYBOARD_THEME);
    e.clear(0x0000_00FF);
    assert!(e.text(text, 4.0, 8.0, 24.0, 0xFFFF_FFFF, 0, 2, 1, 4, true));
    let mut r = Rasterizer::new(120.0, 40.0, 1.0, None);
    if let Some(f) = faces {
        r.set_pixel_faces(Rc::clone(f));
    }
    r.replay(&e.finish(), &FrameState::default()).expect("valid list");
    let missing = r.missing_pixel_glyphs.clone();
    let ink = r.into_rgba8().chunks(4).filter(|p| p[0] > 0).count();
    (ink, missing)
}

#[test]
fn glyphs_the_mpgt_table_lacks_come_from_the_pixel_fonts() {
    let Some(f) = faces() else { return };
    let f = Rc::new(f);
    // 符號 / 選詞 / 確認: the legends the dev diary names.
    for text in ["符號", "選詞", "確認"] {
        let (bare, missing) = draw(text, None);
        let (with, none_missing) = draw(text, Some(&f));
        assert!(none_missing.is_empty(), "{text}: {none_missing:?}");
        assert!(with > bare + 40, "{text}: {with} ink pixels with the fonts vs {bare} without ({missing:?} missing)");
    }
    assert_eq!(draw("符", None).1, ['符' as u32]);
    // Pixel art stays 1-bit: every ink pixel is full white.
    let mut e = Encoder::new(120.0, 40.0, BudgetCfg::KEYBOARD_THEME);
    e.clear(0x0000_00FF);
    assert!(e.text("符號", 4.0, 8.0, 24.0, 0xFFFF_FFFF, 0, 2, 1, 4, true));
    let mut r = Rasterizer::new(120.0, 40.0, 1.0, None);
    r.set_pixel_faces(Rc::clone(&f));
    r.replay(&e.finish(), &FrameState::default()).expect("valid list");
    assert!(r.into_rgba8().chunks(4).all(|p| p[0] == 0 || p[0] == 255));
}

#[test]
fn a_codepoint_in_neither_pixel_font_is_reported_not_faked() {
    let Some(f) = faces() else { return };
    let (ink, missing) = draw("\u{1F63A}", Some(&Rc::new(f)));
    assert_eq!((ink, missing), (0, vec![0x1F63A]));
}

#[test]
fn the_serif_family_is_new_york_not_the_system_face() {
    let Ok(fonts) = RefFonts::load_macos() else {
        eprintln!("SKIPPED: the macOS system fonts are not on this machine");
        return;
    };
    let (system, serif) = (fonts.width(0, 1, "Hamburgefonstiv", 20.0), fonts.width(2, 1, "Hamburgefonstiv", 20.0));
    assert!((system - serif).abs() > 1.0, "serif {serif} vs system {system}");
}
