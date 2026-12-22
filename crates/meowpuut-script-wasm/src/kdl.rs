#![forbid(unsafe_code)]
//! `mew_kdl_build`: the keyboard `MDL1` of a theme for one device profile
//! and layout state, built by the apps' KDL builder (`meowpuut-kdl`), with
//! the key-rect table the page hit-tests with (STUDIO_V2 §1.2).
//!
//! Request (JSON):
//! `{"theme": {"builtin": id} | {"source": text, "params"?: {...}},
//!   "layout": {"profile": id, "state": name} | {"capture": manifest capture},
//!   "appearance": "light"|"dark", "bar": "idle" | {"candidates": [words]},
//!   "popup_key"?: key index}`.
//! A press re-builds with `popup_key` set: the balloon ops are part of the
//! returned `MDL1`, as on iOS.

use crate::run::{diagnostics, DiagnosticOut};
use meowpuut_kdl::builder::{build_keyboard_noting, params_from_json, BuildError, KeyRole, LayoutState, ThemeSource, Undrawn};
use meowpuut_kdl::profile;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildIn {
    pub theme: ThemeIn,
    pub layout: LayoutIn,
    pub appearance: Appearance,
    pub bar: BarIn,
    pub popup_key: Option<u16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeIn {
    pub builtin: Option<String>,
    pub source: Option<String>,
    pub params: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutIn {
    pub profile: Option<String>,
    pub state: Option<String>,
    pub capture: Option<Value>,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    Light,
    Dark,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarIn {
    Idle,
    Candidates(Vec<String>),
}

#[derive(Serialize, Debug, Default)]
pub struct BuildOut {
    pub ok: bool,
    pub error: Option<String>,
    /// Script diagnostics (spans on `theme.source`) when the theme was rejected.
    pub diagnostics: Vec<DiagnosticOut>,
    /// Theme settings the draw list does not draw yet (`W-KDL-002`); the build still succeeds.
    pub undrawn: Vec<UndrawnOut>,
    pub view: Option<ViewOut>,
    pub keys: Vec<KeyOut>,
    pub popup_key: Option<u16>,
    pub mdl_bytes: usize,
    /// Lower-case hex SHA-256 of the `MDL1` bytes.
    pub sha256: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct UndrawnOut {
    pub code: &'static str,
    pub title_zh: &'static str,
    pub block: &'static str,
    pub line: String,
    pub why: &'static str,
}

impl From<Undrawn> for UndrawnOut {
    fn from(u: Undrawn) -> Self {
        Self { code: Undrawn::CODE.as_str(), title_zh: Undrawn::CODE.title_zh(), block: u.block, line: u.line, why: u.why }
    }
}

#[derive(Serialize, Debug)]
pub struct ViewOut {
    pub w: f32,
    pub h: f32,
    pub scale: f32,
}

/// One key in pt, in the order `popup_key` and `FrameState.touches` index.
#[derive(Serialize, Debug)]
pub struct KeyOut {
    pub id: String,
    pub label: String,
    pub role: &'static str,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
}

fn fail(error: String) -> (BuildOut, Vec<u8>) {
    (BuildOut { error: Some(error), ..BuildOut::default() }, Vec::new())
}

/// The layout the request names; `Err` is the request's mistake.
fn layout(req: &BuildIn) -> Result<LayoutState, String> {
    let dark = req.appearance == Appearance::Dark;
    let mut l = match (&req.layout.profile, &req.layout.state, &req.layout.capture) {
        (Some(p), Some(s), None) => profile::layout_from_capture(&profile::capture(p, s).map_err(|e| e.to_string())?, dark),
        (None, None, Some(cap)) => {
            let key_ok = |k: &Value| {
                k["id"].as_str().is_some_and(|id| id.len() > 1 && id.is_ascii())
                    && k["rect"].as_array().is_some_and(|r| r.len() == 4 && r.iter().all(Value::is_number))
            };
            let shaped = cap["scale"].as_f64().is_some_and(|s| s > 0.0)
                && cap["width"].is_number()
                && cap["height"].is_number()
                && cap["keys"].as_array().is_some_and(|ks| ks.iter().all(key_ok));
            if !shaped {
                return Err("layout.capture needs scale > 0, width, height and keys [{id, rect[4]}]".into());
            }
            profile::layout_from_capture(cap, dark)
        }
        _ => return Err("layout is {\"profile\", \"state\"} or {\"capture\"}".into()),
    };
    match &req.bar {
        BarIn::Idle => profile::idle_bar(&mut l),
        BarIn::Candidates(words) => profile::composing_bar(&mut l, &words.iter().map(String::as_str).collect::<Vec<_>>()),
    }
    if let Some(k) = req.popup_key {
        if usize::from(k) >= l.keys.len() {
            return Err(format!("popup_key {k} is not one of the {} keys", l.keys.len()));
        }
        l.popup_key = Some(k);
    }
    Ok(l)
}

pub fn build(json: &[u8]) -> (BuildOut, Vec<u8>) {
    let req: BuildIn = match serde_json::from_slice(json) {
        Ok(r) => r,
        Err(e) => return fail(format!("bad request: {e}")),
    };
    let l = match layout(&req) {
        Ok(l) => l,
        Err(e) => return fail(e),
    };
    let params = match &req.theme.params {
        None => meowpuut_script::ParamOverrides::default(),
        Some(v) => match params_from_json(v.to_string().as_bytes()) {
            Some(p) => p,
            None => return fail("theme.params is an object of numbers, booleans, strings or [r, g, b, a]".into()),
        },
    };
    let src = match (&req.theme.builtin, &req.theme.source) {
        (Some(id), None) => ThemeSource::Builtin(id),
        (None, Some(source)) => ThemeSource::Meow { source, params: &params },
        _ => return fail("theme is {\"builtin\"} or {\"source\"}".into()),
    };
    match build_keyboard_noting(src, &l) {
        Ok(built) => {
            let mdl = built.mdl;
            let out = BuildOut {
                ok: true,
                undrawn: built.undrawn.into_iter().map(UndrawnOut::from).collect(),
                view: Some(ViewOut { w: l.view_w, h: l.view_h, scale: l.scale }),
                keys: l.keys.iter().map(key).collect(),
                popup_key: l.popup_key,
                mdl_bytes: mdl.len(),
                sha256: Some(crate::studio::hex(&meowpuut_script::check::save::sha256(&mdl))),
                ..BuildOut::default()
            };
            (out, mdl)
        }
        Err(BuildError::Script(report)) => {
            let source = req.theme.source.as_deref().expect("a script error comes from a source theme");
            (BuildOut { error: Some("the theme does not pass the Mew front end".into()), diagnostics: diagnostics(&report, source), ..BuildOut::default() }, Vec::new())
        }
        Err(e) => fail(e.to_string()),
    }
}

fn key(k: &meowpuut_kdl::builder::KeyMetric) -> KeyOut {
    let role = match k.role {
        KeyRole::Character => "character",
        KeyRole::Utility => "utility",
        KeyRole::Accent => "accent",
        KeyRole::Space => "space",
        KeyRole::Tab | KeyRole::TabOn => "tab",
        KeyRole::Word | KeyRole::WordOn => "word",
        KeyRole::Panel => "panel",
    };
    KeyOut { id: k.id.clone(), label: k.label.clone(), role, x: k.x, y: k.y, w: k.w, h: k.h, radius: k.corner_radius }
}
