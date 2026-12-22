//! Contract of the 字景 keyboard compositions: valid `MDL1` inside the keyboard budget, `CAT` wire
//! identities, deterministic per-key contrast with a mask that restores WCAG AA, and motion that
//! never freezes while visible (DECISIONS #6).
//!
//! `ZIJING_STRIP_RENDERS=<dir>` also writes the smoke PNGs (reference raster).

use meowpuut_script::drawlist::{validate, OpIter, OP_CAT, OP_GLYPH_RUN, OP_PIXEL_BITS, OP_RRECT};
use meowpuut_zijing::strip::{compose, StripFrame, StripRequest, Surface, BUDGET, LEGIBLE_MILLI};
use meowpuut_zijing::{LayoutConfig, MpzKeyRect};

fn key(x: f32, y: f32, w: f32, h: f32, role: u8) -> MpzKeyRect {
    let q8 = |v: f32| (v * 256.0) as i32;
    MpzKeyRect { x_q8: q8(x), y_q8: q8(y), w_q8: q8(w), h_q8: q8(h), role, reserved: [0; 3] }
}

/// The iOS 393 × 298 deck: 10 / 9 / 9 keys, then space (role 2) and return (role 1).
fn deck_keys() -> Vec<MpzKeyRect> {
    let (pitch, kw, kh) = (39.3, 33.0, 43.0);
    let mut keys = Vec::new();
    for (row, (n, x0)) in [(10, 3.0), (9, 22.6), (9, 22.6)].into_iter().enumerate() {
        let cy = [109.0, 163.0, 217.0][row];
        keys.extend((0..n).map(|i| key(x0 + pitch * i as f32, cy - kh / 2.0, kw, kh, 0)));
    }
    keys.push(key(100.0, 249.5, 190.0, kh, 2));
    keys.push(key(296.0, 249.5, 94.0, kh, 1));
    keys
}

fn frame(surface: Surface, keys: &[MpzKeyRect], dark: bool, reduce_motion: bool, clock_ms: f32) -> StripFrame {
    let layout = LayoutConfig::default_ios_keyboard();
    let req = StripRequest::from_layout(&layout, surface, "fuji", keys, dark, reduce_motion, clock_ms);
    compose(&req).unwrap_or_else(|e| panic!("compose {surface:?} dark={dark} t={clock_ms}: {e}"))
}

fn ops_of(mdl: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let (_, it) = OpIter::new_checked(mdl, BUDGET.max_bytes, BUDGET.max_ops).expect("valid MDL1");
    it.map(|op| (op.opcode, op.payload.to_vec())).collect()
}

fn cat_ops(mdl: &[u8]) -> Vec<Vec<u8>> {
    ops_of(mdl).into_iter().filter(|(o, _)| *o == OP_CAT).map(|(_, p)| p).collect()
}

#[test]
fn both_surfaces_validate_within_keyboard_budget_with_both_cats() {
    let keys = deck_keys();
    for (surface, k) in [(Surface::CandidateStrip, &[][..]), (Surface::FullDeck, &keys[..])] {
        for dark in [false, true] {
            let f = frame(surface, k, dark, false, 2_500.0);
            let hdr = validate(&f.mdl, BUDGET.max_bytes, BUDGET.max_ops).expect("drawlist::validate");
            let ops = ops_of(&f.mdl);
            assert!(ops.iter().any(|(o, _)| *o == OP_GLYPH_RUN || *o == OP_PIXEL_BITS), "{surface:?}: no 字景 field ops");
            // who: 莫莫 = 1 leads, 米米莫 = 0 trails (Mew CAT enum order, not the legacy sprite order).
            let who: Vec<u8> = cat_ops(&f.mdl).iter().map(|p| p[0]).collect();
            assert_eq!(who, vec![1, 0], "{surface:?}: CAT ops");
            eprintln!("{surface:?} dark={dark}: {} ops, {} bytes", hdr.op_count, f.mdl.len());
        }
    }
}

#[test]
fn key_contrast_is_deterministic_and_masked_to_wcag_aa() {
    let keys = deck_keys();
    for dark in [false, true] {
        let a = frame(Surface::FullDeck, &keys, dark, false, 4_000.0);
        let b = frame(Surface::FullDeck, &keys, dark, false, 4_000.0);
        assert_eq!(a, b, "same request, same frame and contrasts");
        assert_eq!(a.contrasts.len(), keys.len());
        // Role 1 reads paper on its own return plate; every key, return included, meets WCAG AA.
        for (k, c) in keys.iter().zip(&a.contrasts) {
            assert_eq!(c.legible, 1, "dark={dark} key {k:?}: {c:?}");
            assert!(c.effective_ratio_milli >= LEGIBLE_MILLI);
        }
        let accent = a.contrasts[keys.len() - 1];
        eprintln!("dark={dark}: return plate paper/vermilion {}‰ legible={}", accent.effective_ratio_milli, accent.legible);
        let need = keys.iter().zip(&a.contrasts).filter(|(k, c)| k.role != 1 && c.region_ratio_milli < LEGIBLE_MILLI).count();
        let plates = ops_of(&a.mdl).iter().filter(|(o, _)| *o == OP_RRECT).count();
        let returns = keys.iter().filter(|k| k.role == 1).count();
        assert_eq!(plates, need + returns, "dark={dark}: one paper plate per key under AA, plus the return plate");
        eprintln!("dark={dark}: {need}/{} keys masked", keys.len());
    }
}

#[test]
fn animated_scene_never_freezes_while_visible() {
    let keys = deck_keys();
    // Long idle (10 min, no typing): every second still yields a new picture and the cats keep moving.
    let times = [0.0, 1_000.0, 60_000.0, 61_000.0, 600_000.0, 601_000.0];
    let frames: Vec<StripFrame> = times.iter().map(|&t| frame(Surface::FullDeck, &keys, false, false, t)).collect();
    for (w, t) in frames.windows(2).zip(times.windows(2)) {
        assert_ne!(w[0].mdl, w[1].mdl, "frame at {} ms equals {} ms", t[1], t[0]);
    }
    assert_ne!(cat_ops(&frames[4].mdl), cat_ops(&frames[5].mdl), "cats froze after 10 min idle");
    // Reduce Motion is the one sanctioned still: the cats hold their seat.
    let still: Vec<_> = [0.0, 7_000.0].iter().map(|&t| cat_ops(&frame(Surface::CandidateStrip, &[], false, true, t).mdl)).collect();
    assert_eq!(still[0], still[1]);
}

#[test]
fn smoke_renders() {
    let Some(dir) = std::env::var_os("ZIJING_STRIP_RENDERS") else { return };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("render dir");
    let keys = deck_keys();
    let shots = [
        ("strip_light", Surface::CandidateStrip, &[][..], false),
        ("strip_dark", Surface::CandidateStrip, &[][..], true),
        ("deck_light", Surface::FullDeck, &keys[..], false),
    ];
    for (name, surface, k, dark) in shots {
        let f = frame(surface, k, dark, false, 2_500.0);
        let (w, h, rgba) = meowpuut_kdl::raster::rasterize_rgba(&f.mdl, &Default::default(), 2.0).expect("raster");
        let png = meowpuut_kdl::raster::encode_rgba_png(w, h, &rgba).expect("png");
        std::fs::write(dir.join(format!("{name}.png")), png).expect("write png");
    }
}
