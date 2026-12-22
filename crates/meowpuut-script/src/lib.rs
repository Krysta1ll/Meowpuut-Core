#![forbid(unsafe_code)]
//! The front end of 喵嗚 / Mew, the language of `@meow 8.0`.
//!
//! The normative specification is `docs/mew/LANGUAGE.md`; this crate
//! implements the Rust part of its milestone L1. `DESIGN.md` beside this
//! crate's manifest is the map: modules, dependency direction, the data
//! model, and the four build stages with the specification sections and
//! diagnostic codes each one owns. `SPEC_NOTES.md` records every place where
//! the specification was ambiguous and which reading was taken.
//!
//! Everything here is a pure function from source text to a tree or
//! diagnostics. Nothing panics on any input, nothing reads a clock, a file or
//! the environment, and the same input always gives the same output.
//!
//! * [`mod@span`], [`mod@diag`], [`mod@limits`]: positions, diagnostics, limits.
//! * [`mod@lex`], [`mod@route`], [`mod@norm`]: tokens, version routing, the lenient
//!   pre-pass (stage S1).
//! * [`mod@ast`], [`mod@parse`], [`mod@fmt`]: the tree, the parser, the canonical
//!   formatter (stage S2).
//! * [`mod@host`], [`mod@ty`], [`mod@check`], [`mod@bound`]: host profiles, semantic types,
//!   the checker and the static bounds (stage S3).
//! * [`mod@fold`], [`mod@expand`]: bake-time evaluation and expansion to legacy text
//!   (stage S4).
//!
//! Not here, by design (extension points are marked in the modules named):
//! the bytecode VM and `MBC1`, the `MDL1` draw list, shader emission
//! ([`mod@expand`]), share codes and packages, the FFI, the legacy theme parser
//! ([`mod@expand`]), and the C-style shader front end ([`mod@check`]).

pub mod ast;
pub mod bound;
pub mod check;
pub mod diag;
pub mod drawlist;
pub mod expand;
pub mod fmt;
pub mod fold;
pub mod host;
mod json;
pub mod lex;
pub mod limits;
pub mod mbc;
pub mod mpl_prompt;
pub mod norm;
pub mod outfit;
pub mod parse;
pub mod report;
pub mod route;
pub mod shade;
pub mod share;
pub mod site;
pub mod span;
pub mod studio;
pub mod text;
pub mod theme_feel;
pub mod theme_keys;
pub mod ty;
pub mod version;
pub mod qr;
pub mod zj;

pub use diag::{Code, Diagnostic, Severity};
pub use expand::Expanded;
pub use fold::{Folded, ParamOverrides, ParamValue, Value};
pub use report::{CheckedSummary, ParamMeta, Parsed, Phase, Report};
pub use route::{Route, Routing};

// The functions below are the whole public pipeline (all four stages are
// built). Each runs the phases it needs and stops at the first one that
// reports an error; `Report::reached` says how far it got.

use diag::Sink;
use host::HostId;

/// What every entry point starts with: extraction, routing, the host, and
/// the tree when the input is on the N path.
struct Front {
    routing: Option<Routing>,
    host: Option<HostId>,
    sink: Sink,
    /// Set by [`Front::parse`] when the file parsed without any error.
    file: Option<ast::File>,
    /// What a pet host's program needs besides its source.
    pet: outfit::PetInputs,
    /// Set by the check of a pet host's program when it passed.
    built: Option<outfit::Built>,
}

/// Runs the phases up to [`Phase::Parsed`].
fn front(source: &str, host_override: Option<&str>) -> Front {
    let mut sink = Sink::new();
    let routing = route::classify(source, &mut sink);
    routed_front(source, host_override, sink, routing)
}

fn routed_front(source: &str, host_override: Option<&str>, mut sink: Sink, routing: Option<Routing>) -> Front {
    let host = routing.as_ref().and_then(|r| match host_override {
        // The caller's host replaces the header's `for` (SPEC_NOTES 11). It
        // means something on the N path only.
        Some(name) if r.route.is_new() => match host::resolve(name) {
            Some(found) => Some(found.host),
            None => {
                sink.push(route::unknown_host_diagnostic(name, r.header.span));
                None
            }
        },
        _ if r.unknown_host => None,
        _ => Some(r.header.host.as_ref().map_or(HostId::DEFAULT, |h| h.node)),
    });
    let mut front = Front { routing, host, sink, file: None, pet: outfit::PetInputs::default(), built: None };
    front.parse(source);
    front
}

impl Front {
    /// Parses an `8.x` file. The parser runs even after a header error, so
    /// one run reports every independent problem (§12.1); the tree is kept
    /// only when nothing so far is an error.
    fn parse(&mut self, source: &str) {
        let Some(routing) = &self.routing else {
            return;
        };
        let file = parse::parse_file(source, routing, &mut self.sink);
        if !self.sink.has_errors() {
            self.file = file;
        }
    }

    /// Runs the checker and the static bounds on a parsed file (stage S3).
    /// `None` when there is no tree, no host, or an error was reported.
    fn check(&mut self, source: &str) -> Option<CheckedSummary> {
        self.check_then(source, |_, _| ()).0
    }

    /// [`Front::check`], then `then` on the checked program when the check
    /// passed (stages S4: fold and expand). Its result is `None` exactly when
    /// the summary is.
    fn check_then<R>(
        &mut self,
        source: &str,
        then: impl FnOnce(&check::Checked<'_>, &mut Sink) -> R,
    ) -> (Option<CheckedSummary>, Option<R>) {
        self.check_with_policy(source, &|_| None, then)
    }

    fn check_with_policy<R>(
        &mut self,
        source: &str,
        literal_policy: &dyn Fn(&str) -> Option<String>,
        then: impl FnOnce(&check::Checked<'_>, &mut Sink) -> R,
    ) -> (Option<CheckedSummary>, Option<R>) {
        let Front { file, host, sink, pet, built, .. } = self;
        let (Some(file), Some(host)) = (file.as_ref(), *host) else {
            return (None, None);
        };
        let Some((checked, summary)) = check_file(file, source, host, literal_policy, sink) else {
            return (None, None);
        };
        if host.is_pet() {
            *built = outfit::build(&checked, pet, sink);
            if built.is_none() {
                return (None, None);
            }
        }
        let out = then(&checked, sink);
        (Some(summary), Some(out))
    }

    /// The report of the phases that ran, and the tree if parsing was one
    /// of them and succeeded.
    fn finish(self, checked: Option<CheckedSummary>) -> (Report, Option<ast::File>) {
        let reached = match (&self.routing, &self.file, &checked) {
            (None, _, _) => Phase::None,
            (Some(_), None, _) => Phase::Routed,
            (Some(_), Some(_), None) => Phase::Parsed,
            (Some(_), Some(_), Some(_)) => Phase::Checked,
        };
        (report_of(self.routing, self.host, self.sink, checked, reached), self.file)
    }
}

fn report_of(routing: Option<Routing>, host: Option<HostId>, sink: Sink, checked: Option<CheckedSummary>, reached: Phase) -> Report {
    let dropped = u32::try_from(sink.dropped()).unwrap_or(u32::MAX);
    let (diagnostics, notes) = sink.finish();
    Report { reached, routing, host, checked, diagnostics, notes, dropped }
}

/// The checker and the static bounds on a parsed file (stage S3); `None` when either reported an error.
fn check_file<'a>(
    file: &'a ast::File,
    source: &'a str,
    host: HostId,
    literal_policy: &dyn Fn(&str) -> Option<String>,
    sink: &mut Sink,
) -> Option<(check::Checked<'a>, CheckedSummary)> {
    let checked = check::analyze_with_policy(file, source, host, check::Gate::EMPTY, literal_policy, sink)?;
    let bounds = bound::analyze(&checked, sink);
    if sink.has_errors() {
        return None;
    }
    let summary = CheckedSummary {
        tier: checked.tier,
        caps: checked.caps,
        needs: checked.needs(),
        state_slots: checked.state_slots,
        save_slots: checked.save_slots,
        bounds: bounds.entries,
        params: checked
            .globals
            .params
            .iter()
            .map(|p| report::ParamMeta {
                name: p.decl.name.name.clone(),
                ty: p.ty.clone(),
                default: fold::param_default(p),
                range: p.range,
                step: p.range.and(check::param_step(p.decl)),
            })
            .collect(),
    };
    Some((checked, summary))
}

/// Parses one input: extraction, routing, normalisation, parsing.
///
/// `report.routing` says which path the input takes. Only an `8.x` header is
/// parsed; a legacy file gets its route and no tree. `file` is `Some` exactly
/// when `report.reached` is [`Phase::Parsed`]: the input is on the N path
/// and nothing in it, header included, is an error.
pub fn parse(source: &str) -> Parsed {
    let (report, file) = front(source, None).finish(None);
    Parsed { file, report }
}

/// What a stage produced, with the full report of the run that produced
/// it: the `N-NRM` repairs that were applied and every warning
/// survive success, so a caller runs the pipeline once per request.
#[derive(Clone, Debug, PartialEq)]
pub struct Output<T> {
    pub value: T,
    /// `reached` is the phase of the stage. `fold` and `expand` succeed only
    /// without errors; `format` succeeds whenever the file parses, so its
    /// report may hold the checker's errors (`reached` is then `Parsed`).
    pub report: Report,
}

/// The canonical form of one input (§13): what is exported and hashed.
///
/// `Err` carries the report when the input is not on the N path or does not
/// parse. Formatting does not need the program to pass the checker, but when
/// it does, `cart { needs: … }` is rewritten to the inferred set (§8.2). The
/// header always names the host (§2.1), so `@meow 8.0` and
/// `@meow 8.0 for keyboard.theme` have one canonical form. On success the
/// report holds the repairs `format` applied (`N-NRM-*`) and, when the file
/// checks, its warnings; when it does not check, `reached` is
/// [`Phase::Parsed`] and the checker's errors are in the report.
pub fn format(source: &str) -> Result<Output<String>, Box<Report>> {
    let mut front = front(source, None);
    let checked = front.check(source);
    let needs = checked.as_ref().map(|s| s.needs);
    match front.finish(checked) {
        (report, Some(file)) => Ok(Output { value: fmt::print(&file, source, &fmt::FmtOptions { needs }), report }),
        (report, None) => Err(Box::new(report)),
    }
}

/// Checks one input for a host and reports every independent problem, at
/// most ten (§12.1).
///
/// `host_override` is a host id or alias that replaces the header's `for`
/// (the FFI's `host` argument); `None` uses the header, and a header without
/// `for` means `keyboard.theme`. An unknown name is `E-HST-001`.
///
/// On success `reached` is [`Phase::Checked`] and the report has the tier,
/// the capabilities, the state and save slots and the static bounds.
pub fn check(source: &str, host_override: Option<&str>) -> Report {
    let mut front = front(source, host_override);
    let checked = front.check(source);
    front.finish(checked).0
}

/// Evaluates the bake-time constants of a checked program: every param (the
/// caller's value, clamped to its range and step, or the default) and every
/// top-level `let`, under the compile budget of §14.3.
///
/// `Err` carries the report of the furthest phase: the check's when the
/// program does not check, else `reached` is [`Phase::Checked`] and the
/// report holds the folding error (`E-BUD-001`, `E-LIM-005`, `E-SLT-003`).
/// On success the report is the check's, with `reached` [`Phase::Folded`].
pub fn fold(
    source: &str,
    host_override: Option<&str>,
    params: &ParamOverrides,
) -> Result<Output<Folded>, Box<Report>> {
    let mut front = front(source, host_override);
    let (summary, out) = front.check_then(source, |checked, sink| fold::constants(checked, params, sink));
    let folded = out.flatten();
    let reached = if folded.is_some() { Phase::Folded } else { Phase::Checked };
    staged(front, summary, folded, reached)
}

/// Expands a checked T0 or T1 program into a T0 declarative tree: params and
/// lets folded, slots evaluated and printed, generators unrolled, in legacy
/// text headed `@meow 6.0` (§2.3 C7, §3.1).
///
/// `Err` carries the report of the furthest phase: `reached` is
/// [`Phase::Folded`] when folding passed and expansion failed (`E-GEN-002`,
/// `E-SLT-003`, `E-BUD-001`), [`Phase::Checked`] when folding failed. On
/// success `reached` is [`Phase::Expanded`] and the report holds every note
/// and warning of the run.
pub fn expand(
    source: &str,
    host_override: Option<&str>,
    params: &ParamOverrides,
) -> Result<Output<Expanded>, Box<Report>> {
    let mut front = front(source, host_override);
    let (summary, out) = front.check_then(source, |checked, sink| bake(checked, source, params, sink));
    let (reached, expanded) = out.unwrap_or((Phase::Checked, None));
    staged(front, summary, expanded, reached)
}

/// Checks `source` as `pet.outfit` (the header's `for` is replaced) and
/// compiles it to an `MOF1` record (PET_OUTFIT §2.5). `params` are baked in;
/// `gars` are the baked garments on this device, which `base: gar:…` may
/// name. `Err` carries the report of the furthest phase.
pub fn compile_outfit(source: &str, params: &ParamOverrides, gars: &[outfit::GarInfo]) -> Result<Output<Vec<u8>>, Box<Report>> {
    let mut front = front(source, Some(HostId::PetOutfit.id()));
    front.pet = outfit::PetInputs { params: params.clone(), gars: gars.to_vec(), bodies: Vec::new() };
    let summary = front.check(source);
    let bytes = match front.built.take() {
        Some(outfit::Built::Outfit(o)) => Some(outfit::mof1::encode(&o)),
        _ => None,
    };
    staged(front, summary, bytes, Phase::Checked)
}

/// Checks `source` as `pet.pattern` and runs it once per cat its
/// `garment.for` names that `bodies` measures (PET_OUTFIT §3.1): the panels,
/// seams, pins and cloths `meowpuut-garment` bakes, 米米莫 first. The bodies
/// come from the cats' `MGB1` packs. `Err` carries the report of the furthest
/// phase.
pub fn evaluate_pattern(
    source: &str,
    params: &ParamOverrides,
    bodies: &[outfit::tables::Measures],
) -> Result<Output<Vec<outfit::Pattern>>, Box<Report>> {
    let mut front = front(source, Some(HostId::PetPattern.id()));
    front.pet = outfit::PetInputs { params: params.clone(), gars: Vec::new(), bodies: bodies.to_vec() };
    let summary = front.check(source);
    let patterns = match front.built.take() {
        Some(outfit::Built::Pattern(p)) => Some(p),
        _ => None,
    };
    staged(front, summary, patterns, Phase::Checked)
}

/// Checks `source` for `policy.host` (the header's `for` is replaced) and
/// compiles it to a verified `MBC1` module (LANGUAGE.md §16.2). `Err` carries
/// the report of the furthest phase; a compile failure is its last diagnostic.
pub fn compile_mbc(
    source: &str,
    policy: &mbc::Policy,
    params: &ParamOverrides,
) -> Result<Output<Vec<u8>>, Box<Report>> {
    let mut front = front(source, Some(policy.host.id()));
    let (summary, out) = front.check_then(source, |checked, sink| {
        mbc::compile_with_params(checked, policy, params).map_err(|e| sink.push(e.into_diagnostic())).ok()
    });
    staged(front, summary, out.flatten(), Phase::Checked)
}

/// What [`compile_mbc_cart`] gives: the module, the `cart` values and the lowered shaders.
pub type CompiledCart = (Vec<u8>, check::CartValues, Vec<shade::Emitted>);

/// [`compile_mbc`] that also hands back the folded `cart` values a host needs
/// to run the module (`pads` layout and style, `rate`; CANVAS.md §6.2, §12.2) and the
/// lowered `draw.shade` targets, in the order the module's `SHADE_RECT` ids index them.
pub fn compile_mbc_cart(
    source: &str,
    policy: &mbc::Policy,
    params: &ParamOverrides,
) -> Result<Output<CompiledCart>, Box<Report>> {
    let mut front = front(source, Some(policy.host.id()));
    let (summary, out) = front.check_then(source, |checked, sink| {
        let module = mbc::compile_with_params(checked, policy, params).map_err(|e| sink.push(e.into_diagnostic())).ok()?;
        let shaders = shade::emit_shade_targets(checked, params).map_err(|d| sink.push(*d)).ok()?;
        Some((module, checked.cart.clone(), shaders.into_iter().map(|(_, e)| e).collect()))
    });
    staged(front, summary, out.flatten(), Phase::Checked)
}

/// Everything one request needs from one run of the front end: the
/// full report, the canonical text and the expansion.
#[derive(Clone, Debug, PartialEq)]
pub struct Compiled {
    /// The furthest phase's report, notes and warnings included.
    pub report: Report,
    /// What [`format()`] gives, when the file parsed; `cart { needs }` is
    /// written back for the host the file was checked for.
    pub canonical: Option<String>,
    /// What [`expand()`] gives, when every phase passed.
    pub expanded: Option<Expanded>,
}

/// Parses, checks, folds and expands once, and formats the tree it parsed:
/// [`check()`], [`format()`] and [`expand()`] of one input without running
/// the front end three times.
pub fn compile(source: &str, host_override: Option<&str>, params: &ParamOverrides) -> Compiled {
    let mut front = front(source, host_override);
    let (summary, out) = front.check_then(source, |checked, sink| bake(checked, source, params, sink));
    let needs = summary.as_ref().map(|s| s.needs);
    let checked = summary.is_some();
    let (reached, expanded) = out.unwrap_or((Phase::Checked, None));
    let (mut report, file) = front.finish(summary);
    if checked {
        report.reached = reached;
    }
    let canonical = file.map(|f| fmt::print(&f, source, &fmt::FmtOptions { needs }));
    let expanded = expanded.filter(|_| !report.has_errors());
    Compiled { report, canonical, expanded }
}

/// The contrast sampling of §8.4a, run when the user lets go
/// of a slider: one param at a time over its sample points, every sample
/// folded, expanded and handed to `rules`, the caller's contrast validator
/// (the legacy pipeline's, C7), which returns why a sample fails. The report
/// is the check's plus `W-CON-001` for a failing sample or for fuel that ran
/// out; `Err` when the program does not check. Only BakeTheme runs samples.
pub fn sample_contrast(
    source: &str,
    host_override: Option<&str>,
    rules: &mut dyn FnMut(&expand::sample::Sample, &Expanded) -> Result<(), String>,
) -> Result<Output<expand::sample::Sampling>, Box<Report>> {
    let mut front = front(source, host_override);
    let (summary, out) = front.check_then(source, |checked, sink| expand::sample::contrast(checked, source, rules, sink));
    let (reached, samples) = out.unzip();
    staged(front, summary, samples, reached.unwrap_or(Phase::Checked))
}

/// Checks and bakes a standalone `keyboard.theme` script for the product importer.
/// The host supplies the literal safety and contrast policies. Legacy headers are
/// returned as a route so the caller can use the established legacy importer.
/// The shaders bound with `use` come back lowered to every target (L2).
pub fn bake_theme_import(
    source: &str,
    params: &ParamOverrides,
    literal_policy: &dyn Fn(&str) -> Option<String>,
    contrast: &mut dyn FnMut(&expand::sample::Sample, &Expanded) -> Result<(), String>,
) -> (Report, Option<Expanded>, Vec<shade::Emitted>) {
    let mut sink = Sink::new();
    let routing = route::classify_script(source, &mut sink);
    let mut front = routed_front(source, None, sink, routing);
    let counts = std::cell::Cell::new(false);
    let literal_policy = &|text: &str| {
        counts.set(counts.get() || matches!(text, "count" | "picks"));
        literal_policy(text)
    };
    if let Some(route) = &front.routing {
        if let Some(host) = &route.header.host {
            if host.node != HostId::DEFAULT {
                front.sink.push(Diagnostic::new(
                    Code::ETir001, host.span, "only `keyboard.theme` can be imported as a keyboard theme",
                ).fix("open this file in the tool for its declared host, or write a `for keyboard.theme` theme."));
                front.file = None;
            }
        }
    }
    let (summary, out) = front.check_with_policy(source, literal_policy, |checked, sink| {
        // How often a word was chosen is for the app's own skins; every way to name it is a literal of the program.
        if counts.get() && calls_draw(checked, "follow") {
            sink.push(Diagnostic::new(Code::ESaf001, checked.file.header.span, "an imported theme cannot follow the words that were chosen")
                .fix("remove `draw.follow(\"count\" / \"picks\", ...)`."));
        }
        let (phase, expanded) = bake(checked, source, params, sink);
        let mut shaders = Vec::new();
        if let Some(expanded) = &expanded {
            if !expanded.shaders.is_empty() {
                match shade::emit(checked, params) {
                    Ok(emitted) => shaders = emitted,
                    Err(d) => {
                        sink.push(*d);
                    }
                }
            }
            if !checked.globals.params.is_empty() {
                expand::sample::contrast(checked, source, contrast, sink);
            }
        }
        (phase, expanded.map(|e| (e, shaders)))
    });
    let (phase, baked) = out.unwrap_or((Phase::Checked, None));
    match staged(front, summary, baked, phase) {
        Ok(out) => {
            let (expanded, shaders) = out.value;
            (out.report, Some(expanded), shaders)
        }
        Err(report) => (*report, None, Vec::new()),
    }
}

/// Folding then expansion of a checked program, with the phase reached.
fn bake(checked: &check::Checked<'_>, source: &str, params: &ParamOverrides, sink: &mut Sink) -> (Phase, Option<Expanded>) {
    let (phase, result, _) = expand::bake_with(checked, source, params, fold::Budget::COMPILE);
    (phase, result.map_err(|d| sink.push(*d)).ok())
}

/// The result of a stage after the check: the value with the report, or
/// the report alone; either way with the phase the pipeline reached.
fn staged<T>(front: Front, summary: Option<CheckedSummary>, out: Option<T>, reached: Phase) -> Result<Output<T>, Box<Report>> {
    let checked = summary.is_some();
    let (mut report, _) = front.finish(summary);
    if checked {
        report.reached = reached;
    }
    match out {
        Some(value) if !report.has_errors() => Ok(Output { value, report }),
        _ => Err(Box::new(report)),
    }
}

/// Evaluates a checked T1 `view` (`deco.*` or `keyboard.theme` `backdrop`/`overlay`) directly to `MDL1`.
pub fn bake_view_mdl(
    source: &str,
    host_override: Option<&str>,
    params: &ParamOverrides,
    view_name: Option<&str>,
    env: &drawlist::view_eval::ViewEnv,
    budget: drawlist::BudgetCfg,
) -> Result<Output<Vec<u8>>, Box<Report>> {
    let program = parse_view(source, host_override)?;
    let view = program.check()?;
    let folded = view.fold(params)?;
    let value = view.eval_mdl(&folded, view_name, env, budget)?;
    Ok(Output { value, report: view.report(Phase::Expanded) })
}

/// A T1 `view` program parsed once, so a host that redraws every frame checks it once
/// ([`ViewProgram::check`]) and then only folds and evaluates.
pub struct ViewProgram<'s> {
    source: &'s str,
    file: ast::File,
    host: HostId,
    routing: Option<Routing>,
    sink: Sink,
}

/// Extraction, routing and parsing of a view program; the report when any of them failed.
pub fn parse_view<'s>(source: &'s str, host_override: Option<&str>) -> Result<ViewProgram<'s>, Box<Report>> {
    let mut front = front(source, host_override);
    match (front.file.is_some(), front.host) {
        (true, Some(host)) => Ok(ViewProgram {
            source,
            file: front.file.take().expect("checked is_some above"),
            host,
            routing: front.routing,
            sink: front.sink,
        }),
        _ => Err(Box::new(front.finish(None).0)),
    }
}

impl ViewProgram<'_> {
    /// The parsed tree (e.g. for a host reading the program's own `kit { }`).
    pub fn file(&self) -> &ast::File {
        &self.file
    }

    /// The checker and static bounds, once; the checked program borrows this tree.
    pub fn check(&self) -> Result<CheckedView<'_>, Box<Report>> {
        let mut sink = self.sink.clone();
        match check_file(&self.file, self.source, self.host, &|_| None, &mut sink) {
            Some((checked, summary)) => Ok(CheckedView { checked, summary, sink, routing: self.routing.clone(), host: self.host }),
            None => Err(Box::new(report_of(self.routing.clone(), Some(self.host), sink, None, Phase::Parsed))),
        }
    }
}

/// A checked view program: [`CheckedView::fold`] and [`CheckedView::eval_mdl`] never re-parse or re-check.
pub struct CheckedView<'p> {
    checked: check::Checked<'p>,
    summary: CheckedSummary,
    sink: Sink,
    routing: Option<Routing>,
    host: HostId,
}

impl CheckedView<'_> {
    pub fn summary(&self) -> &CheckedSummary {
        &self.summary
    }

    /// The run's report (warnings and `N-NRM` notes of the parse and check), at phase `reached`.
    pub fn report(&self, reached: Phase) -> Report {
        report_of(self.routing.clone(), Some(self.host), self.sink.clone(), Some(self.summary.clone()), reached)
    }

    /// Folds the program's params and top-level lets (stage S4) and lowers its `draw.shade`
    /// targets with the same params, so a host folding once evaluates many frames without re-lowering.
    pub fn fold(&self, params: &ParamOverrides) -> Result<FoldedView, Box<Report>> {
        let mut sink = self.sink.clone();
        let Some(folded) = fold::constants(&self.checked, params, &mut sink) else {
            return Err(self.failed(sink, Phase::Checked));
        };
        match shade::emit_shade_targets(&self.checked, params) {
            Ok(shade) => Ok(FoldedView { folded, shade }),
            Err(d) => {
                sink.push(*d);
                Err(self.failed(sink, Phase::Folded))
            }
        }
    }

    /// Evaluates `view_name` (the unnamed view for `None`) with `folded` into validated-shape `MDL1` bytes.
    pub fn eval_mdl(
        &self,
        folded: &FoldedView,
        view_name: Option<&str>,
        env: &drawlist::view_eval::ViewEnv,
        budget: drawlist::BudgetCfg,
    ) -> Result<Vec<u8>, Box<Report>> {
        let fuel = u64::from(self.checked.profile.budgets.fuel_view.unwrap_or(200_000));
        let mut enc = drawlist::Encoder::new(env.box_w, env.box_h, budget);
        // `SHADE` ops name a shader by id only; the lowered source must precede them
        // in the same list or GPU replayers have nothing to compile.
        let accent = env.kit_colors.get("accent").map_or(0, |c| {
            c.iter().fold(0u32, |acc, &v| (acc << 8) | (v.clamp(0.0, 1.0) * 255.0).round() as u32)
        });
        for (shader_id, emitted) in &folded.shade {
            for target in shade::Target::ALL {
                if !enc.shader_def_target(*shader_id, target, 255, accent, emitted.source(target)) {
                    let name = &self.checked.globals.fns[usize::from(*shader_id)].name;
                    let mut sink = self.sink.clone();
                    sink.push(Diagnostic::new(
                        Code::EBud004,
                        name.span,
                        format!("the {} source of `{}` does not fit the view's draw-list budget", target.name(), name.name),
                    ));
                    return Err(self.failed(sink, Phase::Folded));
                }
            }
        }
        drawlist::view_eval::eval_view_into(&self.checked, &folded.folded, view_name, env, enc, fuel)
            .map(|(done, _)| done.finish())
            .map_err(|d| {
                let mut sink = self.sink.clone();
                sink.push(*d);
                self.failed(sink, Phase::Folded)
            })
    }

    fn failed(&self, sink: Sink, reached: Phase) -> Box<Report> {
        Box::new(report_of(self.routing.clone(), Some(self.host), sink, Some(self.summary.clone()), reached))
    }
}

/// A view's folded constants and its `draw.shade` targets lowered with the same params
/// (shader id = the `SHADE` op's function index).
pub struct FoldedView {
    folded: Folded,
    shade: Vec<(u16, shade::Emitted)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeMdlBake {
    pub base: Option<String>,
    pub expanded: Expanded,
    pub shaders: Vec<shade::Emitted>,
    pub backdrop_mdl: Option<Vec<u8>>,
    pub overlay_mdl: Option<Vec<u8>>,
    /// `view keycap` baked once per key of the layout, in key order (C6 #2); empty when the theme has none.
    pub key_views: Vec<Vec<u8>>,
    /// The views may draw differently at another clock: the program calls `draw.field`, the only host call a view
    /// is handed the clock through (`ViewEnv::clock_ms`). Otherwise the bake at any clock is this one.
    pub views_use_clock: bool,
}

/// Whether the program calls `draw.field` anywhere: its views' only way to the clock, and the reason their budget is
/// wider. Conservative: a call on a path never taken still counts.
fn calls_field(checked: &check::Checked<'_>) -> bool {
    calls_draw(checked, "field")
}

fn calls_draw(checked: &check::Checked<'_>, name: &str) -> bool {
    checked.res.iter().any(|r| matches!(r, Some(check::Res::Host(h)) if h.ns == check::sig::host::Ns::Draw && h.name == name))
}

/// A `keyboard.theme` view, baked once: 2048 ops, 256 KiB.
const THEME_VIEW_BUDGET: drawlist::BudgetCfg = drawlist::BudgetCfg {
    max_bytes: 256 * 1024,
    max_ops: 2048,
    max_area_units: 2048,
    max_glyphs: 64,
};

/// The most keys a `view keycap` is run for (plan v2.1 §4 C6), and what each may draw.
const KEY_VIEW_KEYS: usize = 128;
const KEY_VIEW_OPS: u16 = 128;
const KEY_VIEW_BYTES: usize = 10 * 1024;
/// Every op takes a whole unit at least, a 64th of the view: room for the small parts of a key, whatever its size.
const KEY_VIEW_AREA_UNITS: u32 = 96;
/// And as many layers over all of the key. A space bar and the sheet the expanded words lie on take more of a low, wide
/// view (a phone on its side, a tablet) than of a tall one: the same drawing has to fit on both.
const KEY_VIEW_LAYERS: f32 = 16.0;
/// The drop over a held key is larger than its key, and there is one of it.
const POPOVER_AREA_UNITS: u32 = 512;
const KEY_VIEW_DEPTH: usize = 6;

fn key_view_depth(list: &[u8]) -> usize {
    let Ok((_, ops)) = drawlist::OpIter::new_checked(list, usize::MAX, u16::MAX) else { return usize::MAX };
    let (mut depth, mut deepest) = (0usize, 0usize);
    for op in ops {
        match op.opcode {
            drawlist::OP_PUSH => {
                depth += 1;
                deepest = deepest.max(depth);
            }
            drawlist::OP_POP => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}

/// `view keycap`, `view popover`: run once for each of `env.keys` with `thisKey.*` set to it, each into its own small
/// list (`view bar` and `view pill` have no key: once, into the one box). The fuel is shared, so a heavy view over many keys runs out
/// as one view would. A view that leaves anything out to fit (128 ops, 10 KiB, 96 area units and 16 layers a key) is `E-BUD-004`,
/// as every other view.
fn eval_key_views(
    checked: &check::Checked<'_>,
    folded: &Folded,
    env: &drawlist::view_eval::ViewEnv,
    name: &str,
) -> Result<Vec<Vec<u8>>, Box<Diagnostic>> {
    let Some(span) = checked.file.items.iter().find_map(|i| match &i.kind {
        ast::ItemKind::View(v) if v.name.as_ref().map(|n| n.name.as_str()) == Some(name) => Some(i.span),
        _ => None,
    }) else {
        return Ok(Vec::new());
    };
    if env.keys.len() > KEY_VIEW_KEYS {
        return Err(Box::new(Diagnostic::new(Code::EBud004, span, format!("view `{name}` is run for at most {KEY_VIEW_KEYS} keys, the layout has {}", env.keys.len()))));
    }
    let boxed = matches!(name, "bar" | "pill" | "chevron");
    let runs = if boxed { 1 } else { env.keys.len() };
    let per_key = drawlist::BudgetCfg { max_bytes: KEY_VIEW_BYTES, max_ops: KEY_VIEW_OPS, max_area_units: KEY_VIEW_AREA_UNITS, max_glyphs: 8 };
    let budget = match name {
        "keycap" => per_key,
        // Larger than its key, but only one is ever on the list.
        "popover" => drawlist::BudgetCfg { max_bytes: 16 * 1024, max_area_units: POPOVER_AREA_UNITS, ..per_key },
        _ => THEME_VIEW_BUDGET,
    };
    let mut fuel = u64::from(checked.profile.budgets.fuel_view.unwrap_or(400_000));
    let mut out = Vec::with_capacity(env.keys.len());
    let mut key_env = env.clone();
    for i in 0..runs {
        key_env.cur_key = (!boxed).then_some(i);
        let budget = if name == "keycap" {
            let k = &env.keys[i];
            let units = 64.0 * k.w * k.h / (env.box_w * env.box_h).max(1.0);
            drawlist::BudgetCfg { max_area_units: KEY_VIEW_AREA_UNITS + (KEY_VIEW_LAYERS * units.clamp(0.0, 64.0)).ceil() as u32, ..budget }
        } else {
            budget
        };
        let enc = drawlist::Encoder::new(env.box_w, env.box_h, budget);
        let (done, spent) = drawlist::view_eval::eval_view_into(checked, folded, Some(name), &key_env, enc, fuel)?;
        fuel = fuel.saturating_sub(spent);
        if let Some(what) = done.over_budget() {
            return Err(Box::new(Diagnostic::new(Code::EBud004, span, format!("view `{name}` is over its budget for key {i}: {what}"))));
        }
        let list = done.finish();
        // It runs inside the key's own `PUSH` (and the dimmed key's alpha), so it gets 6 of the 8 levels.
        if key_view_depth(&list) > KEY_VIEW_DEPTH {
            return Err(Box::new(Diagnostic::new(Code::EBud004, span, format!("view `{name}` nests `draw.push` more than {KEY_VIEW_DEPTH} deep"))));
        }
        out.push(list);
    }
    Ok(out)
}

fn eval_theme_views(
    checked: &check::Checked<'_>,
    folded: &Folded,
    env: &drawlist::view_eval::ViewEnv,
) -> Result<(Option<Vec<u8>>, Option<Vec<u8>>), Box<Diagnostic>> {
    // `HOSTS.md` §5.5 caps ordinary theme views at `THEME_VIEW_BUDGET`: 256 KiB / 2048 ops / 2048 area / 64 glyphs.
    // `draw.field` appends its sub-list via `append_list` (which checks bytes/ops only, never
    // area/glyphs); widen only bytes/ops when the checked program calls `draw.field`, staying
    // at half of `KEYBOARD_THEME` (1 MiB / 65 535 ops) so keycaps and overlay still fit.
    let view_budget = if calls_field(checked) {
        drawlist::BudgetCfg { max_bytes: 512 * 1024, max_ops: 32_768, ..THEME_VIEW_BUDGET }
    } else {
        THEME_VIEW_BUDGET
    };
    let fuel = u64::from(checked.profile.budgets.fuel_view.unwrap_or(400_000));
    let view_span = |want: &str| {
        checked.file.items.iter().find_map(|i| match &i.kind {
            ast::ItemKind::View(v) if v.name.as_ref().map(|n| n.name.as_str()) == Some(want) => Some(i.span),
            _ => None,
        })
    };
    let run_opt = |want: &str| -> Result<Option<Vec<u8>>, Box<Diagnostic>> {
        let Some(span) = view_span(want) else {
            return Ok(None);
        };
        let enc = drawlist::Encoder::new(env.box_w, env.box_h, view_budget);
        let (done, _) = drawlist::view_eval::eval_view_into(checked, folded, Some(want), env, enc, fuel)?;
        // What a view leaves out to fit is a view that is not drawn as written: say so, never draw part of it.
        if let Some(what) = done.over_budget() {
            return Err(Box::new(Diagnostic::new(Code::EBud004, span, format!("view `{want}` is over its budget: {what}"))));
        }
        Ok(Some(done.finish()))
    };
    Ok((run_opt("backdrop")?, run_opt("overlay")?))
}

/// The program's local image references in slot order (`L§9.5`, `C§8.11`):
/// the order `asset.image` resolves against and `MBC1` `ext_table` records.
pub fn image_ids(source: &str, host_override: Option<&str>) -> Result<Output<Vec<host::ImageId>>, Box<Report>> {
    let mut front = front(source, host_override);
    let (summary, out) = front.check_then(source, |checked, _| {
        checked.images.iter().map(|id| host::ImageId::parse(id).expect("checker validated image ids")).collect()
    });
    staged(front, summary, out, Phase::Checked)
}

/// Checks, folds, expands a `@meow 8.0 for keyboard.theme` program, lowers any bound L2
/// `deckShader` / `capShader` functions, and evaluates optional T1 `view backdrop` / `view overlay`
/// blocks into `MDL1`.
pub fn bake_theme_for_kdl(
    source: &str,
    params: &ParamOverrides,
    env: &drawlist::view_eval::ViewEnv,
) -> Result<Output<ThemeMdlBake>, Box<Report>> {
    let mut front = front(source, Some("keyboard.theme"));
    let (summary, out) = front.check_then(source, |checked, sink| {
        let Some(folded) = fold::constants(checked, params, sink) else {
            return (Phase::Checked, None);
        };
        let Some(expanded) = expand::expand(checked, source, &folded, sink) else {
            return (Phase::Folded, None);
        };
        let shaders = if expanded.shaders.is_empty() {
            Vec::new()
        } else {
            match shade::emit(checked, params) {
                Ok(emitted) => emitted,
                Err(d) => {
                    sink.push(*d);
                    return (Phase::Folded, None);
                }
            }
        };
        let (backdrop_mdl, overlay_mdl) = match eval_theme_views(checked, &folded, env) {
            Ok(v) => v,
            Err(d) => {
                sink.push(*d);
                return (Phase::Folded, None);
            }
        };
        let key_views = match eval_key_views(checked, &folded, env, "keycap") {
            Ok(v) => v,
            Err(d) => {
                sink.push(*d);
                return (Phase::Folded, None);
            }
        };
        let base = checked.file.header.base.as_ref().map(|b| b.node.as_str().to_string());
        let views_use_clock = (backdrop_mdl.is_some() || overlay_mdl.is_some()) && calls_field(checked);
        (Phase::Expanded, Some(ThemeMdlBake { base, expanded, shaders, backdrop_mdl, overlay_mdl, key_views, views_use_clock }))
    });
    let (reached, val) = out.unwrap_or((Phase::Checked, None));
    staged(front, summary, val, reached)
}

/// Evaluates only `view` (`popover`: once a key, `bar` and `pill`: once) of a `keyboard.theme` program; empty when it has none.
/// Their boxes come from the model the theme was built into, so they run after [`bake_theme_for_kdl`].
pub fn bake_key_views_for_kdl(
    source: &str,
    params: &ParamOverrides,
    env: &drawlist::view_eval::ViewEnv,
    view: &str,
) -> Result<Output<Vec<Vec<u8>>>, Box<Report>> {
    let mut front = front(source, Some("keyboard.theme"));
    let (summary, out) = front.check_then(source, |checked, sink| {
        let Some(folded) = fold::constants(checked, params, sink) else {
            return (Phase::Checked, None);
        };
        match eval_key_views(checked, &folded, env, view) {
            Ok(v) => (Phase::Expanded, Some(v)),
            Err(d) => {
                sink.push(*d);
                (Phase::Folded, None)
            }
        }
    });
    let (reached, val) = out.unwrap_or((Phase::Checked, None));
    staged(front, summary, val, reached)
}

/// Re-evaluates only the optional `view backdrop` / `view overlay` blocks of a
/// `@meow 8.0 for keyboard.theme` program for a live frame (skipping expansion and shader emit).
pub fn bake_theme_views_for_kdl(
    source: &str,
    params: &ParamOverrides,
    env: &drawlist::view_eval::ViewEnv,
) -> Result<Output<(Option<Vec<u8>>, Option<Vec<u8>>)>, Box<Report>> {
    let mut front = front(source, Some("keyboard.theme"));
    let (summary, out) = front.check_then(source, |checked, sink| {
        let Some(folded) = fold::constants(checked, params, sink) else {
            return (Phase::Checked, None);
        };
        match eval_theme_views(checked, &folded, env) {
            Ok(v) => (Phase::Expanded, Some(v)),
            Err(d) => {
                sink.push(*d);
                (Phase::Folded, None)
            }
        }
    });
    let (reached, val) = out.unwrap_or((Phase::Checked, None));
    staged(front, summary, val, reached)
}
