//! Open UGC Theme Schema v2 validator and canonical sanitizer (`theme.json`).
//!
//! Covers all four customization dimensions (colors/surface/keycap, layout/geometry,
//! typography/effects, and optional binary PNG/WAV assets) with strict range, layout-safety,
//! and memory-budget invariants so user-shared themes can never break keyboard usability or
//! exceed iOS Keyboard Extension Jetsam limits.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

use crate::codec::canonical_json;
use crate::image::{decode_bounded_flexible_for_ugc, decode_flexible_for_ugc, encode as encode_png};
use crate::manifest::{contrast, luminance, parse_color, EDGE_SPRITES, ROLES, SCALE};
use crate::names::{is_display_name, is_name, ugc_file_name, FileKind};
use crate::sound;
use crate::ugc_safety::{check_metadata_text, check_no_flag, check_quick_mark};
use crate::{fail, limits, Code, Error, Result};

/// Schema version for open UGC themes (v2.1 is backward-compatible with v2).
pub const THEME_SCHEMA: u64 = 2;
/// Maximum number of declarative abstract geometric decoration layers per theme.
pub const MAX_VECTOR_LAYERS: usize = 16;
/// Maximum combined count of discrete shape primitives (`circle`, `roundedRect`, `line`)
/// so layers remain atmospheric decorations and cannot reconstruct arbitrary silhouettes or QR codes.
pub const MAX_SHAPE_PRIMITIVES: usize = 8;
/// Maximum opacity for decorative vector layers (keeps them subtle background atmosphere).
pub const MAX_VECTOR_OPACITY: f64 = 0.65;
/// Maximum per-key/per-row style overrides per theme (`a`..=`z`, `0`..=`9`, Zhuyin/CJK keys, `r<row>c<col>`, utility & row targets).
pub const MAX_KEY_OVERRIDES: usize = 64;
/// Maximum number of sculpted Artisan Keycaps per theme.
pub const MAX_ARTISAN_CAPS: usize = 16;
/// Maximum background image width in pixels (keeps decoded RGBA bounded for iOS extensions).
pub const MAX_BG_WIDTH: u32 = 1200;
/// Maximum background image height in pixels.
pub const MAX_BG_HEIGHT: u32 = 900;
/// Maximum total decoded RGBA bytes across all images in one UGC theme (6 MiB).
pub const MAX_THEME_DECODED_RGBA: usize = 6 * 1024 * 1024;
/// Maximum file size for a UGC background PNG (2 MiB).
pub const MAX_BG_FILE_BYTES: usize = 2 * 1024 * 1024;

pub const MATERIALS: [&str; 10] = [
    "glass", "frosted", "matte", "enamel", "pixel",
    "metal", "acrylic", "leather", "paper", "holographic",
];
pub const GLASS_SHAPES: [&str; 3] = ["capsule", "wave", "cloud"];
pub const GLASS_STRENGTHS: [&str; 3] = ["soft", "balanced", "vivid"];
/// Architectural candidate bar styles (`@meow 4.0`).
pub const BAR_STYLES: [&str; 5] = ["capsule", "platen", "lcd", "scroll", "liquidIsland"];
/// Keyboard deck corner silhouette (`rounded` floating platter vs `square` full-bleed).
pub const DECK_CORNERS: [&str; 2] = ["rounded", "square"];
/// Real-time GPU shader surfaces (`@meow 4.0`, Metal on iOS / AGSL on Android).
pub const SHADER_KINDS: [&str; 6] = ["none", "liquidGlass", "waterRipple", "inkDiffusion", "filmRelief", "iridescentSilk"];
pub const PRESS_STYLES: [&str; 4] = ["tint", "scale", "glow", "stepped"];
pub const PRESS_EFFECT_KINDS: [&str; 6] = ["none", "ripple", "neonBurst", "confetti", "spotlight", "keyBounce"];
pub const KEYCAP_SHAPES: [&str; 7] = ["rounded", "pill", "squircle", "bevel", "flat", "circle", "chamfer"];
pub const KEYCAP_RIMS: [&str; 5] = ["none", "chrome", "double", "glow", "stitched"];
pub const KEYCAP_PROFILES: [&str; 4] = ["flat", "concave", "convex", "pillow"];
/// 3D keycap legend lighting styles (`@meow 4.0`).
pub const LEGEND_STYLES: [&str; 4] = ["flat", "debossed", "embossed", "glowing"];
/// Architectural micro-geometry ornaments on keycaps (`@meow 4.0`).
pub const KEYCAP_ORNAMENTS: [&str; 5] = ["none", "catEars", "cornerRivets", "scallop", "gemFacet"];
/// Living interactive physics & mechanical theater scenes (`@meow 4.0`).
pub const SCENE_KINDS: [&str; 7] = ["none", "typewriterRig", "clockwork", "inkWash", "waterPond", "constellation", "snowfall"];
/// Maximum number of composable physics/telemetry rig nodes (`@meow 5.0`).
pub const MAX_RIG_NODES: usize = 12;
/// Composable mechanical & instrument rig node kinds (`@meow 5.0`).
pub const RIG_KINDS: [&str; 8] = [
    "tapeReel", "gaugeDial", "eqBars", "pendulum",
    "searchlight", "turntable", "piston", "orbitRing",
];
/// Live typing telemetry signals a rig node can bind to (`@meow 5.0`).
pub const RIG_BINDS: [&str; 6] = [
    "tapCount", "wpm", "lastKeyXY", "combo", "tapPulse", "time",
];
/// Maximum byte length for local-only portable GPU shader source (`assets.customShader.code`).
pub const MAX_CUSTOM_SHADER_BYTES: usize = 8192;
/// Maximum byte length for shareable pure-math `@meow 6.0` shader blocks (`deckShader` / `capShader`).
pub const MAX_SHAREABLE_SHADER_BYTES: usize = 4096;
/// Maximum number of parametric architectural/nature SDF/CSG motifs (`surface.motifs`, `@meow 6.0`).
pub const MAX_MOTIFS: usize = 8;
/// Whole-keyboard spatial coloring gradient modes (`keycap.spatial.gradientMode`, `@meow 6.0`).
pub const SPATIAL_GRADIENTS: [&str; 5] = ["none", "horizontal", "vertical", "radial", "diagonal"];
/// Semantic & geometric keycap coloring zone rules (`keycap.spatial.zoneRule`, `@meow 6.0`).
pub const ZONE_RULES: [&str; 7] = [
    "none", "checkerboard", "splitHands", "homeRow", "vowels", "columnStripe", "outerFrame",
];
/// Hand-crafted organic micro-border styles (`keycap.spatial.handDrawn`, `@meow 6.0`).
pub const HAND_DRAWN_STYLES: [&str; 4] = ["none", "pencilDouble", "inkBleed", "stitchStamp"];
/// Parametric zero-text CSG / SDF motif primitives (`surface.motifs` & `keycap.artisan`, `@meow 6.0`).
pub const MOTIF_KINDS: [&str; 16] = [
    "mountainRange", "moonPhase", "waveCrest", "sunburst", "compassRose", "archway",
    "honeycomb", "circuitTrace", "pawSeal", "toriiGate", "enamelCrest", "lotusPetal",
    "constellationMap", "musicStaff", "waxSeal", "bambooLeaf",
];
/// Key targets eligible for sculpted Artisan Keycaps (`keycap.artisan`, `@meow 6.0`).
pub const ARTISAN_TARGETS: [&str; 4] = ["space", "return", "shift", "delete"];
/// Musical scale modes for harmonious typing (`effects.sound.scaleMode`, `@meow 6.0`).
pub const SCALE_MODES: [&str; 7] = [
    "off", "pentatonic", "major", "musicBox", "kalimba", "guzheng", "hangDrum",
];
/// Physical transient attack layers (`effects.sound.attack`, `@meow 6.0`).
pub const SOUND_ATTACKS: [&str; 6] = [
    "none", "crispClick", "softTick", "brassHammer", "waterDrop", "pluck",
];
/// Acoustic cavity / plate resonance layers (`effects.sound.resonance`, `@meow 6.0`).
pub const SOUND_RESONANCES: [&str; 6] = [
    "none", "woodCavity", "porcelain", "brassPlate", "crystalBowl", "hollowBox",
];
/// Local-only animated background formats.
pub const MOTION_BG_KINDS: [&str; 2] = ["gif", "webp"];
/// Maximum file size for local-only animated background assets (4 MiB).
pub const MAX_PRO_MEDIA_BYTES: usize = 4 * 1024 * 1024;
/// Maximum file size for local-only custom TTF/OTF/TTC fonts (32 MiB — accommodates full CJK typefaces).
pub const MAX_FONT_BYTES: usize = 32 * 1024 * 1024;
pub const VECTOR_KINDS: [&str; 14] = [
    "radialGlow", "circle", "roundedRect", "line", "wave", "dots", "grid", "starfield",
    "aurora", "caustics", "shimmer", "bokeh", "scanlines", "repeatBars",
];
pub const LAYER_ANIMS: [&str; 5] = ["none", "breathe", "drift", "pulse", "keyReactive"];
pub const KEY_LIGHT_KINDS: [&str; 5] = ["none", "waveCross", "radialWave", "heatmap", "barStrike"];
pub const RETURN_TRIGGERS: [&str; 4] = ["none", "carriageSweep", "burst", "flash"];
pub const SPACE_TRIGGERS: [&str; 3] = ["none", "wideRipple", "energyBar"];
pub const SOUND_PROFILES: [&str; 7] = ["none", "typewriter", "mechanical", "wood", "glass", "bubble", "retro8bit"];
pub const RETURN_BELLS: [&str; 3] = ["off", "ding", "chime"];
pub const OVERRIDE_TARGETS: [&str; 17] = [
    "space", "return", "shift", "delete", "symbols", "toggleLang", "emoji", "comma", "period",
    "numberPad", "segment", "retype", "row0", "row1", "row2", "row3", "row4",
];
pub const POPUP_SHAPES: [&str; 4] = ["teardrop", "rounded", "pill", "pixel"];
pub const DECK_MODES: [&str; 6] = [
    "standard", "stageOneKey", "stageTwoKey", "stageThreeKey", "pianoDeck", "orthoGrid",
];
pub const STAGE_MECHANICS: [&str; 9] = [
    "flappy", "runner", "breakout", "catcher", "shooter", "whack", "pet", "zenCounter", "customExpr",
];
pub const STAGE_HEROES: [&str; 12] = [
    "mimimo", "momo", "cat", "bird", "ufo", "rocket", "fish", "ghost", "slime", "woodfish", "paddle", "paw",
];
pub const STAGE_OBSTACLES: [&str; 13] = [
    "pipe", "bamboo", "pillar", "cactus", "cloud", "brick", "star", "fish", "heart", "coin", "laser", "bomb", "slime",
];
pub const CAT_STYLES: [&str; 6] = ["auto", "sculpted", "classic", "pixel", "centenary", "sakura"];
pub const BOTTOM_SLOTS: [&str; 7] = ["symbols", "toggleLang", "emoji", "comma", "period", "space", "return"];
pub const FONT_FAMILIES: [&str; 5] = ["system", "rounded", "serif", "mono", "pixel"];
pub const FONT_WEIGHTS: [&str; 4] = ["light", "regular", "medium", "semibold"];
pub const CASE_MODES: [&str; 3] = ["auto", "alwaysUpper", "alwaysLower"];
pub const UGC_PARTICLES: [&str; 6] = ["none", "petal", "sparkle", "snow", "heart", "star"];
pub const CAT_SEATINGS: [&str; 3] = ["perched", "edges", "hidden"];

/// A validated, sanitized UGC theme ready to package or install.
#[derive(Debug, Clone)]
pub struct RewrittenTheme {
    pub id: String,
    pub name: String,
    pub author: Option<String>,
    pub has_binary_assets: bool,
    /// Canonical `theme.json` plus every re-encoded PNG/WAV file, sorted by file name.
    pub files: Vec<(String, Vec<u8>)>,
    /// Non-blocking accessibility/authoring warnings (e.g., contrast below 4.5:1).
    pub warnings: Vec<String>,
}

fn err(path: &str, what: impl std::fmt::Display) -> Error {
    Error::new(Code::Manifest, format!("{path}: {what}"))
}

fn obj<'a>(v: &'a Value, path: &str, req: &[&str], opt: &[&str]) -> Result<&'a Map<String, Value>> {
    let m = v.as_object().ok_or_else(|| err(path, "must be an object"))?;
    for k in m.keys() {
        if !req.contains(&k.as_str()) && !opt.contains(&k.as_str()) {
            return Err(err(path, format!("unknown field {k:?}")));
        }
    }
    for k in req {
        if !m.contains_key(*k) {
            return Err(err(path, format!("missing {k}")));
        }
    }
    Ok(m)
}

fn choice<'a>(v: &'a Value, path: &str, allowed: &[&str]) -> Result<&'a str> {
    v.as_str().filter(|s| allowed.contains(s)).ok_or_else(|| err(path, format!("expected one of {allowed:?}")))
}

fn num(v: &Value, path: &str, lo: f64, hi: f64) -> Result<f64> {
    let x = v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| err(path, "expected finite number"))?;
    if !(lo..=hi).contains(&x) {
        return Err(err(path, format!("{x} outside {lo}..={hi}")));
    }
    Ok((x * 1000.0).round_ties_even() / 1000.0)
}

fn int_i64(v: &Value, path: &str, lo: i64, hi: i64) -> Result<i64> {
    let x = v.as_i64().ok_or_else(|| err(path, "expected integer"))?;
    if !(lo..=hi).contains(&x) {
        return Err(err(path, format!("{x} outside {lo}..={hi}")));
    }
    Ok(x)
}

fn hex_color(v: &Value, path: &str) -> Result<([u8; 3], String)> {
    let rgb = v.as_str().and_then(parse_color).ok_or_else(|| err(path, "expected #RRGGBB"))?;
    Ok((rgb, format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])))
}

fn color_list(v: &Value, path: &str, min_len: usize, max_len: usize) -> Result<Vec<([u8; 3], String)>> {
    let arr = v.as_array().filter(|a| (min_len..=max_len).contains(&a.len()))
        .ok_or_else(|| err(path, format!("expected {min_len}..={max_len} #RRGGBB colors")))?;
    arr.iter().enumerate().map(|(i, c)| hex_color(c, &format!("{path}[{i}]"))).collect()
}

fn size_pair(v: &Value, path: &str, max_w: u32, max_h: u32) -> Result<(u32, u32)> {
    let arr = v.as_array().filter(|a| a.len() == 2).ok_or_else(|| err(path, "expected [width, height]"))?;
    let w = int_i64(&arr[0], path, 8, i64::from(max_w))? as u32;
    let h = int_i64(&arr[1], path, 8, i64::from(max_h))? as u32;
    Ok((w, h))
}

struct AssetBank<'a> {
    entries: BTreeMap<&'a str, &'a [u8]>,
    used: BTreeSet<String>,
    decoded_rgba: usize,
    pcm_bytes: usize,
    sound_count: usize,
}

impl<'a> AssetBank<'a> {
    fn new(raw_files: &[(&'a str, &'a [u8])]) -> Result<Self> {
        let mut entries = BTreeMap::new();
        for &(name, data) in raw_files {
            if entries.insert(name, data).is_some() {
                return fail(Code::Archive, format!("duplicate file {name:?}"));
            }
        }
        Ok(Self { entries, used: BTreeSet::new(), decoded_rgba: 0, pcm_bytes: 0, sound_count: 0 })
    }

    fn take_stem(&mut self, stem_val: &Value, kind: FileKind, path: &str) -> Result<(String, &'a [u8])> {
        let stem = stem_val.as_str().filter(|s| is_name(s)).ok_or_else(|| err(path, "invalid asset stem"))?;
        let ext = match kind {
            FileKind::Png => "png",
            FileKind::Wav => "wav",
            FileKind::Json => "json",
            FileKind::Font | FileKind::Motion | FileKind::Mew | FileKind::Webp => return Err(err(path, "use take_raw_file for font/motion")),
        };
        let fname = format!("{stem}.{ext}");
        let data = *self.entries.get(fname.as_str()).ok_or_else(|| err(path, format!("missing asset {fname:?}")))?;
        if !self.used.insert(fname.clone()) {
            return Err(err(path, format!("asset {fname:?} referenced more than once")));
        }
        Ok((fname, data))
    }

    fn take_raw_file(&mut self, fname_val: &Value, expected: FileKind, path: &str) -> Result<(String, &'a [u8])> {
        let fname = fname_val.as_str().ok_or_else(|| err(path, "expected file name string"))?;
        let Some((_, kind)) = ugc_file_name(fname) else {
            return Err(err(path, format!("disallowed file name {fname:?}")));
        };
        if kind != expected {
            return Err(err(path, format!("unexpected file type for {fname:?}")));
        }
        let data = *self.entries.get(fname).ok_or_else(|| err(path, format!("missing asset {fname:?}")))?;
        let max_bytes = if expected == FileKind::Font { MAX_FONT_BYTES } else { MAX_PRO_MEDIA_BYTES };
        if data.len() > max_bytes {
            return fail(Code::TooLarge, path);
        }
        if !self.used.insert(fname.to_string()) {
            return Err(err(path, format!("asset {fname:?} referenced more than once")));
        }
        Ok((fname.to_string(), data))
    }

    fn take_png_keycap(&mut self, stem_val: &Value, path: &str, out: &mut Vec<(String, Vec<u8>)>) -> Result<String> {
        let (fname, raw) = self.take_stem(stem_val, FileKind::Png, path)?;
        if raw.len() > limits::FILE { return fail(Code::TooLarge, path); }
        let rgba = decode_bounded_flexible_for_ugc(raw, 512, 512)?;
        self.decoded_rgba = self.decoded_rgba.saturating_add(rgba.bytes());
        if self.decoded_rgba > MAX_THEME_DECODED_RGBA { return fail(Code::TooLarge, "decoded images"); }
        out.push((fname, encode_png(&rgba)?));
        Ok(stem_val.as_str().unwrap().to_string())
    }

    fn take_png_exact(&mut self, stem_val: &Value, wh_pt: (u32, u32), path: &str, out: &mut Vec<(String, Vec<u8>)>) -> Result<String> {
        let (fname, raw) = self.take_stem(stem_val, FileKind::Png, path)?;
        if raw.len() > limits::FILE { return fail(Code::TooLarge, path); }
        let rgba = decode_flexible_for_ugc(raw, wh_pt.0 * SCALE, wh_pt.1 * SCALE)?;
        self.decoded_rgba = self.decoded_rgba.saturating_add(rgba.bytes());
        if self.decoded_rgba > MAX_THEME_DECODED_RGBA { return fail(Code::TooLarge, "decoded images"); }
        out.push((fname, encode_png(&rgba)?));
        Ok(stem_val.as_str().unwrap().to_string())
    }

    fn take_png_bg(&mut self, stem_val: &Value, path: &str, out: &mut Vec<(String, Vec<u8>)>) -> Result<(String, u32, u32)> {
        let (fname, raw) = self.take_stem(stem_val, FileKind::Png, path)?;
        if raw.len() > MAX_BG_FILE_BYTES { return fail(Code::TooLarge, path); }
        let rgba = decode_bounded_flexible_for_ugc(raw, MAX_BG_WIDTH, MAX_BG_HEIGHT)?;
        self.decoded_rgba = self.decoded_rgba.saturating_add(rgba.bytes());
        if self.decoded_rgba > MAX_THEME_DECODED_RGBA { return fail(Code::TooLarge, "decoded images"); }
        let (w, h) = (rgba.width, rgba.height);
        out.push((fname, encode_png(&rgba)?));
        Ok((stem_val.as_str().unwrap().to_string(), w, h))
    }

    fn take_wav(&mut self, stem_val: &Value, role: &str, path: &str, out: &mut Vec<(String, Vec<u8>)>, warnings: &mut Vec<String>) -> Result<String> {
        let (fname, raw) = self.take_stem(stem_val, FileKind::Wav, path)?;
        let stem = stem_val.as_str().unwrap();
        if stem.split('-').next() != Some(role) {
            return Err(err(path, format!("sound stem {stem:?} must start with role {role:?}")));
        }
        self.sound_count += 1;
        if self.sound_count > limits::SOUND_FILES { return fail(Code::TooLarge, "too many sounds"); }
        let samples = sound::parse_flexible_for_ugc(raw)?;
        let pcm = samples.len() * 2;
        self.pcm_bytes = self.pcm_bytes.saturating_add(pcm);
        if self.pcm_bytes > limits::PCM_TOTAL { return fail(Code::TooLarge, "total sound PCM"); }
        let levels = sound::measure(&samples);
        if levels.duration_ms > 500.0 {
            return Err(Error::new(Code::Sound, format!("{path}: duration {:.0}ms > 500ms", levels.duration_ms)));
        }
        if levels.gone_ms > 220.0 {
            warnings.push(format!("{path}: long decay ({:.0}ms)", levels.gone_ms));
        }
        out.push((fname, sound::encode(&samples)));
        Ok(stem.to_string())
    }
}

/// `palette.light` / `palette.dark`, written canonically. A colour pair under 2.2:1 is refused unless a background
/// image is under it (`has_bg`); under 4.5:1 is a warning.
fn validate_palette(palette: &Value, has_bg: bool, warnings: &mut Vec<String>) -> Result<Map<String, Value>> {
    let pal = obj(palette, "palette", &["light", "dark"], &[])?;
    let mut pal_out = Map::new();
    for mode in ["light", "dark"] {
        let p = format!("palette.{mode}");
        let pm = obj(&pal[mode], &p, &["deck", "barBg", "ink", "inkSecondary", "pill", "pillText", "accent", "keyChar", "keyUtility", "keyText", "keyBorder"], &["deckAngle", "contrastPill"])?;
        let deck = color_list(&pm["deck"], &format!("{p}.deck"), 1, 3)?;
        let angle = pm.get("deckAngle").map(|v| num(v, &format!("{p}.deckAngle"), 0.0, 360.0)).transpose()?.unwrap_or(180.0);
        let (bar_bg, bar_bg_s) = hex_color(&pm["barBg"], &format!("{p}.barBg"))?;
        let (ink, ink_s) = hex_color(&pm["ink"], &format!("{p}.ink"))?;
        let (_, ink2_s) = hex_color(&pm["inkSecondary"], &format!("{p}.inkSecondary"))?;
        let pill = color_list(&pm["pill"], &format!("{p}.pill"), 2, 2)?;
        let (pill_t, pill_t_s) = hex_color(&pm["pillText"], &format!("{p}.pillText"))?;
        let (accent, accent_s) = hex_color(&pm["accent"], &format!("{p}.accent"))?;
        if let Some(cp) = pm.get("contrastPill").filter(|v| !v.is_null()) {
            let _ = hex_color(cp, &format!("{p}.contrastPill"))?;
        }
        let contrast_pill_s = derive_contrast_pill(pill[1].0, accent);
        let (kchar, kchar_s) = hex_color(&pm["keyChar"], &format!("{p}.keyChar"))?;
        let (kutil, kutil_s) = hex_color(&pm["keyUtility"], &format!("{p}.keyUtility"))?;
        let (ktxt, ktxt_s) = hex_color(&pm["keyText"], &format!("{p}.keyText"))?;
        let (_, kbdr_s) = hex_color(&pm["keyBorder"], &format!("{p}.keyBorder"))?;
        let check_c = |label: &str, a: [u8; 3], b: [u8; 3], warnings: &mut Vec<String>| -> Result<()> {
            let r = contrast(a, b);
            if !has_bg && r < 2.2 {
                return Err(err(&p, format!("{label} contrast {r:.2} < 2.2 (unreadable)")));
            }
            if r < 4.5 {
                warnings.push(format!("{p}.{label}: contrast {r:.2} < 4.5"));
            }
            Ok(())
        };
        check_c("ink/barBg", ink, bar_bg, warnings)?;
        check_c("keyText/keyChar", ktxt, kchar, warnings)?;
        check_c("keyText/keyUtility", ktxt, kutil, warnings)?;
        check_c("pillText/pill", pill_t, pill[0].0, warnings)?;
        check_c("pillText/accent", pill_t, accent, warnings)?;
        pal_out.insert(mode.into(), json!({
            "accent": accent_s, "barBg": bar_bg_s, "contrastPill": contrast_pill_s,
            "deck": deck.into_iter().map(|(_, s)| s).collect::<Vec<_>>(),
            "deckAngle": angle, "ink": ink_s, "inkSecondary": ink2_s,
            "keyBorder": kbdr_s, "keyChar": kchar_s, "keyText": ktxt_s, "keyUtility": kutil_s,
            "pill": [pill[0].1, pill[1].1], "pillText": pill_t_s,
        }));
    }
    Ok(pal_out)
}

/// The palette check [`validate_and_rewrite`] runs, for a `theme_json` whose assets are not at hand: an edit rebound
/// into a skin's source is refused for the colour pairs a save refuses. Returns the save's contrast warnings.
pub fn check_palette(theme_json: &[u8]) -> Result<Vec<String>> {
    let val: Value = serde_json::from_slice(theme_json).map_err(|e| err("theme.json", e))?;
    let root = val.as_object().ok_or_else(|| err("theme", "must be an object"))?;
    let has_bg = root.get("surface").and_then(|s| s.get("background")).is_some_and(|b| !b.is_null());
    let mut warnings = Vec::new();
    validate_palette(root.get("palette").unwrap_or(&Value::Null), has_bg, &mut warnings)?;
    Ok(warnings)
}

/// Validates `theme_json` and all accompanying binary assets, rewriting everything canonically.
pub fn validate_and_rewrite(theme_json: &[u8], assets: &[(&str, &[u8])]) -> Result<RewrittenTheme> {
    if theme_json.len() > limits::MANIFEST {
        return fail(Code::TooLarge, "theme.json");
    }
    let val: Value = serde_json::from_slice(theme_json).map_err(|e| err("theme.json", e))?;
    let root = obj(&val, "theme", &["meta", "palette", "surface", "keycap", "layout", "typography", "effects"], &["assets"])?;

    let meta = obj(&root["meta"], "meta", &["schema", "id", "name", "base"], &["author"])?;
    if meta["schema"].as_u64() != Some(THEME_SCHEMA) {
        return Err(err("meta.schema", "must be 2"));
    }
    let id = meta["id"].as_str().filter(|s| is_name(s)).ok_or_else(|| err("meta.id", "invalid theme id"))?.to_string();
    // A flag is reported as such before the display-name rule, which also refuses it, can call it a length error.
    if let Some(name) = meta["name"].as_str() {
        check_no_flag("meta.name", name)?;
    }
    let name = meta["name"].as_str().filter(|s| is_display_name(s)).ok_or_else(|| err("meta.name", "1..=24 display chars"))?.to_string();
    check_metadata_text("meta.name", &name)?;
    let author = match meta.get("author") {
        Some(v) if !v.is_null() => {
            if let Some(a) = v.as_str() {
                check_no_flag("meta.author", a)?;
            }
            let a = v.as_str().filter(|s| is_display_name(s)).ok_or_else(|| err("meta.author", "1..=24 display chars"))?.to_string();
            check_metadata_text("meta.author", &a)?;
            Some(a)
        }
        _ => None,
    };
    let base = choice(&meta["base"], "meta.base", &["current", "classic", "pixel"])?;
    let mut meta_out = json!({"base": base, "id": id, "name": name, "schema": THEME_SCHEMA});
    if let Some(a) = &author { meta_out["author"] = json!(a); }

    let mut bank = AssetBank::new(assets)?;
    let mut out_files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    // Surface, optional background image, optional texture intensity, architectural barStyle, GPU shader, circadian, motifs, deckShader, and vector layers.
    let surf = obj(
        &root["surface"],
        "surface",
        &["material", "glassShape", "glassStrength"],
        &[
            "background", "layers", "materialStrength", "barStyle", "deckCorner",
            "deckRadius", "barOpacity", "barBorderWidth",
            "shader", "deckShader", "circadian", "motifs",
        ],
    )?;
    let mut surf_out = json!({
        "glassShape": choice(&surf["glassShape"], "surface.glassShape", &GLASS_SHAPES)?,
        "glassStrength": choice(&surf["glassStrength"], "surface.glassStrength", &GLASS_STRENGTHS)?,
        "material": choice(&surf["material"], "surface.material", &MATERIALS)?,
    });
    if let Some(ms) = surf.get("materialStrength").filter(|v| !v.is_null()) {
        surf_out["materialStrength"] = json!(num(ms, "surface.materialStrength", 0.0, 1.5)?);
    }
    if let Some(bs) = surf.get("barStyle").and_then(|v| if v.is_null() { None } else { Some(v) }) {
        surf_out["barStyle"] = json!(choice(bs, "surface.barStyle", &BAR_STYLES)?);
    }
    if let Some(dc) = surf.get("deckCorner").filter(|v| !v.is_null()) {
        surf_out["deckCorner"] = json!(choice(dc, "surface.deckCorner", &DECK_CORNERS)?);
    }
    if let Some(dr) = surf.get("deckRadius").filter(|v| !v.is_null()) {
        surf_out["deckRadius"] = json!(num(dr, "surface.deckRadius", 0.0, 36.0)?);
    }
    if let Some(bo) = surf.get("barOpacity").filter(|v| !v.is_null()) {
        surf_out["barOpacity"] = json!(num(bo, "surface.barOpacity", 0.15, 1.0)?);
    }
    if let Some(bb) = surf.get("barBorderWidth").filter(|v| !v.is_null()) {
        surf_out["barBorderWidth"] = json!(num(bb, "surface.barBorderWidth", 0.0, 3.0)?);
    }
    if let Some(sh) = surf.get("shader").filter(|v| !v.is_null()) {
        let sm = obj(sh, "surface.shader", &["kind"], &["intensity", "speed", "scale", "tint", "darkTint"])?;
        let mut sh_out = json!({
            "intensity": sm.get("intensity").map(|v| num(v, "surface.shader.intensity", 0.0, 1.5)).transpose()?.unwrap_or(1.0),
            "kind": choice(&sm["kind"], "surface.shader.kind", &SHADER_KINDS)?,
            "scale": sm.get("scale").map(|v| num(v, "surface.shader.scale", 0.4, 2.5)).transpose()?.unwrap_or(1.0),
            "speed": sm.get("speed").map(|v| num(v, "surface.shader.speed", 0.1, 2.5)).transpose()?.unwrap_or(1.0),
        });
        if let Some(t) = sm.get("tint").filter(|v| !v.is_null()) {
            sh_out["tint"] = json!(hex_color(t, "surface.shader.tint")?.1);
        }
        if let Some(dt) = sm.get("darkTint").filter(|v| !v.is_null()) {
            sh_out["darkTint"] = json!(hex_color(dt, "surface.shader.darkTint")?.1);
        }
        surf_out["shader"] = sh_out;
    }
    if let Some(ds) = surf.get("deckShader").filter(|v| !v.is_null()) {
        surf_out["deckShader"] = validate_shareable_shader_obj(ds, "surface.deckShader", "meowShader", DECK_SHADER_PARAMS)?;
    }
    if let Some(ci) = surf.get("circadian").filter(|v| !v.is_null()) {
        if let Some(ci_out) = validate_circadian(ci)? {
            surf_out["circadian"] = ci_out;
        }
    }
    if let Some(mv) = surf.get("motifs").filter(|v| !v.is_null()) {
        let motifs_out = validate_motifs(mv)?;
        if !motifs_out.is_empty() {
            surf_out["motifs"] = Value::Array(motifs_out);
        }
    }
    let mut has_bg = false;
    if let Some(bg) = surf.get("background").filter(|v| !v.is_null()) {
        let b = obj(bg, "surface.background", &["image", "fit", "blur", "scrimColor", "scrimOpacity"], &["pixels"])?;
        let (stem, w, h) = bank.take_png_bg(&b["image"], "surface.background.image", &mut out_files)?;
        let (_, scrim) = hex_color(&b["scrimColor"], "surface.background.scrimColor")?;
        surf_out["background"] = json!({
            "blur": num(&b["blur"], "surface.background.blur", 0.0, 24.0)?,
            "fit": choice(&b["fit"], "surface.background.fit", &["cover", "contain"])?,
            "image": stem,
            "pixels": [w, h],
            "scrimColor": scrim,
            "scrimOpacity": num(&b["scrimOpacity"], "surface.background.scrimOpacity", 0.0, 0.85)?,
        });
        has_bg = true;
    }
    if let Some(layers_val) = surf.get("layers").filter(|v| !v.is_null()) {
        surf_out["layers"] = Value::Array(validate_vector_layers(layers_val)?);
    }

    let pal_out = validate_palette(&root["palette"], has_bg, &mut warnings)?;

    // Keycap geometry, press feel, optional shape, rim craft, 3D profile, 3D physical sculpt, spatial/artisan/capShader/popup & per-key overrides.
    let kc = obj(
        &root["keycap"],
        "keycap",
        &["cornerRadius", "opacity", "shadow", "borderWidth", "pressStyle"],
        &["shape", "rim", "profile", "sculpt", "spatial", "artisan", "capShader", "popup", "overrides"],
    )?;
    let mut keycap_out = json!({
        "borderWidth": num(&kc["borderWidth"], "keycap.borderWidth", 0.0, 2.0)?,
        "cornerRadius": num(&kc["cornerRadius"], "keycap.cornerRadius", 0.0, 16.0)?,
        "opacity": num(&kc["opacity"], "keycap.opacity", 0.25, 1.0)?,
        "pressStyle": choice(&kc["pressStyle"], "keycap.pressStyle", &PRESS_STYLES)?,
        "shadow": num(&kc["shadow"], "keycap.shadow", 0.0, 1.0)?,
    });
    if let Some(sh) = kc.get("shape").filter(|v| !v.is_null()) {
        keycap_out["shape"] = json!(choice(sh, "keycap.shape", &KEYCAP_SHAPES)?);
    }
    if let Some(rm) = kc.get("rim").filter(|v| !v.is_null()) {
        keycap_out["rim"] = json!(choice(rm, "keycap.rim", &KEYCAP_RIMS)?);
    }
    if let Some(pf) = kc.get("profile").filter(|v| !v.is_null()) {
        keycap_out["profile"] = json!(choice(pf, "keycap.profile", &KEYCAP_PROFILES)?);
    }
    if let Some(sc) = kc.get("sculpt").filter(|v| !v.is_null()) {
        let sm = obj(sc, "keycap.sculpt", &[], &["depth", "skirtColor", "darkSkirtColor", "lightAngle", "legendStyle", "ornament", "subsurface"])?;
        let mut sc_out = Map::new();
        if let Some(d) = sm.get("depth").filter(|v| !v.is_null()) {
            sc_out.insert("depth".into(), json!(num(d, "keycap.sculpt.depth", 0.0, 8.0)?));
        }
        if let Some(c) = sm.get("skirtColor").filter(|v| !v.is_null()) {
            sc_out.insert("skirtColor".into(), json!(hex_color(c, "keycap.sculpt.skirtColor")?.1));
        }
        if let Some(dc) = sm.get("darkSkirtColor").filter(|v| !v.is_null()) {
            sc_out.insert("darkSkirtColor".into(), json!(hex_color(dc, "keycap.sculpt.darkSkirtColor")?.1));
        }
        if let Some(la) = sm.get("lightAngle").filter(|v| !v.is_null()) {
            sc_out.insert("lightAngle".into(), json!(num(la, "keycap.sculpt.lightAngle", 0.0, 360.0)?));
        }
        if let Some(ls) = sm.get("legendStyle").filter(|v| !v.is_null()) {
            sc_out.insert("legendStyle".into(), json!(choice(ls, "keycap.sculpt.legendStyle", &LEGEND_STYLES)?));
        }
        if let Some(orn) = sm.get("ornament").filter(|v| !v.is_null()) {
            sc_out.insert("ornament".into(), json!(choice(orn, "keycap.sculpt.ornament", &KEYCAP_ORNAMENTS)?));
        }
        if let Some(sub) = sm.get("subsurface").filter(|v| !v.is_null()) {
            sc_out.insert("subsurface".into(), json!(num(sub, "keycap.sculpt.subsurface", 0.0, 1.0)?));
        }
        if !sc_out.is_empty() {
            keycap_out["sculpt"] = Value::Object(sc_out);
        }
    }
    if let Some(sp) = kc.get("spatial").filter(|v| !v.is_null()) {
        if let Some(sp_out) = validate_key_spatial(sp)? {
            keycap_out["spatial"] = sp_out;
        }
    }
    if let Some(ar) = kc.get("artisan").filter(|v| !v.is_null()) {
        let ar_out = validate_artisan_caps(ar)?;
        if !ar_out.is_empty() {
            keycap_out["artisan"] = Value::Object(ar_out);
        }
    }
    if let Some(cs) = kc.get("capShader").filter(|v| !v.is_null()) {
        keycap_out["capShader"] = validate_shareable_shader_obj(cs, "keycap.capShader", "meowCapShader", CAP_SHADER_PARAMS)?;
    }
    if let Some(pp) = kc.get("popup").filter(|v| !v.is_null()) {
        if let Some(pp_out) = validate_key_popup(pp)? {
            keycap_out["popup"] = pp_out;
        }
    }
    if let Some(ov) = kc.get("overrides").filter(|v| !v.is_null()) {
        keycap_out["overrides"] = Value::Object(validate_key_overrides(ov)?);
    }

    // Layout & hard safety invariants (space, return, symbols, toggleLang mandatory, unique; optional stage deckMode).
    let lay = obj(
        &root["layout"],
        "layout",
        &["keyHeightDelta", "keyGap", "rowGap", "sideMargin", "bottomOffset", "bottomRow", "quickMarks"],
        &["deckMode", "stageRatio"],
    )?;
    let row_arr = lay["bottomRow"].as_array().filter(|a| (4..=7).contains(&a.len()))
        .ok_or_else(|| err("layout.bottomRow", "expected 4..=7 slots"))?;
    let mut bottom_row = Vec::with_capacity(row_arr.len());
    let mut seen_slots = BTreeSet::new();
    for (i, slot) in row_arr.iter().enumerate() {
        let s = choice(slot, &format!("layout.bottomRow[{i}]"), &BOTTOM_SLOTS)?;
        if !seen_slots.insert(s) {
            return Err(err("layout.bottomRow", format!("duplicate slot {s:?}")));
        }
        bottom_row.push(s);
    }
    for required in ["space", "return", "symbols", "toggleLang"] {
        if !seen_slots.contains(required) {
            return Err(err("layout.bottomRow", format!("missing mandatory slot {required:?}")));
        }
    }
    let marks_arr = lay["quickMarks"].as_array().filter(|a| a.len() <= 6)
        .ok_or_else(|| err("layout.quickMarks", "expected 0..=6 marks"))?;
    let mut quick_marks = Vec::with_capacity(marks_arr.len());
    for (i, mv) in marks_arr.iter().enumerate() {
        let s = mv.as_str().ok_or_else(|| err(&format!("layout.quickMarks[{i}]"), "expected string"))?;
        check_quick_mark(i, s)?;
        quick_marks.push(s);
    }
    let mut layout_out = json!({
        "bottomOffset": num(&lay["bottomOffset"], "layout.bottomOffset", 0.0, 36.0)?,
        "bottomRow": bottom_row,
        "keyGap": num(&lay["keyGap"], "layout.keyGap", 2.0, 10.0)?,
        "keyHeightDelta": int_i64(&lay["keyHeightDelta"], "layout.keyHeightDelta", -8, 12)?,
        "quickMarks": quick_marks,
        "rowGap": num(&lay["rowGap"], "layout.rowGap", 4.0, 14.0)?,
        "sideMargin": num(&lay["sideMargin"], "layout.sideMargin", 0.0, 16.0)?,
    });
    if let Some(dm) = lay.get("deckMode").filter(|v| !v.is_null()) {
        let mode = choice(dm, "layout.deckMode", &DECK_MODES)?;
        if mode != "standard" {
            layout_out["deckMode"] = json!(mode);
        }
    }
    if let Some(sr) = lay.get("stageRatio").filter(|v| !v.is_null()) {
        layout_out["stageRatio"] = json!(num(sr, "layout.stageRatio", 0.45, 0.78)?);
    }

    // Typography & effects.
    let typ = obj(&root["typography"], "typography", &["fontFamily", "fontWeight", "keyScale", "utilityScale", "candidateScale", "caseDisplay"], &[])?;
    let typo_out = json!({
        "candidateScale": num(&typ["candidateScale"], "typography.candidateScale", 0.85, 1.25)?,
        "caseDisplay": choice(&typ["caseDisplay"], "typography.caseDisplay", &CASE_MODES)?,
        "fontFamily": choice(&typ["fontFamily"], "typography.fontFamily", &FONT_FAMILIES)?,
        "fontWeight": choice(&typ["fontWeight"], "typography.fontWeight", &FONT_WEIGHTS)?,
        "keyScale": num(&typ["keyScale"], "typography.keyScale", 0.8, 1.25)?,
        "utilityScale": num(&typ["utilityScale"], "typography.utilityScale", 0.8, 1.2)?,
    });
    let eff = obj(
        &root["effects"],
        "effects",
        &["keyPopups", "particles"],
        &["pressEffect", "keyLight", "triggers", "sound", "scene", "rigs", "kinematics", "stage"],
    )?;
    let key_popups = eff["keyPopups"].as_bool().ok_or_else(|| err("effects.keyPopups", "expected bool"))?;
    let pt = obj(&eff["particles"], "effects.particles", &["kind", "light", "dark", "density"], &[])?;
    let p_light = color_list(&pt["light"], "effects.particles.light", 1, 4)?;
    let p_dark = color_list(&pt["dark"], "effects.particles.dark", 1, 4)?;
    let mut effects_out = json!({
        "keyPopups": key_popups,
        "particles": {
            "dark": p_dark.into_iter().map(|(_, s)| s).collect::<Vec<_>>(),
            "density": num(&pt["density"], "effects.particles.density", 0.25, 1.5)?,
            "kind": choice(&pt["kind"], "effects.particles.kind", &UGC_PARTICLES)?,
            "light": p_light.into_iter().map(|(_, s)| s).collect::<Vec<_>>(),
        }
    });
    if let Some(pe) = eff.get("pressEffect").filter(|v| !v.is_null()) {
        let pm = obj(pe, "effects.pressEffect", &["kind", "color"], &["darkColor", "intensity", "durationMs"])?;
        let (_, c_hex) = hex_color(&pm["color"], "effects.pressEffect.color")?;
        let mut pe_out = json!({
            "color": c_hex,
            "durationMs": pm.get("durationMs").map(|v| int_i64(v, "effects.pressEffect.durationMs", 120, 600)).transpose()?.unwrap_or(260),
            "intensity": pm.get("intensity").map(|v| num(v, "effects.pressEffect.intensity", 0.2, 1.5)).transpose()?.unwrap_or(1.0),
            "kind": choice(&pm["kind"], "effects.pressEffect.kind", &PRESS_EFFECT_KINDS)?,
        });
        if let Some(dc) = pm.get("darkColor").filter(|v| !v.is_null()) {
            pe_out["darkColor"] = json!(hex_color(dc, "effects.pressEffect.darkColor")?.1);
        }
        effects_out["pressEffect"] = pe_out;
    }
    if let Some(kl) = eff.get("keyLight").filter(|v| !v.is_null()) {
        let km = obj(kl, "effects.keyLight", &["kind", "color"], &["darkColor", "intensity", "decayMs"])?;
        let (_, c_hex) = hex_color(&km["color"], "effects.keyLight.color")?;
        let mut kl_out = json!({
            "color": c_hex,
            "decayMs": km.get("decayMs").map(|v| int_i64(v, "effects.keyLight.decayMs", 180, 1200)).transpose()?.unwrap_or(420),
            "intensity": km.get("intensity").map(|v| num(v, "effects.keyLight.intensity", 0.2, 1.5)).transpose()?.unwrap_or(1.0),
            "kind": choice(&km["kind"], "effects.keyLight.kind", &KEY_LIGHT_KINDS)?,
        });
        if let Some(dc) = km.get("darkColor").filter(|v| !v.is_null()) {
            kl_out["darkColor"] = json!(hex_color(dc, "effects.keyLight.darkColor")?.1);
        }
        effects_out["keyLight"] = kl_out;
    }
    if let Some(tr) = eff.get("triggers").filter(|v| !v.is_null()) {
        let tm = obj(tr, "effects.triggers", &[], &["onReturn", "onSpace"])?;
        let mut tr_out = Map::new();
        if let Some(rv) = tm.get("onReturn").filter(|v| !v.is_null()) {
            tr_out.insert("onReturn".into(), json!(choice(rv, "effects.triggers.onReturn", &RETURN_TRIGGERS)?));
        }
        if let Some(sv) = tm.get("onSpace").filter(|v| !v.is_null()) {
            tr_out.insert("onSpace".into(), json!(choice(sv, "effects.triggers.onSpace", &SPACE_TRIGGERS)?));
        }
        if !tr_out.is_empty() {
            effects_out["triggers"] = Value::Object(tr_out);
        }
    }
    if let Some(sd) = eff.get("sound").filter(|v| !v.is_null()) {
        let sm = obj(sd, "effects.sound", &["profile"], &["pitch", "volume", "returnBell", "scaleMode", "attack", "resonance"])?;
        let mut sd_out = json!({
            "pitch": sm.get("pitch").map(|v| num(v, "effects.sound.pitch", 0.7, 1.4)).transpose()?.unwrap_or(1.0),
            "profile": choice(&sm["profile"], "effects.sound.profile", &SOUND_PROFILES)?,
            "returnBell": sm.get("returnBell").filter(|v| !v.is_null()).map(|v| choice(v, "effects.sound.returnBell", &RETURN_BELLS)).transpose()?.unwrap_or("off"),
            "volume": sm.get("volume").map(|v| num(v, "effects.sound.volume", 0.2, 1.0)).transpose()?.unwrap_or(0.8),
        });
        if let Some(sc_m) = sm.get("scaleMode").filter(|v| !v.is_null()) {
            let smode = choice(sc_m, "effects.sound.scaleMode", &SCALE_MODES)?;
            if smode != "off" {
                sd_out["scaleMode"] = json!(smode);
            }
        }
        if let Some(att) = sm.get("attack").filter(|v| !v.is_null()) {
            let akind = choice(att, "effects.sound.attack", &SOUND_ATTACKS)?;
            if akind != "none" {
                sd_out["attack"] = json!(akind);
            }
        }
        if let Some(res) = sm.get("resonance").filter(|v| !v.is_null()) {
            let rkind = choice(res, "effects.sound.resonance", &SOUND_RESONANCES)?;
            if rkind != "none" {
                sd_out["resonance"] = json!(rkind);
            }
        }
        effects_out["sound"] = sd_out;
    }
    if let Some(kin) = eff.get("kinematics").filter(|v| !v.is_null()) {
        if let Some(kin_out) = validate_kinematics(kin)? {
            effects_out["kinematics"] = kin_out;
        }
    }
    if let Some(sc) = eff.get("scene").filter(|v| !v.is_null()) {
        let sm = obj(sc, "effects.scene", &["kind"], &["color", "darkColor", "intensity", "reactivity"])?;
        let mut sc_out = json!({
            "intensity": sm.get("intensity").map(|v| num(v, "effects.scene.intensity", 0.2, 1.5)).transpose()?.unwrap_or(1.0),
            "kind": choice(&sm["kind"], "effects.scene.kind", &SCENE_KINDS)?,
            "reactivity": sm.get("reactivity").map(|v| num(v, "effects.scene.reactivity", 0.0, 1.5)).transpose()?.unwrap_or(1.0),
        });
        if let Some(c) = sm.get("color").filter(|v| !v.is_null()) {
            sc_out["color"] = json!(hex_color(c, "effects.scene.color")?.1);
        }
        if let Some(dc) = sm.get("darkColor").filter(|v| !v.is_null()) {
            sc_out["darkColor"] = json!(hex_color(dc, "effects.scene.darkColor")?.1);
        }
        effects_out["scene"] = sc_out;
    }
    if let Some(rv) = eff.get("rigs").filter(|v| !v.is_null()) {
        let rigs_out = validate_rigs(rv)?;
        if !rigs_out.is_empty() {
            effects_out["rigs"] = Value::Array(rigs_out);
        }
    }
    if let Some(stv) = eff.get("stage").filter(|v| !v.is_null()) {
        effects_out["stage"] = validate_stage(stv)?;
    }

    // Optional binary assets (spaceMark, leftEnd, rightEnd, cats, sounds, plus local-only pro media: keycapSkin, font, motionBg, customShader).
    let mut assets_out = Map::new();
    if let Some(av) = root.get("assets").filter(|v| !v.is_null()) {
        let am = obj(
            av,
            "assets",
            &[],
            &["spaceMark", "leftEnd", "rightEnd", "cats", "sounds", "keycapSkin", "font", "motionBg", "customShader"],
        )?;
        for (field, max_wh) in [("spaceMark", (32u32, 32u32)), ("leftEnd", (64, 64)), ("rightEnd", (64, 64))] {
            if let Some(ev) = am.get(field).filter(|v| !v.is_null()) {
                let p = format!("assets.{field}");
                let em = obj(ev, &p, &["image", "size"], &[])?;
                let wh = size_pair(&em["size"], &format!("{p}.size"), max_wh.0, max_wh.1)?;
                let stem = bank.take_png_exact(&em["image"], wh, &p, &mut out_files)?;
                assets_out.insert(field.into(), json!({"image": stem, "size": [wh.0, wh.1]}));
            }
        }
        if let Some(cv) = am.get("cats").filter(|v| !v.is_null()) {
            let cm = obj(cv, "assets.cats", &["seating"], &["style", "scale", "offsetX", "sprites"])?;
            let mut cout = json!({"seating": choice(&cm["seating"], "assets.cats.seating", &CAT_SEATINGS)?});
            if let Some(sty) = cm.get("style").filter(|v| !v.is_null()) {
                let st = choice(sty, "assets.cats.style", &CAT_STYLES)?;
                if st != "auto" {
                    cout["style"] = json!(st);
                }
            }
            if let Some(sc) = cm.get("scale").filter(|v| !v.is_null()) {
                let s = num(sc, "assets.cats.scale", 0.65, 1.40)?;
                if (s - 1.0).abs() > 0.001 {
                    cout["scale"] = json!(s);
                }
            }
            if let Some(ox) = cm.get("offsetX").filter(|v| !v.is_null()) {
                let o = num(ox, "assets.cats.offsetX", -0.25, 0.25)?;
                if o.abs() > 0.001 {
                    cout["offsetX"] = json!(o);
                }
            }
            if let Some(sv) = cm.get("sprites").filter(|v| !v.is_null()) {
                let sm = sv.as_object().ok_or_else(|| err("assets.cats.sprites", "must be object"))?;
                let mut sout = Map::new();
                for (sname, sp) in sm {
                    if !EDGE_SPRITES.iter().any(|(n, _)| n == sname) {
                        return Err(err("assets.cats.sprites", format!("unknown sprite {sname:?}")));
                    }
                    let sp_path = format!("assets.cats.sprites.{sname}");
                    let spm = obj(sp, &sp_path, &["image", "size", "anchor"], &[])?;
                    let wh = size_pair(&spm["size"], &format!("{sp_path}.size"), 128, 128)?;
                    let anc = spm["anchor"].as_array().filter(|a| a.len() == 2)
                        .ok_or_else(|| err(&format!("{sp_path}.anchor"), "expected [x, y]"))?;
                    let ax = num(&anc[0], &format!("{sp_path}.anchor[0]"), 0.0, 1.0)?;
                    let ay = num(&anc[1], &format!("{sp_path}.anchor[1]"), 0.0, 1.0)?;
                    let stem = bank.take_png_exact(&spm["image"], wh, &sp_path, &mut out_files)?;
                    sout.insert(sname.clone(), json!({"anchor": [ax, ay], "image": stem, "size": [wh.0, wh.1]}));
                }
                cout["sprites"] = Value::Object(sout);
            }
            assets_out.insert("cats".into(), cout);
        }
        if let Some(sv) = am.get("sounds").filter(|v| !v.is_null()) {
            let sm = obj(sv, "assets.sounds", &["files", "gainDb"], &[])?;
            let gain = num(&sm["gainDb"], "assets.sounds.gainDb", -12.0, 3.0)?;
            let fm = sm["files"].as_object().ok_or_else(|| err("assets.sounds.files", "must be object"))?;
            let mut fout = Map::new();
            for (role, list) in fm {
                if !ROLES.contains(&role.as_str()) {
                    return Err(err("assets.sounds.files", format!("unknown role {role:?}")));
                }
                let arr = list.as_array().filter(|a| !a.is_empty() && a.len() <= 4)
                    .ok_or_else(|| err(&format!("assets.sounds.files.{role}"), "expected 1..=4 stems"))?;
                let mut stems = Vec::with_capacity(arr.len());
                for (i, st) in arr.iter().enumerate() {
                    stems.push(bank.take_wav(st, role, &format!("assets.sounds.files.{role}[{i}]"), &mut out_files, &mut warnings)?);
                }
                fout.insert(role.clone(), json!(stems));
            }
            assets_out.insert("sounds".into(), json!({"files": fout, "gainDb": gain}));
        }
        // Track B local-only Pro Media: 9-slice keycap PNG skin, custom TTF/OTF font, animated GIF/WebP background.
        if let Some(kv) = am.get("keycapSkin").filter(|v| !v.is_null()) {
            let km = obj(kv, "assets.keycapSkin", &["image"], &["inset"])?;
            let inset = km.get("inset").map(|v| num(v, "assets.keycapSkin.inset", 0.0, 24.0)).transpose()?.unwrap_or(8.0);
            let stem = bank.take_png_keycap(&km["image"], "assets.keycapSkin.image", &mut out_files)?;
            assets_out.insert("keycapSkin".into(), json!({"image": stem, "inset": inset}));
        }
        if let Some(fv) = am.get("font").filter(|v| !v.is_null()) {
            let fm = obj(fv, "assets.font", &["file"], &[])?;
            let (fname, raw) = bank.take_raw_file(&fm["file"], FileKind::Font, "assets.font.file")?;
            let valid_font = raw.len() >= 12
                && (&raw[..4] == b"\x00\x01\x00\x00" || &raw[..4] == b"OTTO" || &raw[..4] == b"true" || &raw[..4] == b"ttcf");
            if !valid_font {
                return Err(err("assets.font.file", "invalid TrueType/OpenType font header"));
            }
            out_files.push((fname.clone(), raw.to_vec()));
            assets_out.insert("font".into(), json!({"file": fname}));
        }
        if let Some(mv) = am.get("motionBg").filter(|v| !v.is_null()) {
            let mm = obj(mv, "assets.motionBg", &["file", "kind"], &["scrimOpacity"])?;
            let kind = choice(&mm["kind"], "assets.motionBg.kind", &MOTION_BG_KINDS)?;
            let scrim = mm.get("scrimOpacity").map(|v| num(v, "assets.motionBg.scrimOpacity", 0.0, 0.85)).transpose()?.unwrap_or(0.25);
            let (fname, raw) = bank.take_raw_file(&mm["file"], FileKind::Motion, "assets.motionBg.file")?;
            let valid_motion = match kind {
                "gif" => raw.len() >= 6 && (&raw[..6] == b"GIF87a" || &raw[..6] == b"GIF89a"),
                "webp" => raw.len() >= 12 && &raw[..4] == b"RIFF" && &raw[8..12] == b"WEBP",
                _ => false,
            };
            if !valid_motion {
                return Err(err("assets.motionBg.file", format!("invalid {kind} magic header")));
            }
            out_files.push((fname.clone(), raw.to_vec()));
            assets_out.insert("motionBg".into(), json!({"file": fname, "kind": kind, "scrimOpacity": scrim}));
        }
        if let Some(csv) = am.get("customShader").filter(|v| !v.is_null()) {
            let cm = obj(csv, "assets.customShader", &["code"], &["opacity"])?;
            let code = validate_custom_shader_code(&cm["code"])?;
            let opacity = cm
                .get("opacity")
                .filter(|v| !v.is_null())
                .map(|v| num(v, "assets.customShader.opacity", 0.05, 1.0))
                .transpose()?
                .unwrap_or(0.85);
            assets_out.insert("customShader".into(), json!({"code": code, "opacity": opacity}));
        }
    }

    // Refuse any unreferenced archive files so zero hidden payload bytes survive import.
    for &fname in bank.entries.keys() {
        if ugc_file_name(fname).is_none() {
            return Err(err("assets", format!("disallowed file name {fname:?}")));
        }
        if !bank.used.contains(fname) {
            return Err(err("assets", format!("unused file {fname:?}")));
        }
    }

    // Resolve effective deck shader precedence once in Core (B-05):
    // local `assets.customShader` overrides shareable `surface.deckShader`.
    if assets_out.contains_key("customShader") {
        if let Some(sm) = surf_out.as_object_mut() {
            sm.remove("deckShader");
        }
    }

    let mut canonical = json!({
        "effects": effects_out,
        "keycap": keycap_out,
        "layout": layout_out,
        "meta": meta_out,
        "palette": Value::Object(pal_out),
        "surface": surf_out,
        "typography": typo_out,
    });
    if !assets_out.is_empty() {
        canonical["assets"] = Value::Object(assets_out);
    }
    let has_binary_assets = !out_files.is_empty();
    out_files.push(("theme.json".into(), canonical_json(&canonical)));
    out_files.sort_by(|a, b| a.0.cmp(&b.0));

    let total_bytes: usize = out_files.iter().map(|(_, d)| d.len()).sum();
    if total_bytes > MAX_FONT_BYTES + limits::FILES_TOTAL {
        return fail(Code::TooLarge, "theme total size");
    }

    Ok(RewrittenTheme { id, name, author, has_binary_assets, files: out_files, warnings })
}

/// Builds a valid, canonical Schema 2 starter theme JSON for editors and tests.
pub fn default_theme_json(id: &str, name: &str) -> Result<String> {
    if !is_name(id) {
        return Err(err("meta.id", "invalid theme id"));
    }
    if !is_display_name(name) {
        return Err(err("meta.name", "invalid theme name"));
    }
    let v = json!({
        "effects": {
            "keyPopups": true,
            "particles": {"dark": ["#F4A8B8", "#FFD1DC"], "density": 1.0, "kind": "none", "light": ["#E8839B", "#F7B7C4"]}
        },
        "keycap": {"borderWidth": 0.5, "cornerRadius": 8.0, "opacity": 0.94, "pressStyle": "tint", "shadow": 0.35},
        "layout": {
            "bottomOffset": 0.0,
            "bottomRow": ["symbols", "toggleLang", "space", "return"],
            "keyGap": 5.0,
            "keyHeightDelta": 0,
            "quickMarks": ["，", "。", "？", "！", "、"],
            "rowGap": 10.0,
            "sideMargin": 4.0
        },
        "meta": {"base": "current", "id": id, "name": name, "schema": THEME_SCHEMA},
        "palette": {
            "dark": {
                "accent": "#F4A5B8", "barBg": "#2A2528", "deck": ["#1C191B", "#161416"], "deckAngle": 180.0,
                "ink": "#F6F0F2", "inkSecondary": "#B8AAB0", "keyBorder": "#4A4146", "keyChar": "#352F33",
                "keyText": "#FAF5F7", "keyUtility": "#282326", "pill": ["#F4A5B8", "#E38CA3"], "pillText": "#1E1418"
            },
            "light": {
                "accent": "#B83B5E", "barBg": "#FBF6F7", "deck": ["#F3EBEF", "#ECE2E8"], "deckAngle": 180.0,
                "ink": "#2B2226", "inkSecondary": "#6E5E65", "keyBorder": "#DDD0D6", "keyChar": "#FFFFFF",
                "keyText": "#231B1F", "keyUtility": "#E5DCE0", "pill": ["#B83B5E", "#9F2D4E"], "pillText": "#FFFFFF"
            }
        },
        "surface": {"glassShape": "capsule", "glassStrength": "balanced", "material": "glass"},
        "typography": {
            "candidateScale": 1.0, "caseDisplay": "auto", "fontFamily": "system",
            "fontWeight": "regular", "keyScale": 1.0, "utilityScale": 1.0
        }
    });
    let bytes = canonical_json(&v);
    String::from_utf8(bytes).map_err(|_| Error::from(Code::Internal))
}

/// Validates declarative abstract geometric decoration layers (`surface.layers`).
/// Strictly forbids text/font primitives and freeform polygon paths so vector layers
/// cannot be abused to render explicit line-art, QR codes, or spam text.
fn validate_vector_layers(v: &Value) -> Result<Vec<Value>> {
    let arr = v.as_array().ok_or_else(|| err("surface.layers", "expected array"))?;
    if arr.len() > MAX_VECTOR_LAYERS {
        return Err(err("surface.layers", format!("at most {MAX_VECTOR_LAYERS} layers allowed")));
    }
    let mut out = Vec::with_capacity(arr.len());
    let mut shape_primitives = 0usize;
    for (i, item) in arr.iter().enumerate() {
        let p = format!("surface.layers[{i}]");
        let m = item.as_object().ok_or_else(|| err(&p, "must be an object"))?;
        let kind = choice(m.get("kind").ok_or_else(|| err(&p, "missing kind"))?, &format!("{p}.kind"), &VECTOR_KINDS)?;
        if matches!(kind, "circle" | "roundedRect" | "line") {
            shape_primitives += 1;
            if shape_primitives > MAX_SHAPE_PRIMITIVES {
                return Err(err(
                    "surface.layers",
                    format!("at most {MAX_SHAPE_PRIMITIVES} circle/roundedRect/line primitives allowed"),
                ));
            }
        }
        let (_, color_s) = hex_color(m.get("color").ok_or_else(|| err(&p, "missing color"))?, &format!("{p}.color"))?;
        let dark_color = match m.get("darkColor") {
            Some(dc) if !dc.is_null() => Some(hex_color(dc, &format!("{p}.darkColor"))?.1),
            _ => None,
        };
        let opacity = num(
            m.get("opacity").ok_or_else(|| err(&p, "missing opacity"))?,
            &format!("{p}.opacity"),
            0.01,
            MAX_VECTOR_OPACITY,
        )?;

        let mut layer = Map::new();
        layer.insert("color".into(), json!(color_s));
        if let Some(dc) = dark_color {
            layer.insert("darkColor".into(), json!(dc));
        }
        layer.insert("kind".into(), json!(kind));
        layer.insert("opacity".into(), json!(opacity));
        if let Some(av) = m.get("anim").filter(|v| !v.is_null()) {
            let anim = choice(av, &format!("{p}.anim"), &LAYER_ANIMS)?;
            if anim != "none" {
                layer.insert("anim".into(), json!(anim));
            }
        }

        match kind {
            "radialGlow" => {
                let _ = obj(item, &p, &["kind", "color", "opacity", "x", "y", "radius"], &["darkColor", "anim"])?;
                layer.insert("x".into(), json!(num(&m["x"], &format!("{p}.x"), -0.25, 1.25)?));
                layer.insert("y".into(), json!(num(&m["y"], &format!("{p}.y"), -0.25, 1.25)?));
                layer.insert("radius".into(), json!(num(&m["radius"], &format!("{p}.radius"), 0.05, 1.5)?));
            }
            "circle" => {
                let _ = obj(item, &p, &["kind", "color", "opacity", "x", "y", "radius"], &["darkColor", "strokeWidth", "anim"])?;
                layer.insert("x".into(), json!(num(&m["x"], &format!("{p}.x"), -0.25, 1.25)?));
                layer.insert("y".into(), json!(num(&m["y"], &format!("{p}.y"), -0.25, 1.25)?));
                layer.insert("radius".into(), json!(num(&m["radius"], &format!("{p}.radius"), 0.01, 1.0)?));
                if let Some(sw) = m.get("strokeWidth").filter(|v| !v.is_null()) {
                    layer.insert("strokeWidth".into(), json!(num(sw, &format!("{p}.strokeWidth"), 0.0, 6.0)?));
                }
            }
            "roundedRect" => {
                let _ = obj(item, &p, &["kind", "color", "opacity", "x", "y", "w", "h"], &["darkColor", "radius", "strokeWidth", "anim"])?;
                layer.insert("x".into(), json!(num(&m["x"], &format!("{p}.x"), -0.2, 1.2)?));
                layer.insert("y".into(), json!(num(&m["y"], &format!("{p}.y"), -0.2, 1.2)?));
                layer.insert("w".into(), json!(num(&m["w"], &format!("{p}.w"), 0.02, 1.2)?));
                layer.insert("h".into(), json!(num(&m["h"], &format!("{p}.h"), 0.02, 1.2)?));
                if let Some(r) = m.get("radius").filter(|v| !v.is_null()) {
                    layer.insert("radius".into(), json!(num(r, &format!("{p}.radius"), 0.0, 0.5)?));
                }
                if let Some(sw) = m.get("strokeWidth").filter(|v| !v.is_null()) {
                    layer.insert("strokeWidth".into(), json!(num(sw, &format!("{p}.strokeWidth"), 0.0, 6.0)?));
                }
            }
            "line" => {
                let _ = obj(item, &p, &["kind", "color", "opacity", "x1", "y1", "x2", "y2"], &["darkColor", "strokeWidth", "anim"])?;
                layer.insert("x1".into(), json!(num(&m["x1"], &format!("{p}.x1"), 0.0, 1.0)?));
                layer.insert("y1".into(), json!(num(&m["y1"], &format!("{p}.y1"), 0.0, 1.0)?));
                layer.insert("x2".into(), json!(num(&m["x2"], &format!("{p}.x2"), 0.0, 1.0)?));
                layer.insert("y2".into(), json!(num(&m["y2"], &format!("{p}.y2"), 0.0, 1.0)?));
                let sw = m.get("strokeWidth").map(|v| num(v, &format!("{p}.strokeWidth"), 0.5, 6.0)).transpose()?.unwrap_or(1.0);
                layer.insert("strokeWidth".into(), json!(sw));
            }
            "wave" => {
                let _ = obj(item, &p, &["kind", "color", "opacity", "y", "amplitude", "frequency"], &["darkColor", "phase", "anim"])?;
                layer.insert("y".into(), json!(num(&m["y"], &format!("{p}.y"), 0.05, 0.95)?));
                layer.insert("amplitude".into(), json!(num(&m["amplitude"], &format!("{p}.amplitude"), 0.01, 0.25)?));
                layer.insert("frequency".into(), json!(num(&m["frequency"], &format!("{p}.frequency"), 0.5, 6.0)?));
                let ph = m.get("phase").map(|v| num(v, &format!("{p}.phase"), 0.0, 6.284)).transpose()?.unwrap_or(0.0);
                layer.insert("phase".into(), json!(ph));
            }
            "dots" => {
                let _ = obj(item, &p, &["kind", "color", "opacity", "spacing"], &["darkColor", "dotRadius", "anim"])?;
                layer.insert("spacing".into(), json!(num(&m["spacing"], &format!("{p}.spacing"), 0.025, 0.25)?));
                let dr = m.get("dotRadius").map(|v| num(v, &format!("{p}.dotRadius"), 0.5, 4.0)).transpose()?.unwrap_or(1.5);
                layer.insert("dotRadius".into(), json!(dr));
            }
            "grid" => {
                let _ = obj(item, &p, &["kind", "color", "opacity", "spacing"], &["darkColor", "strokeWidth", "anim"])?;
                layer.insert("spacing".into(), json!(num(&m["spacing"], &format!("{p}.spacing"), 0.03, 0.3)?));
                let sw = m.get("strokeWidth").map(|v| num(v, &format!("{p}.strokeWidth"), 0.5, 3.0)).transpose()?.unwrap_or(0.75);
                layer.insert("strokeWidth".into(), json!(sw));
            }
            "starfield" => {
                let _ = obj(item, &p, &["kind", "color", "opacity", "count"], &["darkColor", "seed", "anim"])?;
                layer.insert("count".into(), json!(int_i64(&m["count"], &format!("{p}.count"), 4, 80)?));
                let seed = m.get("seed").map(|v| int_i64(v, &format!("{p}.seed"), 0, 1_000_000)).transpose()?.unwrap_or(42);
                layer.insert("seed".into(), json!(seed));
            }
            "aurora" => {
                let _ = obj(item, &p, &["kind", "color", "opacity"], &["darkColor", "y", "amplitude", "frequency", "speed", "anim"])?;
                layer.insert("y".into(), json!(m.get("y").map(|v| num(v, &format!("{p}.y"), 0.05, 0.95)).transpose()?.unwrap_or(0.32)));
                layer.insert("amplitude".into(), json!(m.get("amplitude").map(|v| num(v, &format!("{p}.amplitude"), 0.02, 0.35)).transpose()?.unwrap_or(0.12)));
                layer.insert("frequency".into(), json!(m.get("frequency").map(|v| num(v, &format!("{p}.frequency"), 0.5, 4.0)).transpose()?.unwrap_or(1.6)));
                layer.insert("speed".into(), json!(m.get("speed").map(|v| num(v, &format!("{p}.speed"), 0.1, 3.0)).transpose()?.unwrap_or(0.8)));
            }
            "caustics" => {
                let _ = obj(item, &p, &["kind", "color", "opacity"], &["darkColor", "spacing", "speed", "anim"])?;
                layer.insert("spacing".into(), json!(m.get("spacing").map(|v| num(v, &format!("{p}.spacing"), 0.04, 0.30)).transpose()?.unwrap_or(0.12)));
                layer.insert("speed".into(), json!(m.get("speed").map(|v| num(v, &format!("{p}.speed"), 0.1, 3.0)).transpose()?.unwrap_or(0.9)));
            }
            "shimmer" => {
                let _ = obj(item, &p, &["kind", "color", "opacity"], &["darkColor", "angle", "width", "speed", "anim"])?;
                layer.insert("angle".into(), json!(m.get("angle").map(|v| num(v, &format!("{p}.angle"), 0.0, 180.0)).transpose()?.unwrap_or(30.0)));
                layer.insert("width".into(), json!(m.get("width").map(|v| num(v, &format!("{p}.width"), 0.05, 0.5)).transpose()?.unwrap_or(0.18)));
                layer.insert("speed".into(), json!(m.get("speed").map(|v| num(v, &format!("{p}.speed"), 0.1, 3.0)).transpose()?.unwrap_or(0.7)));
            }
            "bokeh" => {
                let _ = obj(item, &p, &["kind", "color", "opacity"], &["darkColor", "count", "seed", "speed", "anim"])?;
                layer.insert("count".into(), json!(m.get("count").map(|v| int_i64(v, &format!("{p}.count"), 4, 32)).transpose()?.unwrap_or(12)));
                layer.insert("seed".into(), json!(m.get("seed").map(|v| int_i64(v, &format!("{p}.seed"), 0, 1_000_000)).transpose()?.unwrap_or(17)));
                layer.insert("speed".into(), json!(m.get("speed").map(|v| num(v, &format!("{p}.speed"), 0.1, 3.0)).transpose()?.unwrap_or(0.6)));
            }
            "scanlines" => {
                let _ = obj(item, &p, &["kind", "color", "opacity"], &["darkColor", "spacing", "strokeWidth", "anim"])?;
                layer.insert("spacing".into(), json!(m.get("spacing").map(|v| num(v, &format!("{p}.spacing"), 0.015, 0.12)).transpose()?.unwrap_or(0.03)));
                layer.insert("strokeWidth".into(), json!(m.get("strokeWidth").map(|v| num(v, &format!("{p}.strokeWidth"), 0.5, 2.5)).transpose()?.unwrap_or(1.0)));
            }
            "repeatBars" => {
                let _ = obj(
                    item,
                    &p,
                    &["kind", "color", "opacity"],
                    &["darkColor", "orientation", "count", "x", "y", "w", "h", "strokeWidth", "metallic", "anim"],
                )?;
                let orient = m
                    .get("orientation")
                    .filter(|v| !v.is_null())
                    .map(|v| choice(v, &format!("{p}.orientation"), &["vertical", "horizontal"]))
                    .transpose()?
                    .unwrap_or("vertical");
                layer.insert("orientation".into(), json!(orient));
                layer.insert("count".into(), json!(m.get("count").map(|v| int_i64(v, &format!("{p}.count"), 4, 24)).transpose()?.unwrap_or(14)));
                layer.insert("x".into(), json!(m.get("x").map(|v| num(v, &format!("{p}.x"), 0.0, 0.95)).transpose()?.unwrap_or(0.06)));
                layer.insert("y".into(), json!(m.get("y").map(|v| num(v, &format!("{p}.y"), 0.0, 0.95)).transpose()?.unwrap_or(0.02)));
                layer.insert("w".into(), json!(m.get("w").map(|v| num(v, &format!("{p}.w"), 0.05, 1.0)).transpose()?.unwrap_or(0.88)));
                layer.insert("h".into(), json!(m.get("h").map(|v| num(v, &format!("{p}.h"), 0.05, 1.0)).transpose()?.unwrap_or(0.96)));
                layer.insert("strokeWidth".into(), json!(m.get("strokeWidth").map(|v| num(v, &format!("{p}.strokeWidth"), 1.0, 6.0)).transpose()?.unwrap_or(2.5)));
                let metallic = m.get("metallic").and_then(Value::as_bool).unwrap_or(true);
                layer.insert("metallic".into(), json!(metallic));
            }
            _ => unreachable!(),
        }
        out.push(Value::Object(layer));
    }
    Ok(out)
}

/// Parses canonical slot override target `"r<row>c<col>"` (`row` in `0..=7`, `col` in `0..=23`, no leading zeros).
pub fn parse_slot_override_target(key: &str) -> Option<(u16, u16)> {
    let rest = key.strip_prefix('r')?;
    let (r_str, c_str) = rest.split_once('c')?;
    if (r_str.len() > 1 && r_str.starts_with('0')) || (c_str.len() > 1 && c_str.starts_with('0')) {
        return None;
    }
    let row = r_str.parse::<u16>().ok()?;
    let col = c_str.parse::<u16>().ok()?;
    (row <= 7 && col <= 23).then_some((row, col))
}

pub fn is_override_target(key: &str) -> bool {
    if OVERRIDE_TARGETS.contains(&key) || parse_slot_override_target(key).is_some() {
        return true;
    }
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) => !ch.is_whitespace() && !ch.is_control() && !matches!(ch, '{' | '}' | '"' | '\\'),
        _ => false,
    }
}

/// Emission tier so general overrides precede specific ones (e.g. `symbols`/`1` before `numberPad`/`segment`/`r<row>c<col>`).
pub fn override_emit_rank(target: &str) -> u8 {
    match target {
        "row0" | "row1" | "row2" | "row3" | "row4" => 0,
        "numberPad" | "segment" | "retype" => 2,
        _ if parse_slot_override_target(target).is_some() => 3,
        _ => 1,
    }
}

fn validate_key_popup(v: &Value) -> Result<Option<Value>> {
    let m = obj(
        v,
        "keycap.popup",
        &[],
        &["shape", "fill", "darkFill", "text", "darkText", "border", "scale"],
    )?;
    let mut out = Map::new();
    if let Some(sh) = m.get("shape").filter(|x| !x.is_null()) {
        out.insert("shape".into(), json!(choice(sh, "keycap.popup.shape", &POPUP_SHAPES)?));
    }
    for cf in ["fill", "darkFill", "text", "darkText", "border"] {
        if let Some(cv) = m.get(cf).filter(|x| !x.is_null()) {
            out.insert(cf.into(), json!(hex_color(cv, &format!("keycap.popup.{cf}"))?.1));
        }
    }
    if let Some(sc) = m.get("scale").filter(|x| !x.is_null()) {
        out.insert("scale".into(), json!(num(sc, "keycap.popup.scale", 0.8, 1.4)?));
    }
    if out.is_empty() {
        Ok(None)
    } else {
        Ok(Some(Value::Object(out)))
    }
}

fn validate_stage_expr(v: &Value, path: &str) -> Result<String> {
    let raw = v.as_str().ok_or_else(|| err(path, "expected formula string"))?;
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return Err(err(path, "expected 1..=512 ASCII formula chars"));
    }
    let mut digit_run = 0usize;
    for b in trimmed.bytes() {
        let allowed = b.is_ascii_alphanumeric()
            || matches!(b, b' ' | b'_' | b'=' | b';' | b',' | b'.' | b'+' | b'-' | b'*' | b'/' | b'%' | b'(' | b')' | b'<' | b'>' | b'!' | b'&' | b'|' | b'?');
        if !allowed {
            return Err(err(path, format!("disallowed character {:?} in stage formula", b as char)));
        }
        if b.is_ascii_digit() {
            digit_run += 1;
            if digit_run >= 7 {
                return Err(err(path, "long digit runs (>= 7 digits) are forbidden"));
            }
        } else {
            digit_run = 0;
        }
    }
    for tok in trimmed.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        if matches!(tok, "while" | "for" | "do" | "goto" | "eval" | "function") {
            return Err(err(path, format!("forbidden token {tok:?} in stage formula")));
        }
    }
    Ok(trimmed.to_string())
}

fn validate_stage(v: &Value) -> Result<Value> {
    let m = obj(
        v,
        "effects.stage",
        &["mechanic"],
        &[
            "heroSprite", "obstacleSprite", "bgTint", "darkBgTint",
            "accent", "darkAccent", "hazardColor", "darkHazardColor",
            "gravity", "jumpStrength", "speed", "gapSize", "spawnRate",
            "showScore", "rules",
        ],
    )?;
    let mechanic = choice(&m["mechanic"], "effects.stage.mechanic", &STAGE_MECHANICS)?;
    let mut out = Map::new();
    out.insert("mechanic".into(), json!(mechanic));
    if let Some(hs) = m.get("heroSprite").filter(|x| !x.is_null()) {
        out.insert("heroSprite".into(), json!(choice(hs, "effects.stage.heroSprite", &STAGE_HEROES)?));
    }
    if let Some(os) = m.get("obstacleSprite").filter(|x| !x.is_null()) {
        out.insert("obstacleSprite".into(), json!(choice(os, "effects.stage.obstacleSprite", &STAGE_OBSTACLES)?));
    }
    for cf in ["bgTint", "darkBgTint", "accent", "darkAccent", "hazardColor", "darkHazardColor"] {
        if let Some(cv) = m.get(cf).filter(|x| !x.is_null()) {
            out.insert(cf.into(), json!(hex_color(cv, &format!("effects.stage.{cf}"))?.1));
        }
    }
    if let Some(g) = m.get("gravity").filter(|x| !x.is_null()) {
        out.insert("gravity".into(), json!(num(g, "effects.stage.gravity", 0.2, 3.0)?));
    }
    if let Some(j) = m.get("jumpStrength").filter(|x| !x.is_null()) {
        out.insert("jumpStrength".into(), json!(num(j, "effects.stage.jumpStrength", 0.2, 3.0)?));
    }
    if let Some(s) = m.get("speed").filter(|x| !x.is_null()) {
        out.insert("speed".into(), json!(num(s, "effects.stage.speed", 0.3, 3.0)?));
    }
    if let Some(gp) = m.get("gapSize").filter(|x| !x.is_null()) {
        out.insert("gapSize".into(), json!(num(gp, "effects.stage.gapSize", 0.15, 0.58)?));
    }
    if let Some(sp) = m.get("spawnRate").filter(|x| !x.is_null()) {
        out.insert("spawnRate".into(), json!(num(sp, "effects.stage.spawnRate", 0.3, 3.0)?));
    }
    if let Some(sc) = m.get("showScore").filter(|x| !x.is_null()) {
        out.insert("showScore".into(), json!(sc.as_bool().ok_or_else(|| err("effects.stage.showScore", "expected bool"))?));
    }
    if let Some(rv) = m.get("rules").filter(|x| !x.is_null()) {
        let rm = obj(rv, "effects.stage.rules", &[], &["init", "tick", "act", "left", "right", "hit", "goal"])?;
        let mut rout = Map::new();
        for rf in ["init", "tick", "act", "left", "right", "hit", "goal"] {
            if let Some(ev) = rm.get(rf).filter(|x| !x.is_null()) {
                rout.insert(rf.into(), json!(validate_stage_expr(ev, &format!("effects.stage.rules.{rf}"))?));
            }
        }
        if !rout.is_empty() {
            out.insert("rules".into(), Value::Object(rout));
        }
    }
    Ok(Value::Object(out))
}

fn validate_key_overrides(v: &Value) -> Result<Map<String, Value>> {
    let m = v.as_object().ok_or_else(|| err("keycap.overrides", "must be an object"))?;
    if m.len() > MAX_KEY_OVERRIDES {
        return Err(err("keycap.overrides", format!("at most {MAX_KEY_OVERRIDES} targets allowed")));
    }
    let mut out = Map::new();
    for (target, spec) in m {
        if !is_override_target(target) {
            return Err(err("keycap.overrides", format!("unknown target {target:?}")));
        }
        let p = format!("keycap.overrides.{target}");
        let sm = obj(spec, &p, &[], &["fill", "fill2", "text", "border", "cornerRadius", "glow", "label"])?;
        if sm.is_empty() {
            return Err(err(&p, "override object must set at least one property"));
        }
        let mut entry = Map::new();
        for color_field in ["fill", "fill2", "text", "border", "glow"] {
            if let Some(cv) = sm.get(color_field).filter(|v| !v.is_null()) {
                let (_, hex) = hex_color(cv, &format!("{p}.{color_field}"))?;
                entry.insert(color_field.into(), json!(hex));
            }
        }
        if let Some(cr) = sm.get("cornerRadius").filter(|v| !v.is_null()) {
            entry.insert("cornerRadius".into(), json!(num(cr, &format!("{p}.cornerRadius"), 0.0, 16.0)?));
        }
        if let Some(lbl) = sm.get("label").filter(|v| !v.is_null()) {
            let path = format!("{p}.label");
            if let Some(s) = lbl.as_str() {
                check_no_flag(&path, s)?;
            }
            let s = lbl.as_str()
                .filter(|t| is_display_name(t) && t.chars().count() <= 8)
                .ok_or_else(|| err(&path, "1..=8 display chars"))?;
            check_metadata_text(&path, s)?;
            entry.insert("label".into(), json!(s));
        }
        out.insert(target.clone(), Value::Object(entry));
    }
    Ok(out)
}

/// Validates composable mechanical & instrument telemetry nodes (`effects.rigs`, `@meow 5.0`).
fn validate_rigs(v: &Value) -> Result<Vec<Value>> {
    let arr = v.as_array().ok_or_else(|| err("effects.rigs", "expected array"))?;
    if arr.len() > MAX_RIG_NODES {
        return Err(err("effects.rigs", format!("at most {MAX_RIG_NODES} rig nodes allowed")));
    }
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let p = format!("effects.rigs[{i}]");
        let m = obj(
            item,
            &p,
            &["kind", "bind", "color"],
            &["darkColor", "x", "y", "scale", "gain", "opacity"],
        )?;
        let kind = choice(&m["kind"], &format!("{p}.kind"), &RIG_KINDS)?;
        let bind = choice(&m["bind"], &format!("{p}.bind"), &RIG_BINDS)?;
        let (_, color_s) = hex_color(&m["color"], &format!("{p}.color"))?;
        let x = m.get("x").filter(|v| !v.is_null()).map(|v| num(v, &format!("{p}.x"), 0.0, 1.0)).transpose()?.unwrap_or(0.5);
        let y = m.get("y").filter(|v| !v.is_null()).map(|v| num(v, &format!("{p}.y"), 0.0, 1.0)).transpose()?.unwrap_or(0.5);
        let scale = m.get("scale").filter(|v| !v.is_null()).map(|v| num(v, &format!("{p}.scale"), 0.15, 2.0)).transpose()?.unwrap_or(1.0);
        let gain = m.get("gain").filter(|v| !v.is_null()).map(|v| num(v, &format!("{p}.gain"), -3.0, 3.0)).transpose()?.unwrap_or(1.0);
        let opacity = m.get("opacity").filter(|v| !v.is_null()).map(|v| num(v, &format!("{p}.opacity"), 0.05, 0.85)).transpose()?.unwrap_or(0.45);
        let mut node = json!({
            "bind": bind,
            "color": color_s,
            "gain": gain,
            "kind": kind,
            "opacity": opacity,
            "scale": scale,
            "x": x,
            "y": y,
        });
        if let Some(dc) = m.get("darkColor").filter(|v| !v.is_null()) {
            node["darkColor"] = json!(hex_color(dc, &format!("{p}.darkColor"))?.1);
        }
        out.push(node);
    }
    Ok(out)
}

/// Derives the high-contrast selected-candidate pill background for one appearance (B-07):
/// starts from the darker of `pill[1]` and `accent` and darkens proportionally until white
/// `#FFFFFF` reaches at least 4.5:1 WCAG contrast ratio.
pub fn derive_contrast_pill(pill_bottom: [u8; 3], accent: [u8; 3]) -> String {
    const WHITE: [u8; 3] = [255, 255, 255];
    let base = if luminance(pill_bottom) <= luminance(accent) { pill_bottom } else { accent };
    if contrast(base, WHITE) >= 4.5 {
        return format!("#{:02X}{:02X}{:02X}", base[0], base[1], base[2]);
    }
    let scale_rgb = |s: f64| -> [u8; 3] {
        [
            (f64::from(base[0]) * s).floor().clamp(0.0, 255.0) as u8,
            (f64::from(base[1]) * s).floor().clamp(0.0, 255.0) as u8,
            (f64::from(base[2]) * s).floor().clamp(0.0, 255.0) as u8,
        ]
    };
    let mut lo = 0.0f64;
    let mut hi = 1.0f64;
    let mut best = [0u8; 3];
    for _ in 0..16 {
        let mid = (lo + hi) * 0.5;
        let cand = scale_rgb(mid);
        if contrast(cand, WHITE) >= 4.5 {
            best = cand;
            lo = mid;
        } else {
            hi = mid;
        }
    }
    format!("#{:02X}{:02X}{:02X}", best[0], best[1], best[2])
}

const DECK_SHADER_PARAMS: &[&str] = &[
    "float2", "float", "float2", "float", "float", "float", "float", "float3",
];
const CAP_SHADER_PARAMS: &[&str] = &[
    "float2", "float2", "float", "float", "float", "float3", "float3",
];
const MAX_ES2_LOOP_ITERS: i64 = 64;

const SHADER_FORBIDDEN_TOKENS: &[&str] = &[
    "while", "do", "goto", "discard", "sampler", "sampler2D", "texture",
    "texture2d", "device", "constant", "threadgroup", "kernel", "vertex", "fragment",
    "static", "inline",
];

fn strip_shader_comments(src: &str, path: &str) -> Result<String> {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            out.push(' ');
        } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            let mut closed = false;
            while i + 1 < bytes.len() {
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err(err(path, "E-SHD: unterminated block comment"));
            }
            out.push(' ');
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    Ok(out)
}

fn shader_tokens(src: &str) -> Vec<&str> {
    let bytes = src.as_bytes();
    let mut toks = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            toks.push(&src[start..i]);
        } else if b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            toks.push(&src[start..i]);
        } else if i + 1 < bytes.len()
            && matches!(
                &src[i..i + 2],
                "++" | "--" | "+=" | "-=" | "<=" | ">=" | "==" | "!="
            )
        {
            toks.push(&src[i..i + 2]);
            i += 2;
        } else {
            toks.push(&src[i..i + 1]);
            i += 1;
        }
    }
    toks
}

fn is_shader_ident(tok: &str) -> bool {
    let mut bytes = tok.bytes();
    let Some(first) = bytes.next() else { return false };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return false;
    }
    if !bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return false;
    }
    !matches!(
        tok,
        "void" | "bool" | "int" | "uint" | "float" | "half"
            | "float2" | "float3" | "float4" | "half2" | "half3" | "half4"
            | "int2" | "int3" | "int4" | "vec2" | "vec3" | "vec4"
            | "const" | "in" | "out" | "inout" | "return" | "if" | "else"
            | "for" | "while" | "do" | "break" | "continue" | "static" | "inline"
    )
}

fn parse_signed_int(toks: &[&str]) -> Option<i32> {
    match toks {
        [n] if n.bytes().all(|b| b.is_ascii_digit()) => n.parse::<i32>().ok(),
        ["+", n] if n.bytes().all(|b| b.is_ascii_digit()) => n.parse::<i32>().ok(),
        ["-", n] if n.bytes().all(|b| b.is_ascii_digit()) => n.parse::<i32>().ok().and_then(i32::checked_neg),
        _ => None,
    }
}

fn verify_shader_entry_signature(
    tokens: &[&str],
    path: &str,
    required_fn: &str,
    expected_params: &[&str],
) -> Result<()> {
    let mut found = 0usize;
    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i] == required_fn && tokens.get(i + 1) == Some(&"(") {
            if i == 0 || tokens[i - 1] != "float4" {
                return Err(err(path, format!("E-SHD: `{required_fn}` must have return type `float4`")));
            }
            let mut close = None;
            for (j, &t) in tokens.iter().enumerate().skip(i + 2) {
                if t == "(" {
                    return Err(err(path, format!("E-SHD: unexpected nested `(` in `{required_fn}` signature")));
                }
                if t == ")" {
                    close = Some(j);
                    break;
                }
            }
            let Some(close_idx) = close else {
                return Err(err(path, format!("E-SHD: unclosed parameter list in `{required_fn}`")));
            };
            if tokens.get(close_idx + 1) != Some(&"{") {
                return Err(err(path, format!("E-SHD: `{required_fn}` must be defined with `{{ ... }}`")));
            }
            let param_slice = &tokens[i + 2..close_idx];
            let params: Vec<&[&str]> = if param_slice.is_empty() {
                Vec::new()
            } else {
                param_slice.split(|&t| t == ",").collect()
            };
            if params.len() != expected_params.len() {
                return Err(err(
                    path,
                    format!(
                        "E-SHD: `{required_fn}` expects {} parameters ({}), got {}",
                        expected_params.len(),
                        expected_params.join(", "),
                        params.len()
                    ),
                ));
            }
            for (idx, (p, &expected_ty)) in params.iter().zip(expected_params).enumerate() {
                if p.len() != 2 || p[0] != expected_ty || !is_shader_ident(p[1]) {
                    return Err(err(
                        path,
                        format!(
                            "E-SHD: `{required_fn}` parameter #{idx} must have exact type `{expected_ty} <name>`"
                        ),
                    ));
                }
            }
            found += 1;
            i = close_idx + 1;
        } else {
            i += 1;
        }
    }
    if found != 1 {
        return Err(err(
            path,
            format!(
                "E-SHD: must define `float4 {required_fn}({})` exactly once",
                expected_params.join(", ")
            ),
        ));
    }
    Ok(())
}

fn verify_es2_for_loops(tokens: &[&str], path: &str, max_loops: Option<usize>) -> Result<()> {
    let mut loop_count = 0usize;
    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i] != "for" {
            i += 1;
            continue;
        }
        loop_count += 1;
        if let Some(limit) = max_loops {
            if loop_count > limit {
                return Err(err(path, format!("E-SHD: at most {limit} bounded `for` loops allowed")));
            }
        }
        if tokens.get(i + 1) != Some(&"(") {
            return Err(err(path, "E-SHD: `for` must be followed by `(`"));
        }
        let mut close = None;
        for (j, &t) in tokens.iter().enumerate().skip(i + 2) {
            if t == "(" {
                return Err(err(path, "E-SHD: ES2 `for` header cannot contain nested parentheses"));
            }
            if t == ")" {
                close = Some(j);
                break;
            }
        }
        let Some(close_idx) = close else {
            return Err(err(path, "E-SHD: unclosed `for` loop header"));
        };
        let parts: Vec<&[&str]> = tokens[i + 2..close_idx].split(|&t| t == ";").collect();
        if parts.len() != 3 {
            return Err(err(path, "E-SHD: ES2 `for` loop must have `init; cond; step`"));
        }
        let (init, cond, step) = (parts[0], parts[1], parts[2]);
        if init.len() < 4 || init[0] != "int" || !is_shader_ident(init[1]) || init[2] != "=" {
            return Err(err(path, "E-SHD: ES2 `for` init must be `int <var> = <const>`"));
        }
        let var = init[1];
        let Some(start) = parse_signed_int(&init[3..]) else {
            return Err(err(path, "E-SHD: ES2 `for` init bound must be an integer constant"));
        };
        if cond.len() < 3 || cond[0] != var || !matches!(cond[1], "<" | "<=" | ">" | ">=") {
            return Err(err(path, "E-SHD: ES2 `for` condition must be `<var> (<|<=|>|>=) <const>`"));
        }
        let op = cond[1];
        let Some(bound) = parse_signed_int(&cond[2..]) else {
            return Err(err(path, "E-SHD: ES2 `for` condition bound must be an integer constant"));
        };
        let delta: i32 = match step {
            ["++", v] | [v, "++"] if *v == var => 1,
            ["--", v] | [v, "--"] if *v == var => -1,
            [v, "+=", rest @ ..] if *v == var => match parse_signed_int(rest) {
                Some(d) if d > 0 => d,
                _ => return Err(err(path, "E-SHD: ES2 `for` step `+=` requires positive integer constant")),
            },
            [v, "-=", rest @ ..] if *v == var => match parse_signed_int(rest) {
                Some(d) if d > 0 => -d,
                _ => return Err(err(path, "E-SHD: ES2 `for` step `-=` requires positive integer constant")),
            },
            _ => {
                return Err(err(
                    path,
                    "E-SHD: ES2 `for` step must be `++i`, `i++`, `--i`, `i--`, `i += CONST`, or `i -= CONST`",
                ));
            }
        };
        let iters = match op {
            "<" | "<=" => {
                if delta <= 0 {
                    return Err(err(path, "E-SHD: ascending `for` loop requires positive step"));
                }
                let span = i64::from(bound) - i64::from(start) + if op == "<=" { 1 } else { 0 };
                if span <= 0 { 0 } else { (span + i64::from(delta) - 1) / i64::from(delta) }
            }
            ">" | ">=" => {
                if delta >= 0 {
                    return Err(err(path, "E-SHD: descending `for` loop requires negative step"));
                }
                let step_mag = -i64::from(delta);
                let span = i64::from(start) - i64::from(bound) + if op == ">=" { 1 } else { 0 };
                if span <= 0 { 0 } else { (span + step_mag - 1) / step_mag }
            }
            _ => unreachable!(),
        };
        if iters > MAX_ES2_LOOP_ITERS {
            return Err(err(
                path,
                format!("E-SHD: ES2 `for` loop exceeds max {MAX_ES2_LOOP_ITERS} iterations"),
            ));
        }
        i = close_idx + 1;
    }
    Ok(())
}

/// Validates local-only portable GPU shader formula (`assets.customShader.code`).
/// Enforces ASCII-only pure math body, exact `meowShader` signature, no `static`/`inline` or
/// texture/buffer bindings, and strict ES2 constant-bound `for` loops so both Metal and AGSL compile.
fn validate_custom_shader_code(v: &Value) -> Result<String> {
    let raw = v.as_str().ok_or_else(|| err("assets.customShader.code", "expected string"))?;
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim();
    if trimmed.len() < 16 || trimmed.len() > MAX_CUSTOM_SHADER_BYTES {
        return Err(err(
            "assets.customShader.code",
            format!("expected 16..={MAX_CUSTOM_SHADER_BYTES} ASCII chars"),
        ));
    }
    for b in trimmed.bytes() {
        if !(b.is_ascii_graphic() || b == b' ' || b == b'\n' || b == b'\t') {
            return Err(err("assets.customShader.code", "only printable ASCII and whitespace allowed"));
        }
        if b == b'#' {
            return Err(err("assets.customShader.code", "preprocessor directives ('#') are forbidden"));
        }
    }
    for tok in trimmed.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        if SHADER_FORBIDDEN_TOKENS.contains(&tok) {
            return Err(err("assets.customShader.code", format!("forbidden shader token {tok:?}")));
        }
    }
    let stripped = strip_shader_comments(trimmed, "assets.customShader.code")?;
    let tokens = shader_tokens(&stripped);
    verify_shader_entry_signature(&tokens, "assets.customShader.code", "meowShader", DECK_SHADER_PARAMS)?;
    verify_es2_for_loops(&tokens, "assets.customShader.code", None)?;
    Ok(trimmed.to_string())
}

/// Validates shareable pure-math GPU shaders (`surface.deckShader` and `keycap.capShader`, `@meow 6.0`).
/// Enforces ASCII-only pure math without string literals, preprocessor directives, textures,
/// `static`/`inline`, long digit runs (>= 7 digits), exact entry-point signature, and at most 2
/// strict ES2 constant-bound `for` loops.
fn validate_shareable_shader_obj(
    v: &Value,
    path: &str,
    required_fn: &str,
    expected_params: &[&str],
) -> Result<Value> {
    let m = obj(v, path, &["code"], &["opacity"])?;
    let code_path = format!("{path}.code");
    let raw = m["code"].as_str().ok_or_else(|| err(&code_path, "expected string"))?;
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let canonical_code = normalized
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let trimmed = canonical_code.as_str();
    if trimmed.len() < 24 || trimmed.len() > MAX_SHAREABLE_SHADER_BYTES {
        return Err(err(&code_path, format!("expected 24..={MAX_SHAREABLE_SHADER_BYTES} ASCII chars")));
    }
    let mut digit_run = 0usize;
    for b in trimmed.bytes() {
        if !(b.is_ascii_graphic() || b == b' ' || b == b'\n' || b == b'\t') {
            return Err(err(&code_path, "only printable ASCII and whitespace allowed"));
        }
        if matches!(b, b'#' | b'@' | b'"' | b'\'') {
            return Err(err(&code_path, "preprocessor directives and string/char literals are forbidden"));
        }
        if b.is_ascii_digit() {
            digit_run += 1;
            if digit_run >= 7 {
                return Err(err(&code_path, "long digit runs (>= 7 digits) are forbidden"));
            }
        } else {
            digit_run = 0;
        }
    }
    for tok in trimmed.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        if SHADER_FORBIDDEN_TOKENS.contains(&tok) {
            return Err(err(&code_path, format!("forbidden shader token {tok:?}")));
        }
    }
    let stripped = strip_shader_comments(trimmed, &code_path)?;
    let tokens = shader_tokens(&stripped);
    verify_shader_entry_signature(&tokens, &code_path, required_fn, expected_params)?;
    verify_es2_for_loops(&tokens, &code_path, Some(2))?;
    let opacity = m
        .get("opacity")
        .filter(|x| !x.is_null())
        .map(|x| num(x, &format!("{path}.opacity"), 0.05, 1.0))
        .transpose()?
        .unwrap_or(0.80);
    Ok(json!({"code": trimmed, "opacity": opacity}))
}

fn validate_circadian(v: &Value) -> Result<Option<Value>> {
    let m = obj(
        v,
        "surface.circadian",
        &["enabled"],
        &["warmthShift", "dawnTint", "noonTint", "duskTint", "nightTint"],
    )?;
    let enabled = m["enabled"].as_bool().ok_or_else(|| err("surface.circadian.enabled", "expected bool"))?;
    if !enabled {
        return Ok(None);
    }
    let warmth = m
        .get("warmthShift")
        .filter(|x| !x.is_null())
        .map(|x| num(x, "surface.circadian.warmthShift", 0.0, 1.0))
        .transpose()?
        .unwrap_or(0.5);
    let mut out = Map::new();
    out.insert("enabled".into(), json!(true));
    out.insert("warmthShift".into(), json!(warmth));
    for field in ["dawnTint", "noonTint", "duskTint", "nightTint"] {
        if let Some(cv) = m.get(field).filter(|x| !x.is_null()) {
            out.insert(field.into(), json!(hex_color(cv, &format!("surface.circadian.{field}"))?.1));
        }
    }
    Ok(Some(Value::Object(out)))
}

fn validate_motifs(v: &Value) -> Result<Vec<Value>> {
    let arr = v.as_array().ok_or_else(|| err("surface.motifs", "expected array"))?;
    if arr.len() > MAX_MOTIFS {
        return Err(err("surface.motifs", format!("at most {MAX_MOTIFS} motifs allowed")));
    }
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let p = format!("surface.motifs[{i}]");
        let m = obj(
            item,
            &p,
            &["kind", "color"],
            &["darkColor", "x", "y", "scale", "rotation", "opacity"],
        )?;
        let kind = choice(&m["kind"], &format!("{p}.kind"), &MOTIF_KINDS)?;
        let (_, color_s) = hex_color(&m["color"], &format!("{p}.color"))?;
        let x = m.get("x").filter(|x| !x.is_null()).map(|x| num(x, &format!("{p}.x"), -0.1, 1.1)).transpose()?.unwrap_or(0.5);
        let y = m.get("y").filter(|x| !x.is_null()).map(|x| num(x, &format!("{p}.y"), -0.1, 1.1)).transpose()?.unwrap_or(0.5);
        let scale = m.get("scale").filter(|x| !x.is_null()).map(|x| num(x, &format!("{p}.scale"), 0.2, 2.5)).transpose()?.unwrap_or(1.0);
        let rotation = m.get("rotation").filter(|x| !x.is_null()).map(|x| num(x, &format!("{p}.rotation"), -180.0, 180.0)).transpose()?.unwrap_or(0.0);
        let opacity = m.get("opacity").filter(|x| !x.is_null()).map(|x| num(x, &format!("{p}.opacity"), 0.05, 0.80)).transpose()?.unwrap_or(0.35);
        let mut node = json!({
            "color": color_s,
            "kind": kind,
            "opacity": opacity,
            "rotation": rotation,
            "scale": scale,
            "x": x,
            "y": y,
        });
        if let Some(dc) = m.get("darkColor").filter(|x| !x.is_null()) {
            node["darkColor"] = json!(hex_color(dc, &format!("{p}.darkColor"))?.1);
        }
        out.push(node);
    }
    Ok(out)
}

fn validate_key_spatial(v: &Value) -> Result<Option<Value>> {
    let m = obj(
        v,
        "keycap.spatial",
        &[],
        &[
            "gradientMode", "gradientColors", "darkGradientColors", "gradientStrength",
            "zoneRule", "zoneFill", "darkZoneFill", "jitterAngle", "jitterRadius", "handDrawn",
        ],
    )?;
    let mut out = Map::new();
    let gmode = m
        .get("gradientMode")
        .filter(|x| !x.is_null())
        .map(|x| choice(x, "keycap.spatial.gradientMode", &SPATIAL_GRADIENTS))
        .transpose()?
        .unwrap_or("none");
    if gmode != "none" {
        out.insert("gradientMode".into(), json!(gmode));
        if let Some(gc) = m.get("gradientColors").filter(|x| !x.is_null()) {
            let cols = color_list(gc, "keycap.spatial.gradientColors", 2, 4)?;
            out.insert("gradientColors".into(), json!(cols.into_iter().map(|(_, s)| s).collect::<Vec<_>>()));
        }
        if let Some(dgc) = m.get("darkGradientColors").filter(|x| !x.is_null()) {
            let cols = color_list(dgc, "keycap.spatial.darkGradientColors", 2, 4)?;
            out.insert("darkGradientColors".into(), json!(cols.into_iter().map(|(_, s)| s).collect::<Vec<_>>()));
        }
        let gstr = m
            .get("gradientStrength")
            .filter(|x| !x.is_null())
            .map(|x| num(x, "keycap.spatial.gradientStrength", 0.0, 1.0))
            .transpose()?
            .unwrap_or(0.65);
        out.insert("gradientStrength".into(), json!(gstr));
    }
    let zrule = m
        .get("zoneRule")
        .filter(|x| !x.is_null())
        .map(|x| choice(x, "keycap.spatial.zoneRule", &ZONE_RULES))
        .transpose()?
        .unwrap_or("none");
    if zrule != "none" {
        out.insert("zoneRule".into(), json!(zrule));
        if let Some(zf) = m.get("zoneFill").filter(|x| !x.is_null()) {
            out.insert("zoneFill".into(), json!(hex_color(zf, "keycap.spatial.zoneFill")?.1));
        }
        if let Some(dzf) = m.get("darkZoneFill").filter(|x| !x.is_null()) {
            out.insert("darkZoneFill".into(), json!(hex_color(dzf, "keycap.spatial.darkZoneFill")?.1));
        }
    }
    if let Some(ja) = m.get("jitterAngle").filter(|x| !x.is_null()) {
        let v_ja = num(ja, "keycap.spatial.jitterAngle", 0.0, 1.8)?;
        if v_ja > 0.0 {
            out.insert("jitterAngle".into(), json!(v_ja));
        }
    }
    if let Some(jr) = m.get("jitterRadius").filter(|x| !x.is_null()) {
        let v_jr = num(jr, "keycap.spatial.jitterRadius", 0.0, 3.0)?;
        if v_jr > 0.0 {
            out.insert("jitterRadius".into(), json!(v_jr));
        }
    }
    if let Some(hd) = m.get("handDrawn").filter(|x| !x.is_null()) {
        let style = choice(hd, "keycap.spatial.handDrawn", &HAND_DRAWN_STYLES)?;
        if style != "none" {
            out.insert("handDrawn".into(), json!(style));
        }
    }
    if out.is_empty() {
        Ok(None)
    } else {
        Ok(Some(Value::Object(out)))
    }
}

fn validate_artisan_caps(v: &Value) -> Result<Map<String, Value>> {
    let m = v.as_object().ok_or_else(|| err("keycap.artisan", "must be an object"))?;
    if m.len() > MAX_ARTISAN_CAPS {
        return Err(err("keycap.artisan", format!("at most {MAX_ARTISAN_CAPS} artisan caps allowed")));
    }
    let mut out = Map::new();
    for (target, spec) in m {
        if !is_override_target(target) {
            return Err(err("keycap.artisan", format!("unknown artisan target {target:?}")));
        }
        let p = format!("keycap.artisan.{target}");
        let sm = obj(spec, &p, &["motif", "accent"], &["darkAccent", "resinDepth"])?;
        let motif = choice(&sm["motif"], &format!("{p}.motif"), &MOTIF_KINDS)?;
        let (_, accent_s) = hex_color(&sm["accent"], &format!("{p}.accent"))?;
        let resin = sm
            .get("resinDepth")
            .filter(|x| !x.is_null())
            .map(|x| num(x, &format!("{p}.resinDepth"), 0.0, 1.0))
            .transpose()?
            .unwrap_or(0.65);
        let mut entry = json!({
            "accent": accent_s,
            "motif": motif,
            "resinDepth": resin,
        });
        if let Some(da) = sm.get("darkAccent").filter(|x| !x.is_null()) {
            entry["darkAccent"] = json!(hex_color(da, &format!("{p}.darkAccent"))?.1);
        }
        out.insert(target.clone(), entry);
    }
    Ok(out)
}

fn validate_kinematics(v: &Value) -> Result<Option<Value>> {
    let m = obj(
        v,
        "effects.kinematics",
        &[],
        &["stiffness", "damping", "sinkDepth", "neighborRipple", "edgeTilt"],
    )?;
    if m.is_empty() {
        return Ok(None);
    }
    let stiffness = m.get("stiffness").filter(|x| !x.is_null()).map(|x| num(x, "effects.kinematics.stiffness", 80.0, 600.0)).transpose()?.unwrap_or(260.0);
    let damping = m.get("damping").filter(|x| !x.is_null()).map(|x| num(x, "effects.kinematics.damping", 0.25, 1.2)).transpose()?.unwrap_or(0.68);
    let sink = m.get("sinkDepth").filter(|x| !x.is_null()).map(|x| num(x, "effects.kinematics.sinkDepth", 0.5, 6.0)).transpose()?.unwrap_or(2.2);
    let ripple = m.get("neighborRipple").filter(|x| !x.is_null()).map(|x| num(x, "effects.kinematics.neighborRipple", 0.0, 1.0)).transpose()?.unwrap_or(0.0);
    let tilt = m.get("edgeTilt").filter(|x| !x.is_null()).map(|x| num(x, "effects.kinematics.edgeTilt", 0.0, 8.0)).transpose()?.unwrap_or(0.0);
    Ok(Some(json!({
        "damping": damping,
        "edgeTilt": tilt,
        "neighborRipple": ripple,
        "sinkDepth": sink,
        "stiffness": stiffness,
    })))
}
