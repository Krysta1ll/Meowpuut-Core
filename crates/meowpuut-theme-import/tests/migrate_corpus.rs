//! theme.json → Mew over every theme.json the repo has (PLAN §4 C2, brief C2b): each converts, its Mew builds,
//! and with the listed differences taken out of the JSON both keyboard paths build the same `MDL1` bytes.

use std::collections::BTreeMap;
use std::{fs, path::Path};

use meowpuut_kdl::builder::{build_keyboard, build_keyboard_from_theme_json, CandidateItem, KeyMetric, KeyRole, LayoutState, ThemeSource};
use meowpuut_script::theme_keys::{self, Legacy};
use meowpuut_script::ParamOverrides;
use meowpuut_theme_import::migrate::{theme_json_to_mew, DiffKind};
use meowpuut_theme_import::import_theme;
use serde_json::Value;

const CASES: &str = include_str!("../../../Tests/import_corpus/cases.tsv");

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// Every theme.json in the repo: the import golden, the product default, the hand-written ones that set every
/// schema key, and the theme.json each `ok` case of the import corpus installs.
fn corpus() -> Vec<(String, Vec<u8>)> {
    let mut out = vec![
        ("Tests/import_corpus/golden-theme.json".to_string(), fs::read(root().join("Tests/import_corpus/golden-theme.json")).unwrap()),
        ("default_theme_json".to_string(), meowpuut_skin::ugc_schema::default_theme_json("default_theme", "預設").unwrap().into_bytes()),
    ];
    let dir = root().join("crates/meowpuut-theme-import/tests/migrate");
    let mut fixtures: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    fixtures.sort();
    for path in fixtures {
        out.push((format!("tests/migrate/{}", path.file_name().unwrap().to_string_lossy()), fs::read(&path).unwrap()));
    }
    for case in CASES.lines().filter(|l| !l.starts_with('#')) {
        let mut fields = case.split('\t');
        let (_, path, outcome) = (fields.next().unwrap(), fields.next().unwrap(), fields.next().unwrap());
        if outcome != "ok" {
            continue;
        }
        let imported = import_theme(&fs::read(root().join(path)).unwrap(), &[]);
        out.push((path.to_string(), imported.theme_json.expect("an ok case installs a theme.json").into_bytes()));
    }
    out
}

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

/// Every region of the list: a character key held (balloon up), a utility key, space, return, and the bar with a
/// selected word; light and dark.
fn layouts() -> Vec<LayoutState> {
    [false, true]
        .into_iter()
        .map(|dark| LayoutState {
            dark,
            popup_key: Some(0),
            keys: vec![
                key("r0c0", "q", 4.0, 88.0, 36.0, KeyRole::Character, 0),
                key("r0c1", "w", 44.0, 88.0, 36.0, KeyRole::Character, 0),
                key("r2c0", "", 4.0, 196.0, 44.0, KeyRole::Utility, 0x80),
                key("r3c2", "空格", 110.0, 250.0, 180.0, KeyRole::Space, 0),
                key("r3c4", "確認", 300.0, 250.0, 98.0, KeyRole::Accent, 0),
            ],
            candidates: vec![CandidateItem { text: "喵".into(), x: 20.0, y: 40.0, w: 40.0, h: 34.0, selected: true, secondary: false }],
            ..LayoutState::default()
        })
        .collect()
}

/// Every leaf path of a JSON value, array items as their index.
fn leaves(v: &Value, at: String) -> Vec<String> {
    let join = |k: &str| if at.is_empty() { k.to_string() } else { format!("{at}.{k}") };
    match v {
        Value::Object(o) => o.iter().flat_map(|(k, v)| leaves(v, join(k))).collect(),
        Value::Array(a) if a.iter().any(|x| x.is_object() || x.is_array()) => {
            a.iter().enumerate().flat_map(|(i, v)| leaves(v, join(&i.to_string()))).collect()
        }
        _ => vec![at],
    }
}

fn remove_path(theme: &mut Value, path: &str) {
    let mut parts: Vec<&str> = path.split('.').collect();
    let last = parts.pop().unwrap();
    let mut at = theme;
    for p in parts {
        match at.get_mut(p) {
            Some(next) => at = next,
            None => return,
        }
    }
    match at {
        Value::Object(o) => {
            o.remove(last);
        }
        Value::Array(a) => {
            let i: usize = last.parse().unwrap();
            if i < a.len() {
                a.remove(i);
            }
        }
        _ => {}
    }
}

fn build_mew(source: &str, layout: &LayoutState) -> Vec<u8> {
    build_keyboard(ThemeSource::Meow { source, params: &ParamOverrides::default() }, layout)
        .unwrap_or_else(|e| panic!("the Mew does not build: {e}\n{source}"))
}

#[test]
fn every_theme_json_converts_builds_and_differs_only_where_listed() {
    let mut failures = Vec::new();
    let mut listed = BTreeMap::<(String, DiffKind), (usize, String)>::new();
    let corpus = corpus();
    let mut converted = 0;
    let mut identical_unchanged = 0;
    let mut imports = 0;
    for (name, bytes) in &corpus {
        let m = match theme_json_to_mew(bytes) {
            Ok(m) => m,
            Err(e) => {
                failures.push(format!("{name}: does not convert: {e}"));
                continue;
            }
        };
        converted += 1;
        let report = meowpuut_script::check(&m.source, None);
        if report.has_errors() {
            failures.push(format!("{name}: the Mew does not check: {:?}\n{}", report.diagnostics, m.source));
            continue;
        }
        // Every field of the JSON has a place in `theme_keys::LEGACY_JSON`, and a redrawn one is carried.
        let value: Value = serde_json::from_slice(bytes).unwrap();
        for path in leaves(&value, String::new()) {
            if theme_keys::legacy(&path).is_none() {
                failures.push(format!("{name}: `{path}` is not classified in theme_keys::LEGACY_JSON"));
            }
        }
        for d in m.diffs.iter().filter(|d| d.kind == DiffKind::Beside) {
            if !matches!(theme_keys::legacy(&d.path), Some(Legacy::Beside(_) | Legacy::Key(..))) {
                failures.push(format!("{name}: `{}` is kept beside the source but not classified so", d.path));
            }
        }
        for d in m.diffs.iter().filter(|d| d.kind == DiffKind::Redrawn) {
            if matches!(theme_keys::legacy(&d.path), None | Some(Legacy::NotCarried(_))) {
                failures.push(format!("{name}: `{}` is redrawn but classified as not carried", d.path));
            }
        }
        // The app's importer takes the source too, and every carried shader comes back lowered.
        let imported = import_theme(m.source.as_bytes(), &[]);
        let carried_shaders = m.diffs.iter().filter(|d| d.kind == DiffKind::Redrawn && d.path.ends_with(".code")).count();
        if imported.ok {
            imports += 1;
            if imported.shaders.len() != carried_shaders {
                failures.push(format!("{name}: {carried_shaders} shaders carried, {} lowered", imported.shaders.len()));
            }
        } else {
            failures.push(format!(
                "{name}: the app importer refuses the migrated source: {:?}",
                imported.diagnostics.iter().map(|d| (d.code, &d.message)).collect::<Vec<_>>()
            ));
        }
        for d in &m.diffs {
            let generic = d.path.split('.').map(|p| if p.chars().all(|c| c.is_ascii_digit()) { "N" } else { p }).collect::<Vec<_>>().join(".");
            let e = listed.entry((generic, d.kind)).or_insert((0, d.why.clone()));
            e.0 += 1;
        }
        // Take every listed field out of the JSON: what remains must draw the same through both paths.
        let mut stripped: Value = serde_json::from_slice(bytes).unwrap();
        // Last first, so an array index still names its element.
        for d in m.diffs.iter().rev() {
            remove_path(&mut stripped, &d.path);
        }
        let stripped_bytes = serde_json::to_vec(&stripped).unwrap();
        let again = theme_json_to_mew(&stripped_bytes).unwrap();
        if !again.diffs.is_empty() {
            failures.push(format!("{name}: diffs left after taking them out: {:?}", again.diffs));
        }
        let mut same = true;
        for layout in layouts() {
            let old = build_keyboard_from_theme_json(&stripped_bytes, &layout).unwrap();
            let new = build_mew(&again.source, &layout);
            build_mew(&m.source, &layout);
            if old != new {
                same = false;
                let at = old.iter().zip(&new).position(|(a, b)| a != b).unwrap_or(old.len().min(new.len()));
                if let Some(dir) = std::env::var_os("MEW_DUMP_MISMATCH") {
                    let dir = std::path::Path::new(&dir);
                    let stem = name.replace(['/', '.'], "_");
                    let _ = std::fs::write(dir.join(format!("{stem}.old.mdl")), &old);
                    let _ = std::fs::write(dir.join(format!("{stem}.new.mdl")), &new);
                }
                failures.push(format!(
                    "{name} (dark {}): {} vs {} bytes, first difference at {at}\n{}",
                    layout.dark,
                    old.len(),
                    new.len(),
                    again.source
                ));
            }
        }
        // Fields Mew does not carry are ones the JSON path does not draw either: with nothing redrawn, the
        // untouched theme builds the same bytes both ways.
        if !m.diffs.iter().any(|d| d.kind == DiffKind::Redrawn) {
            for layout in layouts() {
                if build_keyboard_from_theme_json(bytes, &layout).unwrap() != build_mew(&m.source, &layout) {
                    same = false;
                    failures.push(format!("{name} (dark {}): nothing listed as redrawn, yet the bytes differ", layout.dark));
                }
            }
            if same {
                identical_unchanged += 1;
            }
        }
    }
    println!("themes {}, converted {converted}, byte-identical as converted (nothing redrawn) {identical_unchanged}", corpus.len());
    println!("the app importer takes {imports}");
    for ((path, kind), (count, why)) in &listed {
        println!("{kind:?}\t{path}\t{count}\t{why}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn legacy_shaders_come_over_as_fns_bound_with_use() {
    let m = theme_json_to_mew(&fs::read(root().join("crates/meowpuut-theme-import/tests/migrate/every-key.json")).unwrap()).unwrap();
    assert!(m.source.contains("fn deckLegacy(uv: vec2, time: num, hitUV: vec2, hitAge: num, combo: num, accent: vec3) -> vec4 {"));
    assert!(m.source.contains("deckShader @ 65% { use deckLegacy }"));
    assert!(m.source.contains("capShader @ 42% { use capLegacy }"));
    // A dialect error is a listed difference, never a silent drop.
    let broken = br#"{"surface":{"deckShader":{"code":"float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) { return float4(reflect(accent, accent), 1.0); }"}}}"#;
    let m = theme_json_to_mew(broken).unwrap();
    assert!(!m.source.contains("deckShader"));
    assert!(m.diffs.iter().any(|d| d.path == "surface.deckShader.code" && d.kind == DiffKind::NotCarried && d.why.contains("reflect")), "{:?}", m.diffs);
}

const DECK_HEAD: &str = "float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) {";

/// The migrated Mew of a theme whose deck shader is `code`, which must check, build and be installable.
fn migrate_deck_shader(code: &str) -> meowpuut_theme_import::migrate::Migration {
    let mut json: Value = serde_json::from_str(&meowpuut_skin::ugc_schema::default_theme_json("t", "t").unwrap()).unwrap();
    json["surface"]["deckShader"] = serde_json::json!({ "code": code });
    let m = theme_json_to_mew(json.to_string().as_bytes()).unwrap();
    let report = meowpuut_script::check(&m.source, None);
    assert!(!report.has_errors(), "{:?}\n{}", report.diagnostics, m.source);
    let imported = import_theme(m.source.as_bytes(), &[]);
    assert!(imported.ok, "{:?}\n{}", imported.diagnostics.iter().map(|d| (d.code, &d.message)).collect::<Vec<_>>(), m.source);
    m
}

#[test]
fn an_assigned_parameter_is_copied_into_a_var() {
    let m = migrate_deck_shader(&format!(
        "float hash(float2 p) {{ p = fract(p * 0.3183099 + 0.1); p *= 17.0; return fract(p.x * p.y * (p.x + p.y)); }}\n{DECK_HEAD} uv = uv * 2.0 - 1.0; return float4(accent * hash(uv), 1.0); }}"
    ));
    assert!(m.source.contains("var p: vec2 = pIn"), "{}", m.source);
    assert!(m.source.contains("var uv_: vec2 = uv"), "{}", m.source);
}

#[test]
fn locals_and_helper_parameters_named_like_standard_functions_are_renamed() {
    let m = migrate_deck_shader(&format!(
        "float3 adjust(float3 c, float contrast) {{ return c * contrast; }}\n{DECK_HEAD} float ensureContrast = 1.2; float hitBox = 0.5; float hitCircle = 0.1; return float4(adjust(accent, ensureContrast) * hitBox * hitCircle, 1.0); }}"
    ));
    assert!(m.source.contains("contrast_: num"), "{}", m.source);
}

#[test]
fn c_integer_arithmetic_keeps_its_truncation() {
    let m = migrate_deck_shader(&format!(
        "{DECK_HEAD} float acc = 0.0; for (int i = 0; i < 4; i++) {{ acc += sin(uv.x * float(i / 2)); }} int k = 3.7; acc += float(k) + float(int(uv.y * 5.0)); return float4(accent * clamp(acc, 0.0, 1.0), 1.0); }}"
    ));
    assert!(m.source.contains("(sign(i / 2) * floor(abs(i / 2)))"), "{}", m.source);
    assert!(m.source.contains("let k: num = (sign(3.7) * floor(abs(3.7)))"), "{}", m.source);
}

#[test]
fn overloaded_helpers_are_not_carried() {
    let json = serde_json::json!({ "surface": { "deckShader": { "code": format!(
        "float hash(float p) {{ return fract(p); }}\nfloat hash(float2 p) {{ return fract(p.x); }}\n{DECK_HEAD} return float4(accent * hash(uv), 1.0); }}") } } });
    let m = theme_json_to_mew(json.to_string().as_bytes()).unwrap();
    assert!(!m.source.contains("deckShader"));
    assert!(m.diffs.iter().any(|d| d.path == "surface.deckShader.code" && d.kind == DiffKind::NotCarried && d.why.contains("overloaded")), "{:?}", m.diffs);
}

#[test]
fn the_local_custom_shader_wins_over_the_shareable_deck_shader() {
    let json = serde_json::json!({
        "surface": { "deckShader": { "code": format!("{DECK_HEAD} return float4(accent, 1.0); }}"), "opacity": 0.5 } },
        "assets": { "customShader": { "code": format!("{DECK_HEAD} return float4(accent * 0.5, 1.0); }}"), "opacity": 0.8 } }
    });
    let m = theme_json_to_mew(json.to_string().as_bytes()).unwrap();
    assert!(m.source.contains("deckShader @ 80% { use deckLegacy }"), "{}", m.source);
    assert!(m.source.contains("accent * 0.5"));
    assert!(!m.source.contains("return vec4(accent, 1.0)"));
    for path in ["surface.deckShader.code", "surface.deckShader.opacity"] {
        assert!(m.diffs.iter().any(|d| d.path == path && d.kind == DiffKind::NotCarried), "{path}: {:?}", m.diffs);
    }
}

#[test]
fn a_shader_note_is_part_of_its_one_diff() {
    let m = migrate_deck_shader(&format!("{DECK_HEAD} return float4(accent * fmod(uv.x, 0.3), 1.0); }}"));
    let code: Vec<_> = m.diffs.iter().filter(|d| d.path == "surface.deckShader.code").collect();
    assert_eq!(code.len(), 1, "{:?}", m.diffs);
    assert!(code[0].why.contains("fmod"), "{:?}", code[0]);
}

#[test]
fn general_overrides_emit_before_specific_nine_key_and_grid_overrides() {
    let json = serde_json::json!({
        "keycap": {
            "overrides": {
                "r0c0": { "fill": "#666666" },
                "retype": { "fill": "#555555" },
                "segment": { "fill": "#444444" },
                "numberPad": { "fill": "#333333" },
                "1": { "fill": "#222222" },
                "symbols": { "fill": "#111111" },
                "row0": { "fill": "#000000" }
            }
        }
    });
    let m = theme_json_to_mew(json.to_string().as_bytes()).unwrap();
    let pos = |target: &str| m.source.find(&format!("override {target} ")).expect(target);
    assert!(pos("row0") < pos("1"));
    assert!(pos("row0") < pos("symbols"));
    assert!(pos("1") < pos("segment"));
    assert!(pos("symbols") < pos("numberPad"));
    assert!(pos("symbols") < pos("retype"));
    assert!(pos("numberPad") < pos("r0c0"));
    assert!(pos("segment") < pos("r0c0"));
}
