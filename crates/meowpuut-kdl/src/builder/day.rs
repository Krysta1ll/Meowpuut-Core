//! The gates of a theme that reads the time (`clock.hour`, `date.*`): what the others judge at noon is judged at every
//! hour of the day here. Such a picture changes once a minute, so the day itself cannot flash; what a view draws at one
//! hour only still can, and can put a legend on a fill it is not read on.

use super::*;
use crate::raster::Rasterizer;

/// A legend's worst contrast is of the glyphs' solid part: at 2 px a point every legend has one.
const SCALE: f32 = 2.0;

/// Without its type: the same picture under the legends. Any valid list.
fn without_text(list: &[u8]) -> Vec<u8> {
    let mut out = list[..HEADER_LEN].to_vec();
    let mut at = HEADER_LEN;
    let mut ops = 0u16;
    while at < list.len() {
        let size = usize::from(u16::from_le_bytes([list[at + 2], list[at + 3]]));
        if !matches!(list[at], OP_TEXT | OP_GLYPH_RUN | OP_TEXT_BOX) {
            out.extend_from_slice(&list[at..at + size]);
            ops += 1;
        }
        at += size;
    }
    let len = out.len() as u32;
    out[6..8].copy_from_slice(&ops.to_le_bytes());
    out[8..12].copy_from_slice(&len.to_le_bytes());
    out
}

fn draw(list: &[u8], layout: &LayoutState) -> Vec<[u8; 4]> {
    let mut scene = Scene::default();
    scene.load(list, 0.0);
    let mut poses = Vec::new();
    scene.frame(0.0, &mut poses);
    let mut r = Rasterizer::new(layout.view_w, layout.view_h, SCALE, None);
    r.poses = poses;
    r.replay(list, &FrameState::default()).expect("a built list is valid");
    r.into_rgba8().chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect()
}

/// The contrast each key's legend is read at; `None` for a key without one.
fn legends(list: &[u8], layout: &LayoutState) -> Vec<Option<f64>> {
    let (with, under) = (draw(list, layout), draw(&without_text(list), layout));
    let row = (layout.view_w * SCALE).round() as usize;
    let rgb = |p: [u8; 4]| u32::from_be_bytes([p[0], p[1], p[2], 255]);
    layout
        .keys
        .iter()
        .map(|k| {
            let (x0, x1) = ((k.x * SCALE) as usize, ((k.x + k.w) * SCALE) as usize);
            (((k.y * SCALE) as usize)..((k.y + k.h) * SCALE) as usize)
                .flat_map(|y| (x0..x1.min(row)).map(move |x| y * row + x))
                .filter_map(|i| Some((*with.get(i)?, *under.get(i)?)))
                .filter(|(a, b)| a != b)
                .map(|(a, b)| contrast_ratio(rgb(a), rgb(b)))
                .reduce(f64::max)
        })
        .collect()
}

/// Refuses a theme with a legend that cannot be read at some hour, or a view that flashes then. As for an env pick, an
/// hour answers only for what it makes worse than noon. `compile_thm` runs it; a skin shipped as its source is run
/// through it when it is packed. Nothing to do for a theme that does not read the time.
pub fn check_day(source: &str, params: &ParamOverrides) -> Result<(), ThmCompileError> {
    if !views_read_clock(source) {
        return Ok(());
    }
    for dark in [false, true] {
        let mut layout = compile::snapshot_layout(dark);
        let mut noon: Option<(Vec<u8>, Vec<Option<f64>>)> = None;
        for hour in (12..24).chain(0..12) {
            layout.hour = hour as f32;
            let list = build_keyboard(ThemeSource::Meow { source, params }, &layout).map_err(ThmCompileError::Build)?;
            let Some((first, base)) = &noon else {
                let read = legends(&list, &layout);
                noon = Some((list, read));
                continue;
            };
            if list == *first {
                continue;
            }
            gates::flicker(&model::Ops::default(), &[&list]).map_err(ThmCompileError::Gate)?;
            for (i, (now, was)) in legends(&list, &layout).into_iter().zip(base).enumerate() {
                if let (Some(now), Some(was)) = (now, *was) {
                    if now < gates::MIN_CONTRAST && now < was {
                        return Err(ThmCompileError::Gate(Gate {
                            code: Code::EEnv002,
                            why: format!("the legend of key `{}` is {now:.2}:1 in the {} tone at {hour}:00 ({was:.2}:1 at noon, at least {}:1)", layout.keys[i].id, if dark { "dark" } else { "light" }, gates::MIN_CONTRAST),
                            line: None,
                        }));
                    }
                }
            }
        }
    }
    Ok(())
}
