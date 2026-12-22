//! Normative 7-rule `MDL1` validator and zero-allocation instruction iterator (`LANGUAGE.md` §16.4).

use super::validate_v3::{check_clip_path, check_new_op, check_path_body, ListState};
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub version: u16,
    pub op_count: u16,
    pub byte_len: u32,
    pub view_w_q: u16,
    pub view_h_q: u16,
}

impl Header {
    pub fn view_w(self) -> f32 {
        f32::from(self.view_w_q) / 8.0
    }

    pub fn view_h(self) -> f32 {
        f32::from(self.view_h_q) / 8.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawOp<'a> {
    pub opcode: u8,
    pub flags: u8,
    pub payload: &'a [u8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidateError {
    BadHeader,
    BadMagic,
    UnsupportedVersion(u16),
    LengthMismatch,
    ExceedsHostLimit,
    BadOpAlignment { index: u16, offset: usize },
    BadFlags { opcode: u8, flags: u8 },
    BadPayloadSize { opcode: u8, size_bytes: u16 },
    InvalidUtf8 { opcode: u8 },
    StackOverflow,
    StackUnderflow,
    UnbalancedStack,
    ClipDepthOverflow,
    ScopedOpOutsidePush { opcode: u8 },
    DuplicateA11y,
    OpCountMismatch { header: u16, actual: u16 },
    /// An opcode the list's declared version does not define (`MDL1.md` §3.5 rule 3): the whole list is rejected.
    UnknownOpcode { opcode: u8 },
}

pub fn validate(bytes: &[u8], max_bytes: usize, max_ops: u16) -> Result<Header, ValidateError> {
    validate_with_max_version(bytes, max_bytes, max_ops, VERSION_V4)
}

/// Validates an `MDL1` byte stream rejecting any header version above `max_version`
/// (a v1-only replayer passes `VERSION`, rejecting v2 lists per `LANGUAGE.md` §16.4b).
pub fn validate_with_max_version(
    bytes: &[u8],
    max_bytes: usize,
    max_ops: u16,
    max_version: u16,
) -> Result<Header, ValidateError> {
    if bytes.len() < HEADER_LEN {
        return Err(ValidateError::BadHeader);
    }
    if bytes[0..4] != MAGIC {
        return Err(ValidateError::BadMagic);
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version < VERSION || version > max_version {
        return Err(ValidateError::UnsupportedVersion(version));
    }
    let op_count = u16::from_le_bytes([bytes[6], bytes[7]]);
    let byte_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let view_w_q = u16::from_le_bytes([bytes[12], bytes[13]]);
    let view_h_q = u16::from_le_bytes([bytes[14], bytes[15]]);
    if view_w_q == 0 || view_h_q == 0 {
        return Err(ValidateError::BadHeader);
    }
    if byte_len as usize != bytes.len() || (bytes.len() % 4) != 0 {
        return Err(ValidateError::LengthMismatch);
    }
    if bytes.len() > max_bytes || op_count > max_ops {
        return Err(ValidateError::ExceedsHostLimit);
    }

    let mut at = HEADER_LEN;
    let mut seen: u16 = 0;
    let mut push_depth: u8 = 0;
    let mut clip_stack = [0u8; 8];
    let mut clip_depth: u8 = 0;
    let mut seen_a11y = false;
    let max_coord = 4.0 * (f32::from(view_w_q) / 8.0).max(f32::from(view_h_q) / 8.0) + 1.0;
    let mut list = ListState::new(f32::from(view_w_q) / 8.0, f32::from(view_h_q) / 8.0);

    while at < bytes.len() {
        if seen == u16::MAX {
            return Err(ValidateError::OpCountMismatch { header: op_count, actual: u16::MAX });
        }
        let Some(head) = bytes.get(at..at + 4) else {
            return Err(ValidateError::BadOpAlignment { index: seen, offset: at });
        };
        let opcode = head[0];
        let flags = head[1];
        let size_bytes = u16::from_le_bytes([head[2], head[3]]);
        let step = usize::from(size_bytes);
        if size_bytes < 4 || (size_bytes % 4) != 0 || at.saturating_add(step) > bytes.len() {
            return Err(ValidateError::BadOpAlignment { index: seen, offset: at });
        }
        let payload = &bytes[at + 4..at + step];
        // G-07: `PARTICLES` needs version 2 and the view size for its ranges.
        if opcode == OP_PARTICLES {
            if version < VERSION_V2 {
                return Err(ValidateError::UnsupportedVersion(VERSION_V2));
            }
            let (w, h) = (f32::from(view_w_q) / 8.0, f32::from(view_h_q) / 8.0);
            if flags != 0 || ParticlesOp::parse(payload, w, h).is_none() {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        check_op(
            version,
            opcode,
            flags,
            size_bytes,
            payload,
            max_coord,
            &mut push_depth,
            &mut clip_stack,
            &mut clip_depth,
            &mut seen_a11y,
            &mut list,
        )?;
        seen += 1;
        at += step;
    }

    if seen != op_count {
        return Err(ValidateError::OpCountMismatch { header: op_count, actual: seen });
    }
    if push_depth != 0 {
        return Err(ValidateError::UnbalancedStack);
    }
    list.finish()?;
    Ok(Header { version, op_count, byte_len, view_w_q, view_h_q })
}

#[allow(clippy::too_many_arguments)]
fn check_op(
    version: u16,
    opcode: u8,
    flags: u8,
    size_bytes: u16,
    payload: &[u8],
    max_coord: f32,
    push_depth: &mut u8,
    clip_stack: &mut [u8; 8],
    clip_depth: &mut u8,
    seen_a11y: &mut bool,
    list: &mut ListState,
) -> Result<(), ValidateError> {
    let ext_len = |f: u8| -> usize {
        (if f & FLAG_OUTLINE != 0 { 4 } else { 0 })
            + (if f & FLAG_LINEAR_GRAD != 0 { 8 } else { 0 })
    };
    let check_fill = |base: usize, allow_sq: bool| -> Result<(), ValidateError> {
        let mask = FLAG_OUTLINE | FLAG_LINEAR_GRAD | if allow_sq { FLAG_SQUIRCLE } else { 0 };
        if flags & !mask != 0 {
            return Err(ValidateError::BadFlags { opcode, flags });
        }
        if payload.len() != base + ext_len(flags) {
            return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
        }
        Ok(())
    };

    match opcode {
        OP_CLEAR => {
            if flags != 0 { return Err(ValidateError::BadFlags { opcode, flags }); }
            if payload.len() != 4 { return Err(ValidateError::BadPayloadSize { opcode, size_bytes }); }
        }
        OP_RECT => check_fill(20, false)?,
        OP_RRECT => check_fill(24, true)?,
        OP_CIRCLE => check_fill(16, false)?,
        OP_ELLIPSE => check_fill(20, false)?,
        OP_TRI => check_fill(28, false)?,
        OP_POLY => {
            if flags & !(FLAG_OUTLINE | FLAG_LINEAR_GRAD) != 0 {
                return Err(ValidateError::BadFlags { opcode, flags });
            }
            if payload.len() < 8 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            let n = u16::from_le_bytes([payload[0], payload[1]]) as usize;
            if !(3..=16).contains(&n) || payload.len() != 8 + 8 * n + ext_len(flags) {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        OP_LINE => {
            if flags != 0 { return Err(ValidateError::BadFlags { opcode, flags }); }
            if payload.len() != 24 { return Err(ValidateError::BadPayloadSize { opcode, size_bytes }); }
        }
        OP_ARC => {
            if flags != 0 { return Err(ValidateError::BadFlags { opcode, flags }); }
            if payload.len() != 28 { return Err(ValidateError::BadPayloadSize { opcode, size_bytes }); }
        }
        OP_TEXT => {
            let v4 = version >= VERSION_V4;
            if flags & !(if v4 { 0x7F } else { 0x3F }) != 0 || ((flags >> 2) & 0x07) > 4 || (flags & 0x03) > 2 {
                return Err(ValidateError::BadFlags { opcode, flags });
            }
            if payload.len() < 20 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            let len = u16::from_le_bytes([payload[18], payload[19]]) as usize;
            let padded = (len + 3) & !3;
            let spaced = flags & TEXT_FLAG_SPACED != 0;
            if payload.len() != 20 + padded + if spaced { 4 } else { 0 } {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            if spaced {
                let at = 20 + padded;
                let spacing = f32::from_le_bytes([payload[at], payload[at + 1], payload[at + 2], payload[at + 3]]);
                if !(-32.0..=32.0).contains(&spacing) {
                    return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
                }
            }
            if core::str::from_utf8(&payload[20..20 + len]).is_err() {
                return Err(ValidateError::InvalidUtf8 { opcode });
            }
        }
        OP_SPRITE | OP_CAT | OP_ICON | OP_SHADE => {
            if flags != 0 { return Err(ValidateError::BadFlags { opcode, flags }); }
            if payload.len() != 20 { return Err(ValidateError::BadPayloadSize { opcode, size_bytes }); }
        }
        OP_PUSH => {
            if flags != 0 || !payload.is_empty() {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            if *push_depth >= 8 {
                return Err(ValidateError::StackOverflow);
            }
            clip_stack[*push_depth as usize] = 0;
            list.enter_scope(*push_depth as usize);
            *push_depth += 1;
        }
        OP_POP => {
            if flags != 0 || !payload.is_empty() {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            if *push_depth == 0 {
                return Err(ValidateError::StackUnderflow);
            }
            *push_depth -= 1;
            *clip_depth = clip_depth.saturating_sub(clip_stack[*push_depth as usize]);
        }
        OP_XFORM => {
            if *push_depth == 0 { return Err(ValidateError::ScopedOpOutsidePush { opcode }); }
            if flags != 0 || payload.len() != 24 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        OP_ALPHA => {
            if *push_depth == 0 { return Err(ValidateError::ScopedOpOutsidePush { opcode }); }
            if flags != 0 || payload.len() != 4 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        OP_CLIP => {
            if *push_depth == 0 { return Err(ValidateError::ScopedOpOutsidePush { opcode }); }
            if flags != 0 || payload.len() != 16 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            if *clip_depth >= 4 {
                return Err(ValidateError::ClipDepthOverflow);
            }
            *clip_depth += 1;
            clip_stack[(*push_depth - 1) as usize] += 1;
        }
        OP_LIVE_CLOCK => {
            if flags != 0 || payload.len() != 20 { return Err(ValidateError::BadPayloadSize { opcode, size_bytes }); }
        }
        OP_LIVE_TIMER => {
            if flags != 0 || payload.len() != 28 { return Err(ValidateError::BadPayloadSize { opcode, size_bytes }); }
        }
        OP_LIVE_PROGRESS => {
            // f32 x y w h, u32 color, f64 from, f64 until, u32 pad (KDL SPEC §3, 40 bytes).
            if flags != 0 || payload.len() != 40 { return Err(ValidateError::BadPayloadSize { opcode, size_bytes }); }
        }
        OP_A11Y => {
            if flags != 0 || payload.len() < 8 { return Err(ValidateError::BadPayloadSize { opcode, size_bytes }); }
            if *seen_a11y { return Err(ValidateError::DuplicateA11y); }
            let len = u16::from_le_bytes([payload[0], payload[1]]) as usize;
            let padded = (len + 3) & !3;
            if len > 192 || payload.len() != 8 + padded {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            if core::str::from_utf8(&payload[8..8 + len]).is_err() {
                return Err(ValidateError::InvalidUtf8 { opcode });
            }
            *seen_a11y = true;
        }
        // MDL1 v3 (`MDL1.md` §3.7): a path clip, counted like `CLIP`.
        OP_CLIP_PATH if version >= VERSION_V3 => {
            if *push_depth == 0 { return Err(ValidateError::ScopedOpOutsidePush { opcode }); }
            check_clip_path(flags, payload, max_coord, list, ValidateError::BadPayloadSize { opcode, size_bytes })?;
            if *clip_depth >= 4 {
                return Err(ValidateError::ClipDepthOverflow);
            }
            *clip_depth += 1;
            clip_stack[(*push_depth - 1) as usize] += 1;
        }
        _ => check_extended_op(version, opcode, flags, size_bytes, payload, max_coord, *push_depth, list)?,
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn check_extended_op(
    version: u16,
    opcode: u8,
    flags: u8,
    size_bytes: u16,
    payload: &[u8],
    max_coord: f32,
    push_depth: u8,
    list: &mut ListState,
) -> Result<(), ValidateError> {
    match opcode {
        OP_GRAD_LINEAR => {
            if flags != 0 || payload.len() < 40 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            if ShapeKind::from_u8(payload[36]).is_none() {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            let stops = payload[37] as usize;
            if !(2..=8).contains(&stops) || payload.len() != 40 + 8 * stops {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        OP_GRAD_RADIAL => {
            if flags != 0 || payload.len() < 40 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            if ShapeKind::from_u8(payload[36]).is_none() {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            let stops = payload[37] as usize;
            if !(2..=6).contains(&stops) || payload.len() != 40 + 8 * stops {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        OP_SILHOUETTE => {
            if flags != 0 || payload.len() != 40 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            if ShapeKind::from_u8(payload[36]).is_none() || payload[37] > 2 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        OP_SHADOW_DROP => {
            if flags != 0 || payload.len() != 40 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            let parts = if version >= VERSION_V4 { SHADOW_INSIDE } else { SHADOW_CUTOUT };
            if ShapeKind::from_u8(payload[36]).is_none() || payload[37] > parts {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        OP_MATERIAL_BACKDROP => {
            if flags != 0 || payload.len() != 28 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            if MaterialKind::from_u8(payload[24]).is_none()
                || ShapeKind::from_u8(payload[25]).is_none()
            {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        OP_GLYPH_RUN => {
            if flags != 0 || payload.len() < 24 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            let count = u16::from_le_bytes([payload[16], payload[17]]) as usize;
            // atlas 2 (the theme SDF atlas) needs version 3 (`MDL1.md` §3.8)
            let max_atlas = if version >= VERSION_V3 { 2 } else { 1 };
            if !(1..=4096).contains(&count) || payload.len() != 24 + 12 * count || payload[12] > max_atlas {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        OP_PIXEL_BITS => {
            if flags != 0 || payload.len() < 24 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            let cols = payload[20] as usize;
            let rows = payload[21] as usize;
            if !(1..=64).contains(&cols) || !(1..=64).contains(&rows) {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            let bit_bytes = (cols * rows).div_ceil(8);
            let padded = (bit_bytes + 3) & !3;
            if payload.len() != 24 + padded {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        OP_BLEND_MODE => {
            if push_depth == 0 {
                return Err(ValidateError::ScopedOpOutsidePush { opcode });
            }
            if flags != 0 || payload.len() != 4 || payload[1..4] != [0, 0, 0] {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            let Some(mode) = BlendMode::from_u8(payload[0]) else {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            };
            if mode.requires_v2() && version < VERSION_V2 {
                return Err(ValidateError::UnsupportedVersion(VERSION_V2));
            }
        }
        OP_SHADE_RECT => {
            if flags != 0 || payload.len() != 44 || ShapeKind::from_u8(payload[2]).is_none() {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        OP_SHADER_DEF => {
            if payload.len() < 16 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            // kind 16: bits 0..1 the dialect (0..2); bit 2 `samples_deck` from version 4 (`MDL1.md` §3.9)
            let flags_ok = if payload[2] == crate::shade::SHADER_KIND_MEW {
                flags & 0x03 <= 2 && flags & !0x07 == 0 && (flags & 0x04 == 0 || version >= VERSION_V5)
            } else {
                flags == 0
            };
            if !flags_ok {
                return Err(ValidateError::BadFlags { opcode, flags });
            }
            let code_len = u16::from_le_bytes([payload[14], payload[15]]) as usize;
            let padded = (code_len + 3) & !3;
            if code_len > 8192 || payload.len() != 16 + padded {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            if core::str::from_utf8(&payload[16..16 + code_len]).is_err() {
                return Err(ValidateError::InvalidUtf8 { opcode });
            }
        }
        OP_PATH_BEZIER => {
            if flags & !0x01 != 0 || payload.len() < 12 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            let verbs = u16::from_le_bytes([payload[8], payload[9]]) as usize;
            let pts = u16::from_le_bytes([payload[10], payload[11]]) as usize;
            let verbs_pad = (verbs + 3) & !3;
            if !(1..=64).contains(&verbs) || pts > 192 || payload.len() != 12 + verbs_pad + 8 * pts {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        // --- G-08: `PATH_EX 0x4B` (MDL1 v2, LANGUAGE.md §16.4b) ---
        OP_PATH_EX => {
            if version < VERSION_V2 {
                return Err(ValidateError::UnsupportedVersion(version));
            }
            // bit 1 linear gradient (v2); bits 2..4 feather / shadow / per-subpath gradient (v3); 1 and 4 exclusive;
            // bit 5 the shadow falls inside (v4, needs bit 3)
            let allowed = match version {
                VERSION_V4.. => 0x3E,
                VERSION_V3 => 0x1E,
                _ => FLAG_LINEAR_GRAD,
            };
            if flags & !allowed != 0 || (flags & 0x02 != 0 && flags & 0x10 != 0) || flags & 0x28 == 0x20 {
                return Err(ValidateError::BadFlags { opcode, flags });
            }
            let bad = ValidateError::BadPayloadSize { opcode, size_bytes };
            if payload.len() < 28 {
                return Err(bad);
            }
            let f = |off: usize| f32::from_le_bytes([payload[off], payload[off + 1], payload[off + 2], payload[off + 3]]);
            let stroke_w = f(4);
            let fill_rule = payload[8];
            let cap = payload[9];
            let join = payload[10];
            let dashed = payload[11];
            let (miter, dash_on, dash_off) = (f(12), f(16), f(20));
            let verb_count = u16::from_le_bytes([payload[24], payload[25]]) as usize;
            let point_count = u16::from_le_bytes([payload[26], payload[27]]) as usize;

            let stroke_ok = stroke_w.is_finite() && (stroke_w == 0.0 || (0.25..=32.0).contains(&stroke_w));
            let enums_ok = fill_rule <= 1 && cap <= 2 && join <= 2 && dashed <= 1;
            let miter_ok = miter.is_finite() && (1.0..=10.0).contains(&miter);
            let dash_ok = if dashed == 0 {
                dash_on == 0.0 && dash_off == 0.0
            } else {
                dash_on.is_finite()
                    && dash_off.is_finite()
                    && (0.5..=256.0).contains(&dash_on)
                    && (0.5..=256.0).contains(&dash_off)
            };
            if !stroke_ok || !enums_ok || !miter_ok || !dash_ok {
                return Err(bad);
            }
            let mut at = check_path_body(payload, 28, verb_count, point_count, max_coord, list, bad)?;
            let subpaths = payload[28..28 + verb_count].iter().filter(|&&v| v == PATH_VERB_MOVE).count();
            let tail = [(0x02, 8), (0x04, 4), (0x08, 16), (0x10, 12 * subpaths)]
                .iter()
                .filter(|(bit, _)| flags & bit != 0)
                .map(|(_, n)| n)
                .sum::<usize>();
            if payload.len() != at + tail {
                return Err(bad);
            }
            if flags & 0x02 != 0 {
                if !f(at + 4).is_finite() {
                    return Err(bad);
                }
                at += 8;
            }
            if flags & 0x04 != 0 {
                if !(0.25..=16.0).contains(&f(at)) {
                    return Err(bad);
                }
                at += 4;
            }
            if flags & 0x08 != 0 {
                if !f(at + 4).is_finite() || !f(at + 8).is_finite() || !(0.0..=32.0).contains(&f(at + 12)) {
                    return Err(bad);
                }
                at += 16;
            }
            if flags & 0x10 != 0 && (0..subpaths).any(|i| !f(at + 12 * i + 8).is_finite()) {
                return Err(bad);
            }
        }
        OP_IMAGE_DEF => {
            if version < VERSION_V2 {
                return Err(ValidateError::UnsupportedVersion(version));
            }
            if flags != 0 {
                return Err(ValidateError::BadFlags { opcode, flags });
            }
            if payload.len() != 40 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            let slot = u16::from_le_bytes([payload[0], payload[1]]);
            let w_px = u16::from_le_bytes([payload[2], payload[3]]);
            let h_px = u16::from_le_bytes([payload[4], payload[5]]);
            let pad = u16::from_le_bytes([payload[6], payload[7]]);
            // `+10 u16 kind`: 0 a still image; 1 an animated asset the host plays as a stream (version 3, one decoded
            // frame of at most `STREAM_IMAGE_MAX_SIDE`). A theme that stands still names a still image, never a frame.
            let kind = pad;
            let stream_side = crate::limits::STREAM_IMAGE_MAX_SIDE as u16;
            let kind_ok = match kind {
                0 => true,
                1 => version >= VERSION_V3 && w_px <= stream_side && h_px <= stream_side,
                _ => false,
            };
            let max_side = crate::limits::IMAGE_MAX_SIDE as u16;
            if usize::from(slot) >= ListState::image_slots(version)
                || w_px == 0
                || h_px == 0
                || w_px > max_side
                || h_px > max_side
                || !kind_ok
            {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            let bit = 1u32 << slot;
            if list.defined_images & bit != 0 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            list.defined_images |= bit;
        }
        OP_IMAGE => {
            if version < VERSION_V2 {
                return Err(ValidateError::UnsupportedVersion(version));
            }
            if flags != 0 {
                return Err(ValidateError::BadFlags { opcode, flags });
            }
            if payload.len() != 44 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            let slot = u16::from_le_bytes([payload[0], payload[1]]);
            if usize::from(slot) >= ListState::image_slots(version)
                || (list.defined_images & (1u32 << slot)) == 0
                || ImageFit::from_u8(payload[2]).is_none()
                || ImageSampling::from_u8(payload[3]).is_none()
            {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            let f = |off: usize| f32::from_le_bytes([payload[off], payload[off + 1], payload[off + 2], payload[off + 3]]);
            let (x, y, w, h) = (f(4), f(8), f(12), f(16));
            let (u0, v0, u1, v1) = (f(20), f(24), f(28), f(32));
            let (alpha, radius) = (f(36), f(40));
            let all_finite = [x, y, w, h, u0, v0, u1, v1, alpha, radius].iter().all(|v| v.is_finite());
            let uv_ok = [u0, v0, u1, v1].iter().all(|v| (0.0..=1.0).contains(v));
            if !all_finite || w < 0.0 || h < 0.0 || !uv_ok || !(0.0..=1.0).contains(&alpha) || radius < 0.0 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        // MDL1 v2: TEXT_BOX (0x4C) (`LANGUAGE.md` §16.4b)
        OP_TEXT_BOX => {
            if version < VERSION_V2 {
                return Err(ValidateError::UnsupportedVersion(version));
            }
            if flags != 0 {
                return Err(ValidateError::BadFlags { opcode, flags });
            }
            check_text_box_payload(opcode, size_bytes, payload)?;
        }
        OP_ANIM_KEY => {
            if push_depth == 0 {
                return Err(ValidateError::ScopedOpOutsidePush { opcode });
            }
            // v3: the particle bits 0..4 must be 0 (particles are `EMITTER`, `MDL1.md` §3.8)
            let allowed = if version >= VERSION_V3 { 0 } else { 0x1F };
            if flags & !allowed != 0 || payload.len() != 68 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            list.anim_key(push_depth, u16::from_le_bytes([payload[0], payload[1]]));
        }
        OP_ANIM_AMBIENT => {
            if push_depth == 0 {
                return Err(ValidateError::ScopedOpOutsidePush { opcode });
            }
            // kinds 7..12 and binds 5..7 are version 3 (`MDL1.md` §3.8)
            // kinds 13 `dial` and 14 `near` are version 3 too (§3.8, §6 item 6)
            let (max_kind, max_bind) = if version >= VERSION_V3 { (14, 7) } else { (6, 4) };
            if flags != 0 || payload.len() != 28 || payload[0] > max_kind || payload[1] > max_bind {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
            if payload[0] >= 13 && !hit_ambient_fields_ok(payload) {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        OP_ANIM_ENTRY => {
            if push_depth == 0 {
                return Err(ValidateError::ScopedOpOutsidePush { opcode });
            }
            if flags != 0 || payload.len() != 32 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        OP_ANIM_TELEMETRY => {
            let bad = ValidateError::BadPayloadSize { opcode, size_bytes };
            if flags != 0 || payload.len() != 24 {
                return Err(bad);
            }
            list.telemetry(version, payload, bad)?;
        }
        OP_LAYER_REGION => {
            if flags != 0 || payload.len() != 24 {
                return Err(ValidateError::BadPayloadSize { opcode, size_bytes });
            }
        }
        // Checked in `validate` (it needs the view size).
        OP_PARTICLES => {}
        // Rule 4 (`MDL1.md` §3.5): ops of versions 3/4 when declared, anything else rejects the list.
        _ => check_new_op(version, opcode, flags, size_bytes, payload, push_depth, list)?,
    }
    Ok(())
}

/// Zero-allocation iterator over a validated `MDL1` instruction stream.
pub struct OpIter<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) at: usize,
}

impl<'a> OpIter<'a> {
    pub fn new_checked(bytes: &'a [u8], max_bytes: usize, max_ops: u16) -> Result<(Header, Self), ValidateError> {
        let header = validate(bytes, max_bytes, max_ops)?;
        Ok((header, Self { bytes, at: HEADER_LEN }))
    }

    /// Like [`Self::new_checked`] for a replayer that reads lists up to `max_version`.
    pub fn new_checked_max(
        bytes: &'a [u8],
        max_bytes: usize,
        max_ops: u16,
        max_version: u16,
    ) -> Result<(Header, Self), ValidateError> {
        let header = validate_with_max_version(bytes, max_bytes, max_ops, max_version)?;
        Ok((header, Self { bytes, at: HEADER_LEN }))
    }
}

impl<'a> Iterator for OpIter<'a> {
    type Item = RawOp<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.at >= self.bytes.len() {
            return None;
        }
        let head = &self.bytes[self.at..self.at + 4];
        let opcode = head[0];
        let flags = head[1];
        let step = usize::from(u16::from_le_bytes([head[2], head[3]]));
        let payload = &self.bytes[self.at + 4..self.at + step];
        self.at += step;
        Some(RawOp { opcode, flags, payload })
    }
}

/// Decoded view of a validated `OP_TEXT_BOX (0x4C)` payload (`LANGUAGE.md` §16.4b).
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedTextBox<'a> {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub size: f32,
    pub line_h: f32,
    pub color: u32,
    pub align: u8,
    pub valign: u8,
    pub weight: u8,
    pub family: u8,
    pub overflow: u8,
    pub line_starts: Vec<u16>,
    pub spans: Vec<crate::text::ResolvedSpan>,
    pub text: &'a str,
}

/// `ANIM_AMBIENT` kinds 13 and 14: `speed` = `lo`, `amplitude` = `hi`, `phase` = smoothing ms, `reactivity` = the gain.
/// `dial` needs a bind (a rotation of nothing is an author slip) and angles within one turn; `near` reads the hit
/// itself, so its bind is 0 and its levels are `0..=1`.
fn hit_ambient_fields_ok(payload: &[u8]) -> bool {
    let f = |at: usize| read_f32_le(&payload[at..at + 4]);
    let (px, py, lo, hi, smooth, react) = (f(4), f(8), f(12), f(16), f(20), f(24));
    let finite = [px, py, lo, hi, smooth, react].iter().all(|v| v.is_finite());
    if !finite || !(0.0..=2000.0).contains(&smooth) || !(0.0..=64.0).contains(&react) {
        return false;
    }
    match payload[0] {
        13 => payload[1] != 0 && lo.abs() <= core::f32::consts::TAU && hi.abs() <= core::f32::consts::TAU,
        _ => payload[1] == 0 && (0.0..=1.0).contains(&lo) && (0.0..=1.0).contains(&hi),
    }
}

fn read_f32_le(b: &[u8]) -> f32 {
    f32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

fn check_text_box_payload(opcode: u8, size_bytes: u16, payload: &[u8]) -> Result<(), ValidateError> {
    let bad = || ValidateError::BadPayloadSize { opcode, size_bytes };
    if payload.len() < 40 {
        return Err(bad());
    }
    let x = read_f32_le(&payload[0..4]);
    let y = read_f32_le(&payload[4..8]);
    let w = read_f32_le(&payload[8..12]);
    let h = read_f32_le(&payload[12..16]);
    let size = read_f32_le(&payload[16..20]);
    let line_h = read_f32_le(&payload[20..24]);
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() || w < 0.0 || h < 0.0 {
        return Err(bad());
    }
    if !size.is_finite()
        || !(crate::text::TEXT_BOX_SIZE_MIN..=crate::text::TEXT_BOX_SIZE_MAX_TEXT_HOST).contains(&size)
        || !line_h.is_finite()
        || line_h < size * crate::text::LINE_HEIGHT_MIN - 1e-3
        || line_h > size * crate::text::LINE_HEIGHT_MAX + 1e-3
    {
        return Err(bad());
    }
    let align = payload[28];
    let valign = payload[29];
    let weight = payload[30];
    let family = payload[31];
    let line_n = payload[32] as usize;
    let overflow = payload[33];
    let span_n = payload[34] as usize;
    let pad0 = payload[35];
    let len = u16::from_le_bytes([payload[36], payload[37]]) as usize;
    let pad1 = u16::from_le_bytes([payload[38], payload[39]]);
    if align > 3
        || valign > 2
        || weight > 3
        || family > 4
        || !(1..=crate::limits::TEXT_BOX_LINES).contains(&line_n)
        || overflow > 1
        || span_n > crate::limits::TEXT_BOX_SPANS
        || pad0 != 0
        || pad1 != 0
        || len > crate::limits::TEXT_BOX_BYTES
    {
        return Err(bad());
    }
    let line_pad = (2 * line_n + 3) & !3;
    let span_bytes = 12 * span_n;
    let utf8_pad = (len + 3) & !3;
    if payload.len() != 40 + line_pad + span_bytes + utf8_pad {
        return Err(bad());
    }
    if (line_n & 1) != 0 && u16::from_le_bytes([payload[40 + 2 * line_n], payload[40 + 2 * line_n + 1]]) != 0 {
        return Err(bad());
    }
    let spans_off = 40 + line_pad;
    let utf8_off = spans_off + span_bytes;
    let text = core::str::from_utf8(&payload[utf8_off..utf8_off + len])
        .map_err(|_| ValidateError::InvalidUtf8 { opcode })?;
    if payload[utf8_off + len..utf8_off + utf8_pad].iter().any(|&b| b != 0) {
        return Err(bad());
    }
    let mut prev_start = 0usize;
    for i in 0..line_n {
        let off = u16::from_le_bytes([payload[40 + 2 * i], payload[40 + 2 * i + 1]]) as usize;
        if off > len || !text.is_char_boundary(off) {
            return Err(bad());
        }
        if i == 0 {
            if off != 0 {
                return Err(bad());
            }
        } else if off <= prev_start {
            return Err(bad());
        }
        prev_start = off;
    }
    for i in 0..span_n {
        let s = &payload[spans_off + 12 * i..spans_off + 12 * (i + 1)];
        let start = u16::from_le_bytes([s[0], s[1]]) as usize;
        let end = u16::from_le_bytes([s[2], s[3]]) as usize;
        let s_weight = s[8];
        let s_style = s[9];
        let s_pad = u16::from_le_bytes([s[10], s[11]]);
        if start >= end
            || end > len
            || !text.is_char_boundary(start)
            || !text.is_char_boundary(end)
            || s_weight > 3
            || (s_style & !0x07) != 0
            || s_pad != 0
        {
            return Err(bad());
        }
    }
    Ok(())
}

/// Decodes a validated `OP_TEXT_BOX (0x4C)` payload.
pub fn decode_text_box(payload: &[u8]) -> Option<DecodedTextBox<'_>> {
    if check_text_box_payload(OP_TEXT_BOX, (payload.len() + 4) as u16, payload).is_err() {
        return None;
    }
    let line_n = payload[32] as usize;
    let span_n = payload[34] as usize;
    let len = u16::from_le_bytes([payload[36], payload[37]]) as usize;
    let line_pad = (2 * line_n + 3) & !3;
    let spans_off = 40 + line_pad;
    let utf8_off = spans_off + 12 * span_n;
    let mut line_starts = Vec::with_capacity(line_n);
    for i in 0..line_n {
        line_starts.push(u16::from_le_bytes([payload[40 + 2 * i], payload[40 + 2 * i + 1]]));
    }
    let mut spans = Vec::with_capacity(span_n);
    for i in 0..span_n {
        let s = &payload[spans_off + 12 * i..spans_off + 12 * (i + 1)];
        spans.push(crate::text::ResolvedSpan {
            start: u16::from_le_bytes([s[0], s[1]]),
            end: u16::from_le_bytes([s[2], s[3]]),
            color: u32::from_le_bytes([s[4], s[5], s[6], s[7]]),
            weight: s[8],
            style: s[9],
        });
    }
    let text = core::str::from_utf8(&payload[utf8_off..utf8_off + len]).ok()?;
    Some(DecodedTextBox {
        x: read_f32_le(&payload[0..4]),
        y: read_f32_le(&payload[4..8]),
        w: read_f32_le(&payload[8..12]),
        h: read_f32_le(&payload[12..16]),
        size: read_f32_le(&payload[16..20]),
        line_h: read_f32_le(&payload[20..24]),
        color: u32::from_le_bytes([payload[24], payload[25], payload[26], payload[27]]),
        align: payload[28],
        valign: payload[29],
        weight: payload[30],
        family: payload[31],
        overflow: payload[33],
        line_starts,
        spans,
        text,
    })
}
