#![forbid(unsafe_code)]
//! The result document of `mew_garment_bake` (OUTFITS §2): the `MGA1` asset
//! of a `pet.pattern` source on the cats' `MGB1` body packs, byte for byte
//! what the apps' native `mpl_garment_bake` writes, or why there is none.

use std::sync::atomic::{AtomicBool, Ordering};

use meowpuut_garment::{bake, body, info_bytes, Failure};
use meowpuut_script::ParamOverrides;
use serde::Serialize;

use crate::run::{diagnostics, DiagnosticOut};

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct GarmentResult {
    /// As in the playground document: errors and warnings in source order,
    /// then notes.
    pub diagnostics: Vec<DiagnosticOut>,
    #[serde(flatten)]
    pub outcome: Outcome,
}

/// `status` names the variant.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    /// Lowercase hex; `id` is the `gar:<id>` (the last 32 bytes of `mga1`).
    Baked { mga1: String, mgi1: String, id: String },
    /// The source does not evaluate: see `diagnostics`.
    Source,
    /// `code` is `E-BAKE-00n`, `title` the short label the apps show.
    Bake { code: &'static str, title: &'static str, cat: &'static str, message: String, hint: String },
    /// The packs are not `MGB1` of the version the baker reads, or miss a cat.
    Bodies { message: &'static str },
    Cancelled,
}

/// Bakes `source` on `bodies`, each `MGB1` pack as a `u32` little-endian
/// length and its bytes, on one thread. `progress` gets 0..1 and returns
/// `true` to cancel. `None` when `bodies` is not such a run.
pub fn garment(source: &str, bodies: &[u8], mut progress: impl FnMut(f32) -> bool + Send) -> Option<GarmentResult> {
    let packs = frames(bodies)?;
    // Cut to the packs' measurements; with a pack that does not parse, only
    // the source's structure is checked.
    let parsed = packs.iter().map(|p| body::parse(p)).collect::<Result<Vec<_>, _>>();
    let measures: Vec<_> = parsed.as_ref().map_or(Vec::new(), |b| b.iter().map(|b| b.measures()).collect());
    let evaluated = match meowpuut_script::evaluate_pattern(source, &ParamOverrides::default(), &measures) {
        Ok(out) => out,
        Err(report) => {
            return Some(GarmentResult { diagnostics: diagnostics(&report, source), outcome: Outcome::Source })
        }
    };
    let outcome = match parsed {
        Err(message) => Outcome::Bodies { message },
        Ok(bodies) => {
            let cancel = AtomicBool::new(false);
            let mut tick = |f| {
                if progress(f) {
                    cancel.store(true, Ordering::Relaxed);
                }
            };
            match bake(source, &evaluated.value, &bodies, None, &mut tick, &cancel) {
                Ok(baked) => {
                    Outcome::Baked { mga1: hex(&baked.mga1), mgi1: hex(&info_bytes(&baked)), id: hex(&baked.id) }
                }
                Err(Failure::Bake(e)) => Outcome::Bake {
                    code: e.code.id(),
                    title: e.code.title(),
                    cat: e.cat.name(),
                    message: e.message,
                    hint: e.hint,
                },
                Err(Failure::Bodies(message)) => Outcome::Bodies { message },
                Err(Failure::Cancelled) => Outcome::Cancelled,
            }
        }
    };
    Some(GarmentResult { diagnostics: diagnostics(&evaluated.report, source), outcome })
}

fn frames(mut bytes: &[u8]) -> Option<Vec<&[u8]>> {
    let mut packs = Vec::new();
    while let Some((n, rest)) = bytes.split_first_chunk::<4>() {
        let (pack, rest) = rest.split_at_checked(u32::from_le_bytes(*n) as usize)?;
        packs.push(pack);
        bytes = rest;
    }
    bytes.is_empty().then_some(packs)
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(DIGITS[usize::from(b >> 4)] as char);
        out.push(DIGITS[usize::from(b & 15)] as char);
    }
    out
}
