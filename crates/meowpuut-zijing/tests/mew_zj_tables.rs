//! The Mew canvas's 字景 tables (`meowpuut_script::zj`, CANVAS-LIMITS G-2/G-5) are copies:
//! these tests hold them to the 字景 palette and the glyph crate's pools.

use meowpuut_glyph::pools::{ORDER, SETTLED_HANZI};
use meowpuut_script::zj::{colour, POOLS, POOL_NAMES};
use meowpuut_zijing::{Hue, Palette, PaletteMode};

#[test]
fn zj_colours_are_the_srgb8_palette() {
    let rgba = |rgb: u32| (rgb << 8) | 0xFF;
    for (dark, suffix) in [(false, ""), (true, "Night")] {
        let p = Palette::new(PaletteMode::Srgb8, dark, true);
        for (name, rgb) in [("paper", p.paper), ("ink", p.ink), ("red", p.red)] {
            assert_eq!(colour(&format!("{name}{suffix}")), Some(rgba(rgb)), "{name}{suffix}");
        }
        let hues = [
            ("green", Hue::Green),
            ("blue", Hue::Blue),
            ("rose", Hue::Pink),
            ("gold", Hue::Gold),
            ("orange", Hue::Orange),
            ("ice", Hue::Ice),
            ("cyan", Hue::Cyan),
            ("magenta", Hue::Magenta),
            ("ochre", Hue::Ochre),
        ];
        for (name, hue) in hues {
            assert_eq!(colour(&format!("{name}{suffix}")), Some(rgba(hue.rgb(dark, PaletteMode::Srgb8))), "{name}{suffix}");
        }
    }
}

#[test]
fn glyph_row_pools_are_the_decorative_pools_without_decision_11() {
    let decorative: Vec<(&str, String)> = ORDER
        .iter()
        .filter(|(name, _)| !matches!(*name, "bopo" | "pinyin" | "hira" | "kata"))
        .map(|(name, glyphs)| (*name, glyphs.chars().filter(|c| !SETTLED_HANZI.contains(c)).collect()))
        .collect();
    let ours: Vec<(&str, String)> = POOLS.iter().map(|(n, g)| (*n, (*g).to_string())).collect();
    assert_eq!(ours, decorative);
    assert_eq!(POOL_NAMES, POOLS.iter().map(|p| p.0).collect::<Vec<_>>());
}
