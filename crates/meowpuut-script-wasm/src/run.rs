#![forbid(unsafe_code)]
//! The result document of one playground run (site DESIGN.md §5).
//!
//! The playground fields and the core report under `report`.
//! A field is **absent** only for a phase this build does not implement (none
//! today: the front end runs up to `expanded`); it is **`null`** when the phase
//! exists but this input did not get that far. Offsets are UTF-8 byte offsets
//! into the source the caller passed; `line` and `col` are 1-based, `col`
//! counting Unicode scalar values and `col16` UTF-16 code units.

use meowpuut_script::diag::{render, Sink};
use meowpuut_script::lex::{self, Keyword, TokenKind};
use meowpuut_script::span::{LineIndex, Span};
use meowpuut_script::{Diagnostic, ParamOverrides, Phase, Report, Severity};
use serde::Serialize;

/// Everything the playground shows for one source text.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct RunResult {
    /// The core report from this same compilation, encoded as an object in
    /// the playground document. Its params, bounds and diagnostics use the
    /// wire keys of `Report::to_json`.
    #[serde(rename = "report", serialize_with = "serialize_report")]
    pub report_json: String,
    /// How far the pipeline got: `none`, `routed`, `parsed`, `checked`,
    /// `folded` or `expanded`.
    pub phase: &'static str,
    /// Errors and warnings in source order, then `N-NRM` notes.
    pub diagnostics: Vec<DiagnosticOut>,
    /// Diagnostics found beyond the caps and not listed.
    pub dropped: u32,
    /// The program-layer tokens of the whole text, for highlighting.
    pub tokens: Vec<TokenOut>,
    /// The canonical text (§13), when the file parses.
    pub formatted: Option<String>,
    /// Host, tier and capabilities, when the file checks.
    pub inferred: Option<Inferred>,
    /// The `@meow 6.0` text a bake hands to the legacy parser, with every
    /// param at its default, when the file expands.
    pub expanded: Option<String>,
    /// The two values of the repair prompt's `{{SOURCE}}` and
    /// `{{DIAGNOSTICS}}` slots (AI_PROMPTS.md §8.2), when there is anything
    /// to repair.
    pub repair_prompt: Option<RepairPrompt>,
}

fn serialize_report<S: serde::Serializer>(json: &str, serializer: S) -> Result<S::Ok, S::Error> {
    let report: &serde_json::value::RawValue = serde_json::from_str(json).map_err(serde::ser::Error::custom)?;
    report.serialize(serializer)
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticOut {
    pub code: &'static str,
    pub severity: &'static str,
    pub start: u32,
    pub end: u32,
    pub line: u32,
    pub col: u32,
    /// The column in UTF-16 code units, for JavaScript editors.
    pub col16: u32,
    /// The code's Traditional Chinese title, as in the apps' import diagnostics.
    pub title_zh: &'static str,
    pub message: String,
    /// The diagnostic's one-sentence `fix`, when it has one.
    pub help: Option<String>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenOut {
    pub start: u32,
    pub end: u32,
    pub kind: &'static str,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Inferred {
    pub host: Option<&'static str>,
    /// `T0`…`T3`.
    pub tier: Option<&'static str>,
    pub capabilities: Vec<&'static str>,
    /// What `cart { needs: … }` should list.
    pub needs: Vec<&'static str>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct RepairPrompt {
    /// The formatted script, or the text as given when it does not parse.
    pub source: String,
    /// Errors and warnings rendered against `source` (LANGUAGE.md §12.1),
    /// without `N-` notes (AI_PROMPTS.md §8.3).
    pub diagnostics: String,
}

/// Runs the front end on one text, for the default host and default params.
/// One run of the front end (`compile`) gives the report, the
/// canonical text and the expansion; only a repair prompt on a text the
/// formatter changed runs it a second time, on that text.
pub fn run(source: &str) -> RunResult {
    let compiled = analyse(source);
    let formatted = compiled.canonical;
    let report = compiled.report;
    let repair_prompt = repair(source, &report, formatted.as_deref());
    RunResult {
        report_json: report.to_json(source),
        phase: phase_name(report.reached),
        diagnostics: diagnostics(&report, source),
        dropped: report.dropped,
        tokens: tokens(source),
        inferred: inferred(&report),
        expanded: compiled.expanded.map(|e| e.text),
        formatted,
        repair_prompt,
    }
}

fn analyse(source: &str) -> meowpuut_script::Compiled {
    meowpuut_script::compile(source, None, &ParamOverrides::default())
}

/// §8.2: the line numbers must be those of the text pasted as `{{SOURCE}}`,
/// so the diagnostics are produced again on the formatted text.
fn repair(source: &str, report: &Report, formatted: Option<&str>) -> Option<RepairPrompt> {
    if report.diagnostics.is_empty() {
        return None;
    }
    match formatted {
        Some(text) if text != source => {
            let again = analyse(text).report;
            Some(RepairPrompt { diagnostics: listed(&again, text), source: text.to_string() })
        }
        _ => Some(RepairPrompt { diagnostics: listed(report, source), source: source.to_string() }),
    }
}

/// The errors and warnings of a repair prompt, with the count of those cut.
fn listed(report: &Report, source: &str) -> String {
    let mut out = render::render_all(&report.diagnostics, source);
    if report.dropped > 0 {
        out.push_str(&format!("... and {} more diagnostics not shown\n", report.dropped));
    }
    out
}

fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::None => "none",
        Phase::Routed => "routed",
        Phase::Parsed => "parsed",
        Phase::Checked => "checked",
        Phase::Folded => "folded",
        Phase::Expanded => "expanded",
    }
}

pub fn severity_name(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Note => "note",
        Severity::Runtime => "runtime",
    }
}

pub(crate) fn diagnostics(report: &Report, source: &str) -> Vec<DiagnosticOut> {
    let index = LineIndex::new(source);
    report.diagnostics.iter().chain(&report.notes).map(|d| diagnostic(d, source, &index)).collect()
}

pub(crate) fn diagnostic_list(ds: &[Diagnostic], source: &str) -> Vec<DiagnosticOut> {
    let index = LineIndex::new(source);
    ds.iter().map(|d| diagnostic(d, source, &index)).collect()
}

fn diagnostic(d: &Diagnostic, source: &str, index: &LineIndex) -> DiagnosticOut {
    let at = index.line_col(source, d.span.start);
    DiagnosticOut {
        code: d.code.as_str(),
        severity: severity_name(d.severity()),
        start: d.span.start,
        end: d.span.end,
        line: at.line,
        col: at.col,
        col16: at.col16,
        title_zh: d.code.title_zh(),
        message: d.message.clone(),
        help: d.fix.clone(),
    }
}

fn inferred(report: &Report) -> Option<Inferred> {
    let checked = report.checked.as_ref()?;
    Some(Inferred {
        host: report.host.map(|h| h.id()),
        tier: Some(tier_name(checked.tier)),
        capabilities: checked.caps.iter().map(|c| c.name()).collect(),
        needs: checked.needs.iter().map(|c| c.name()).collect(),
    })
}

pub fn tier_name(tier: meowpuut_script::host::Tier) -> &'static str {
    use meowpuut_script::host::Tier;
    match tier {
        Tier::T0 => "T0",
        Tier::T1 => "T1",
        Tier::T2 => "T2",
        Tier::T3 => "T3",
    }
}

/// The program-layer lexer over the whole text. Comments, the `@` of the
/// header and sprite rows are not program tokens and stay unclassified; the
/// lexer's own diagnostics are discarded (the pipeline reports them). A text
/// over the front end's largest size limit is rejected whole by the
/// pipeline (`E-LIM-001`) and gets no tokens either, so the document stays
/// bounded whatever is pasted.
fn tokens(source: &str) -> Vec<TokenOut> {
    if source.len() > meowpuut_script::limits::SOURCE_BYTES_DATA {
        return Vec::new();
    }
    let mut scratch = Sink::new();
    lex::lex_program(source, Span::new(0, source.len()), &mut scratch)
        .into_iter()
        .filter_map(|t| token_kind(t.kind).map(|kind| TokenOut { start: t.span.start, end: t.span.end, kind }))
        .collect()
}

pub fn token_kind(kind: TokenKind) -> Option<&'static str> {
    use TokenKind as K;
    Some(match kind {
        K::Ident => "ident",
        K::Keyword(Keyword::True | Keyword::False) => "bool",
        K::Keyword(
            Keyword::Num
            | Keyword::Bool
            | Keyword::Str
            | Keyword::Text
            | Keyword::Color
            | Keyword::Vec2
            | Keyword::Vec3
            | Keyword::Vec4
            | Keyword::List,
        ) => "type",
        K::Keyword(_) => "keyword",
        K::Number { .. } | K::PercentSuffix => "number",
        K::Color(_) => "color",
        K::Str { .. } => "string",
        K::LParen
        | K::RParen
        | K::LBracket
        | K::RBracket
        | K::LBrace
        | K::RBrace
        | K::Comma
        | K::Semi
        | K::Colon
        | K::Dot
        | K::DotDot
        | K::Question
        | K::Arrow
        | K::Pipe => "punct",
        K::Assign
        | K::PlusAssign
        | K::MinusAssign
        | K::StarAssign
        | K::SlashAssign
        | K::EqEq
        | K::NotEq
        | K::Lt
        | K::Le
        | K::Gt
        | K::Ge
        | K::Plus
        | K::Minus
        | K::Star
        | K::Slash
        | K::Percent
        | K::AndAnd
        | K::OrOr
        | K::Bang => "op",
        K::ForeignEqEqEq | K::ForeignNotEqEq | K::ForeignIncr | K::ForeignDecr => "foreign",
        K::Newline | K::Eof => return None,
    })
}
