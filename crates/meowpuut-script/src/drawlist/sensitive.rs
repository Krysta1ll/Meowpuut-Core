//! The one rule of a sensitive field (`MKDBuildInput.flags` bit4, `MDL1.md` §13.2): **nothing in the finished list
//! follows a hit, a key or when one was pressed, whoever wrote the op.** The builder runs [`strip_hit_following`] over
//! the whole list it built (its own ops, the author's `view` sub-lists, layers, key views, rigs), so no emitter has to
//! remember it and a new hit-following op is covered by adding it here, in this one function.
//!
//! Every rewrite is in place and keeps the op's size and its place (the rest pose is drawn, nothing is deleted), so
//! clip and push balance, op counts and the damage regions stay as they were; the regions' content hashes are
//! recomputed, since a host caches a region by it and must never reuse the unrewritten one.
//!
//! | op | what follows a hit | rewritten to |
//! | --- | --- | --- |
//! | `ANIM_KEY` | particle bits, spring, ripple, tilt | particle bits 0, stiffness 0, ripple 0, tilt 0 (the press highlight stays) |
//! | `ANIM_TELEMETRY` | the key-light ring, the key particles | `key_light` 0, particle kind and density 0 |
//! | `ANIM_ENTRY` | the balloon rising at the key | `from` = 0 (at rest) |
//! | `ANIM_AMBIENT` | `aim` (12), `near` (14), `dial` (13) on `lastHit`, any kind on `bind` `lastHit` (7) | aim: amplitude 0; dial / near: `hi = lo`; others on `lastHit`: `bind` 0, `react` 0, amplitude 0 (what no hit draws); a dial on a typing signal is left (it shows no position) |
//! | `EMITTER` | a hit point or key centre origin, a key event trigger, kernel 16 (it is handed the hit) | palette alpha 0 (it draws nothing; it keeps its budget) |
//! | `TIMELINE` | `origin` 1, 2 and 3 (the newest hit) | `origin` 0 |
//! | `POSE` | keys moved by the key beside them, a layer at the finger, a lifted layer, the end a layer comes up at, the words chosen | no push and no swell; the finger's layer hidden; the lifted one at rest; no turn; none shown |
//! | `RIG` | rules on a key, a pick, a deletion | those rules never act |
//! | `REACT` | its rows fire on key events | every row a cat pose on a mode change (`when 8`, `do 2`, pose 0); the builder writes none |

use super::*;

const FNV_OFFSET: u32 = 0x811C_9DC5;
const FNV_PRIME: u32 = 16_777_619;

/// Why a list cannot be made safe: it is not a list this function can walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensitiveError {
    /// An op header runs past the list or has a size that is not a multiple of 4.
    Malformed,
}

fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn put_f32(b: &mut [u8], at: usize, v: f32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// Rewrites every hit-following op of `list` to its rest pose, in place (see the module table).
pub fn strip_hit_following(list: &mut [u8]) -> Result<(), SensitiveError> {
    let mut at = HEADER_LEN;
    // The start of the span the next `LAYER_REGION` hashes: just past the previous marker (or the header).
    let mut span_start = HEADER_LEN;
    while at < list.len() {
        if at + 4 > list.len() {
            return Err(SensitiveError::Malformed);
        }
        let size = usize::from(u16::from_le_bytes([list[at + 2], list[at + 3]]));
        if size < 4 || size % 4 != 0 || at + size > list.len() {
            return Err(SensitiveError::Malformed);
        }
        let p = at + 4;
        match list[at] {
            OP_ANIM_KEY if size >= 4 + 68 => {
                list[at + 1] &= !0x1F;
                for off in [40, 48, 52] {
                    put_f32(list, p + off, 0.0);
                }
            }
            OP_ANIM_TELEMETRY if size >= 4 + 24 => {
                list[p] = 0;
                list[p + 3] = 0;
                put_f32(list, p + 20, 0.0);
            }
            OP_ANIM_ENTRY if size >= 4 + 32 => {
                put_f32(list, p + 8, 0.0);
                put_f32(list, p + 12, 0.0);
            }
            OP_ANIM_AMBIENT if size >= 4 + 28 => {
                let (kind, bind) = (list[p], list[p + 1]);
                match kind {
                    12 => put_f32(list, p + 16, 0.0),
                    // a dial on a typing signal (speed, count) shows no position; only `lastHit` is a hit
                    14 | 13 if kind == 14 || bind == 7 => {
                        let lo = f32_at(list, p + 12);
                        put_f32(list, p + 16, lo);
                    }
                    _ if bind == 7 => {
                        list[p + 1] = 0;
                        put_f32(list, p + 16, 0.0);
                        put_f32(list, p + 24, 0.0);
                    }
                    _ => {}
                }
            }
            OP_EMITTER if size >= 4 + 44 => {
                let (kernel, trigger, origin) = (list[p], list[p + 1], list[p + 42]);
                if kernel == 16 || origin <= 1 || (2..=7).contains(&trigger) {
                    for colour in 0..4 {
                        // `0xRRGGBBAA` little-endian: the alpha is the first byte
                        list[p + 24 + 4 * colour] = 0;
                    }
                }
            }
            OP_TIMELINE if size >= 4 + 12 && matches!(list[p + 3], 1..=3) => list[p + 3] = 0,
            OP_REACT if size >= 4 + 4 => {
                // key events fire its rows: each becomes a cat pose on a mode change (nothing a hit moves)
                let rows = usize::from(list[p]).min((size - 8) / 4);
                for r in 0..rows {
                    list[p + 4 + 4 * r..p + 8 + 4 * r].copy_from_slice(&[8, 0, 2, 0]);
                }
            }
            OP_POSE | OP_RIG => pose::hide_hits(list[at], list[at + 1], &mut list[p..at + size]),
            OP_FIELD => field::hide_hits(&mut list[p..at + size]),
            OP_LAYER_REGION if size >= 4 + 24 => {
                let hash = list[span_start..at].iter().fold(FNV_OFFSET, |h, &b| (h ^ u32::from(b)).wrapping_mul(FNV_PRIME));
                list[p + 20..p + 24].copy_from_slice(&hash.to_le_bytes());
                span_start = at + size;
            }
            _ => {}
        }
        at += size;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc() -> Encoder {
        Encoder::new(402.0, 297.0, BudgetCfg::KEYBOARD_THEME)
    }

    fn ops(list: &[u8], opcode: u8) -> Vec<Vec<u8>> {
        let mut at = HEADER_LEN;
        let mut out = Vec::new();
        while at < list.len() {
            let size = usize::from(u16::from_le_bytes([list[at + 2], list[at + 3]]));
            if list[at] == opcode {
                out.push(list[at + 4..at + size].to_vec());
            }
            at += size;
        }
        out
    }

    /// A list with one of every op that follows a hit, each as an author or a package could have written it.
    fn hostile() -> Vec<u8> {
        let mut e = enc();
        for (kind, bind) in [(12u8, 7u8), (13, 7), (14, 0), (13, 2), (7, 7), (10, 7), (1, 0)] {
            assert!(e.push());
            assert!(e.anim_ambient(kind, bind, [100.0, 50.0, 0.2, 0.8, 0.0, 1.0]), "{kind}/{bind}");
            assert!(e.rect(1.0, 1.0, 4.0, 4.0, 0xFF00_00FF, FillOpts::default()));
            assert!(e.pop());
        }
        for origin in [0u8, 1, 2, 3] {
            assert!(e.push());
            let keys: [(f32, u32, u8); 2] = [(0.0, 0f32.to_bits(), 0), (300.0, 5f32.to_bits(), 0)];
            assert!(e.timeline_at(origin, 2, 300.0, &[(0, &keys)]));
            assert!(e.rect(1.0, 1.0, 4.0, 4.0, 0xFF00_00FF, FillOpts::default()));
            assert!(e.pop());
        }
        let palette = [0xFFAA_00FFu32; 4];
        for (kernel, trigger, origin) in [(1u8, 2u8, 1u8), (1, 3, 2), (1, 0, 2)] {
            assert!(e.emitter([kernel, trigger, origin], ParticleShape::Circle, BlendMode::SrcOver, 4, 0, [800.0, 4.0, 40.0, 1.0], palette, u16::MAX, 0));
        }
        assert!(e.shader_def(3, 16, 255, 0, 1.0, 1.0, 1.0, "fn pos(seed: float, age: float, hit: vec2) -> vec2 { return hit; }"));
        assert!(e.emitter([16, 0, 2], ParticleShape::Circle, BlendMode::SrcOver, 4, 3, [800.0, 4.0, 40.0, 1.0], palette, u16::MAX, 0));
        assert!(e.push());
        assert!(e.anim_key(0x00, 3, 0, 0, [50.0, 40.0, 34.0, 44.0, 0.1, 0.1], [90.0, 0.95, 2.0, 300.0, 0.4, 1.0, 0.5], [1, 2, 3]));
        assert!(e.anim_entry(3, 60.0, (0.0, 2.5), [0.0, 0.0, 10.0, 10.0]));
        assert!(e.pop());
        assert!(e.anim_telemetry([1, 1, 0, 0], [1, 2], [1.0, 300.0, 0.0]));
        assert!(e.layer_region(2, true, 3, [0.0, 0.0, 10.0, 10.0], 0x1234_5678));
        e.finish()
    }

    #[test]
    fn nothing_that_follows_a_hit_is_left() {
        let mut list = hostile();
        strip_hit_following(&mut list).expect("walks");
        assert_eq!(validate(&list, 1 << 20, u16::MAX).map(|_| ()), Ok(()), "still a valid list");
        let f = |p: &[u8], at: usize| f32::from_le_bytes(p[at..at + 4].try_into().unwrap());
        let a = ops(&list, OP_ANIM_AMBIENT);
        assert_eq!(f(&a[0], 16), 0.0, "aim: no swing");
        assert_eq!(f(&a[1], 16), f(&a[1], 12), "dial on lastHit: hi = lo");
        assert_eq!(f(&a[2], 16), f(&a[2], 12), "near (always on the hit): hi = lo");
        assert_eq!(f(&a[3], 16), 0.8, "a dial on a typing signal shows no position: left as it is");
        assert_eq!((a[4][1], f(&a[4], 24)), (0, 0.0), "scroll on lastHit: unbound");
        assert_eq!((a[5][1], f(&a[5], 16)), (0, 0.0), "level on lastHit: what no hit draws");
        assert_eq!((a[6][1], f(&a[6], 16)), (0, 0.8), "an ambient that reads no hit is as it was");
        assert!(ops(&list, OP_TIMELINE).iter().all(|t| t[3] == 0), "no timeline origin on a hit");
        for e in ops(&list, OP_EMITTER) {
            let (kernel, trigger, origin) = (e[0], e[1], e[42]);
            let alpha: Vec<u8> = (0..4).map(|c| e[24 + 4 * c]).collect();
            let follows = kernel == 16 || origin <= 1 || (2..=7).contains(&trigger);
            assert_eq!(alpha.iter().all(|&a| a == 0), follows, "emitter {kernel}/{trigger}/{origin}");
        }
        let key = &ops(&list, OP_ANIM_KEY)[0];
        assert_eq!((f(key, 40), f(key, 48), f(key, 52)), (0.0, 0.0, 0.0));
        let mut at = HEADER_LEN;
        let mut flags = None;
        while at < list.len() {
            if list[at] == OP_ANIM_KEY {
                flags = Some(list[at + 1]);
            }
            at += usize::from(u16::from_le_bytes([list[at + 2], list[at + 3]]));
        }
        assert_eq!(flags, Some(0));
        let t = &ops(&list, OP_ANIM_TELEMETRY)[0];
        assert_eq!(t[0], 0, "no key-light ring");
        let entry = &ops(&list, OP_ANIM_ENTRY)[0];
        assert_eq!((f(entry, 8), f(entry, 12)), (0.0, 0.0));
    }

    /// A version-2 list has press particles in `ANIM_KEY`'s flags and `ANIM_TELEMETRY`'s particle fields.
    #[test]
    fn version_two_press_particles_go_too() {
        let mut e = enc();
        assert!(e.push());
        assert!(e.anim_key(0x09, 3, 0, 0, [50.0, 40.0, 34.0, 44.0, 0.1, 0.1], [90.0, 0.95, 2.0, 300.0, 0.4, 1.0, 0.5], [1, 2, 3]));
        assert!(e.pop());
        assert!(e.anim_telemetry([1, 1, 0, 2], [1, 2], [1.0, 300.0, 1.0]));
        let mut list = e.finish();
        assert_eq!(u16::from_le_bytes([list[4], list[5]]), 1);
        let particles = |l: &[u8]| {
            let mut at = HEADER_LEN;
            let mut out = Vec::new();
            while at < l.len() {
                let size = usize::from(u16::from_le_bytes([l[at + 2], l[at + 3]]));
                match l[at] {
                    OP_ANIM_KEY => out.push(u32::from(l[at + 1])),
                    OP_ANIM_TELEMETRY => out.push(u32::from(l[at + 4 + 3]) + f32_at(l, at + 4 + 20).to_bits()),
                    _ => {}
                }
                at += size;
            }
            out
        };
        assert!(particles(&list).iter().all(|&p| p != 0));
        strip_hit_following(&mut list).expect("walks");
        assert_eq!(particles(&list), [0, 0]);
        assert!(validate(&list, 1 << 20, u16::MAX).is_ok());
    }

    /// A host caches a region by its hash: the rewritten region must not keep the unrewritten one's.
    #[test]
    fn the_region_hash_follows_the_rewrite() {
        let mut list = hostile();
        let before = ops(&list, OP_LAYER_REGION)[0].clone();
        strip_hit_following(&mut list).expect("walks");
        let after = ops(&list, OP_LAYER_REGION)[0].clone();
        assert_ne!(before[20..24], after[20..24]);
        let start = HEADER_LEN;
        let end = list.len() - 4 - 24;
        let want = list[start..end].iter().fold(FNV_OFFSET, |h, &b| (h ^ u32::from(b)).wrapping_mul(FNV_PRIME));
        assert_eq!(u32::from_le_bytes(after[20..24].try_into().unwrap()), want);
        // the rewrite is idempotent
        let once = list.clone();
        strip_hit_following(&mut list).expect("walks");
        assert_eq!(list, once);
    }

    #[test]
    fn a_list_that_does_not_walk_is_refused() {
        let mut list = enc().finish();
        list.extend_from_slice(&[OP_PUSH, 0, 6, 0, 0, 0]);
        assert_eq!(strip_hit_following(&mut list), Err(SensitiveError::Malformed));
    }
}
