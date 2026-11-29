//! `MPSY` v2 read-before-write CRDT sync envelope (fixed 4,096 bytes) with 16-slot G-Counter replicas.
//!
//! Backwards-compatible with v1 (`3,072` bytes): [`decode_any`] reads both v1 and v2, [`SyncEnvelopeV2::merge`]
//! sums replica G-Counters (`max(sum_replicas, legacy_chars)`), and [`SyncEnvelopeV2::to_bytes_v1`] downgrades
//! cleanly to a valid 3,072-byte v1 envelope without breaking v1 peers.
//!
//! ```
//! use meowpuut_pets::sync_v2::{decode_any, ReplicaSlot, SyncEnvelopeV2, SYNC_V2_BYTES};
//!
//! let mut pc = SyncEnvelopeV2::default();
//! pc.upsert_replica(ReplicaSlot { tag: *b"pc-00001", graphemes: 600_000, ..Default::default() });
//! let mut phone = SyncEnvelopeV2::default();
//! phone.upsert_replica(ReplicaSlot { tag: *b"ph-00002", graphemes: 500_000, ..Default::default() });
//! let merged = pc.merge(&phone);
//! assert_eq!(merged.total_graphemes(), 1_100_000);
//! let raw_v2 = merged.to_bytes_v2();
//! assert_eq!(raw_v2.len(), SYNC_V2_BYTES);
//! assert_eq!(decode_any(&raw_v2), Ok(merged.clone()));
//! let raw_v1 = merged.to_bytes_v1();
//! assert_eq!(decode_any(&raw_v1).unwrap().total_graphemes(), 1_100_000);
//! ```

use crate::sync::{fnv1a64, SyncEnvelope, SyncError, SYNC_BYTES};

/// Fixed byte length of a serialized v2 [`SyncEnvelopeV2`].
pub const SYNC_V2_BYTES: usize = 4_096;
/// Maximum per-device replica slots in the G-Counter table (`16 * 32 = 512` bytes).
pub const MAX_REPLICAS: usize = 16;

const VERSION_V2: u16 = 2;
const EXT_LEN: u16 = (SYNC_V2_BYTES - SYNC_BYTES) as u16; // 1024
const REPLICA_OFF: usize = SYNC_BYTES; // 3072
const REPLICA_SIZE: usize = 32;
const GSET_OFF: usize = REPLICA_OFF + MAX_REPLICAS * REPLICA_SIZE; // 3584
const DYES_OFF: usize = GSET_OFF + 16; // 3600
const POSTCARDS_OFF: usize = DYES_OFF + 8; // 3608
const PROG_V2_OFF: usize = POSTCARDS_OFF + 192; // 3800
const V2_CHECKSUM_OFF: usize = SYNC_V2_BYTES - 8; // 4088
const DYE_MASK: u64 = (1u64 << 36) - 1;

/// One device's monotonic G-Counter slot (32 bytes on wire).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ReplicaSlot {
    pub tag: [u8; 8],
    pub graphemes: u64,
    pub mimimo_pets: u32,
    pub momo_pets: u32,
    pub falls: u32,
    pub plays: u32,
}

impl ReplicaSlot {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        let t = self.tag;
        (t[0] | t[1] | t[2] | t[3] | t[4] | t[5] | t[6] | t[7]) == 0
    }

    #[must_use]
    pub fn max_with(&self, other: &Self) -> Self {
        Self {
            tag: self.tag,
            graphemes: self.graphemes.max(other.graphemes),
            mimimo_pets: self.mimimo_pets.max(other.mimimo_pets),
            momo_pets: self.momo_pets.max(other.momo_pets),
            falls: self.falls.max(other.falls),
            plays: self.plays.max(other.plays),
        }
    }
}

/// Monotonic lounge ownership G-Set stored in the v2 extension (never carries wallet balances).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LoungeGSet {
    pub curios: u32,
    pub shiny: u32,
    pub furniture: u16,
    pub titles: u16,
    pub dyes: u64,
    pub postcards: [u8; 192],
    pub expeditions: u32,
    pub bank_tier: u32,
}

impl Default for LoungeGSet {
    fn default() -> Self {
        Self {
            curios: 0,
            shiny: 0,
            furniture: 0,
            titles: 0,
            dyes: 0,
            postcards: [0u8; 192],
            expeditions: 0,
            bank_tier: 0,
        }
    }
}

impl LoungeGSet {
    #[must_use]
    pub fn merge(&self, other: &Self) -> Self {
        let mut postcards = [0u8; 192];
        for i in 0..192 {
            postcards[i] = self.postcards[i] | other.postcards[i];
        }
        Self {
            curios: self.curios | other.curios,
            shiny: self.shiny | other.shiny,
            furniture: self.furniture | other.furniture,
            titles: self.titles | other.titles,
            dyes: (self.dyes | other.dyes) & DYE_MASK,
            postcards,
            expeditions: self.expeditions.max(other.expeditions),
            bank_tier: self.bank_tier.max(other.bank_tier),
        }
    }
}

/// Forward-compatible `MPSY` v2 envelope wrapping v1 base state plus 16-slot G-Counter replicas.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SyncEnvelopeV2 {
    pub base: SyncEnvelope,
    /// Active slots are stored canonically sorted by `tag` in `0..replica_count`.
    pub replicas: [ReplicaSlot; MAX_REPLICAS],
    pub replica_count: u8,
    pub lounge: LoungeGSet,
}

impl SyncEnvelopeV2 {
    /// Wraps a v1 [`SyncEnvelope`] with zero replica slots.
    #[must_use]
    pub fn from_v1(base: SyncEnvelope) -> Self {
        Self { base, replicas: [ReplicaSlot::default(); MAX_REPLICAS], replica_count: 0, lounge: LoungeGSet::default() }
    }

    /// Returns `max(sum_replicas, legacy_chars)` so v1 and v2 peers compose monotonically without double-counting.
    #[must_use]
    pub fn total_graphemes(&self) -> u64 {
        let mut sum = 0u64;
        for slot in self.active_replicas() {
            sum = sum.saturating_add(slot.graphemes);
        }
        sum.max(self.base.state.snapshot.committed_graphemes)
    }

    /// Slice of active canonical replica slots.
    #[must_use]
    pub fn active_replicas(&self) -> &[ReplicaSlot] {
        let n = usize::from(self.replica_count).min(MAX_REPLICAS);
        &self.replicas[..n]
    }

    /// Inserts or componentwise-maximizes one replica slot, keeping canonical tag order and syncing total graphemes.
    pub fn upsert_replica(&mut self, slot: ReplicaSlot) {
        if slot.is_empty() {
            return;
        }
        let mut merged = [ReplicaSlot::default(); MAX_REPLICAS];
        let mut count = 0usize;
        let cur = self.active_replicas();
        let mut inserted = false;
        for &existing in cur {
            if !inserted && slot.tag < existing.tag {
                if count < MAX_REPLICAS {
                    merged[count] = slot;
                    count += 1;
                }
                inserted = true;
            }
            if existing.tag == slot.tag {
                if count < MAX_REPLICAS {
                    merged[count] = existing.max_with(&slot);
                    count += 1;
                }
                inserted = true;
            } else if count < MAX_REPLICAS {
                merged[count] = existing;
                count += 1;
            }
        }
        if !inserted && count < MAX_REPLICAS {
            merged[count] = slot;
            count += 1;
        }
        self.replicas = merged;
        self.replica_count = count as u8;
        self.base.state.snapshot.committed_graphemes = self.total_graphemes();
        self.base.refresh_unlocks();
    }

    /// Commutative, associative, idempotent CRDT merge for v1↔v2 and v2↔v2 envelopes.
    #[must_use]
    pub fn merge(&self, other: &Self) -> Self {
        let mut base = self.base.merge(&other.base);
        let (replicas, replica_count, lounge) = if self.base.state.epoch > other.base.state.epoch {
            (self.replicas, self.replica_count, self.lounge)
        } else if other.base.state.epoch > self.base.state.epoch {
            (other.replicas, other.replica_count, other.lounge)
        } else {
            let (r, c) = merge_replicas(self.active_replicas(), other.active_replicas());
            (r, c, self.lounge.merge(&other.lounge))
        };
        let mut sum = 0u64;
        for slot in &replicas[..usize::from(replica_count).min(MAX_REPLICAS)] {
            sum = sum.saturating_add(slot.graphemes);
        }
        base.state.snapshot.committed_graphemes = base.state.snapshot.committed_graphemes.max(sum);
        base.refresh_unlocks();
        Self { base, replicas, replica_count, lounge }
    }

    /// Downgrades to a valid 3,072-byte v1 envelope carrying `total_graphemes()` for v1 peers.
    #[must_use]
    pub fn to_bytes_v1(&self) -> [u8; SYNC_BYTES] {
        let mut down = self.base.clone();
        down.state.snapshot.committed_graphemes = self.total_graphemes();
        down.refresh_unlocks();
        down.to_bytes()
    }

    /// Encodes into the fixed 4,096-byte `MPSY` v2 binary format with both section and whole-file FNV-1a checksums.
    #[must_use]
    pub fn to_bytes_v2(&self) -> [u8; SYNC_V2_BYTES] {
        let mut buf = [0u8; SYNC_V2_BYTES];
        let count = usize::from(self.replica_count).min(MAX_REPLICAS);
        let mut reserved = [0u8; 36];
        reserved[0..2].copy_from_slice(&EXT_LEN.to_le_bytes());
        reserved[2] = count as u8;
        let mut base = self.base.clone();
        base.state.snapshot.committed_graphemes = self.total_graphemes();
        base.encode_v1_section(VERSION_V2, reserved, &mut buf[..SYNC_BYTES]);

        for (i, slot) in self.replicas[..count].iter().enumerate() {
            let off = REPLICA_OFF + i * REPLICA_SIZE;
            buf[off..off + 8].copy_from_slice(&slot.tag);
            buf[off + 8..off + 16].copy_from_slice(&slot.graphemes.to_le_bytes());
            buf[off + 16..off + 20].copy_from_slice(&slot.mimimo_pets.to_le_bytes());
            buf[off + 20..off + 24].copy_from_slice(&slot.momo_pets.to_le_bytes());
            buf[off + 24..off + 28].copy_from_slice(&slot.falls.to_le_bytes());
            buf[off + 28..off + 32].copy_from_slice(&slot.plays.to_le_bytes());
        }
        buf[GSET_OFF..GSET_OFF + 4].copy_from_slice(&self.lounge.curios.to_le_bytes());
        buf[GSET_OFF + 4..GSET_OFF + 8].copy_from_slice(&self.lounge.shiny.to_le_bytes());
        buf[GSET_OFF + 8..GSET_OFF + 10].copy_from_slice(&self.lounge.furniture.to_le_bytes());
        buf[GSET_OFF + 10..GSET_OFF + 12].copy_from_slice(&self.lounge.titles.to_le_bytes());
        buf[DYES_OFF..DYES_OFF + 8].copy_from_slice(&(self.lounge.dyes & DYE_MASK).to_le_bytes());
        buf[POSTCARDS_OFF..POSTCARDS_OFF + 192].copy_from_slice(&self.lounge.postcards);
        buf[PROG_V2_OFF..PROG_V2_OFF + 4].copy_from_slice(&self.lounge.expeditions.to_le_bytes());
        buf[PROG_V2_OFF + 4..PROG_V2_OFF + 8].copy_from_slice(&self.lounge.bank_tier.to_le_bytes());

        let whole = fnv1a64(&buf[..V2_CHECKSUM_OFF]);
        buf[V2_CHECKSUM_OFF..SYNC_V2_BYTES].copy_from_slice(&whole.to_le_bytes());
        buf
    }

    /// Decodes a 4,096-byte `MPSY` v2 binary envelope.
    pub fn from_bytes_v2(bytes: &[u8]) -> Result<Self, SyncError> {
        if bytes.len() != SYNC_V2_BYTES {
            return Err(SyncError::Length);
        }
        let whole = u64::from_le_bytes(bytes[V2_CHECKSUM_OFF..SYNC_V2_BYTES].try_into().unwrap_or([0; 8]));
        if fnv1a64(&bytes[..V2_CHECKSUM_OFF]) != whole {
            return Err(SyncError::Checksum);
        }
        let base = SyncEnvelope::decode_v1_section(&bytes[..SYNC_BYTES], VERSION_V2)?;
        let raw_count = usize::from(bytes[3030]).min(MAX_REPLICAS);
        let mut env = Self::from_v1(base);
        for i in 0..raw_count {
            let off = REPLICA_OFF + i * REPLICA_SIZE;
            let mut tag = [0u8; 8];
            tag.copy_from_slice(&bytes[off..off + 8]);
            let slot = ReplicaSlot {
                tag,
                graphemes: u64::from_le_bytes(bytes[off + 8..off + 16].try_into().unwrap_or([0; 8])),
                mimimo_pets: u32::from_le_bytes(bytes[off + 16..off + 20].try_into().unwrap_or([0; 4])),
                momo_pets: u32::from_le_bytes(bytes[off + 20..off + 24].try_into().unwrap_or([0; 4])),
                falls: u32::from_le_bytes(bytes[off + 24..off + 28].try_into().unwrap_or([0; 4])),
                plays: u32::from_le_bytes(bytes[off + 28..off + 32].try_into().unwrap_or([0; 4])),
            };
            env.upsert_replica(slot);
        }
        let mut postcards = [0u8; 192];
        postcards.copy_from_slice(&bytes[POSTCARDS_OFF..POSTCARDS_OFF + 192]);
        env.lounge = LoungeGSet {
            curios: u32::from_le_bytes(bytes[GSET_OFF..GSET_OFF + 4].try_into().unwrap_or([0; 4])),
            shiny: u32::from_le_bytes(bytes[GSET_OFF + 4..GSET_OFF + 8].try_into().unwrap_or([0; 4])),
            furniture: u16::from_le_bytes(bytes[GSET_OFF + 8..GSET_OFF + 10].try_into().unwrap_or([0; 2])),
            titles: u16::from_le_bytes(bytes[GSET_OFF + 10..GSET_OFF + 12].try_into().unwrap_or([0; 2])),
            dyes: u64::from_le_bytes(bytes[DYES_OFF..DYES_OFF + 8].try_into().unwrap_or([0; 8])) & DYE_MASK,
            postcards,
            expeditions: u32::from_le_bytes(bytes[PROG_V2_OFF..PROG_V2_OFF + 4].try_into().unwrap_or([0; 4])),
            bank_tier: u32::from_le_bytes(bytes[PROG_V2_OFF + 4..PROG_V2_OFF + 8].try_into().unwrap_or([0; 4])),
        };
        Ok(env)
    }
}

/// Decodes either a 3,072-byte `MPSY` v1 or a 4,096-byte `MPSY` v2 envelope.
pub fn decode_any(bytes: &[u8]) -> Result<SyncEnvelopeV2, SyncError> {
    match bytes.len() {
        SYNC_BYTES => SyncEnvelope::from_bytes(bytes).map(SyncEnvelopeV2::from_v1),
        SYNC_V2_BYTES => SyncEnvelopeV2::from_bytes_v2(bytes),
        _ => Err(SyncError::Length),
    }
}

fn merge_replicas(a: &[ReplicaSlot], b: &[ReplicaSlot]) -> ([ReplicaSlot; MAX_REPLICAS], u8) {
    let mut out = [ReplicaSlot::default(); MAX_REPLICAS];
    let (mut i, mut j, mut n) = (0usize, 0usize, 0usize);
    while n < MAX_REPLICAS && (i < a.len() || j < b.len()) {
        if i < a.len() && a[i].is_empty() {
            i += 1;
            continue;
        }
        if j < b.len() && b[j].is_empty() {
            j += 1;
            continue;
        }
        match (a.get(i), b.get(j)) {
            (Some(sa), Some(sb)) if sa.tag == sb.tag => {
                out[n] = sa.max_with(sb);
                i += 1;
                j += 1;
                n += 1;
            }
            (Some(sa), Some(sb)) if sa.tag < sb.tag => {
                out[n] = *sa;
                i += 1;
                n += 1;
            }
            (Some(_), Some(sb)) => {
                out[n] = *sb;
                j += 1;
                n += 1;
            }
            (Some(sa), None) => {
                out[n] = *sa;
                i += 1;
                n += 1;
            }
            (None, Some(sb)) => {
                out[n] = *sb;
                j += 1;
                n += 1;
            }
            (None, None) => break,
        }
    }
    (out, n as u8)
}

#[cfg(test)]
#[path = "sync_v2_tests.rs"]
mod tests;
