#![forbid(unsafe_code)]
//! The studio documents of `mew.wasm` v2 (STUDIO_V2 §4): `site::verify`,
//! `site::verify_component`, `studio::combine` and the component cards,
//! each as one JSON document. Policies are the app importer's
//! (`meowpuut_theme_import::{literal_policy, contrast_policy}`), the same
//! ones the website server links natively.

use crate::run::{diagnostic_list, diagnostics, DiagnosticOut};
use meowpuut_script::host::{self, HostId};
use meowpuut_script::site::{self, Artifact, Policies, Verified};
use meowpuut_script::studio::{self, CombineError, Component, Head};
use meowpuut_script::{Output, Report};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Debug)]
pub struct ArtifactOut {
    /// `theme`, `views`, `program` or `data`.
    pub kind: &'static str,
    pub shaders: usize,
    pub views: Vec<ViewOut>,
    pub mbc_bytes: usize,
}

#[derive(Serialize, Debug)]
pub struct ViewOut {
    pub name: Option<String>,
    pub ops: u16,
    pub bytes: usize,
}

/// One verdict. `error` is set only when the request itself is wrong
/// (unknown host or component id); then nothing was checked.
#[derive(Serialize, Debug, Default)]
pub struct VerifyOut {
    pub ok: bool,
    pub host: Option<&'static str>,
    pub component: Option<&'static str>,
    /// The script that was checked and is previewed (a theme piece merged
    /// onto the neutral theme); `null` when checking stopped before.
    pub merged: Option<String>,
    pub artifact: Option<ArtifactOut>,
    pub diagnostics: Vec<DiagnosticOut>,
    /// Valid Mew the keyboard draw list does not draw yet (e.g. `W-KDL-002`):
    /// shown next to the preview, never a failure.
    pub notices: Vec<DiagnosticOut>,
    pub error: Option<String>,
}

fn artifact(a: &Artifact) -> ArtifactOut {
    let views = |vs: &[site::BakedView]| vs.iter().map(|v| ViewOut { name: v.name.clone(), ops: v.ops, bytes: v.bytes }).collect();
    match a {
        Artifact::Theme { shaders, views: vs, .. } => ArtifactOut { kind: "theme", shaders: *shaders, views: views(vs), mbc_bytes: 0 },
        Artifact::Views(vs) => ArtifactOut { kind: "views", shaders: 0, views: views(vs), mbc_bytes: 0 },
        Artifact::Program { mbc_bytes } => ArtifactOut { kind: "program", shaders: 0, views: Vec::new(), mbc_bytes: *mbc_bytes },
        Artifact::Data => ArtifactOut { kind: "data", shaders: 0, views: Vec::new(), mbc_bytes: 0 },
        Artifact::Outfit { .. } => ArtifactOut { kind: "outfit", shaders: 0, views: Vec::new(), mbc_bytes: 0 },
        Artifact::Pattern { .. } => ArtifactOut { kind: "pattern", shaders: 0, views: Vec::new(), mbc_bytes: 0 },
    }
}

fn verdict(result: &Result<Output<Verified>, Box<Report>>, source: &str, out: &mut VerifyOut) {
    match result {
        Ok(o) => {
            out.ok = true;
            out.artifact = Some(artifact(&o.value.artifact));
            out.diagnostics = diagnostics(&o.report, source);
            out.notices = diagnostic_list(&o.value.notices, source);
        }
        Err(r) => out.diagnostics = diagnostics(r, source),
    }
}

fn with_policies<R>(f: impl FnOnce(Policies<'_>) -> R) -> R {
    let mut contrast = meowpuut_theme_import::contrast_policy;
    f(Policies { literal: &meowpuut_theme_import::literal_policy, contrast: &mut contrast, bodies: &[] })
}

/// `site::verify(source, host)`; `host` is a host id or alias.
pub fn verify(source: &str, host_name: &str) -> VerifyOut {
    let Some(found) = host::resolve(host_name) else {
        return VerifyOut { error: Some(format!("unknown host `{host_name}`")), ..VerifyOut::default() };
    };
    let mut out = VerifyOut { host: Some(found.host.id()), merged: Some(source.to_string()), ..VerifyOut::default() };
    let result = with_policies(|p| site::verify(source, found.host, p));
    verdict(&result, source, &mut out);
    out
}

/// `site::verify_component(source, component)`; spans are on `source`.
pub fn verify_component(source: &str, component_id: &str) -> VerifyOut {
    let Some(c) = Component::from_id(component_id) else {
        return VerifyOut { error: Some(format!("unknown component `{component_id}`")), ..VerifyOut::default() };
    };
    let v = with_policies(|p| site::verify_component(source, c, p));
    let mut out = VerifyOut { host: Some(c.host().id()), component: Some(c.id()), merged: v.merged, ..VerifyOut::default() };
    verdict(&v.result, source, &mut out);
    out
}

#[derive(Deserialize)]
pub struct CombineIn {
    pub kit: Option<String>,
    pub heads: Vec<HeadIn>,
}

#[derive(Deserialize)]
pub struct HeadIn {
    pub component: String,
    pub source: String,
}

#[derive(Serialize, Debug, Default)]
pub struct CombineOut {
    pub ok: bool,
    pub source: Option<String>,
    /// Lower-case hex SHA-256 of `source`.
    pub sha256: Option<String>,
    /// The verdict of the full `site::verify` on `source`.
    pub verdict: Option<VerifyOut>,
    /// Per verdict diagnostic: the component it lies in (`null`: neutral base).
    pub blame: Vec<Option<&'static str>>,
    /// Why the heads could not be combined; `component` names the head.
    pub error: Option<String>,
    pub component: Option<&'static str>,
    /// The failing head's diagnostics (`E-STU-001` or parse errors), on its text.
    pub diagnostics: Vec<DiagnosticOut>,
}

/// `studio::combine` from `{"kit": source|null, "heads": [{"component", "source"}]}`.
pub fn combine(json: &[u8]) -> CombineOut {
    let input: CombineIn = match serde_json::from_slice(json) {
        Ok(v) => v,
        Err(e) => return CombineOut { error: Some(format!("bad request: {e}")), ..CombineOut::default() },
    };
    let mut heads = Vec::with_capacity(input.heads.len());
    for h in &input.heads {
        let Some(component) = Component::from_id(&h.component) else {
            return CombineOut { error: Some(format!("unknown component `{}`", h.component)), ..CombineOut::default() };
        };
        heads.push(Head { component, source: &h.source });
    }
    let combined = with_policies(|p| studio::combine(input.kit.as_deref(), &heads, p));
    match combined {
        Ok(c) => {
            let host = heads.iter().map(|h| h.component.host()).next();
            let mut v = VerifyOut { host: host.map(HostId::id), merged: Some(c.source.clone()), ..VerifyOut::default() };
            verdict(&c.verdict, &c.source, &mut v);
            CombineOut {
                ok: v.ok,
                sha256: Some(hex(&c.sha256)),
                source: Some(c.source),
                verdict: Some(v),
                blame: c.blame.iter().map(|b| b.map(Component::id)).collect(),
                ..CombineOut::default()
            }
        }
        Err(e) => {
            let mut out = CombineOut::default();
            match e {
                CombineError::Head { component, report } => {
                    let source = if component == Component::Kit {
                        input.kit.as_deref().expect("a kit failure comes from the request's kit")
                    } else {
                        heads.iter().find(|h| h.component == component).expect("the failing head is one of the request's").source
                    };
                    out.diagnostics = diagnostics(&report, source);
                    out.component = Some(component.id());
                    out.error = Some(format!("component `{}` does not pass its own check", component.id()));
                }
                CombineError::NoHeads => out.error = Some("no component head besides the kit".into()),
                CombineError::KitAsHead => out.error = Some("pass the kit as `kit`, not as a head".into()),
                CombineError::DuplicateSlot(c) => {
                    out.component = Some(c.id());
                    out.error = Some(format!("two heads for `{}`", c.id()));
                }
                CombineError::Exclusive(a, b) => {
                    out.component = Some(b.id());
                    out.error = Some(format!("`{}` and `{}` cannot be combined", a.id(), b.id()));
                }
                CombineError::Rename { component, name } => {
                    out.component = Some(component.id());
                    out.error = Some(format!("`{}_{name}` is not a free name of at most 32 characters", component.prefix()));
                }
                CombineError::Cart { key } => out.error = Some(format!("two heads set `cart.{key}` differently")),
            }
            out
        }
    }
}

#[derive(Serialize, Debug)]
pub struct CardOut {
    pub component: &'static str,
    pub host: &'static str,
    pub card: String,
    /// Lower-case hex SHA-256 of `card` (the site lists it to spot stale cards).
    pub sha256: String,
}

/// `mpl_prompt::render_component`; `None` for an unknown id.
pub fn component_card(component_id: &str) -> Option<CardOut> {
    let c = Component::from_id(component_id)?;
    let card = meowpuut_script::mpl_prompt::render_component(c);
    Some(CardOut { component: c.id(), host: c.host().id(), sha256: hex(&meowpuut_script::check::save::sha256(card.as_bytes())), card })
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
