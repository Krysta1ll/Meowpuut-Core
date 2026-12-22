//! Mew plan v2.1, C7c: one micro golden per field the adapter only reads. Each case changes one field of the default
//! theme.json and checks that the converted Mew builds, that the keyboard it draws differs from the unchanged theme's
//! (the field reaches the picture) and that the bytes are the pinned ones (`tests/micro/goldens.tsv`, rewritten by
//! `MEW_WRITE_MICRO=1 cargo test -p meowpuut-theme-import --test micro_goldens`). A field kept beside the source
//! instead (an asset the THM compile takes) is checked to come out in `Migration::assets` and to leave the picture alone.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use meowpuut_kdl::builder::{build_keyboard, CandidateItem, KeyMetric, KeyRole, LayoutState, ThemeSource};
use meowpuut_script::ParamOverrides;
use meowpuut_theme_import::migrate::{theme_json_to_mew, AssetUse, DiffKind};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const GOLDENS: &str = "tests/micro/goldens.tsv";

fn key(id: &str, label: &str, x: f32, y: f32, w: f32, role: KeyRole, icon_id: u8) -> KeyMetric {
    KeyMetric {
        id: id.into(),
        label: label.into(),
        hint: String::new(),
        pinyin_hint: String::new(),
        x,
        y,
        w,
        h: 43.0,
        corner_radius: 8.5,
        row: (y / 54.0) as u16,
        col: (x / 40.0) as u16,
        role,
        icon_id,
        has_menu_dot: false,
        dimmed: false,
        label_pt: 0.0,
    }
}


#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Normal,
    /// Reduce Transparency (C33): the host's `opaque`.
    Opaque,
    /// Increase Contrast (B-07).
    HighContrast,
}

/// Every region of the list: a character key held (balloon up), a utility key, space, return, and the bar with a
/// selected word; light and dark.
fn layouts(mode: Mode) -> Vec<LayoutState> {
    [false, true]
        .into_iter()
        .map(|dark| LayoutState {
            dark,
            popup_key: Some(0),
            opaque: mode == Mode::Opaque,
            high_contrast: mode == Mode::HighContrast,
            keys: vec![
                key("r0c0", "q", 4.0, 88.0, 36.0, KeyRole::Character, 0),
                key("r0c1", "w", 44.0, 88.0, 36.0, KeyRole::Character, 0),
                key("r2c0", "", 4.0, 196.0, 44.0, KeyRole::Utility, 0x80),
                key("r3c2", "空格", 110.0, 250.0, 180.0, KeyRole::Space, 0),
                key("r3c4", "確認", 300.0, 250.0, 98.0, KeyRole::Accent, 0),
            ],
            candidates: vec![
                CandidateItem { text: "喵".into(), x: 20.0, y: 40.0, w: 40.0, h: 34.0, selected: true, secondary: false },
                CandidateItem { text: "貓".into(), x: 70.0, y: 40.0, w: 40.0, h: 34.0, selected: false, secondary: false },
            ],
            ..LayoutState::default()
        })
        .collect()
}

fn set(theme: &mut Value, path: &str, value: Value) {
    let mut at = theme;
    let parts: Vec<&str> = path.split('.').collect();
    for p in &parts[..parts.len() - 1] {
        at = at.as_object_mut().expect("an object on the way").entry(*p).or_insert_with(|| json!({}));
    }
    at[parts[parts.len() - 1]] = value;
}

fn base() -> Value {
    serde_json::from_str(&meowpuut_skin::ugc_schema::default_theme_json("micro", "micro").unwrap()).unwrap()
}

enum Expect {
    /// The picture differs from the unchanged theme's.
    Drawn,
    /// The picture is the unchanged theme's (a header, or an asset the source does not draw yet).
    Same,
}

struct Case {
    name: &'static str,
    /// Set in the reference theme too, so the field under test has something to act on.
    pre: Vec<(&'static str, Value)>,
    set: Vec<(&'static str, Value)>,
    mode: Mode,
    expect: Expect,
}

fn case(name: &'static str, pre: Vec<(&'static str, Value)>, set: Vec<(&'static str, Value)>) -> Case {
    Case { name, pre, set, mode: Mode::Normal, expect: Expect::Drawn }
}

fn cases() -> Vec<Case> {
    let eight: Vec<Value> = ["#101820", "#203040", "#304860", "#406080", "#5078A0", "#6090C0", "#70A8E0", "#80C0FF"].iter().map(|c| json!(c)).collect();
    let mut v = vec![
        case("materialStrength", vec![("surface.material", json!("leather"))], vec![("surface.materialStrength", json!(0.4))]),
        case("materialEnamel", vec![], vec![("surface.material", json!("enamel"))]),
        case("materialAcrylic", vec![], vec![("surface.material", json!("acrylic"))]),
        case("materialHolographic", vec![], vec![("surface.material", json!("holographic"))]),
        case("glassStrength", vec![("surface.material", json!("glass"))], vec![("surface.glassStrength", json!("vivid"))]),
        case("rimGlow", vec![], vec![("keycap.rim", json!("glow"))]),
        case("skirt", vec![("keycap.sculpt.depth", json!(3.0))], vec![("keycap.sculpt.skirtColor", json!("#B7CCC9")), ("keycap.sculpt.darkSkirtColor", json!("#121D1E"))]),
        case("subsurface", vec![("keycap.sculpt.depth", json!(3.0))], vec![("keycap.sculpt.subsurface", json!(0.7))]),
        case("lightAngle", vec![("keycap.sculpt.depth", json!(3.0)), ("keycap.sculpt.skirtColor", json!("#B7CCC9"))], vec![("keycap.sculpt.lightAngle", json!(135.0))]),
        case("keycapShadow", vec![], vec![("keycap.shadow", json!(0.9))]),
        case("keycapOpacity", vec![], vec![("keycap.opacity", json!(0.7))]),
        case("keycapBorderWidth", vec![], vec![("keycap.borderWidth", json!(1.6))]),
        case("candidateScale", vec![], vec![("typography.candidateScale", json!(1.2))]),
        case("caseDisplay", vec![], vec![("typography.caseDisplay", json!("alwaysUpper"))]),
        case("seating", vec![], vec![("assets.cats.seating", json!("edges"))]),
        case("popup", vec![], vec![("keycap.popup.fill", json!("#FFEEAA")), ("keycap.popup.text", json!("#331100")), ("keycap.popup.border", json!("#AA7733"))]),
        case("keyPopups", vec![], vec![("effects.keyPopups", json!(false))]),
        case("deckEightStops", vec![], vec![("palette.light.deck", Value::Array(eight.clone())), ("palette.dark.deck", Value::Array(eight))]),
        case("barOpacity", vec![], vec![("surface.barOpacity", json!(0.5))]),
        case("barBorderWidth", vec![], vec![("surface.barBorderWidth", json!(1.5))]),
    ];
    v.push(Case { name: "reduceTransparency", pre: vec![], set: vec![], mode: Mode::Opaque, expect: Expect::Drawn });
    v.push(Case { name: "contrastPill", pre: vec![], set: vec![], mode: Mode::HighContrast, expect: Expect::Drawn });
    v.push(Case { name: "metaBase", pre: vec![], set: vec![("meta.base", json!("classic"))], mode: Mode::Normal, expect: Expect::Same });
    v.push(Case {
        name: "background",
        pre: vec![],
        set: vec![("surface.background", json!({"image": "bg", "fit": "cover", "blur": 6.0, "scrimColor": "#000000", "scrimOpacity": 0.3, "pixels": [1200, 900]}))],
        mode: Mode::Normal,
        expect: Expect::Same,
    });
    v.push(Case { name: "keycapSkin", pre: vec![], set: vec![("assets.keycapSkin", json!({"image": "skin", "inset": 10.0}))], mode: Mode::Normal, expect: Expect::Same });
    v.push(Case { name: "font", pre: vec![], set: vec![("assets.font", json!({"file": "face.ttf"}))], mode: Mode::Normal, expect: Expect::Same });
    v
}

fn pictures(theme: &Value, mode: Mode) -> (Vec<Vec<u8>>, meowpuut_theme_import::migrate::Migration) {
    let m = theme_json_to_mew(theme.to_string().as_bytes()).unwrap();
    let report = meowpuut_script::check(&m.source, None);
    assert!(!report.has_errors(), "{:?}\n{}", report.diagnostics, m.source);
    let out = layouts(mode)
        .iter()
        .map(|l| build_keyboard(ThemeSource::Meow { source: &m.source, params: &ParamOverrides::default() }, l).unwrap_or_else(|e| panic!("{e}\n{}", m.source)))
        .collect();
    (out, m)
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

#[test]
fn every_read_field_reaches_the_picture_and_is_pinned() {
    let write = std::env::var_os("MEW_WRITE_MICRO").is_some();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(GOLDENS);
    let pinned: BTreeMap<String, String> = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('\t').map(|(a, b)| (a.to_string(), b.to_string())))
        .collect();
    let mut out = String::new();
    let mut failures = Vec::new();
    for c in cases() {
        let mut reference = base();
        for (p, v) in &c.pre {
            set(&mut reference, p, v.clone());
        }
        let mut theme = reference.clone();
        for (p, v) in &c.set {
            set(&mut theme, p, v.clone());
        }
        let (before, _) = pictures(&reference, Mode::Normal);
        let (after, m) = pictures(&theme, c.mode);
        let same = before == after;
        match c.expect {
            Expect::Drawn if same => failures.push(format!("{}: the picture did not change", c.name)),
            Expect::Same if !same => failures.push(format!("{}: the picture changed, but the field is not drawn by the source", c.name)),
            _ => {}
        }
        // Every field the case sets is either drawn or listed.
        for (p, _) in &c.set {
            let listed = m.diffs.iter().any(|d| d.path == *p || d.path.starts_with(&format!("{p}.")));
            if matches!(c.expect, Expect::Same) && !listed && *p != "meta.base" {
                failures.push(format!("{}: `{p}` has no diff entry", c.name));
            }
        }
        match c.name {
            "background" => {
                let want = AssetUse::Background { image: "bg".into(), fit: "cover".into(), blur: 6.0, scrim_color: "#000000".into(), scrim_opacity: 0.3, pixels: Some([1200, 900]) };
                assert_eq!(m.assets, [want]);
                assert!(m.diffs.iter().filter(|d| d.path.starts_with("surface.background")).all(|d| d.kind == DiffKind::Beside));
            }
            "keycapSkin" => assert_eq!(m.assets, [AssetUse::KeycapSkin { image: "skin".into(), inset: 10.0 }]),
            "font" => assert_eq!(m.assets, [AssetUse::Font { file: "face.ttf".into() }]),
            _ => assert!(m.assets.is_empty(), "{}", c.name),
        }
        let line = format!("{}\t{}\t{}\n", c.name, digest(&after[0]), digest(&after[1]));
        match pinned.get(c.name) {
            Some(p) if !write && format!("{p}\n") != line.split_once('\t').unwrap().1 => failures.push(format!("{}: the bytes are not the pinned ones", c.name)),
            None if !write => failures.push(format!("{}: not pinned (MEW_WRITE_MICRO=1 writes the file)", c.name)),
            _ => {}
        }
        out.push_str(&line);
    }
    if write {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, out).unwrap();
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Increased contrast draws the selected word on a pill derived from the pill's bottom colour and the accent, flat:
/// the pill's top colour no longer matters, and without increased contrast it does.
#[test]
fn increased_contrast_uses_the_derived_pill_not_the_themes() {
    let with_top = |top: &str| {
        let mut t = base();
        let bottom = t["palette"]["light"]["pill"][1].clone();
        set(&mut t, "palette.light.pill", json!([top, bottom]));
        t
    };
    let (a, b) = (with_top("#102030"), with_top("#F0E0D0"));
    let light = |t: &Value, mode| pictures(t, mode).0.remove(0);
    assert!(light(&a, Mode::HighContrast) == light(&b, Mode::HighContrast));
    assert_ne!(light(&a, Mode::Normal), light(&b, Mode::Normal));
}
