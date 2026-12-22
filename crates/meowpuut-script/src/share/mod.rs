//! The two hash inputs of a shared script (`CONTENT_SAFETY.md` §5.2,
//! `SR-08(b)`): the canonical source behind `content_hash` and the
//! normalised structure stream behind `struct_hash`.
//!
//! This crate stays dependency-free, so it produces the byte streams only;
//! `meowpuut-skin::share` hashes them (SHA-256 with the domain prefixes) and
//! signs envelopes. Both sides run the same code on the server and on every
//! device.

mod structure;

use crate::report::Report;
use crate::route::Route;

pub use structure::{is_nontrivial, structure_stream};

/// What a script contributes to its share hashes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareForms {
    /// `@meow 8.x`: the output of [`crate::format`]. `2.1`–`6.x`: every line
    /// without its comment, blanks collapsed, empty lines dropped.
    pub canonical: String,
    /// The normalised AST stream; `None` for a legacy script and for a
    /// trivial (palette-only) `8.x` script (§5.2 anti-false-positive rule).
    pub structure: Option<Vec<u8>>,
}

/// The canonical source and the structure stream of one script.
///
/// `Err` carries the report when the input is neither a legacy script nor an
/// `8.x` script that parses; such an input cannot be shared.
pub fn share_forms(source: &str) -> Result<ShareForms, Box<Report>> {
    let parsed = crate::parse(source);
    let route = parsed.report.routing.as_ref().map(|r| r.route);
    match route {
        Some(Route::Legacy(_)) => Ok(ShareForms { canonical: legacy_canonical(source), structure: None }),
        Some(Route::New) => {
            let canonical = crate::format(source)?.value;
            // The formatter's output always parses again; the stream is
            // computed on that tree so its spans index `canonical`.
            let reparsed = crate::parse(&canonical);
            let Some(file) = reparsed.file else {
                return Err(Box::new(reparsed.report));
            };
            let structure = structure_stream(&file, &canonical);
            Ok(ShareForms { canonical, structure })
        }
        _ => Err(Box::new(parsed.report)),
    }
}

/// `2.1`–`6.x`: comments removed with the legacy parser's rule, runs of
/// blanks collapsed to one space, lines trimmed, empty lines dropped.
fn legacy_canonical(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    for line in source.lines() {
        let code = crate::parse::strip_decl_comment(line);
        let mut words = code.split_whitespace().peekable();
        if words.peek().is_none() {
            continue;
        }
        for (i, word) in words.enumerate() {
            if i > 0 {
                out.push(' ');
            }
            out.push_str(word);
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests;
