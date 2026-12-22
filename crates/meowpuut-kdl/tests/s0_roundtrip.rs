//! S0 acceptance: visual edit → source → recompile gives the same THM bytes
//! as writing the change by hand, and undoing it gives back the original
//! source and THM byte for byte, comments kept.

use meowpuut_kdl::builtins::BUILTINS;
use meowpuut_kdl::studio::{compile_draft, templates, KdlStudio};
use meowpuut_script::studio::{apply_edits, apply_patches, Edit, Scheme, Session};
use meowpuut_script::ParamOverrides;

/// A built-in with the kind of comments an AI recipe carries.
fn commented(id: &str) -> String {
    let base = BUILTINS.iter().find(|b| b.id == id).expect("builtin").source;
    let mut out = String::new();
    for (n, line) in base.lines().enumerate() {
        if n == 1 {
            out.push_str("// recipe note: tea leaves approximated with petal\n");
        }
        out.push_str(line);
        if line.trim_start().starts_with("keys:") {
            out.push_str("   // roles of the light keys");
        }
        out.push('\n');
    }
    out
}

/// `src` with `rule` in the letters page's own block, as the apps' Studios write a moved key (LAYOUT.md §14.2); a
/// second `layout {}` block adds to the first.
fn on_letters(src: &str, rule: &str) -> String {
    format!("{src}\nlayout {{\n  for page 0 {{ {rule} }}\n}}\n")
}

fn thm(src: &str) -> Vec<u8> {
    compile_draft(src, &ParamOverrides::default()).unwrap_or_else(|e| panic!("compile: {e:?}")).bytes
}

#[test]
fn edit_matches_hand_edit_and_undo_restores_everything() {
    for id in ["current", "classic", "pixel", "centenary", "glyph"] {
        let src = commented(id);
        let original = thm(&src);
        assert_eq!(original, thm(&src), "{id}: compile is not deterministic");

        let edits = [
            Edit::Role { scheme: Scheme::Light, role: "util".into(), color: "rgb(18, 52, 86)".into() },
            Edit::Keycap { prop: "r".into(), value: "11pt".into() },
        ];
        let a = apply_edits(&src, &edits).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        assert!(a.source.contains("// recipe note: tea leaves approximated with petal"), "{id}");
        assert!(a.source.contains("// roles of the light keys"), "{id}");

        // The same change typed by hand: the studio must write exactly that.
        let hand = hand_edit(&src);
        assert_eq!(a.source, hand, "{id}: structured edit differs from the hand edit");
        let edited = thm(&a.source);
        assert_eq!(edited, thm(&hand), "{id}");
        assert_ne!(edited, original, "{id}: the edit changed nothing in the THM");

        let back = apply_patches(&a.source, &a.inverse).expect("inverse");
        assert_eq!(back, src, "{id}: source differs after undo");
        assert_eq!(thm(&back), original, "{id}: THM bytes differ after undo");
    }
}

/// `util` of `palette light` → `#123456`, `keycap style` `r` → `11pt`.
fn hand_edit(src: &str) -> String {
    let mut out = String::new();
    let mut block = "";
    for line in src.lines() {
        let t = line.trim_start();
        if t.starts_with("palette light") {
            block = "pl";
        } else if t.starts_with("keycap") && t.ends_with('{') {
            block = "kc";
        } else if t.starts_with('}') {
            block = "";
        }
        let mut l = line.to_string();
        if block == "pl" && t.starts_with("keys:") {
            l = replace_after(&l, " util ", "#123456");
        }
        if block == "kc" && t.starts_with("style:") {
            l = replace_after(&l, " r ", "11pt");
        }
        out.push_str(&l);
        out.push('\n');
    }
    out
}

fn replace_after(line: &str, key: &str, value: &str) -> String {
    let at = line.find(key).expect("key") + key.len();
    let end = line[at..].find(' ').map_or(line.len(), |n| at + n);
    format!("{}{}{}", &line[..at], value, &line[end..])
}

#[test]
fn session_edit_compiles_and_undo_is_byte_exact() {
    let src = commented("current");
    let original = thm(&src);
    let mut s = Session::open(&src).expect("open");
    s.apply(&[Edit::Role { scheme: Scheme::Both, role: "accent".into(), color: "#223344".into() }]).expect("apply");
    assert_ne!(thm(s.source()), original);
    assert!(s.undo());
    assert_eq!(s.source(), src);
    assert_eq!(thm(s.source()), original);
}

#[test]
fn templates_are_the_builtin_sources() {
    let t = templates();
    assert_eq!(t.len(), 5);
    for t in &t {
        assert!(Session::open(t.source).is_ok(), "{}: {:?}", t.id, Session::open(t.source).err());
    }
}

#[test]
fn pick_returns_the_stack_top_first_and_stacking_is_a_warning() {
    use meowpuut_kdl::layout::Idiom;
    use meowpuut_kdl::studio::{arrange_page, letters_page, pick_page};
    use meowpuut_script::studio::layout_check::Level;
    let src = commented("current");
    let page = letters_page(393.0, Idiom::Phone);
    let plain = arrange_page(&src, &ParamOverrides::default(), &page).expect("plain");
    let k = &plain.keys[11];
    let hits = pick_page(&src, &ParamOverrides::default(), &page, k.cx, k.cy).expect("pick");
    assert_eq!(hits[0].part_id, "key:1.1");
    assert_eq!(hits[0].role.as_deref(), Some("keys"));
    assert!(hits.iter().any(|h| h.part_id == "deck"), "{hits:?}");
    // The shift key's role is a function key; the bottom-right key is the return key.
    let ret = &plain.keys[plain.keys.len() - 1];
    let hits = pick_page(&src, &ParamOverrides::default(), &page, ret.cx, ret.cy).expect("pick");
    assert_eq!(hits[0].role.as_deref(), Some("accent"));

    // A key dragged on top of its neighbour at a higher z: both are under the point, the raised one first, and the
    // engine's stacking finding is a warning, not an error.
    let n = &plain.keys[1];
    // `place` is in the key area's own coordinates (its origin is below the candidate bar): measure the offset
    // with a first placement, then put the key over its neighbour.
    let at = |x: f32, y: f32| on_letters(&src, &format!("place slot=0.0: {x}pt {y}pt {}pt {}pt z 5", n.w, n.h));
    let probe = at(0.0, 0.0);
    let origin = arrange_page(&probe, &ParamOverrides::default(), &page).expect("probe").keys[0].clone();
    let (ox, oy) = (origin.cx - n.w / 2.0, origin.cy - n.h / 2.0);
    let a = at(n.cx - n.w / 2.0 + 6.0 - ox, n.cy - n.h / 2.0 - oy);
    let moved = arrange_page(&a, &ParamOverrides::default(), &page).expect("moved");
    let stacked: Vec<_> = moved.issues.iter().filter(|i| i.code == "W-LAY-016").collect();
    assert!(!stacked.is_empty(), "the stacked key produced no W-LAY-016: {:?}", moved.issues);
    assert!(stacked.iter().all(|i| i.level == Level::Warning), "{stacked:?}");
    let hits = pick_page(&a, &ParamOverrides::default(), &page, n.cx + 4.0, n.cy).expect("pick");
    assert_eq!(hits[0].part_id, "key:0.0");
    assert_eq!(hits[1].part_id, "key:0.1");
}

#[test]
fn arranger_and_a_page_place_reach_the_thm() {
    use meowpuut_kdl::layout::Idiom;
    use meowpuut_kdl::studio::{arrange_page, letters_page};
    let src = commented("current");
    let page = letters_page(393.0, Idiom::Phone);
    let plain = arrange_page(&src, &ParamOverrides::default(), &page).expect("plain");
    assert_eq!(plain.keys.len(), page.slots.len());
    assert!(plain.issues.is_empty(), "{:?}", plain.issues);

    let placed = on_letters(&src, "place slot=0.0: 10% 0row 1u 1row rot 20 z 3");
    assert_ne!(thm(&placed), thm(&src), "the place is not in the THM");
    let moved = arrange_page(&placed, &ParamOverrides::default(), &page).expect("moved");
    let (before, after) = (&plain.keys[0], &moved.keys[0]);
    assert_eq!(after.part, "key:0.0");
    assert!((after.angle - before.angle).abs() > 0.1, "the key did not turn");
    assert_eq!(after.z, 3);
    // The same line at the layout's top level is the old Studio's: it moves nothing (LAYOUT.md §14.2).
    let unscoped = arrange_page(&format!("{src}\nlayout {{\n  place slot=0.0: 10% 0row 1u 1row rot 20 z 3\n}}\n"), &ParamOverrides::default(), &page).expect("unscoped");
    assert_eq!(unscoped.keys.iter().map(|k| (k.cx, k.cy, k.angle)).collect::<Vec<_>>(), plain.keys.iter().map(|k| (k.cx, k.cy, k.angle)).collect::<Vec<_>>());
}

#[test]
fn cost_feel_hint_preview_matrix_answer_for_a_real_draft() {
    use meowpuut_kdl::layout::Idiom;
    use meowpuut_kdl::studio::{cost_lines, feel_of, hint_of, letters_page, matrix_issues, preview_rgba};
    use meowpuut_script::studio::bridge::{signals_at, TypeStep};
    let src = commented("current");
    let lines = cost_lines(&src, &ParamOverrides::default()).expect("cost");
    assert!(cost_lines("@meow 8.0 for keyboard.theme\nsurfaceee {\n}\n", &ParamOverrides::default()).is_err(), "a draft that does not compile has no cost");
    assert!(lines.iter().any(|l| l.what == "THM bytes" && !l.over()));
    assert!(lines.iter().any(|l| l.what.starts_with("draw ops") && l.used > 0 && !l.over()), "{lines:?}");
    assert!(meowpuut_script::studio::bridge::over_budget(&lines).is_empty());

    let bytes = thm(&src);
    assert_eq!(feel_of(&bytes).expect("feel").cues.len(), 0);
    let hint = hint_of(&bytes).expect("hint");
    assert_eq!(hint.env_axes, 0);

    let page = letters_page(393.0, Idiom::Phone);
    let issues = matrix_issues(&src, &page).expect("matrix");
    assert!(issues.iter().all(|i| i.code != "E-LAY-007" && i.code != "E-LAY-009"), "{issues:?}");

    let rest = signals_at(&[], 0);
    let typed = signals_at(&[TypeStep { t_ms: 100, role: 0, down: true }, TypeStep { t_ms: 300, role: 3, down: true }], 400);
    let (w, h, rgba) = preview_rgba(&src, false, &rest, 1.0).expect("raster");
    assert_eq!(rgba.len(), (w * h * 4) as usize);
    assert!(rgba.iter().any(|&b| b != 0));
    assert_eq!(typed.tap_count, 2);
    assert_eq!(typed.combo, 2);
    assert!(typed.return_age_ms == 100.0 && typed.space_age_ms < 0.0);
    assert_eq!(rest.idle_age_ms, 10_000.0);
}

#[test]
fn pick_uses_the_view_it_is_given_and_its_ids_are_catalogue_parts() {
    use meowpuut_kdl::layout::Idiom;
    use meowpuut_kdl::studio::{arrange_page, letters_page};
    use meowpuut_script::studio::bridge::StudioHost;
    use meowpuut_script::studio::{parts, source_map};
    let src = commented("current");
    let host = KdlStudio::default();
    for view_w in [360.0f32, 393.0, 411.0, 820.0] {
        let page = {
            let mut p = letters_page(393.0, Idiom::Phone);
            p.view_w = view_w;
            p
        };
        let k = arrange_page(&src, &ParamOverrides::default(), &page).expect("arrange").keys.remove(11);
        let hits = host.pick(&src, (view_w, 260.0), k.cx, k.cy).expect("pick");
        assert_eq!(hits[0].part_id, "key:1.1", "view {view_w}");
        // Every id a pick can return is a part the catalogue lists.
        let ids: Vec<String> = parts(&src).into_iter().map(|p| p.id).collect();
        for h in &hits {
            assert!(h.part_id.starts_with("key:") || ids.contains(&h.part_id), "{} is not in parts()", h.part_id);
        }
    }
    // ... and the source answers for each of them. The surface `cats:` line is taken out first, so the cat's
    // source can only come from the layout `cat` verb.
    let bare = src.replace("cats: perched sculpted", "");
    let with = format!("{bare}\nlayout {{\n  chevron: end\n  cat 米米莫: place 10 10 20\n  idle mark: hex 30\n  bar: line 46\n  cells: single\n  gap: 4\n  pad: 9\n}}\n");
    for (id, verb) in [("chevron", "chevron"), ("cats", "cat"), ("idle", "idle"), ("bar", "bar")] {
        let map = source_map(&with, id, None, None);
        assert!(map.iter().any(|m| m.span.slice(&with).starts_with(verb)), "{id} has no `{verb}` line: {map:?}");
    }
    let cands: Vec<String> = source_map(&with, "candidates", None, None).iter().map(|m| m.span.slice(&with).to_string()).collect();
    assert!(cands.iter().any(|l| l.starts_with("gap")) && cands.iter().any(|l| l.starts_with("pad")) && cands.iter().any(|l| l.starts_with("cells")));
    assert!(!cands.iter().any(|l| l.starts_with("bar")), "the bar's shape line belongs to `bar`: {cands:?}");
    let gap_at = with.find("gap: 4").expect("gap") as u32;
    assert!(meowpuut_script::studio::parts_at(&with, gap_at + 1).contains(&"candidates".to_string()));
    let bar_at = with.rfind("bar: line").expect("bar") as u32;
    assert!(meowpuut_script::studio::parts_at(&with, bar_at + 1).contains(&"bar".to_string()));
    // A draft written with these lines still arranges (the new parts' lines are real layout rules).
    assert!(arrange_page(&with, &ParamOverrides::default(), &letters_page(393.0, Idiom::Phone)).is_ok());
}

#[test]
fn builtin_templates_have_no_layout_errors_on_a_phone() {
    use meowpuut_kdl::layout::Idiom;
    use meowpuut_kdl::studio::{arrange_page, letters_page, matrix_issues};
    use meowpuut_script::studio::layout_check::Level;
    let mut bad = Vec::new();
    for t in templates() {
        for w in [375.0, 393.0, 430.0] {
            let page = letters_page(w, Idiom::Phone);
            let arranged = arrange_page(t.source, &ParamOverrides::default(), &page).expect(t.id);
            for i in arranged.issues.iter().filter(|i| i.level == Level::Error) {
                bad.push(format!("{} {w} arrange {} {:?} {}", t.id, i.code, i.parts, i.detail));
            }
            for i in matrix_issues(t.source, &page).expect(t.id).iter().filter(|i| i.level == Level::Error) {
                bad.push(format!("{} {w} matrix {} {:?} {}", t.id, i.code, i.parts, i.detail));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
