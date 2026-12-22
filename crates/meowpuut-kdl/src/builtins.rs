//! First-party `@meow 8.0 for keyboard.theme` scripts for all five built-in skins
//! (`Meowpuut-Core/skins/builtin/<id>.meow`).
//!
//! Every built-in skin goes through `meowpuut_script::bake_theme_for_kdl` and the same
//! `MDL1` builder as user/AI `@meow 8.0` scripts — zero native-only powers.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltinSkin {
    pub id: &'static str,
    pub path: &'static str,
    pub source: &'static str,
    /// Declares `params { palette: … }`, which the host fills from the 候選配色 setting.
    pub candidate_palette: bool,
}

pub const BUILTIN_CURRENT: &str = include_str!("../../../skins/builtin/current.meow");
pub const BUILTIN_CLASSIC: &str = include_str!("../../../skins/builtin/classic.meow");
pub const BUILTIN_PIXEL: &str = include_str!("../../../skins/builtin/pixel.meow");
pub const BUILTIN_CENTENARY: &str = include_str!("../../../skins/builtin/centenary.meow");
pub const BUILTIN_GLYPH: &str = include_str!("../../../skins/builtin/glyph.meow");

pub const BUILTINS: [BuiltinSkin; 5] = [
    BuiltinSkin { id: "current", path: "skins/builtin/current.meow", source: BUILTIN_CURRENT, candidate_palette: true },
    BuiltinSkin { id: "classic", path: "skins/builtin/classic.meow", source: BUILTIN_CLASSIC, candidate_palette: true },
    BuiltinSkin { id: "pixel", path: "skins/builtin/pixel.meow", source: BUILTIN_PIXEL, candidate_palette: true },
    BuiltinSkin { id: "centenary", path: "skins/builtin/centenary.meow", source: BUILTIN_CENTENARY, candidate_palette: false },
    BuiltinSkin { id: "glyph", path: "skins/builtin/glyph.meow", source: BUILTIN_GLYPH, candidate_palette: false },
];

pub fn builtin(skin_id: &str) -> Option<&'static BuiltinSkin> {
    BUILTINS.iter().find(|b| b.id == skin_id)
}

pub fn builtin_meow_source(skin_id: &str) -> Option<&'static str> {
    builtin(skin_id).map(|b| b.source)
}

/// Maps `MKDLayoutState.palette_index` (`CandidatePalette` ordinal `0..=5`) to the `palette`
/// enum choice declared in `current.meow`, `classic.meow`, and `pixel.meow`.
pub const fn candidate_palette_slug(index: u8) -> Option<&'static str> {
    match index {
        0 => Some("rose"),
        1 => Some("ocean"),
        2 => Some("sage"),
        3 => Some("lavender"),
        4 => Some("amber"),
        5 => Some("graphite"),
        _ => None,
    }
}
