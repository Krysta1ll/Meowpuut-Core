//! M1: what happens to an installed theme when the keyboard moves to Mew (PLAN §4 M1).
//!
//! Whatever was installed (a `theme.json`, an `@meow` script of any version, a signed skin's manifest) is converted in
//! the background to `@meow 8.0` source; the original is kept untouched (the host stores [`Original`] read-only for at
//! least one public version); and what could not be carried is a list, never a silent loss: an installed theme always
//! installs, with its differences beside it. The converter is pure; the check that the source builds, and its list of
//! undrawn lines, come from the caller (`meowpuut-kdl`'s compile), so this crate stays under the Core.

use serde::Serialize;
use serde_json::{json, Map, Value};

use crate::migrate::{theme_json_to_mew, AssetUse, Diff, DiffKind};

/// What was installed.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum OriginalKind {
    ThemeJson,
    /// An `@meow` script older than 8.0 (the line grammar of 2.1 … 6.0).
    MeowLegacy,
    Meow8,
    /// A signed skin's `manifest.json` (schema 1).
    SignedSkin,
}

/// The installed bytes, kept as they were.
#[derive(Debug, Clone, Serialize)]
pub struct Original {
    pub kind: OriginalKind,
    pub sha256: [u8; 32],
    #[serde(skip)]
    pub bytes: Vec<u8>,
}

/// One line the compile reports as not drawn.
#[derive(Debug, Clone)]
pub struct UndrawnLine {
    pub block: String,
    pub line: String,
    pub why: String,
}

/// How the theme goes in.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// Installed as Mew, nothing left over.
    Converted,
    /// Installed as Mew with differences listed.
    WithDiffs,
    /// The conversion did not give a source that builds; the original installs on the legacy path, and the reason says why.
    Legacy(String),
}

#[derive(Debug, Serialize)]
pub struct Installed {
    pub original: Original,
    pub source: Option<String>,
    pub outcome: Outcome,
    pub diffs: Vec<Diff>,
    pub assets: Vec<AssetUse>,
}

/// Whether a line the compile calls undrawn is waiting for C7a (the deck's layers, motifs, circadian tint, ends) or C7b
/// (press, keyLight, triggers, rigs, scenes).
fn pending_c7(u: &UndrawnLine) -> bool {
    let head = u.line.split([':', ' ']).next().unwrap_or("");
    matches!(u.block.as_str(), "layers" | "motifs" | "rigs") || matches!(head, "circadian" | "press" | "keyLight" | "triggers" | "scene" | "rigs")
}

/// The major version a script's header names: `@meow 8.0 base classic for keyboard.theme` is 8; a comment on the header
/// line (`# ported from 8.0`) says nothing.
fn script_major(body: &str) -> Option<u32> {
    let head = body.lines().next()?.trim_start();
    let head = head.strip_prefix("@meow").or_else(|| head.strip_prefix("＠meow"))?;
    let head = head.split('#').next()?.split("//").next()?;
    head.split_whitespace().next()?.split('.').next()?.parse().ok()
}

fn kind_of(bytes: &[u8]) -> Result<OriginalKind, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "the installed file is not text".to_string())?;
    let t = text.trim_start();
    if t.starts_with('{') {
        let v: Value = serde_json::from_str(t).map_err(|e| format!("not JSON: {e}"))?;
        return Ok(if v.get("meta").is_some() { OriginalKind::ThemeJson } else if v.get("names").is_some() && v.get("palette").is_some() { OriginalKind::SignedSkin } else { OriginalKind::ThemeJson });
    }
    if let Some(body) = meowpuut_skin::ugc_dsl::extract_script_body(t) {
        return Ok(if script_major(body) == Some(8) { OriginalKind::Meow8 } else { OriginalKind::MeowLegacy });
    }
    Err("not a theme.json, an @meow script or a skin manifest".into())
}

/// A signed skin's manifest as the `theme.json` the converter reads, with what that cannot say listed.
///
/// A skin overlays one of the built-in bases: its palette is the paper, ink and pill of both appearances, its glass the
/// outline and strength, its keys the cap colours. What it adds beyond that (cat sprites, the bar's trim, the end pieces,
/// sounds, keystroke particles, festival dress) has no field of the keyboard's theme yet and is listed.
fn signed_skin_to_theme_json(m: &Value) -> Result<(Value, Vec<Diff>), String> {
    let id = m.get("id").and_then(Value::as_str).ok_or("the manifest has no id")?;
    let name = m.get("names").and_then(|n| n.get("hant").or_else(|| n.get("en"))).and_then(Value::as_str).unwrap_or(id);
    let mut t: Value = serde_json::from_str(&meowpuut_skin::ugc_schema::default_theme_json(id, name).map_err(|e| format!("{e:?}"))?).map_err(|e| e.to_string())?;
    let base = m.get("base").and_then(Value::as_str).unwrap_or("current");
    t["meta"]["base"] = json!(base);
    t["surface"]["material"] = json!(if base == "pixel" { "pixel" } else { "glass" });
    if let Some(g) = m.get("glass").and_then(Value::as_object) {
        for (from, to) in [("shape", "glassShape"), ("strength", "glassStrength")] {
            if let Some(v) = g.get(from) {
                t["surface"][to] = v.clone();
            }
        }
    }
    let pal = m.get("palette").and_then(Value::as_object).ok_or("the manifest has no palette")?;
    let keys = m.get("keys").and_then(Value::as_object);
    for mode in ["light", "dark"] {
        let Some(p) = pal.get(mode).and_then(Value::as_object) else { continue };
        let get = |k: &str| p.get(k).cloned();
        let tone = &mut t["palette"][mode];
        if let (Some(a), Some(b)) = (get("paper"), get("paper2")) {
            tone["deck"] = json!([a, b]);
        }
        for (from, to) in [("paper", "barBg"), ("ink", "ink"), ("inkSecondary", "inkSecondary"), ("pill", "pill"), ("pillText", "pillText"), ("accent", "accent")] {
            if let Some(v) = get(from) {
                tone[to] = v;
            }
        }
        if let Some(k) = keys.and_then(|k| k.get(mode)).and_then(Value::as_object) {
            for (from, to) in [("character", "keyChar"), ("utility", "keyUtility"), ("text", "keyText")] {
                if let Some(v) = k.get(from) {
                    tone[to] = v.clone();
                }
            }
        }
    }
    if let Some(c) = pal.get("contrastPill") {
        t["palette"]["light"]["contrastPill"] = c.clone();
        t["palette"]["dark"]["contrastPill"] = c.clone();
    }
    let mut diffs = Vec::new();
    let mut note = |path: &str, kind: DiffKind, why: &str| diffs.push(Diff { path: path.into(), kind, why: why.into() });
    let has = |path: &[&str]| path.iter().try_fold(m, |v, k| v.get(*k)).is_some();
    if has(&["glass", "deckTint"]) {
        note("glass.deckTint", DiffKind::NotCarried, "the deck tint toward the skin's paper is not a keyboard.theme field; the skin's deck is its paper gradient");
    }
    if has(&["keys", "tint"]) {
        note("keys.tint", DiffKind::NotCarried, "key colours are written as the skin names them, not mixed toward the palette");
    }
    if has(&["glass", "lockShape"]) {
        note("glass.lockShape", DiffKind::NotCarried, "the host keeps the outline lock (the person may not choose another outline); a theme has no such key");
    }
    if has(&["cats", "sprites"]) {
        note("cats.sprites", DiffKind::NotCarried, "custom cat sprites wait for the cat package (PLAN §4 C10)");
    }
    if has(&["cats", "trim"]) {
        note("cats.trim", DiffKind::PendingC7, "the bar's trim is a 9-slice image; it waits for the image slots and the bar ends (PLAN §4 C5a, C7a)");
    }
    if has(&["cats", "ends"]) {
        note("cats.ends", DiffKind::PendingC7, "the bar's end pieces wait for C7a (ends)");
    }
    if has(&["sounds"]) {
        note("sounds", DiffKind::NotCarried, "a skin's key sounds go to the theme's FEEL section, which has no source construct yet (PLAN §4 C8)");
    }
    if has(&["festivals"]) {
        note("festivals", DiffKind::NotCarried, "whether a festival may dress the bar is the host's rule, not a theme field");
    }
    if let Some(pk) = m.get("keys").and_then(|k| k.get("particles")).filter(|p| p.is_object()) {
        t["effects"]["particles"] = pk.clone();
    }
    if let Some(sm) = m.get("keys").and_then(|k| k.get("spaceMark")).filter(|p| p.is_object()) {
        t["assets"]["spaceMark"] = sm.clone();
    }
    if has(&["keys", "rim"]) {
        note("keys.rim", DiffKind::NotCarried, "the rim flag keeps pale keys readable on the paper; a theme draws its own rim (keycap rim), so the skin's flag is not written");
    }
    for mode in ["light", "dark"] {
        if m.get("palette").and_then(|p| p.get(mode)).and_then(|p| p.get("stamp")).is_some() {
            note(&format!("palette.{mode}.stamp"), DiffKind::NotCarried, "the stamp ink of the host's seal marks has no field in keyboard.theme");
        }
    }
    if let Some(seating) = m.get("cats").and_then(|c| c.get("seating")) {
        t["assets"]["cats"] = json!({ "seating": seating });
    }
    Ok((t, diffs))
}

/// Converts what was installed. `compile` builds a candidate source and returns the lines the build reports undrawn, or
/// the reason it does not build.
pub fn migrate_installed(bytes: &[u8], compile: &dyn Fn(&str) -> Result<Vec<UndrawnLine>, String>) -> Installed {
    let original = |kind| Original { kind, sha256: meowpuut_skin::codec::sha256(bytes), bytes: bytes.to_vec() };
    let kind = match kind_of(bytes) {
        Ok(k) => k,
        Err(why) => {
            return Installed { original: original(OriginalKind::ThemeJson), source: None, outcome: Outcome::Legacy(why), diffs: Vec::new(), assets: Vec::new() };
        }
    };
    let legacy = |why: String, diffs| Installed { original: original(kind), source: None, outcome: Outcome::Legacy(why), diffs, assets: Vec::new() };
    let text = String::from_utf8_lossy(bytes);
    let (source, mut diffs, assets) = match kind {
        OriginalKind::Meow8 => (meowpuut_skin::ugc_dsl::extract_script_body(&text).unwrap_or(&text).trim().to_string(), Vec::new(), Vec::new()),
        OriginalKind::MeowLegacy | OriginalKind::ThemeJson | OriginalKind::SignedSkin => {
            let (json_bytes, mut extra) = match kind {
                OriginalKind::MeowLegacy => match meowpuut_skin::ugc_dsl::parse_meow_script_to_json(&text) {
                    Ok(b) => (b, Vec::new()),
                    Err(e) => return legacy(format!("the script does not parse: {e:?}"), Vec::new()),
                },
                OriginalKind::SignedSkin => {
                    let v: Value = serde_json::from_slice(bytes).unwrap_or(Value::Null);
                    match signed_skin_to_theme_json(&v) {
                        Ok((t, d)) => (t.to_string().into_bytes(), d),
                        Err(e) => return legacy(e, Vec::new()),
                    }
                }
                _ => (bytes.to_vec(), Vec::new()),
            };
            match theme_json_to_mew(&json_bytes) {
                Ok(m) => {
                    extra.extend(m.diffs);
                    (m.source, extra, m.assets)
                }
                Err(e) => return legacy(e.to_string(), extra),
            }
        }
    };
    // A shader an earlier Studio wrote that the flash gate can never prove would make every install of it legacy.
    let source = match crate::flash_repair::repair(&source) {
        Some(r) => {
            diffs.extend(r.diffs);
            r.source
        }
        None => source,
    };
    match compile(&source) {
        Ok(undrawn) => {
            for u in undrawn {
                let kind = if pending_c7(&u) { DiffKind::PendingC7 } else { DiffKind::Undrawn };
                let head = u.line.split([':', ' ']).next().unwrap_or("").to_string();
                diffs.push(Diff { path: format!("{}.{head}", u.block), kind, why: u.why });
            }
        }
        Err(why) => return Installed { original: original(kind), source: None, outcome: Outcome::Legacy(format!("the converted source does not build: {why}")), diffs, assets },
    }
    let outcome = if diffs.is_empty() { Outcome::Converted } else { Outcome::WithDiffs };
    Installed { original: original(kind), source: Some(source), outcome, diffs, assets }
}

/// Writes the surface images' lines (`spaceMark: img:<sha256> size W H px w h`) into `source`'s `surface` block, with
/// the hash and pixel size `resolve` gives for each image stem. An image `resolve` does not know is left out (its
/// `Beside` diff stays). `None` when `source` does not parse.
pub fn bind_images(source: &str, assets: &[AssetUse], resolve: &dyn Fn(&str) -> Option<([u8; 32], (u16, u16))>) -> Option<String> {
    let files: crate::media::MediaFiles = assets
        .iter()
        .filter_map(|a| match a {
            AssetUse::SurfaceImage { image, .. } => resolve(image).map(|(sha256, px)| (image.clone(), crate::media::MediaFile { sha256, px })),
            _ => None,
        })
        .collect();
    let images: Vec<AssetUse> = assets.iter().filter(|a| matches!(a, AssetUse::SurfaceImage { image, .. } if files.contains_key(image))).cloned().collect();
    let lines = crate::media::media_lines(&images, &files, None).expect("every image is resolved");
    let keys: Vec<&str> = lines.iter().map(|(k, _)| *k).collect();
    let add: Vec<String> = lines.into_iter().map(|(_, l)| l).collect();
    crate::media::with_surface_lines(source, &keys, &add)
}

/// The installed record of a theme whose `Outcome` is not `Legacy`, in the shape the host stores beside the original.
pub fn record(i: &Installed) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("outcome".into(), serde_json::to_value(&i.outcome).unwrap_or(Value::Null));
    m.insert("diffs".into(), serde_json::to_value(&i.diffs).unwrap_or(Value::Null));
    m.insert("assets".into(), serde_json::to_value(&i.assets).unwrap_or(Value::Null));
    m
}
