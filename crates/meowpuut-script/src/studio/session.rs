//! The editing session (CORE_API C1) and diagnostics with repairs (C6).
//!
//! A session owns one draft: the last source that compiled, the text the
//! recipe was imported as (for 配/改), and an undo stack of inverse patches.
//! The text box may hold a broken draft; the preview stays on the last good
//! source and says so (`SetSource::accepted == false`). Nothing is half applied.

use super::edit::{apply, Applied, Edit, EditError};
use super::lines::{apply_patches, Patch};
use super::parts::{changed_ranges, source_map, SourceSpan};
use crate::diag::Diagnostic;
use crate::report::Report;
use crate::span::{LineIndex, Span};

/// A diagnostic placed for an editor, with the repair the front end offers.
#[derive(Clone, Debug)]
pub struct Fixed {
    pub code: String,
    pub error: bool,
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    pub span: Span,
    pub message: String,
    pub expected: Option<String>,
    /// The "是不是『…』？" of the prototype.
    pub did_you_mean: Option<String>,
    pub fix: Option<String>,
    /// Text a person can paste to an AI to repair this (HOSTS §5.7).
    pub repair_prompt: String,
}

pub fn fixed(src: &str, d: &Diagnostic, li: &LineIndex) -> Fixed {
    let a = li.line_col(src, d.span.start);
    let b = li.line_col(src, d.span.end);
    let code = d.code.as_str().to_string();
    let line_text = src.lines().nth(a.line.saturating_sub(1) as usize).unwrap_or("");
    let mut prompt = format!("My Mew theme has {code} at line {} column {}: {}", a.line, a.col, d.message);
    if let Some(e) = &d.expected {
        prompt.push_str(&format!("\nExpected: {e}"));
    }
    if let Some(m) = &d.did_you_mean {
        prompt.push_str(&format!("\nDid you mean `{m}`?"));
    }
    if let Some(f) = &d.fix {
        prompt.push_str(&format!("\nFix: {f}"));
    }
    prompt.push_str(&format!("\nThe line:\n{}\nReturn the whole corrected script and change nothing else.", crate::diag::clip(line_text.trim())));
    Fixed {
        code,
        error: d.severity() == crate::Severity::Error,
        line: a.line,
        col: a.col,
        end_line: b.line,
        end_col: b.col,
        span: d.span,
        message: d.message.clone(),
        expected: d.expected.clone(),
        did_you_mean: d.did_you_mean.clone(),
        fix: d.fix.clone(),
        repair_prompt: prompt,
    }
}

/// Every diagnostic of `src`: parse, check and the keyboard's key table
/// (`E-KDL-001` with the nearest known key as a suggestion), each with line,
/// column and repair.
pub fn diagnose(src: &str) -> Vec<Fixed> {
    let li = LineIndex::new(src);
    let report: Report = crate::check(src, None);
    let mut all: Vec<Diagnostic> = report.diagnostics.iter().chain(report.notes.iter()).cloned().collect();
    if let Some(file) = crate::parse(src).file {
        let mut sink = crate::diag::Sink::new();
        crate::theme_keys::audit(&file, src, &mut sink);
        let (reported, notes) = sink.finish();
        for mut d in reported.into_iter().chain(notes) {
            if d.code == crate::Code::EKdl001 && d.did_you_mean.is_none() {
                let block = file.items.iter().find_map(|i| match &i.kind {
                    crate::ast::ItemKind::Decl(b) if i.span.start <= d.span.start && d.span.end <= i.span.end => Some(b.name.node),
                    _ => None,
                });
                let key = crate::theme_keys::line_key(d.span.slice(src));
                if let Some(block) = block {
                    let names: Vec<&str> = crate::theme_keys::keys(block).iter().map(|k| k.key).collect();
                    d.did_you_mean = crate::diag::suggest(key, &names).map(str::to_string);
                }
            }
            all.push(d);
        }
    }
    all.iter().map(|d| fixed(src, d, &li)).collect()
}

/// The result of putting new text into the editor.
#[derive(Debug)]
pub struct SetSource {
    /// `true` when the text compiled and is now the session's source.
    pub accepted: bool,
    pub diagnostics: Vec<Fixed>,
}

#[derive(Debug)]
pub struct Session {
    source: String,
    imported: String,
    undo: Vec<Vec<Patch>>,
    redo: Vec<Vec<Patch>>,
    revision: u64,
}

impl Session {
    /// Opens a draft. `src` must check; otherwise the diagnostics come back.
    pub fn open(src: &str) -> Result<Session, Vec<Fixed>> {
        let errors: Vec<Fixed> = diagnose(src).into_iter().filter(|f| f.error).collect();
        if !errors.is_empty() {
            return Err(errors);
        }
        Ok(Session { source: src.to_string(), imported: src.to_string(), undo: Vec::new(), redo: Vec::new(), revision: 0 })
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// Bumped by every accepted change; hosts key their caches on it.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn imported(&self) -> &str {
        &self.imported
    }

    /// The structured edit of C5/C11. On `Err` nothing changed.
    pub fn apply(&mut self, edits: &[Edit]) -> Result<Applied, EditError> {
        let applied = apply(&self.source, edits)?;
        self.undo.push(applied.inverse.clone());
        self.redo.clear();
        self.source.clone_from(&applied.source);
        self.revision += 1;
        Ok(applied)
    }

    /// The text box: new whole text. A broken text is not adopted.
    pub fn set_source(&mut self, text: &str) -> SetSource {
        let diagnostics = diagnose(text);
        if diagnostics.iter().any(|f| f.error) {
            return SetSource { accepted: false, diagnostics };
        }
        if text != self.source {
            // One patch that swaps the whole text keeps undo exact.
            self.undo.push(vec![Patch { at: Span::new(0, text.len()), text: self.source.clone() }]);
            self.redo.clear();
            text.clone_into(&mut self.source);
            self.revision += 1;
        }
        SetSource { accepted: true, diagnostics }
    }

    pub fn undo(&mut self) -> bool {
        self.step(true)
    }

    pub fn redo(&mut self) -> bool {
        self.step(false)
    }

    fn step(&mut self, back: bool) -> bool {
        let Some(patches) = (if back { self.undo.pop() } else { self.redo.pop() }) else { return false };
        let Some(new) = apply_patches(&self.source, &patches) else { return false };
        // The inverse of an inverse: recompute from the two texts' patches.
        let (inverse, _) = super::lines::invert(&self.source, &patches);
        if back { self.redo.push(inverse) } else { self.undo.push(inverse) }
        self.source = new;
        self.revision += 1;
        true
    }

    /// Source spans of a part, marked 配/改 against the import (C4, C15).
    pub fn source_map(&self, part_id: &str, role: Option<&str>) -> Vec<SourceSpan> {
        source_map(&self.source, part_id, role, Some(&self.imported))
    }

    /// What was changed since the import (C15).
    pub fn changed(&self) -> Vec<Span> {
        changed_ranges(&self.imported, &self.source)
    }
}
