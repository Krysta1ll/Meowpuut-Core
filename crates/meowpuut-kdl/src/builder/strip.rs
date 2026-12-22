//! A theme's pictures for a candidate window on a computer. There is no keyboard there: of the theme only `view bar`,
//! `view pill` and the cats of `view overlay` are drawn, as pictures the client lays under and over its own words.
//! Nothing here runs per key: a plate is drawn when its size changes, the cats while they move.

use meowpuut_script::drawlist::view_eval::ViewKey;
use meowpuut_script::drawlist::{Encoder, FrameState, ParticleShape, PoseOut, Scene, SceneEvent};
use meowpuut_script::host::{HostId, ImageSlotTable};

use super::*;
use crate::raster::{ParticleTexture, Rasterizer};

/// The overlay is drawn over a keyboard of this size, as on a phone held upright; only the cats' part of it is kept.
const VIEW: (f32, f32) = (390.0, 200.0);
/// How far from its resting place a cat may reach, in points.
const REACH: f32 = 10.0;
/// How far a plate's picture goes past its box on every side, in points: its shadows fall outside it.
pub const BLEED: f32 = 12.0;
/// Side of the plate that may stand for every larger one, and how much of it round its middle must be the same.
const SMALL: f32 = 160.0;
const SAME: f32 = 48.0;

/// Premultiplied `0xAARRGGBB`, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

impl Picture {
    /// The columns round the middle are all one.
    fn same_across(&self, scale: f32) -> bool {
        let (middle, reach) = (self.width as usize / 2, (SAME * scale / 2.0) as usize);
        self.pixels.chunks_exact(self.width as usize).all(|row| row[middle - reach..middle + reach].iter().all(|p| *p == row[middle]))
    }

    fn same_down(&self, scale: f32) -> bool {
        let (middle, reach, width) = (self.height as usize / 2, (SAME * scale / 2.0) as usize, self.width as usize);
        let row = |y: usize| &self.pixels[y * width..(y + 1) * width];
        (middle - reach..middle + reach).all(|y| row(y) == row(middle))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plate {
    /// Under one row of words.
    Bar,
    /// Under the selected word.
    Pill,
    /// Under many rows: what the keyboard lays under its open page of words.
    Panel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub dark: bool,
    /// The hour of the day with its part gone, 0 to 24.
    pub hour: f32,
    pub date: (u16, u8, u8),
    pub scale: f32,
}

/// A theme and its decoded pictures.
pub struct StripTheme {
    source: String,
    images: ImageSlotTable,
    textures: Vec<ParticleTexture>,
}

/// The cats at the right end: their list and what they are doing.
pub struct StripCats {
    list: Vec<u8>,
    scene: Scene,
    poses: Vec<PoseOut>,
    scale: f32,
    /// Of their pictures, in points.
    pub size: (f32, f32),
    /// Where the pictures go, in points: from the window's right edge in to the picture's right edge, and from the bar's
    /// top down to the picture's top.
    pub place: (f32, f32),
}

#[derive(Debug)]
pub enum StripError {
    Theme(String),
    /// A picture the theme names is missing or is not a still WebP.
    Image(String),
}

impl StripTheme {
    /// `image` gives the WebP bytes of a picture the theme names (`img:<sha256>`).
    pub fn new(source: &str, mut image: impl FnMut(&str) -> Option<Vec<u8>>) -> Result<Self, StripError> {
        let theme = |e: &dyn std::fmt::Debug| StripError::Theme(format!("{e:?}"));
        let ids = meowpuut_script::image_ids(source, Some("keyboard.theme")).map_err(|e| theme(&e))?.value;
        let textures = ids
            .iter()
            .map(|id| {
                let id = id.as_id_string();
                image(&id).and_then(|b| webp(&b)).ok_or(StripError::Image(id))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let sizes: Vec<_> = textures.iter().map(|t| (t.width as u16, t.height as u16)).collect();
        let images = ImageSlotTable::bind(HostId::KeyboardTheme, &ids, &sizes).map_err(|e| theme(&e))?;
        Ok(Self { source: source.to_owned(), images, textures })
    }

    /// `box.barW` is 0 here and nowhere else a bar has a height: a theme that draws its window otherwise than its keyboard asks that.
    fn layout(&self, look: Look, bar_y: f32, bar_h: f32) -> LayoutState {
        LayoutState { view_w: VIEW.0, view_h: VIEW.1, bar_y, bar_w: 0.0, bar_h, dark: look.dark, hour: look.hour, date: look.date, images: self.images.clone(), keys: Vec::new(), candidates: Vec::new(), ..LayoutState::default() }
    }

    /// The plate for a `w` × `h` box with [`BLEED`] around it, and whether it is a smaller one whose middle is the same all
    /// along: that one serves every size (of the same height, for a bar) by stretching its middle column, and a panel's
    /// middle row. A row of words changes its width at every key. `None`: the theme leaves this one to the client.
    pub fn plate(&self, plate: Plate, w: f32, h: f32, look: Look) -> Result<Option<(Picture, bool)>, BuildError> {
        if plate != Plate::Pill && w > SMALL {
            let small_h = if plate == Plate::Panel { SMALL } else { h };
            if small_h <= h {
                let Some(small) = self.plate_at(plate, SMALL, small_h, look)? else { return Ok(None) };
                if small.same_across(look.scale) && (plate == Plate::Bar || small.same_down(look.scale)) {
                    return Ok(Some((small, true)));
                }
            }
        }
        Ok(self.plate_at(plate, w, h, look)?.map(|p| (p, false)))
    }

    fn plate_at(&self, plate: Plate, w: f32, h: f32, look: Look) -> Result<Option<Picture>, BuildError> {
        let mut env = ViewEnv { box_w: w, box_h: h, ..view_env_for_layout(&self.layout(look, 0.0, h), 0.0) };
        let name = match plate {
            Plate::Bar => "bar",
            Plate::Pill => "pill",
            Plate::Panel => {
                env.keys = vec![ViewKey { x: 0.0, y: 0.0, w, h, row: 0, col: 0, role: KeyRole::Panel as u8, dimmed: false, hint: false, name: PANEL_NAME, head: [0.0; 4] }];
                "keycap"
            }
        };
        let Some(view) = bake_key_views_for_kdl(&self.source, &ParamOverrides::default(), &env, name).map_err(BuildError::Script)?.value.pop() else { return Ok(None) };
        let size = (w + 2.0 * BLEED, h + 2.0 * BLEED);
        let mut enc = Encoder::new(size.0, size.1, BudgetCfg::KEYBOARD_THEME);
        enc.push();
        enc.translate(BLEED, BLEED);
        enc.append_list(&view).expect("a view's list comes from our own encoder");
        enc.pop();
        Ok(Some(picture(&self.raster(&enc.finish(), size, look.scale, Vec::new()), size, look.scale)))
    }

    /// The cats over a bar `bar_h` points high. `None`: the theme has none.
    pub fn cats(&self, bar_h: f32, look: Look, now_ms: f64) -> Result<Option<StripCats>, BuildError> {
        let bar_y = VIEW.1 / 2.0;
        let layout = self.layout(look, bar_y, bar_h);
        let resolved = bake_meow(&self.source, &ParamOverrides::default(), &layout)?;
        let model = &resolved.model;
        if model.touch.puppets.is_empty() {
            return Ok(None);
        }
        let draw = |x: f32, y: f32| {
            // The whole keyboard's size, whatever part is kept: a list's coordinates may go no further than four times its size.
            let mut enc = Encoder::new(VIEW.0, VIEW.1, BudgetCfg::KEYBOARD_THEME);
            for p in &model.touch.puppets {
                enc.rig(&p.rig);
            }
            enc.push();
            enc.translate(-x, -y);
            emit::emit_overlay(&mut enc, model, if look.dark { &model.dark } else { &model.light }, &layout, None);
            enc.pop();
            enc.finish()
        };
        // Where they are at rest, in whole points; the list they are drawn from holds that part only.
        let whole = draw(0.0, 0.0);
        let mut scene = Scene::default();
        scene.load(&whole, now_ms);
        let mut poses = Vec::new();
        scene.frame(now_ms, &mut poses);
        let Some([x0, y0, x1, y1]) = painted(self.raster(&whole, VIEW, 1.0, poses.clone()).pixels(), VIEW.0 as u32) else { return Ok(None) };
        let (x, y) = ((x0 as f32 - REACH).max(0.0), (y0 as f32 - REACH).max(0.0));
        let size = ((x1 as f32 + REACH).min(VIEW.0) - x, (y1 as f32 + REACH).min(VIEW.1) - y);
        let list = draw(x, y);
        scene = Scene::default();
        scene.load(&list, now_ms);
        Ok(Some(StripCats { list, scene, poses, scale: look.scale, size, place: (VIEW.0 - x - size.0, y - bar_y) }))
    }

    fn raster(&self, list: &[u8], (w, h): (f32, f32), scale: f32, poses: Vec<PoseOut>) -> Rasterizer<'static> {
        let mut r = Rasterizer::new(w, h, scale, None);
        for (slot, texture) in self.textures.iter().enumerate() {
            r.set_particle_texture(ParticleShape::Image, slot as u16, texture.clone());
        }
        r.poses = poses;
        r.replay(list, &FrameState::default()).expect("a list our own encoder wrote is valid");
        r
    }
}

impl StripCats {
    pub fn tell(&mut self, event: SceneEvent, now_ms: f64) {
        self.scene.tell(event, now_ms);
    }

    /// The cats at `now_ms`, and how long they stay so: 0 = draw the next frame too, `None` = until something is told.
    pub fn frame(&mut self, theme: &StripTheme, now_ms: f64) -> (Picture, Option<f32>) {
        let wait = self.scene.frame(now_ms, &mut self.poses);
        (picture(&theme.raster(&self.list, self.size, self.scale, self.poses.clone()), self.size, self.scale), wait)
    }
}

fn painted(pixels: &[[f32; 4]], width: u32) -> Option<[i32; 4]> {
    pixels.iter().enumerate().filter(|(_, p)| p[3] > 0.0).fold(None, |box_, (i, _)| {
        let (x, y) = ((i as u32 % width) as i32, (i as u32 / width) as i32);
        let [a, b, c, d] = box_.unwrap_or([x, y, x + 1, y + 1]);
        Some([a.min(x), b.min(y), c.max(x + 1), d.max(y + 1)])
    })
}

fn picture(r: &Rasterizer<'_>, (w, h): (f32, f32), scale: f32) -> Picture {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    let (width, height) = Rasterizer::size_px(w, h, scale);
    Picture { width, height, pixels: r.pixels().iter().map(|&[r, g, b, a]| byte(a) << 24 | byte(r) << 16 | byte(g) << 8 | byte(b)).collect() }
}

fn webp(bytes: &[u8]) -> Option<ParticleTexture> {
    let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (width, height) = decoder.dimensions();
    let mut data = vec![0; decoder.output_buffer_size()?];
    decoder.read_image(&mut data).ok()?;
    let rgba = if decoder.has_alpha() { data } else { data.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect() };
    Some(ParticleTexture { width, height, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cat 12 points wide at the right end: its picture is a twelfth of the keyboard, its coordinates are not.
    const SMALL_CAT: &str = r#"@meow 8.0 for keyboard.theme
surface {
  cats: hidden
}
rigs {
  puppet channels none
  puppet states rest
  moment home rest
}
view overlay {
  draw.path(#402010, {width: 1}) {
    path.move(360, box.barY)
    path.quad(366, box.barY - 4, 372, box.barY)
  }
}
"#;

    #[test]
    fn a_small_cat_far_from_the_left_is_drawn() {
        let theme = StripTheme::new(SMALL_CAT, |_| None).expect("reads");
        let look = Look { dark: false, hour: 12.0, date: (2026, 12, 20), scale: 2.0 };
        let mut cats = theme.cats(44.0, look, 0.0).expect("builds").expect("a cat");
        assert!(cats.size.0 * 4.0 < 360.0, "the picture is small enough to tell");
        assert!(cats.frame(&theme, 0.0).0.pixels.iter().any(|p| *p != 0));
    }
}
