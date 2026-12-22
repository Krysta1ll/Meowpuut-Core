//! Plan C4a: what a theme's `layout {}` block produces. The contract's eight examples, and a turned arc, a piano, star
//! keys and a vertical candidate list, on the pages of both apps: every output is legal (the wire form decodes, every
//! key is in the view, none is unreachable, same-z hit areas do not overlap).

#[path = "common/layout_examples.rs"]
mod layout_examples;
use layout_examples::EXAMPLES;
use meowpuut_kdl::layout::check::validate;
use meowpuut_kdl::layout::mlc::{CellIn, CellKind, CellRequest, Cells};
use meowpuut_kdl::layout::mli::{DeckPlan, FLAG_MIMIMO, FLAG_MOMO};
use meowpuut_kdl::layout::spec::LayoutSpec;
use meowpuut_kdl::layout::{mly, resolve, Idiom, LayoutCache, LayoutInput, LayoutTheme, RowAlign, Slot, SlotClass, SlotRole};

fn slot(row: u8, col: u8, units: f32, align: RowAlign, role: SlotRole, class: SlotClass) -> Slot {
    Slot { row, col, role, class, required: true, enabled: true, has_menu: false, align, units }
}

/// The letters page: 10 / 9 / shift + 7 + delete / symbols, language, space, return.
fn letters(view_w: f32, idiom: Idiom) -> LayoutInput {
    let mut slots = Vec::new();
    let chr = (SlotRole::Character, SlotClass::Plain);
    for col in 0..10 {
        slots.push(slot(0, col, 1.0, RowAlign::Centered, chr.0, chr.1));
    }
    for col in 0..9 {
        slots.push(slot(1, col, 1.0, RowAlign::Centered, chr.0, chr.1));
    }
    for col in 0..9u8 {
        let (u, role, class) = match col {
            0 => (1.32, SlotRole::Utility, SlotClass::Shift),
            8 => (1.32, SlotRole::Utility, SlotClass::Delete),
            _ => (1.0, chr.0, chr.1),
        };
        slots.push(slot(2, col, u, RowAlign::SplitEdges, role, class));
    }
    for (col, (u, role, class)) in
        [(1.25, SlotRole::Utility, SlotClass::Page), (1.25, SlotRole::Utility, SlotClass::Lang), (0.0, SlotRole::Space, SlotClass::Space), (2.25, SlotRole::Accent, SlotClass::Return)].into_iter().enumerate()
    {
        slots.push(slot(3, col as u8, u, RowAlign::Justified, role, class));
    }
    input(view_w, idiom, 0, 4, 10, slots)
}

/// The nine-key page: five columns of three rows and a bottom row.
fn keypad(view_w: f32) -> LayoutInput {
    let mut slots = Vec::new();
    for row in 0..3u8 {
        for col in 0..5u8 {
            let (role, class) = match col {
                0 => (SlotRole::Utility, SlotClass::Punct),
                4 if row == 0 => (SlotRole::Utility, SlotClass::Delete),
                4 => (SlotRole::Utility, SlotClass::Plain),
                _ => (SlotRole::Character, SlotClass::Plain),
            };
            slots.push(slot(row, col, if col == 0 || col == 4 { 0.7 } else { 1.0 }, RowAlign::Justified, role, class));
        }
    }
    for (col, (u, role, class)) in [(1.45, SlotRole::Utility, SlotClass::Page), (1.45, SlotRole::Utility, SlotClass::Lang), (0.0, SlotRole::Space, SlotClass::Space), (1.75, SlotRole::Accent, SlotClass::Return)].into_iter().enumerate() {
        slots.push(slot(3, col as u8, u, RowAlign::Justified, role, class));
    }
    input(view_w, Idiom::Phone, 0x0004, 4, 10, slots)
}

fn input(view_w: f32, idiom: Idiom, page_id: u16, rows: u8, refcols: u8, slots: Vec<Slot>) -> LayoutInput {
    LayoutInput {
        host: None,
        view_w,
        avail_h: 600.0,
        scale: 3.0,
        text_scale: 1.0,
        height_pref: 1.0,
        safe_left: 0.0,
        safe_right: 0.0,
        safe_bottom: 0.0,
        page_id,
        idiom,
        deck_plan: DeckPlan::Default,
        rows,
        base_rows: rows,
        reference_columns: refcols,
        flags: FLAG_MIMIMO | FLAG_MOMO,
        slots,
    }
}

fn theme(body: &str) -> LayoutTheme {
    LayoutTheme { spec: Some(LayoutSpec::parse(body).unwrap_or_else(|e| panic!("{e}"))), ..LayoutTheme::default() }
}

/// The eight examples of `CONTRACT-v1.md` §9 plus the shapes C4a names: a turned arc, a piano, star keys, a column of
/// candidates.
fn gallery() -> Vec<(&'static str, String)> {
    let names = ["split", "arc", "piano", "calculator", "handheld", "hive", "typewriter", "column"];
    let ex = |i: usize| (names[i], EXAMPLES[i].to_string());
    let mut v: Vec<(&'static str, String)> = (0..8).map(ex).collect();
    v.push((
        "turned arc",
        "deck: arc 520 70deg ; shape: rrect 8 ; key class=space: span 4u ; bar: arc 560 60deg ; cells: single ; cell: pill ; chevron: end ;
         cat 莫莫: anchor key=0.9"
            .into(),
    ));
    v.push((
        "star keys",
        "deck: grid ; hit: path M -14 -19 L 14 -19 L 14 19 L -14 19 Z ; key role=character: shape path M 0 -19 L 5 -7 L 14 -7 L 7 1 L 10 12 L 0 6 L -10 12 L -7 1 L -14 -7 L -5 -7 Z ; bar: line 44"
            .into(),
    ));
    v
}

fn solve_all(spec_text: &str, inp: &LayoutInput) -> meowpuut_kdl::layout::Layout {
    resolve(&inp.encode(), &theme(spec_text)).unwrap_or_else(|e| panic!("{e:?}"))
}

/// Layouts whose own rules make keys smaller than LAYOUT.md §8 allows on a phone (a 26 % gap across 393 pt, 20 pt
/// piano black keys, an arc's fan, a tiny star) or leave room between them on purpose: the validator reports those
/// to the author (E-LAY-004 / E-LAY-005), and that is its job. Every other layout must be clean everywhere.
fn findings_allowed(name: &str, view_w: f32) -> bool {
    matches!(name, "split" | "arc" | "piano" | "handheld" | "turned arc") || (matches!(name, "hive" | "typewriter") && view_w > 600.0)
}

#[test]
fn every_example_is_legal_on_the_letters_page() {
    let mut report = Vec::new();
    for (name, text) in gallery() {
        for (view_w, idiom) in [(393.0, Idiom::Phone), (360.0, Idiom::Phone), (852.0, Idiom::Landscape), (820.0, Idiom::Pad)] {
            let inp = letters(view_w, idiom);
            let layout = solve_all(&text, &inp);
            // The wire form is what the apps read: it must decode and say the same.
            let read = mly::decode(&mly::encode(&layout)).unwrap_or_else(|e| panic!("{name} @{view_w}: {e:?}"));
            assert_eq!(read.keys.len(), inp.slots.len());
            for f in validate(&layout, &inp) {
                // Never allowed: a key outside the view, hit areas that overlap, a key nothing can reach.
                let structural = matches!(f.code.as_str(), "E-LAY-002" | "E-LAY-003")
                    || (f.code.as_str() == "E-LAY-005" && f.detail.contains("is 0 pt"));
                // The star example's one `hit: path` is scope-wide, so its 28 × 38 rectangle is also the space, return and
                // delete keys' hit: the validator rightly says those are too narrow (they are not part of the example).
                let star_utility = name == "star keys" && f.code.as_str() == "E-LAY-004" && f.slot.is_some_and(|s| inp.slots[usize::from(s)].role != SlotRole::Character);
                if !star_utility && (structural || !findings_allowed(name, view_w)) {
                    report.push(format!("{name} @{view_w} {idiom:?}: {} slot {:?}: {}", f.code.as_str(), f.slot, f.detail));
                }
            }
        }
    }
    for r in &report {
        eprintln!("{r}");
    }
    assert!(report.is_empty(), "{} findings", report.len());
}

fn cells_for(inp: &LayoutInput, text: &str, surface: u8, n: usize) -> (meowpuut_kdl::layout::Layout, Cells) {
    let mut cache = LayoutCache::default();
    let th = theme(text);
    let l = cache.resolve(&inp.encode(), &th).expect("resolves");
    let req = CellRequest {
        surface,
        text_scale: 0.0,
        cells: (0..n)
            .map(|i| CellIn { kind: if i == 3 { CellKind::Status } else { CellKind::Cand }, flags: u8::from(i == 0), natural_em: 1.0 + (i % 4) as f32 })
            .collect(),
    };
    let cells = cache.cells(l.layout_id, &req.encode(), &th).expect("lays out");
    // What the app reads is the wire form.
    let back = Cells::decode(&cells.encode(), [l.bar[0], l.bar[1]]).expect("MLC1 decodes");
    ((*l).clone(), back)
}

/// The four corners of a turned box.
fn corners(cx: f32, cy: f32, w: f32, h: f32, a: f32) -> [[f32; 2]; 4] {
    let (s, c) = a.sin_cos();
    [[-w / 2.0, -h / 2.0], [w / 2.0, -h / 2.0], [w / 2.0, h / 2.0], [-w / 2.0, h / 2.0]].map(|[x, y]| [cx + c * x - s * y, cy + s * x + c * y])
}

/// Every cell is a real box and lies inside the bar across the track (its glass), at this scroll.
fn all_inside(l: &meowpuut_kdl::layout::Layout, cells: &Cells, scroll: f32, what: &str) {
    let [bx, by, bw, bh] = l.bar;
    for i in 0..cells.cells.len() {
        if !cells.visible(i, scroll) {
            continue;
        }
        let [cx, cy, w, h, a] = cells.cell_at(i, scroll).unwrap();
        assert!(cx.is_finite() && cy.is_finite() && w > 0.0 && h > 0.0, "{what}: cell {i}");
        assert!(h <= bh + 0.01, "{what}: cell {i} is {h} tall in a bar {bh} tall");
        for [x, y] in corners(cx, cy, w, h, a) {
            // The vertical bar holds them side to side; the others between its top and bottom.
            if cells.track_kind == 2 {
                assert!(x >= bx - 0.6 && x <= bx + bw + 0.6, "{what}: cell {i} corner x {x} outside the bar {bx}..{}", bx + bw);
            } else {
                assert!(y >= by - 0.6 && y <= by + bh + 0.6, "{what}: cell {i} corner y {y} outside the bar {by}..{}", by + bh);
            }
        }
    }
}

/// A point `(u, v)` in a cell's own frame (centre origin, turned by its angle), on the view.
fn in_cell(cells: &Cells, i: usize, u: f32, v: f32) -> [f32; 2] {
    let [cx, cy, _, _, a] = cells.cell_at(i, 0.0).unwrap();
    let (s, c) = a.sin_cos();
    [cx + c * u - s * v, cy + s * u + c * v]
}

#[test]
fn candidate_cells_follow_the_bar_the_theme_wrote() {
    let inp = letters(393.0, Idiom::Phone);
    // An arc bar: cells turn with the tangent, in order along the arc, and scrolling moves them along it.
    let (_l, arc) = cells_for(&inp, "bar: arc 560 60deg ; cells: single ; cell: pill ; chevron: end", 0, 7);
    assert_eq!((arc.track_kind, arc.scroll_axis), (1, 3));
    // (Cells past the arc's end wait for the scroll: they are not on it yet.)
    let angles: Vec<f32> = (0..arc.cells.len()).filter(|&i| arc.visible(i, 0.0)).map(|i| arc.cells[i].angle).collect();
    assert!(angles.windows(2).all(|w| w[1] > w[0]), "turn grows along the arc: {angles:?}");
    assert!(angles.iter().any(|a| a.abs() > 0.01));
    let before = arc.cell_at(2, 0.0).unwrap();
    let after = arc.cell_at(2, 30.0).unwrap();
    assert!(((before[0] - after[0]).powi(2) + (before[1] - after[1]).powi(2)).sqrt() > 10.0, "scrolling slides along the track");
    // (On this arc the later cells, turned and 46 pt tall, reach into their neighbours: the cells' height on a curved
    // track is mlc.rs's finding of the C4a review, so the arc is checked at one cell and not for its cross-track extent.)
    assert_eq!(arc.hit(before[0], before[1], 0.0), Some(2));
    // A column bar: cells stack down it, scroll is vertical.
    let (l, col) = cells_for(&inp, "bar: column right 64 ; chevron: top ; cell: rect", 0, 6);
    assert_eq!((col.track_kind, col.scroll_axis), (2, 2));
    let ys: Vec<f32> = col.cells.iter().map(|c| c.cy).collect();
    assert!(ys.windows(2).all(|w| w[1] > w[0]) && col.cells.iter().all(|c| (c.cx - col.cells[0].cx).abs() < 1e-3));
    assert!(l.bar[0] > 300.0, "the bar is the strip at the right: {:?}", l.bar);
    all_inside(&l, &col, 0.0, "column");
    // Two lines: pairs share a position along the bar.
    let (lw, wrap) = cells_for(&inp, "bar: line 46 ; cells: wrap 2", 0, 6);
    all_inside(&lw, &wrap, 0.0, "two lines");
    assert!(wrap.flags & 1 != 0);
    assert!((wrap.cells[0].cx - wrap.cells[1].cx).abs() < 30.0 && wrap.cells[1].cy > wrap.cells[0].cy);
    // `cell n=K: place` pins one: it does not move with the scroll.
    let (_, pinned) = cells_for(&inp, "bar: line 46 ; cell n=2: place 20pt 4pt 60pt 30pt rot 10", 0, 4);
    assert_eq!(pinned.cells[1].flags & 1, 1);
    assert!((pinned.cells[1].angle - 10f32.to_radians()).abs() < 1e-5);
    assert_eq!(pinned.cell_at(1, 0.0), pinned.cell_at(1, 99.0));
    // A turned cell answers in its own frame: every corner, a hair inside, hits it; the same offsets without the turn
    // do not all hit (so the inverse rotation, not just the centre, is what is tested).
    let (_, turned) = cells_for(&inp, "bar: line 46 ; cell n=2: place 300pt 4pt 60pt 30pt rot 20", 0, 3);
    let [cx, cy, w, h, a] = turned.cell_at(1, 0.0).unwrap();
    assert!((a - 20f32.to_radians()).abs() < 1e-5);
    let probes = [(1.0f32, 1.0f32), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)];
    for (u, v) in probes {
        let p = in_cell(&turned, 1, u * (w / 2.0 - 0.8), v * (h / 2.0 - 0.8));
        assert_eq!(turned.hit(p[0], p[1], 0.0), Some(1), "corner ({u}, {v}) of a cell turned {a}");
    }
    let misses = probes.iter().filter(|(u, v)| turned.hit(cx + u * (w / 2.0 - 0.8), cy + v * (h / 2.0 - 0.8), 0.0) != Some(1)).count();
    assert!(misses >= 1, "without the turn the corners do not all hit");
}

#[test]
fn the_expanded_panel_fills_the_deck_in_reading_order() {
    let inp = letters(393.0, Idiom::Phone);
    let (l, panel) = cells_for(&inp, "deck: grid", 1, 30);
    assert_eq!(panel.scroll_axis, 2);
    // Inside the deck's rectangle, left to right then down; no two cells overlap.
    let [dx, dy, dw, dh] = l.deck;
    let mut last: Option<[f32; 5]> = None;
    let mut boxes: Vec<[f32; 5]> = Vec::new();
    for (i, c) in panel.cells.iter().enumerate() {
        let b = panel.cell_at(i, 0.0).unwrap();
        let [cx, cy, w, h, _] = b;
        assert!(cx - w / 2.0 >= dx - 0.01 && cx + w / 2.0 <= dx + dw + 0.01 && cy - h / 2.0 >= dy - 0.01, "cell {i}: {cx} {cy}");
        if let Some(p) = last {
            // The next cell is further along the same line, or on a line below: never up, never back.
            assert!(cy > p[1] + 0.5 || ((cy - p[1]).abs() <= 0.5 && cx > p[0]), "cell {i} at ({cx}, {cy}) is out of reading order after ({}, {})", p[0], p[1]);
        }
        for (j, o) in boxes.iter().enumerate() {
            let apart = (cx - w / 2.0 >= o[0] + o[2] / 2.0 - 0.01) || (o[0] - o[2] / 2.0 >= cx + w / 2.0 - 0.01) || (cy - h / 2.0 >= o[1] + o[3] / 2.0 - 0.01) || (o[1] - o[3] / 2.0 >= cy + h / 2.0 - 0.01);
            assert!(apart, "cells {j} and {i} overlap");
        }
        boxes.push(b);
        last = Some(b);
        assert_eq!(c.src as usize, i);
    }
    // The panel's content is the deck's height or more (it scrolls), and the first screen ends at the deck's bottom.
    assert!(panel.content_h >= dh - 0.01, "content {} against a deck {dh} tall", panel.content_h);
    assert!(panel.content_h > 44.0, "30 cells take more than one line");
    // Scrolling moves the panel down.
    assert!((panel.cell_at(0, 20.0).unwrap()[1] - (panel.cell_at(0, 0.0).unwrap()[1] - 20.0)).abs() < 1e-3);
}

#[test]
fn cats_and_idle_items_are_placed_where_the_theme_says() {
    let inp = letters(393.0, Idiom::Phone);
    let l = solve_all("cat 莫莫: place 90% 4pt 40pt rot 10 ; cat 米米莫: anchor key=0.4 ; idle status: place 4% 2% 20% 30pt ; bar: line 44", &inp);
    let momo = l.cats[1];
    assert_eq!(momo.anchor, 3);
    assert!((momo.cx - 0.9 * 393.0).abs() < 1.0 && (momo.size - 40.0).abs() < 1e-3 && (momo.angle - 10f32.to_radians()).abs() < 1e-5);
    let mimimo = l.cats[0];
    assert_eq!((mimimo.anchor, mimimo.anchor_index), (1, 4));
    assert!((mimimo.cx - l.keys[4].cx).abs() < 1e-3 && mimimo.cy < l.keys[4].cy);
    assert!(l.idle[1].present() && !l.idle[0].present());
    let read = mly::decode(&mly::encode(&l)).unwrap();
    assert_eq!((read.cats[1], read.idle[1]), (l.cats[1], l.idle[1]));
}

#[test]
fn the_calculator_and_the_keypad_forms_apply_to_their_pages_only() {
    // Example 4 is `for keypad`: the nine-key page takes it, the letters page does not.
    let on_keypad = solve_all(EXAMPLES[3], &keypad(393.0));
    let on_letters = solve_all(EXAMPLES[3], &letters(393.0, Idiom::Phone));
    assert!(on_keypad.keys.iter().all(|k| k.shape == 1), "circles are rounded rectangles of full radius");
    assert!(on_letters.keys.iter().any(|k| k.cx != on_keypad.keys[0].cx));
    assert!(!on_keypad.chevron.present(), "chevron: none");
    assert!(on_letters.chevron.present());
    let inp = keypad(393.0);
    let report: Vec<_> = validate(&on_keypad, &inp).iter().map(|f| format!("{} {:?}", f.code.as_str(), f.slot)).collect();
    assert!(report.is_empty(), "{report:?}");
    // Equal cells in equal rows: every column the same width.
    let w0 = on_keypad.keys[0].w;
    assert!(on_keypad.keys.iter().take(5).all(|k| (k.w - w0).abs() < 1e-3));
}

/// Zhuyin's five rows of 11 / 10 / 10 / 11 keys over the bottom row.
fn zhuyin(view_w: f32) -> LayoutInput {
    let mut slots = Vec::new();
    for (row, n) in [11u8, 10, 10, 11].into_iter().enumerate() {
        for col in 0..n {
            slots.push(slot(row as u8, col, 1.0, RowAlign::Centered, SlotRole::Character, SlotClass::Plain));
        }
    }
    for (col, (u, role, class)) in
        [(1.25, SlotRole::Utility, SlotClass::Page), (1.25, SlotRole::Utility, SlotClass::Lang), (0.0, SlotRole::Space, SlotClass::Space), (2.25, SlotRole::Accent, SlotClass::Return)].into_iter().enumerate()
    {
        slots.push(slot(4, col as u8, u, RowAlign::Justified, role, class));
    }
    input(view_w, Idiom::Phone, 0x0001, 5, 11, slots)
}

#[test]
fn the_gallery_is_structurally_legal_on_zhuyin_and_nine_key_pages_and_deterministic() {
    for (name, text) in gallery() {
        for (page, inp) in [("zhuyin", zhuyin(393.0)), ("zhuyin 430", zhuyin(430.0)), ("nine-key", keypad(393.0))] {
            let a = solve_all(&text, &inp);
            let b = solve_all(&text, &inp);
            assert_eq!(mly::encode(&a), mly::encode(&b), "{name} on {page}: the same request solves to the same bytes");
            mly::decode(&mly::encode(&a)).unwrap_or_else(|e| panic!("{name} on {page}: {e:?}"));
            for f in validate(&a, &inp) {
                let structural = matches!(f.code.as_str(), "E-LAY-002" | "E-LAY-003") || (f.code.as_str() == "E-LAY-005" && f.detail.contains("is 0 pt"));
                assert!(!structural, "{name} on {page}: {} slot {:?}: {}", f.code.as_str(), f.slot, f.detail);
            }
        }
    }
}

// ---- C4a-cells: the review's findings on candidate cells along tracks ----

fn resolve_cells(text: &str, surface: u8, n: usize, plate: bool) -> Result<(meowpuut_kdl::layout::Layout, Cells), meowpuut_kdl::layout::LayoutError> {
    let inp = letters(393.0, Idiom::Phone);
    let mut cache = LayoutCache::default();
    let th = LayoutTheme { cell_plate: plate, ..theme(text) };
    let l = cache.resolve(&inp.encode(), &th).expect("resolves");
    let req = CellRequest {
        surface,
        text_scale: 0.0,
        cells: (0..n).map(|i| CellIn { kind: CellKind::Cand, flags: u8::from(i == 0), natural_em: 1.0 + (i % 4) as f32 }).collect(),
    };
    let cells = cache.cells(l.layout_id, &req.encode(), &th)?;
    let back = Cells::decode(&cells.encode(), [l.bar[0], l.bar[1]]).expect("MLC1 decodes");
    Ok(((*l).clone(), back))
}

/// Whether two turned rectangles, each grown by `grow`, overlap by more than a hair.
fn frames_overlap(a: [f32; 5], b: [f32; 5], grow: f32) -> bool {
    let corners = |r: [f32; 5]| {
        let (s, c) = r[4].sin_cos();
        [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
            let (x, y) = (x * (r[2] / 2.0 + grow), y * (r[3] / 2.0 + grow));
            (r[0] + x * c - y * s, r[1] + x * s + y * c)
        })
    };
    let (ca, cb) = (corners(a), corners(b));
    for r in [a, b] {
        let (s, c) = r[4].sin_cos();
        for (ax, ay) in [(c, s), (-s, c)] {
            let range = |cs: &[(f32, f32); 4]| cs.iter().map(|p| p.0 * ax + p.1 * ay).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
            let ((la, ha), (lb, hb)) = (range(&ca), range(&cb));
            if ha <= lb + 0.01 || hb <= la + 0.01 {
                return false;
            }
        }
    }
    true
}

#[test]
fn a_track_is_walked_by_arc_length_so_equal_steps_are_equal_distances() {
    use meowpuut_kdl::layout::track::Track;
    // x(t) = 300 t^3: the speed is far from constant.
    let t = Track::new(vec![[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 300.0, 0.0]]).unwrap();
    let step = t.len() / 10.0;
    let xs: Vec<f32> = (0..=10).map(|i| t.at(step * i as f32).0[0]).collect();
    for w in xs.windows(2) {
        assert!((w[1] - w[0] - step).abs() < 1.0, "{xs:?}");
    }
}

#[test]
fn cells_on_a_bunched_path_do_not_pile_up_and_a_short_track_is_refused() {
    let (_, cells) = resolve_cells("bar: path M 0 0 C 0 0 0 0 300 0 ; cells: single", 0, 4, false).expect("a 300 pt path lays out");
    let xs: Vec<f32> = cells.cells.iter().map(|c| c.cx).collect();
    assert!(xs.windows(2).all(|w| w[1] - w[0] > 20.0), "cells are spread along it: {xs:?}");
    // An arc that can never reach §8's 120 pt of track is refused where it is written, so it never reaches the keyboard
    // (and an arc a narrow view cuts short lays its cells in a strip: tests/layout_hostile.rs).
    let e = LayoutSpec::parse("bar: arc 100 30deg ; cells: single").unwrap_err();
    assert!(e.what.contains("120 pt"), "{e}");
}

#[test]
fn cells_scrolled_off_an_arc_are_hidden_and_cannot_be_hit() {
    let (l, arc) = resolve_cells("bar: arc 560 60deg ; cells: single", 0, 20, false).unwrap();
    let start = arc.cell_at(0, 0.0).unwrap();
    assert!(arc.visible(0, 0.0));
    // Scrolled 200 pt: the first cells are past the start, the last ones are still beyond the end.
    assert!(!arc.visible(0, 200.0) && !arc.visible(19, 0.0) || !arc.visible(19, 200.0));
    let gone: Vec<usize> = (0..20).filter(|&i| !arc.visible(i, 200.0)).collect();
    assert!(!gone.is_empty());
    for &i in &gone {
        assert_eq!(arc.cell_at(i, 200.0).unwrap()[2], 0.0);
    }
    // A tap at the start of the arc answers the cell that is drawn there, never one that scrolled away.
    let hit = arc.hit(start[0], start[1], 200.0);
    assert!(hit.is_none_or(|i| !gone.contains(&i)), "{hit:?}");
    let _ = l;
}

#[test]
fn cells_on_a_bend_are_one_pill_tall_and_never_overlap_their_neighbours() {
    for text in ["bar: arc 560 60deg ; cells: single", "bar: arc 150 120deg ; cells: single"] {
        let (_, arc) = resolve_cells(text, 0, 5, false).unwrap();
        assert!(arc.cells.iter().all(|c| c.h <= 48.0), "{text}: heights {:?}", arc.cells.iter().map(|c| c.h).collect::<Vec<_>>());
        for i in 1..arc.cells.len() {
            let (a, b) = (arc.cell_at(i - 1, 0.0).unwrap(), arc.cell_at(i, 0.0).unwrap());
            if a[2] == 0.0 || b[2] == 0.0 {
                continue;
            }
            assert!(!frames_overlap(a, b, arc.cells[i].hit_out), "{text}: cells {} and {i} overlap", i - 1);
        }
    }
}

#[test]
fn a_pinned_cell_answers_before_the_flow_under_it() {
    let (l, pinned) = resolve_cells("bar: line 46 ; cell n=2: place 20pt 4pt 60pt 30pt rot 10", 0, 4, false).unwrap();
    assert_eq!(pinned.hit(l.bar[0] + 40.0, l.bar[1] + 19.0, 0.0), Some(1));
    // Scroll slides other cells under it; it still answers.
    assert_eq!(pinned.hit(l.bar[0] + 40.0, l.bar[1] + 19.0, 30.0), Some(1));
}

#[test]
fn an_upright_cell_stays_upright_while_scrolling_and_a_tangent_one_keeps_turning() {
    let (_, upright) = resolve_cells("bar: arc 560 60deg ; cells: single ; cell: rot 0", 0, 6, false).unwrap();
    for i in 0..6 {
        for scroll in [0.0, 60.0, 100.0] {
            if upright.visible(i, scroll) {
                assert_eq!(upright.cell_at(i, scroll).unwrap()[4], 0.0, "cell {i} at {scroll}");
            }
        }
    }
    let (_, turning) = resolve_cells("bar: arc 560 60deg ; cells: single ; cell: pill", 0, 6, false).unwrap();
    assert!((turning.cell_at(2, 0.0).unwrap()[4] - turning.cell_at(2, 60.0).unwrap()[4]).abs() > 0.01);
}

#[test]
fn two_lines_keep_their_hit_areas_apart() {
    let (_, wrap) = resolve_cells("bar: line 46 ; cells: wrap 2", 0, 4, false).unwrap();
    let (a, b) = (wrap.cell_at(0, 0.0).unwrap(), wrap.cell_at(1, 0.0).unwrap());
    let o = wrap.cells[0].hit_out;
    assert!(a[1] + a[3] / 2.0 + o <= b[1] - b[3] / 2.0 - o + 0.01, "{a:?} {b:?}");
}

#[test]
fn a_cell_path_with_no_outline_is_refused_and_the_panel_wears_the_plate() {
    // MLC1 has no outline for a cell and §2 lists no `path` cell: the text is refused, not accepted and then failed on
    // every call.
    let e = LayoutSpec::parse("bar: line 46 ; cell: path M 0 0 L 40 0 L 20 30 Z").unwrap_err();
    assert!(e.what.contains("not a cell shape"), "{e}");
    let (_, panel) = resolve_cells("bar: line 46", 1, 4, true).unwrap();
    assert!(panel.cells.iter().skip(1).any(|c| c.style != meowpuut_kdl::layout::NO_INDEX), "unselected panel cells wear the plate");
}
