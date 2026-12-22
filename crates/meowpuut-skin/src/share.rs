//! Signed share records (`CONTENT_SAFETY.md` §5, `SR-08(b)`): the two share
//! hashes, `ShareEnvelopeV1` with its `key_id` keyring, the self-contained
//! `MPTS1-<base64url>` share code, and the user-facing outcome codes of §7.1.
//!
//! The hash inputs (canonical source, normalised AST stream) come from
//! `meowpuut_script::share`; this module only hashes, signs and verifies.
//!
//! Signed message (§5.1): `"meow-share-v1\0" ‖ key_id (u8) ‖ share_id (20 ASCII)
//! ‖ issued_at (u64 BE) ‖ host_len (u8) ‖ host ‖ content_hash (32)
//! ‖ struct_present (u8) ‖ struct_hash (32, when present)`. The envelope bytes
//! are that message without the domain prefix, followed by the 64-byte
//! signature. An `MPTS1-` code is `base64url(envelope ‖ codec (u8, 0 = raw)
//! ‖ canonical source UTF-8)`; it carries no image assets.

use std::ffi::CStr;

use ed25519_dalek::{Signature, Signer};
pub use ed25519_dalek::{SigningKey, VerifyingKey};

use crate::codec::{b64url_decode, b64url_encode, sha256, sha256_parts};

/// Domain prefix of `content_hash`.
pub const CONTENT_DOMAIN: &[u8] = b"meow-content-v1\0";
/// Domain prefix of `struct_hash`.
pub const STRUCT_DOMAIN: &[u8] = b"meow-struct-v1\0";
/// Domain prefix of the envelope signature.
pub const SHARE_DOMAIN: &[u8] = b"meow-share-v1\0";
/// Prefix of a self-contained share code.
pub const CODE_PREFIX: &str = "MPTS1-";
/// Largest canonical source an `MPTS1-` code may carry.
pub const CODE_SOURCE_MAX: usize = 256 * 1024;
/// Length of one keyring record: `key_id (u8) ‖ Ed25519 public key (32)`.
pub const KEY_RECORD: usize = 33;

/// The outcome of a share operation, with the stable C ABI number. Codes 1–6
/// are the situations of §7.1 and carry zh-TW texts for the main app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum ShareStatus {
    /// Verified and not blocked.
    Ok = 0,
    /// `share_policy_refused`: the server refused to create the share.
    PolicyRefused = 1,
    /// `share_revoked` (HTTP 410).
    Revoked = 2,
    /// `share_blocked` / `E-SAF-007`: hit in the local blocklist.
    Blocked = 3,
    /// `share_quarantined` (HTTP 423).
    Quarantined = 4,
    /// `bad_share_signature` / `E-PKG-003`: malformed, unknown key, bad
    /// signature, or hashes that differ from the content.
    BadSignature = 5,
    /// `report_ok`: a report was sent.
    ReportOk = 6,
    /// A blocklist snapshot is malformed or not signed by a known key.
    BlocklistInvalid = 7,
    /// A blocklist snapshot is older than the one installed.
    BlocklistDowngrade = 8,
    /// An argument is NULL, of the wrong length or not UTF-8.
    Argument = 9,
}

impl ShareStatus {
    /// Every status, in numeric order.
    pub const ALL: [ShareStatus; 10] = [
        ShareStatus::Ok,
        ShareStatus::PolicyRefused,
        ShareStatus::Revoked,
        ShareStatus::Blocked,
        ShareStatus::Quarantined,
        ShareStatus::BadSignature,
        ShareStatus::ReportOk,
        ShareStatus::BlocklistInvalid,
        ShareStatus::BlocklistDowngrade,
        ShareStatus::Argument,
    ];

    /// The C ABI number.
    pub fn number(self) -> i32 {
        self as i32
    }

    /// The status for a C ABI number.
    pub fn from_number(number: i32) -> Option<ShareStatus> {
        ShareStatus::ALL.iter().copied().find(|s| s.number() == number)
    }

    /// The server/API spelling of the situation.
    pub fn key(self) -> &'static str {
        match self {
            ShareStatus::Ok => "ok",
            ShareStatus::PolicyRefused => "share_policy_refused",
            ShareStatus::Revoked => "share_revoked",
            ShareStatus::Blocked => "share_blocked",
            ShareStatus::Quarantined => "share_quarantined",
            ShareStatus::BadSignature => "bad_share_signature",
            ShareStatus::ReportOk => "report_ok",
            ShareStatus::BlocklistInvalid => "blocklist_invalid",
            ShareStatus::BlocklistDowngrade => "blocklist_downgrade",
            ShareStatus::Argument => "argument",
        }
    }

    /// The main app's zh-TW title (§7.1); `None` for statuses that are never
    /// shown to the user. No URL, QR code or purchase wording (§7.2).
    pub fn title(self) -> Option<&'static CStr> {
        match self {
            ShareStatus::PolicyRefused => Some(c"無法建立分享"),
            ShareStatus::Revoked => Some(c"此分享已移除"),
            ShareStatus::Blocked => Some(c"無法使用此作品"),
            ShareStatus::Quarantined => Some(c"此分享審核中"),
            ShareStatus::BadSignature => Some(c"分享碼無效"),
            ShareStatus::ReportOk => Some(c"已送出檢舉"),
            _ => None,
        }
    }

    /// The main app's zh-TW description (§7.1), paired with [`Self::title`].
    pub fn description(self) -> Option<&'static CStr> {
        match self {
            ShareStatus::PolicyRefused => Some(c"這個作品包含不適合公開分享的內容，僅供本機自己使用。"),
            ShareStatus::Revoked => Some(c"這個分享碼已失效或已被移除，無法匯入。"),
            ShareStatus::Blocked => Some(c"這個作品因違反分享規範已被停用。"),
            ShareStatus::Quarantined => Some(c"這個分享目前正在審核，請稍後再試。"),
            ShareStatus::BadSignature => Some(c"這組分享碼已損毀或格式不正確。"),
            ShareStatus::ReportOk => Some(c"已送出檢舉並從本機移除。"),
            _ => None,
        }
    }
}

/// `content_hash = SHA-256("meow-content-v1\0" ‖ canonical ‖ ("\0asset:" ‖
/// asset_sha256)*)`, assets taken in file-name order.
pub fn content_hash(canonical: &str, assets: &[(&str, [u8; 32])]) -> [u8; 32] {
    let mut sorted: Vec<&(&str, [u8; 32])> = assets.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    let mut parts: Vec<&[u8]> = Vec::with_capacity(2 + 2 * sorted.len());
    parts.push(CONTENT_DOMAIN);
    parts.push(canonical.as_bytes());
    for (_, digest) in sorted {
        parts.push(b"\0asset:");
        parts.push(digest);
    }
    sha256_parts(&parts)
}

/// `struct_hash = SHA-256("meow-struct-v1\0" ‖ stream)`; `None` when the
/// script is trivial and has no stream.
pub fn struct_hash(stream: Option<&[u8]>) -> Option<[u8; 32]> {
    stream.map(|s| sha256_parts(&[STRUCT_DOMAIN, s]))
}

/// `shr_` followed by 16 base32hex characters, kept in lower case (`0-9a-v`).
///
/// The server's RFC 4648 base32hex encoder writes upper case (`0-9A-V`), so
/// [`ShareId::parse`] accepts either case and folds it; the bytes the server
/// signed stay in [`ShareEnvelopeV1`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShareId([u8; ShareId::LEN]);

impl ShareId {
    /// Bytes of a share ID.
    pub const LEN: usize = 20;

    /// Parses the ASCII bytes of a share ID in either case.
    pub fn parse(bytes: &[u8]) -> Option<ShareId> {
        let mut id: [u8; ShareId::LEN] = bytes.try_into().ok()?;
        id[4..].make_ascii_lowercase();
        let ok = id.starts_with(b"shr_") && id[4..].iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'v'));
        ok.then_some(ShareId(id))
    }

    /// The ID with its 16 base32hex characters in upper case, as the server writes it.
    pub fn to_upper_bytes(&self) -> [u8; ShareId::LEN] {
        let mut id = self.0;
        id[4..].make_ascii_uppercase();
        id
    }

    /// The 20 ASCII bytes.
    pub fn as_bytes(&self) -> &[u8; ShareId::LEN] {
        &self.0
    }

    /// The ID as text.
    pub fn as_str(&self) -> &str {
        // `parse` admits ASCII only.
        std::str::from_utf8(&self.0).expect("share IDs are ASCII")
    }
}

/// The public keys that sign shares and blocklists, by `key_id` (§5.1:
/// rotation keeps the previous key in the ring for a while).
#[derive(Clone, Debug, Default)]
pub struct ShareKeyring {
    keys: Vec<(u8, VerifyingKey)>,
}

impl ShareKeyring {
    /// Parses concatenated [`KEY_RECORD`]-byte records. `None` when the
    /// length is not a multiple of a record, a key is no valid Ed25519 point
    /// or a `key_id` repeats.
    pub fn parse(records: &[u8]) -> Option<ShareKeyring> {
        if records.len() % KEY_RECORD != 0 {
            return None;
        }
        let mut ring = ShareKeyring::default();
        for record in records.chunks_exact(KEY_RECORD) {
            let key = VerifyingKey::from_bytes(record[1..].try_into().ok()?).ok()?;
            if ring.get(record[0]).is_some() {
                return None;
            }
            ring.keys.push((record[0], key));
        }
        Some(ring)
    }

    /// A ring of the given keys.
    pub fn from_keys(keys: &[(u8, VerifyingKey)]) -> ShareKeyring {
        ShareKeyring { keys: keys.to_vec() }
    }

    /// The key with this ID.
    pub fn get(&self, key_id: u8) -> Option<&VerifyingKey> {
        self.keys.iter().find(|(id, _)| *id == key_id).map(|(_, key)| key)
    }

    /// `verify_strict` of `domain ‖ body` with key `key_id`.
    pub(crate) fn verify(&self, key_id: u8, domain: &[u8], body: &[u8], signature: &[u8; 64]) -> bool {
        let Some(key) = self.get(key_id) else {
            return false;
        };
        let message = [domain, body].concat();
        key.verify_strict(&message, &Signature::from_bytes(signature)).is_ok()
    }
}

/// A signed share record (§5.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareEnvelopeV1 {
    pub key_id: u8,
    pub share_id: ShareId,
    /// Unix seconds.
    pub issued_at: u64,
    /// The host id, e.g. `keyboard.theme` (1–255 ASCII graphic bytes).
    pub host: String,
    pub content_hash: [u8; 32],
    pub struct_hash: Option<[u8; 32]>,
    pub signature: [u8; 64],
    /// `share_id` exactly as signed: the signature covers the raw bytes, and
    /// the server signs the upper-case form.
    signed_share_id: [u8; ShareId::LEN],
}

impl ShareEnvelopeV1 {
    /// Signs a record (server side and tests). Fails only for an invalid host.
    pub fn sign(
        key: &SigningKey,
        key_id: u8,
        share_id: ShareId,
        issued_at: u64,
        host: &str,
        content_hash: [u8; 32],
        struct_hash: Option<[u8; 32]>,
    ) -> Result<ShareEnvelopeV1, ShareStatus> {
        if !valid_host(host.as_bytes()) {
            return Err(ShareStatus::Argument);
        }
        let mut env = ShareEnvelopeV1 {
            key_id, share_id, issued_at, host: host.to_owned(), content_hash, struct_hash, signature: [0; 64],
            signed_share_id: *share_id.as_bytes(),
        };
        let message = [SHARE_DOMAIN, &env.body()].concat();
        env.signature = key.sign(&message).to_bytes();
        Ok(env)
    }

    /// The signed fields, without the domain prefix.
    fn body(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1 + ShareId::LEN + 8 + 1 + self.host.len() + 33 + 32);
        out.push(self.key_id);
        // `share_id` is a public field: once a caller sets another ID, that ID is what is signed.
        if ShareId::parse(&self.signed_share_id) == Some(self.share_id) {
            out.extend_from_slice(&self.signed_share_id);
        } else {
            out.extend_from_slice(self.share_id.as_bytes());
        }
        out.extend_from_slice(&self.issued_at.to_be_bytes());
        // `sign` and `decode` admit hosts of 1–255 bytes only.
        out.push(self.host.len() as u8);
        out.extend_from_slice(self.host.as_bytes());
        out.extend_from_slice(&self.content_hash);
        match &self.struct_hash {
            Some(hash) => {
                out.push(1);
                out.extend_from_slice(hash);
            }
            None => out.push(0),
        }
        out
    }

    /// The envelope bytes: the signed fields, then the signature.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = self.body();
        out.extend_from_slice(&self.signature);
        out
    }

    /// Parses an envelope at the start of `bytes`; returns it with the rest.
    /// Structure only: call [`Self::verify`] next.
    pub fn decode(bytes: &[u8]) -> Result<(ShareEnvelopeV1, &[u8]), ShareStatus> {
        let mut r = Reader(bytes);
        let key_id = r.u8()?;
        let signed_share_id: [u8; ShareId::LEN] = r.array()?;
        let share_id = ShareId::parse(&signed_share_id).ok_or(ShareStatus::BadSignature)?;
        let issued_at = u64::from_be_bytes(r.array()?);
        let host_len = usize::from(r.u8()?);
        let host = r.take(host_len)?;
        if !valid_host(host) {
            return Err(ShareStatus::BadSignature);
        }
        let host = String::from_utf8(host.to_vec()).map_err(|_| ShareStatus::BadSignature)?;
        let content_hash = r.array()?;
        let struct_hash = match r.u8()? {
            0 => None,
            1 => Some(r.array()?),
            _ => return Err(ShareStatus::BadSignature),
        };
        let signature = r.array()?;
        let env = ShareEnvelopeV1 { key_id, share_id, issued_at, host, content_hash, struct_hash, signature, signed_share_id };
        Ok((env, r.0))
    }

    /// Checks the signature with the ring's key `key_id`.
    pub fn verify(&self, keyring: &ShareKeyring) -> Result<(), ShareStatus> {
        if keyring.verify(self.key_id, SHARE_DOMAIN, &self.body(), &self.signature) {
            Ok(())
        } else {
            Err(ShareStatus::BadSignature)
        }
    }

    /// Checks that the signed hashes are those of the content received.
    pub fn check_hashes(&self, content_hash: &[u8; 32], struct_hash: Option<&[u8; 32]>) -> Result<(), ShareStatus> {
        if &self.content_hash == content_hash && self.struct_hash.as_ref() == struct_hash {
            Ok(())
        } else {
            Err(ShareStatus::BadSignature)
        }
    }
}

fn valid_host(host: &[u8]) -> bool {
    (1..=255).contains(&host.len()) && host.iter().all(u8::is_ascii_graphic)
}

/// A cursor over untrusted bytes; running out is [`ShareStatus::BadSignature`].
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ShareStatus> {
        if self.0.len() < n {
            return Err(ShareStatus::BadSignature);
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }

    fn u8(&mut self) -> Result<u8, ShareStatus> {
        Ok(self.take(1)?[0])
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], ShareStatus> {
        Ok(self.take(N)?.try_into().expect("take returns N bytes"))
    }
}

/// Largest envelope: every field at its maximum length.
const ENVELOPE_MAX: usize = 1 + ShareId::LEN + 8 + 1 + 255 + 32 + 1 + 32 + 64;

/// A decoded `MPTS1-` code: the envelope and the canonical source it signs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareCode {
    pub envelope: ShareEnvelopeV1,
    pub source: String,
}

/// `MPTS1-<base64url(envelope ‖ 0 ‖ canonical)>`.
pub fn encode_code(envelope: &ShareEnvelopeV1, canonical: &str) -> String {
    let mut payload = envelope.encode();
    payload.push(0);
    payload.extend_from_slice(canonical.as_bytes());
    format!("{CODE_PREFIX}{}", b64url_encode(&payload))
}

/// Parses pasted text as an `MPTS1-` code (surrounding blanks allowed).
/// Structure only: the caller verifies the envelope and the hashes.
pub fn decode_code(text: &str) -> Result<ShareCode, ShareStatus> {
    let body = text.trim().strip_prefix(CODE_PREFIX).ok_or(ShareStatus::BadSignature)?;
    if body.len() > (ENVELOPE_MAX + 1 + CODE_SOURCE_MAX).div_ceil(3) * 4 {
        return Err(ShareStatus::BadSignature);
    }
    let payload = b64url_decode(body).ok_or(ShareStatus::BadSignature)?;
    let (envelope, rest) = ShareEnvelopeV1::decode(&payload)?;
    // Codec 0 is raw UTF-8; no other codec is defined yet.
    let Some((&0, source)) = rest.split_first() else {
        return Err(ShareStatus::BadSignature);
    };
    if source.len() > CODE_SOURCE_MAX {
        return Err(ShareStatus::BadSignature);
    }
    let source = String::from_utf8(source.to_vec()).map_err(|_| ShareStatus::BadSignature)?;
    Ok(ShareCode { envelope, source })
}

/// SHA-256 of an image asset, for [`content_hash`].
pub fn asset_sha256(bytes: &[u8]) -> [u8; 32] {
    sha256(bytes)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    pub(crate) fn id(tail: &str) -> ShareId {
        ShareId::parse(format!("shr_{tail:0>16}").as_bytes()).expect("test id")
    }

    #[test]
    fn code_round_trips_and_rejects_tampering() {
        let ring = ShareKeyring::from_keys(&[(1, key(1).verifying_key()), (2, key(2).verifying_key())]);
        let content = content_hash("@meow 8.0 for keyboard.theme\n", &[("b.png", [2; 32]), ("a.png", [1; 32])]);
        assert_eq!(content, content_hash("@meow 8.0 for keyboard.theme\n", &[("a.png", [1; 32]), ("b.png", [2; 32])]));
        let env = ShareEnvelopeV1::sign(&key(2), 2, id("0123456789abcdev"), 1_796_000_000, "keyboard.theme", content, Some([7; 32]))
            .expect("sign");
        let code = encode_code(&env, "@meow 8.0 for keyboard.theme\n");
        let decoded = decode_code(&format!("  {code}\n")).expect("decode");
        assert_eq!(decoded.envelope, env);
        assert_eq!(decoded.envelope.verify(&ring), Ok(()));
        assert_eq!(env.check_hashes(&content, Some(&[7; 32])), Ok(()));
        assert_eq!(env.check_hashes(&content, None), Err(ShareStatus::BadSignature));

        let mut forged = env.clone();
        forged.issued_at += 1;
        assert_eq!(forged.verify(&ring), Err(ShareStatus::BadSignature));
        let mut unknown = env.clone();
        unknown.key_id = 9;
        assert_eq!(unknown.verify(&ring), Err(ShareStatus::BadSignature));
        assert_eq!(decode_code("MPTS1-!!"), Err(ShareStatus::BadSignature));
        assert_eq!(ShareId::parse(b"shr_0123456789abcdew"), None);
    }

    #[test]
    fn server_upper_case_share_ids_parse_and_verify() {
        let lower = ShareId::parse(b"shr_0123456789abcdev").expect("lower case");
        let upper = ShareId::parse(b"shr_0123456789ABCDEV").expect("upper case");
        assert_eq!(lower, upper);
        assert_eq!(upper.as_str(), "shr_0123456789abcdev");
        assert_eq!(&upper.to_upper_bytes(), b"shr_0123456789ABCDEV");
        assert_eq!(ShareId::parse(b"shr_0123456789ABCDEW"), None);
        assert_eq!(ShareId::parse(b"SHR_0123456789abcdev"), None);

        // The server signs its upper-case ID; the device must check those exact bytes.
        let ring = ShareKeyring::from_keys(&[(1, key(1).verifying_key())]);
        let content = content_hash("@meow 8.0 for keyboard.theme\n", &[]);
        let mut message = SHARE_DOMAIN.to_vec();
        message.push(1);
        message.extend_from_slice(b"shr_0123456789ABCDEV");
        message.extend_from_slice(&1_796_000_000u64.to_be_bytes());
        message.push(14);
        message.extend_from_slice(b"keyboard.theme");
        message.extend_from_slice(&content);
        message.push(0);
        let signature = key(1).sign(&message).to_bytes();
        let mut envelope = message[SHARE_DOMAIN.len()..].to_vec();
        envelope.extend_from_slice(&signature);
        let mut payload = envelope.clone();
        payload.push(0);
        payload.extend_from_slice(b"@meow 8.0 for keyboard.theme\n");
        let code = format!("{CODE_PREFIX}{}", b64url_encode(&payload));

        let decoded = decode_code(&code).expect("server code decodes");
        assert_eq!(decoded.envelope.share_id, lower);
        assert_eq!(decoded.envelope.verify(&ring), Ok(()));
        assert_eq!(decoded.envelope.encode(), envelope, "re-encoding keeps the signed bytes");
        let (env, _) = ShareEnvelopeV1::decode(&envelope).expect("decode");
        assert_eq!(env.verify(&ring), Ok(()));
    }

    #[test]
    fn user_texts_follow_the_table_and_hold_no_links() {
        for status in ShareStatus::ALL {
            assert_eq!(ShareStatus::from_number(status.number()), Some(status));
            assert_eq!(status.title().is_some(), status.description().is_some());
            for text in [status.title(), status.description()].into_iter().flatten() {
                let text = text.to_str().expect("UTF-8");
                for banned in ["http", "www", ".com", "QR", "購買", "付費", "加購", "價格", "次數"] {
                    assert!(!text.contains(banned), "{text}");
                }
            }
        }
        assert_eq!(ShareStatus::Blocked.title().map(CStr::to_bytes), Some("無法使用此作品".as_bytes()));
    }
}
