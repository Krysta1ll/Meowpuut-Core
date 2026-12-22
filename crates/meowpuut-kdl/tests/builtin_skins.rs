//! Acceptance & G-20 hard-invariant suite for first-party `@meow 8.0` built-in skins
//! (`Meowpuut-Core/skins/builtin/<id>.meow`).

use std::fs;
use std::path::Path;

use meowpuut_kdl::builder::{
    build_keyboard, CandidateItem, KeyMetric, KeyRole, LayoutState, ThemeSource,
};
use meowpuut_kdl::builtins::{candidate_palette_slug, BUILTINS};
use meowpuut_script::drawlist::{validate, BudgetCfg};
use meowpuut_script::host::HostId;
use meowpuut_script::mbc::Policy;
use meowpuut_script::{check, compile_mbc, format, Code, ParamOverrides, ParamValue};
use meowpuut_theme_import::import_theme;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap()
}

fn sample_layout(dark: bool) -> LayoutState {
    LayoutState {
        dark,
        chevron_enabled: false,
        keys: vec![
            KeyMetric {
                id: "r0c0".into(),
                label: "a".into(),
                hint: String::new(),
                pinyin_hint: String::new(),
                x: 4.0,
                y: 88.0,
                w: 36.0,
                h: 43.0,
                corner_radius: 8.5,
                row: 0,
                col: 0,
                role: KeyRole::Character,
                icon_id: 0,
                has_menu_dot: false,
                dimmed: false,
                label_pt: 0.0,
            },
            KeyMetric {
                id: "r2c0".into(),
                label: String::new(),
                hint: String::new(),
                pinyin_hint: String::new(),
                x: 4.0,
                y: 196.0,
                w: 44.0,
                h: 43.0,
                corner_radius: 8.5,
                row: 2,
                col: 0,
                role: KeyRole::Utility,
                icon_id: 0x80,
                has_menu_dot: false,
                dimmed: false,
                label_pt: 0.0,
            },
            KeyMetric {
                id: "r3c2".into(),
                label: "空格".into(),
                hint: String::new(),
                pinyin_hint: String::new(),
                x: 110.0,
                y: 250.0,
                w: 180.0,
                h: 43.0,
                corner_radius: 8.5,
                row: 3,
                col: 2,
                role: KeyRole::Space,
                icon_id: 0,
                has_menu_dot: false,
                dimmed: false,
                label_pt: 16.0,
            },
            KeyMetric {
                id: "r3c4".into(),
                label: "確認".into(),
                hint: String::new(),
                pinyin_hint: String::new(),
                x: 310.0,
                y: 250.0,
                w: 88.0,
                h: 43.0,
                corner_radius: 8.5,
                row: 3,
                col: 4,
                role: KeyRole::Accent,
                icon_id: 0,
                has_menu_dot: false,
                dimmed: false,
                label_pt: 16.0,
            },
        ],
        candidates: vec![CandidateItem {
            text: "喵撲".into(),
            x: 18.7,
            y: 41.0,
            w: 62.6,
            h: 32.0,
            selected: true,
            secondary: false,
        }],
        ..LayoutState::default()
    }
}

#[test]
fn builtin_files_are_canonical_meow_80_and_have_zero_native_only_powers() {
    let root = repo_root();
    let cfg = BudgetCfg::KEYBOARD_THEME;
    for b in BUILTINS {
        let on_disk = fs::read_to_string(root.join(b.path))
            .unwrap_or_else(|e| panic!("missing {}: {e}", b.path));
        assert_eq!(b.source, on_disk, "{} embedded source out of sync", b.path);

        let fmt_out = format(b.source).unwrap_or_else(|r| panic!("{}: format failed: {r:?}", b.id));
        assert_eq!(fmt_out.value, b.source, "{}: not in canonical Mew 8.0 form", b.path);
        assert!(fmt_out.report.diagnostics.is_empty(), "{}: diagnostics {:?}", b.id, fmt_out.report.diagnostics);
        assert!(fmt_out.report.notes.is_empty(), "{}: repair notes {:?}", b.id, fmt_out.report.notes);

        let rep = check(b.source, None);
        assert!(!rep.has_errors(), "{}: check failed {:?}", b.id, rep.diagnostics);
        assert_eq!(rep.host, Some(HostId::KeyboardTheme));

        let imported = import_theme(b.source.as_bytes(), &[]);
        assert!(imported.ok, "{}: import_theme rejected builtin: {:?}", b.id, imported.diagnostics);
        assert_eq!(imported.version.as_deref(), Some("8.0"));
        assert!(
            imported.diagnostics.iter().all(|d| d.severity != "error"),
            "{}: import errors {:?}",
            b.id,
            imported.diagnostics
        );

        for dark in [false, true] {
            let mut layout = sample_layout(dark);
            if dark {
                layout.popup_key = Some(0);
            }
            let via_builtin = build_keyboard(ThemeSource::Builtin(b.id), &layout).expect("builtin build");
            let via_meow = build_keyboard(
                ThemeSource::Meow { source: &on_disk, params: &ParamOverrides::default() },
                &layout,
            )
            .expect("user meow build");
            assert_eq!(via_builtin, via_meow, "{}: Builtin vs raw .meow diverged (dark={dark})", b.id);
            validate(&via_builtin, cfg.max_bytes, cfg.max_ops).expect("valid MDL1");
        }
    }
}

#[test]
fn palette_params_and_all_twelve_shipped_zijing_slugs_compile_without_native_escape_hatches() {
    for id in ["current", "classic", "pixel"] {
        let src = BUILTINS.iter().find(|b| b.id == id).unwrap().source;
        let base_mdl = build_keyboard(ThemeSource::Builtin(id), &sample_layout(false)).unwrap();
        for idx in 1u8..=5 {
            let slug = candidate_palette_slug(idx).unwrap();
            let mut layout = sample_layout(false);
            layout.palette_index = idx;
            let via_builtin = build_keyboard(ThemeSource::Builtin(id), &layout).unwrap();
            let overrides = ParamOverrides {
                values: vec![("palette".into(), ParamValue::Choice(slug.into()))],
            };
            let via_meow = build_keyboard(
                ThemeSource::Meow { source: src, params: &overrides },
                &sample_layout(false),
            )
            .unwrap();
            assert_eq!(via_builtin, via_meow, "{id} palette_index={idx} ({slug}) must equal Meow param");
            assert_ne!(via_builtin, base_mdl, "{id} palette `{slug}` must change MDL1 colours vs rose");
        }
    }

    let glyph_src = BUILTINS.iter().find(|b| b.id == "glyph").unwrap().source;
    let mut base_layout = sample_layout(false);
    base_layout.glyph_scene = 0;
    for (i, slug) in [
        "hills", "sea", "street", "bamboo", "snow", "moon",
        "fuji", "hong-kong", "volcano", "desert", "maple", "lunar",
    ]
    .into_iter()
    .enumerate()
    {
        let pinned = glyph_src.replace("glyphScene: auto", &format!("glyphScene: {slug}"));
        let via_script = build_keyboard(
            ThemeSource::Meow { source: &pinned, params: &ParamOverrides::default() },
            &base_layout,
        )
        .unwrap_or_else(|e| panic!("glyphScene `{slug}` failed: {e}"));
        let mut forced = sample_layout(false);
        forced.glyph_scene = (i + 1) as u8;
        let via_layout = build_keyboard(ThemeSource::Builtin("glyph"), &forced).unwrap();
        assert_eq!(via_script, via_layout, "glyphScene `{slug}` must equal 1-based scene {}", i + 1);
    }
}

/// G-20 cases for this row: a built-in has no exemption. Its own source plus one construct the
/// `keyboard.theme` host forbids fails through the same KDL path a user script takes, and no
/// built-in compiles to an MBC1 live module.
#[test]
fn g20_builtins_get_no_exemption_from_keyboard_theme_guards() {
    let layout = sample_layout(false);
    let theme = HostId::KeyboardTheme;
    let policy = Policy { host: theme, granted: theme.profile().caps };
    for b in BUILTINS {
        // Invariants 1–3: no save channel, no T2 input, and no I/O names exist at all.
        for (forbidden, code) in [
            ("save { best: num = 0 }", Code::ECap001),
            ("on pad(e) { }", Code::ETir001),
            ("view backdrop { net.fetch(\"https://example.com\") }", Code::ENam001),
            ("view backdrop { clipboard.read() }", Code::ENam001),
        ] {
            let src = format!("{}\n{forbidden}\n", b.source);
            let rep = check(&src, None);
            assert!(rep.diagnostics.iter().any(|d| d.code == code), "{}: `{forbidden}` must give {code:?}, got {:?}", b.id, rep.diagnostics);
            let built = build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &layout);
            assert!(built.is_err(), "{}: `{forbidden}` reached MDL1", b.id);
        }
        assert!(compile_mbc(b.source, &policy, &ParamOverrides::default()).is_err(), "{}: compiled to MBC1", b.id);
    }
}
