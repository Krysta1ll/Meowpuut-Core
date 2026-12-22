//! One import result for the mobile apps and the browser.
#![forbid(unsafe_code)]

mod flash_repair;
mod legacy_shader;
pub mod install;
pub mod media;
pub mod migrate;
pub mod rebind;
mod source;

pub use meowpuut_skin::ugc_package::{import_slot, read_ai_text, ImportSlot, InstalledCopy};
pub use meowpuut_skin::ugc_schema::validate_and_rewrite;
pub use rebind::rebind_edited_theme;

use std::collections::BTreeMap;

use meowpuut_script::span::{LineIndex, Span};
use meowpuut_script::ast::BlockName;
use meowpuut_script::check::ShaderPoint;
use meowpuut_script::ty::Type;
use meowpuut_script::{Code, Diagnostic, ParamMeta, ParamOverrides, ParamValue, Route, Severity};
use meowpuut_skin::codec::{b64url_decode, sha256};
use meowpuut_skin::ugc_package::{decode_meow_script_body, decode_share_code, ScriptImport};
use meowpuut_skin::ugc_schema::RewrittenTheme;
use serde::{Deserialize, Serialize};
use source::{Extracted, ShareCode, ShareKind, Source};

/// Maximum byte count of each input before parsing.
pub const INPUT_LIMIT: usize = meowpuut_script::limits::SOURCE_BYTES_DATA;

/// The document returned by the C, Android and WASM entry points.
#[derive(Debug, Default, Serialize)]
pub struct ImportResult {
    pub ok: bool,
    pub version: Option<String>,
    /// Canonical, product-validated schema 2 theme JSON as UTF-8 text.
    pub theme_json: Option<String>,
    pub params_schema: Vec<Param>,
    pub diagnostics: Vec<ImportDiagnostic>,
    /// The `@meow 8.0` shaders bound with `use`, lowered for MDL1
    /// `SHADER_DEF` (`shader_kind` 16); empty for 6.x themes.
    pub shaders: Vec<Shader>,
}

/// One `deckShader`/`capShader` binding in every target dialect
/// (`meowpuut_script::shade` documents the inputs and the output contract).
#[derive(Debug, Serialize)]
pub struct Shader {
    /// `"deck"` or `"cap"`.
    pub binding: &'static str,
    pub function: String,
    /// The block's `@ N%` as `SHADER_DEF.opacity_u8`; 255 without one.
    pub opacity_u8: u8,
    pub msl: String,
    pub agsl: String,
    pub glsl: String,
}

impl ImportResult {
    /// Serializes the result without changing the canonical theme bytes.
    pub fn to_json(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }
}

#[derive(Debug, Serialize)]
pub struct ImportDiagnostic {
    pub code: &'static str,
    pub severity: &'static str,
    pub line: u32,
    pub col_utf16: u32,
    pub end_line: u32,
    pub end_col_utf16: u32,
    pub title_zh: &'static str,
    pub message: String,
    pub help: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Param {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub members: Vec<String>,
    pub default: ParamInput,
    pub range: Option<(f64, f64)>,
    pub step: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ParamInput {
    Num(f64),
    Bool(bool),
    Choice(String),
    /// Red, green, blue and alpha between 0 and 1.
    Color([f64; 4]),
}

impl From<ParamInput> for ParamValue {
    fn from(value: ParamInput) -> Self {
        match value {
            ParamInput::Num(n) => Self::Num(n),
            ParamInput::Bool(b) => Self::Bool(b),
            ParamInput::Choice(s) => Self::Choice(s),
            ParamInput::Color(rgba) => Self::Color(rgba),
        }
    }
}

impl From<ParamMeta> for Param {
    fn from(param: ParamMeta) -> Self {
        let (kind, default) = match param.default {
            ParamValue::Num(n) => ("num", ParamInput::Num(n)),
            ParamValue::Bool(b) => ("bool", ParamInput::Bool(b)),
            ParamValue::Choice(s) => ("enum", ParamInput::Choice(s)),
            ParamValue::Color(c) => ("color", ParamInput::Color(c)),
        };
        let members = match param.ty {
            Type::Enum(members) => members,
            _ => Vec::new(),
        };
        Self { name: param.name, kind, default, members, range: param.range, step: param.step }
    }
}

impl ImportResult {
    fn push(&mut self, raw: &str, index: &LineIndex, diagnostic: Diagnostic) {
        let start = index.line_col(raw, diagnostic.span.start);
        let end = index.line_col(raw, diagnostic.span.end);
        let severity = match diagnostic.severity() {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Note => "note",
            Severity::Runtime => "runtime",
        };
        self.diagnostics.push(ImportDiagnostic {
            code: diagnostic.code.as_str(),
            severity,
            line: start.line,
            col_utf16: start.col16,
            end_line: end.line,
            end_col_utf16: end.col16,
            title_zh: diagnostic.code.title_zh(),
            message: diagnostic.message,
            help: diagnostic.fix.or(diagnostic.did_you_mean).or(diagnostic.expected),
        });
    }
}

/// Imports pasted UTF-8 or a plain script. Diagnostics use one-based lines and
/// one-based UTF-16 columns in the original input, with an exclusive end.
pub fn import_theme(bytes: &[u8], params_json: &[u8]) -> ImportResult {
    let mut result = ImportResult::default();
    if bytes.len() > INPUT_LIMIT {
        result.push("", &LineIndex::new(""), Diagnostic::new(
            Code::ELim001, Span::at(0),
            format!("the input is {} bytes; the limit is {INPUT_LIMIT}", bytes.len()),
        ).fix(format!("shorten the input to at most {INPUT_LIMIT} bytes.")));
        return result;
    }
    let raw = match std::str::from_utf8(bytes) {
        Ok(raw) => raw,
        Err(_) => {
            result.push("", &LineIndex::new(""), Diagnostic::new(
                Code::ELex001, Span::at(0), "the source is not valid UTF-8",
            ).fix("save or paste the source as UTF-8."));
            return result;
        }
    };
    let index = LineIndex::new(raw);
    match source::extract(raw) {
        Extracted::ShareCode(share) => {
            import_share_code(raw, &index, share, params_json, &mut result);
        }
        Extracted::Script { .. } if source::header_offset(raw).is_none() && is_signed_skin_manifest(raw) => {
            result.push(raw, &index, Diagnostic::new(
                Code::EImp002, Span::new(0, raw.len()),
                "this is a signed skin manifest (schema 1), not a theme",
            ).fix("install the packaged .mpskin file of this skin instead of pasting its manifest."));
        }
        Extracted::Script { source, candidates, extracted, meow_tagged } => {
            import_extracted_script(
                raw, &index, &source, candidates, extracted, meow_tagged, None, params_json, &mut result,
            );
        }
    }
    result.ok = result.theme_json.is_some() && !result.diagnostics.iter().any(|d| d.severity == "error");
    if !result.ok {
        result.theme_json = None;
        result.shaders.clear();
    }
    result
}

/// Headerless JSON (bare or in a Markdown fence) declaring the signed-skin manifest schema.
/// Anything else keeps the script path and its own diagnostics.
fn is_signed_skin_manifest(raw: &str) -> bool {
    meowpuut_skin::ugc_safety::extract_json_from_ai_text(raw)
        .ok()
        .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok())
        .is_some_and(|root| meowpuut_skin::ugc_normalize::reject_signed_skin_manifest(&root).is_err())
}

fn import_share_code(
    raw: &str,
    index: &LineIndex,
    share: ShareCode,
    params_json: &[u8],
    result: &mut ImportResult,
) {
    if share.over_limit {
        result.push(raw, index, Diagnostic::new(
            Code::EPkg002, share.span, "the share code is over the length limit",
        ).fix("shorten or re-export the share code within the allowed size limit."));
        return;
    }
    match share.kind {
        ShareKind::Mpt2 => {
            let params = parse_params(raw, index, share.span, params_json, result);
            match decode_share_code(&format!("MPT2-{}", share.body)) {
                Ok(theme) => {
                    if !params.values.is_empty() {
                        result.push(raw, index, bad_params(share.span, "MPT2 share codes have no parameter overrides"));
                    }
                    apply_rewritten_theme(raw, index, share.span, theme, result);
                }
                Err(error) => {
                    let (code, help) = match error.code {
                        meowpuut_skin::Code::TooLarge => (
                            Code::EPkg002,
                            "shorten or re-export the share code within the allowed size limit.",
                        ),
                        meowpuut_skin::Code::Malformed | meowpuut_skin::Code::Payload => (
                            Code::EPkg001,
                            "check that the entire MPT2 share code was copied without edits.",
                        ),
                        _ => (
                            Code::EImp002,
                            "check the field named in the message against the theme schema and allowed values.",
                        ),
                    };
                    result.push(raw, index, Diagnostic::new(code, share.span, error.detail).fix(help));
                }
            }
        }
        ShareKind::Mpt3 => {
            let decoded = match decode_mpt3_source(&share.body) {
                Ok(src) => src,
                Err(message) => {
                    result.push(raw, index, Diagnostic::new(
                        Code::EPkg001, share.span, message,
                    ).fix("check that the entire MPT3 share code was copied without edits."));
                    return;
                }
            };
            let (source, candidates, _, meow_tagged) = source::extract_script(&decoded);
            import_extracted_script(
                raw, index, &source, candidates, false, meow_tagged, Some(share.span), params_json, result,
            );
        }
    }
}

fn decode_mpt3_source(body: &str) -> Result<String, &'static str> {
    let framed = b64url_decode(body).ok_or("invalid share code encoding")?;
    if framed.len() <= 4 {
        return Err("truncated share code");
    }
    let (checksum, payload) = framed.split_at(4);
    if sha256(payload)[..4] != *checksum {
        return Err("share code checksum mismatch");
    }
    String::from_utf8(payload.to_vec()).map_err(|_| "share code payload is not valid UTF-8")
}

#[allow(clippy::too_many_arguments)]
fn import_extracted_script(
    raw: &str,
    index: &LineIndex,
    source: &Source,
    candidates: usize,
    extracted: bool,
    meow_tagged: bool,
    span_override: Option<Span>,
    params_json: &[u8],
    result: &mut ImportResult,
) {
    let map_span = |span: Span| span_override.unwrap_or_else(|| source.original(span));
    let text = &source.text;
    let header = Span::new(0, text.lines().next().map_or(0, str::len));
    let at_header = map_span(header);
    if extracted {
        result.push(raw, index, Diagnostic::new(
            Code::NNrm001, at_header, "took this script out of the surrounding text",
        ));
    }
    if candidates > 1 {
        let chosen = if meow_tagged { "the last `meow` block" } else { "the last block" };
        result.push(raw, index, Diagnostic::new(
            Code::WImp001, at_header,
            format!("found {candidates} code blocks with a script; used {chosen}"),
        ).fix("keep only the code block you want to import."));
    }
    if text.starts_with('＠') {
        let marker = map_span(Span::new(0, '＠'.len_utf8()));
        result.push(raw, index, Diagnostic::new(
            Code::ELex001, marker, "the header begins with a full-width `＠`",
        ).fix("replace `＠` with `@` to write `@meow`."));
        return;
    }

    let params = parse_params(raw, index, at_header, params_json, result);

    let (mut report, expanded, shaders) = meowpuut_script::bake_theme_import(
        text, &params, &literal_policy, &mut contrast_policy,
    );
    let route = report.routing.as_ref();
    result.version = route.map(|r| r.header.version.as_ref().map_or_else(
        || "6.0".into(), |v| format!("{}.{}", v.node.major, v.node.minor),
    ));
    let legacy = route.is_some_and(|r| matches!(r.route, Route::Legacy(_)));
    let has_errors = report.has_errors();
    for mut diagnostic in report.diagnostics.into_iter().chain(report.notes) {
        diagnostic.span = map_span(diagnostic.span);
        result.push(raw, index, diagnostic);
    }
    if let Some(checked) = report.checked.take() {
        for (name, value) in &params.values {
            if !checked.params.iter().any(|p| p.name == *name && matches_param(&p.ty, value)) {
                result.push(raw, index, bad_params(at_header, format!("invalid override for parameter `{name}`")));
            }
        }
        result.params_schema = checked.params.into_iter().map(Param::from).collect();
    } else if legacy && !params.values.is_empty() {
        result.push(raw, index, bad_params(at_header, "legacy themes have no parameter overrides"));
    }

    // `feel`, `hint` and `env` are `THM1`-only (the 6.0 theme.json has no place for them): the 6.0 decoder is handed the text
    // without them, as `contrast_policy` already reads it, and the import says so. The `@meow 8.0` source keeps them, and
    // it is what compiles to a THM.
    let thm_only = [BlockName::Feel, BlockName::Hint, BlockName::Env];
    let carried: Vec<&'static str> = expanded
        .as_ref()
        .map(|e| thm_only.iter().filter(|n| e.blocks.iter().any(|b| b.name == **n)).map(|n| n.canonical()).collect())
        .unwrap_or_default();
    if !carried.is_empty() && !legacy {
        result.push(raw, index, Diagnostic::new(
            Code::WImp004, at_header, format!("the theme.json this import returns does not carry the {} block(s)", carried.join(", ")),
        ).fix("they are kept in the `@meow 8.0` source, which compiles to the theme's THM1; compile that source to use them."));
    }
    let owned_input;
    let input = if legacy && !has_errors {
        Some(text.as_str())
    } else if let Some(e) = expanded.as_ref() {
        owned_input = e.text_without(&thm_only);
        Some(owned_input.as_str())
    } else {
        None
    };
    if let Some(input) = input {
        let product = decode_meow_script_body(input);
        let source_index = LineIndex::new(text);
        let line_span = |line: usize| source_index.line_span(text, line as u32).unwrap_or(header);
        if let Some(line) = product.trailing_line {
            let span = map_span(line_span(line));
            result.push(raw, index, Diagnostic::new(
                Code::WSyn008, span, format!("the script ends before this line; lines {line} onward in the script were ignored"),
            ).fix("separate the chat from the script with a Markdown code fence, or remove the trailing text."));
        }
        if !product.rewrites.is_empty() {
            let examples = product.rewrites.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
            result.push(raw, index, Diagnostic::new(
                Code::WImp002, at_header, format!("the legacy importer adjusted {} values", product.rewrites.len()),
            ).fix(format!("to make these values explicit, {examples}.")));
        }
        match product.theme {
            Ok(theme) => apply_rewritten_theme(raw, index, at_header, theme, result),
            Err(error) => {
                let line = legacy.then(|| dsl_line(&error.detail)).flatten();
                let span = line.map(line_span).unwrap_or(header);
                let diagnostic = product_error(text, span, error, line.is_some());
                result.push(raw, index, Diagnostic { span: map_span(diagnostic.span), ..diagnostic });
            }
        }
    }
    if result.theme_json.is_some() && !result.diagnostics.iter().any(|d| d.severity == "error") {
        let uses = expanded.as_ref().map_or(&[][..], |e| e.shaders.as_slice());
        result.shaders = shaders.into_iter().map(|s| Shader::new(s, uses)).collect();
    }
}

fn parse_params(
    raw: &str,
    index: &LineIndex,
    at_header: Span,
    params_json: &[u8],
    result: &mut ImportResult,
) -> ParamOverrides {
    let mut params = ParamOverrides::default();
    if !params_json.is_empty() {
        let parsed = (params_json.len() <= INPUT_LIMIT).then(|| {
            serde_json::from_slice::<BTreeMap<String, ParamInput>>(params_json).ok()
        }).flatten();
        if let Some(parsed) = parsed {
            params.values.extend(parsed.into_iter().map(|(name, value)| (name, value.into())));
        } else {
            result.push(raw, index, bad_params(at_header,
                "the parameter overrides must be a UTF-8 JSON object of numbers, booleans, enum strings or RGBA arrays"));
        }
    }
    params
}

fn apply_rewritten_theme(
    raw: &str,
    index: &LineIndex,
    at_header: Span,
    theme: RewrittenTheme,
    result: &mut ImportResult,
) {
    for warning in theme.warnings {
        let help = if warning.starts_with("palette.") {
            "choose foreground and background colours with a contrast ratio of at least 4.5:1."
        } else {
            "check the field named in the message against the theme schema and allowed values."
        };
        result.push(raw, index, Diagnostic::new(
            Code::WImp003, at_header, warning,
        ).fix(help));
    }
    let (_, bytes) = theme.files.into_iter().find(|(name, _)| name == "theme.json")
        .expect("the product validator supplies theme.json");
    result.theme_json = Some(String::from_utf8(bytes).expect("theme.json is UTF-8"));
}

impl Shader {
    fn new(s: meowpuut_script::shade::Emitted, uses: &[meowpuut_script::expand::ShaderUse]) -> Self {
        let deck = s.point == ShaderPoint::Deck;
        let block = if deck { BlockName::DeckShader } else { BlockName::CapShader };
        let opacity = uses.iter().find(|u| u.block == block).expect("every emitted shader has its block").opacity.as_ref();
        // `ShaderUse.opacity` is the expander's own `"<percent>%"` text.
        let opacity_u8 = opacity.map_or(255, |o| {
            let pct: f64 = o.strip_suffix('%').and_then(|p| p.parse().ok()).expect("expander prints `N%`");
            (pct.clamp(0.0, 100.0) * 2.55).round() as u8
        });
        Shader { binding: if deck { "deck" } else { "cap" }, function: s.function, opacity_u8, msl: s.msl, agsl: s.agsl, glsl: s.glsl }
    }
}

/// The app importer's screen of every string literal
/// (`meowpuut_script::site::Policies::literal`): the shipping metadata text rule.
pub fn literal_policy(literal: &str) -> Option<String> {
    meowpuut_skin::ugc_safety::check_metadata_text("literal", literal).err().map(|e| e.detail)
}

/// The app importer's rule for one slider sample of a theme
/// (`meowpuut_script::site::Policies::contrast`): the shipping validator.
pub fn contrast_policy(_: &meowpuut_script::expand::sample::Sample, expanded: &meowpuut_script::Expanded) -> Result<(), String> {
    // `feel`, `hint` and `env` are `THM1` data the shipping 6.0 decoder does not know (`unknown block`); none
    // changes a colour this rule reads, and `E-ENV-002` gates the `env` picks in the THM compile.
    sample_contrast(&expanded.text_without(&[BlockName::Feel, BlockName::Hint, BlockName::Env]))
}

fn sample_contrast(input: &str) -> Result<(), String> {
    let ScriptImport { theme, contrast_repaired, .. } = decode_meow_script_body(input);
    let theme = theme.map_err(|e| e.detail)?;
    if let Some(warning) = theme.warnings.into_iter().find(|warning| warning.starts_with("palette.")) {
        return Err(warning);
    }
    if contrast_repaired {
        return Err("the product normalizer adjusted a foreground colour for contrast".into());
    }
    Ok(())
}

fn matches_param(ty: &Type, value: &ParamValue) -> bool {
    match (ty, value) {
        (Type::Num, ParamValue::Num(_)) | (Type::Bool, ParamValue::Bool(_)) => true,
        (Type::Enum(members), ParamValue::Choice(choice)) => members.contains(choice),
        (Type::Color, ParamValue::Color(c)) => c.iter().all(|x| (0.0..=1.0).contains(x)),
        _ => false,
    }
}

fn bad_params(span: Span, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Code::EImp001, span, message)
        .fix("use only declared parameter names with values of the types in the parameter schema.")
}

fn dsl_line(detail: &str) -> Option<usize> {
    detail.strip_prefix("@meow line ")?.split_once(':')?.0.parse().ok()
}

fn product_error(source: &str, span: Span, error: meowpuut_skin::Error, located: bool) -> Diagnostic {
    if located {
        for (offset, ch) in span.slice(source).char_indices() {
            if let Some(ascii) = ('\u{ff01}'..='\u{ff5e}').contains(&ch)
                .then(|| char::from_u32(u32::from(ch) - 0xfee0)).flatten()
            {
                let start = span.start as usize + offset;
                return Diagnostic::new(Code::ELex001, Span::new(start, start + ch.len_utf8()), error.detail)
                    .fix(format!("replace `{ch}` with the ASCII character `{ascii}`."));
            }
        }
    }
    let help = if error.detail.contains("missing palette block") {
        "add a palette block such as `palette { deck: #F0F0F0 }`."
    } else if located {
        "correct this directive using the legacy theme grammar."
    } else {
        "check the field named in the message against the theme schema and allowed values."
    };
    Diagnostic::new(Code::EImp002, span, error.detail).fix(help)
}
