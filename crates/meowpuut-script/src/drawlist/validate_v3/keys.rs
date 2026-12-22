//! `MDL1` v3 key ops (`MDL1.md` §3.7), plan C5a: `SHADE_KEYS 0x55`, `KEY_FX 0x56`, `POPOVER_STYLE 0x5B`.

use super::*;

/// One key op after `check_new_op` admitted it; `scope` is the innermost `PUSH` scope (0 when none is open).
pub(super) fn check_key_op(
    opcode: u8,
    payload: &[u8],
    scope: usize,
    list: &mut ListState,
    bad: ValidateError,
) -> Result<(), ValidateError> {
    match opcode {
    OP_SHADE_KEYS => {
        if payload.len() < 8 {
            return Err(bad);
        }
        let n = usize::from(u16_at(payload, 2));
        if !(1..=64).contains(&n) || payload[4..8] != [0; 4] || payload.len() != 8 + 36 * n {
            return Err(bad);
        }
        for i in 0..n {
            let at = 8 + 36 * i;
            let ok = finite(payload, at, 6)
                && f32_at(payload, at + 8) >= 0.0
                && f32_at(payload, at + 12) >= 0.0
                && ShapeKind::from_u8(payload[at + 24]).is_some()
                && payload[at + 25] <= 3
                && u16_at(payload, at + 30) <= 1;
            if !ok {
                return Err(bad);
            }
        }
    }
    OP_KEY_FX => {
        if payload.len() != 24 {
            return Err(bad);
        }
        let (sx, sy, glow) = (f32_at(payload, 4), f32_at(payload, 8), f32_at(payload, 20));
        // `NO_KEY` marks a scope without `ANIM_KEY`; `key_index` 0xFFFF must not match it.
        let key = list.scope_key[scope];
        let ok = key != NO_KEY
            && u16_at(payload, 0) == key
            && payload[2] <= 4
            && payload[3] <= 3
            && (0.85..=1.15).contains(&sx)
            && (0.85..=1.15).contains(&sy)
            && (0.0..=24.0).contains(&glow);
        if !ok {
            return Err(bad);
        }
        if list.scope_key_fx[scope] {
            return Err(ValidateError::ExceedsHostLimit);
        }
        list.scope_key_fx[scope] = true;
    }
    OP_POPOVER_STYLE => {
        if payload.len() != 48 {
            return Err(bad);
        }
        let target = usize::from(payload[0]);
        let ok = target <= 2
            && ShapeKind::from_u8(payload[1]).is_some()
            && payload[2] <= EASING_MAX
            && payload[3] <= 3
            && f32_at(payload, 4).is_finite()
            && f32_at(payload, 4) >= 0.0
            && finite(payload, 28, 2)
            && (0.0..=32.0).contains(&f32_at(payload, 36))
            && (0.0..=400.0).contains(&f32_at(payload, 40))
            && u16_at(payload, 46) == 0;
        if !ok {
            return Err(bad);
        }
        if list.popovers[target] {
            return Err(ValidateError::ExceedsHostLimit);
        }
        list.popovers[target] = true;
    }
        _ => return Err(ValidateError::UnknownOpcode { opcode }),
    }
    Ok(())
}
