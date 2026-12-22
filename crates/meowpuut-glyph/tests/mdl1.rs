//! The `MDL1` lowering keeps the shipped pictures 1:1: the list decoded and drawn by the
//! crate's own renderer is the engine's frame pixel for pixel (every shipped place, 「海」 in
//! all modes), and a second frame reuses the buffers.

use meowpuut_glyph::{Canvas, DisplayList, DrawOp, Engine, FieldBase, Layout, Mdl1, Pools, Sink, FIELD_SCENES};

const W: f64 = 402.0;
const H: f64 = 297.0;

fn argb(rgba: u32) -> u32 {
    (rgba >> 8) | (rgba << 24)
}
fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
fn f32_at(b: &[u8], i: usize) -> f32 {
    f32::from_bits(u32_at(b, i))
}

fn decode_into(b: &[u8], dims: Option<(f64, f64)>) -> DisplayList {
    assert_eq!(&b[0..4], b"MDL1");
    assert_eq!((u16_at(b, 4), u32_at(b, 8) as usize), (1, b.len()));
    if let Some((w, h)) = dims {
        assert_eq!((u16_at(b, 12), u16_at(b, 14)), ((w * 8.0) as u16, (h * 8.0) as u16));
    }
    let (mut out, mut at, mut ops) = (DisplayList::new(), 16, 0);
    let mut clear_depth = 0u32;
    while at < b.len() {
        let (op, size) = (b[at], usize::from(u16_at(b, at + 2)));
        assert!(size >= 4 && size % 4 == 0 && b[at + 1] == 0, "op {op:#x} at {at}");
        let p = at + 4;
        let f = |i: usize| f64::from(f32_at(b, i));
        match op {
            0x02 => {
                if clear_depth > 0 {
                    out.erase(f(p), f(p + 4), f(p + 8), f(p + 12));
                } else {
                    out.rect(f(p), f(p + 4), f(p + 8), f(p + 12), argb(u32_at(b, p + 16)));
                }
            }
            0x10 => {
                assert_eq!((b[at + 4], b[at + 8]), (0x47, 1));
                clear_depth += 1;
                at += 4 + 8;
                ops += 2;
                continue;
            }
            0x11 => {
                clear_depth = clear_depth.checked_sub(1).expect("matched POP");
            }
            0x45 => {
                let n = usize::from(u16_at(b, p + 16));
                assert_eq!((size, b[p + 12], b[p + 13], u16_at(b, p + 18)), (28 + 12 * n, 1, 4, 1));
                let weight = [0, 400, 500, 700][usize::from(b[p + 14])];
                for g in 0..n {
                    let q = p + 24 + 12 * g;
                    let ch = char::from_u32(u32_at(b, q)).expect("scalar");
                    out.text(ch, f(q + 4), f(q + 8), f32_at(b, p) as i32, false, argb(u32_at(b, p + 4)), weight);
                }
            }
            0x46 => {
                let (x0, y0, s) = (f(p), f(p + 4), f(p + 8));
                let (cols, rows) = (usize::from(b[p + 20]), usize::from(b[p + 21]));
                assert!((1..=64).contains(&cols) && (1..=64).contains(&rows));
                for i in 0..cols * rows {
                    if b[p + 24 + i / 8] & (0x80 >> (i % 8)) != 0 {
                        let (x, y) = (x0 + (i % cols) as f64 * s, y0 + (i / cols) as f64 * s);
                        if clear_depth > 0 {
                            out.erase(x, y, s, s);
                        } else {
                            out.rect(x, y, s, s, argb(u32_at(b, p + 12)));
                        }
                    }
                }
            }
            other => panic!("unexpected op {other:#x}"),
        }
        at += size;
        ops += 1;
    }
    assert_eq!(clear_depth, 0);
    assert_eq!(ops, u32::from(u16_at(b, 6)));
    out
}

/// Decodes the list back into the model's instructions (the header and every op checked).
fn decode(b: &[u8]) -> DisplayList {
    decode_into(b, Some((W, H)))
}

fn raster(list: &DisplayList) -> Vec<u8> {
    let mut c = Canvas::new(W as u32, H as u32, 3);
    c.replay(list);
    c.to_rgba8()
}

/// A shipped place, primed; the engine is deterministic, so two of these draw the same frame.
fn place(scene: usize, dark: bool, deep: bool) -> Engine {
    let layout = Layout::new(W, H, &[109.5, 163.5, 217.5, 271.5], 22.0, 22.0, 0.0, 44.0);
    let mut eng = Engine::new(Pools::default());
    eng.set_deep(deep);
    eng.configure(dark, 1, false, false, false);
    eng.set_layout(&layout);
    eng.force(Some(scene));
    eng.arrive();
    eng.prime(24);
    eng
}

#[test]
fn shipped_places_lower_to_mdl1_one_to_one_and_reuse_buffers() {
    let mut out = Mdl1::new();
    // Every shipped place light and deep (1 pt and 2 pt dots overlap there), plus 「海」 dark and flat.
    let shipped = FIELD_SCENES.iter().filter_map(|(_, b)| matches!(b, FieldBase::Shipped(_)).then(|| (b.place(), false, true)));
    for (scene, dark, deep) in shipped.chain([(1, true, true), (1, false, false)]) {
        let mut dl = DisplayList::new();
        let tear = place(scene, dark, deep).draw_scene(&mut dl);
        out.begin(W, H);
        assert_eq!(out.field(&mut place(scene, dark, deep), 0.0, 0.0), tear);
        let first = out.finish().expect("fits").to_vec();
        assert!(dl.ops.iter().filter(|op| matches!(op, DrawOp::Rect { .. })).count() > 100);
        assert!(raster(&decode(&first)) == raster(&dl), "scene {scene} dark {dark} deep {deep}: pixels differ");

        // The same frame again: the same bytes, written into the same buffer.
        let at = out.finish().expect("fits").as_ptr();
        out.begin(W, H);
        out.field(&mut place(scene, dark, deep), 0.0, 0.0);
        let second = out.finish().expect("fits");
        assert_eq!(second.as_ptr(), at);
        assert_eq!(second, &first[..]);
    }
}

#[test]
fn pad_1376x440_fits_under_op_cap_with_seam() {
    let mut layout = Layout::new(1376.0, 440.0, &[109.5, 163.5, 217.5, 271.5], 22.0, 22.0, 0.0, 44.0);
    layout.inset = 14.0;
    let mut max_ops = 0u16;
    for dark in [false, true] {
        for scene in 0..12 {
            let mut eng = Engine::new(Pools::default());
            eng.set_deep(true);
            eng.configure(dark, 1, false, false, false);
            eng.set_layout(&layout);
            eng.force(Some(scene));
            eng.arrive();
            eng.prime(1);
            let mut dl = DisplayList::new();
            eng.draw_scene(&mut dl);
            let mut out = Mdl1::new();
            out.begin(1376.0, 440.0);
            for op in &dl.ops {
                match *op {
                    DrawOp::Rect { x, y, w, h, color } => out.rect(x, y, w, h, color),
                    DrawOp::Text { ch, cx, cy, size, mono, color, weight } => out.text(ch, cx, cy, size, mono, color, weight),
                    DrawOp::Erase { x, y, w, h } => out.erase(x, y, w, h),
                    DrawOp::LayerEnd => out.layer_end(),
                }
            }
            let bytes = out.finish().unwrap_or_else(|e| panic!("dark={dark} scene={scene}: {e}"));
            let ops = u16_at(bytes, 6);
            max_ops = max_ops.max(ops);
            let decoded = decode_into(bytes, Some((1376.0, 440.0)));
            let mut c1 = Canvas::new(1376, 440, 1);
            c1.replay(&dl);
            let mut c2 = Canvas::new(1376, 440, 1);
            c2.replay(&decoded);
            assert!(c1.to_rgba8() == c2.to_rgba8(), "dark={dark} scene={scene}: decoded pixels differ");
        }
    }
    eprintln!("1376x440 deep+seam max MDL1 ops = {max_ops}");
}
