//! Cross-platform, zero-PII CRDT sync envelope (`MPSY` v1, fixed 3,072 bytes) for syncing
//! pet progress and achievements across Steam (Windows/macOS), iOS, and Android.
//!
//! For the forward-compatible 4,096-byte G-Counter extension (`MPSY` v2), see [`crate::sync_v2`].
//!
//! ```
//! use meowpuut_pets::sync::{decode_any, SyncEnvelope, SYNC_BYTES};
//! let mut env = SyncEnvelope::default();
//! env.state.snapshot.committed_graphemes = 12_345;
//! let raw = env.to_bytes();
//! assert_eq!(raw.len(), SYNC_BYTES);
//! assert_eq!(decode_any(&raw).unwrap().total_graphemes(), 12_345);
//! ```

use std::collections::BTreeSet;

use crate::achievements::{evaluate, place, Progress, TABLE};
use crate::codec::{CodecError, PetState, STATE_BYTES};

pub use crate::sync_v2::{
    decode_any, LoungeGSet, ReplicaSlot, SyncEnvelopeV2, MAX_REPLICAS, SYNC_V2_BYTES,
};

/// Fixed byte length of a serialized v1 [`SyncEnvelope`].
pub const SYNC_BYTES: usize = 3_072;
/// Maximum achievements representable in the 128-bit unlocked bitset.
pub const MAX_UNLOCK_BITS: usize = 128;

pub(crate) const MAGIC: [u8; 4] = *b"MPSY";
pub(crate) const VERSION: u16 = 1;
pub(crate) const STATE_OFF: usize = 16;
pub(crate) const PROG_OFF: usize = STATE_OFF + STATE_BYTES; // 2900
pub(crate) const RESERVED_OFF: usize = PROG_OFF + 128; // 3028
pub(crate) const CHECKSUM_OFF: usize = SYNC_BYTES - 8; // 3064

/// Flag bit 0: envelope carries an active cross-platform single-purchase pass marker.
pub const FLAG_PASS_ACTIVE: u16 = 1 << 0;

/// Portable, CRDT-mergeable snapshot of pet state and achievement progress across all platforms.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SyncEnvelope {
    pub flags: u16,
    /// First 8 bytes of the anonymous sync-group hash (zero when unset).
    pub group_prefix: [u8; 8],
    pub state: PetState,
    pub progress: Progress,
    /// Bit `i` is set when `TABLE[i]` has been unlocked on any synced device.
    pub unlocked_bits: [u8; 16],
}

/// Errors decoding a [`SyncEnvelope`] or [`SyncEnvelopeV2`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SyncError {
    Length,
    Magic,
    Version(u16),
    Checksum,
    State(CodecError),
}

impl SyncEnvelope {
    /// Sets the unlocked bit for an achievement API name if present in [`TABLE`].
    pub fn mark_unlocked(&mut self, api: &str) {
        if let Some(idx) = TABLE.iter().position(|d| d.api == api) {
            self.set_bit(idx);
        }
    }

    /// Sets bit `idx` in `unlocked_bits` (ignores out-of-range indices).
    pub fn set_bit(&mut self, idx: usize) {
        if idx < MAX_UNLOCK_BITS {
            self.unlocked_bits[idx / 8] |= 1u8 << (idx % 8);
        }
    }

    /// Returns whether bit `idx` is set in `unlocked_bits`.
    #[must_use]
    pub const fn has_bit(&self, idx: usize) -> bool {
        if idx >= MAX_UNLOCK_BITS {
            return false;
        }
        (self.unlocked_bits[idx / 8] & (1u8 << (idx % 8))) != 0
    }

    /// Lists all unlocked achievement API names represented by `unlocked_bits` in table order.
    #[must_use]
    pub fn unlocked_apis(&self) -> Vec<&'static str> {
        TABLE
            .iter()
            .enumerate()
            .filter(|(i, _)| self.has_bit(*i))
            .map(|(_, d)| d.api)
            .collect()
    }

    /// Evaluates [`TABLE`] against `self.state` + `self.progress` and flips all newly met bits.
    pub fn refresh_unlocks(&mut self) {
        let already: BTreeSet<&str> = self.unlocked_apis().into_iter().collect();
        for u in evaluate(&self.state, &self.progress, &already) {
            self.mark_unlocked(u.api);
        }
    }

    /// Commutative, associative, idempotent CRDT merge of two v1 device envelopes.
    ///
    /// ```
    /// use meowpuut_pets::sync::SyncEnvelope;
    /// let mut pc = SyncEnvelope::default();
    /// pc.state.snapshot.committed_graphemes = 600_000;
    /// pc.progress.places = 0b0000_0011_1111;
    /// let mut mobile = SyncEnvelope::default();
    /// mobile.state.snapshot.committed_graphemes = 500_000;
    /// mobile.progress.places = 0b1111_1100_0000;
    /// let merged = pc.merge(&mobile);
    /// assert_eq!(merged, mobile.merge(&pc));
    /// assert_eq!(merged.progress.places, 0x0FFF);
    /// ```
    #[must_use]
    pub fn merge(&self, other: &Self) -> Self {
        let mut state = self.state.clone();
        state.merge(&other.state);
        let flags = self.flags | other.flags;
        let group_prefix = self.group_prefix.max(other.group_prefix);
        let (progress, unlocked_bits) = if self.state.epoch > other.state.epoch {
            (self.progress, self.unlocked_bits)
        } else if other.state.epoch > self.state.epoch {
            (other.progress, other.unlocked_bits)
        } else {
            let mut bits = [0u8; 16];
            for (dst, (a, b)) in bits.iter_mut().zip(self.unlocked_bits.iter().zip(other.unlocked_bits.iter())) {
                *dst = a | b;
            }
            (merge_progress(&self.progress, &other.progress), bits)
        };
        let mut out = Self { flags, group_prefix, state, progress, unlocked_bits };
        out.refresh_unlocks();
        out
    }

    pub(crate) fn encode_v1_section(&self, version: u16, reserved: [u8; 36], buf: &mut [u8]) {
        buf[0..4].copy_from_slice(&MAGIC);
        buf[4..6].copy_from_slice(&version.to_le_bytes());
        buf[6..8].copy_from_slice(&self.flags.to_le_bytes());
        buf[8..16].copy_from_slice(&self.group_prefix);
        let state_bytes = self.state.to_bytes();
        buf[STATE_OFF..STATE_OFF + STATE_BYTES].copy_from_slice(&state_bytes);

        let mut p = PROG_OFF;
        let mut put_u32 = |v: u32| {
            buf[p..p + 4].copy_from_slice(&v.to_le_bytes());
            p += 4;
        };
        put_u32(self.state.epoch);
        put_u32(self.progress.lifetime_days);
        put_u32(self.progress.max_day_graphemes);
        put_u32(self.progress.peak_days_1500);
        put_u32(self.progress.snow_peaks_4000);
        put_u32(u32::from(self.progress.places & place::ALL));
        put_u32(self.progress.festivals);
        put_u32(self.progress.scroll_shares);
        put_u32(self.progress.outings);
        put_u32(self.progress.purrs);
        put_u32(self.progress.rides);
        put_u32(self.progress.caught);
        put_u32(self.progress.found);
        put_u32(self.progress.roof);
        put_u32(self.progress.nose);
        put_u32(self.progress.moved);
        put_u32(self.progress.cuddles);
        put_u32(self.progress.outfits);
        buf[p..p + 8].copy_from_slice(&self.progress.steps.to_le_bytes());
        p += 8;
        buf[p..p + 16].copy_from_slice(&self.unlocked_bits);
        buf[RESERVED_OFF..CHECKSUM_OFF].copy_from_slice(&reserved);
        let sum = fnv1a64(&buf[..CHECKSUM_OFF]);
        buf[CHECKSUM_OFF..SYNC_BYTES].copy_from_slice(&sum.to_le_bytes());
    }

    pub(crate) fn decode_v1_section(bytes: &[u8], expected_ver: u16) -> Result<Self, SyncError> {
        if bytes.len() < SYNC_BYTES {
            return Err(SyncError::Length);
        }
        if bytes[0..4] != MAGIC {
            return Err(SyncError::Magic);
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != expected_ver {
            return Err(SyncError::Version(version));
        }
        let expected = u64::from_le_bytes(bytes[CHECKSUM_OFF..SYNC_BYTES].try_into().unwrap_or([0; 8]));
        if fnv1a64(&bytes[..CHECKSUM_OFF]) != expected {
            return Err(SyncError::Checksum);
        }
        let flags = u16::from_le_bytes([bytes[6], bytes[7]]);
        let mut group_prefix = [0u8; 8];
        group_prefix.copy_from_slice(&bytes[8..16]);
        let state = PetState::from_bytes(&bytes[STATE_OFF..STATE_OFF + STATE_BYTES]).map_err(SyncError::State)?;

        let mut p = PROG_OFF;
        let mut get_u32 = || {
            let v = u32::from_le_bytes([bytes[p], bytes[p + 1], bytes[p + 2], bytes[p + 3]]);
            p += 4;
            v
        };
        let _epoch = get_u32();
        let lifetime_days = get_u32();
        let max_day_graphemes = get_u32();
        let peak_days_1500 = get_u32();
        let snow_peaks_4000 = get_u32();
        let places = (get_u32() as u16) & place::ALL;
        let festivals = get_u32();
        let scroll_shares = get_u32();
        let outings = get_u32();
        let purrs = get_u32();
        let rides = get_u32();
        let caught = get_u32();
        let found = get_u32();
        let roof = get_u32();
        let nose = get_u32();
        let moved = get_u32();
        let cuddles = get_u32();
        let outfits = get_u32();
        let steps = u64::from_le_bytes(bytes[p..p + 8].try_into().unwrap_or([0; 8]));
        p += 8;
        let mut unlocked_bits = [0u8; 16];
        unlocked_bits.copy_from_slice(&bytes[p..p + 16]);

        let progress = Progress {
            places,
            festivals,
            lifetime_days,
            max_day_graphemes,
            peak_days_1500,
            snow_peaks_4000,
            meow_chars: 0,
            outings,
            purrs,
            rides,
            caught,
            found,
            roof,
            steps,
            nose,
            moved,
            cuddles,
            outfits,
            scroll_shares,
        };
        Ok(Self { flags, group_prefix, state, progress, unlocked_bits })
    }

    /// Encodes into the fixed 3,072-byte v1 binary format with trailing FNV-1a checksum.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; SYNC_BYTES] {
        let mut buf = [0u8; SYNC_BYTES];
        self.encode_v1_section(VERSION, [0u8; 36], &mut buf);
        buf
    }

    /// Decodes a 3,072-byte v1 binary envelope, checking magic, version, checksum, and embedded state.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SyncError> {
        if bytes.len() != SYNC_BYTES {
            return Err(SyncError::Length);
        }
        Self::decode_v1_section(bytes, VERSION)
    }
}

pub(crate) fn merge_progress(a: &Progress, b: &Progress) -> Progress {
    Progress {
        places: (a.places | b.places) & place::ALL,
        festivals: a.festivals.max(b.festivals),
        lifetime_days: a.lifetime_days.max(b.lifetime_days),
        max_day_graphemes: a.max_day_graphemes.max(b.max_day_graphemes),
        peak_days_1500: a.peak_days_1500.max(b.peak_days_1500),
        snow_peaks_4000: a.snow_peaks_4000.max(b.snow_peaks_4000),
        meow_chars: a.meow_chars.max(b.meow_chars),
        outings: a.outings.max(b.outings),
        purrs: a.purrs.max(b.purrs),
        rides: a.rides.max(b.rides),
        caught: a.caught.max(b.caught),
        found: a.found.max(b.found),
        roof: a.roof.max(b.roof),
        steps: a.steps.max(b.steps),
        nose: a.nose.max(b.nose),
        moved: a.moved.max(b.moved),
        cuddles: a.cuddles.max(b.cuddles),
        outfits: a.outfits.max(b.outfits),
        scroll_shares: a.scroll_shares.max(b.scroll_shares),
    }
}

// ---- Anonymous Pass Code (128-bit random key, Crockford Base32 with 1-byte checksum) -------------------------

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Formats 16 random bytes (128-bit entropy) into an anonymous Meowpuut Pass code with checksum:
/// `MEOW-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX`.
///
/// ```
/// use meowpuut_pets::sync::{decode_pass_code, encode_pass_code, group_prefix_of};
/// let key = [0x12u8; 16];
/// let code = encode_pass_code(&key);
/// assert!(code.starts_with("MEOW-"));
/// assert_eq!(decode_pass_code(&code), Some(key));
/// assert_eq!(group_prefix_of(&key).len(), 8);
/// ```
#[must_use]
pub fn encode_pass_code(key: &[u8; 16]) -> String {
    let mut raw = [0u8; 17];
    raw[..16].copy_from_slice(key);
    raw[16] = (fnv1a64(key) & 0xFF) as u8;
    let mut chars = [0u8; 28];
    let mut bit_buf: u32 = 0;
    let mut bits: u32 = 0;
    let mut out_idx = 0usize;
    for &b in &raw {
        bit_buf = (bit_buf << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            chars[out_idx] = CROCKFORD[((bit_buf >> bits) & 0x1F) as usize];
            out_idx += 1;
        }
    }
    if bits > 0 {
        chars[out_idx] = CROCKFORD[((bit_buf << (5 - bits)) & 0x1F) as usize];
    }
    let mut s = String::with_capacity(39);
    s.push_str("MEOW");
    for chunk in chars.chunks(4) {
        s.push('-');
        for &c in chunk {
            s.push(c as char);
        }
    }
    s
}

/// Decodes and checksum-verifies an anonymous Meowpuut Pass code (case-insensitive, tolerates `I`/`L`/`O` typos).
#[must_use]
pub fn decode_pass_code(code: &str) -> Option<[u8; 16]> {
    let stripped = code.trim().to_ascii_uppercase();
    let body = stripped.strip_prefix("MEOW-").unwrap_or(&stripped);
    let mut vals = [0u8; 28];
    let mut n = 0usize;
    for b in body.bytes() {
        if b == b'-' || b == b' ' {
            continue;
        }
        if n >= 28 {
            return None;
        }
        let norm = match b {
            b'O' => b'0',
            b'I' | b'L' => b'1',
            other => other,
        };
        let pos = CROCKFORD.iter().position(|&c| c == norm)?;
        vals[n] = pos as u8;
        n += 1;
    }
    if n != 28 {
        return None;
    }
    let mut raw = [0u8; 17];
    let mut bit_buf: u32 = 0;
    let mut bits: u32 = 0;
    let mut out_idx = 0usize;
    for &v in &vals {
        bit_buf = (bit_buf << 5) | u32::from(v);
        bits += 5;
        while bits >= 8 && out_idx < 17 {
            bits -= 8;
            raw[out_idx] = ((bit_buf >> bits) & 0xFF) as u8;
            out_idx += 1;
        }
    }
    let mut key = [0u8; 16];
    key.copy_from_slice(&raw[..16]);
    ((fnv1a64(&key) & 0xFF) as u8 == raw[16]).then_some(key)
}

/// Derives the non-reversible 8-byte anonymous sync-group prefix stored in [`SyncEnvelope::group_prefix`].
#[must_use]
pub fn group_prefix_of(key: &[u8; 16]) -> [u8; 8] {
    fnv1a64(key).to_le_bytes()
}

pub(crate) fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}
