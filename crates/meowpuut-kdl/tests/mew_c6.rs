//! Mew master plan v2.1, C6: the gallery gaps in the language, each with a micro test on the small base theme.

use meowpuut_kdl::builder::{build_keyboard, BuildError, LayoutState, ThemeSource};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_script::drawlist::{validate, OpIter, OP_GRAD_LINEAR, OP_GRAD_RADIAL};
use meowpuut_script::fold::ParamOverrides;

pub const BASE: &str = "@meow 8.0 for keyboard.theme

surface {
  material: enamel 72%
  glass: cloud soft
}

palette light {
  deck: #EFE6DE -> #E3D9D0 @ 180deg
  bar: #F4EEE8 ink #2B2520 / #7A7068
  pill: #3E6B68 -> #2E5250 text #FFFFFF
  keys: #F6F1EC util #E4DCD4 text #2B2520 border #CFC5BB accent #3E6B68
}

palette dark {
  deck: #26221F -> #1D1A18 @ 180deg
  bar: #2F2A26 ink #F4EEE8 / #A89E95
  pill: #6E9C98 -> #4F7C78 text #FFFFFF
  keys: #3A342F util #2F2A26 text #F4EEE8 border #4A433D accent #6E9C98
}
";

pub fn phone(dark: bool) -> LayoutState {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle capture"), dark);
    idle_bar(&mut l);
    l
}

pub fn try_build(extra: &str, layout: &LayoutState) -> Result<Vec<u8>, BuildError> {
    let src = format!("{BASE}{extra}");
    build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, layout)
}

pub fn build(extra: &str, layout: &LayoutState) -> Vec<u8> {
    try_build(extra, layout).unwrap_or_else(|e| match e {
        BuildError::Script(r) => panic!("build: {:?}", r.diagnostics),
        e => panic!("build: {e:?}"),
    })
}

/// The payloads of every op `opcode` in a built list.
pub fn ops_of(mdl: &[u8], opcode: u8) -> Vec<Vec<u8>> {
    let (_, iter) = OpIter::new_checked(mdl, 1 << 20, u16::MAX).expect("valid list");
    iter.filter(|o| o.opcode == opcode).map(|o| o.payload.to_vec()).collect()
}

/// #13: `draw.linearGrad` takes up to 8 stops (`c2..c7`, `t1..t6`), `draw.radialGrad` up to 6 (`c2..c5`).
#[test]
fn gradients_open_the_stops_mdl1_has() {
    let view = "view backdrop {
  draw.linearGrad(0, 0, box.w, 40, #FF0000, #FF8800, {c2: #FFFF00, c3: #00FF00, c4: #00FFFF, c5: #0000FF, c6: #8800FF, c7: #FF00FF, t1: 0.1})
  draw.radialGrad(60, 60, 30, 30, #FFFFFF, #CCCCCC, {c2: #999999, c3: #666666, c4: #333333, c5: #000000})
}\n";
    let mdl = build(view, &phone(false));
    validate(&mdl, 1 << 20, u16::MAX).expect("valid");
    let lin = ops_of(&mdl, OP_GRAD_LINEAR);
    let stops = |p: &[u8]| usize::from(p[37]);
    assert_eq!(lin.iter().map(|p| stops(p)).max(), Some(8));
    let rad = ops_of(&mdl, OP_GRAD_RADIAL);
    assert_eq!(rad.iter().map(|p| stops(p)).max(), Some(6));
    // the stops are 0, 0.1, then evenly spaced from t2 on, 1 at the end
    let p = lin.iter().find(|p| stops(p) == 8).expect("8 stops");
    let t = |i: usize| f32::from_le_bytes(p[40 + 8 * i + 4..40 + 8 * i + 8].try_into().unwrap());
    assert_eq!((t(0), t(7)), (0.0, 1.0));
    assert!((t(1) - 0.1).abs() < 1e-6);
    assert!((t(2) - 2.0 / 7.0).abs() < 1e-6);
}

/// The opcodes of a built list in order.
fn opcodes(mdl: &[u8]) -> Vec<u8> {
    let (_, iter) = OpIter::new_checked(mdl, 1 << 20, u16::MAX).expect("valid list");
    iter.map(|o| o.opcode).collect()
}

/// #14: `surface { deckShaderLayer: overBackdrop }` draws the deck shader after the backdrop view; `overlayLayer:
/// belowPopup` draws the overlay view before the cats and the press balloon.
#[test]
fn layer_order_is_the_authors_to_set() {
    use meowpuut_script::drawlist::{OP_CIRCLE, OP_SHADE_RECT};
    let shader = "fn deckFx(uv: vec2) -> vec4 {\n  return vec4(uv.x, uv.y, 0.5, 0.5)\n}\n";
    let backdrop = "view backdrop {\n  draw.circle(60, 60, 17, #3E6B68)\n}\n";
    let build_with = |surface: &str| {
        let src = format!("{shader}{backdrop}");
        let extra = format!("{src}deckShader {{ use deckFx }}\n");
        // the surface keys sit in the base theme's `surface` block: replace it
        let base = BASE.replace("surface {\n", &format!("surface {{\n{surface}"));
        let full = format!("{base}{extra}");
        build_keyboard(ThemeSource::Meow { source: &full, params: &ParamOverrides::default() }, &phone(false))
    };
    let order = |mdl: &[u8]| {
        let ops = opcodes(mdl);
        let shade = ops.iter().position(|&o| o == OP_SHADE_RECT).expect("deck shader");
        // the backdrop's circle: the first CIRCLE before the keys' region
        let circle = ops.iter().position(|&o| o == OP_CIRCLE).expect("backdrop circle");
        (shade, circle)
    };
    let under = build_with("").unwrap_or_else(|e| panic!("under: {e:?}"));
    let (shade, circle) = order(&under);
    assert!(shade < circle, "by default the shader lies under the backdrop view");
    let over = build_with("  deckShaderLayer: overBackdrop\n").unwrap_or_else(|e| panic!("over: {e:?}"));
    let (shade, circle) = order(&over);
    assert!(circle < shade, "overBackdrop draws the shader after the backdrop view");
}

#[test]
fn the_overlay_view_can_lie_under_the_cats() {
    use meowpuut_script::drawlist::{OP_CAT, OP_RECT};
    let overlay = "view overlay {\n  draw.rect(12, 12, 30, 30, #FF0000FF)\n}\n";
    let build_with = |layer: &str| {
        let base = BASE.replace("surface {\n", &format!("surface {{\n  cats: perched pixel\n{layer}"));
        let full = format!("{base}{overlay}");
        build_keyboard(ThemeSource::Meow { source: &full, params: &ParamOverrides::default() }, &phone(false)).expect("builds")
    };
    let positions = |mdl: &[u8]| {
        let (_, iter) = OpIter::new_checked(mdl, 1 << 20, u16::MAX).expect("valid");
        let ops: Vec<_> = iter.map(|o| (o.opcode, o.payload.to_vec())).collect();
        let red = ops.iter().position(|(op, p)| *op == OP_RECT && p[16..20] == [0xFF, 0x00, 0x00, 0xFF]).expect("overlay rect");
        let cat = ops.iter().position(|(op, _)| *op == OP_CAT).expect("a perched cat");
        (red, cat)
    };
    let (red, cat) = positions(&build_with(""));
    assert!(cat < red, "by default the overlay is drawn over the cats");
    let (red, cat) = positions(&build_with("  overlayLayer: belowPopup\n"));
    assert!(red < cat, "belowPopup draws the overlay first");
}

/// #8: `override <target> { … }` dresses the keys its target names; the other keys keep the theme's face.
#[test]
fn an_override_dresses_only_its_keys() {
    use meowpuut_script::drawlist::OP_ANIM_KEY;
    let plain = build("keycap {\n  style: shape rrect r 8pt opacity 100% shadow 0% border 0pt press tint\n}\n", &phone(false));
    let themed = build(
        "keycap {\n  style: shape rrect r 8pt opacity 100% shadow 0% border 0pt press tint\n  override space { fill #FF0000 glow #00FF00 }\n  override row0 { fill #0000FF -> #000080 }\n}\n",
        &phone(false),
    );
    // each key's ANIM_KEY: rest fill at payload+60, glow at +68
    let keys = |mdl: &[u8]| ops_of(mdl, OP_ANIM_KEY).into_iter().map(|p| (u32::from_le_bytes(p[56..60].try_into().unwrap()), u32::from_le_bytes(p[64..68].try_into().unwrap()))).collect::<Vec<_>>();
    let (a, b) = (keys(&plain), keys(&themed));
    assert_eq!(a.len(), b.len());
    let red = b.iter().filter(|(rest, _)| *rest == 0xFF00_00FF).count();
    let blue_row = b.iter().filter(|(rest, _)| *rest == 0x0000_FFFF).count();
    assert_eq!(red, 1, "one space bar: {b:x?}");
    assert!(blue_row >= 8, "row 0's letters: {blue_row}");
    assert_eq!(b.iter().filter(|(_, glow)| *glow == 0x00FF_00FF).count(), 1, "the space bar's glow");
    assert!(a.iter().all(|(rest, _)| *rest != 0xFF00_00FF));
}

#[test]
fn an_override_with_an_unknown_target_is_an_error() {
    let src = format!("{BASE}keycap {{\n  override spacebar {{ fill #FF0000 }}\n}}\n");
    let r = build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &phone(false));
    assert!(matches!(r, Err(BuildError::ThemeLine { .. })), "{:?}", r.map(|l| l.len()));
}

/// #3: `draw.ambient` names every kind MDL1 v3 has and takes `bind`, `react` and the pivot.
#[test]
fn ambient_reaches_the_v3_kinds_binds_and_pivot() {
    use meowpuut_script::drawlist::OP_ANIM_AMBIENT;
    let view = r#"view backdrop {
  draw.push()
  draw.ambient("scroll", {speed: 0.5, amp: 1, px: 40, py: -2, bind: "tapPulse", react: 0.3})
  draw.rect(0, 0, 80, 20, #3E6B68)
  draw.pop()
  draw.push()
  draw.ambient("aim", {bind: "lastHit"})
  draw.circle(60, 60, 10, #C9A96E)
  draw.pop()
  draw.push()
  draw.ambient("breathe")
  draw.circle(90, 60, 10, #C9A96E)
  draw.pop()
}
"#;
    let mdl = build(view, &phone(false));
    assert_eq!(u16::from_le_bytes([mdl[4], mdl[5]]), 3, "a v3 kind raises the list to version 3");
    let a = ops_of(&mdl, OP_ANIM_AMBIENT);
    assert_eq!(a.len(), 3);
    let f = |p: &[u8], at: usize| f32::from_le_bytes(p[at..at + 4].try_into().unwrap());
    assert_eq!((a[0][0], a[0][1]), (7, 6));
    assert_eq!((f(&a[0], 4), f(&a[0], 8), f(&a[0], 12), f(&a[0], 24)), (40.0, -2.0, 0.5, 0.3));
    assert_eq!((a[1][0], a[1][1]), (12, 7));
    assert_eq!((a[2][0], a[2][1]), (1, 0), "breathe, unbound, as before");
    // the keys' ANIM_KEY (the base theme has press particles) carry no particle bits in a version-3 list
    let (_, iter) = OpIter::new_checked(&mdl, 1 << 20, u16::MAX).expect("valid");
    let keys: Vec<u8> = iter.filter(|o| o.opcode == meowpuut_script::drawlist::OP_ANIM_KEY).map(|o| o.flags).collect();
    assert!(!keys.is_empty() && keys.iter().all(|&f| f == 0), "{keys:?}");
}


/// #7: a theme view bakes once, so its budget is the plan's: 1 024 ops, 64 KiB and 400k fuel, not 256 ops, 32 KiB and
/// 120k. (The 512 area units still cap how many tiny ops fit: each op costs one unit at least.)
#[test]
fn a_baked_view_has_room_for_four_hundred_ops_and_a_heavy_loop() {
    use meowpuut_script::drawlist::OP_RECT;
    let view = "view backdrop {\n  for i in 0..450 {\n    let a = sin(i * 0.1) * cos(i * 0.07) + sqrt(i)\n    draw.rect(i % 400, a * 3 + 40, 2, 1, #3E6B6808)\n  }\n}\n";
    let mdl = build(view, &phone(false));
    assert!(ops_of(&mdl, OP_RECT).len() >= 450);
}

/// #11: a `keyboard.theme` view may write its own words, up to 64 literals (the safety review of what they say
/// belongs to the publishing gate, `LANGUAGE.md` §7 step 12).
#[test]
fn a_theme_view_may_write_its_own_words() {
    use meowpuut_script::drawlist::OP_TEXT;
    let view = "view overlay {\n  draw.text(\"CRT 01\", 30, 30, {size: 12})\n}\n";
    let mdl = build(view, &phone(false));
    assert!(ops_of(&mdl, OP_TEXT).iter().any(|p| p.windows(6).any(|w| w == b"CRT 01")), "the literal is drawn");
    let many: String = (0..65).map(|i| format!("  draw.text(\"w{i}\", 10, {}, {{size: 9}})\n", 10 + i)).collect();
    match try_build(&format!("view overlay {{\n{many}}}\n"), &phone(false)) {
        Err(BuildError::Script(r)) => assert!(r.diagnostics.iter().any(|d| d.code == meowpuut_script::Code::ELim004), "{:?}", r.diagnostics),
        other => panic!("65 literals should be refused, got {:?}", other.map(|m| m.len())),
    }
}

/// #2: `view keycap` is drawn once for every key, inside that key's scope, with `thisKey.*` set to it.
#[test]
fn a_keycap_view_is_drawn_for_each_key() {
    use meowpuut_script::drawlist::{OP_ANIM_KEY, OP_POP, OP_PUSH, OP_RECT};
    let layout = phone(false);
    let keys = layout.keys.len();
    let view = "view keycap {\n  draw.rect(thisKey.x + 2, thisKey.y + 2, 3, 3, thisKey.role == 3 ? #FF0000 : #00FF00)\n}\n";
    let mdl = build(view, &layout);
    let (_, iter) = OpIter::new_checked(&mdl, 1 << 20, u16::MAX).expect("valid");
    // walk: every ANIM_KEY scope holds exactly one of the view's rects, at its key's corner
    let mut depth = 0;
    let (mut in_key, mut found) = (None, Vec::new());
    for op in iter {
        match op.opcode {
            OP_PUSH => depth += 1,
            OP_POP => {
                depth -= 1;
                if depth == 0 {
                    in_key = None;
                }
            }
            OP_ANIM_KEY => in_key = Some(u16::from_le_bytes([op.payload[0], op.payload[1]])),
            OP_RECT => {
                let f = |at: usize| f32::from_le_bytes(op.payload[at..at + 4].try_into().unwrap());
                let color = u32::from_le_bytes(op.payload[16..20].try_into().unwrap());
                if let (Some(i), true) = (in_key, color == 0xFF00_00FF || color == 0x00FF_00FF) {
                    found.push((i, f(0), f(4), color == 0xFF00_00FF));
                }
            }
            _ => {}
        }
    }
    assert_eq!(found.len(), keys);
    for (i, x, y, red) in found {
        let k = &layout.keys[usize::from(i)];
        assert_eq!((x, y), (k.x + 2.0, k.y + 2.0));
        assert_eq!(red, k.role == meowpuut_kdl::builder::KeyRole::Space);
    }
}

#[test]
fn a_keycap_view_that_nests_too_deep_is_refused() {
    let view = "view keycap {\n  draw.push()\n  draw.push()\n  draw.push()\n  draw.push()\n  draw.push()\n  draw.push()\n  draw.push()\n  draw.rect(0, 0, 2, 2, #FF0000)\n  draw.pop()\n  draw.pop()\n  draw.pop()\n  draw.pop()\n  draw.pop()\n  draw.pop()\n  draw.pop()\n}\n";
    match try_build(view, &phone(false)) {
        Err(BuildError::Script(r)) => assert!(r.diagnostics.iter().any(|d| d.code == meowpuut_script::Code::EBud004), "{:?}", r.diagnostics),
        other => panic!("expected E-BUD-004, got {:?}", other.map(|m| m.len())),
    }
}

/// #5: the keycap line's new words reach the list: `KEY_FX` (squash, face only, legend colour, glow), the shadow's
/// offset and colour, and the legend centred on the face.
#[test]
fn the_keycap_line_says_what_the_gallery_needed() {
    use meowpuut_script::drawlist::{OP_KEY_FX, OP_SHADOW_DROP, OP_TEXT};
    let line = "keycap {\n  style: shape rrect r 8pt opacity 100% shadow 40% blur 4pt shadowDx 2 shadowDy 5 shadowColor #112233 press glow pressScale 94% 88% faceOnly legendGlow pressLegend #FFFFFF pressGlow #FFAA00 9\n  sculpt: depth 4pt skirt #808080\n}\n";
    let mdl = build(line, &phone(false));
    assert_eq!(u16::from_le_bytes([mdl[4], mdl[5]]), 3, "KEY_FX makes the list version 3");
    let fx = ops_of(&mdl, OP_KEY_FX);
    assert_eq!(fx.len(), phone(false).keys.len());
    let f = |p: &[u8], at: usize| f32::from_le_bytes(p[at..at + 4].try_into().unwrap());
    let u = |p: &[u8], at: usize| u32::from_le_bytes(p[at..at + 4].try_into().unwrap());
    assert_eq!((fx[0][2], fx[0][3]), (2, 0x03), "glow press, face only + legend glow");
    assert_eq!((f(&fx[0], 4), f(&fx[0], 8)), (0.94, 0.88));
    assert_eq!((u(&fx[0], 12), u(&fx[0], 16), f(&fx[0], 20)), (0xFFFF_FFFF, 0xFFAA_00FF, 9.0));
    let shadows = ops_of(&mdl, OP_SHADOW_DROP);
    assert!(shadows.iter().any(|p| f(p, 20) == 2.0 && f(p, 24) == 5.0 && (u(p, 32) >> 8) == 0x0011_2233), "{} shadows", shadows.len());
    // no ANIM_KEY particle bits in the version-3 list
    let (_, iter) = OpIter::new_checked(&mdl, 1 << 20, u16::MAX).expect("valid");
    assert!(iter.filter(|o| o.opcode == meowpuut_script::drawlist::OP_ANIM_KEY).all(|o| o.flags == 0));
    // legendOnFace lifts the legends by half the skirt
    let legend_y = |m: &[u8]| {
        let runs: f32 = ops_of(m, meowpuut_script::drawlist::OP_GLYPH_RUN).iter().map(|p| f(p, 32)).sum();
        let texts: f32 = ops_of(m, OP_TEXT).iter().map(|p| f(p, 4)).sum();
        runs + texts
    };
    let lifted = build(&line.replace("press glow", "legendOnFace press glow"), &phone(false));
    assert!(legend_y(&lifted) < legend_y(&mdl));
}

// --- wave 2 review fixes (C5A) ---

/// blocker: a theme with press particles whose `view keycap` draws a v3 op (here an ambient kind 7) used to panic the
/// build on `check_v3_anim_key`; the list is now v3 with no particle bits.
#[test]
fn press_particles_and_a_v3_keycap_view_build_without_a_panic() {
    use meowpuut_script::drawlist::OP_ANIM_KEY;
    let view = "view keycap {\n  draw.push()\n  draw.ambient(\"scroll\")\n  draw.rect(thisKey.x, thisKey.y, 4, 4, #FF0000)\n  draw.pop()\n}\n";
    let particles = "effects {\n  particles: heart density 1.0x\n}\n";
    let mdl = build(&format!("{particles}{view}"), &phone(false));
    assert_eq!(u16::from_le_bytes([mdl[4], mdl[5]]), 3);
    let (_, iter) = OpIter::new_checked(&mdl, 1 << 20, u16::MAX).expect("valid");
    let flags: Vec<u8> = iter.filter(|o| o.opcode == OP_ANIM_KEY).map(|o| o.flags).collect();
    assert!(!flags.is_empty() && flags.iter().all(|&f| f == 0), "{flags:?}");
}

/// `view  keycap` (two blanks) or a tab is the same view: the bake must be keyed on the keys then too.
#[test]
fn a_keycap_view_is_found_whatever_the_blanks() {
    use meowpuut_kdl::builder::has_keycap_view;
    assert!(has_keycap_view("view keycap {\n}\n"));
    assert!(has_keycap_view("view  keycap {\n}\n"));
    assert!(has_keycap_view("a\nview\tkeycap {\n}\n"));
    assert!(!has_keycap_view("view keycaps {\n}\n"));
    assert!(!has_keycap_view("interview keycap\n"));
    assert!(!has_keycap_view("view\nkeycap\n"));
}

/// `thisKey` is a keyboard theme's: another host has no such name.
#[test]
fn thiskey_is_only_a_keyboard_themes() {
    let src = "@meow 8.0 for deco.widget\n\nview {\n  draw.rect(thisKey.x, 0, 1, 1, #FF0000)\n}\n";
    let r = meowpuut_script::check(src, None);
    assert!(r.diagnostics.iter().any(|d| d.severity() == meowpuut_script::diag::Severity::Error), "{:?}", r.diagnostics);
}

/// `keycap { legend: bits N }` (open keys) draws `view keycap` as the plain keys do.
#[test]
fn open_keys_draw_the_keycap_view() {
    use meowpuut_script::drawlist::OP_RECT;
    let line = "keycap {\n  legend: bits 3\n}\nview keycap {\n  draw.rect(thisKey.x, thisKey.y, 4, 4, #FF0000)\n}\n";
    let layout = phone(false);
    let mdl = build(line, &layout);
    let red = ops_of(&mdl, OP_RECT).iter().filter(|p| u32::from_le_bytes(p[16..20].try_into().unwrap()) == 0xFF00_00FF).count();
    assert_eq!(red, layout.keys.len());
}

/// `deckShaderLayer: overBackdrop` moves the built-in deck shader too.
#[test]
fn the_built_in_deck_shader_follows_the_layer() {
    use meowpuut_script::drawlist::{OP_CIRCLE, OP_SHADE_RECT};
    let backdrop = "view backdrop {\n  draw.circle(60, 60, 17, #3E6B68)\n}\n";
    let with = |layer: &str| {
        let base = BASE.replace("surface {\n", &format!("surface {{\n  shader: liquidGlass\n{layer}"));
        let full = format!("{base}{backdrop}");
        let mdl = build_keyboard(ThemeSource::Meow { source: &full, params: &ParamOverrides::default() }, &phone(false)).expect("builds");
        let ops = opcodes(&mdl);
        (ops.iter().position(|&o| o == OP_SHADE_RECT).expect("shader"), ops.iter().position(|&o| o == OP_CIRCLE).expect("circle"))
    };
    let (shade, circle) = with("");
    assert!(shade < circle);
    let (shade, circle) = with("  deckShaderLayer: overBackdrop\n");
    assert!(circle < shade);
}

#[test]
fn nine_key_overrides_match_and_specific_targets_win_over_general() {
    use meowpuut_kdl::builder::{KeyMetric, KeyRole};
    use meowpuut_script::drawlist::OP_ANIM_KEY;

    let key = |id: &str, label: &str, row: u16, col: u16, role: KeyRole| KeyMetric {
        id: id.into(),
        label: label.into(),
        hint: String::new(),
        pinyin_hint: String::new(),
        x: 4.0 + f32::from(col) * 80.0,
        y: 88.0 + f32::from(row) * 52.0,
        w: 72.0,
        h: 44.0,
        corner_radius: 8.5,
        row,
        col,
        role,
        icon_id: 0,
        has_menu_dot: false,
        dimmed: false,
        label_pt: 0.0,
    };

    let mut layout = phone(false);
    layout.popup_key = None;
    layout.keys = vec![
        key("r0c0", "分詞", 0, 0, KeyRole::Character),
        key("r0c1", "1", 0, 1, KeyRole::Character),
        key("r1c0", "重輸", 1, 0, KeyRole::Utility),
        key("r2c0", "123", 2, 0, KeyRole::Utility),
        key("r3c0", "九鍵", 3, 0, KeyRole::Utility),
    ];

    // Emit general targets before specific ones (`symbols` before `numberPad`, `1` before `segment`).
    let mdl = build(
        "keycap {\n  style: shape rrect r 8pt opacity 100% shadow 0% border 0pt press tint\n  override symbols { fill #111111 }\n  override 1 { fill #222222 }\n  override numberPad { fill #333333 }\n  override segment { fill #444444 }\n  override retype { fill #555555 }\n}\n",
        &layout,
    );
    let fills: Vec<u32> = ops_of(&mdl, OP_ANIM_KEY)
        .into_iter()
        .map(|p| u32::from_le_bytes(p[56..60].try_into().unwrap()))
        .collect();
    assert_eq!(
        fills,
        vec![0x4444_44FF, 0x2222_22FF, 0x5555_55FF, 0x3333_33FF, 0x1111_11FF],
        "expected segment->#444444, 1->#222222, retype->#555555, numberPad->#333333, 九鍵(symbols)->#111111"
    );

    // `r<row>c<col>` overrides a specific cell over `row0` and `segment`.
    let mdl_cell = build(
        "keycap {\n  style: shape rrect r 8pt opacity 100% shadow 0% border 0pt press tint\n  override row0 { fill #101010 }\n  override r0c1 { fill #778899 }\n}\n",
        &layout,
    );
    let cell_fills: Vec<u32> = ops_of(&mdl_cell, OP_ANIM_KEY)
        .into_iter()
        .map(|p| u32::from_le_bytes(p[56..60].try_into().unwrap()))
        .collect();
    assert_eq!(cell_fills[0], 0x1010_10FF);
    assert_eq!(cell_fills[1], 0x7788_99FF);

    // `row4` and single-char Unicode (Zhuyin/CJK) targets work both in Mew and `theme.json`.
    let mut row4_layout = phone(false);
    row4_layout.popup_key = None;
    row4_layout.keys = vec![
        key("r4c0", "ㄅ", 4, 0, KeyRole::Character),
        key("r4c1", "ㄆ", 4, 1, KeyRole::Character),
    ];
    let theme_json = serde_json::json!({
        "keycap": {
            "opacity": 1.0,
            "overrides": {
                "row4": { "fill": "#123456" },
                "ㄅ": { "fill": "#654321" }
            }
        }
    });
    let mdl_json = meowpuut_kdl::builder::build_keyboard_from_theme_json(&serde_json::to_vec(&theme_json).unwrap(), &row4_layout).unwrap();
    let json_fills: Vec<u32> = ops_of(&mdl_json, OP_ANIM_KEY)
        .into_iter()
        .map(|p| u32::from_le_bytes(p[56..60].try_into().unwrap()))
        .collect();
    assert_eq!(json_fills, vec![0x6543_21FF, 0x1234_56FF]);
}

#[test]
fn candidate_bar_applies_font_family_weight_and_theme_json_candidate_scale() {
    use meowpuut_kdl::builder::{build_keyboard_from_theme_json, CandidateItem};
    use meowpuut_script::drawlist::{OpIter, OP_TEXT};

    let mut layout = phone(false);
    layout.candidates = vec![
        CandidateItem { text: "SEL".into(), x: 12.0, y: 8.0, w: 50.0, h: 32.0, selected: true, secondary: false },
        CandidateItem { text: "ALT".into(), x: 70.0, y: 8.0, w: 50.0, h: 32.0, selected: false, secondary: false },
    ];

    let text_ops = |mdl: &[u8]| -> Vec<(String, u8, u8, f32)> {
        let (_, iter) = OpIter::new_checked(mdl, 1 << 20, u16::MAX).expect("valid");
        iter.filter(|o| o.opcode == OP_TEXT)
            .map(|o| {
                let family = (o.flags >> 2) & 0x07;
                let weight = o.payload[17];
                let size = f32::from_le_bytes(o.payload[8..12].try_into().unwrap());
                let len = usize::from(u16::from_le_bytes([o.payload[18], o.payload[19]]));
                let text = String::from_utf8_lossy(&o.payload[20..20 + len]).into_owned();
                (text, family, weight, size)
            })
            .collect()
    };

    let mdl_serif = build("type {\n  family: serif\n  weight: medium\n}\n", &layout);
    let ops_serif = text_ops(&mdl_serif);
    let sel = ops_serif.iter().find(|t| t.0 == "SEL").expect("SEL op");
    let alt = ops_serif.iter().find(|t| t.0 == "ALT").expect("ALT op");
    assert_eq!((sel.1, sel.2), (2, 3), "selected candidate should be serif(2), semibold(3)");
    assert_eq!((alt.1, alt.2), (2, 2), "unselected candidate should be serif(2), medium(2)");

    // `family: pixel` (4) must map candidate family to 0 (system) rather than pixel atlas.
    let mdl_pixel = build("type {\n  family: pixel\n}\n", &layout);
    let ops_pixel = text_ops(&mdl_pixel);
    let sel_px = ops_pixel.iter().find(|t| t.0 == "SEL").expect("SEL op");
    assert_eq!(sel_px.1, 0);

    // `ThemeModel::from_theme_json` reads `typography.candidateScale`.
    let base_json = serde_json::json!({
        "typography": {"fontFamily": "serif", "fontWeight": "light", "candidateScale": 1.0}
    });
    let scaled_json = serde_json::json!({
        "typography": {"fontFamily": "serif", "fontWeight": "light", "candidateScale": 1.25}
    });
    let mdl_base = build_keyboard_from_theme_json(&serde_json::to_vec(&base_json).unwrap(), &layout).unwrap();
    let mdl_scaled = build_keyboard_from_theme_json(&serde_json::to_vec(&scaled_json).unwrap(), &layout).unwrap();
    let base_sel = text_ops(&mdl_base).into_iter().find(|t| t.0 == "SEL").unwrap();
    let scaled_sel = text_ops(&mdl_scaled).into_iter().find(|t| t.0 == "SEL").unwrap();
    assert_eq!((scaled_sel.1, scaled_sel.2), (2, 1), "light(0) selected -> regular(1)");
    assert!((scaled_sel.3 - base_sel.3 * 1.25).abs() < 0.05, "{} vs {}", scaled_sel.3, base_sel.3);
}

/// `draw.legend` puts what the key says where the view has it, once for each call and instead of the key's own; the view
/// itself never holds it, so two labels of one length share a bake and each still draws its own.
#[test]
fn a_view_places_the_legend_without_knowing_it() {
    use meowpuut_script::drawlist::{LEGEND_MARK, OP_TEXT};
    let view = "view keycap {\n  draw.legend(thisKey.x, thisKey.y, #FF0000)\n  draw.legend(thisKey.x + 1, thisKey.y, #00FF00)\n}\n";
    let mut l = phone(false);
    for says in ["é", "ß"] {
        l.keys[0].label = says.into();
        let mdl = build(view, &l);
        validate(&mdl, 1 << 20, u16::MAX).expect("valid");
        let texts = ops_of(&mdl, OP_TEXT);
        let of = |t: &str| texts.iter().filter(|p| p[20..].starts_with(t.as_bytes()) && p[18] as usize == t.len()).count();
        assert_eq!((of(says), of(LEGEND_MARK)), (2, 0), "{says}");
    }
}
