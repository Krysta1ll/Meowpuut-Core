#![forbid(unsafe_code)]
//! `mew_thm_build`: the `THM1` of a keyboard theme, built by the very function the apps call
//! (`meowpuut_kdl::builder::compile_thm`, the core of `mkd_thm_compile`). The page gets the
//! byte count and SHA-256 rather than the bytes: the site's parity check compares the hash with
//! the native build's (W1), and the preview itself runs through `mew_kdl_build`.
//!
//! Request: the Mew source and the params object (JSON text, as `mew_import_theme` takes it).

use crate::run::{diagnostics, DiagnosticOut};
use meowpuut_kdl::builder::{compile_thm, params_from_json, ThmCompileError, ThmCompileOptions};
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Serialize, Debug, Default)]
pub struct ThmOut {
    pub ok: bool,
    /// Length of the `THM1` in bytes; 0 when the build failed.
    pub bytes: usize,
    /// Lower-case hex SHA-256 of the `THM1`.
    pub sha256: Option<String>,
    /// Settings valid in Mew that the keyboard does not draw yet (`W-KDL-002`), one expanded line each.
    pub undrawn: Vec<String>,
    /// Script diagnostics with places, when the front end rejected the source.
    pub diagnostics: Vec<DiagnosticOut>,
    /// Every other failure, as `{code, message}` (the apps' `mkd_thm_compile` diagnostics report).
    pub failures: Vec<Failure>,
    /// Set only when the request itself is wrong (params are not a JSON object of overrides).
    pub error: Option<String>,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Failure {
    pub code: String,
    pub message: String,
}

pub fn build(source: &str, params_json: &[u8]) -> ThmOut {
    let Some(params) = params_from_json(params_json) else {
        return ThmOut { error: Some("params are not a JSON object of overrides".to_string()), ..ThmOut::default() };
    };
    let mut out = ThmOut::default();
    match compile_thm(source, &params, ThmCompileOptions::default()) {
        Ok(c) => {
            out.ok = true;
            out.bytes = c.bytes.len();
            out.sha256 = Some(Sha256::digest(&c.bytes).iter().map(|b| format!("{b:02x}")).collect());
            out.undrawn = c.undrawn.into_iter().map(|u| u.line).collect();
        }
        Err(ThmCompileError::Script(report)) => out.diagnostics = diagnostics(&report, source),
        Err(e) => {
            let f = e.failure().expect("only a script failure has no coded line");
            let message = f.line.map_or(f.message.clone(), |line| format!("line {line}: {}", f.message));
            out.failures.push(Failure { code: f.code, message });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_builtin_and_is_deterministic() {
        let src = include_str!("../../../skins/builtin/centenary.meow");
        let (a, b) = (build(src, b"{}"), build(src, b"{}"));
        assert!(a.ok, "{:?}", (&a.diagnostics, &a.failures));
        assert_eq!(a.sha256.as_deref().map(str::len), Some(64));
        assert_eq!((a.bytes, a.sha256), (b.bytes, b.sha256));
    }

    #[test]
    fn a_rejected_source_reports_diagnostics_not_a_hash() {
        let out = build("@meow 8.0 for keyboard.theme\nsurface {", b"{}");
        assert!(!out.ok && out.sha256.is_none() && !out.diagnostics.is_empty());
        assert!(build("x", b"[1]").error.is_some());
    }
}
