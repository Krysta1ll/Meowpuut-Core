//! Open UGC theme packaging (`.mptheme`), parameter-only share codes (`MPT2-...`),
//! and atomic local theme storage (`<themes_dir>/<id>/`).
//!
//! Strictly isolated from signed developer skins (`.mpskin` / `.mpskinb`):
//! no Ed25519 signature or device binding is required, while every imported package
//! or share code still passes full [`crate::ugc_schema::validate_and_rewrite`] sanitization
//! and per-file SHA-256 integrity checks.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use meowpuut_flags::contains_flag;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::codec::{b64url_decode, b64url_encode, canonical_json, hex_array, hex_encode, sha256};
use crate::names::{is_name, ugc_file_name, FileKind};
use crate::ugc_dsl;
use crate::ugc_safety::extract_json_from_ai_text;
use crate::ugc_schema::{self, RewrittenTheme, MAX_FONT_BYTES, MAX_PRO_MEDIA_BYTES, THEME_SCHEMA};
use crate::{fail, limits, Code, Error, Result};

/// Binary magic for open UGC `.mptheme` packages (Schema 2).
pub const THEME_MAGIC: &[u8; 8] = b"MPTHM\0\0\x02";
/// Prefix for parameter-only UGC share codes.
pub const SHARE_CODE_PREFIX: &str = "MPT2-";
/// Maximum number of installed UGC themes per device.
pub const MAX_UGC_INSTALLED: usize = 32;
/// Maximum combined byte length of files inside a local UGC theme (36 MiB — 32 MiB CJK font + 4 MiB media).
pub const MAX_UGC_FILES_TOTAL: usize = MAX_FONT_BYTES + limits::FILES_TOTAL;
/// Maximum accepted `.mptheme` byte length.
pub const MAX_THEME_PACKAGE: usize = 42 + MAX_UGC_FILES_TOTAL + limits::FILE_COUNT * (1 + 70 + 4 + 32);
/// Maximum accepted `MPT2-...` text length (including whitespace).
pub const MAX_SHARE_CODE_LEN: usize = 24 * 1024;

const INTEGRITY_FILE: &str = "integrity.json";
const TEMP_PREFIX: &str = ".incoming-";
const OLD_PREFIX: &str = ".old-";

/// Packs `theme_json` and optional binary assets into a canonical `.mptheme` package.
pub fn pack_theme(theme_json: &[u8], assets: &[(&str, &[u8])]) -> Result<(Vec<u8>, RewrittenTheme)> {
    let rewritten = ugc_schema::validate_and_rewrite(theme_json, assets)?;
    let bytes = encode_package_files(&rewritten.files)?;
    Ok((bytes, rewritten))
}

fn encode_package_files(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    if files.is_empty() || files.len() > limits::FILE_COUNT {
        return fail(Code::Archive, "invalid entry count");
    }
    let mut payload = Vec::new();
    for (name, data) in files {
        let name_bytes = name.as_bytes();
        if name_bytes.is_empty() || name_bytes.len() > u8::MAX as usize {
            return fail(Code::Archive, format!("invalid entry name {name:?}"));
        }
        let len_u32 = u32::try_from(data.len()).map_err(|_| Error::new(Code::TooLarge, name.clone()))?;
        payload.push(name_bytes.len() as u8);
        payload.extend_from_slice(name_bytes);
        payload.extend_from_slice(&len_u32.to_le_bytes());
        payload.extend_from_slice(&sha256(data));
        payload.extend_from_slice(data);
    }
    let total_len = 8 + 2 + 32 + payload.len();
    if total_len > MAX_THEME_PACKAGE {
        return fail(Code::TooLarge, ".mptheme package");
    }
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(THEME_MAGIC);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&sha256(&payload));
    out.extend_from_slice(&payload);
    Ok(out)
}

/// Unpacks, verifies, and canonically rewrites an `.mptheme` package.
pub fn unpack_theme(package: &[u8]) -> Result<RewrittenTheme> {
    if package.len() > MAX_THEME_PACKAGE {
        return fail(Code::TooLarge, ".mptheme package");
    }
    if package.len() < 42 || &package[..8] != THEME_MAGIC {
        return fail(Code::Malformed, "invalid .mptheme magic");
    }
    let count = usize::from(u16::from_le_bytes([package[8], package[9]]));
    if count == 0 || count > limits::FILE_COUNT {
        return fail(Code::Archive, "invalid .mptheme entry count");
    }
    let payload = &package[42..];
    if sha256(payload)[..] != package[10..42] {
        return fail(Code::Payload, ".mptheme payload SHA-256 mismatch");
    }

    // Pass 1: lengths and bounds only before trusting any entry bytes.
    let mut spans = Vec::with_capacity(count);
    let mut at = 0usize;
    let mut total_bytes = 0usize;
    for _ in 0..count {
        let name_len = usize::from(*payload.get(at).ok_or_else(|| Error::new(Code::Archive, "truncated entry"))?);
        let len_at = at + 1 + name_len;
        let len_bytes = payload.get(len_at..len_at + 4).ok_or_else(|| Error::new(Code::Archive, "truncated entry"))?;
        let data_len = u32::from_le_bytes([len_bytes[0], len_bytes[1], len_bytes[2], len_bytes[3]]) as usize;
        if data_len > MAX_FONT_BYTES {
            return fail(Code::TooLarge, ".mptheme entry");
        }
        total_bytes = total_bytes.saturating_add(data_len);
        if total_bytes > MAX_UGC_FILES_TOTAL {
            return fail(Code::TooLarge, ".mptheme total files");
        }
        let sha_at = len_at + 4;
        let data_at = sha_at + 32;
        let end = data_at.checked_add(data_len).ok_or_else(|| Error::new(Code::Archive, "entry length overflow"))?;
        if end > payload.len() {
            return fail(Code::Archive, "truncated entry data");
        }
        spans.push((at + 1, name_len, sha_at, data_at, data_len));
        at = end;
    }
    if at != payload.len() {
        return fail(Code::Archive, "trailing bytes in .mptheme");
    }

    // Pass 2: validate names, sort order, and per-entry SHA-256.
    let mut last_name: Option<&str> = None;
    let mut theme_json: Option<&[u8]> = None;
    let mut assets: Vec<(&str, &[u8])> = Vec::with_capacity(count.saturating_sub(1));
    for (name_at, name_len, sha_at, data_at, data_len) in spans {
        let name = std::str::from_utf8(&payload[name_at..name_at + name_len])
            .map_err(|_| Error::new(Code::Archive, "entry name is not UTF-8"))?;
        let Some((_, kind)) = ugc_file_name(name) else {
            return fail(Code::Archive, format!("disallowed file name {name:?}"));
        };
        if kind == FileKind::Json && name != "theme.json" {
            return fail(Code::Archive, "only theme.json may be JSON");
        }
        if last_name.is_some_and(|prev| prev >= name) {
            return fail(Code::Archive, "entries must be strictly sorted and unique");
        }
        last_name = Some(name);
        let data = &payload[data_at..data_at + data_len];
        if sha256(data)[..] != payload[sha_at..sha_at + 32] {
            return fail(Code::Archive, format!("{name}: SHA-256 mismatch"));
        }
        if name == "theme.json" {
            theme_json = Some(data);
        } else {
            assets.push((name, data));
        }
    }
    let Some(theme_json) = theme_json else {
        return fail(Code::Archive, "missing theme.json");
    };
    ugc_schema::validate_and_rewrite(theme_json, &assets)
}

/// Encodes any validated `theme.json` into a pure-code, zero-text, zero-media `MPT2-...` share code.
/// Personal theme name, author, background photos, space marks, and custom audio remain strictly
/// local-only and are replaced with deterministic neutral placeholders (`shared_<hash>` / `自訂主題 #<HASH>`).
pub fn encode_share_code(theme_json: &[u8]) -> Result<String> {
    let (anon_json, _) = anonymize_for_sharing(theme_json)?;
    let rewritten = ugc_schema::validate_and_rewrite(&anon_json, &[])?;
    let canonical = rewritten
        .files
        .iter()
        .find(|(n, _)| n == "theme.json")
        .map(|(_, d)| d.as_slice())
        .ok_or_else(|| Error::from(Code::Internal))?;
    let digest = sha256(canonical);
    let mut framed = Vec::with_capacity(4 + canonical.len());
    framed.extend_from_slice(&digest[..4]);
    framed.extend_from_slice(canonical);
    Ok(format!("{SHARE_CODE_PREFIX}{}", b64url_encode(&framed)))
}

/// Encodes any validated `theme.json` into a pure-code, zero-text, zero-media `@meow 2.1`
/// declarative theme script (human- and AI-readable recipe).
pub fn encode_meow_script(theme_json: &[u8]) -> Result<String> {
    let (anon_json, _) = anonymize_for_sharing(theme_json)?;
    let rewritten = ugc_schema::validate_and_rewrite(&anon_json, &[])?;
    let canonical = rewritten
        .files
        .iter()
        .find(|(n, _)| n == "theme.json")
        .map(|(_, d)| d.as_slice())
        .ok_or_else(|| Error::from(Code::Internal))?;
    let val: Value = serde_json::from_slice(canonical).map_err(|_| Error::from(Code::Internal))?;
    ugc_dsl::format_canonical_theme(&val)
}

/// Parses, anonymizes, and validates a `@meow 2.1` declarative theme script.
pub fn decode_meow_script(raw_text: &str) -> Result<RewrittenTheme> {
    let parsed_json = ugc_dsl::parse_meow_script_to_json(raw_text)?;
    validate_script_json(&parsed_json)
}

/// Result of validating a script whose host has already extracted its body.
#[derive(Debug)]
pub struct ScriptImport {
    pub theme: Result<RewrittenTheme>,
    pub trailing_line: Option<usize>,
    pub rewrites: Vec<String>,
    pub contrast_repaired: bool,
}

/// Validates a standalone legacy script through the product importer, and
/// reports lenient changes that would otherwise be invisible to the caller.
pub fn decode_meow_script_body(script: &str) -> ScriptImport {
    let mut notices = ugc_dsl::ScriptNotices::default();
    let theme = ugc_dsl::parse_script_body(script, Some(&mut notices))
        .and_then(|parsed_json| validate_script_json(&parsed_json));
    ScriptImport {
        theme,
        trailing_line: notices.trailing_line,
        rewrites: notices.changes,
        contrast_repaired: notices.contrast_repaired,
    }
}

fn validate_script_json(parsed_json: &[u8]) -> Result<RewrittenTheme> {
    let (anon_json, _) = anonymize_for_sharing(parsed_json)?;
    ugc_schema::validate_and_rewrite(&anon_json, &[])
}

/// Decodes, validates, and unconditionally anonymizes an `MPT2-...` share code OR a `@meow 2.1`
/// declarative theme script (automatically extracts from surrounding chat text or anti-scalping
/// free-use notices; zero sender text or media can ever reach the receiver).
pub fn decode_share_code(code: &str) -> Result<RewrittenTheme> {
    if !code.contains(SHARE_CODE_PREFIX) && ugc_dsl::looks_like_meow_script(code) {
        return decode_meow_script(code);
    }
    if code.len() > MAX_SHARE_CODE_LEN + 512 {
        return fail(Code::TooLarge, "share code");
    }
    let Some(start) = code.find(SHARE_CODE_PREFIX) else {
        return fail(Code::Malformed, "expected MPT2-... share code or @meow 2.1 script");
    };
    let after_prefix = &code[start + SHARE_CODE_PREFIX.len()..];
    let mut body = String::with_capacity(after_prefix.len());
    for ch in after_prefix.chars() {
        if ch.is_ascii_whitespace() {
            continue;
        }
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            body.push(ch);
        } else {
            // Stop cleanly if a chat message appended trailing non-base64url text.
            break;
        }
    }
    if body.len() > MAX_SHARE_CODE_LEN {
        return fail(Code::TooLarge, "share code");
    }
    let framed = b64url_decode(&body).ok_or_else(|| Error::new(Code::Malformed, "invalid share code encoding"))?;
    if framed.len() <= 4 {
        return fail(Code::Malformed, "truncated share code");
    }
    let (checksum, json_bytes) = framed.split_at(4);
    if sha256(json_bytes)[..4] != *checksum {
        return fail(Code::Payload, "share code checksum mismatch");
    }
    let (anon_json, _) = anonymize_for_sharing(json_bytes)?;
    ugc_schema::validate_and_rewrite(&anon_json, &[])
}

/// Metadata + verified manifest for an installed UGC theme on disk.
#[derive(Debug, Clone)]
pub struct InstalledTheme {
    pub id: String,
    pub name: String,
    pub author: Option<String>,
    pub has_binary_assets: bool,
    pub dir: PathBuf,
    pub files: Vec<VerifiedFile>,
    pub theme: Value,
}

#[derive(Debug, Clone)]
pub struct VerifiedFile {
    pub name: String,
    pub len: usize,
    pub sha256: [u8; 32],
}

impl InstalledTheme {
    fn to_value(&self) -> Value {
        let mut out = json!({
            "dir": self.dir.to_string_lossy(),
            "files": self.files.iter().map(|f| json!({
                "len": f.len,
                "n": f.name,
                "sha256": hex_encode(&f.sha256),
            })).collect::<Vec<_>>(),
            "hasBinaryAssets": self.has_binary_assets,
            "id": self.id,
            "name": self.name,
            "theme": self.theme,
        });
        if let Some(a) = &self.author {
            out["author"] = json!(a);
        }
        out
    }
}

fn storage(e: std::io::Error) -> Error {
    Error::new(Code::Storage, e.to_string())
}

fn random_suffix() -> Result<String> {
    let mut bytes = [0u8; 8];
    crate::fill_random(&mut bytes)?;
    Ok(hex_encode(&bytes))
}

fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).map(|m| m.file_type().is_dir()).unwrap_or(false)
}

fn read_capped(path: &Path, cap: usize) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path).map_err(|_| Error::new(Code::Tampered, format!("missing {}", path.display())))?;
    if !meta.file_type().is_file() {
        return fail(Code::Tampered, format!("not a regular file: {}", path.display()));
    }
    if meta.len() > cap as u64 {
        return fail(Code::Tampered, format!("too long: {}", path.display()));
    }
    let mut data = Vec::with_capacity(meta.len() as usize);
    File::open(path).map_err(storage)?.take(cap as u64 + 1).read_to_end(&mut data).map_err(storage)?;
    if data.len() > cap {
        return fail(Code::Tampered, format!("too long: {}", path.display()));
    }
    Ok(data)
}

/// Streams a regular file's SHA-256 digest in caller-provided chunks (B-17) so large
/// assets (e.g. 32 MiB CJK fonts) never allocate a whole-file `Vec<u8>` during `verify_dir`.
fn hash_file_capped(path: &Path, expected_len: usize, buf: &mut [u8]) -> Result<[u8; 32]> {
    let meta = fs::symlink_metadata(path).map_err(|_| Error::new(Code::Tampered, format!("missing {}", path.display())))?;
    if !meta.file_type().is_file() {
        return fail(Code::Tampered, format!("not a regular file: {}", path.display()));
    }
    if meta.len() != expected_len as u64 {
        return fail(Code::Tampered, format!("length mismatch: {}", path.display()));
    }
    let mut file = File::open(path).map_err(storage)?;
    let mut hasher = Sha256::new();
    let mut total = 0usize;
    loop {
        let n = file.read(buf).map_err(storage)?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n);
        if total > expected_len {
            return fail(Code::Tampered, format!("too long: {}", path.display()));
        }
        hasher.update(&buf[..n]);
    }
    if total != expected_len {
        return fail(Code::Tampered, format!("length mismatch: {}", path.display()));
    }
    Ok(hasher.finalize().into())
}

fn write_synced(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = File::create(path).map_err(storage)?;
    file.write_all(data).map_err(storage)?;
    file.sync_all().map_err(storage)
}

/// Atomically exchanges two existing directory paths in place (B-16).
/// Returns `Ok(true)` if swapped atomically, `Ok(false)` if the OS/filesystem lacks
/// atomic exchange support and the caller must use the two-step fallback.
#[cfg(target_vendor = "apple")]
#[allow(unsafe_code)]
fn atomic_swap_dirs(a: &Path, b: &Path) -> std::io::Result<bool> {
    use std::ffi::{c_char, c_int, c_uint, CString};
    use std::os::unix::ffi::OsStrExt;
    const RENAME_SWAP: c_uint = 0x0000_0002;
    extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
    }
    let ca = CString::new(a.as_os_str().as_bytes())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "path contains NUL"))?;
    let cb = CString::new(b.as_os_str().as_bytes())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "path contains NUL"))?;
    // SAFETY: `ca` and `cb` are NUL-terminated C strings alive for the duration of the syscall.
    let rc = unsafe { renamex_np(ca.as_ptr(), cb.as_ptr(), RENAME_SWAP) };
    if rc == 0 {
        return Ok(true);
    }
    let err = std::io::Error::last_os_error();
    if matches!(err.raw_os_error(), Some(45 | 22 | 18)) {
        return Ok(false);
    }
    Err(err)
}

#[cfg(all(
    any(target_os = "linux", target_os = "android"),
    any(target_arch = "aarch64", target_arch = "riscv64", target_arch = "x86_64", target_arch = "arm", target_arch = "x86")
))]
#[allow(unsafe_code)]
fn atomic_swap_dirs(a: &Path, b: &Path) -> std::io::Result<bool> {
    use std::ffi::{c_char, c_int, c_long, c_uint, CString};
    use std::os::unix::ffi::OsStrExt;
    const AT_FDCWD: c_int = -100;
    const RENAME_EXCHANGE: c_uint = 2;
    #[cfg(any(target_arch = "aarch64", target_arch = "riscv64"))]
    const SYS_RENAMEAT2: c_long = 276;
    #[cfg(target_arch = "x86_64")]
    const SYS_RENAMEAT2: c_long = 316;
    #[cfg(target_arch = "arm")]
    const SYS_RENAMEAT2: c_long = 382;
    #[cfg(target_arch = "x86")]
    const SYS_RENAMEAT2: c_long = 353;
    extern "C" {
        fn syscall(num: c_long, ...) -> c_long;
    }
    let ca = CString::new(a.as_os_str().as_bytes())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "path contains NUL"))?;
    let cb = CString::new(b.as_os_str().as_bytes())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "path contains NUL"))?;
    // SAFETY: `ca` and `cb` are NUL-terminated C strings alive for the duration of the syscall.
    let rc = unsafe {
        syscall(SYS_RENAMEAT2, AT_FDCWD, ca.as_ptr(), AT_FDCWD, cb.as_ptr(), RENAME_EXCHANGE)
    };
    if rc == 0 {
        return Ok(true);
    }
    let err = std::io::Error::last_os_error();
    if matches!(err.raw_os_error(), Some(38 | 22 | 95 | 18)) {
        return Ok(false);
    }
    Err(err)
}

#[cfg(not(any(
    target_vendor = "apple",
    all(
        any(target_os = "linux", target_os = "android"),
        any(target_arch = "aarch64", target_arch = "riscv64", target_arch = "x86_64", target_arch = "arm", target_arch = "x86")
    )
)))]
fn atomic_swap_dirs(_a: &Path, _b: &Path) -> std::io::Result<bool> {
    Ok(false)
}

fn clean_temporaries(themes_dir: &Path) {
    if let Ok(listing) = fs::read_dir(themes_dir) {
        for entry in listing.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(TEMP_PREFIX) {
                let _ = fs::remove_dir_all(entry.path());
            } else if let Some(rest) = name.strip_prefix(OLD_PREFIX) {
                // Restore an orphaned `.old-<id>` theme if `<id>` is missing and intact (B-16).
                let id = rest.split('.').next().unwrap_or("");
                let target = themes_dir.join(id);
                if is_name(id)
                    && fs::symlink_metadata(&target).is_err()
                    && verify_dir(&entry.path(), id).is_ok()
                {
                    let _ = fs::rename(entry.path(), &target);
                } else {
                    let _ = fs::remove_dir_all(entry.path());
                }
            }
        }
    }
}

fn installed_ids(themes_dir: &Path) -> Result<Vec<String>> {
    let mut ids = Vec::new();
    let Ok(listing) = fs::read_dir(themes_dir) else {
        return Ok(ids);
    };
    for entry in listing {
        let entry = entry.map_err(storage)?;
        if let Some(name) = entry.file_name().to_str() {
            if is_name(name) && entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                ids.push(name.to_string());
            }
        }
    }
    ids.sort();
    Ok(ids)
}

fn build_integrity_json(id: &str, files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let list: Vec<Value> = files
        .iter()
        .map(|(n, d)| json!({"len": d.len(), "n": n, "sha256": hex_encode(&sha256(d))}))
        .collect();
    canonical_json(&json!({"files": list, "id": id, "schema": THEME_SCHEMA}))
}

/// Verifies an installed UGC theme directory against its `integrity.json`.
pub fn verify_dir(dir: &Path, id: &str) -> Result<InstalledTheme> {
    if !is_name(id) {
        return fail(Code::Argument, "theme id");
    }
    if !is_real_dir(dir) {
        return fail(Code::NotInstalled, id);
    }
    let integrity_bytes = read_capped(&dir.join(INTEGRITY_FILE), limits::MANIFEST)?;
    let integrity: Value = serde_json::from_slice(&integrity_bytes).map_err(|_| Error::new(Code::Tampered, INTEGRITY_FILE))?;
    if integrity.get("schema").and_then(Value::as_u64) != Some(THEME_SCHEMA)
        || integrity.get("id").and_then(Value::as_str) != Some(id)
    {
        return fail(Code::Tampered, "integrity metadata mismatch");
    }
    let file_arr = integrity
        .get("files")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty() && a.len() <= limits::FILE_COUNT)
        .ok_or_else(|| Error::new(Code::Tampered, "integrity files"))?;

    let mut expected_files = Vec::with_capacity(file_arr.len());
    let mut total_bytes = 0usize;
    for entry in file_arr {
        let name = entry.get("n").and_then(Value::as_str).ok_or_else(|| Error::new(Code::Tampered, "file name"))?;
        let Some((_, kind)) = ugc_file_name(name) else {
            return fail(Code::Tampered, format!("disallowed file {name:?}"));
        };
        if kind == FileKind::Json && name != "theme.json" {
            return fail(Code::Tampered, "unexpected json file");
        }
        let len = entry.get("len").and_then(Value::as_u64).ok_or_else(|| Error::new(Code::Tampered, "file len"))? as usize;
        let max_entry = if kind == FileKind::Font { MAX_FONT_BYTES } else { MAX_PRO_MEDIA_BYTES };
        if len > max_entry {
            return fail(Code::Tampered, "file too large");
        }
        total_bytes = total_bytes.saturating_add(len);
        if total_bytes > MAX_UGC_FILES_TOTAL {
            return fail(Code::Tampered, "theme total too large");
        }
        let digest = entry
            .get("sha256")
            .and_then(Value::as_str)
            .and_then(hex_array::<32>)
            .ok_or_else(|| Error::new(Code::Tampered, "file sha256"))?;
        expected_files.push(VerifiedFile { name: name.to_string(), len, sha256: digest });
    }

    // Refuse any extra, missing, or non-regular entries.
    let expected_count = expected_files.len() + 1;
    let mut seen = 0usize;
    for entry in fs::read_dir(dir).map_err(storage)? {
        let entry = entry.map_err(storage)?;
        seen += 1;
        let fname = entry.file_name();
        let fname = fname.to_str().unwrap_or("");
        let known = fname == INTEGRITY_FILE || expected_files.iter().any(|f| f.name == fname);
        if !known || !entry.file_type().map_err(storage)?.is_file() {
            return fail(Code::Tampered, format!("unexpected entry {fname:?}"));
        }
        if seen > expected_count {
            return fail(Code::Tampered, "extra files");
        }
    }
    if seen != expected_count {
        return fail(Code::Tampered, "missing files");
    }

    let mut theme_bytes = Vec::new();
    let mut hash_buf: Option<Vec<u8>> = None;
    for f in &expected_files {
        let path = dir.join(&f.name);
        if f.name == "theme.json" {
            let data = read_capped(&path, f.len)?;
            if data.len() != f.len || sha256(&data) != f.sha256 {
                return fail(Code::Tampered, f.name.clone());
            }
            theme_bytes = data;
        } else {
            let buf = hash_buf.get_or_insert_with(|| vec![0u8; 64 * 1024]);
            let digest = hash_file_capped(&path, f.len, buf)?;
            if digest != f.sha256 {
                return fail(Code::Tampered, f.name.clone());
            }
        }
    }
    if theme_bytes.is_empty() {
        return fail(Code::Tampered, "missing theme.json");
    }
    let mut theme: Value = serde_json::from_slice(&theme_bytes).map_err(|_| Error::new(Code::Tampered, "theme.json"))?;
    let meta = theme.get("meta").and_then(Value::as_object).ok_or_else(|| Error::new(Code::Tampered, "meta"))?;
    if meta.get("id").and_then(Value::as_str) != Some(id) {
        return fail(Code::Tampered, "theme id mismatch");
    }
    drop_flags(&mut theme);
    let meta = &theme["meta"];
    let name = meta.get("name").and_then(Value::as_str).unwrap_or(id).to_string();
    let author = meta.get("author").and_then(Value::as_str).map(ToString::to_string);
    let has_binary_assets = expected_files.iter().any(|f| f.name != "theme.json");
    Ok(InstalledTheme {
        id: id.to_string(),
        name,
        author,
        has_binary_assets,
        dir: dir.to_path_buf(),
        files: expected_files,
        theme,
    })
}

/// The name an installed theme shows when its own name holds a flag (the neutral name sharing uses).
const FLAGGED_NAME: &str = "自訂主題";

/// Themes installed before the flag rule ([`meowpuut_flags`]) can hold a flag in what the
/// keyboard and the theme list show. The theme [`verify_dir`] returns drops it, the same way the
/// lenient import drops a mark it refuses: a quick mark or key label holding a flag goes, a flagged
/// `meta.name` becomes [`FLAGGED_NAME`] and a flagged `meta.author` goes (it is optional). The
/// files and their hashes stay as installed.
fn drop_flags(theme: &mut Value) {
    if let Some(marks) = theme.pointer_mut("/layout/quickMarks").and_then(Value::as_array_mut) {
        marks.retain(|mark| !mark.as_str().is_some_and(contains_flag));
    }
    if let Some(keycap) = theme.get_mut("keycap").and_then(Value::as_object_mut) {
        let mut emptied = false;
        if let Some(overrides) = keycap.get_mut("overrides").and_then(Value::as_object_mut) {
            // An override must set something (ugc_schema), so one left empty goes with its label.
            let before = overrides.len();
            overrides.retain(|_, entry| {
                let Some(entry) = entry.as_object_mut() else { return true };
                if !entry.get("label").and_then(Value::as_str).is_some_and(contains_flag) {
                    return true;
                }
                entry.remove("label");
                !entry.is_empty()
            });
            emptied = before > 0 && overrides.is_empty();
        }
        if emptied {
            keycap.remove("overrides");
        }
    }
    if let Some(meta) = theme.get_mut("meta").and_then(Value::as_object_mut) {
        if meta.get("name").and_then(Value::as_str).is_some_and(contains_flag) {
            meta.insert("name".into(), json!(FLAGGED_NAME));
        }
        if meta.get("author").and_then(Value::as_str).is_some_and(contains_flag) {
            meta.remove("author");
        }
    }
}

/// Verifies an installed UGC theme by ID inside `themes_dir`.
pub fn verify_installed(themes_dir: &Path, id: &str) -> Result<InstalledTheme> {
    if !is_name(id) {
        return fail(Code::Argument, "theme id");
    }
    verify_dir(&themes_dir.join(id), id)
}

/// Installs a validated [`RewrittenTheme`] atomically into `<themes_dir>/<id>/`.
/// When `result_cap` is smaller than the serialized result JSON (+ NUL), nothing is installed
/// and [`Code::Buffer`] is returned.
pub fn install_rewritten_capped(
    rewritten: &RewrittenTheme,
    themes_dir: &Path,
    result_cap: usize,
) -> Result<(InstalledTheme, String)> {
    fs::create_dir_all(themes_dir).map_err(storage)?;
    clean_temporaries(themes_dir);

    let others = installed_ids(themes_dir)?.into_iter().filter(|other| *other != rewritten.id).count();
    if others >= MAX_UGC_INSTALLED {
        return fail(Code::TooManySkins, format!("{others} themes installed"));
    }
    let final_dir = themes_dir.join(&rewritten.id);
    if final_dir.exists() && !is_real_dir(&final_dir) {
        return fail(Code::Storage, "theme folder is not a directory");
    }

    let temp = themes_dir.join(format!("{TEMP_PREFIX}{}", random_suffix()?));
    let outcome = (|| {
        fs::create_dir(&temp).map_err(storage)?;
        for (name, data) in &rewritten.files {
            write_synced(&temp.join(name), data)?;
        }
        write_synced(&temp.join(INTEGRITY_FILE), &build_integrity_json(&rewritten.id, &rewritten.files))?;
        let mut installed = verify_dir(&temp, &rewritten.id)?;
        installed.dir = final_dir.clone();
        let summary_json = installed_with_warnings_json(&installed, &rewritten.warnings);
        if summary_json.len() + 1 > result_cap {
            return fail(Code::Buffer, "result");
        }

        if fs::symlink_metadata(&final_dir).is_ok() {
            if atomic_swap_dirs(&temp, &final_dir).map_err(storage)? {
                let _ = fs::remove_dir_all(&temp);
            } else {
                let old = themes_dir.join(format!("{OLD_PREFIX}{}", rewritten.id));
                if fs::symlink_metadata(&old).is_ok() {
                    let _ = fs::remove_dir_all(&old);
                }
                fs::rename(&final_dir, &old).map_err(storage)?;
                if let Err(e) = fs::rename(&temp, &final_dir) {
                    let _ = fs::rename(&old, &final_dir);
                    return Err(storage(e));
                }
                let _ = fs::remove_dir_all(&old);
            }
        } else {
            fs::rename(&temp, &final_dir).map_err(storage)?;
        }
        if let Ok(d) = File::open(themes_dir) {
            let _ = d.sync_all();
        }
        Ok((installed, summary_json))
    })();
    if outcome.is_err() {
        let _ = fs::remove_dir_all(&temp);
    }
    outcome
}

/// Installs a validated [`RewrittenTheme`] atomically into `<themes_dir>/<id>/`.
pub fn install_rewritten(rewritten: &RewrittenTheme, themes_dir: &Path) -> Result<InstalledTheme> {
    install_rewritten_capped(rewritten, themes_dir, usize::MAX).map(|(inst, _)| inst)
}

fn installed_with_warnings_json(installed: &InstalledTheme, warnings: &[String]) -> String {
    let mut v = installed.to_value();
    if let Some(m) = v.as_object_mut() {
        m.insert("warnings".into(), json!(warnings));
    }
    String::from_utf8(canonical_json(&v)).unwrap_or_default()
}

/// Validates a parameter-only `theme.json` and returns canonical `{"theme":{…},"warnings":[…]}`.
pub fn validate_json_summary(theme_json: &[u8]) -> Result<String> {
    let rewritten = ugc_schema::validate_and_rewrite(theme_json, &[])?;
    rewritten_preview_json(&rewritten)
}

/// Decodes an `MPT2-...` share code and returns canonical `{"theme":{…},"warnings":[…]}`.
pub fn decode_code_summary(code: &str) -> Result<String> {
    let rewritten = decode_share_code(code)?;
    rewritten_preview_json(&rewritten)
}

fn rewritten_preview_json(rewritten: &RewrittenTheme) -> Result<String> {
    let raw = rewritten
        .files
        .iter()
        .find(|(n, _)| n == "theme.json")
        .map(|(_, d)| d.as_slice())
        .ok_or_else(|| Error::from(Code::Internal))?;
    let theme: Value = serde_json::from_slice(raw).map_err(|_| Error::from(Code::Internal))?;
    let out = json!({"theme": theme, "warnings": rewritten.warnings});
    String::from_utf8(canonical_json(&out)).map_err(|_| Error::from(Code::Internal))
}

/// Strips all user-authored text (`meta.name`, `meta.author`, `meta.id`) and all user-supplied
/// binary media (`surface.background`, `assets.spaceMark`, `assets.sounds`, `assets.edge`) from
/// `theme.json`, replacing metadata with deterministic neutral placeholders derived purely from
/// the visual design parameters (`shared_<hash8>` / `自訂主題 #<HASH4>`).
///
/// This structurally decouples theme sharing from any user-generated text, images, or audio.
/// Returns `(canonical_json_bytes, had_media_refs)`.
fn anonymize_for_sharing(theme_json: &[u8]) -> Result<(Vec<u8>, bool)> {
    let mut theme: Value = serde_json::from_slice(theme_json).map_err(|e| Error::new(Code::Manifest, e.to_string()))?;
    let mut had_media = false;
    if let Some(surf) = theme.get_mut("surface").and_then(Value::as_object_mut) {
        if surf.remove("background").is_some_and(|v| !v.is_null()) {
            had_media = true;
        }
    }
    if let Some(assets) = theme.get_mut("assets").and_then(Value::as_object_mut) {
        for key in ["spaceMark", "leftEnd", "rightEnd", "sounds", "edge", "keycapSkin", "font", "motionBg", "customShader"] {
            if assets.remove(key).is_some_and(|v| !v.is_null()) {
                had_media = true;
            }
        }
        if let Some(cats) = assets.get_mut("cats").and_then(Value::as_object_mut) {
            if cats.remove("sprites").is_some_and(|v| !v.is_null()) {
                had_media = true;
            }
        }
        if assets.is_empty() {
            if let Some(root) = theme.as_object_mut() {
                root.remove("assets");
            }
        }
    }
    // Strip all custom per-key text labels (`keycap.overrides.*.label`) so custom keycap text
    // stays strictly local-only and zero user-authored text ever leaves the device on share.
    if let Some(kc) = theme.get_mut("keycap").and_then(Value::as_object_mut) {
        let mut remove_overrides = false;
        if let Some(ov) = kc.get_mut("overrides").and_then(Value::as_object_mut) {
            ov.retain(|_, entry| {
                if let Some(obj) = entry.as_object_mut() {
                    obj.remove("label");
                    !obj.is_empty()
                } else {
                    false
                }
            });
            if ov.is_empty() {
                remove_overrides = true;
            }
        }
        if remove_overrides {
            kc.remove("overrides");
        }
    }
    if let Some(meta) = theme.get_mut("meta").and_then(Value::as_object_mut) {
        meta.remove("author");
        meta.insert("id".into(), json!("shared_placeholder"));
        meta.insert("name".into(), json!("自訂主題"));
    }
    let (id, name) = neutral_meta(&canonical_json(&theme));
    if let Some(meta) = theme.get_mut("meta").and_then(Value::as_object_mut) {
        meta.insert("id".into(), json!(id));
        meta.insert("name".into(), json!(name));
    }
    Ok((canonical_json(&theme), had_media))
}

/// The id and the name of an imported theme nobody named, from the hash of what it is made from.
fn neutral_meta(of: &[u8]) -> (String, String) {
    let hex = hex_encode(&sha256(of));
    (format!("shared_{}", &hex[..8]), neutral_name(&hex[..4]))
}

fn neutral_name(hash4: &str) -> String {
    format!("自訂主題 #{}", hash4.to_ascii_uppercase())
}

/// The canonical `theme.json` of a validated theme.
fn theme_json_of(theme: &RewrittenTheme) -> Result<&[u8]> {
    theme.files.iter().find(|(n, _)| n == "theme.json").map(|(_, d)| d.as_slice()).ok_or_else(|| Error::from(Code::Internal))
}

/// An installed theme as [`import_slot`] compares an import with it.
#[derive(Debug, Clone, Copy)]
pub struct InstalledCopy<'a> {
    pub id: &'a str,
    /// Its `theme.json`, as it is in its folder.
    pub theme_json: &'a str,
    /// The `@meow` program the host keeps beside it (its source, or its key rules).
    pub program: Option<&'a str>,
}

/// Where an import goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSlot {
    pub id: String,
    pub name: String,
    /// The `theme.json` the install writes, carrying `id` and `name`.
    pub theme_json: String,
    /// The theme `id` is installed and is exactly what this import would write: there is nothing to install.
    pub reuse: bool,
}

/// Where `import` is installed so that it never replaces a theme that is not exactly itself. Its own id is a hash of the
/// design, so a copy the user has since renamed or edited (or given key rules, which no hash covers) still holds it: the
/// import then takes the next free id derived from the same design. `name` is the name a theme the app ships goes by;
/// `program` is what the host will keep beside the theme.
pub fn import_slot(import: &RewrittenTheme, name: Option<&str>, program: Option<&str>, installed: &[InstalledCopy<'_>]) -> Result<ImportSlot> {
    let own = theme_json_of(import)?;
    let mut theme: Value = serde_json::from_slice(own).map_err(|_| Error::from(Code::Internal))?;
    if let Some(name) = name {
        theme["meta"]["name"] = json!(name);
        // The name goes through the install's own rules.
        ugc_schema::validate_and_rewrite(&canonical_json(&theme), &[])?;
    }
    // A theme nobody named is told apart from its copies by the hash in its name.
    let hash4 = import.id.strip_prefix("shared_").and_then(|h| h.get(..4));
    let unnamed = name.is_none() && hash4.is_some_and(|h| import.name == neutral_name(h));
    let mut free = None;
    for n in 0..=installed.len() {
        if n > 0 {
            let (id, neutral) = neutral_meta(&[own, b" copy ", n.to_string().as_bytes()].concat());
            theme["meta"]["id"] = json!(id);
            if unnamed {
                theme["meta"]["name"] = json!(neutral);
            }
        }
        let meta = |key: &str| theme["meta"][key].as_str().unwrap_or_default().to_string();
        let slot = ImportSlot {
            id: meta("id"),
            name: meta("name"),
            theme_json: String::from_utf8(canonical_json(&theme)).map_err(|_| Error::from(Code::Internal))?,
            reuse: false,
        };
        match installed.iter().find(|i| i.id == slot.id) {
            Some(i) if i.theme_json == slot.theme_json && i.program == program => return Ok(ImportSlot { reuse: true, ..slot }),
            Some(_) => {}
            // Not taken at once: a later id can hold the untouched copy.
            None => free = free.or(Some(slot)),
        }
    }
    free.ok_or_else(|| Error::from(Code::Internal))
}

/// Validates and installs a shared `.mptheme` package in strict zero-text, zero-media mode:
/// sender text (`meta.name`, `meta.author`, `meta.id`) is replaced by deterministic neutral
/// placeholders and all embedded images/audio are stripped.
pub fn install_package_capped(package: &[u8], themes_dir: &Path, result_cap: usize) -> Result<String> {
    install_package_strip_background_capped(package, themes_dir, result_cap)
}

/// Validates and inspects an `.mptheme` package WITHOUT installing it (reports whether
/// the archive contains binary media that will be stripped on import).
pub fn inspect_package_summary(package: &[u8]) -> Result<String> {
    let rewritten = unpack_theme(package)?;
    let raw = rewritten
        .files
        .iter()
        .find(|(n, _)| n == "theme.json")
        .map(|(_, d)| d.as_slice())
        .ok_or_else(|| Error::from(Code::Internal))?;
    let theme: Value = serde_json::from_slice(raw).map_err(|_| Error::from(Code::Internal))?;
    let has_background = theme
        .get("surface")
        .and_then(|s| s.get("background"))
        .is_some_and(|v| !v.is_null());
    let (anon_bytes, _) = anonymize_for_sharing(raw)?;
    let anon_theme: Value = serde_json::from_slice(&anon_bytes).map_err(|_| Error::from(Code::Internal))?;
    let anon_id = anon_theme["meta"]["id"].as_str().unwrap_or("shared_theme");
    let anon_name = anon_theme["meta"]["name"].as_str().unwrap_or("自訂主題");
    let out = json!({
        "hasBackground": has_background,
        "hasBinaryAssets": rewritten.has_binary_assets,
        "id": anon_id,
        "name": anon_name,
        "theme": anon_theme,
        "warnings": rewritten.warnings,
    });
    String::from_utf8(canonical_json(&out)).map_err(|_| Error::from(Code::Internal))
}

/// Installs an `.mptheme` package in strict zero-text, zero-media mode: strips all sender text
/// and embedded photos/audio so external packages can never deliver NSFW images, audio, or text.
pub fn install_package_strip_background_capped(package: &[u8], themes_dir: &Path, result_cap: usize) -> Result<String> {
    let unpacked = unpack_theme(package)?;
    let raw = unpacked
        .files
        .iter()
        .find(|(n, _)| n == "theme.json")
        .map(|(_, d)| d.as_slice())
        .ok_or_else(|| Error::from(Code::Internal))?;
    let (anon_json, had_media) = anonymize_for_sharing(raw)?;
    let mut rewritten = ugc_schema::validate_and_rewrite(&anon_json, &[])?;
    if had_media || unpacked.has_binary_assets {
        rewritten.warnings.push("imported_media_stripped_for_safety".into());
    }
    let (_, summary) = install_rewritten_capped(&rewritten, themes_dir, result_cap)?;
    Ok(summary)
}

/// Extracts and validates (including safety filters) an external-AI-generated theme in any
/// supported text format: `@meow 2.1` declarative script, `MPT2-...` share code, or Schema v2.1
/// JSON (tolerating Markdown ``` fences and brief surrounding text).
pub fn read_ai_text(raw_text: &str) -> Result<RewrittenTheme> {
    if raw_text.len() > limits::MANIFEST {
        return fail(Code::TooLarge, "AI theme text");
    }
    if ugc_dsl::looks_like_meow_script(raw_text) {
        decode_meow_script(raw_text)
    } else if raw_text.contains(SHARE_CODE_PREFIX) {
        decode_share_code(raw_text)
    } else {
        let json_slice = extract_json_from_ai_text(raw_text)?;
        let mut parsed: Value = serde_json::from_str(json_slice).map_err(|e| Error::new(Code::Malformed, format!("AI JSON: {e}")))?;
        crate::ugc_normalize::reject_signed_skin_manifest(&parsed)?;
        crate::ugc_normalize::normalize_lenient_theme(&mut parsed);
        ugc_schema::validate_and_rewrite(&canonical_json(&parsed), &[])
    }
}

/// Extracts, validates (including safety filters), and installs an external-AI-generated
/// theme in any supported text format: `@meow 2.1` declarative script, `MPT2-...` share code,
/// or Schema v2.1 JSON (tolerating Markdown ``` fences and brief surrounding text).
pub fn import_ai_text_capped(raw_text: &str, themes_dir: &Path, result_cap: usize) -> Result<String> {
    let rewritten = read_ai_text(raw_text)?;
    let (_, summary) = install_rewritten_capped(&rewritten, themes_dir, result_cap)?;
    Ok(summary)
}

/// Validates and installs an `.mptheme` package, returning canonical JSON metadata.
pub fn install_package(package: &[u8], themes_dir: &Path) -> Result<String> {
    install_package_capped(package, themes_dir, usize::MAX)
}

/// Decodes and installs an `MPT2-...` share code, returning canonical JSON metadata.
pub fn install_code_capped(code: &str, themes_dir: &Path, result_cap: usize) -> Result<String> {
    let rewritten = decode_share_code(code)?;
    let (_, summary) = install_rewritten_capped(&rewritten, themes_dir, result_cap)?;
    Ok(summary)
}

/// Decodes and installs an `MPT2-...` share code, returning canonical JSON metadata.
pub fn install_code(code: &str, themes_dir: &Path) -> Result<String> {
    install_code_capped(code, themes_dir, usize::MAX)
}

/// Validates and installs a staged theme directory (`theme.json` + optional PNG/WAV assets)
/// into `<themes_dir>/<id>/`, sanitizing all assets and writing `integrity.json`.
pub fn install_dir_capped(stage_dir: &Path, themes_dir: &Path, result_cap: usize) -> Result<String> {
    if !is_real_dir(stage_dir) {
        return fail(Code::Argument, "stage_dir is not a directory");
    }
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total_bytes = 0usize;
    for entry in fs::read_dir(stage_dir).map_err(storage)? {
        let entry = entry.map_err(storage)?;
        if entries.len() >= limits::FILE_COUNT {
            return fail(Code::TooLarge, "too many staged files");
        }
        if !entry.file_type().map_err(storage)?.is_file() {
            return fail(Code::Archive, "stage_dir contains non-regular file");
        }
        let fname = entry
            .file_name()
            .into_string()
            .map_err(|_| Error::new(Code::Archive, "non-UTF-8 staged file name"))?;
        let Some((_, kind)) = ugc_file_name(&fname) else {
            return fail(Code::Archive, format!("disallowed staged file {fname:?}"));
        };
        if kind == FileKind::Json && fname != "theme.json" {
            return fail(Code::Archive, "only theme.json may be JSON");
        }
        let cap = match kind {
            FileKind::Json => limits::MANIFEST,
            FileKind::Font => MAX_FONT_BYTES,
            _ => MAX_PRO_MEDIA_BYTES,
        };
        let data = read_capped(&entry.path(), cap)?;
        total_bytes = total_bytes.saturating_add(data.len());
        if total_bytes > MAX_UGC_FILES_TOTAL {
            return fail(Code::TooLarge, "staged theme total size");
        }
        entries.push((fname, data));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let mut theme_json: Option<&[u8]> = None;
    let mut assets: Vec<(&str, &[u8])> = Vec::new();
    for (name, data) in &entries {
        if name == "theme.json" {
            theme_json = Some(data.as_slice());
        } else {
            assets.push((name.as_str(), data.as_slice()));
        }
    }
    let Some(theme_json) = theme_json else {
        return fail(Code::Archive, "missing theme.json in stage_dir");
    };
    let rewritten = ugc_schema::validate_and_rewrite(theme_json, &assets)?;
    let (_, summary) = install_rewritten_capped(&rewritten, themes_dir, result_cap)?;
    Ok(summary)
}

/// Validates and installs a staged theme directory into `<themes_dir>/<id>/`.
pub fn install_dir(stage_dir: &Path, themes_dir: &Path) -> Result<String> {
    install_dir_capped(stage_dir, themes_dir, usize::MAX)
}

/// Exports a verified installed UGC theme into a shareable pure-code `.mptheme` package.
/// All personal photos and audio remain strictly local-only and are stripped before export.
pub fn export_installed(themes_dir: &Path, id: &str) -> Result<Vec<u8>> {
    let installed = verify_installed(themes_dir, id)?;
    // The verified theme, not the file again: a theme installed before the flag rule exports
    // without its flags (verify_dir dropped them) instead of failing validation in pack_theme.
    let (pure_code_json, _) = anonymize_for_sharing(&canonical_json(&installed.theme))?;
    let (package, _) = pack_theme(&pure_code_json, &[])?;
    Ok(package)
}

/// Verifies an installed UGC theme and returns canonical JSON metadata + manifest.
pub fn verify_installed_json(themes_dir: &Path, id: &str) -> Result<String> {
    let installed = verify_installed(themes_dir, id)?;
    Ok(String::from_utf8(canonical_json(&installed.to_value())).unwrap_or_default())
}

/// Lists all installed UGC themes under `themes_dir` as canonical JSON `{"themes":[...]}`.
pub fn list_installed_json(themes_dir: &Path) -> Result<String> {
    let mut rows = Vec::new();
    for id in installed_ids(themes_dir)? {
        if rows.len() >= 64 {
            break;
        }
        rows.push(match verify_dir(&themes_dir.join(&id), &id) {
            Ok(inst) => {
                let mut v = json!({
                    "dir": inst.dir.to_string_lossy(),
                    "hasBinaryAssets": inst.has_binary_assets,
                    "id": inst.id,
                    "name": inst.name,
                    "ok": true,
                });
                if let Some(a) = &inst.author {
                    v["author"] = json!(a);
                }
                v
            }
            Err(e) => json!({"error": e.code.number(), "id": id, "ok": false}),
        });
    }
    Ok(String::from_utf8(canonical_json(&json!({"themes": rows}))).unwrap_or_default())
}

/// Removes an installed UGC theme directory.
pub fn remove_installed(themes_dir: &Path, id: &str) -> Result<()> {
    if !is_name(id) {
        return fail(Code::Argument, "theme id");
    }
    let dir = themes_dir.join(id);
    match fs::symlink_metadata(&dir) {
        Err(_) => fail(Code::NotInstalled, id),
        Ok(m) if m.file_type().is_dir() => fs::remove_dir_all(&dir).map_err(storage),
        Ok(_) => fs::remove_file(&dir).map_err(storage),
    }
}
