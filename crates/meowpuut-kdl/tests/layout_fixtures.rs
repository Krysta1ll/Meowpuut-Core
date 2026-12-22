//! Plan C3 acceptance: the apps' own geometry, extracted as fixtures (C3f, `tests/fixtures/layout/<platform>/*.json`),
//! against Core's layout solve read back from `MLY1` bytes, to `tolerance_pt` (0.01 pt); and the T-14 check that
//! `MLY1`'s §4 hit test lands on the key the app's `KeyGrid.keyAt` / `KeyGridLayout.key(at:)` lands on at every
//! 0.5 pt point of the keys area.
//!
//! Fields read (view coordinates, the keyboard view's top-left origin, as `MLY1` writes them):
//! - `input`: `platform`, `idiom` (`phone` `landscape` `wide` `pad` `float`), `view_w`, `view_h`, `page_id`,
//!   `safe_area` `[l, t, r, b]`, `cats`, `rim`, `edge_seating`, `rows`, `base_rows`, `reference_columns`,
//!   `slots[]` `{row, col, role, class, flags, units, align}` (the `MLI1` slot fields).
//! - `expect`: `keys[]` `{id, rect, hit}`, `row_centers`, `chevron` (optional), `glass` (optional).
//! - `tolerance_pt`.
//!
//! `MEOWPUUT_LAYOUT_FIXTURES` points the run at another fixtures root instead (a regenerated set).

use std::path::{Path, PathBuf};

use meowpuut_kdl::layout::mlc::{CellIn, CellKind, CellRequest, Cells, CELL_JAPANESE};
use meowpuut_kdl::layout::mli::{DeckPlan, FLAG_MIMIMO, FLAG_MOMO};
use meowpuut_kdl::layout::{hit, mly, resolve, CatSeating, Idiom, LayoutInput, LayoutTheme, RowAlign, Slot, SlotClass, SlotRole};
use serde_json::Value;

fn roots() -> Vec<PathBuf> {
    let mut out = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/layout")];
    if let Some(extra) = std::env::var_os("MEOWPUUT_LAYOUT_FIXTURES") {
        out = vec![PathBuf::from(extra)];
    }
    out
}

fn cases() -> Vec<(PathBuf, Value)> {
    let mut out = Vec::new();
    for root in roots() {
        let mut files: Vec<PathBuf> = ["android", "ios"]
            .iter()
            .flat_map(|d| std::fs::read_dir(root.join(d)).into_iter().flatten().flatten().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        files.sort();
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            let v: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            out.push((f, v));
        }
    }
    out
}

fn f(v: &Value) -> f32 {
    v.as_f64().unwrap_or_else(|| panic!("number expected, got {v}")) as f32
}

fn rect(v: &Value) -> [f32; 4] {
    let a = v.as_array().expect("[x, y, w, h]");
    [f(&a[0]), f(&a[1]), f(&a[2]), f(&a[3])]
}

fn input_of(v: &Value) -> (LayoutInput, LayoutTheme) {
    let i = &v["input"];
    let idiom = match i["idiom"].as_str().expect("idiom") {
        "phone" => Idiom::Phone,
        "landscape" => Idiom::Landscape,
        "wide" | "widePhone" => Idiom::WidePhone,
        "pad" => Idiom::Pad,
        "float" => Idiom::Float,
        other => panic!("idiom {other}"),
    };
    let safe = i["safe_area"].as_array().map(|a| a.iter().map(f).collect::<Vec<_>>()).unwrap_or_else(|| vec![0.0; 4]);
    let cats = i["cats"].as_bool().expect("cats");
    let slots = i["slots"]
        .as_array()
        .expect("slots")
        .iter()
        .map(|s| {
            let u = |k: &str| s[k].as_u64().unwrap_or_else(|| panic!("slot {k}")) as u8;
            Slot {
                row: u("row"),
                col: u("col"),
                role: [SlotRole::Character, SlotRole::Utility, SlotRole::Accent, SlotRole::Space][usize::from(u("role"))],
                class: [
                    SlotClass::Plain,
                    SlotClass::Space,
                    SlotClass::Return,
                    SlotClass::Delete,
                    SlotClass::Shift,
                    SlotClass::Lang,
                    SlotClass::Page,
                    SlotClass::Emoji,
                    SlotClass::Punct,
                ][usize::from(u("class"))],
                required: u("flags") & 1 != 0,
                enabled: u("flags") & 2 != 0,
                has_menu: u("flags") & 4 != 0,
                align: [RowAlign::Auto, RowAlign::Centered, RowAlign::Justified, RowAlign::SplitEdges][usize::from(u("align"))],
                units: f(&s["units"]),
            }
        })
        .collect();
    let input = LayoutInput {
        host: None,
        view_w: f(&i["view_w"]),
        avail_h: f(&i["view_h"]),
        scale: 3.0,
        text_scale: 1.0,
        height_pref: 1.0,
        safe_left: safe[0],
        safe_right: safe[2],
        safe_bottom: safe[3],
        page_id: i["page_id"].as_u64().expect("page_id") as u16,
        idiom,
        deck_plan: DeckPlan::Default,
        rows: i["rows"].as_u64().expect("rows") as u8,
        base_rows: i["base_rows"].as_u64().expect("base_rows") as u8,
        reference_columns: i["reference_columns"].as_u64().expect("reference_columns") as u8,
        flags: if cats { FLAG_MIMIMO | FLAG_MOMO } else { 0 },
        slots,
    };
    let edge = i["edge_seating"].as_bool().unwrap_or(false);
    let theme = LayoutTheme {
        seating: Some(if edge { CatSeating::Edges } else { CatSeating::Perched }),
        rim: i["rim"].as_f64().unwrap_or(0.0) as f32,
        ..LayoutTheme::default()
    };
    (input, theme)
}

struct Worst {
    err: f32,
    what: String,
}

fn compare(worst: &mut Worst, fails: &mut Vec<String>, tol: f32, what: impl Fn() -> String, got: &[f32], want: &[f32]) {
    assert_eq!(got.len(), want.len(), "{}", what());
    for (g, w) in got.iter().zip(want) {
        let e = (g - w).abs();
        if e > worst.err {
            worst.err = e;
            worst.what = what();
        }
        if e > tol && fails.len() < 40 {
            fails.push(format!("{}: core {got:?} app {want:?}", what()));
        }
    }
}

/// The apps' `keyAt`: rows by their shared hit seams (the last row takes what is below it), then the key whose hit
/// frame holds x, or the nearer end key past either end of the row.
/// `expect` holds each hit frame's edges `[left, top, right, bottom]` as the app computed them (`f64`: `x + w`),
/// rounded to the `f32` the contract is written in.
fn app_key_at(expect: &[[f32; 4]], rows: &[usize], x: f32, y: f32) -> Option<usize> {
    let last_row = *rows.iter().max()?;
    for r in 0..=last_row {
        let in_row: Vec<usize> = (0..expect.len()).filter(|&i| rows[i] == r).collect();
        let Some(&first) = in_row.first() else { continue };
        let [_, top, _, bottom] = expect[first];
        if y < top || (y >= bottom && r != last_row) {
            continue;
        }
        if let Some(&i) = in_row.iter().find(|&&i| x >= expect[i][0] && x < expect[i][2]) {
            return Some(i);
        }
        return Some(if x < expect[first][0] { first } else { *in_row.last().expect("row has keys") });
    }
    None
}

fn edges(v: &Value) -> [f32; 4] {
    let a = v.as_array().expect("[x, y, w, h]");
    let n = |i: usize| a[i].as_f64().expect("number");
    [n(0) as f32, n(1) as f32, (n(0) + n(2)) as f32, (n(1) + n(3)) as f32]
}

/// Where the app's seated cats move the candidate row and the expand key, the fixture gives null there and keeps the
/// values without seating under `before_cat_seating`; Core does not seat cats yet, so those are the ones it must match.
fn unseated<'a>(expect: &'a Value, field: &str) -> &'a Value {
    if expect[field].is_null() && expect["cat_seating_pending"].as_bool() == Some(true) { &expect["before_cat_seating"][field] } else { &expect[field] }
}

/// The apps' text measure for the fixture's candidates: `candidate_measure` says "cjk 20 pt, latin 11 pt per scalar".
fn measure(text: &str) -> f32 {
    text.chars().map(|c| if c.is_ascii() { 11.0 } else { 20.0 }).sum()
}

/// Core's `MLC1` for the fixture's candidate strip (in the order the app laid them out), against the app's cells.
/// Both are put in view points: the fixture's cells start at its `bar`'s corner, Core's at `MLY1.bar`'s.
fn compare_cells(name: &str, v: &Value, layout: &meowpuut_kdl::layout::Layout, theme: &LayoutTheme, tol: f32, worst: &mut Worst, fails: &mut Vec<String>) -> usize {
    let expect = &v["expect"];
    let Some(want) = unseated(expect, "candidate_cells").as_array() else { return 0 };
    let texts: Vec<&str> = v["input"]["candidate_texts"].as_array().expect("candidate_texts").iter().map(|t| t.as_str().expect("text")).collect();
    let japanese: Vec<usize> = v["input"]["candidate_japanese"].as_array().map_or_else(Vec::new, |a| a.iter().map(|i| i.as_u64().expect("index") as usize).collect());
    let font = f(&expect["font_size"]);
    let request = CellRequest {
        surface: 0,
        text_scale: 0.0,
        cells: want
            .iter()
            .map(|c| {
                let i = c["index"].as_u64().expect("index") as usize;
                CellIn { kind: CellKind::Cand, flags: if japanese.contains(&i) { CELL_JAPANESE } else { 0 }, natural_em: measure(texts[i]) / font }
            })
            .collect(),
    };
    let mut cache = meowpuut_kdl::layout::LayoutCache::default();
    let solved = cache.resolve(&{
        let (input, _) = input_of(v);
        input.encode()
    }, theme).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let cells = cache.cells(solved.layout_id, &request.encode(), theme).unwrap_or_else(|e| panic!("{name}: cells {e:?}"));
    // The wire form is what the app reads.
    let cells = Cells::decode(&cells.encode(), [layout.bar[0], layout.bar[1]]).unwrap_or_else(|e| panic!("{name}: MLC1 decode {e:?}"));
    let origin = rect(&expect["bar"]);
    for (i, c) in want.iter().enumerate() {
        let w = rect(&c["rect"]);
        let core = &cells.cells[i];
        let got = [layout.bar[0] + core.cx - core.w / 2.0, layout.bar[1] + core.cy - core.h / 2.0, core.w, core.h];
        let want_view = [origin[0] + w[0], origin[1] + w[1], w[2], w[3]];
        compare(worst, fails, tol, || format!("{name} candidate cell {i}"), &got, &want_view);
    }
    want.len()
}

#[test]
fn core_layout_matches_the_apps_geometry() {
    let all = cases();
    // The acceptance must never pass by testing nothing: both apps' fixtures have to be there.
    let count = |p: &str| all.iter().filter(|(_, v)| v["platform"].as_str().or(v["input"]["platform"].as_str()) == Some(p)).count();
    assert!(count("android") >= 200 && count("ios") >= 200, "layout fixtures missing under {:?}: android {}, ios {}", roots(), count("android"), count("ios"));
    let mut worst = Worst { err: 0.0, what: String::new() };
    let mut fails = Vec::new();
    let (mut t14_points, mut t14_cases, mut t14_seam_ok, mut cell_count) = (0u64, 0usize, 0u64, 0usize);
    for (path, v) in &all {
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("?").to_string();
        let (input, theme) = input_of(v);
        let tol = v["tolerance_pt"].as_f64().map_or(0.01, |t| t as f32);
        let solved = resolve(&input.encode(), &theme).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        // Everything below reads what the app reads: the MLY1 bytes.
        let layout = mly::decode(&mly::encode(&solved)).unwrap_or_else(|e| panic!("{name}: decode {e:?}"));
        let expect = &v["expect"];
        let keys = expect["keys"].as_array().expect("expect.keys");
        assert_eq!(keys.len(), layout.keys.len(), "{name}: key count");
        let mut want_hits = Vec::with_capacity(keys.len());
        let mut rows = Vec::with_capacity(keys.len());
        for (k, (ek, slot)) in layout.keys.iter().zip(keys.iter().zip(&input.slots)) {
            let id = ek["id"].as_str().unwrap_or("?");
            let frame = [k.cx - k.w / 2.0, k.cy - k.h / 2.0, k.w, k.h];
            compare(&mut worst, &mut fails, tol, || format!("{name} key {id} rect"), &frame, &rect(&ek["rect"]));
            let local = [k.cx + k.hit[0], k.cy + k.hit[1], k.hit[2] - k.hit[0], k.hit[3] - k.hit[1]];
            compare(&mut worst, &mut fails, tol, || format!("{name} key {id} hit"), &local, &rect(&ek["hit"]));
            compare(&mut worst, &mut fails, tol, || format!("{name} key {id} aabb"), &k.aabb, &rect(&ek["hit"]));
            want_hits.push(edges(&ek["hit"]));
            rows.push(usize::from(slot.row));
        }
        let rc: Vec<f32> = expect["row_centers"].as_array().expect("row_centers").iter().map(f).collect();
        compare(&mut worst, &mut fails, tol, || format!("{name} row_centers"), layout.row_centers(), &rc);
        let c = &layout.chevron;
        compare(&mut worst, &mut fails, tol, || format!("{name} chevron"), &[c.cx - c.w / 2.0, c.cy - c.h / 2.0, c.w, c.h], &rect(unseated(expect, "chevron")));
        // `glass` is the glass frame, MLY1.bar's meaning; `bar` is the same where C3f gives the glass there.
        // `expect.glass` is the glass frame (MLY1.bar's meaning); a fixture without it fails, it is not guessed from `bar`.
        assert!(!expect["glass"].is_null(), "{name}: expect.glass is missing");
        let glass = &expect["glass"];
        compare(&mut worst, &mut fails, tol, || format!("{name} glass"), &layout.bar, &rect(glass));
        let k = &expect["deck"];
        compare(&mut worst, &mut fails, tol, || format!("{name} deck"), &layout.deck, &rect(k));
        cell_count += compare_cells(&name, v, &solved, &theme, tol, &mut worst, &mut fails);
        // T-14: every 0.5 pt point of the keys area lands on the key the app's `keyAt` picks. The app's edges are
        // rounded to the contract's `f32`. A point within `tolerance_pt` of an app edge may go either way on the
        // platform whose own `f32` seams carry that much noise (Android); a point on a seam must still belong to one of
        // the two keys that share it. iOS computes in `f64`: no allowance there.
        let android = v["platform"].as_str() == Some("android");
        let [dx, dy, dw, dh] = layout.deck;
        let (cols, nrows) = ((dw / 0.5) as usize, (dh / 0.5) as usize);
        for r in 0..nrows {
            for c in 0..cols {
                let (x, y) = (dx + c as f32 * 0.5, dy + r as f32 * 0.5);
                let core = hit::hit_key(&layout, x, y);
                let app = app_key_at(&want_hits, &rows, x, y);
                t14_points += 1;
                if core == app {
                    continue;
                }
                let near = |e: &[f32; 4]| x >= e[0] - tol && x < e[2] + tol && y >= e[1] - tol && y < e[3] + tol;
                // The two keys must be the two that share the seam: one's edge is the other's, to the tolerance.
                let share = |a: &[f32; 4], b: &[f32; 4]| {
                    (a[2] - b[0]).abs() <= tol || (b[2] - a[0]).abs() <= tol || (a[3] - b[1]).abs() <= tol || (b[3] - a[1]).abs() <= tol
                };
                let neighbours = match (core, app) {
                    (Some(c), Some(a)) => near(&want_hits[c]) && near(&want_hits[a]) && share(&want_hits[c], &want_hits[a]),
                    _ => false,
                };
                if android && neighbours {
                    t14_seam_ok += 1;
                } else if fails.len() < 40 {
                    fails.push(format!("{name} T-14 at ({x}, {y}): core {core:?} app {app:?}"));
                }
            }
        }
        t14_cases += 1;
    }
    eprintln!(
        "layout fixtures: {} cases, worst error {:.5} pt ({}); {cell_count} candidate cells; T-14: {t14_points} points over {t14_cases} cases, {t14_seam_ok} seam points where the apps' own f32 seam noise (<= tolerance) decides the side",
        all.len(),
        worst.err,
        worst.what
    );
    assert!(fails.is_empty(), "{} mismatches:\n{}", fails.len(), fails.join("\n"));
}

/// What the §8 validator says about the apps' own pages (the plan wants "too small / unreachable / overlapping keys
/// rejected"; the apps' defaults are the first thing it must not reject by mistake).
#[test]
fn the_validator_reads_the_apps_own_pages() {
    use meowpuut_kdl::layout::check::validate;
    let mut report: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    let mut checked = 0;
    for (path, v) in cases() {
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("?").to_string();
        if !["-393-", "-852-", "-820-", "-375-", "-320-"].iter().any(|w| name.contains(w)) || name.ends_with("plain") {
            continue;
        }
        let (input, theme) = input_of(&v);
        let layout = resolve(&input.encode(), &theme).expect("resolves");
        for f in validate(&layout, &input) {
            report.entry(name.clone()).or_default().push(format!("{} slot {:?}: {}", f.code.as_str(), f.slot, f.detail));
        }
        checked += 1;
    }
    for (name, found) in &report {
        eprintln!("{name}: {}", found.join("; "));
    }
    eprintln!("validator: {checked} pages, {} with findings", report.len());
    assert!(checked > 0, "the validator test looked at no page");
    // Known and reported to the plan: Zhuyin's 5-row pages have a delete key whose hit area is 29–36 pt wide on a
    // phone (the plan's floor is 36), and its landscape rows are 35.5 pt tall (the floor is 36). Nothing else in
    // the apps' own pages may trip a rule.
    for (name, found) in &report {
        assert!(name.starts_with("zhuyin"), "{name}: {found:?}");
        assert!(found.iter().all(|f| f.starts_with("E-LAY-004")), "{name}: {found:?}");
    }
}
