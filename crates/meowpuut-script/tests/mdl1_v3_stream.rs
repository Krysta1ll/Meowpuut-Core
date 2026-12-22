//! `IMAGE_DEF` kind 1 (`MDL1.md` §3.8): an animated asset the host plays as a stream. The encoder, the validator's
//! rules and a committed golden (`Tests/mdl1-v3-stream/`, `MEW_BLESS=1` rewrites it).

use std::path::PathBuf;

use meowpuut_script::drawlist::{
    validate, validate_with_max_version, BudgetCfg, Encoder, ImageFit, ImageSampling, ValidateError, HEADER_LEN, OP_IMAGE_DEF, VERSION_V2, VERSION_V3,
};

fn enc() -> Encoder {
    Encoder::new(402.0, 297.0, BudgetCfg::KEYBOARD_THEME)
}

fn list(w: u16, h: u16) -> Vec<u8> {
    let mut e = enc();
    assert!(e.image_def_stream(5, w, h, [7; 32]));
    assert!(e.image(5, ImageFit::Cover, ImageSampling::Linear, 0.0, 0.0, 402.0, 297.0, [0.0, 0.0, 1.0, 1.0], 1.0, 0.0));
    e.finish()
}

fn kind_at(bytes: &[u8]) -> usize {
    let mut at = HEADER_LEN;
    while bytes[at] != OP_IMAGE_DEF {
        at += usize::from(u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]));
    }
    at + 4 + 6
}

#[test]
fn a_streamed_image_is_a_valid_version_three_list() {
    let bytes = list(480, 300);
    assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), VERSION_V3);
    assert_eq!(validate(&bytes, 1 << 20, u16::MAX).map(|_| ()), Ok(()));
    let at = kind_at(&bytes);
    assert_eq!(u16::from_le_bytes([bytes[at], bytes[at + 1]]), 1);
}

#[test]
fn the_validator_holds_the_stream_rules() {
    let good = list(480, 300);
    let at = kind_at(&good);
    // kinds past the table: 2 (the held kind of an earlier draft never shipped) and anything with high bits set
    for kind in [2u16, 3, 0x0101] {
        let mut b = good.clone();
        b[at..at + 2].copy_from_slice(&kind.to_le_bytes());
        assert!(matches!(validate(&b, 1 << 20, u16::MAX), Err(ValidateError::BadPayloadSize { opcode: OP_IMAGE_DEF, .. })), "kind {kind}");
    }
    // a streamed frame is at most 480 px a side (two resident frames stay under 2 MiB)
    let mut wide = good.clone();
    wide[at - 4..at - 2].copy_from_slice(&481u16.to_le_bytes());
    assert!(matches!(validate(&wide, 1 << 20, u16::MAX), Err(ValidateError::BadPayloadSize { opcode: OP_IMAGE_DEF, .. })));
    // version 2 does not know kinds: the list is refused whole
    let mut v2 = good.clone();
    v2[4..6].copy_from_slice(&VERSION_V2.to_le_bytes());
    assert!(validate_with_max_version(&v2, 1 << 20, u16::MAX, VERSION_V3).is_err());
    // the encoder refuses what the validator would
    assert!(!enc().image_def_stream(5, 481, 300, [7; 32]));
    // a still image of 2048 px is untouched
    let mut still = enc();
    assert!(still.image_def(5, 2048, 2048, [7; 32]));
    assert_eq!(validate(&still.finish(), 1 << 20, u16::MAX).map(|_| ()), Ok(()));
}

#[test]
fn the_golden_is_what_the_encoder_writes() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Tests/mdl1-v3-stream");
    let path = dir.join("playing.mdl1");
    let bytes = list(480, 300);
    if std::env::var_os("MEW_BLESS").is_some() {
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(&path, &bytes).expect("write");
    }
    assert_eq!(std::fs::read(&path).ok().as_deref(), Some(bytes.as_slice()), "playing (MEW_BLESS=1 rewrites)");
}
