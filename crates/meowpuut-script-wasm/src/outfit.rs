#![forbid(unsafe_code)]
//! The result document of `mew_outfit_compile` (OUTFITS §1.4): the `MOF1`
//! record of a `pet.outfit` source, byte for byte what the apps' native
//! `mpl_outfit_compile` writes, or why there is none.

use meowpuut_script::outfit::gar;
use meowpuut_script::ParamOverrides;
use serde::Serialize;

use crate::run::{diagnostics, DiagnosticOut};

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct OutfitResult {
    /// The record as lowercase hex; `null` when the source has errors.
    pub mof1: Option<String>,
    /// As in the playground document: errors and warnings in source order,
    /// then notes.
    pub diagnostics: Vec<DiagnosticOut>,
}

/// `None` when `gars` is not a run of `MGI1` records (the baked garments the
/// caller has).
pub fn outfit(source: &str, gars: &[u8]) -> Option<OutfitResult> {
    let gars = gar::parse(gars).ok()?;
    Some(match meowpuut_script::compile_outfit(source, &ParamOverrides::default(), &gars) {
        Ok(out) => OutfitResult {
            mof1: Some(out.value.iter().map(|b| format!("{b:02x}")).collect()),
            diagnostics: diagnostics(&out.report, source),
        },
        Err(report) => OutfitResult { mof1: None, diagnostics: diagnostics(&report, source) },
    })
}
