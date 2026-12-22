//! Keyboard cat sprites (米米莫 / 莫莫) for the reference raster: the iOS asset-catalog PNGs the
//! keyboard draws, picked per `CAT` op by the art table of `HOSTS.md` §3.1.

use meowpuut_script::drawlist::{
    cat_style, CAT_POSE_CHEER, CAT_POSE_LOAF, CAT_POSE_SIT, CAT_POSE_SLEEP, CAT_STYLE_CENTENARY, CAT_STYLE_CLASSIC,
    CAT_STYLE_PIXEL, CAT_STYLE_TAIL,
};
#[cfg(feature = "png-export")]
use std::path::Path;

/// One decoded sprite: straight-alpha RGBA8, row-major.
struct Art {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
    /// Pixel art is magnified by nearest neighbour, as iOS does (`CatLayersView` filters).
    nearest: bool,
}

/// Every sprite the art table can name, keyed by asset name.
pub struct RefCats {
    arts: Vec<(String, Art)>,
}

const WHO: [&str; 2] = ["mimimo", "momo"];

/// The asset catalog (relative to the iOS root) and asset name for a `CAT` op, or `None` when the
/// art draws nothing (莫莫's tail).
fn asset(who: u8, pose: u8, cat_flags: u16) -> Option<(&'static str, String)> {
    let cat = WHO[usize::from(who.min(1))];
    Some(match cat_style(cat_flags) {
        CAT_STYLE_PIXEL => ("MobileSkinArt.xcassets", format!("pixel_{cat}")),
        CAT_STYLE_CLASSIC => ("MobileSkinArt.xcassets", format!("classic_{cat}")),
        CAT_STYLE_TAIL if who == 0 => ("MobileSkinArt.xcassets", "classic_mimimo_tail".into()),
        CAT_STYLE_TAIL => return None,
        CAT_STYLE_CENTENARY => {
            let p = match pose {
                CAT_POSE_LOAF | CAT_POSE_SLEEP => "doze",
                CAT_POSE_CHEER => "cheer",
                _ => "idle",
            };
            ("Keyboard/CentenaryCats.xcassets", format!("{cat}_centenary_{p}"))
        }
        _ => {
            let p = match pose {
                CAT_POSE_LOAF => "edge_lounge",
                CAT_POSE_SIT => "edge_rest",
                _ => "edge_peek",
            };
            ("Keyboard/Cats.xcassets", format!("{cat}_{p}"))
        }
    })
}

impl RefCats {
    /// Loads every sprite of the art table from `ios_root` (the iOS app folder, `…/iOS`, that holds
    /// `Keyboard/Cats.xcassets`, `Keyboard/CentenaryCats.xcassets` and `MobileSkinArt.xcassets`).
    #[cfg(feature = "png-export")]
    pub fn load(ios_root: &Path) -> Result<RefCats, String> {
        let mut arts: Vec<(String, Art)> = Vec::new();
        for style in [0u16, CAT_STYLE_PIXEL, CAT_STYLE_CLASSIC, CAT_STYLE_CENTENARY, CAT_STYLE_TAIL] {
            for who in 0u8..2 {
                for pose in 0u8..=12 {
                    let Some((catalog, name)) = asset(who, pose, style << 1) else { continue };
                    if arts.iter().any(|(n, _)| *n == name) {
                        continue;
                    }
                    let mut art = load_imageset(&ios_root.join(catalog).join(format!("{name}.imageset")))?;
                    art.nearest = style == CAT_STYLE_PIXEL;
                    arts.push((name, art));
                }
            }
        }
        Ok(RefCats { arts })
    }

    fn art(&self, who: u8, pose: u8, cat_flags: u16) -> Option<&Art> {
        let (_, name) = asset(who, pose, cat_flags)?;
        let found = self.arts.iter().find(|(n, _)| *n == name);
        Some(&found.unwrap_or_else(|| panic!("RefCats: `{name}` is in the art table but was not loaded")).1)
    }

    /// Texel size of the art a `CAT` op draws, or `None` when it draws nothing.
    pub fn art_size(&self, who: u8, pose: u8, cat_flags: u16) -> Option<(u32, u32)> {
        self.art(who, pose, cat_flags).map(|a| (a.w, a.h))
    }

    /// Straight-alpha `0xRRGGBBAA` at canvas fraction `(u, v)` in `0..=1`, bilinear (nearest for
    /// pixel art) with premultiplied interpolation so edges keep their colour.
    pub fn sample(&self, who: u8, pose: u8, cat_flags: u16, u: f32, v: f32) -> u32 {
        let Some(a) = self.art(who, pose, cat_flags) else { return 0 };
        let (fx, fy) = (u * a.w as f32 - 0.5, v * a.h as f32 - 0.5);
        let texel = |x: i64, y: i64| -> [f32; 4] {
            let x = x.clamp(0, i64::from(a.w) - 1) as usize;
            let y = y.clamp(0, i64::from(a.h) - 1) as usize;
            let i = (y * a.w as usize + x) * 4;
            let al = f32::from(a.rgba[i + 3]) / 255.0;
            [f32::from(a.rgba[i]) * al, f32::from(a.rgba[i + 1]) * al, f32::from(a.rgba[i + 2]) * al, al]
        };
        let p = if a.nearest {
            texel(fx.round() as i64, fy.round() as i64)
        } else {
            let (x0, y0) = (fx.floor(), fy.floor());
            let (tx, ty) = (fx - x0, fy - y0);
            let (x0, y0) = (x0 as i64, y0 as i64);
            let (c00, c10, c01, c11) = (texel(x0, y0), texel(x0 + 1, y0), texel(x0, y0 + 1), texel(x0 + 1, y0 + 1));
            core::array::from_fn(|k| {
                let top = c00[k] + (c10[k] - c00[k]) * tx;
                let bot = c01[k] + (c11[k] - c01[k]) * tx;
                top + (bot - top) * ty
            })
        };
        if p[3] <= 0.0 {
            return 0;
        }
        let ch = |c: f32| (c / p[3]).round().clamp(0.0, 255.0) as u32;
        (ch(p[0]) << 24) | (ch(p[1]) << 16) | (ch(p[2]) << 8) | (p[3] * 255.0).round().clamp(0.0, 255.0) as u32
    }
}

/// The @3x PNG of an imageset (or its only PNG when it has a single scale-less image).
#[cfg(feature = "png-export")]
fn load_imageset(dir: &Path) -> Result<Art, String> {
    let contents = dir.join("Contents.json");
    let bytes = std::fs::read(&contents).map_err(|e| format!("{}: {e}", contents.display()))?;
    let json: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", contents.display()))?;
    let images = json["images"].as_array().ok_or_else(|| format!("{}: no `images` array", contents.display()))?;
    let with_file: Vec<&serde_json::Value> = images.iter().filter(|i| i["filename"].is_string()).collect();
    let pick = with_file
        .iter()
        .find(|i| i["scale"].as_str() == Some("3x"))
        .or_else(|| match with_file.as_slice() {
            [only] if only["scale"].is_null() => Some(only),
            _ => None,
        })
        .ok_or_else(|| format!("{}: no @3x image", contents.display()))?;
    let file = dir.join(pick["filename"].as_str().expect("filtered on is_string"));
    let reader = std::io::BufReader::new(std::fs::File::open(&file).map_err(|e| format!("{}: {e}", file.display()))?);
    let mut dec = png::Decoder::new(reader);
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut rd = dec.read_info().map_err(|e| format!("{}: {e}", file.display()))?;
    let size = rd.output_buffer_size().ok_or_else(|| format!("{}: image too large", file.display()))?;
    let mut buf = vec![0u8; size];
    let info = rd.next_frame(&mut buf).map_err(|e| format!("{}: {e}", file.display()))?;
    if info.color_type != png::ColorType::Rgba {
        return Err(format!("{}: expected RGBA, got {:?}", file.display(), info.color_type));
    }
    buf.truncate(info.buffer_size());
    Ok(Art { w: info.width, h: info.height, rgba: buf, nearest: false })
}
