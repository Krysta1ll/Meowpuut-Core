//! `blocklist.bin` (`CONTENT_SAFETY.md` §5.3): the signed, sorted snapshot of
//! revoked share IDs and blocked content/structure hashes that the main app
//! downloads and writes atomically into the App Group.
//!
//! ```text
//! offset  size  field
//! 0       8     magic "MPBL1\0\0\0"
//! 8       8     seq (u64 BE, monotonic)
//! 16      8     issued_at (u64 BE, Unix seconds)
//! 24      1     key_id
//! 25      4     r: revoked share IDs (u32 BE)
//! 29      4     c: blocked content hashes (u32 BE)
//! 33      4     s: blocked structure hashes (u32 BE)
//! 37      20·r  share IDs (`shr_` + 16 base32hex, one case), strictly ascending
//! …       32·c  content hashes, strictly ascending
//! …       32·s  structure hashes, strictly ascending
//! end-64  64    Ed25519 over "meow-blocklist-v1\0" ‖ every byte before it
//! ```
//!
//! [`Blocklist::parse`] checks the layout in O(1) and lookups are binary
//! searches in place: no heap allocation, so the keyboard and widget
//! extensions can check an installed work. [`apply`] (main app only) verifies
//! the signature, the order and that `seq` does not go back.

use ed25519_dalek::{Signer, SigningKey};

use crate::share::{ShareId, ShareKeyring, ShareStatus};

/// File magic.
pub const MAGIC: &[u8; 8] = b"MPBL1\0\0\0";
/// Domain prefix of the snapshot signature.
pub const DOMAIN: &[u8] = b"meow-blocklist-v1\0";
/// Largest snapshot accepted (about 160 000 hashes).
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
const HEADER: usize = 37;
const HASH: usize = 32;

/// A borrowed, layout-checked snapshot.
#[derive(Clone, Copy, Debug)]
pub struct Blocklist<'a> {
    pub seq: u64,
    pub issued_at: u64,
    pub key_id: u8,
    revoked: &'a [u8],
    content: &'a [u8],
    structure: &'a [u8],
    signed: &'a [u8],
    signature: &'a [u8; 64],
}

fn be_u32(bytes: &[u8], at: usize) -> usize {
    u32::from_be_bytes(bytes[at..at + 4].try_into().expect("4 bytes")) as usize
}

fn be_u64(bytes: &[u8], at: usize) -> u64 {
    u64::from_be_bytes(bytes[at..at + 8].try_into().expect("8 bytes"))
}

impl<'a> Blocklist<'a> {
    /// Checks magic and lengths; `None` for anything else. O(1), no heap.
    pub fn parse(bytes: &'a [u8]) -> Option<Blocklist<'a>> {
        if bytes.len() < HEADER + 64 || bytes.len() > MAX_BYTES || &bytes[..8] != MAGIC {
            return None;
        }
        let (r, c, s) = (be_u32(bytes, 25), be_u32(bytes, 29), be_u32(bytes, 33));
        // Bounded first, so the sum below cannot overflow a 32-bit usize.
        if r.max(c).max(s) > MAX_BYTES / HASH {
            return None;
        }
        let tables = r * ShareId::LEN + (c + s) * HASH;
        if HEADER + tables + 64 != bytes.len() {
            return None;
        }
        let (signed, signature) = bytes.split_at(bytes.len() - 64);
        let (revoked, rest) = signed[HEADER..].split_at(r * ShareId::LEN);
        let (content, structure) = rest.split_at(c * HASH);
        Some(Blocklist {
            seq: be_u64(bytes, 8),
            issued_at: be_u64(bytes, 16),
            key_id: bytes[24],
            revoked,
            content,
            structure,
            signed,
            signature: signature.try_into().expect("64 bytes"),
        })
    }

    /// Signature by the ring's key `key_id` and strictly ascending tables.
    pub fn verify(&self, keyring: &ShareKeyring) -> bool {
        let ascending = |table: &[u8], width: usize| {
            let mut rows = table.chunks_exact(width);
            let mut prev = rows.next();
            rows.all(|row| {
                let ok = prev.is_some_and(|p| p < row);
                prev = Some(row);
                ok
            })
        };
        ascending(self.revoked, ShareId::LEN)
            && ascending(self.content, HASH)
            && ascending(self.structure, HASH)
            && keyring.verify(self.key_id, DOMAIN, self.signed, self.signature)
    }

    /// Whether the share ID is revoked. Share IDs are case-insensitive and the
    /// table is sorted bytewise, so it is searched in both canonical cases.
    pub fn is_revoked(&self, id: &ShareId) -> bool {
        contains(self.revoked, ShareId::LEN, id.as_bytes()) || contains(self.revoked, ShareId::LEN, &id.to_upper_bytes())
    }

    /// Whether the content hash is blocked.
    pub fn is_content_blocked(&self, hash: &[u8; 32]) -> bool {
        contains(self.content, HASH, hash)
    }

    /// Whether the structure hash is blocked.
    pub fn is_struct_blocked(&self, hash: &[u8; 32]) -> bool {
        contains(self.structure, HASH, hash)
    }

    /// Whether any of the given keys of one work is blocked.
    pub fn blocks(&self, id: Option<&ShareId>, content: Option<&[u8; 32]>, structure: Option<&[u8; 32]>) -> bool {
        id.is_some_and(|id| self.is_revoked(id))
            || content.is_some_and(|h| self.is_content_blocked(h))
            || structure.is_some_and(|h| self.is_struct_blocked(h))
    }
}

/// Binary search over fixed-width sorted rows, in place.
fn contains(table: &[u8], width: usize, key: &[u8]) -> bool {
    let (mut lo, mut hi) = (0usize, table.len() / width);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        match table[mid * width..(mid + 1) * width].cmp(key) {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
            std::cmp::Ordering::Equal => return true,
        }
    }
    false
}

/// Decides whether `incoming` may replace the installed snapshot `current`
/// (empty when none). `Ok(seq)`: write `incoming` atomically as
/// `blocklist.bin`. An unreadable `current` counts as absent so a damaged
/// cache can always be replaced by a verified snapshot.
pub fn apply(current: &[u8], incoming: &[u8], keyring: &ShareKeyring) -> Result<u64, ShareStatus> {
    let next = Blocklist::parse(incoming).ok_or(ShareStatus::BlocklistInvalid)?;
    if !next.verify(keyring) {
        return Err(ShareStatus::BlocklistInvalid);
    }
    let local = Blocklist::parse(current).map_or(0, |b| b.seq);
    if next.seq < local {
        return Err(ShareStatus::BlocklistDowngrade);
    }
    Ok(next.seq)
}

/// Builds a signed snapshot (server side and tests); sorts and de-duplicates.
pub fn sign(
    key: &SigningKey,
    key_id: u8,
    seq: u64,
    issued_at: u64,
    revoked: &[ShareId],
    content: &[[u8; 32]],
    structure: &[[u8; 32]],
) -> Vec<u8> {
    let mut revoked = revoked.to_vec();
    let mut content = content.to_vec();
    let mut structure = structure.to_vec();
    revoked.sort();
    revoked.dedup();
    content.sort();
    content.dedup();
    structure.sort();
    structure.dedup();
    let count = |n: usize| u32::try_from(n).expect("blocklist table fits u32").to_be_bytes();
    let mut out = Vec::with_capacity(HEADER + revoked.len() * ShareId::LEN + (content.len() + structure.len()) * HASH + 64);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&seq.to_be_bytes());
    out.extend_from_slice(&issued_at.to_be_bytes());
    out.push(key_id);
    out.extend_from_slice(&count(revoked.len()));
    out.extend_from_slice(&count(content.len()));
    out.extend_from_slice(&count(structure.len()));
    for id in &revoked {
        out.extend_from_slice(id.as_bytes());
    }
    for hash in content.iter().chain(&structure) {
        out.extend_from_slice(hash);
    }
    let signature = key.sign(&[DOMAIN, &out].concat()).to_bytes();
    out.extend_from_slice(&signature);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::share::tests::{id, key};

    #[test]
    fn signed_snapshot_checks_in_place_and_never_goes_back() {
        let ring = ShareKeyring::from_keys(&[(3, key(3).verifying_key())]);
        let ids = [id("b"), id("a"), id("v"), id("a")];
        let hashes: Vec<[u8; 32]> = (0u8..9).rev().map(|i| [i * 17; 32]).collect();
        let v5 = sign(&key(3), 3, 5, 100, &ids, &hashes, &[[0xEE; 32]]);
        let v4 = sign(&key(3), 3, 4, 90, &[], &[], &[]);

        assert_eq!(apply(&[], &v5, &ring), Ok(5));
        assert_eq!(apply(&v5, &v5, &ring), Ok(5));
        assert_eq!(apply(&v5, &v4, &ring), Err(ShareStatus::BlocklistDowngrade));
        assert_eq!(apply(b"garbage", &v4, &ring), Ok(4));
        let mut forged = v5.clone();
        forged[HEADER] ^= 1;
        assert_eq!(apply(&[], &forged, &ring), Err(ShareStatus::BlocklistInvalid));
        let other = sign(&key(4), 3, 6, 100, &[], &[], &[]);
        assert_eq!(apply(&[], &other, &ring), Err(ShareStatus::BlocklistInvalid));

        let list = Blocklist::parse(&v5).expect("layout");
        for wanted in &hashes {
            assert!(list.is_content_blocked(wanted));
        }
        assert!(!list.is_content_blocked(&[1; 32]));
        assert!(list.is_revoked(&id("v")) && list.is_revoked(&id("a")) && !list.is_revoked(&id("c")));
        assert!(list.blocks(None, None, Some(&[0xEE; 32])));
        assert!(!list.blocks(Some(&id("c")), Some(&[1; 32]), None));
        assert!(Blocklist::parse(&v5[..v5.len() - 1]).is_none());
    }

    #[test]
    fn upper_case_revoked_ids_match_either_case() {
        let ring = ShareKeyring::from_keys(&[(3, key(3).verifying_key())]);
        let mut raw = sign(&key(3), 3, 1, 100, &[id("a")], &[], &[]);
        // Rewrite the table the way a server writing upper-case IDs would, and re-sign.
        raw[HEADER..HEADER + ShareId::LEN].copy_from_slice(&id("a").to_upper_bytes());
        let body = raw.len() - 64;
        let signature = key(3).sign(&[DOMAIN, &raw[..body]].concat()).to_bytes();
        raw[body..].copy_from_slice(&signature);
        let list = Blocklist::parse(&raw).expect("layout");
        assert!(list.verify(&ring));
        assert!(list.is_revoked(&ShareId::parse(b"shr_000000000000000A").unwrap()));
        assert!(list.is_revoked(&id("a")));
        assert!(!list.is_revoked(&id("b")));
    }
}
