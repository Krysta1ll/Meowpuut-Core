//! The website studio's `keyboard.theme` components build through the apps' KDL builder, and the
//! site verifier and the builder judge theme keys from one table (`meowpuut_script::theme_keys`).

use meowpuut_kdl::builder::{build_keyboard_noting, CandidateItem, KeyMetric, KeyRole, LayoutState, ThemeSource};
use meowpuut_script::drawlist::{validate, BudgetCfg};
use meowpuut_script::host::HostId;
use meowpuut_script::site::{verify, Policies, Verified};
use meowpuut_script::{Code, Output, ParamOverrides, Report};

fn key(label: &str, x: f32, role: KeyRole) -> KeyMetric {
    KeyMetric {
        id: label.into(),
        label: label.into(),
        hint: String::new(),
        pinyin_hint: String::new(),
        x,
        y: 88.0,
        w: 36.0,
        h: 43.0,
        corner_radius: 8.5,
        row: 0,
        col: 0,
        role,
        icon_id: 0,
        has_menu_dot: false,
        dimmed: false,
        label_pt: 0.0,
    }
}

/// A held key (balloon up) and a word in the bar, so every region of the list is drawn.
fn layout(dark: bool) -> LayoutState {
    LayoutState {
        dark,
        popup_key: Some(0),
        keys: vec![key("q", 4.0, KeyRole::Character), key("空格", 44.0, KeyRole::Space)],
        candidates: vec![CandidateItem { text: "喵".into(), x: 20.0, y: 40.0, w: 40.0, h: 34.0, selected: true, secondary: false }],
        ..LayoutState::default()
    }
}

fn site(source: &str) -> Result<Output<Verified>, Box<Report>> {
    let mut contrast = |_: &_, _: &_| Ok(());
    verify(source, HostId::KeyboardTheme, Policies { literal: &|_| None, contrast: &mut contrast, bodies: &[] })
}

fn build(source: &str) -> Result<meowpuut_kdl::builder::Built, meowpuut_kdl::builder::BuildError> {
    build_keyboard_noting(ThemeSource::Meow { source, params: &ParamOverrides::default() }, &layout(false))
}

#[test]
fn every_studio_theme_component_builds() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../meowpuut-script/tests/corpus/studio");
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .expect("studio corpus")
        .map(|e| e.expect("entry").file_name().into_string().expect("utf-8 name"))
        .filter(|n| n.starts_with("theme.") && n.ends_with(".meow"))
        .collect();
    names.sort();
    assert_eq!(names.len(), 8, "{names:?}");
    let cfg = BudgetCfg::KEYBOARD_THEME;
    for name in &names {
        let source = std::fs::read_to_string(format!("{dir}/{name}")).expect("read example");
        for dark in [false, true] {
            let built = build_keyboard_noting(ThemeSource::Meow { source: &source, params: &ParamOverrides::default() }, &layout(dark))
                .unwrap_or_else(|e| panic!("{name}: {e} ({:?})", e.code()));
            validate(&built.mdl, cfg.max_bytes, cfg.max_ops).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            // What the list leaves out is reported, never dropped silently; since C7a and C7b it draws every block
            // these components use (the deck's motifs since c085d59).
            let undrawn: Vec<_> = built.undrawn.iter().map(|u| u.block).collect();
            assert!(undrawn.is_empty(), "{name}: {undrawn:?}");
        }
    }
}

#[test]
fn site_verifier_and_builder_read_one_key_table() {
    let unknown = "@meow 8.0 for keyboard.theme\n\nsurface {\n  barShape: capsule\n}\n";
    let report = site(unknown).expect_err("an unknown key fails the site");
    assert!(report.diagnostics.iter().any(|d| d.code == Code::EKdl001), "{:?}", report.diagnostics);
    assert_eq!(build(unknown).expect_err("an unknown key fails the builder").code(), Some(Code::EKdl001));

    // Every key is drawn since C7a and C7b (`circadian`, this case until then, too); a value can still be drawn in
    // part: the constellation scene leaves out its line through the keys hit, which would show where one typed.
    let later = "@meow 8.0 for keyboard.theme\n\neffects {\n  scene: constellation\n}\n";
    let out = site(later).expect("a value drawn in part passes the site with a notice");
    assert!(out.value.notices.iter().any(|d| d.code == Code::WKdl002), "{:?}", out.value.notices);
    assert!(out.report.diagnostics.iter().all(|d| d.code != Code::WKdl002), "{:?}", out.report.diagnostics);
    let built = build(later).expect("a value drawn in part still builds");
    assert_eq!(built.undrawn.iter().map(|u| (u.block, u.line.as_str())).collect::<Vec<_>>(), [("effects", "scene: constellation")]);

    let host = "@meow 8.0 for keyboard.theme\n\neffects {\n  sound: wood pitch 1.0x vol 70% bell off\n}\n";
    let out = site(host).expect("host feedback passes");
    assert!(out.report.diagnostics.iter().chain(&out.value.notices).all(|d| !matches!(d.code, Code::EKdl001 | Code::WKdl002)));
    assert!(build(host).expect("host feedback builds").undrawn.is_empty());
}
