//! S0 (studio Core API): visual edit → source round trip, comments kept,
//! part ↔ source map, 配/改, diagnostics with repairs, layout checks.

use meowpuut_script::studio::bridge::{over_budget, CostLine};
use meowpuut_script::studio::catalog::{schema, Status};
use meowpuut_script::studio::layout_check::{check, BoxRole, KeyBox, Thresholds, ViewSize, STACK_WARNING};
use meowpuut_script::studio::replay::{playback, Playback, Replayer, Situation, ThemeNeeds};
use meowpuut_script::studio::{
    apply_edits, apply_patches, changed_ranges, diagnose, parse_canvas_nodes, parts, parts_at, scoped, source_map, Attr, CanvasNode, Edit, EditError, Half, KeySel, Origin, Scheme, Scope,
    Session, SpanKind,
};

const SRC: &str = "@meow 8.0 for keyboard.theme\n\
// recipe: tea leaves approximated with petal\n\
surface {\n  material: glass 53%   // keep it frosted\n  deckRadius: 27pt\n}\n\
\n\
palette light {\n  deck: #E2E3E8\n  bar: #F2EAEB ink #3A3334 / #7A7072\n  keys: #D6D0D0 util #CDC7CA space #D7D4D6 text #000000 accent #946D71 // roles\n}\n\
\n\
keycap {\n  style: shape squircle rim glass r 8.5pt\n}\n\
\n\
layout {\n  // hand-placed\n  key slot=1.2: fill #FFEEDD\n}\n";

fn edit_role(role: &str, color: &str) -> Edit {
    Edit::Role { scheme: Scheme::Both, role: role.into(), color: color.into() }
}

#[test]
fn source_is_valid() {
    assert!(Session::open(SRC).is_ok(), "{:?}", diagnose(SRC));
}

#[test]
fn role_edit_changes_only_that_value_and_keeps_comments() {
    let a = apply_edits(SRC, &[edit_role("util", "rgb(1, 2, 3)")]).expect("edit");
    assert_eq!(a.source, SRC.replace("util #CDC7CA", "util #010203"));
    for c in ["// recipe: tea leaves approximated with petal", "// keep it frosted", "// roles", "// hand-placed"] {
        assert!(a.source.contains(c), "{c}");
    }
}

#[test]
fn round_trip_restores_the_exact_bytes() {
    let edits = [
        edit_role("keys", "#112233"),
        edit_role("accent", "#445566"),
        Edit::Keycap { prop: "r".into(), value: "12pt".into() },
        Edit::Keycap { prop: "sheen".into(), value: "4%".into() },
        Edit::KeyProp { sel: KeySel::Half(Half::Left), prop: "fill".into(), value: "#000000".into() },
        Edit::KeyProp { sel: KeySel::Row(2), prop: "ink".into(), value: "#FFFFFF".into() },
    ];
    let a = apply_edits(SRC, &edits).expect("edit");
    assert_ne!(a.source, SRC);
    assert!(a.source.contains("key half=left: fill #000000"));
    assert!(a.source.contains("key row=2: ink #FFFFFF"));
    let back = apply_patches(&a.source, &a.inverse).expect("inverse");
    assert_eq!(back, SRC);
}

#[test]
fn narrowest_scope_rule() {
    let key = scoped(&Scope::Key(KeySel::Row(3)), &Attr::Fill("#ABCDEF".into()));
    assert!(matches!(key.as_slice(), [Edit::KeyProp { .. }]));
    let role = scoped(&Scope::Role("util".into()), &Attr::Fill("#ABCDEF".into()));
    assert!(matches!(role.as_slice(), [Edit::Role { .. }]));
}

#[test]
fn new_layout_block_takes_several_lines() {
    let bare = "@meow 8.0 for keyboard.theme\n\nkeycap {\n  style: shape squircle\n}\n";
    let a = apply_edits(
        bare,
        &[
            Edit::KeyProp { sel: KeySel::Half(Half::Right), prop: "ink".into(), value: "#00FF00".into() },
            Edit::KeyProp { sel: KeySel::Row(1), prop: "fill".into(), value: "#FF0000".into() },
        ],
    )
    .expect("edit");
    assert!(a.source.ends_with("layout {\n  key half=right: ink #00FF00\n  key row=1: fill #FF0000\n}\n"), "{}", a.source);
    assert_eq!(apply_patches(&a.source, &a.inverse).as_deref(), Some(bare));
}

#[test]
fn bad_values_are_refused_and_nothing_changes() {
    assert!(matches!(apply_edits(SRC, &[edit_role("util", "rgb(1, 2, 300)")]), Err(EditError::BadColor(_))));
    assert!(matches!(apply_edits(SRC, &[edit_role("util", "#12")]), Err(EditError::BadColor(_))));
    let at = SRC.find("27pt").map(|i| meowpuut_script::span::Span::new(i, i + 2)).expect("27");
    let nan = Edit::OpenParam { at, name: "radius".into(), lo: f64::NAN, hi: 40.0 };
    assert_eq!(apply_edits(SRC, &[nan]).unwrap_err(), EditError::NotFinite);
    let value_with_newline = Edit::Keycap { prop: "r".into(), value: "1pt\nlayout {".into() };
    assert!(apply_edits(SRC, &[value_with_newline]).is_err());
}

/// [`SRC`] with a top-level `place slot=` line, as the old Studio wrote it (no edit writes one any more).
fn with_old_place() -> String {
    SRC.replace("  key slot=1.2: fill #FFEEDD\n", "  key slot=1.2: fill #FFEEDD\n  place slot=1.2: 1% 1% 1u 1row\n")
}

#[test]
fn drop_place_removes_the_old_studios_place() {
    let b = apply_edits(&with_old_place(), &[Edit::DropPlace { row: 1, col: 2 }]).expect("drop");
    assert_eq!(b.source, SRC);
    assert_eq!(apply_edits(SRC, &[Edit::DropPlace { row: 9, col: 9 }]).unwrap_err(), EditError::NoSuchOverride);
}

#[test]
fn drop_place_never_leaves_a_mew_comment_at_a_line_start() {
    // After the rule `//@mew bar: …` is an ordinary comment (LAYOUT.md §14.5); alone on its line it would be a rule.
    let mew = "//@mew bar: float 70% x 10% y 5% h 80%";
    let place = "place slot=1.2: 1% 1% 1u 1row";
    let own_line = SRC.replace("  key slot=1.2: fill #FFEEDD\n", &format!("  key slot=1.2: fill #FFEEDD\n  {place} {mew}\n"));
    assert_eq!(apply_edits(&own_line, &[Edit::DropPlace { row: 1, col: 2 }]).expect("drop").source, SRC);
    let head_line = SRC.replace("layout {\n", &format!("layout {{ {place} {mew}\n"));
    assert_eq!(apply_edits(&head_line, &[Edit::DropPlace { row: 1, col: 2 }]).expect("drop").source, SRC.replace("layout {\n", "layout { \n"));
    // Any other comment stays.
    let noted = SRC.replace("  key slot=1.2: fill #FFEEDD\n", &format!("  key slot=1.2: fill #FFEEDD\n  {place} // old\n"));
    let kept = apply_edits(&noted, &[Edit::DropPlace { row: 1, col: 2 }]).expect("drop").source;
    assert!(kept.contains("\n   // old\n"), "{kept}");
}

#[test]
fn open_param_makes_a_slider() {
    let at = SRC.find("27pt").map(|i| i..i + 2).expect("27");
    let a = apply_edits(SRC, &[Edit::OpenParam { at: meowpuut_script::span::Span::new(at.start, at.end), name: "radius".into(), lo: 10.0, hi: 40.0 }]).expect("open");
    assert!(a.source.contains("params {\n  radius: num = 27 in 10..40\n}"), "{}", a.source);
    assert!(a.source.contains("deckRadius: ${radius}pt"));
    assert_eq!(apply_patches(&a.source, &a.inverse).as_deref(), Some(SRC));
}

#[test]
fn part_to_source_and_back() {
    let ps = parts(SRC);
    assert!(ps.iter().any(|p| p.id == "role:util"));
    assert!(ps.iter().any(|p| p.id == "key:1.2"));
    let util = source_map(SRC, "role:util", None, None);
    assert_eq!(util.len(), 1);
    assert_eq!(util[0].span.slice(SRC), "#CDC7CA");
    assert_eq!(util[0].line, 11);
    let at = util[0].span.start + 2;
    assert!(parts_at(SRC, at).contains(&"role:util".to_string()));
    let key = source_map(SRC, "key:1.2", Some("util"), None);
    assert!(key.iter().any(|s| s.kind == SpanKind::Own && s.key == "key"));
    assert!(key.iter().any(|s| s.kind == SpanKind::Shared));
}

#[test]
fn override_is_marked() {
    let src = with_old_place();
    let map = source_map(&src, "key:1.2", None, None);
    assert!(map.iter().any(|s| s.kind == SpanKind::Override && s.span.slice(&src).starts_with("place slot=1.2")));
}

#[test]
fn recipe_versus_edited_ignores_layout_of_text() {
    let reflowed = SRC.replace("keys: #D6D0D0 util #CDC7CA", "keys:   #D6D0D0   util   #CDC7CA").replace("// roles", "// my comment");
    assert!(changed_ranges(SRC, &reflowed).is_empty());
    let moved = apply_edits(SRC, &[edit_role("util", "#010203")]).expect("edit").source;
    let ch = changed_ranges(SRC, &moved);
    assert_eq!(ch.len(), 1);
    assert!(ch[0].slice(&moved).starts_with("keys:"));
    let map = source_map(&moved, "role:util", None, Some(SRC));
    assert_eq!(map[0].origin, Some(Origin::Edited));
    let deck = source_map(&moved, "deck", None, Some(SRC));
    assert!(deck.iter().all(|s| s.origin == Some(Origin::Recipe)));
}

#[test]
fn session_keeps_the_last_good_source_and_undoes() {
    let mut s = Session::open(SRC).expect("open");
    s.apply(&[edit_role("util", "#010203")]).expect("a");
    let after = s.source().to_string();
    let broken = s.set_source("@meow 8.0 for keyboard.theme\nsurfaceee {\n}\n");
    assert!(!broken.accepted);
    assert!(broken.diagnostics.iter().any(|d| d.error && !d.repair_prompt.is_empty()));
    assert_eq!(s.source(), after);
    assert!(s.undo());
    assert_eq!(s.source(), SRC);
    assert!(s.redo());
    assert_eq!(s.source(), after);
    assert_eq!(s.changed().len(), 1);
}

#[test]
fn diagnostics_carry_position_and_repair() {
    let bad = "@meow 8.0 for keyboard.theme\nsurface {\n  materal: glass 53%\n}\n";
    let d = diagnose(bad);
    let hit = d.iter().find(|f| f.line == 3).unwrap_or_else(|| panic!("no diagnostic on line 3: {d:?}"));
    assert!(hit.col >= 1);
    assert_eq!(hit.code, "E-KDL-001");
    assert_eq!(hit.did_you_mean.as_deref(), Some("material"));
    assert!(hit.repair_prompt.contains("line 3"));
}

fn key(part: &str, role: BoxRole, cx: f32, cy: f32, w: f32, h: f32, z: u16) -> KeyBox {
    KeyBox { part: part.into(), role, cx, cy, w, h, angle: 0.0, hit: Vec::new(), z }
}

#[test]
fn layout_overlap_size_and_stack() {
    let t = Thresholds::default();
    let view = ViewSize { w: 390.0, h: 260.0 };
    let ok = [key("key:1.1", BoxRole::Character, 40.0, 40.0, 36.0, 44.0, 0), key("key:1.2", BoxRole::Character, 80.0, 40.0, 36.0, 44.0, 0)];
    assert!(check(&ok, view, &t).is_empty());
    let overlap = [key("key:1.1", BoxRole::Character, 40.0, 40.0, 36.0, 44.0, 0), key("key:1.2", BoxRole::Character, 60.0, 40.0, 36.0, 44.0, 0)];
    assert_eq!(check(&overlap, view, &t)[0].code, "E-LAY-002");
    let stacked = [key("key:1.1", BoxRole::Character, 40.0, 40.0, 36.0, 44.0, 0), key("key:1.2", BoxRole::Character, 60.0, 40.0, 36.0, 44.0, 1)];
    assert_eq!(check(&stacked, view, &t)[0].code, STACK_WARNING);
    let small = [key("key:1.1", BoxRole::Character, 40.0, 40.0, 20.0, 30.0, 0)];
    assert_eq!(check(&small, view, &t)[0].code, "E-LAY-004");
    let space = [key("key:4.1", BoxRole::Space, 195.0, 200.0, 80.0, 44.0, 0)];
    assert!(check(&space, view, &t).iter().any(|i| i.code == "E-LAY-004" && i.measured == 80.0));
    let edge = [key("key:1.1", BoxRole::Character, 10.0, 40.0, 36.0, 44.0, 0)];
    assert_eq!(check(&edge, view, &t)[0].code, "E-LAY-003");
    let nan = [key("key:1.1", BoxRole::Character, f32::NAN, 40.0, 36.0, 44.0, 0)];
    assert_eq!(check(&nan, view, &t)[0].code, "E-LAY-008");
}

#[test]
fn rotated_key_is_measured_in_its_own_frame() {
    let t = Thresholds::default();
    let mut k = key("key:1.1", BoxRole::Character, 100.0, 100.0, 30.0, 40.0, 0);
    k.angle = 0.5;
    assert!(check(&[k], ViewSize { w: 390.0, h: 260.0 }, &t).is_empty());
}

#[test]
fn catalog_status_comes_from_the_tables() {
    let caps = schema();
    let status = |id: &str| caps.iter().find(|c| c.id == id).map(|c| c.status);
    assert_eq!(status("keycap.style"), Some(Status::Today));
    assert_eq!(status("effects.sound"), Some(Status::Host));
    assert_eq!(status("layout.place"), Some(Status::Host));
    assert_eq!(status("motion.timeline"), Some(Status::P1("C8")));
    assert_eq!(status("shade.refraction"), Some(Status::P2));
}

#[test]
fn replay_matrix() {
    let needs = ThemeNeeds { mdl1: 3, thm_format: 1 };
    let new = Replayer { mdl1: 4, thm_format: 1 };
    let old = Replayer { mdl1: 2, thm_format: 1 };
    let pre_thm = Replayer { mdl1: 2, thm_format: 0 };
    assert_eq!(playback(needs, new, Situation::NORMAL), Playback::Full);
    assert_eq!(playback(needs, old, Situation::NORMAL), Playback::StaticSnapshot);
    assert_eq!(playback(needs, pre_thm, Situation::NORMAL), Playback::BuiltinDefault);
    assert_eq!(playback(needs, new, Situation { secure_field: true, ..Situation::NORMAL }), Playback::BuiltinDefault);
    assert_eq!(playback(needs, new, Situation { layout_invalid: true, ..Situation::NORMAL }), Playback::KeepStyleOnGrid);
    assert_eq!(playback(needs, new, Situation { full_access: false, ..Situation::NORMAL }), Playback::FullSystemSound);
}

#[test]
fn over_budget_is_reported_worst_first() {
    let l = |what: &str, used, limit| CostLine { what: what.into(), part: None, used, limit, corner: None };
    let lines = [l("a", 10, 20), l("fireflies night", 80, 64), l("paths", 5000, 4096)];
    let over = over_budget(&lines);
    assert_eq!(over.iter().map(|c| c.what.as_str()).collect::<Vec<_>>(), ["fireflies night", "paths"]);
}

#[test]
fn keycap_template_is_a_part() {
    let with_view = format!("{SRC}\nview keycap {{\n  draw.rect(0, 0, 4, 4, #FFFFFF)\n}}\n");
    let ps = parts(&with_view);
    assert!(ps.iter().any(|p| p.id == "keycap_template"), "{:?}", ps.iter().map(|p| &p.id).collect::<Vec<_>>());
    let map = source_map(&with_view, "keycap_template", None, None);
    assert_eq!(map.len(), 1);
    assert!(map[0].span.slice(&with_view).starts_with("view keycap"));
    assert!(!parts(SRC).iter().any(|p| p.id == "keycap_template"));
}

#[test]
fn a_theme_may_have_thirty_two_params_and_not_thirty_three() {
    let build = |n: usize| {
        let mut src = String::from("@meow 8.0 for keyboard.theme\n\nparams {\n");
        for i in 0..n {
            src.push_str(&format!("  p{i}: num = 1 in 0..2\n"));
        }
        src.push_str("}\n\nsurface {\n  deckRadius: 27pt\n}\n");
        src
    };
    let open = |src: &str| {
        let at = src.find("27pt").expect("27pt");
        apply_edits(src, &[Edit::OpenParam { at: meowpuut_script::span::Span::new(at, at + 2), name: "radius".into(), lo: 10.0, hi: 40.0 }])
    };
    assert!(open(&build(31)).is_ok(), "the 32nd param opens");
    assert_eq!(open(&build(32)).unwrap_err(), EditError::ParamLimit(32));
}

#[test]
fn role_edits_update_pill_and_pill_text_preserving_rim_and_schemes() {
    let base = "@meow 8.0 for keyboard.theme\n\
surface {\n  material: glass 53%\n}\n\n\
palette light {\n  deck: #E2E3E8\n  bar: #F2EAEB ink #3A3334\n  pill: #8C6D70 -> #846165 text #FFFFFF rim #FFFFFF\n  keys: #D6D0D0 util #CDC7CA accent #946D71\n}\n\n\
palette dark {\n  deck: #383737\n  bar: #3A302C ink #F5EFE9\n  pill: #86706F -> #7C6463 text #FFFFFF rim #FFFFFF2E\n  keys: #342F32 util #322B2D accent #8C716F\n}\n";

    // Update pill and pillText on Light only, preserving rim.
    let light_edit = apply_edits(
        base,
        &[
            Edit::Role { scheme: Scheme::Light, role: "pill".into(), color: "#112233".into() },
            Edit::Role { scheme: Scheme::Light, role: "pillText".into(), color: "#AABBCC".into() },
        ],
    )
    .expect("light pill edit");
    assert!(light_edit.source.contains("pill: #112233 -> #112233 text #AABBCC rim #FFFFFF"), "{}", light_edit.source);
    assert!(light_edit.source.contains("pill: #86706F -> #7C6463 text #FFFFFF rim #FFFFFF2E"), "dark untouched");
    assert_eq!(apply_patches(&light_edit.source, &light_edit.inverse).as_deref(), Some(base));

    // Update pill on Both schemes.
    let both_edit = apply_edits(
        base,
        &[Edit::Role { scheme: Scheme::Both, role: "pill".into(), color: "#445566".into() }],
    )
    .expect("both pill edit");
    assert!(both_edit.source.contains("pill: #445566 -> #445566 text #FFFFFF rim #FFFFFF"));
    assert!(both_edit.source.contains("pill: #445566 -> #445566 text #FFFFFF rim #FFFFFF2E"));
    assert_eq!(apply_patches(&both_edit.source, &both_edit.inverse).as_deref(), Some(base));

    // Insert missing `pill:` line cleanly when both pill and pillText are edited on a source without `pill:`.
    let no_pill = apply_edits(
        SRC,
        &[
            Edit::Role { scheme: Scheme::Light, role: "pill".into(), color: "#123456".into() },
            Edit::Role { scheme: Scheme::Light, role: "pillText".into(), color: "#FEDCBA".into() },
        ],
    )
    .expect("insert missing pill");
    assert!(no_pill.source.contains("pill: #123456 -> #123456 text #FEDCBA"), "{}", no_pill.source);
    assert_eq!(apply_patches(&no_pill.source, &no_pill.inverse).as_deref(), Some(SRC));
}

#[test]
fn parse_canvas_nodes_and_set_param_and_move_view_node_round_trip() {
    let script = "@meow 8.0 for keyboard.theme\n\n\
params {\n  glow: num = 0.5 in 0.1..1.0\n}\n\n\
palette light {\n  deck: #E2E3E8\n  bar: #F2EAEB ink #3A3334\n  pill: #8C6D70 -> #846165 text #FFFFFF\n  keys: #D6D0D0 util #CDC7CA accent #946D71\n}\n\n\
layout {\n  place slot=0.0: 5% 0row 1u 1row\n}\n\n\
view backdrop {\n  draw.circle(box.w * 0.5, box.h * 0.25, 20, alpha(#FFFFFF, 0.4))\n}\n\n\
view overlay {\n  draw.rrect(39, 52, 30, 12, 4, #AABBCC)\n}\n";

    let nodes = parse_canvas_nodes(script);
    assert_eq!(nodes.len(), 3, "{nodes:?}");
    let CanvasNode::Place { slot, row, col, .. } = &nodes[0] else { panic!("expected place") };
    assert_eq!((slot.as_str(), *row, *col), ("0.0", 0, 0));

    let CanvasNode::ViewShape { layer: l1, shape: s1, nx: nx1, ny: ny1, size: sz1, span_start: ss1, span_end: se1, .. } = &nodes[1] else { panic!("expected view_shape") };
    assert_eq!((l1.as_str(), s1.as_str()), ("backdrop", "circle"));
    assert!((*nx1 - 0.5).abs() < 1e-3 && (*ny1 - 0.25).abs() < 1e-3 && (*sz1 - 20.0).abs() < 1e-3);

    let CanvasNode::ViewShape { layer: l2, shape: s2, nx: nx2, ny: ny2, span_start: ss2, span_end: se2, .. } = &nodes[2] else { panic!("expected view_shape") };
    assert_eq!((l2.as_str(), s2.as_str()), ("overlay", "rrect"));
    assert!((*nx2 - 0.1).abs() < 1e-3 && (*ny2 - 0.2).abs() < 1e-3);

    let edited = apply_edits(
        script,
        &[
            Edit::SetParam { name: "glow".into(), value: "0.85".into() },
            Edit::MoveViewNode { span_start: *ss1, span_end: *se1, nx: 0.75, ny: 0.6, scale: Some(1.5) },
            Edit::MoveViewNode { span_start: *ss2, span_end: *se2, nx: 0.2, ny: 0.5, scale: None },
        ],
    )
    .expect("edits apply");

    assert!(edited.source.contains("glow: num = 0.85 in 0.1..1.0"), "{}", edited.source);
    assert!(edited.source.contains("draw.circle(box.w * 0.75, box.h * 0.6, 30,"), "{}", edited.source);
    assert!(edited.source.contains("draw.rrect(78, 130, 30, 12,"), "{}", edited.source);
    assert_eq!(apply_patches(&edited.source, &edited.inverse).as_deref(), Some(script));

    // Invalid param type is rejected cleanly.
    assert!(matches!(
        apply_edits(script, &[Edit::SetParam { name: "glow".into(), value: "\"bad\"".into() }]),
        Err(EditError::BreaksProgram(_))
    ));
}
