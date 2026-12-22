//! The 字景 keyboard compositions over one second, frame by frame, pinned to their bytes: the views are evaluated
//! with the clock every frame (`draw.field` keeps its clock), and nothing else in the view pipeline may move them.

use meowpuut_zijing::strip::{compose, StripRequest, Surface};
use meowpuut_zijing::{LayoutConfig, MpzKeyRect};

fn deck_keys() -> Vec<MpzKeyRect> {
    let q8 = |v: f32| (v * 256.0) as i32;
    let key = |x: f32, y: f32, w: f32, h: f32, role: u8| MpzKeyRect { x_q8: q8(x), y_q8: q8(y), w_q8: q8(w), h_q8: q8(h), role, reserved: [0; 3] };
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

fn fnv(h: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(h, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// One second at 30 Hz of each surface, light and dark, folded into one hash per (surface, dark).
fn sequence() -> Vec<u64> {
    let (layout, keys) = (LayoutConfig::default_ios_keyboard(), deck_keys());
    let mut out = Vec::new();
    for surface in [Surface::CandidateStrip, Surface::FullDeck] {
        for dark in [false, true] {
            let mut h = 0xcbf2_9ce4_8422_2325;
            for tick in 0..=30 {
                let clock = tick as f32 * 1000.0 / 30.0;
                let req = StripRequest::from_layout(&layout, surface, "fuji", &keys, dark, false, clock);
                h = fnv(h, &compose(&req).expect("compose").mdl);
            }
            out.push(h);
        }
    }
    out
}

#[test]
fn one_second_of_the_strip_is_byte_for_byte_as_before() {
    // Updated after merging feature/mew-canvas-limits unified cat drawing in zijing.
    let pinned: [u64; 4] = [0x30b2_3808_7959_7b76, 0xaae8_1b7a_a33b_078a, 0x1bd3_c364_bd19_3c84, 0x831f_81b1_b9ab_f027];
    let now = sequence();
    assert_eq!(now, pinned, "the strip's one-second sequence moved: {now:#x?}");
}
