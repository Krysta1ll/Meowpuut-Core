use super::*;
use crate::achievements::{place, Progress};
use crate::codec::PetState;
use crate::sync::{decode_pass_code, encode_pass_code, FLAG_PASS_ACTIVE};

fn next_u64(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    *seed
}

fn seeded_v1(mut seed: u64, epoch: u32) -> SyncEnvelope {
    let mut env = SyncEnvelope::default();
    env.flags = if next_u64(&mut seed) & 1 == 0 { 0 } else { FLAG_PASS_ACTIVE };
    env.state.epoch = epoch;
    env.state.snapshot.committed_graphemes = next_u64(&mut seed) % 2_000_000;
    env.state.snapshot.mimimo.pets = next_u64(&mut seed) % 500;
    env.state.snapshot.momo.pets = next_u64(&mut seed) % 500;
    env.progress.places = (next_u64(&mut seed) as u16) & place::ALL;
    env.progress.festivals = (next_u64(&mut seed) % 50) as u32;
    env.progress.lifetime_days = (next_u64(&mut seed) % 500) as u32;
    env.progress.max_day_graphemes = (next_u64(&mut seed) % 20_000) as u32;
    env.progress.peak_days_1500 = (next_u64(&mut seed) % 40) as u32;
    env.progress.snow_peaks_4000 = (next_u64(&mut seed) % 20) as u32;
    env.progress.steps = next_u64(&mut seed) % 200_000;
    env.progress.outings = (next_u64(&mut seed) % 150) as u32;
    env.progress.purrs = (next_u64(&mut seed) % 150) as u32;
    env.progress.rides = (next_u64(&mut seed) % 80) as u32;
    env.progress.caught = (next_u64(&mut seed) % 40) as u32;
    env.progress.found = (next_u64(&mut seed) % 40) as u32;
    env.progress.roof = (next_u64(&mut seed) % 150) as u32;
    env.progress.nose = (next_u64(&mut seed) % 80) as u32;
    env.progress.scroll_shares = (next_u64(&mut seed) % 20) as u32;
    env.refresh_unlocks();
    env
}

fn seeded_v2(mut seed: u64, epoch: u32) -> SyncEnvelopeV2 {
    let mut env = SyncEnvelopeV2::from_v1(seeded_v1(seed, epoch));
    let slots = (next_u64(&mut seed) % 6) as usize;
    for _ in 0..slots {
        let mut tag = [0u8; 8];
        tag[0] = b'r';
        tag[1] = b'0' + (next_u64(&mut seed) % 10) as u8;
        tag[2] = b'a' + (next_u64(&mut seed) % 16) as u8;
        env.upsert_replica(ReplicaSlot {
            tag,
            graphemes: next_u64(&mut seed) % 800_000,
            mimimo_pets: (next_u64(&mut seed) % 300) as u32,
            momo_pets: (next_u64(&mut seed) % 300) as u32,
            falls: (next_u64(&mut seed) % 50) as u32,
            plays: (next_u64(&mut seed) % 100) as u32,
        });
    }
    env.lounge.curios = (next_u64(&mut seed) as u32) & 0x00FF_FFFF;
    env.lounge.furniture = (next_u64(&mut seed) as u16) & 0x0FFF;
    env.lounge.titles = (next_u64(&mut seed) as u16) & 0x03FF;
    env.lounge.dyes = next_u64(&mut seed) & ((1u64 << 36) - 1);
    env.lounge.expeditions = (next_u64(&mut seed) % 300) as u32;
    env.lounge.bank_tier = (next_u64(&mut seed) % 10) as u32;
    env.lounge.postcards[(next_u64(&mut seed) % 192) as usize] = (next_u64(&mut seed) & 0xFF) as u8;
    env
}

#[test]
fn v1_and_v2_crdt_laws_and_mixed_merges_hold_across_100_seeds() {
    for seed in 1u64..=100 {
        // v1 roundtrip & CRDT laws
        let a1 = seeded_v1(seed * 3, 1);
        let b1 = seeded_v1(seed * 3 + 1, 1);
        let c1 = seeded_v1(seed * 3 + 2, 1);
        let raw1 = a1.to_bytes();
        assert_eq!(raw1.len(), SYNC_BYTES);
        assert_eq!(SyncEnvelope::from_bytes(&raw1), Ok(a1.clone()));
        assert_eq!(a1.merge(&b1), b1.merge(&a1));
        assert_eq!(a1.merge(&b1).merge(&c1), a1.merge(&b1.merge(&c1)));
        assert_eq!(a1.merge(&a1), a1);

        // v2 roundtrip, downgrade, decode_any & CRDT laws
        let a2 = seeded_v2(seed * 7, 1);
        let b2 = seeded_v2(seed * 7 + 1, 1);
        let c2 = SyncEnvelopeV2::from_v1(c1);
        let raw2 = a2.to_bytes_v2();
        assert_eq!(raw2.len(), SYNC_V2_BYTES);
        assert_eq!(decode_any(&raw2), Ok(a2.clone()));

        // v1 downgrade roundtrip preserves total_graphemes
        let down = a2.to_bytes_v1();
        assert_eq!(down.len(), SYNC_BYTES);
        let decoded_down = decode_any(&down).unwrap();
        assert_eq!(decoded_down.total_graphemes(), a2.total_graphemes());

        // Commutativity, associativity, idempotence across v2↔v2 and v2↔v1
        assert_eq!(a2.merge(&b2), b2.merge(&a2), "v2 comm seed {seed}");
        assert_eq!(a2.merge(&b2).merge(&c2), a2.merge(&b2.merge(&c2)), "v2 assoc seed {seed}");
        assert_eq!(a2.merge(&a2), a2, "v2 idem seed {seed}");
        assert_eq!(a2.merge(&c2), c2.merge(&a2), "v2<->v1 comm seed {seed}");
    }
}

#[test]
fn gcounter_sums_distinct_replicas_and_caps_at_16() {
    let mut env = SyncEnvelopeV2::default();
    for i in 0..20u8 {
        let mut tag = *b"dev-0000";
        tag[6] = b'0' + (i / 10);
        tag[7] = b'0' + (i % 10);
        env.upsert_replica(ReplicaSlot { tag, graphemes: 10_000, ..Default::default() });
    }
    assert_eq!(env.replica_count, MAX_REPLICAS as u8);
    assert_eq!(env.total_graphemes(), 160_000);
    // Legacy larger than sum wins via max(sum, legacy)
    env.base.state.snapshot.committed_graphemes = 250_000;
    assert_eq!(env.total_graphemes(), 250_000);
}

#[test]
fn corrupt_v1_v2_and_epoch_clear_are_handled() {
    let mut b1 = seeded_v1(42, 1).to_bytes();
    b1[100] ^= 0xFF;
    assert_eq!(decode_any(&b1), Err(SyncError::Checksum));
    let mut b2 = seeded_v2(42, 1).to_bytes_v2();
    b2[3200] ^= 0x01;
    assert_eq!(decode_any(&b2), Err(SyncError::Checksum));
    assert_eq!(decode_any(&[0u8; 10]), Err(SyncError::Length));

    let old = seeded_v2(7, 1);
    let cleared = SyncEnvelopeV2::from_v1(SyncEnvelope {
        state: PetState { epoch: 2, ..PetState::default() },
        ..SyncEnvelope::default()
    });
    let merged = old.merge(&cleared);
    assert_eq!(merged.base.state.epoch, 2);
    assert_eq!(merged.replica_count, 0);
    assert_eq!(merged.base.progress, Progress::default());
}

#[test]
fn pass_code_roundtrip_and_checksum_rejects_typos() {
    let key = [0xA5, 0x19, 0x7E, 0x04, 0xBC, 0x33, 0x91, 0xF0, 0x22, 0x48, 0x6D, 0x8F, 0x11, 0x55, 0xAA, 0xEE];
    let code = encode_pass_code(&key);
    assert_eq!(decode_pass_code(&code), Some(key));
    assert_eq!(decode_pass_code(&code.to_lowercase()), Some(key));
    let mut tampered = code.into_bytes();
    tampered[6] = if tampered[6] == b'0' { b'1' } else { b'0' };
    assert_eq!(decode_pass_code(&String::from_utf8(tampered).unwrap()), None);
}
