//! Version rules of `MDL1` v3..v5 (`docs/mew/MDL1.md` §3.5–§3.10): the per-list state they need and the structural
//! checks of the keyboard.theme ops `0x55..=0x5E`. Frozen in C0; the encoders arrive with C5a/C5b. The op bodies
//! live in `keys.rs` (C5a) and `scene.rs` (C5b) so the two packages never edit the same match.

mod keys;
mod scene;

use super::*;
pub(super) use scene::check_clip_path;

const NO_KEY: u16 = u16::MAX;
/// Scopes the validator tracks: `PUSH` depth is at most 8.
const SCOPES: usize = 8;
const EASING_MAX: u8 = 6;

/// Per-list counters and per-scope marks for the version rules.
pub(super) struct ListState {
    view_short: f32,
    pub(super) path_points: usize,
    pub(super) defined_images: u32,
    /// `ANIM_KEY.key_index` of each open scope (`NO_KEY` = none), and what the scope already holds.
    scope_key: [u16; SCOPES],
    scope_key_fx: [bool; SCOPES],
    scope_timeline: [bool; SCOPES],
    emitters: u8,
    particles: u16,
    telemetry: u8,
    timelines: u8,
    react_timelines: u16,
    react_emitters: u16,
    /// The `REACT` op's size and the highest timeline / emitter ordinal (+1) its rows name.
    react: Option<(u16, u16, u16)>,
    transitions: [bool; 3],
    popovers: [bool; 3],
    blur: bool,
    poses: usize,
    rigs: usize,
    field: bool,
}

impl ListState {
    pub(super) fn new(view_w: f32, view_h: f32) -> Self {
        Self {
            view_short: view_w.min(view_h),
            path_points: 0,
            defined_images: 0,
            scope_key: [NO_KEY; SCOPES],
            scope_key_fx: [false; SCOPES],
            scope_timeline: [false; SCOPES],
            emitters: 0,
            particles: 0,
            telemetry: 0,
            timelines: 0,
            react_timelines: 0,
            react_emitters: 0,
            react: None,
            transitions: [false; 3],
            popovers: [false; 3],
            blur: false,
            poses: 0,
            rigs: 0,
            field: false,
        }
    }

    /// A `PUSH` opened the scope at index `scope` (its depth − 1).
    pub(super) fn enter_scope(&mut self, scope: usize) {
        self.scope_key[scope] = NO_KEY;
        self.scope_key_fx[scope] = false;
        self.scope_timeline[scope] = false;
    }

    pub(super) fn anim_key(&mut self, push_depth: u8, key_index: u16) {
        self.scope_key[usize::from(push_depth) - 1] = key_index;
    }

    pub(super) fn image_slots(version: u16) -> usize {
        if version >= VERSION_V3 { IMAGE_SLOTS_V3 } else { crate::limits::IMAGES }
    }

    /// `ANIM_TELEMETRY` in a version-3 list: at most 2, particle fields 0 (`MDL1.md` §3.8).
    pub(super) fn telemetry(&mut self, version: u16, payload: &[u8], bad: ValidateError) -> Result<(), ValidateError> {
        if version < VERSION_V3 {
            return Ok(());
        }
        if payload[3] != 0 || f32_at(payload, 20).to_bits() != 0 {
            return Err(bad);
        }
        self.telemetry += 1;
        if self.telemetry > 2 {
            return Err(ValidateError::ExceedsHostLimit);
        }
        Ok(())
    }

    /// Checks that need the whole list: every ordinal a `REACT` row names exists.
    pub(super) fn finish(&self) -> Result<(), ValidateError> {
        if let Some((size_bytes, timelines, emitters)) = self.react {
            if timelines > self.react_timelines || emitters > self.react_emitters {
                return Err(ValidateError::BadPayloadSize { opcode: OP_REACT, size_bytes });
            }
        }
        Ok(())
    }
}

fn f32_at(p: &[u8], at: usize) -> f32 {
    f32::from_le_bytes([p[at], p[at + 1], p[at + 2], p[at + 3]])
}

fn u16_at(p: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([p[at], p[at + 1]])
}

fn finite(p: &[u8], from: usize, count: usize) -> bool {
    (0..count).all(|i| f32_at(p, from + 4 * i).is_finite())
}

/// The verbs and points of a `PATH_EX` / `CLIP_PATH` body: `verb_count` verbs at `at` padded to 4, then the points;
/// the first verb is `M`, the verbs consume exactly `point_count` points, the padding is 0, every point is finite and
/// within `max_coord`, and the list's point budget holds. Returns the offset just past the points.
pub(super) fn check_path_body(
    payload: &[u8],
    at: usize,
    verb_count: usize,
    point_count: usize,
    max_coord: f32,
    list: &mut ListState,
    bad: ValidateError,
) -> Result<usize, ValidateError> {
    if !(1..=crate::limits::PATH_VERBS).contains(&verb_count) || point_count > crate::limits::PATH_POINTS {
        return Err(bad);
    }
    let next_total = list.path_points.saturating_add(point_count);
    if next_total > crate::limits::PATH_VIEW_POINTS_DEFAULT as usize {
        return Err(ValidateError::ExceedsHostLimit);
    }
    list.path_points = next_total;
    let verbs_pad = (verb_count + 3) & !3;
    let end = at + verbs_pad + 8 * point_count;
    if payload.len() < end {
        return Err(bad);
    }
    let verbs = &payload[at..at + verb_count];
    if verbs[0] != PATH_VERB_MOVE {
        return Err(bad);
    }
    let mut needed = 0usize;
    for &v in verbs {
        needed += path_verb_points(v).ok_or(bad)?;
    }
    if needed != point_count || payload[at + verb_count..at + verbs_pad].iter().any(|&b| b != 0) {
        return Err(bad);
    }
    for i in 0..point_count {
        let (x, y) = (f32_at(payload, at + verbs_pad + 8 * i), f32_at(payload, at + verbs_pad + 8 * i + 4));
        if !x.is_finite() || !y.is_finite() || x.abs() > max_coord || y.abs() > max_coord {
            return Err(bad);
        }
    }
    Ok(end)
}

/// An opcode outside the v1/v2 tables: the version-3/4 ops when the list's version admits them, else
/// `UnknownOpcode` (`MDL1.md` §3.5 rule 3). `CLIP_PATH` is checked by the caller (it changes the clip depth).
#[allow(clippy::too_many_arguments)]
pub(super) fn check_new_op(
    version: u16,
    opcode: u8,
    flags: u8,
    size_bytes: u16,
    payload: &[u8],
    push_depth: u8,
    list: &mut ListState,
) -> Result<(), ValidateError> {
    let admitted = match opcode {
        OP_SHADE_KEYS..=OP_GRAD_CONIC => version >= VERSION_V3,
        OP_POSE | OP_RIG | OP_FIELD => version >= VERSION_V4,
        OP_BLUR_GROUP => version >= VERSION_V5,
        _ => false,
    };
    if !admitted {
        return Err(ValidateError::UnknownOpcode { opcode });
    }
    let bad = ValidateError::BadPayloadSize { opcode, size_bytes };
    // A `POSE`'s flags are its kind, read with its body.
    if flags != 0 && opcode != OP_POSE {
        return Err(ValidateError::BadFlags { opcode, flags });
    }
    let scoped = matches!(opcode, OP_KEY_FX | OP_TIMELINE | OP_BLUR_GROUP | OP_POSE);
    if scoped && push_depth == 0 {
        return Err(ValidateError::ScopedOpOutsidePush { opcode });
    }
    let scope = usize::from(push_depth.max(1)) - 1;
    match opcode {
        OP_SHADE_KEYS | OP_KEY_FX | OP_POPOVER_STYLE => keys::check_key_op(opcode, payload, scope, list, bad),
        OP_EMITTER | OP_TIMELINE | OP_REACT | OP_TRANSITION | OP_GRAD_CONIC => {
            scene::check_scene_op(opcode, size_bytes, payload, scope, list, bad)
        }
        OP_POSE => {
            list.poses += 1;
            if list.poses > pose::POSES_MAX {
                return Err(ValidateError::ExceedsHostLimit);
            }
            Pose::parse(flags, payload).map(|_| ()).ok_or(bad)
        }
        OP_RIG => {
            list.rigs += 1;
            if list.rigs > pose::RIGS_MAX {
                return Err(ValidateError::ExceedsHostLimit);
            }
            Rig::parse(payload).map(|_| ()).ok_or(bad)
        }
        OP_FIELD => {
            if std::mem::replace(&mut list.field, true) {
                return Err(ValidateError::ExceedsHostLimit);
            }
            Field::parse(payload).map(|_| ()).ok_or(bad)
        }
        OP_BLUR_GROUP => {
            if payload.len() != 20 {
                return Err(bad);
            }
            let ok = (0.5..=24.0).contains(&f32_at(payload, 0))
                && finite(payload, 4, 4)
                && f32_at(payload, 12) >= 0.0
                && f32_at(payload, 16) >= 0.0;
            if !ok {
                return Err(bad);
            }
            if list.blur {
                return Err(ValidateError::ExceedsHostLimit);
            }
            list.blur = true;
            Ok(())
        }
        _ => Err(ValidateError::UnknownOpcode { opcode }),
    }
}
