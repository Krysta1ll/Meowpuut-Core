//! A theme's layout, from its two blocks to a [`LayoutTheme`] and the diagnostics of §8 (plan C4b): the declarative
//! `layout { … }`, the pure `layout keys(k) { … }`, then the validation matrix. Main app only.
//!
//! Finding the two blocks in a `.meow` file and putting the result in a theme's `LAYO` section is the language front
//! end's (C3); this takes the text between the braces, as [`LayoutSpec::parse`] always has.
//!
//! Codes: the layout's own are `E-LAY-…` / `W-LAY-…` ([`LayoutCode`]); the function's and the declarations' are the
//! language catalogue's (LANGUAGE.md §12.3) — `E-KDL-001` for a line of the declarative block the keyboard does not
//! know (§2.2), `E-SYN-…`, `E-NAM-…`, `E-TYP-…`, `E-BND-…`, `E-BUD-001` (fuel), `E-BUD-005` (the table), `E-SLT-001`.

use super::keysfn::{Budget, KeysFn, KeysTable, PageSpec};
use super::matrix::{self, Matrix, MatrixFinding};
use super::mli::LayoutInput;
use super::spec::{BarKind, LayoutSpec, Scope};
use super::{LayoutCode, LayoutTheme};

#[derive(Clone, Debug, Default)]
pub struct Source<'a> {
    /// The text between the braces of `layout { … }`.
    pub layout: Option<&'a str>,
    /// The text between the braces of `layout keys(k) { … }`.
    pub keys: Option<&'a str>,
    /// The values the theme bakes for the function's `param`s; the rest take their defaults.
    pub params: Vec<(String, f64)>,
    /// What a key costs the draw list (the keycap stack knows); `None` is the matrix's default.
    pub ops_per_key: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diag {
    pub code: &'static str,
    /// The line of the block it came from, 0 for the whole theme.
    pub line: usize,
    pub detail: String,
}

#[derive(Clone, Debug, Default)]
pub struct Compiled {
    pub theme: LayoutTheme,
    pub diags: Vec<Diag>,
    /// The matrix's findings the diagnostics came from, with the first case of each.
    pub findings: Vec<MatrixFinding>,
    /// Fuel the function spent over the theme.
    pub fuel_used: u64,
    /// The function's table in its wire form.
    pub table_bytes: usize,
}

impl Compiled {
    /// Every error code, in the order found, each once.
    pub fn error_codes(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for d in &self.diags {
            if d.code.starts_with('E') && !out.contains(&d.code) {
                out.push(d.code);
            }
        }
        out
    }

    pub fn warning_codes(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for d in &self.diags {
            if d.code.starts_with('W') && !out.contains(&d.code) {
                out.push(d.code);
            }
        }
        out
    }

    pub fn is_ok(&self) -> bool {
        self.diags.iter().all(|d| !d.code.starts_with('E'))
    }
}

fn scopes(spec: &LayoutSpec) -> impl Iterator<Item = &Scope> {
    std::iter::once(&spec.top).chain(spec.scoped.iter().map(|(_, s)| s))
}

fn diag(code: &'static str, line: usize, detail: impl Into<String>) -> Diag {
    Diag { code, line, detail: detail.into() }
}

/// Compiles the two blocks against the pages the app can send.
pub fn compile(src: &Source<'_>, pages: &[LayoutInput], matrix: &Matrix) -> Compiled {
    let mut out = Compiled::default();
    let mut spec = None;
    if let Some(body) = src.layout {
        match LayoutSpec::parse(body) {
            Ok(s) => {
                // §2.5: the heights are the theme's too; E-LAY-015 stops a value outside 80–140 %.
                if let Err(code) = s.heights.check() {
                    out.diags.push(diag(code.as_str(), 0, "a height rule is outside 80–140 %, has min > N or max < N, or is inside a `for` block"));
                }
                out.theme.heights = s.heights;
                // `cells: wrap 2` is for a line bar (§7).
                for sc in scopes(&s) {
                    if sc.cells_wrap == Some(2) && !matches!(sc.bar, None | Some(BarKind::Line { .. })) {
                        out.diags.push(diag(LayoutCode::E006.as_str(), 0, "`cells: wrap 2` on a bar that is not a line"));
                    }
                }
                spec = Some(s);
            }
            Err(e) => out.diags.push(diag("E-KDL-001", e.line, e.what)),
        }
    }
    out.theme.spec = spec;
    let mut table: Option<KeysTable> = None;
    if let Some(body) = src.keys {
        match KeysFn::parse(body) {
            Err(e) => out.diags.push(diag(e.code, e.line, e.what)),
            Ok(f) => match f.bake_params(&src.params) {
                Err(e) => out.diags.push(diag(e.code, e.line, e.what)),
                Ok(params) => {
                    let specs: Vec<PageSpec> = pages.iter().map(|p| PageSpec { page_id: p.page_id, slots: p.slots.clone() }).collect();
                    let mut budget = Budget::default();
                    match f.expand(&specs, &params, &mut budget) {
                        Ok(t) => {
                            out.table_bytes = t.encode().len();
                            table = Some(t);
                        }
                        Err(e) => out.diags.push(diag(e.code, e.line, e.what)),
                    }
                    out.fuel_used = budget.used;
                }
            },
        }
    }
    out.theme.keys = table;
    if out.diags.iter().any(|d| d.code.starts_with('E')) {
        return out;
    }
    let mut m = matrix.clone();
    if let Some(ops) = src.ops_per_key {
        m.ops_per_key = ops;
    }
    out.findings = matrix::run(&out.theme, pages, &m);
    for f in &out.findings {
        out.diags.push(diag(f.code.as_str(), 0, format!("page {:#06x} at {} pt ({:?}), text ×{}{}: {} [{} cases]", f.page_id, f.width, f.idiom, f.text_scale, if f.squeezed { ", squeezed" } else { "" }, f.detail, f.cases)));
    }
    out
}
