//! Diagnostics: the data, the bounded sink, the rendering ([`render`]) and
//! did-you-mean ([`suggest`]) of LANGUAGE.md §12.
//!
//! Messages are English: they are pasted into arbitrary external LLMs. A UI
//! localises around them, never inside them.

mod code;
pub mod render;
mod suggest;

pub use code::{Code, Severity};
pub use suggest::{suggest, suggest_near};

use crate::limits;
use crate::span::Span;

/// Characters of user text a message quotes at most.
const QUOTE_CHARS: usize = 40;

/// User text made safe to quote in a message: at most 40 characters, the rest
/// replaced by `...`. Every message that repeats a piece of the source goes
/// through this, so a diagnostic is small whatever the input was.
pub fn clip(text: &str) -> String {
    let mut out: String = text.chars().take(QUOTE_CHARS).collect();
    if out.len() < text.len() {
        out.push_str("...");
    }
    out
}

/// An extra line under a diagnostic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    /// `hot spot: line 42 ...` of a budget diagnostic (§12.1). The span is the
    /// hottest loop.
    HotSpot { span: Span, text: String },
    /// A second place worth showing, such as the earlier declaration a
    /// redeclaration collides with.
    Related { span: Span, text: String },
}

/// One diagnostic in the repair-friendly shape of §12.1.
///
/// The contract: a stable code, a primary span, a message, optionally what was
/// expected and one did-you-mean, and **exactly one sentence** of `fix` when
/// there is a fix at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: Code,
    pub span: Span,
    pub message: String,
    pub expected: Option<String>,
    pub did_you_mean: Option<String>,
    pub fix: Option<String>,
    pub notes: Vec<Note>,
}

impl Diagnostic {
    pub fn new(code: Code, span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            code,
            span,
            message: message.into(),
            expected: None,
            did_you_mean: None,
            fix: None,
            notes: Vec::new(),
        }
    }

    pub fn expected(mut self, text: impl Into<String>) -> Diagnostic {
        self.expected = Some(text.into());
        self
    }

    pub fn did_you_mean(mut self, text: impl Into<String>) -> Diagnostic {
        self.did_you_mean = Some(text.into());
        self
    }

    /// Offer a probable spelling, with a concrete rewrite only for a single edit.
    pub(crate) fn replacement(self, written: &str, candidate: &str, distance: usize) -> Diagnostic {
        let d = self.did_you_mean(format!("`{candidate}`"));
        if distance == 1 {
            d.fix(format!("replace `{written}` with `{candidate}`."))
        } else {
            d
        }
    }

    /// The one-sentence fix line.
    pub fn fix(mut self, text: impl Into<String>) -> Diagnostic {
        self.fix = Some(text.into());
        self
    }

    pub fn note(mut self, note: Note) -> Diagnostic {
        self.notes.push(note);
        self
    }

    pub fn severity(&self) -> Severity {
        self.code.severity()
    }
}

/// Where every stage reports. It is bounded, because the compiler reads
/// untrusted input: at most [`limits::DIAGNOSTICS`] errors and warnings and
/// [`limits::NORMALISATION_NOTES`] `N-NRM` records are kept; the rest are
/// counted and dropped.
#[derive(Clone, Debug, Default)]
pub struct Sink {
    reported: Vec<Diagnostic>,
    notes: Vec<Diagnostic>,
    errors: usize,
    dropped: usize,
    sealed: bool,
}

impl Sink {
    pub fn new() -> Sink {
        Sink::default()
    }

    /// Reports a new error whose span is distinct from earlier errors. A
    /// caller can defer building expensive repair hints until they can be kept.
    pub(crate) fn push_distinct_error(&mut self, diagnostic: impl FnOnce() -> Diagnostic) {
        if self.sealed {
            return;
        }
        if self.is_full() && self.reported.iter().all(|d| d.severity() == Severity::Error) {
            self.errors = self.errors.saturating_add(1);
            self.dropped = self.dropped.saturating_add(1);
        } else {
            self.push(diagnostic());
        }
    }

    /// Records a diagnostic. Returns `false` when it was not kept: over the
    /// cap, a repeat, or an error after [`Sink::seal`].
    pub fn push(&mut self, diagnostic: Diagnostic) -> bool {
        match diagnostic.severity() {
            Severity::Note => {
                if self.notes.len() < limits::NORMALISATION_NOTES {
                    self.notes.push(diagnostic);
                    return true;
                }
            }
            severity => {
                // Two passes may find one fault (the whole-script bidi scan
                // and the program lexer): the same code at the same span is
                // one diagnostic.
                if self.reported.iter().any(|d| d == &diagnostic ||
                    (d.code == Code::ELex001 && diagnostic.code == d.code && d.span == diagnostic.span)) {
                    return false;
                }
                let is_error = severity == Severity::Error;
                // After `seal` an error is a cascade: suppressed, not counted.
                if is_error && self.sealed {
                    return false;
                }
                if is_error {
                    self.errors = self.errors.saturating_add(1);
                }
                if self.reported.len() < limits::DIAGNOSTICS {
                    self.reported.push(diagnostic);
                    return true;
                }
                // A report must retain the error that stopped the pipeline even
                // if warnings filled the display first.
                if is_error {
                    if let Some(warning) = self.reported.iter_mut().rfind(|d| d.severity() == Severity::Warning) {
                        *warning = diagnostic;
                        self.dropped = self.dropped.saturating_add(1);
                        return true;
                    }
                }
            }
        }
        self.dropped = self.dropped.saturating_add(1);
        false
    }

    /// Stops recording further errors. Used after unbalanced braces, whose
    /// follow-on errors are suppressed (§12.1).
    pub fn seal(&mut self) {
        self.sealed = true;
    }

    /// True when at least one error was pushed, kept or not.
    pub fn has_errors(&self) -> bool {
        self.errors > 0
    }

    /// True when the cap on errors and warnings is reached; a stage may stop
    /// early.
    pub fn is_full(&self) -> bool {
        self.reported.len() >= limits::DIAGNOSTICS
    }

    /// Diagnostics over the caps: counted, not kept (cascades suppressed
    /// after [`Sink::seal`] and repeats are not counted).
    pub fn dropped(&self) -> usize {
        self.dropped
    }

    /// Errors and warnings, then `N-NRM` records, each in source order (ties
    /// in catalogue order), so the output is deterministic whatever order the
    /// stages ran in.
    pub fn finish(mut self) -> (Vec<Diagnostic>, Vec<Diagnostic>) {
        self.reported.sort_by_key(|d| (d.span.start, d.code));
        self.notes.sort_by_key(|d| (d.span.start, d.code));
        (self.reported, self.notes)
    }
}
