//! The pixel renderer against the instructions it draws: whole pixels at every `k`, the font at
//! 12 pixel multiples only (and below 12 device pixels, under the default rule, a glyph's tone),
//! and every character the model can draw in the glyph table.

mod support;

use std::collections::{BTreeSet, HashMap};

use meowpuut_glyph::glyphs::{repertoire, Face, GlyphTable};
use meowpuut_glyph::noise::bayer;
use meowpuut_glyph::raster::{fit_multiple, premultiply, type_multiple, Canvas, DiscCut, Mark, TypeScale};
use meowpuut_glyph::scenes::ALL;
use meowpuut_glyph::{Colors, DisplayList, DrawOp, Engine, Key, Pools, Sink};

const W: u32 = 393;
const H: u32 = 298;

/// An engine at a place, fully arrived, `pos` along the road.
fn engine(scene: usize, level: i32, dark: bool, deep: bool, pos: i64) -> Engine {
    let mut e = Engine::new(Pools::default());
    e.configure(dark, level, false, false, false);
    e.set_deep(deep);
    e.set_layout(&support::shipped());
    e.force(Some(scene));
    e.restore(pos, true);
    e.hold(Some(1.0));
    e.prime(4);
    e
}

fn frame(e: &mut Engine) -> DisplayList {
    let mut list = DisplayList::new();
    let _ = e.draw_scene(&mut list);
    list
}

fn render(list: &DisplayList, k: u32, scale: TypeScale) -> Canvas<'static> {
    let mut c = Canvas::new(W, H, k);
    c.type_scale = scale;
    c.replay(list);
    c
}

/// The places drawn in the checks below: by day and by night, flat and deep, three levels.
fn samples() -> Vec<(&'static str, Engine)> {
    let at = |name: &str| ALL.iter().position(|s| s.name == name).unwrap_or(0);
    vec![
        ("山野 level 2 day flat", engine(at("山野"), 2, false, false, 500)),
        ("香港 level 3 night deep", engine(at("香港"), 3, true, true, 4321)),
        ("雪山 level 1 day deep", engine(at("雪山"), 1, false, true, 77)),
    ]
}

/// (a), by points ([`TypeScale::Points`]): the frame at `k` = 2 is the frame at 1 enlarged twice,
/// pixel for pixel; the tear and the keys' type cut out of the disc included. (By device pixels, the
/// default, the type is not `k`-invariant by design: see the next test.)
#[test]
fn by_points_a_frame_at_two_is_the_frame_at_one_enlarged() {
    let colors = Colors::LIGHT;
    for (name, mut e) in samples() {
        e.world.glitch = e.world.tick + 5; // (a tear, where the level allows one)
        let mut list = DisplayList::new();
        let tear = e.draw_scene(&mut list);
        let disc = e.disc();
        let crescent = e.scape.preset().sky.disc.is_some_and(|d| d.crescent);
        let draw = |k: u32| {
            let mut c = render(&list, k, TypeScale::Points);
            if let Some(t) = &tear {
                c.apply_tear(t);
            }
            let cut = disc.as_ref().and_then(|d| DiscCut::new(d, colors, false, crescent));
            for (n, ch) in "qwertyuiop字景".chars().enumerate() {
                let x = disc.as_ref().map_or(20.0, |d| d.x - 40.0) + 13.0 * n as f64;
                let y = disc.as_ref().map_or(40.0, |d| d.y);
                c.key_type(ch, x, y, 12, colors.ink, Some(colors.paper), cut.as_ref());
            }
            c
        };
        let (one, two) = (draw(1), draw(2));
        assert_eq!((two.width, two.height), (2 * one.width, 2 * one.height));
        let mut differ = 0;
        for y in 0..i64::from(two.height) {
            for x in 0..i64::from(two.width) {
                differ += usize::from(two.pixel(x, y) != one.pixel(x / 2, y / 2));
            }
        }
        assert_eq!(differ, 0, "{name}: pixels of k=2 that are not k=1 enlarged");
        assert_eq!(one.stats, two.stats, "{name}: the same instructions, the same corrections");
        assert!(one.stats.texts > 0 && one.stats.rects > 0, "{name}: a picture was drawn");
    }
}

/// (a), by device pixels ([`TypeScale::Device`], the default): a glyph is drawn by its size in
/// device pixels, so `size` at `k` is exactly `size·k` at 1 (its bitmap from 12 up, its tone below),
/// while the rects and erases stay `k`-invariant.
#[test]
fn by_device_pixels_a_glyph_at_k_is_its_size_times_k_at_one() {
    for k in [2u32, 3] {
        for size in [1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 16, 22, 24] {
            for (n, ch) in "字ㅁ・ㄅa▒ˊ".chars().enumerate() {
                let (cx, cy) = (20.0 + 9.0 * n as f64, 23.0 + n as f64);
                let mut at_k = Canvas::new(200, 60, k);
                at_k.text(ch, cx, cy, size, false, 0xFF20_1810, 400);
                let mut at_one = Canvas::new(200 * k, 60 * k, 1);
                at_one.text(ch, cx * f64::from(k), cy * f64::from(k), size * k as i32, false, 0xFF20_1810, 400);
                assert!(at_k.pixels == at_one.pixels, "{ch} size {size} at k {k}");
                assert_eq!(at_k.stats, at_one.stats);
            }
        }
    }
    for (name, mut e) in samples() {
        let list = frame(&mut e);
        let shapes = DisplayList { ops: list.ops.iter().filter(|op| !matches!(op, DrawOp::Text { .. })).cloned().collect() };
        let (one, two) = (render(&shapes, 1, TypeScale::Device), render(&shapes, 2, TypeScale::Device));
        let differ = (0..i64::from(two.height)).flat_map(|y| (0..i64::from(two.width)).map(move |x| (x, y))).filter(|&(x, y)| two.pixel(x, y) != one.pixel(x / 2, y / 2)).count();
        assert_eq!(differ, 0, "{name}: rects and erases at k=2 are k=1 enlarged");
    }
}

/// The documented rules, written again independently, in device pixels: a pixel is covered by the
/// last instruction that covers it (a rect from `round(x)·k` to `round(x + w)·k`; a glyph's bits in
/// squares from its centred box, by points or by device pixels; below 12 device pixels, by device
/// pixels, the em square screened on the Bayer pattern to the glyph's share of ink), so painting the
/// instructions backwards over a coverage mask gives each colour's area.
fn areas(list: &DisplayList, table: &GlyphTable, k: u32, scale: TypeScale) -> HashMap<u32, u64> {
    let k = i64::from(k);
    let (w, h) = (i64::from(W) * k, i64::from(H) * k);
    let r = |v: f64| (v + 0.5).floor() as i64;
    let mut covered = vec![false; (w * h) as usize];
    let mut out: HashMap<u32, u64> = HashMap::new();
    let mut paint = |x0: i64, y0: i64, x1: i64, y1: i64, color: u32| {
        for y in y0.max(0)..y1.min(h) {
            for x in x0.max(0)..x1.min(w) {
                let i = (y * w + x) as usize;
                if !covered[i] {
                    covered[i] = true;
                    *out.entry(color).or_default() += 1;
                }
            }
        }
    };
    let m = table.metrics;
    for op in list.ops.iter().rev() {
        match *op {
            DrawOp::Rect { x, y, w, h, color } => paint(r(x) * k, r(y) * k, r(x + w) * k, r(y + h) * k, color),
            DrawOp::Erase { x, y, w, h } => paint(r(x) * k, r(y) * k, r(x + w) * k, r(y + h) * k, 0),
            DrawOp::Text { ch, cx, cy, size, color, .. } => {
                let Some(g) = table.get(ch) else { continue };
                // (centre in device pixels, and the side of a bit in device pixels)
                let (gx, gy, b) = match scale {
                    TypeScale::Points => {
                        let j = type_multiple(i64::from(size)).0;
                        let pen = r(cx) - i64::from(g.advance) * j / 2;
                        let top = r(cy) - i64::from(m.body_h) * j / 2;
                        (pen * k, top * k, j * k)
                    }
                    TypeScale::Device => {
                        let d = i64::from(size) * k;
                        let (cxd, cyd) = (r(cx * k as f64), r(cy * k as f64));
                        if d < 12 {
                            let share = f64::from(g.ink()) / 144.0;
                            let side = d.max(0);
                            let (x0, y0) = (cxd - side / 2, cyd - side / 2);
                            for y in y0..y0 + side {
                                for x in x0..x0 + side {
                                    if bayer(x as i32, y as i32) < share {
                                        paint(x, y, x + 1, y + 1, color);
                                    }
                                }
                            }
                            continue;
                        }
                        let j = (d / 12).clamp(1, 16); // the largest multiple of 12 that fits
                        (cxd - i64::from(g.advance) * j / 2, cyd - i64::from(m.body_h) * j / 2, j)
                    }
                };
                let left = gx + i64::from(g.x0) * b;
                let top = gy + (i64::from(m.body_top) - i64::from(g.y0)) * b;
                for row in 0..u32::from(g.h) {
                    for col in 0..u32::from(g.w) {
                        if g.bit(col, row) {
                            let (x, y) = (left + i64::from(col) * b, top + i64::from(row) * b);
                            paint(x, y, x + b, y + b, color);
                        }
                    }
                }
            }
            DrawOp::LayerEnd => {}
        }
    }
    let bare = covered.iter().filter(|c| !**c).count() as u64;
    if bare > 0 {
        *out.entry(0).or_default() += bare;
    }
    out
}

/// (b) Each colour covers exactly the area the instructions give it, counted two independent ways:
/// the canvas painting forwards, the mask painting backwards; by points and by device pixels, at
/// `k` 1 and 2 (and by points, the area at 2 is four times the area at 1).
#[test]
fn each_colour_covers_exactly_the_area_the_list_paints() {
    let table = GlyphTable::builtin();
    for (name, mut e) in samples() {
        let list = frame(&mut e);
        let opaque = list.ops.iter().all(|op| match *op {
            DrawOp::Rect { color, .. } | DrawOp::Text { color, .. } => color >> 24 == 0xFF,
            _ => true,
        });
        assert!(opaque, "{name}: the check needs a frame without translucent colours");
        for scale in [TypeScale::Device, TypeScale::Points] {
            for k in [1u32, 2] {
                let c = render(&list, k, scale);
                let mut got: HashMap<u32, u64> = HashMap::new();
                for &p in &c.pixels {
                    *got.entry(p).or_default() += 1;
                }
                let want: HashMap<u32, u64> = areas(&list, &table, k, scale).into_iter().map(|(color, n)| (premultiply(color), n)).collect();
                assert_eq!(got, want, "{name} {scale:?} at k={k}");
                assert_eq!(got.values().sum::<u64>(), u64::from(W * H * k * k));
                if scale == TypeScale::Points && k == 2 {
                    let at_one = areas(&list, &table, 1, scale);
                    assert!(at_one.iter().all(|(&color, &n)| got.get(&premultiply(color)) == Some(&(4 * n))), "{name}: four pixels a point");
                }
            }
        }
    }
}

/// (c) 字 at the font's own 12 pixels keeps the dot on its roof: the row that setting it at 11 loses.
#[test]
fn zi_at_twelve_pixels_has_its_dot() {
    let table = GlyphTable::builtin();
    assert_eq!(table.metrics.em, 12, "the table is cut at 12 pixels, not 11");
    let g = table.get('字').expect("字 is in the table");
    assert_eq!(g.face, Face::Cubic11);
    assert_eq!((g.w, g.h), (11, 11), "11 by 11 on an em of 12");
    let art = g.art();
    assert_eq!(art[0], ".....#.....", "the dot");
    assert_eq!(art[1], "###########", "the roof under it");
    // and drawn: at 12 points and 24, at k 1 and 3, the top row of its ink is the dot alone, one bit wide
    for (size, k) in [(12, 1u32), (24, 1), (12, 3)] {
        let mut c = Canvas::new(40, 40, k);
        c.text('字', 20.0, 20.0, size, false, 0xFF00_0000, 400);
        let set: Vec<(i64, i64)> = (0..i64::from(c.height)).flat_map(|y| (0..i64::from(c.width)).map(move |x| (x, y))).filter(|&(x, y)| c.pixel(x, y) != 0).collect();
        let top = set.iter().map(|p| p.1).min().expect("ink");
        let bit = i64::from(k) * i64::from(size / 12);
        let row: Vec<i64> = set.iter().filter(|p| p.1 == top).map(|p| p.0).collect();
        assert_eq!(row.len() as i64, bit, "size {size} k {k}: the dot is one bit wide");
        let left = set.iter().map(|p| p.0).min().unwrap_or(0);
        assert_eq!(row[0] - left, 5 * bit, "size {size} k {k}: in the middle of the roof");
        assert_eq!(c.stats.size_violations, 0);
    }
}

/// (d) No fractional size reaches the blitter: whatever size the model asks for, a glyph is drawn
/// with whole square bits (its em a whole multiple of 12 pixels), or, by device pixels below 12, as
/// its tone inside its own em square; every size that is not a multiple of 12 and every tone is counted.
#[test]
fn every_glyph_is_drawn_at_a_whole_multiple_of_twelve() {
    let sizes = [i32::MIN, -24, -5, 0, 1, 4, 5, 6, 8, 11, 12, 13, 17, 18, 22, 24, 25, 36, 100, 191, 192, 1000, i32::MAX];
    for scale in [TypeScale::Points, TypeScale::Device] {
        for k in [1u32, 2, 3] {
            let mut c = Canvas::new(400, 400, k);
            c.type_scale = scale;
            let g = c.glyphs().get('字').expect("字");
            let (mut wrong, mut toned) = (0, 0);
            for &size in &sizes {
                let device = match scale {
                    TypeScale::Points => i64::from(size),
                    TypeScale::Device => i64::from(size) * i64::from(k),
                };
                let mut one = Canvas::new(400, 400, k);
                one.type_scale = scale;
                one.text('字', 200.0, 200.0, size, false, 0xFF00_0000, 400);
                c.text('字', 200.0, 200.0, size, false, 0xFF00_0000, 400);
                match c.mark(&g, 200.0, 200.0, size).expect("a number") {
                    Mark::Tone { left, top, side } => {
                        // too small for the font: its tone, inside its own em square, and nothing else
                        assert!(scale == TypeScale::Device && device < 12, "{scale:?} k {k} size {size}: only below 12 device pixels");
                        assert_eq!(side, device.max(0));
                        toned += 1;
                        let inked = one.pixels.iter().filter(|&&p| p != 0).count() as i64;
                        let inside = (top..top + side).flat_map(|y| (left..left + side).map(move |x| (x, y))).filter(|&(x, y)| one.pixel(x, y) != 0).count() as i64;
                        assert_eq!(inked, inside, "{scale:?} k {k} size {size}: the tone stays in its square");
                        let share = f64::from(g.ink()) / 144.0;
                        let want = (top..top + side).flat_map(|y| (left..left + side).map(move |x| (x, y))).filter(|&(x, y)| bayer(x as i32, y as i32) < share).count() as i64;
                        assert_eq!(inked, want, "{scale:?} k {k} size {size}: screened to the glyph's ink");
                    }
                    Mark::Bitmap { at, exact } => {
                        let (j, valid) = if scale == TypeScale::Device { fit_multiple(device) } else { type_multiple(device) };
                        assert_eq!(exact, valid);
                        wrong += usize::from(!exact);
                        let bit = match scale {
                            TypeScale::Points => j * i64::from(k),
                            TypeScale::Device => j,
                        };
                        assert_eq!(at.block, bit, "{scale:?} k {k} size {size}");
                        assert!(j >= 1, "at least the font's own 12 pixels");
                        if scale == TypeScale::Points {
                            assert_eq!(at.block % i64::from(k), 0, "a bit is whole points");
                        }
                        // drawn, the ink is exactly the bitmap with each bit a solid block
                        let b = at.block;
                        for row in 0..i64::from(g.h) {
                            for col in 0..i64::from(g.w) {
                                let on = g.bit(col as u32, row as u32);
                                let (x0, y0) = (at.left + col * b, at.top + row * b);
                                for (x, y) in [(x0, y0), (x0 + b - 1, y0), (x0, y0 + b - 1), (x0 + b - 1, y0 + b - 1)] {
                                    if (0..i64::from(one.width)).contains(&x) && (0..i64::from(one.height)).contains(&y) {
                                        assert_eq!(one.pixel(x, y) != 0, on, "{scale:?} k {k} size {size} bit {col},{row}");
                                    }
                                }
                            }
                        }
                    }
                }
            }
            assert_eq!(c.stats.size_violations as usize, wrong, "{scale:?} k {k}: every correction counted");
            assert_eq!(c.stats.toned as usize, toned, "{scale:?} k {k}: every tone counted");
            assert!(wrong > 0 && wrong + toned < sizes.len());
            assert_eq!(toned > 0, scale == TypeScale::Device, "only by device pixels is anything toned");
        }
    }
}

/// By device pixels, no glyph is ever drawn larger than it was asked for: its em is at most
/// `size·k` rounded up to the next multiple of 12 (and below 12 it is a tone of exactly `size·k`).
/// Checked on the pixels of single glyphs, the widest included, and on every glyph of real frames.
#[test]
fn by_device_pixels_no_glyph_is_drawn_larger_than_asked() {
    let ceil12 = |d: i64| (d.max(0) + 11) / 12 * 12;
    for k in [1u32, 2, 3] {
        for size in 1..=64 {
            for ch in ['▒', '字', '✦', '│'] {
                let mut c = Canvas::new(300, 300, k);
                c.text(ch, 150.0, 150.0, size, false, 0xFF00_0000, 400);
                let set: Vec<(i64, i64)> = (0..i64::from(c.height)).flat_map(|y| (0..i64::from(c.width)).map(move |x| (x, y))).filter(|&(x, y)| c.pixel(x, y) != 0).collect();
                let span = |f: fn(&(i64, i64)) -> i64| set.iter().map(f).max().unwrap_or(0) - set.iter().map(f).min().unwrap_or(0) + 1;
                let d = i64::from(size) * i64::from(k);
                // (the font's own │ inks 13 rows on its 12 pixel em: one bit past it, at the multiple drawn)
                let bit = if d < 12 { 0 } else { (d + 6) / 12 };
                let most = if d < 12 { d } else { ceil12(d) + bit };
                assert!(set.is_empty() || (span(|p| p.0) <= most && span(|p| p.1) <= most), "{ch} size {size} k {k}: {}x{} for {d} device pixels", span(|p| p.0), span(|p| p.1));
            }
        }
    }
    let table = GlyphTable::builtin();
    for (name, mut e) in samples() {
        let list = frame(&mut e);
        for k in [1u32, 2] {
            let c = Canvas::new(W, H, k);
            for op in &list.ops {
                let DrawOp::Text { ch, cx, cy, size, .. } = *op else { continue };
                let Some(g) = table.get(ch) else { continue };
                let d = i64::from(size) * i64::from(k);
                let em = match c.mark(&g, cx, cy, size).expect("a number") {
                    Mark::Bitmap { at, .. } => 12 * at.block,
                    Mark::Tone { side, .. } => side,
                };
                assert!(em <= ceil12(d), "{name} k {k}: {ch} asked {d} device pixels, drawn {em}");
                // the picture's type never outgrows its cell: at most the pixels asked for (12 at the least)
                assert!(em <= d.max(12), "{name} k {k}: {ch} asked {d} device pixels, drawn {em}");
                assert!(d < 12 || em % 12 == 0);
            }
        }
    }
}

/// Every character the model draws, in every place, level, appearance and effect, is in the table
/// (and in [`repertoire`], which the bake tool bakes); the ones that are not are listed.
#[test]
fn every_character_the_model_draws_is_in_the_table() {
    let table = GlyphTable::builtin();
    let mut drawn: BTreeSet<char> = BTreeSet::new();
    let take = |drawn: &mut BTreeSet<char>, list: &DisplayList| {
        drawn.extend(list.ops.iter().filter_map(|op| match *op {
            DrawOp::Text { ch, .. } => Some(ch),
            _ => None,
        }));
    };
    for scene in 0..ALL.len() {
        for level in 0..=3 {
            for dark in [false, true] {
                for deep in [false, true] {
                    let mut e = engine(scene, level, dark, deep, 500 + scene as i64 * 97);
                    let fx: &[Option<&str>] = if level == 3 { &[None, Some("storm:6"), Some("burst:5"), Some("run")] } else { &[None] };
                    for (n, what) in fx.iter().enumerate() {
                        e.hold_fx(*what);
                        if n == 1 {
                            e.world.glitch = e.world.tick + 8; // the mojibake
                        }
                        for letter in ["q", "ㄅ"] {
                            e.key(Key::Letter, 120.0, 200.0, true, letter); // the type echoes the key
                            e.step();
                        }
                        take(&mut drawn, &frame(&mut e));
                        for front in [false, true] {
                            let mut near = DisplayList::new();
                            e.draw_near(&mut near, front);
                            take(&mut drawn, &near);
                        }
                        let f = e.front();
                        drawn.extend(f.banner_text.chars());
                        drawn.extend(f.dust.iter().map(|d| d.ch));
                    }
                }
            }
        }
    }
    let known: BTreeSet<char> = repertoire().into_iter().collect();
    let unknown: String = drawn.iter().filter(|c| !known.contains(c)).collect();
    assert!(unknown.is_empty(), "drawn but not in glyphs::repertoire (add them to glyphs::LITERALS and bake again): {unknown}");
    let missing: String = drawn.union(&known).filter(|&&c| !table.has(c)).collect();
    assert!(missing.is_empty(), "not in assets/glyphs-cubic11.bin (cargo run -p meowpuut-glyph --example bake_glyphs): {missing}");
    assert!(drawn.len() > 200, "the sweep drew {} characters", drawn.len());
}

/// The canvas is a sink like any other: replaying a kept list draws what drawing directly draws.
#[test]
fn replaying_a_list_is_drawing_it() {
    let (_, mut e) = samples().remove(1);
    let list = frame(&mut e);
    let mut direct = Canvas::new(W, H, 2);
    let _ = e.draw_scene(&mut direct);
    let replayed = render(&list, 2, TypeScale::Device);
    assert!(direct.pixels == replayed.pixels);
    let mut small = Canvas::new(8, 8, 1);
    let sink: &mut dyn Sink = &mut small;
    sink.text('喵', f64::NAN, 4.0, 12, false, 0xFF00_0000, 400);
    sink.text('\u{E000}', 4.0, 4.0, 12, false, 0xFF00_0000, 400);
    assert_eq!((small.stats.not_numbers, small.stats.missing_glyphs), (1, 1), "drawn as nothing, and counted");
    assert!(small.pixels.iter().all(|&p| p == 0));
}
