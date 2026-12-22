//! What the website's AI 工坊 runs on a generated or saved `@meow 8.0`
//! program: the whole front end for the host the user asked for, then the
//! verifier of what that host executes: a theme's legacy expansion, shaders
//! and `view backdrop`/`overlay` draw lists; every baked view's `MDL1` draw
//! list (`drawlist::validate`); a live program's verified `MBC1` module. A
//! program that passes here is one the apps accept, with the policies the
//! app importer uses (`meowpuut-theme-import`), supplied by the caller.
//!
//! The prompt that asks a model for such a program is [`crate::mpl_prompt`];
//! both read the same host, capability and budget tables.

use crate::diag::{Code, Diagnostic};
use crate::drawlist::{self, view_eval::ViewEnv, BudgetCfg, Encoder};
use crate::host::{Exec, HostId, ViewSpace};
use crate::{ast, check, diag::Sink, expand, fold, mbc, shade, Expanded, Folded, Output, ParamOverrides, Phase, Report};

/// The product policies of the app importer ([`crate::bake_theme_import`]).
pub struct Policies<'a> {
    /// The text screen for every string literal; `Some(why)` rejects it.
    pub literal: &'a dyn Fn(&str) -> Option<String>,
    /// The legacy pipeline's contrast rule for one slider sample of a theme.
    pub contrast: &'a mut dyn FnMut(&expand::sample::Sample, &Expanded) -> Result<(), String>,
    /// The cats' measurements a `pet.pattern` is cut to (their `MGB1` body
    /// packs carry them; Meowpuut-Pets `assets/outfits/BODY.toml` is a copy).
    /// A cat without them is not cut: only the pattern's structure is checked.
    pub bodies: &'a [crate::outfit::tables::Measures],
}

/// One baked `view`: its name (`None` for the unnamed view) and its draw list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BakedView {
    pub name: Option<String>,
    pub ops: u16,
    pub bytes: usize,
}

/// What the host runs, verified.
#[derive(Clone, Debug, PartialEq)]
pub enum Artifact {
    /// `keyboard.theme`: the legacy expansion, the number of lowered shader
    /// functions, and the `backdrop`/`overlay` draw lists it has.
    Theme { expanded: Expanded, shaders: usize, views: Vec<BakedView> },
    /// `deco.widget`, `deco.island`, `deco.lock`, `deco.icon`.
    Views(Vec<BakedView>),
    /// A live host (`keyboard.canvas`, `deco.wallpaper`, …): the `MBC1` size.
    Program { mbc_bytes: usize },
    /// `kit`: data only.
    Data,
    /// `pet.outfit`: the `MOF1` size.
    Outfit { mof1_bytes: usize },
    /// `pet.pattern`: the cats it ran for and the panels of each.
    Pattern { cats: usize, panels: usize },
}

/// A passed verify: what the host runs, and the diagnostics whose code is
/// [`Code::not_drawn_yet`], moved out of the report: valid Mew the shipping
/// renderer draws, shown to the user, never a strict failure.
#[derive(Clone, Debug, PartialEq)]
pub struct Verified {
    pub artifact: Artifact,
    pub notices: Vec<Diagnostic>,
}

/// The studio's strict policy: a passed verify still fails on every warning
/// left in its report (notices are not there).
pub fn strict_failures(out: &Output<Verified>) -> Vec<Diagnostic> {
    out.report.diagnostics.iter().filter(|d| d.severity() == crate::diag::Severity::Warning).cloned().collect()
}

fn split_notices(out: Output<Artifact>) -> Output<Verified> {
    let Output { value, mut report } = out;
    let (notices, rest) = report.diagnostics.into_iter().partition(|d| d.code.not_drawn_yet());
    report.diagnostics = rest;
    Output { value: Verified { artifact: value, notices }, report }
}

/// Checks `source` as a program for `host` and verifies what that host
/// runs, with every param at its default. A header that names another host
/// is `E-TIR-001`. `Err` carries the report of the furthest phase; on
/// success the report holds the run's warnings (contrast samples included)
/// and [`Verified::notices`] the not-drawn-yet ones.
pub fn verify(source: &str, host: HostId, policies: Policies<'_>) -> Result<Output<Verified>, Box<Report>> {
    verify_artifact(source, host, policies).map(split_notices)
}

fn verify_artifact(source: &str, host: HostId, policies: Policies<'_>) -> Result<Output<Artifact>, Box<Report>> {
    let mut front = crate::front(source, None);
    if let Some(route) = front.routing.as_ref().filter(|r| r.route.is_new()) {
        let declared = route.header.host.as_ref().map_or(HostId::DEFAULT, |h| h.node);
        if declared != host {
            let span = route.header.host.as_ref().map_or(route.header.span, |h| h.span);
            front.sink.push(
                Diagnostic::new(Code::ETir001, span, format!("this program is for `{}`, not `{}`", declared.id(), host.id()))
                    .fix(format!("write the header `@meow 8.0 for {}`.", host.id())),
            );
            front.file = None;
        }
    }
    let params = ParamOverrides::default();
    let Policies { literal, contrast, bodies } = policies;
    front.pet.bodies = bodies.to_vec();
    let (summary, out) = front.check_with_policy(source, literal, |checked, sink| match checked.profile.exec {
        Exec::BakeTheme => theme(checked, source, &params, contrast, sink),
        Exec::BakeViews => views(checked, &params, sink),
        Exec::Live => {
            let policy = mbc::Policy { host: checked.host, granted: checked.profile.caps };
            match mbc::compile_with_params(checked, &policy, &params) {
                Ok(bytes) => (Phase::Expanded, Some(Artifact::Program { mbc_bytes: bytes.len() })),
                Err(e) => {
                    sink.push(e.into_diagnostic());
                    (Phase::Checked, None)
                }
            }
        }
        Exec::DataOnly => (Phase::Checked, Some(Artifact::Data)),
        // The pet stage of the check built it; it is taken below.
        Exec::Outfit | Exec::Pattern => (Phase::Expanded, None),
    });
    let (reached, mut artifact) = out.unwrap_or((Phase::Checked, None));
    match front.built.take() {
        Some(crate::outfit::Built::Outfit(o)) => artifact = Some(Artifact::Outfit { mof1_bytes: crate::outfit::mof1::encode(&o).len() }),
        Some(crate::outfit::Built::Pattern(p)) => {
            artifact = Some(Artifact::Pattern { cats: p.len(), panels: p.first().map_or(0, |c| c.panels.len()) });
        }
        None => {}
    }
    crate::staged(front, summary, artifact, reached)
}

/// What [`verify_component`] found: the script the component is checked
/// and previewed as, and the verdict on it with every span on the
/// component's own text.
pub struct ComponentVerdict {
    /// A theme piece merged onto the neutral theme; the component's own text
    /// for a whole host. `None` when the component failed before merging
    /// (parse errors, `E-STU-001`).
    pub merged: Option<String>,
    pub result: Result<Output<Verified>, Box<Report>>,
}

/// STUDIO_V2 §4.3: one studio component. Its header names the component's
/// host and it holds only the component's sections (`E-STU-001`); a theme
/// piece is merged onto the neutral theme, which declares no names, so a
/// `let`/`fn` of another component is simply unknown (`E-NAM-001`). The
/// merged script goes through the full [`verify`].
pub fn verify_component(source: &str, component: crate::studio::Component, policies: Policies<'_>) -> ComponentVerdict {
    let parsed = crate::parse(source);
    let Some(file) = parsed.file.as_ref() else {
        return ComponentVerdict { merged: None, result: Err(Box::new(parsed.report)) };
    };
    let foreign = crate::studio::check_ownership(file, source, component);
    if !foreign.is_empty() {
        let mut report = parsed.report.clone();
        report.diagnostics.extend(foreign);
        report.diagnostics.sort_by_key(|d| (d.span.start, d.span.end));
        return ComponentVerdict { merged: None, result: Err(Box::new(report)) };
    }
    if !component.is_theme_piece() {
        return ComponentVerdict { merged: Some(source.to_string()), result: verify(source, component.host(), policies) };
    }
    let merged = crate::studio::merge::onto_neutral(file, source, component);
    let result = match verify_artifact(&merged.source, HostId::KeyboardTheme, policies) {
        Ok(out) => Ok(split_notices(Output { value: out.value, report: merged.map_report(out.report, &parsed.report) })),
        Err(report) => Err(Box::new(merged.map_report(*report, &parsed.report))),
    };
    ComponentVerdict { merged: Some(merged.source), result }
}

/// The importer's bake (fold, expand, shaders, contrast samples), the keys
/// the keyboard draw list knows ([`crate::theme_keys`]) and the KDL bake's
/// `backdrop`/`overlay` views (`bake_theme_for_kdl`).
fn theme(
    checked: &check::Checked<'_>,
    source: &str,
    params: &ParamOverrides,
    contrast: &mut dyn FnMut(&expand::sample::Sample, &Expanded) -> Result<(), String>,
    sink: &mut Sink,
) -> (Phase, Option<Artifact>) {
    let Some(folded) = fold::constants(checked, params, sink) else {
        return (Phase::Checked, None);
    };
    let Some(expanded) = expand::expand(checked, source, &folded, sink) else {
        return (Phase::Folded, None);
    };
    let shaders = if expanded.shaders.is_empty() {
        0
    } else {
        match shade::emit(checked, params) {
            Ok(emitted) => emitted.len(),
            Err(d) => {
                sink.push(*d);
                return (Phase::Folded, None);
            }
        }
    };
    if !checked.globals.params.is_empty() {
        expand::sample::contrast(checked, source, contrast, sink);
    }
    crate::theme_keys::audit(checked.file, source, sink);
    let env = ViewEnv::default();
    let views = match crate::eval_theme_views(checked, &folded, &env) {
        Ok((backdrop, overlay)) => [("backdrop", backdrop), ("overlay", overlay)]
            .into_iter()
            .filter_map(|(name, mdl)| mdl.map(|bytes| baked(checked.host, Some(name), &bytes)))
            .collect(),
        Err(d) => {
            sink.push(*d);
            return (Phase::Folded, None);
        }
    };
    (Phase::Expanded, Some(Artifact::Theme { expanded, shaders, views }))
}

/// Every `view` of a baked-views host, in the host's own view budget.
fn views(checked: &check::Checked<'_>, params: &ParamOverrides, sink: &mut Sink) -> (Phase, Option<Artifact>) {
    let Some(folded) = fold::constants(checked, params, sink) else {
        return (Phase::Checked, None);
    };
    let host = checked.host;
    let budget = view_budget(host);
    let fuel = u64::from(checked.profile.budgets.fuel_view.unwrap_or_else(|| unbudgeted(host, "view fuel")));
    let mut env = ViewEnv::default();
    if let ViewSpace::Fixed { w, h } = checked.profile.space {
        env.box_w = f32::from(w);
        env.box_h = f32::from(h);
    }
    let mut out = Vec::new();
    for name in view_names(checked) {
        match bake_one(checked, &folded, name, &env, budget, fuel) {
            Ok(bytes) => out.push(baked(checked.host, name, &bytes)),
            Err(d) => {
                sink.push(*d);
                return (Phase::Folded, None);
            }
        }
    }
    (Phase::Expanded, Some(Artifact::Views(out)))
}

/// The `MDL1` budget of one view of a baked-views host, from its row.
pub fn view_budget(host: HostId) -> BudgetCfg {
    let b = &host.profile().budgets;
    BudgetCfg {
        max_bytes: BudgetCfg::WIDGET_VIEW.max_bytes,
        max_ops: b.draw_ops.map_or_else(|| unbudgeted(host, "draw ops"), |n| u16::try_from(n).expect("draw_ops fits MDL1")),
        max_area_units: b.area_units.unwrap_or_else(|| unbudgeted(host, "area")),
        max_glyphs: b.glyphs,
    }
}

fn unbudgeted(host: HostId, what: &str) -> ! {
    panic!("host `{}` bakes views but budgets no {what}", host.id())
}

fn view_names<'c>(checked: &'c check::Checked<'_>) -> Vec<Option<&'c str>> {
    let items = checked.file.items.iter();
    items
        .filter_map(|i| match &i.kind {
            ast::ItemKind::View(v) => Some(v.name.as_ref().map(|n| n.name.as_str())),
            _ => None,
        })
        .collect()
}

fn bake_one(
    checked: &check::Checked<'_>,
    folded: &Folded,
    name: Option<&str>,
    env: &ViewEnv,
    budget: BudgetCfg,
    fuel: u64,
) -> Result<Vec<u8>, Box<Diagnostic>> {
    let enc = Encoder::new(env.box_w, env.box_h, budget);
    let (done, _) = drawlist::view_eval::eval_view_into(checked, folded, name, env, enc, fuel)?;
    Ok(done.finish())
}

/// The encoder only writes valid `MDL1`; a list that fails the replayers'
/// validator is a bug in the encoder, never in the program.
fn baked(host: HostId, name: Option<&str>, bytes: &[u8]) -> BakedView {
    let header = drawlist::validate(bytes, bytes.len(), u16::MAX)
        .unwrap_or_else(|e| panic!("MDL1 encoder wrote an invalid list for {} view {name:?}: {e:?}", host.id()));
    BakedView { name: name.map(str::to_string), ops: header.op_count, bytes: bytes.len() }
}
