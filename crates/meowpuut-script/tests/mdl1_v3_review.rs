//! C5b review fixes in the encoder: the `EMITTER` size cap follows the header's quantized view size, and clip depth
//! counts `CLIP` and `CLIP_PATH` ops the way the validator does.

use meowpuut_script::drawlist::{validate_with_max_version, BlendMode, BudgetCfg, Encoder, FillOpts, ParticleShape, ValidateError, VERSION_V3};

fn check(bytes: &[u8]) -> Result<(), ValidateError> {
    validate_with_max_version(bytes, 1 << 20, u16::MAX, VERSION_V3).map(|_| ())
}

fn emitter(e: &mut Encoder, size: f32) -> bool {
    e.emitter(
        [1, 2, 1],
        ParticleShape::Circle,
        BlendMode::SrcOver,
        8,
        0,
        [900.0, size, 100.0, 1.0],
        [0xFFFF_FFFF; 4],
        u16::MAX,
        0,
    )
}

#[test]
fn emitter_size_cap_uses_the_quantized_view() {
    // 270.81 pt is stored as round(270.81 * 8) / 8 = 270.75: the validator caps at 67.6875, not 67.7025
    for (w, h) in [(270.81, 800.0), (800.0, 270.81), (402.0, 297.3), (390.37, 844.11)] {
        let mut e = Encoder::new(w, h, BudgetCfg::KEYBOARD_THEME);
        assert!(emitter(&mut e, 1000.0), "{w} x {h}");
        assert_eq!(check(&e.finish()), Ok(()), "{w} x {h}");
    }
}

const SQUARE_VERBS: [u8; 5] = [0, 1, 1, 1, 4];
const SQUARE: [(f32, f32); 4] = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];

#[test]
fn clip_and_clip_path_share_clip_depth_four() {
    let mut e = Encoder::new(100.0, 100.0, BudgetCfg::KEYBOARD_THEME);
    assert!(e.push());
    assert!(e.clip_path(0, &SQUARE_VERBS, &SQUARE));
    assert!(e.clip(0.0, 0.0, 50.0, 50.0));
    assert!(e.clip(0.0, 0.0, 40.0, 40.0));
    assert!(e.clip(0.0, 0.0, 30.0, 30.0));
    // the fifth clip of the list, in one scope: the validator would reject the whole list, so the encoder refuses
    assert!(!e.clip(0.0, 0.0, 20.0, 20.0));
    assert!(!e.clip_path(0, &SQUARE_VERBS, &SQUARE));
    assert!(e.rect(1.0, 1.0, 5.0, 5.0, 0xFF00_00FF, FillOpts::default()));
    assert!(e.pop());
    // popping the scope gives its depth back
    assert!(e.push());
    assert!(e.clip(0.0, 0.0, 50.0, 50.0));
    assert!(e.pop());
    assert_eq!(check(&e.finish()), Ok(()));
}

#[test]
fn clip_depth_counts_across_nested_scopes() {
    let mut e = Encoder::new(100.0, 100.0, BudgetCfg::KEYBOARD_THEME);
    for _ in 0..2 {
        assert!(e.push());
        assert!(e.clip(0.0, 0.0, 50.0, 50.0));
        assert!(e.clip_path(0, &SQUARE_VERBS, &SQUARE));
    }
    assert!(!e.clip(0.0, 0.0, 10.0, 10.0));
    assert_eq!(check(&e.finish()), Ok(()));
}
