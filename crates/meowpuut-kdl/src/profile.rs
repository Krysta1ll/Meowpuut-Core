//! Device profiles: the key geometry of each keyboard layout state as the
//! fixed parity captures recorded it, and the one function that turns a
//! capture into a [`LayoutState`] (shared by the conformance goldens and
//! the website preview, `mew_kdl_build`).
//!
//! `profiles/<id>.json` are written by `examples/kdl_profiles.rs` from the
//! parity capture manifests of the apps (`<platform>/manifest.json`,
//! the default skin `current` on iOS, the first captured skin on Android);
//! nothing in them is typed by hand.

use crate::builder::{CandidateItem, KeyMetric, KeyRole, LayoutState};
use serde_json::Value;

/// `(id, profile JSON)`.
pub const PROFILES: [(&str, &str); 2] = [
    ("iphone-17-pro-max", include_str!("../profiles/iphone-17-pro-max.json")),
    ("android-pixel-9", include_str!("../profiles/android-pixel-9.json")),
];

/// The layout states a profile holds a capture for.
pub const STATES: [&str; 5] = ["idle", "shift", "symbols", "candidates", "ninekey"];

/// iOS `BarFrame.glass` of the capture's phone layout (cats on), in pt.
/// Measured on the iOS capture; the manifests do not record it.
pub const BAR_GLASS: [f32; 4] = [4.09, 32.90, 393.82, 47.05];

#[derive(Debug, PartialEq, Eq)]
pub enum ProfileError {
    UnknownProfile(String),
    UnknownState { profile: &'static str, state: String },
}

impl std::fmt::Display for ProfileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownProfile(id) => write!(f, "no device profile `{id}` (built from a parity capture manifest)"),
            Self::UnknownState { profile, state } => write!(f, "profile `{profile}` has no `{state}` capture"),
        }
    }
}

/// The capture of `state` in profile `id`.
pub fn capture(id: &str, state: &str) -> Result<Value, ProfileError> {
    let (pid, json) = PROFILES.iter().find(|(p, _)| *p == id).ok_or_else(|| ProfileError::UnknownProfile(id.to_string()))?;
    let profile: Value = serde_json::from_str(json).unwrap_or_else(|e| panic!("embedded profile `{pid}` is not JSON: {e}"));
    profile["states"].get(state).cloned().ok_or_else(|| ProfileError::UnknownState { profile: pid, state: state.to_string() })
}

/// The role and icon of a captured key, from its id and label.
pub fn key_role(id: &str, label: &str) -> (KeyRole, u8) {
    match (id, label) {
        ("r2c0", "") => (KeyRole::Utility, 0x80),
        ("r2c8", "") => (KeyRole::Utility, 0x83),
        // While composing, iOS titles the space bar 選詞 (it picks the word).
        (_, "空格" | "選詞") => (KeyRole::Space, 0),
        // While composing, iOS turns the return key into the accent 確認.
        (_, "確認") => (KeyRole::Accent, 0),
        (_, l) if l.chars().count() == 1 => (KeyRole::Character, 0),
        _ => (KeyRole::Utility, 0),
    }
}

/// A manifest capture (`width`/`height` in px, `scale`, `keys[{id, label,
/// rect px, radius px}]`) as the builder's layout, in pt.
pub fn layout_from_capture(cap: &Value, dark: bool) -> LayoutState {
    let s = cap["scale"].as_f64().expect("capture scale") as f32;
    let [bar_x, bar_y, bar_w, bar_h] = BAR_GLASS;
    let mut l = LayoutState {
        view_w: cap["width"].as_f64().expect("capture width") as f32 / s,
        view_h: cap["height"].as_f64().expect("capture height") as f32 / s,
        scale: s,
        dark,
        // The capture harness holds 字景 in 山野 (`-glyphScene 0`); `glyph_scene` is 1-based.
        glyph_scene: 1,
        // ... at journey distance 0 (`-glyphDistance 0`).
        glyph_distance: 0,
        bar_x,
        bar_y,
        bar_w,
        bar_h,
        ..LayoutState::default()
    };
    for k in cap["keys"].as_array().expect("capture keys") {
        let id = k["id"].as_str().expect("key id");
        let label = k["label"].as_str().unwrap_or("");
        let r: Vec<f32> = k["rect"].as_array().expect("key rect").iter().map(|v| v.as_f64().expect("rect num") as f32 / s).collect();
        let (role, icon_id) = key_role(id, label);
        // The swipe-tone marks the iOS Pinyin layout shows on e/r/t/u/i (1st..4th tone, neutral).
        let hint = match label { "e" => "ˉ", "r" => "ˇ", "t" => "ˋ", "u" => "ˊ", "i" => "˙", _ => "" };
        let (row, col) = id[1..].split_once('c').map(|(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(0))).unwrap_or((0, 0));
        l.keys.push(KeyMetric {
            id: id.into(),
            label: label.into(),
            hint: hint.into(),
            pinyin_hint: String::new(),
            x: r[0],
            y: r[1],
            w: r[2],
            h: r[3],
            corner_radius: k["radius"].as_f64().map_or(0.0, |v| v as f32 / s),
            row,
            col,
            role,
            icon_id,
            has_menu_dot: label == "ABC",
            dimmed: false,
            // iOS KeyboardKeys: the bottom-row utility keys (符號/ABC/空格/換行) set fontSize 16.
            label_pt: if row == 3 { 16.0 } else { 0.0 },
        });
    }
    l
}

/// The idle bar the iOS capture shows: quick punctuation + input-mode label.
pub fn idle_bar(l: &mut LayoutState) {
    // The capture runs with `-clipboard NO` and nothing composed: iOS dims the chevron (CandidateRegionView.chevronEnabled).
    l.chevron_enabled = false;
    let cy = l.bar_y + l.bar_h * 0.5;
    for (i, p) in ["，", "。", "？", "！", "、"].iter().enumerate() {
        // Quick punctuation on a 31 pt pitch from 31.7 pt (measured on the iOS idle capture).
        l.candidates.push(CandidateItem { text: (*p).into(), x: 16.7 + i as f32 * 31.0, y: cy - 16.0, w: 30.0, h: 32.0, selected: false, secondary: false });
    }
    // Input-mode status: iOS statusFontSize 13 pt (cell height = 13 / 0.79), centred at 316.8 pt.
    let sh = 13.0 / 0.79;
    l.candidates.push(CandidateItem { text: "拼音 · 繁體".into(), x: 276.8, y: cy - sh * 0.5, w: 80.0, h: sh, selected: false, secondary: true });
}

/// The composing bar of the iOS `candidates` capture: pill height 70 % of
/// the glass, cells on a 62 pt pitch from 50 pt (measured on the capture;
/// iOS CandidateStripLayout), the first word selected.
pub fn composing_bar(l: &mut LayoutState, words: &[&str]) {
    let h = (l.bar_h * 0.70).round();
    let y = l.bar_y + (l.bar_h - h) * 0.5;
    for (i, w) in words.iter().enumerate() {
        let cx = 50.0 + 61.3 * i as f32;
        l.candidates.push(CandidateItem { text: (*w).into(), x: cx - 31.3, y, w: 62.6, h, selected: i == 0, secondary: false });
    }
}
