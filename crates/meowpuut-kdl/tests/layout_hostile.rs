//! Plan C4a review: a theme is text a stranger wrote and shared, so nothing it says may panic the solver or the
//! validator, exhaust memory, or leave a non-finite number in a page. Hostile and extreme inputs, the grammar the
//! contract writes (§2), and the geometry findings of the review.

#[path = "common/layout_pages.rs"]
mod layout_pages;

use meowpuut_kdl::layout::check::validate;
use meowpuut_kdl::layout::mlc::{CellIn, CellKind, CellRequest, Cells};
use meowpuut_kdl::layout::mli::{DeckPlan, Idiom};
use meowpuut_kdl::layout::spec::LayoutSpec;
use meowpuut_kdl::layout::{is_finite, mly, resolve, resolve_strict, Layout, LayoutError, LayoutInput, LayoutTheme, LAYOUT_GRID_FALLBACK};

fn theme(body: &str) -> LayoutTheme {
    LayoutTheme { spec: Some(LayoutSpec::parse(body).unwrap_or_else(|e| panic!("{e}"))), ..LayoutTheme::default() }
}

fn solve(page: &str, body: &str) -> Layout {
    resolve(&layout_pages::page(page).encode(), &theme(body)).expect("solves")
}

fn refused(body: &str) -> String {
    LayoutSpec::parse(body).expect_err(&format!("`{body}` must be refused")).what
}

#[test]
fn numbers_a_theme_writes_are_bounded_where_they_are_read() {
    // The review's examples: a path through ±2e38, a pitch at the top of f32, a length that becomes infinite.
    assert!(refused("bar: path M -2e38 0 C -2e38 0 2e38 0 2e38 0").contains("beyond"));
    assert!(refused("pitch: gap 3.4e38").contains("beyond"));
    assert!(refused("pitch: row 1e30").contains("beyond"));
    assert!(refused("pitch: gap -5").contains("0"));
    assert!(refused("place slot=0.0: 1e30pt 0 1u 1row").contains("beyond"));
    assert!(refused("key role=character: size 1e30u x 1row").contains("beyond"));
    assert!(refused("key role=character: nudge 0 3e38row").contains("beyond"));
    refused("shape: path M 0 0 L 1e9 0 L 0 1e9 Z");
    assert!(refused("hit: path M 0 0 L 1e9 0 L 0 1e9 Z").contains("beyond"));
    assert!(refused("deck: arc 1e30 60deg").contains("beyond"));
    assert!(refused("deck: arc 0 60deg").contains("arc's radius"));
    assert!(refused("bar: arc 0.001 60deg").contains("arc's radius"));
    assert!(refused("stagger: 1e9").contains("beyond"));
    assert!(refused("stagger: 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0").contains("1–16"));
    // Ranges: a rotation, a plate, a cell index, a slot, an idle size, a bar's size.
    assert!(refused("place slot=0.0: 1u 1u 1u 1u rot 181").contains("rot"));
    assert!(refused("cell n=1: place 0 0 10pt 10pt rot 400").contains("rot"));
    assert!(refused("cell: pill rot -999").contains("rot"));
    assert!(refused("cell: pill plate 500%").contains("plate"));
    assert!(refused("cell n=0: place 0 0 10pt 10pt").contains("starts at 1"));
    assert!(refused("cell n=99: place 0 0 10pt 10pt").contains("0…16"));
    assert!(refused("cell n=99: fill @x").contains("0…16"));
    assert!(refused("place slot=99.0: 1u 1u 1u 1u").contains("0…7"));
    assert!(refused("place slot=0.99: 1u 1u 1u 1u").contains("0…31"));
    assert!(refused("cat 米米莫: anchor key=99.0").contains("0…7"));
    assert!(refused("idle mark: hex 4000").contains("size"));
    assert!(refused("bar: line 1e4").contains("height"));
    assert!(refused("bar: column left 5000").contains("width"));
    assert!(refused("key role=character: span 1e6").contains("beyond"));
    assert!(refused("key role=character: span 100").contains("span"));
    assert!(refused("key role=character: legend 50").contains("legend"));
    assert!(refused("shape: rrect 9999").contains("radius"));
    assert!(refused("deck: split 99%").contains("gap"));
    assert!(refused("cat 莫莫: place 1u 1u 1u rot 999").contains("rot"));
    // And what is legal at the very top of the ranges still parses.
    LayoutSpec::parse("pitch: gap 500 row 500 margin 500\nplace slot=7.31: 10000pt 10000pt 10000row 10000row rot 180 z 65535").expect("the limits themselves are allowed");
}

#[test]
fn a_theme_at_the_edge_of_every_range_is_solved_without_panic_and_finite() {
    let loud = [
        "pitch: gap 500 row 500 margin 500 top 500 bottom 500",
        "place slot=0.0: 10000pt 10000pt 10000row 10000row rot 180 z 65535 ; place row=1: -10000% -10000% 10000u 10000u pivot 10000pt 10000pt rot -180",
        "deck: arc 20 360deg ; bar: arc 39 360deg ; cells: single",
        "deck: arc 5000 1deg ; bar: arc 5000 2deg",
        "deck: split 90% tilt 90 ; stagger: 20 -20 20 -20 ; key row=0: nudge 10000pt 10000row",
        "bar: path M -10000 -10000 C -10000 10000 10000 -10000 10000 10000 ; cells: single",
        "deck: hex ; stagger: 20 -20 ; key role=character: size 10000u x 10000row span 64",
        "key class=space: size 0.0001u x 0.0001row ; bar: column left 400 ; chevron: start",
        "idle mark: hex 400 ; idle status: place 10000pt 10000pt 10000pt 10000pt rot 180 ; cat 米米莫: place 10000pt 10000pt 10000pt rot 180",
        "bar: float 100% ; cells: wrap 2 ; cell: pill plate 100% rot 180 ; cell n=16: place 10000pt 10000pt 10000pt 10000pt rot 180",
    ];
    for body in loud {
        let t = theme(body);
        for page in layout_pages::PAGES {
            for (idiom, w) in [(Idiom::Phone, 320.0), (Idiom::Landscape, 852.0), (Idiom::Pad, 1376.0)] {
                let input = LayoutInput { view_w: w, idiom, ..layout_pages::page(page) };
                let l = resolve(&input.encode(), &t).unwrap_or_else(|e| panic!("`{body}` on {page}: {e:?}"));
                assert!(is_finite(&l), "`{body}` on {page} at {w}: a page that is not finite is shown");
                // The validator runs on it (a key bigger than a screen included) in bounded time and memory.
                let t0 = std::time::Instant::now();
                let _ = validate(&l, &input);
                assert!(t0.elapsed().as_secs() < 20, "`{body}` on {page}: the validator took {:?}", t0.elapsed());
                // Cells too.
                let req = CellRequest { surface: 0, text_scale: 0.0, cells: (0..20).map(|i| CellIn { kind: CellKind::Cand, flags: u8::from(i == 0), natural_em: 2.0 + (i % 5) as f32 }).collect() };
                if let Ok(cells) = meowpuut_kdl::layout::mlc::resolve(&l, &req.encode(), &t) {
                    let back = Cells::decode(&cells.encode(), [l.bar[0], l.bar[1]]);
                    assert!(back.is_ok(), "`{body}` on {page}: the cells' wire form: {back:?}");
                }
                // And it travels.
                assert!(mly::decode(&mly::encode(&l)).is_ok(), "`{body}` on {page}: MLY1");
            }
        }
    }
}

#[test]
fn a_page_that_is_not_finite_is_the_plain_grid_for_the_keyboard_and_an_error_for_the_validator() {
    // The parser keeps a theme finite; a page forged past it (a place a caller built, not parsed) is caught after the solve.
    let mut t = LayoutTheme::default();
    t.places.push(meowpuut_kdl::layout::KeyPlace {
        slot: 0,
        cx: f32::MAX,
        cy: f32::MAX,
        w: f32::MAX,
        h: f32::MAX,
        angle: 0.0,
        z: 0,
        hit: None,
        legend_follow: false,
        balloon_follow: false,
    });
    let bytes = layout_pages::page("pinyin").encode();
    // `LayoutTheme::check` already refuses a place it cannot trust and the keyboard shows the grid; both ways it is a page.
    let shown = resolve(&bytes, &t).expect("a page");
    assert!(is_finite(&shown));
    assert_ne!(shown.flags & LAYOUT_GRID_FALLBACK, 0, "the plain grid, marked");
    match resolve_strict(&bytes, &t) {
        Ok(l) => assert!(is_finite(&l)),
        Err(LayoutError::Theme(code)) => assert_eq!(code.as_str(), "E-LAY-008"),
        Err(other) => panic!("{other:?}"),
    }
}

// ---- the grammar of the contract ------------------------------------------------------------------------------------

#[test]
fn the_contracts_own_lines_are_accepted_and_what_is_not_the_contract_is_refused() {
    let spec = LayoutSpec::parse("cells: wrap 2 ; gap 4 ; pad 9").expect("`cells: wrap 2 ; gap 4 ; pad 9` is the contract's spelling");
    assert_eq!((spec.top.cells_wrap, spec.top.cell_gap, spec.top.cell_pad), (Some(2), Some(4.0), Some(9.0)));
    let spec = LayoutSpec::parse("cell: none ; cell selected: pill plate 40%").expect("`cell: none` is in the contract");
    assert!(spec.top.cell_rules[0].none && spec.top.cell_rules[0].shape.is_none());
    LayoutSpec::parse("chevron: end 34 ; balloon: inset ; legend: follow ; deck: split 26% tilt 4").expect("contract lines");
    // A word too many, and a value the contract does not list, are errors.
    assert!(refused("deck: grid extra").contains("left over"));
    assert!(refused("deck: split 26% tilt 4 more").contains("left over"));
    assert!(refused("legend: upright please").contains("left over"));
    assert!(refused("balloon: bogus").contains("not a balloon"));
    assert!(refused("balloon: above below").contains("left over"));
    assert!(refused("chevron: end 34 35").contains("left over"));
    assert!(refused("cells: single double").contains("left over"));
    assert!(refused("bar: line 46 junk").contains("left over"));
    assert!(refused("hit: nearest later").contains("left over"));
    assert!(refused("shape: pill rect").contains("left over"));
    assert!(refused("key role=bogus: fill @x").contains("not a role"));
    assert!(refused("key class=teapot: fill @x").contains("not a class"));
    assert!(refused("key half=middle: fill @x").contains("not a half"));
    assert!(refused("key edge=middle: fill @x").contains("not an edge"));
    assert!(refused("gap 4").contains("not `head: value`"), "a bare `gap 4` is only a continuation of `cells:`");
}

// ---- the geometry findings of the review ----------------------------------------------------------------------------

fn corners(k: &meowpuut_kdl::layout::KeyBox) -> [[f32; 2]; 4] {
    let (s, c) = k.angle.sin_cos();
    [[-k.w / 2.0, -k.h / 2.0], [k.w / 2.0, -k.h / 2.0], [k.w / 2.0, k.h / 2.0], [-k.w / 2.0, k.h / 2.0]].map(|[x, y]| [k.cx + c * x - s * y, k.cy + s * x + c * y])
}

#[test]
fn a_straight_decks_hit_areas_meet_across_the_row_gap_and_across_the_key_gap() {
    let l = solve("pinyin", "pitch: gap 6 row 14");
    let row = |r: u8| -> Vec<&meowpuut_kdl::layout::KeyBox> { l.keys.iter().filter(|k| layout_pages::page("pinyin").slots[usize::from(k.slot)].row == r).collect() };
    for r in 0..3u8 {
        let (above, below) = (row(r), row(r + 1));
        let bottom = above.iter().map(|k| k.aabb[1] + k.aabb[3]).fold(f32::MAX, f32::min);
        let top = below.iter().map(|k| k.aabb[1]).fold(f32::MIN, f32::max);
        assert!((top - bottom).abs() < 0.02, "rows {r} and {}: hit areas end at {bottom} and begin at {top} (row gap 14: no overlap, no dead strip)", r + 1);
    }
    for pair in row(0).windows(2) {
        let (a, b) = (pair[0].aabb, pair[1].aabb);
        assert!((b[0] - (a[0] + a[2])).abs() < 0.02, "neighbours meet in the middle of the key gap: {} vs {}", a[0] + a[2], b[0]);
    }
}

#[test]
fn candidate_cells_on_a_line_bar_sit_in_the_band_below_the_rim_and_not_on_the_glass_middle() {
    let l0 = LayoutTheme { rim: 0.16, ..theme("bar: line 46 ; cells: single") };
    let input = layout_pages::page("pinyin");
    let l = resolve(&input.encode(), &l0).expect("solves");
    let req = CellRequest { surface: 0, text_scale: 0.0, cells: (0..4).map(|i| CellIn { kind: CellKind::Cand, flags: u8::from(i == 0), natural_em: 2.0 }).collect() };
    let cells = meowpuut_kdl::layout::mlc::resolve(&l, &req.encode(), &l0).expect("lays out");
    let [_, _, _, bar_h] = l.bar;
    let band_top = 0.16 * bar_h;
    let band_mid = band_top + (bar_h - band_top) / 2.0;
    for c in &cells.cells {
        assert!((c.cy - band_mid).abs() < 0.6, "a cell is centred on {} but the band's middle is {band_mid}", c.cy);
        assert!(c.cy - c.h / 2.0 >= band_top - 0.6, "a cell reaches {} into the rim above {band_top}", c.cy - c.h / 2.0);
    }
}

#[test]
fn a_split_deck_is_still_checked_inside_its_halves() {
    let l = solve("pinyin", "deck: split 26%");
    let domain = l.domain.expect("the halves are the domain, not nothing");
    assert_eq!(domain.len(), 2, "one rectangle for each half: {domain:?}");
    assert!(domain[0][0] + domain[0][2] <= domain[1][0] + 0.01, "the halves do not overlap and the gap between them is outside");
}

#[test]
fn a_page_pushed_past_the_view_is_drawn_inside_it_even_when_its_keys_are_turned() {
    let input = LayoutInput { view_w: 320.0, deck_plan: DeckPlan::Default, ..layout_pages::page("pinyin") };
    let t = theme("deck: split 10% tilt 25 ; key row=0: nudge 60pt 0row");
    let l = resolve(&input.encode(), &t).expect("solves");
    for k in &l.keys {
        for [x, _] in corners(k) {
            assert!(x >= -0.01 && x <= 320.01, "slot {} reaches x = {x} of a view 320 wide (angle {})", k.slot, k.angle);
        }
    }
}

#[test]
fn wrap_2_on_a_bar_that_is_not_a_line_is_the_theme_s_error_not_one_quiet_line() {
    let t = theme("bar: arc 600 60deg ; cells: wrap 2");
    assert!(t.check().is_err());
    let l = resolve(&layout_pages::page("pinyin").encode(), &t).expect("a page");
    assert_ne!(l.flags & LAYOUT_GRID_FALLBACK, 0, "the keyboard shows the plain grid, marked");
    assert!(theme("bar: line 46 ; cells: wrap 2").check().is_ok());
}

#[test]
fn the_plain_grid_a_broken_theme_falls_to_keeps_the_users_glass_shape() {
    let mut input = layout_pages::page("pinyin");
    let without = resolve(&input.encode(), &LayoutTheme::default()).expect("solves");
    input.flags |= 3 << meowpuut_kdl::layout::mli::GLASS_SHIFT;
    let plain = resolve(&input.encode(), &LayoutTheme::default()).expect("solves");
    assert_ne!(plain.glass_band, without.glass_band, "the override moves the rim");
    let mut forged = LayoutTheme::default();
    forged.places.push(meowpuut_kdl::layout::KeyPlace {
        slot: 0,
        cx: f32::MAX,
        cy: f32::MAX,
        w: f32::MAX,
        h: f32::MAX,
        angle: 0.0,
        z: 0,
        hit: None,
        legend_follow: false,
        balloon_follow: false,
    });
    let shown = resolve(&input.encode(), &forged).expect("a page");
    assert_ne!(shown.flags & LAYOUT_GRID_FALLBACK, 0, "the plain grid, marked");
    assert_eq!((shown.bar, shown.glass_band, shown.chevron), (plain.bar, plain.glass_band, plain.chevron), "the user's glass shape survives the fall back");
}

// ---- what the THM path accepted and the keyboard then could not lay out (wave 2) -------------------------------------

#[test]
fn a_cell_path_and_an_arc_too_short_for_a_track_are_the_themes_error_at_the_text() {
    assert!(refused("cell: path M 0 0 L 10 0 L 5 8 Z").contains("not a cell shape"));
    assert!(refused("cell selected: path M 0 0 L 10 0 L 5 8 Z fill @x").contains("not a cell shape"));
    // 20 pt of radius over a half circle is 63 pt of track: never the 120 §8 asks for.
    assert!(refused("bar: arc 20 360deg").contains("120 pt"));
    assert!(refused("bar: arc 40 90deg").contains("120 pt"));
    LayoutSpec::parse("bar: arc 100 120deg").expect("209 pt of track");
}

#[test]
fn candidates_on_an_arc_cut_short_by_a_narrow_view_still_have_a_legal_place() {
    use meowpuut_kdl::layout::mlc;
    // The arc is long enough on a phone and 72 pt long on a view 120 wide: the cells lie in a strip, not in an error.
    let t = theme("bar: arc 200 150deg ; cells: single ; cell: pill");
    let input = LayoutInput { view_w: 120.0, ..layout_pages::page("pinyin") };
    let l = resolve(&input.encode(), &t).expect("solves");
    let req = CellRequest { surface: 0, text_scale: 0.0, cells: (0..5).map(|i| CellIn { kind: CellKind::Cand, flags: u8::from(i == 0), natural_em: 2.0 }).collect() };
    let cells = mlc::resolve(&l, &req.encode(), &t).expect("a legal result, not Err(E-LAY-006)");
    assert!(cells.track_len < 120.0, "the track really is short: {}", cells.track_len);
    assert_eq!(cells.cells.len(), 5);
    assert!(cells.cells.iter().all(|c| c.cx.is_finite() && c.w > 0.0));
    assert!(Cells::decode(&cells.encode(), cells.origin).is_ok());
    // The panel does too.
    let panel = CellRequest { surface: 1, text_scale: 0.0, cells: req.cells };
    assert!(mlc::resolve(&l, &panel.encode(), &t).is_ok());
}

#[test]
fn the_strip_of_a_short_curve_starts_at_the_bar_not_glass_x_further_right() {
    use meowpuut_kdl::layout::mlc;
    // A curve a narrow view cuts short falls back to a strip. The plan's `row_left` is the glass's left edge on the view
    // there, and the strip code once took it as bar-relative, so every cell sat `glass.x` too far right.
    for body in ["bar: arc 300 90deg ; cells: single", "bar: path M 0 0 C 30 -20 60 -20 90 0 ; cells: single"] {
        for view_w in [120.0, 150.0] {
            let t = theme(body);
            let input = LayoutInput { view_w, ..layout_pages::page("pinyin") };
            let l = resolve(&input.encode(), &t).expect("solves");
            assert!(l.bar[0] != 0.0, "the glass is not at the view's left edge: {:?}", l.bar);
            let req = CellRequest { surface: 0, text_scale: 0.0, cells: (0..3).map(|i| CellIn { kind: CellKind::Cand, flags: u8::from(i == 0), natural_em: 2.0 }).collect() };
            let cells = mlc::resolve(&l, &req.encode(), &t).expect("a strip");
            assert!(cells.track_len < 120.0, "the track really is short ({body}, {view_w}): {}", cells.track_len);
            let first = &cells.cells[0];
            assert_eq!((first.s0, first.cx - first.w / 2.0), (0.0, 2.0), "{body} at {view_w}: the first cell starts 2 pt into the bar");
            let [x0, ..] = l.bar;
            assert!((cells.segments[0].0[0], cells.segments[0].0[6]) == (0.0, cells.track_len), "{body}: the strip's line is bar-relative too (x0 {x0})");
        }
    }
}
