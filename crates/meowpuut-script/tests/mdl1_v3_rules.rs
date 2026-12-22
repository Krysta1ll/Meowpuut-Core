//! MDL1 version rules frozen in C0 (`docs/mew/MDL1.md` §3.5–§3.9): an opcode the declared version does not
//! define rejects the whole list, and the version-3/4 ops and extensions are admitted only from their version.

use meowpuut_script::drawlist::{
    validate, validate_with_max_version, ValidateError, MAGIC, OP_ANIM_AMBIENT, OP_ANIM_KEY, OP_ANIM_TELEMETRY,
    OP_BLUR_GROUP, OP_IMAGE_DEF, OP_KEY_FX, OP_PATH_EX, OP_POP, OP_PUSH, OP_SHADE_KEYS, OP_TIMELINE, VERSION,
    VERSION_V2, VERSION_V3, VERSION_V5,
};

/// One op: `(opcode, flags, payload)`.
type Op = (u8, u8, Vec<u8>);

/// A list with a 100 × 50 pt view.
fn list(version: u16, ops: &[Op]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(&(ops.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&800u16.to_le_bytes());
    out.extend_from_slice(&400u16.to_le_bytes());
    for (opcode, flags, payload) in ops {
        assert_eq!(payload.len() % 4, 0);
        out.extend_from_slice(&[*opcode, *flags]);
        out.extend_from_slice(&((payload.len() + 4) as u16).to_le_bytes());
        out.extend_from_slice(payload);
    }
    let len = out.len() as u32;
    out[8..12].copy_from_slice(&len.to_le_bytes());
    out
}

fn check(version: u16, ops: &[Op]) -> Result<(), ValidateError> {
    validate_with_max_version(&list(version, ops), 1 << 20, 4096, VERSION_V5).map(|_| ())
}

fn push() -> Op {
    (OP_PUSH, 0, Vec::new())
}

fn pop() -> Op {
    (OP_POP, 0, Vec::new())
}

fn f32s(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn anim_key(key_index: u16, flags: u8) -> Op {
    let mut p = vec![0u8; 68];
    p[0..2].copy_from_slice(&key_index.to_le_bytes());
    (OP_ANIM_KEY, flags, p)
}

fn key_fx(key_index: u16) -> Op {
    let mut p = key_index.to_le_bytes().to_vec();
    p.extend_from_slice(&[1, 0]);
    p.extend(f32s(&[0.95, 0.95]));
    p.extend_from_slice(&[0; 8]);
    p.extend(f32s(&[4.0]));
    (OP_KEY_FX, 0, p)
}

fn ambient(kind: u8) -> Op {
    let mut p = vec![kind, 0, 0, 0];
    p.extend(f32s(&[0.0; 6]));
    (OP_ANIM_AMBIENT, 0, p)
}

fn image_def(slot: u16) -> Op {
    let mut p = vec![0u8; 40];
    p[0..2].copy_from_slice(&slot.to_le_bytes());
    p[2..4].copy_from_slice(&8u16.to_le_bytes());
    p[4..6].copy_from_slice(&8u16.to_le_bytes());
    (OP_IMAGE_DEF, 0, p)
}

/// An alpha track from 0 to 1 over 500 ms on `appear`; `first_t` is the first key's time.
fn timeline(first_t: f32) -> Op {
    let mut p = vec![1, 1, 0, 0];
    p.extend(f32s(&[0.0, 500.0]));
    p.extend_from_slice(&[5, 2, 0, 0]);
    for (t, v) in [(first_t, 0.0), (500.0, 1.0)] {
        p.extend(f32s(&[t, v]));
        p.extend_from_slice(&[0; 4]);
    }
    (OP_TIMELINE, 0, p)
}

/// A filled triangle; `flags` bit 2 adds a feather tail.
fn path_ex(flags: u8) -> Op {
    let mut p = f32s(&[0.0, 0.0]);
    p[0..4].copy_from_slice(&0xFF00_00FFu32.to_le_bytes());
    p.extend_from_slice(&[0, 0, 0, 0]);
    p.extend(f32s(&[4.0, 0.0, 0.0]));
    p.extend_from_slice(&4u16.to_le_bytes());
    p.extend_from_slice(&3u16.to_le_bytes());
    p.extend_from_slice(&[0, 1, 1, 4]);
    p.extend(f32s(&[0.0, 0.0, 10.0, 0.0, 10.0, 10.0]));
    if flags & 0x04 != 0 {
        p.extend(f32s(&[2.0]));
    }
    (OP_PATH_EX, flags, p)
}

fn telemetry() -> Op {
    (OP_ANIM_TELEMETRY, 0, vec![0; 24])
}

fn shade_keys() -> Op {
    let mut p = vec![0, 0, 1, 0, 0, 0, 0, 0];
    p.extend(f32s(&[50.0, 25.0, 10.0, 10.0, 0.0, 2.0]));
    p.extend_from_slice(&[0; 12]);
    (OP_SHADE_KEYS, 0, p)
}

fn blur_group() -> Op {
    (OP_BLUR_GROUP, 0, f32s(&[4.0, 0.0, 0.0, 100.0, 50.0]))
}

#[test]
fn undefined_opcode_rejects_the_list() {
    let op = (0x0F, 0, Vec::new());
    assert_eq!(check(VERSION, &[op]), Err(ValidateError::UnknownOpcode { opcode: 0x0F }));
}

#[test]
fn version_three_ops_need_a_version_three_header() {
    assert_eq!(check(VERSION_V3, &[shade_keys()]), Ok(()));
    assert_eq!(check(VERSION_V2, &[shade_keys()]), Err(ValidateError::UnknownOpcode { opcode: OP_SHADE_KEYS }));
    // `validate()` (the FFI / JNI / raster entry) takes every shipped version and refuses the unshipped version 5
    assert_eq!(validate(&list(VERSION_V3, &[shade_keys()]), 1 << 20, 4096).map(|_| ()), Ok(()));
    let v5 = list(VERSION_V5, &[shade_keys()]);
    assert_eq!(validate(&v5, 1 << 20, 4096).map(|_| ()), Err(ValidateError::UnsupportedVersion(VERSION_V5)));
}

#[test]
fn blur_group_is_rejected_by_the_shipped_validate() {
    let v3_header = list(VERSION_V3, &[push(), blur_group(), pop()]);
    assert_eq!(validate(&v3_header, 1 << 20, 4096).map(|_| ()), Err(ValidateError::UnknownOpcode { opcode: OP_BLUR_GROUP }));
    let v5_header = list(VERSION_V5, &[push(), blur_group(), pop()]);
    assert_eq!(validate(&v5_header, 1 << 20, 4096).map(|_| ()), Err(ValidateError::UnsupportedVersion(VERSION_V5)));
}

#[test]
fn ambient_kinds_past_six_need_version_three() {
    let ops = [push(), ambient(7), pop()];
    assert!(matches!(check(VERSION_V2, &ops), Err(ValidateError::BadPayloadSize { opcode: OP_ANIM_AMBIENT, .. })));
    assert_eq!(check(VERSION_V3, &ops), Ok(()));
}

#[test]
fn image_slots_past_three_need_version_three() {
    assert!(matches!(check(VERSION_V2, &[image_def(5)]), Err(ValidateError::BadPayloadSize { opcode: OP_IMAGE_DEF, .. })));
    assert_eq!(check(VERSION_V3, &[image_def(5), image_def(19)]), Ok(()));
    assert!(matches!(check(VERSION_V3, &[image_def(20)]), Err(ValidateError::BadPayloadSize { .. })));
}

#[test]
fn key_fx_follows_its_anim_key() {
    assert!(matches!(check(VERSION_V3, &[push(), key_fx(3), pop()]), Err(ValidateError::BadPayloadSize { opcode: OP_KEY_FX, .. })));
    assert!(matches!(
        check(VERSION_V3, &[push(), anim_key(2, 0), key_fx(3), pop()]),
        Err(ValidateError::BadPayloadSize { opcode: OP_KEY_FX, .. })
    ));
    assert_eq!(check(VERSION_V3, &[push(), anim_key(3, 0), key_fx(3), pop()]), Ok(()));
    // a new scope forgets the key of the previous one
    assert!(matches!(
        check(VERSION_V3, &[push(), anim_key(3, 0), pop(), push(), key_fx(3), pop()]),
        Err(ValidateError::BadPayloadSize { opcode: OP_KEY_FX, .. })
    ));
    // particle bits on ANIM_KEY are version 1–2 only
    assert_eq!(check(VERSION_V2, &[push(), anim_key(3, 0x01), pop()]), Ok(()));
    assert!(check(VERSION_V3, &[push(), anim_key(3, 0x01), pop()]).is_err());
}

#[test]
fn timeline_starts_at_zero() {
    assert_eq!(check(VERSION_V3, &[push(), timeline(0.0), pop()]), Ok(()));
    assert!(matches!(check(VERSION_V3, &[push(), timeline(10.0), pop()]), Err(ValidateError::BadPayloadSize { opcode: OP_TIMELINE, .. })));
    assert_eq!(check(VERSION_V3, &[timeline(0.0)]), Err(ValidateError::ScopedOpOutsidePush { opcode: OP_TIMELINE }));
}

#[test]
fn telemetry_is_capped_at_two_from_version_three() {
    let ops = [telemetry(), telemetry(), telemetry()];
    assert_eq!(check(VERSION_V2, &ops), Ok(()));
    assert_eq!(check(VERSION_V3, &ops), Err(ValidateError::ExceedsHostLimit));
    assert_eq!(check(VERSION_V3, &ops[..2]), Ok(()));
}

#[test]
fn blur_group_is_version_five() {
    let ops = [push(), blur_group(), pop()];
    assert_eq!(check(VERSION_V3, &ops), Err(ValidateError::UnknownOpcode { opcode: OP_BLUR_GROUP }));
    assert_eq!(check(VERSION_V5, &ops), Ok(()));
}

#[test]
fn path_feather_is_version_three() {
    assert_eq!(check(VERSION_V2, &[path_ex(0)]), Ok(()));
    assert_eq!(check(VERSION_V2, &[path_ex(0x04)]), Err(ValidateError::BadFlags { opcode: OP_PATH_EX, flags: 0x04 }));
    assert_eq!(check(VERSION_V3, &[path_ex(0x04)]), Ok(()));
}
