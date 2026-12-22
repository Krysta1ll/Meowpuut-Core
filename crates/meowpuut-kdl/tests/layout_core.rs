//! Plan C3: the layout solve's own contracts (LAYOUT.md §3–§4, §8): wire formats read back, poly hit with rotation and
//! stacking (D4), the validator's rejections, heights (E-LAY-015), the cell flow and the cache's lifetime.

use meowpuut_kdl::layout::check::validate;
use meowpuut_kdl::layout::hit::{hit_item, hit_key};
use meowpuut_kdl::layout::mlc::{CellIn, CellKind, CellRequest, Cells};
use meowpuut_kdl::layout::mli::{DeckPlan, FLAG_MIMIMO, FLAG_MOMO};
use meowpuut_kdl::layout::{
    mly, resolve, CatSeating, HeightRule, Heights, HitMode, Idiom, KeyPlace, LayoutCache, LayoutCode, LayoutError, LayoutInput,
    LayoutTheme, RowAlign, Slot, SlotClass, SlotRole, KEY_COVERED, LAYOUT_GRID_FALLBACK, LAYOUT_HEIGHT_SHRUNK,
};

fn slot(row: u8, col: u8, units: f32, align: RowAlign) -> Slot {
    Slot {
        row,
        col,
        role: SlotRole::Character,
        class: SlotClass::Plain,
        required: true,
        enabled: true,
        has_menu: false,
        align,
        units,
    }
}

/// The iPhone letters page: three rows of letters and the bottom row (shift … delete, symbols, globe, space, return).
fn letters(view_w: f32) -> LayoutInput {
    let mut slots = Vec::new();
    for (row, n) in [10u8, 9].into_iter().enumerate() {
        for col in 0..n {
            slots.push(slot(row as u8, col, 1.0, RowAlign::Centered));
        }
    }
    for col in 0..9u8 {
        let mut s = slot(2, col, if col == 0 || col == 8 { 1.32 } else { 1.0 }, RowAlign::SplitEdges);
        match col {
            0 => (s.role, s.class) = (SlotRole::Utility, SlotClass::Shift),
            8 => (s.role, s.class) = (SlotRole::Utility, SlotClass::Delete),
            _ => {}
        }
        slots.push(s);
    }
    for (col, (units, role, class)) in [
        (1.25, SlotRole::Utility, SlotClass::Page),
        (1.25, SlotRole::Utility, SlotClass::Lang),
        (0.0, SlotRole::Space, SlotClass::Space),
        (2.25, SlotRole::Accent, SlotClass::Return),
    ]
    .into_iter()
    .enumerate()
    {
        let mut s = slot(3, col as u8, units, RowAlign::Justified);
        (s.role, s.class) = (role, class);
        slots.push(s);
    }
    LayoutInput {
        host: None,
        view_w,
        avail_h: 400.0,
        scale: 3.0,
        text_scale: 1.0,
        height_pref: 1.0,
        safe_left: 0.0,
        safe_right: 0.0,
        safe_bottom: 0.0,
        page_id: 0,
        idiom: Idiom::Phone,
        deck_plan: DeckPlan::Default,
        rows: 4,
        base_rows: 4,
        reference_columns: 10,
        flags: FLAG_MIMIMO | FLAG_MOMO,
        slots,
    }
}

fn solve(input: &LayoutInput, theme: &LayoutTheme) -> meowpuut_kdl::layout::Layout {
    resolve(&input.encode(), theme).expect("resolves")
}

fn place(slot: u16, cx: f32, cy: f32, w: f32, h: f32, angle: f32, z: u16) -> KeyPlace {
    KeyPlace { slot, cx, cy, w, h, angle, z, hit: None, legend_follow: false, balloon_follow: false }
}

#[test]
fn mli1_round_trips_and_rejects_what_the_contract_forbids() {
    let input = letters(393.0);
    let bytes = input.encode();
    assert_eq!(LayoutInput::parse(&bytes).expect("parses"), input);
    let bad = |edit: &dyn Fn(&mut Vec<u8>)| {
        let mut b = bytes.clone();
        edit(&mut b);
        LayoutInput::parse(&b)
    };
    assert_eq!(bad(&|b| b[0] = b'X'), Err(LayoutError::Magic));
    assert!(bad(&|b| b.truncate(b.len() - 1)).is_err());
    // height_pref outside 0.8–1.4 is the app's bug (§2.5).
    assert!(bad(&|b| b[32..36].copy_from_slice(&1.5f32.to_le_bytes())).is_err());
    assert!(bad(&|b| b[20..24].copy_from_slice(&f32::NAN.to_le_bytes())).is_err());
    // text_scale 0.5–3.0: the apps' 最小 (0.72) and 較小 (0.85) parse, and the bar's text follows them down.
    let small = |scale: f32| LayoutInput { text_scale: scale, ..input.clone() };
    assert!(LayoutInput::parse(&small(0.72).encode()).is_ok() && LayoutInput::parse(&small(0.85).encode()).is_ok());
    assert!(bad(&|b| b[28..32].copy_from_slice(&0.4f32.to_le_bytes())).is_err());
    assert!(bad(&|b| b[28..32].copy_from_slice(&3.5f32.to_le_bytes())).is_err());
    let theme = LayoutTheme::default();
    let font = |scale: f32| solve(&small(scale), &theme).cell_plan.expect("cell plan").font;
    assert!(font(0.72) < font(0.85) && font(0.85) < font(1.0), "{} {} {}", font(0.72), font(0.85), font(1.0));
    // A reserved byte that is not zero.
    assert!(bad(&|b| b[56 + 6] = 1).is_err());
    // Slots must run row-major without gaps: swap two columns.
    assert!(bad(&|b| b[56 + 12 + 1] = 5).is_err());
}

#[test]
fn mly1_reads_back_exactly_and_refuses_damage() {
    let input = letters(393.0);
    let mut solved = solve(&input, &LayoutTheme::default());
    let bytes = mly::encode(&solved);
    solved.cell_plan = None;
    solved.input = None;
    solved.domain = None;
    assert_eq!(mly::decode(&bytes).expect("decodes"), solved);
    assert_eq!(&bytes[..4], b"MLY1");
    assert_eq!(bytes.len() % 4, 0);
    assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize, bytes.len());
    let hurt = |at: usize, v: &[u8]| {
        let mut b = bytes.clone();
        b[at..at + v.len()].copy_from_slice(v);
        mly::decode(&b)
    };
    assert!(hurt(0, b"MLX1").is_err());
    assert!(hurt(6, &407u16.to_le_bytes()).is_err());
    assert!(hurt(16, &0u64.to_le_bytes()).is_err());
    assert!(hurt(28, &f32::INFINITY.to_le_bytes()).is_err());
    // off_polys pointing into the header.
    assert!(hurt(372, &8u32.to_le_bytes()).is_err());
    assert!(mly::decode(&bytes[..bytes.len() - 4]).is_err());
}

#[test]
fn the_default_grid_is_a_gapless_tile_that_a_validator_accepts() {
    let input = letters(393.0);
    let l = solve(&input, &LayoutTheme::default());
    assert_eq!(l.hit_mode, HitMode::Tile);
    assert_eq!(l.row_count, 4);
    assert_eq!(l.row_centers().len(), 4);
    assert!(l.keys.iter().all(|k| k.angle == 0.0 && k.flags & KEY_COVERED == 0 && k.poly == 0xFFFF));
    // The seams are bit-exact: every right edge is the next key's left edge, in `f32`, row by row.
    for pair in l.keys.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if (a.cy - b.cy).abs() < 1.0 {
            assert_eq!(a.aabb[0] + a.aabb[2], b.aabb[0], "slots {} / {}", a.slot, b.slot);
        }
    }
    let findings = validate(&l, &input);
    assert!(findings.is_empty(), "{findings:?}");
}

#[test]
fn rotated_keys_hit_in_their_own_frame_and_the_higher_z_takes_the_overlap() {
    let input = letters(393.0);
    let theme = LayoutTheme {
        places: vec![
            // Slot 0 turned 30° about its centre, under slot 1 (z 1) which overlaps its right half.
            place(0, 100.0, 150.0, 40.0, 50.0, 30f32.to_radians(), 1),
            place(1, 125.0, 150.0, 40.0, 50.0, 0.0, 2),
        ],
        ..LayoutTheme::default()
    };
    let l = solve(&input, &theme);
    assert_eq!(l.hit_mode, HitMode::Poly);
    assert!(l.keys[0].flags & KEY_COVERED != 0, "W-LAY-016: slot 0 is drawn under slot 1");
    assert!(l.keys[1].flags & KEY_COVERED == 0);
    // Inside both: the upper key wins (the §4 step-3 subtraction), the lower keeps only what is left.
    assert_eq!(hit_key(&l, 120.0, 150.0), Some(1));
    assert_eq!(hit_key(&l, 90.0, 150.0), Some(0));
    // A point only a rotated rectangle holds: the lower-left corner of the unrotated frame is outside once turned.
    let (cx, cy, hw, hh) = (100.0f32, 150.0f32, 23.0f32, 28.0f32);
    let (s, c) = 30f32.to_radians().sin_cos();
    // The turned corner (local −hw, −hh) is inside; the AABB's own corner is not necessarily.
    let corner = (cx + c * (-hw + 1.0) - s * (-hh + 1.0), cy + s * (-hw + 1.0) + c * (-hh + 1.0));
    assert_eq!(hit_key(&l, corner.0, corner.1), Some(0));
    let aabb = l.keys[0].aabb;
    assert!(aabb[2] > 46.0 && aabb[3] > 56.0, "the AABB of a turned box is larger than the box: {aabb:?}");
}

#[test]
fn a_custom_hit_polygon_may_be_concave_and_nearest_covers_an_8_pt_halo() {
    let input = letters(393.0);
    // An L: the bottom bar and the left bar of a 40 × 40 square (local coordinates).
    let l_shape = vec![[-20.0, -20.0], [-5.0, -20.0], [-5.0, 5.0], [20.0, 5.0], [20.0, 20.0], [-20.0, 20.0]];
    let theme = LayoutTheme {
        places: vec![KeyPlace { hit: Some(l_shape), ..place(0, 100.0, 95.0, 40.0, 40.0, 0.0, 1) }],
        ..LayoutTheme::default()
    };
    let l = solve(&input, &theme);
    assert_eq!(l.polys.len(), 1);
    assert_eq!(hit_key(&l, 90.0, 85.0), Some(0), "inside the left bar");
    assert_eq!(hit_key(&l, 110.0, 110.0), Some(0), "inside the bottom bar");
    // The notch (local 10, −10) is not the polygon's: the grid key beneath it answers.
    assert_ne!(hit_key(&l, 110.0, 85.0), Some(0));
    // Above the keys area nothing holds the point: 5 pt above the polygon's top edge the key is the nearest and
    // answers; 15 pt above it, nothing does.
    assert_eq!(hit_key(&l, 88.0, 70.0), Some(0));
    assert_eq!(hit_key(&l, 88.0, 60.0), None);
    // The bytes the app reads give the same answer at every 0.5 pt point (T-14 on the poly path).
    let read = mly::decode(&mly::encode(&l)).expect("decodes");
    let [tx, ty, tw, th] = l.touchable;
    let mut points = 0u32;
    let mut y = ty;
    while y < ty + th {
        let mut x = tx;
        while x < tx + tw {
            assert_eq!(hit_key(&l, x, y), hit_key(&read, x, y), "({x}, {y})");
            points += 1;
            x += 0.5;
        }
        y += 0.5;
    }
    assert!(points > 100_000);
}

#[test]
fn the_validator_blocks_keys_that_cannot_be_hit_are_too_small_or_overlap() {
    let input = letters(393.0);
    // Too small: slot 3 is 16 × 20 pt, under the 28 × 36 a character key needs.
    let small = LayoutTheme { places: vec![place(3, 150.0, 150.0, 16.0, 20.0, 0.0, 0)], ..LayoutTheme::default() };
    let l = solve(&input, &small);
    let codes = |f: &[meowpuut_kdl::layout::check::Finding], c| f.iter().filter(|x| x.code == c).map(|x| x.slot).collect::<Vec<_>>();
    let f = validate(&l, &input);
    assert!(codes(&f, LayoutCode::E004).contains(&Some(3)), "{f:?}");
    // Same z, hit areas overlapping: two 40-pt keys 20 pt apart.
    let overlap = LayoutTheme {
        places: vec![place(0, 100.0, 150.0, 40.0, 50.0, 0.0, 0), place(1, 120.0, 150.0, 40.0, 50.0, 0.0, 0)],
        ..LayoutTheme::default()
    };
    let l = solve(&input, &overlap);
    assert!(codes(&validate(&l, &input), LayoutCode::E002).contains(&Some(0)));
    // Unreachable: slot 0 sits entirely under a bigger key of higher z, so its own hit area is subtracted away.
    let buried = LayoutTheme {
        places: vec![place(0, 100.0, 150.0, 30.0, 40.0, 0.0, 0), place(1, 100.0, 150.0, 80.0, 90.0, 0.0, 1)],
        ..LayoutTheme::default()
    };
    let l = solve(&input, &buried);
    let f = validate(&l, &input);
    assert!(codes(&f, LayoutCode::E005).contains(&Some(0)), "{f:?}");
    assert!(codes(&f, LayoutCode::W016).contains(&Some(0)));
    // A key pushed out of the view.
    let out = LayoutTheme { places: vec![place(9, 392.0, 150.0, 40.0, 50.0, 0.0, 0)], ..LayoutTheme::default() };
    let l = solve(&input, &out);
    assert!(codes(&validate(&l, &input), LayoutCode::E003).contains(&Some(9)));
}

#[test]
fn heights_are_80_to_140_percent_and_only_at_the_top_level() {
    let rule = |n, min, max| Heights { ime: HeightRule { n, min, max }, ..Heights::default() };
    assert!(rule(104.0, 90.0, 130.0).check().is_ok());
    assert!(rule(100.0, 80.0, 140.0).check().is_ok());
    for bad in [rule(79.0, 79.0, 100.0), rule(100.0, 80.0, 141.0), rule(85.0, 90.0, 100.0), rule(135.0, 80.0, 130.0)] {
        assert_eq!(bad.check(), Err(LayoutCode::E015), "{bad:?}");
    }
    let in_for = Heights { in_for_block: true, ..Heights::default() };
    assert_eq!(in_for.check(), Err(LayoutCode::E015));
    let nine = Heights { nine_key: Some(HeightRule { n: 60.0, min: 60.0, max: 60.0 }), ..Heights::default() };
    assert_eq!(nine.check(), Err(LayoutCode::E015));

    // Resolve: the user's preference scales the wanted height and the theme's range clamps it.
    let mut input = letters(393.0);
    input.avail_h = 600.0;
    let base = solve(&input, &LayoutTheme::default());
    input.height_pref = 1.2;
    let tall = solve(&input, &LayoutTheme::default());
    assert!((tall.wanted_h / base.wanted_h - 1.2).abs() < 1e-4);
    input.height_pref = 1.4;
    let capped = solve(&input, &LayoutTheme { heights: rule(100.0, 80.0, 110.0), ..LayoutTheme::default() });
    assert!((capped.wanted_h / base.wanted_h - 1.1).abs() < 1e-4, "the theme's max wins over the preference");
    // The same page's other forms follow `height:` unless they have their own.
    let own = Heights { float: Some(HeightRule { n: 92.0, min: 85.0, max: 110.0 }), ..Heights::default() };
    let mut float = letters(320.0);
    float.idiom = Idiom::Float;
    float.avail_h = 600.0;
    let ime = solve(&LayoutInput { idiom: Idiom::Phone, ..float.clone() }, &LayoutTheme { heights: own, ..LayoutTheme::default() });
    let flt = solve(&float, &LayoutTheme { heights: own, ..LayoutTheme::default() });
    assert!((flt.wanted_h / ime.wanted_h - 0.92).abs() < 1e-3);
    // A theme whose heights are invalid is not trusted: the page falls back to the plain grid.
    let broken = solve(&letters(393.0), &LayoutTheme { heights: rule(150.0, 80.0, 160.0), ..LayoutTheme::default() });
    assert!(broken.flags & LAYOUT_GRID_FALLBACK != 0);
    // The system gives less than wanted: fitted into what there is, and said so.
    let mut short = letters(393.0);
    short.avail_h = 250.0;
    let l = solve(&short, &LayoutTheme::default());
    assert!(l.flags & LAYOUT_HEIGHT_SHRUNK != 0);
    assert!((l.deck[1] + l.deck[3] - 250.0).abs() < 1e-3);
}

#[test]
fn the_chevron_and_region1_are_core_data_and_the_cats_sit_in_the_bar() {
    let input = letters(393.0);
    let l = solve(&input, &LayoutTheme::default());
    assert!(l.chevron.present());
    // Tucked left of 莫莫's chin, inside the glass, hit area reaching down to the keys.
    assert!(l.chevron.cx + l.chevron.w / 2.0 <= l.bar[0] + l.bar[2]);
    assert!(l.chevron.cy + l.chevron.hit[3] <= l.deck[1] + 0.01);
    assert_eq!(hit_item(&l, l.chevron.cx, l.chevron.cy), Some(0));
    assert_eq!(hit_item(&l, 5.0, 5.0), None);
    let r1 = l.region1();
    assert!(r1[0] <= l.bar[0] && r1[1] <= l.bar[1] && r1[0] + r1[2] >= l.bar[0] + l.bar[2]);
    assert!(l.cats[0].flags & 1 != 0 && l.cats[1].flags & 1 != 0);
    // The cats take part in the union: 莫莫's top is above the glass.
    assert!(r1[1] < l.bar[1] - 1.0, "{r1:?} vs bar {:?}", l.bar);
    // No cats: no cat items, the chevron keeps to the glass's trailing end.
    let mut plain = letters(393.0);
    plain.flags = 0;
    let p = solve(&plain, &LayoutTheme::default());
    assert!(p.cats.iter().all(|c| c.flags & 1 == 0));
    assert!(p.chevron.cx > l.chevron.cx);
    // A theme without cats at all.
    let hidden = solve(&input, &LayoutTheme { seating: None, ..LayoutTheme::default() });
    assert!(hidden.cats.iter().all(|c| c.flags & 1 == 0));
    // The sensitive-field flag asks for the plain grid.
    let mut sensitive = letters(393.0);
    sensitive.flags |= 1;
    let s = solve(&sensitive, &LayoutTheme { places: vec![place(0, 50.0, 150.0, 40.0, 50.0, 0.5, 3)], ..LayoutTheme::default() });
    assert_eq!(s.hit_mode, HitMode::Tile);
}

#[test]
fn candidate_cells_flow_along_the_bar_scroll_and_pin() {
    let input = letters(393.0);
    let mut cache = LayoutCache::default();
    let theme = LayoutTheme { cell_plate: true, ..LayoutTheme::default() };
    let l = cache.resolve(&input.encode(), &theme).expect("resolves");
    let cell = |kind, flags, em| CellIn { kind, flags, natural_em: em };
    let request = CellRequest {
        surface: 0,
        text_scale: 0.0,
        cells: vec![
            cell(CellKind::Cand, 1, 2.0),
            cell(CellKind::Cand, 0, 1.0),
            cell(CellKind::Cand, 0, 40.0),
            cell(CellKind::Status, 16, 4.0),
            cell(CellKind::Cand, 0, 3.0),
        ],
    };
    let cells = cache.cells(l.layout_id, &request.encode(), &theme).expect("lays out");
    assert_eq!(cells.cells.len(), 5);
    // Every cell sits 4 pt after the one before; none is wider than 70 % of the row (min 60).
    let c = &cells.cells;
    for pair in c.windows(2) {
        assert!((pair[1].cx - pair[1].w / 2.0 - (pair[0].cx + pair[0].w / 2.0) - 4.0).abs() < 1e-3);
    }
    let row_w = cells.track_len;
    assert!(c[2].w <= (row_w * 0.7).max(60.0) + 1e-3 && c[2].w > c[1].w);
    assert!((c[2].text_max_w - (c[2].w - 18.0)).abs() < 1e-3);
    // The selected cell does not move the others; only the unselected ones get the plate style.
    assert_eq!(c[0].style, 0xFFFF);
    assert_eq!(c[1].style, 0);
    // Scroll: cells slide, the pinned one stays, the origin is the bar's.
    let at0 = cells.cell_at(1, 0.0).unwrap();
    let at50 = cells.cell_at(1, 50.0).unwrap();
    assert!((at0[0] - at50[0] - 50.0).abs() < 1e-3);
    assert_eq!(cells.cell_at(3, 0.0).unwrap(), cells.cell_at(3, 80.0).unwrap());
    assert!((at0[0] - (l.bar[0] + c[1].cx)).abs() < 1e-3 && (at0[1] - (l.bar[1] + c[1].cy)).abs() < 1e-3);
    assert_eq!(cells.hit(at0[0], at0[1], 0.0), Some(1));
    assert_eq!(cells.hit(at0[0] - 50.0, at0[1], 50.0), Some(1));
    // The bytes read back to the same cells.
    let back = Cells::decode(&cells.encode(), cells.origin).expect("decodes");
    let mut want = (*cells).clone();
    want.kinds.clear();
    assert_eq!(back, want);
}

#[test]
fn the_cache_keeps_two_pages_answers_stale_ids_and_lets_go() {
    let mut cache = LayoutCache::default();
    let theme = LayoutTheme::default();
    let a = cache.resolve(&letters(393.0).encode(), &theme).unwrap();
    let again = cache.resolve(&letters(393.0).encode(), &theme).unwrap();
    assert!(std::sync::Arc::ptr_eq(&a, &again), "the same request is solved once");
    let b = cache.resolve(&letters(375.0).encode(), &theme).unwrap();
    let c = cache.resolve(&letters(360.0).encode(), &theme).unwrap();
    assert_eq!(cache.len().0, 2);
    assert_eq!(cache.layout(a.layout_id).err(), Some(LayoutError::Stale), "the oldest was evicted");
    assert!(cache.layout(b.layout_id).is_ok() && cache.layout(c.layout_id).is_ok());
    assert_eq!(LayoutError::Stale.code(), -30);
    assert_eq!(LayoutError::Magic.code(), -34);
    let req = CellRequest { surface: 0, text_scale: 0.0, cells: vec![CellIn { kind: CellKind::Cand, flags: 0, natural_em: 2.0 }] };
    assert_eq!(cache.cells(a.layout_id, &req.encode(), &theme).err(), Some(LayoutError::Stale));
    cache.cells(c.layout_id, &req.encode(), &theme).unwrap();
    assert_eq!(cache.len(), (2, 1));
    cache.release();
    assert_eq!(cache.len(), (0, 0));
    // The next resolve builds the same bytes again (the id is a function of the request, not of the cache).
    let d = cache.resolve(&letters(360.0).encode(), &theme).unwrap();
    assert_eq!(d.layout_id, c.layout_id);
    assert_eq!(mly::encode(&d), mly::encode(&c));
}

#[test]
fn edge_seated_cats_move_the_glass_and_declare_their_tail() {
    let input = letters(393.0);
    let edge = solve(&input, &LayoutTheme { seating: Some(CatSeating::Edges), rim: 0.16, ..LayoutTheme::default() });
    let perched = solve(&input, &LayoutTheme { rim: 0.16, ..LayoutTheme::default() });
    assert!(edge.bar[0] > perched.bar[0], "the glass starts inside 米米莫");
    assert!(edge.wanted_h > perched.wanted_h);
    assert!(edge.glass_band[1] > edge.bar[1], "the rim takes the top of the glass band");
}

/// The chevron the theme draws is the one `MLY1` hit-tests: with a solved page in `LayoutState` the builder reads it
/// from there instead of recomputing it under 莫莫's chin.
#[test]
fn the_builder_draws_the_chevron_where_mly1_puts_it() {
    use meowpuut_kdl::builder::{build_keyboard, LayoutState, ThemeSource};
    use meowpuut_script::drawlist::{OpIter, OP_ICON};
    let solved = std::sync::Arc::new(solve(&letters(393.0), &LayoutTheme::default()));
    let base = LayoutState {
        view_w: 393.0,
        view_h: solved.touchable[3],
        bar_x: solved.bar[0],
        bar_y: solved.bar[1],
        bar_w: solved.bar[2],
        bar_h: solved.bar[3],
        ..LayoutState::default()
    };
    let icon_at = |l: &LayoutState| {
        let mdl = build_keyboard(ThemeSource::Builtin("current"), l).expect("builds");
        let (_, ops) = OpIter::new_checked(&mdl, 1 << 20, u16::MAX).expect("valid");
        let op = ops.filter(|op| op.opcode == OP_ICON && op.payload[..2] == 0x87u16.to_le_bytes()).next().expect("the chevron");
        let f = |at: usize| f32::from_le_bytes(op.payload[at..at + 4].try_into().unwrap());
        (f(4), f(8))
    };
    let (legacy_x, legacy_y) = icon_at(&base);
    let (x, y) = icon_at(&LayoutState { geometry: Some(solved.clone()), ..base.clone() });
    assert!((x - solved.chevron.cx).abs() < 1e-3 && (y - solved.chevron.cy).abs() < 1e-3, "({x}, {y}) vs {:?}", solved.chevron);
    // Core's own recompute under 莫莫's chin and the apps' number are the same place (to half a point)…
    assert!((legacy_x - x).abs() < 0.5 && (legacy_y - y).abs() < 0.5, "legacy ({legacy_x}, {legacy_y}) vs ({x}, {y})");
    // …and what `MLY1` says is what is drawn: move it and the icon moves with it.
    let mut moved = (*solved).clone();
    moved.chevron.cx += 10.0;
    moved.chevron.cy -= 3.0;
    let (mx, my) = icon_at(&LayoutState { geometry: Some(std::sync::Arc::new(moved)), ..base });
    assert!((mx - (x + 10.0)).abs() < 1e-3 && (my - (y - 3.0)).abs() < 1e-3, "({mx}, {my})");
}

/// #EA76 (白日夢核) and #1978 (雨後貓池) on an Android phone, idle bar: both are `cats: perched` with `bar: float 94%`. The
/// host moves its expand key to the end of the solved glass and sets 「注音 · 繁體」 right-aligned 6 pt before it
/// (`CandidateRegionLayout.withGlass`); a build from the host's layout has no `geometry`, and Core drew its chevron
/// under 莫莫's chin instead, over the end of the label. It is drawn at the key the host sends (`chevron_at`).
#[test]
fn the_chevron_sits_on_the_hosts_expand_key_clear_of_the_mode_label() {
    use meowpuut_kdl::builder::{build_keyboard, CandidateItem, LayoutState, ThemeSource};
    use meowpuut_script::ParamOverrides;
    use meowpuut_kdl::layout::spec::LayoutSpec;
    use meowpuut_script::drawlist::{OpIter, OP_ICON};
    const DAYDREAM: &str = include_str!("fixtures/treasure/daydream_pool.meow");
    const RAIN_POND: &str = include_str!("../../../skins/showcase/rain_pond.meow");
    // Android `Idiom.PHONE` at 411 dp: s = width / 393.
    let view_w = 411.0f32;
    let s = view_w / 393.0;
    let theme = LayoutTheme { spec: Some(LayoutSpec::parse("bar: float 94%").expect("parses")), ..LayoutTheme::default() };
    let solved = solve(&letters(view_w), &theme);
    let [gx, gy, gw, gh] = solved.bar;
    // `withGlass`: the 34 s key sits 6 s in from the glass's end, as high off the glass's middle as on the host's glass.
    let key_w = 34.0 * s;
    let key_left = gx + gw - 6.0 * s - key_w;
    let key = (key_left + key_w / 2.0, gy + gh / 2.0 + 2.0 * s);
    // The status cell (13 s type): right-aligned 6 pt before the row's end, which is the key's left edge.
    let (label_w, pill) = (80.0, (gh * 0.70).round());
    let label = [key_left - 6.0 - label_w, gy + (gh - pill) / 2.0, label_w, pill];
    let base = LayoutState {
        view_w,
        view_h: solved.touchable[3],
        scale: 2.625,
        bar_x: gx,
        bar_y: gy,
        bar_w: gw,
        bar_h: gh,
        candidates: vec![CandidateItem { text: "注音 · 繁體".into(), x: label[0], y: label[1], w: label[2], h: label[3], selected: false, secondary: true }],
        ..LayoutState::default()
    };
    // The chevron glyph (`CandidateRegionLayout.chevronGlyph`, 17.5 x 10.5 pt) about the icon's centre.
    let glyph = |l: &LayoutState, source: &str| {
        let mdl = build_keyboard(ThemeSource::Meow { source, params: &ParamOverrides::default() }, l).expect("builds");
        let (_, mut ops) = OpIter::new_checked(&mdl, 1 << 22, u16::MAX).expect("valid");
        let op = ops.find(|op| op.opcode == OP_ICON && op.payload[..2] == 0x87u16.to_le_bytes()).expect("the chevron");
        let f = |at: usize| f32::from_le_bytes(op.payload[at..at + 4].try_into().unwrap());
        [f(4) - 8.75, f(8) - 5.25, 17.5, 10.5]
    };
    let overlaps = |a: [f32; 4], b: [f32; 4]| a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3];
    for (name, source) in [("#EA76", DAYDREAM), ("#1978", RAIN_POND)] {
        assert!(overlaps(glyph(&base, source), label), "{name}: without the host's key the chevron is the old one, over the label");
        let drawn = glyph(&LayoutState { chevron_at: Some(key), ..base.clone() }, source);
        assert!((drawn[0] + 8.75 - key.0).abs() < 1e-3 && (drawn[1] + 5.25 - key.1).abs() < 1e-3, "{name}: {drawn:?} vs {key:?}");
        assert!(!overlaps(drawn, label), "{name}: chevron {drawn:?} over the label {label:?}");
    }
}

/// The host's candidate row scrolls under its end, where the expand key begins: the cell that runs past it is cut there.
/// Without the cut 白日夢核's last candidate lay under the chevron. The cells before it draw as they always did.
#[test]
fn a_candidate_past_the_rows_end_is_cut_before_the_chevron() {
    use meowpuut_kdl::builder::{build_keyboard, CandidateItem, LayoutState, ThemeSource};
    use meowpuut_script::drawlist::{OpIter, OP_CLIP, OP_POP, OP_TEXT};
    use meowpuut_script::ParamOverrides;
    const DAYDREAM: &str = include_str!("fixtures/treasure/daydream_pool.meow");
    let cell = |text: &str, x: f32| CandidateItem { text: text.into(), x, y: 50.0, w: 40.0, h: 32.0, selected: false, secondary: false };
    let layout = LayoutState {
        view_w: 402.0,
        view_h: 300.0,
        bar_x: 4.0,
        bar_y: 42.0,
        bar_w: 394.0,
        bar_h: 46.0,
        chevron_at: Some((342.0, 67.0)),
        candidates: vec![cell("陰", 262.0), cell("夕", 306.0)],
        ..LayoutState::default()
    };
    let mdl = build_keyboard(ThemeSource::Meow { source: DAYDREAM, params: &ParamOverrides::default() }, &layout).expect("builds");
    let (_, ops) = OpIter::new_checked(&mdl, 1 << 22, u16::MAX).expect("valid");
    let ops: Vec<_> = ops.collect();
    let clip = ops.iter().position(|op| op.opcode == OP_CLIP && op.payload[8..12] == 325.0f32.to_le_bytes()).expect("the row's end cuts the last cell");
    assert_eq!(ops[clip + 1..].iter().map(|op| op.opcode).take_while(|op| *op != OP_POP).filter(|op| *op == OP_TEXT).count(), 1, "only the last cell is cut");
}

fn codes_of(f: &[meowpuut_kdl::layout::check::Finding], c: LayoutCode) -> Vec<Option<u16>> {
    f.iter().filter(|x| x.code == c).map(|x| x.slot).collect()
}

/// D4 / W-LAY-016: the size rule is measured on what a key answers once the keys above it are taken away.
#[test]
fn e004_measures_the_hit_area_left_after_the_keys_above() {
    let input = letters(393.0);
    // Slot 0 is 40 × 50 (hit 46 × 56); slot 1 above it covers all but a 15 pt strip of its left side.
    let theme = LayoutTheme {
        places: vec![place(0, 100.0, 150.0, 40.0, 50.0, 0.0, 1), place(1, 115.0, 150.0, 40.0, 50.0, 0.0, 2)],
        ..LayoutTheme::default()
    };
    let l = solve(&input, &theme);
    let f = validate(&l, &input);
    assert!(codes_of(&f, LayoutCode::E004).contains(&Some(0)), "a 15 pt strip is under 28 × 36: {f:?}");
    assert!(!codes_of(&f, LayoutCode::E004).contains(&Some(1)));
    // Moved apart so that most of slot 0 stays its own, the same pair passes.
    let apart = LayoutTheme {
        places: vec![place(0, 100.0, 150.0, 40.0, 50.0, 0.0, 1), place(1, 170.0, 150.0, 40.0, 50.0, 0.0, 2)],
        ..LayoutTheme::default()
    };
    let l = solve(&input, &apart);
    assert!(!codes_of(&validate(&l, &input), LayoutCode::E004).contains(&Some(0)));
}

#[test]
fn e002_counts_overlap_depth_not_shared_cells() {
    let input = letters(393.0);
    // Hit areas grow 3 pt past what is drawn: boxes 5.5 pt apart overlap by 0.5 pt, boxes 5 pt apart by 1 pt.
    let apart = |gap: f32| LayoutTheme {
        places: vec![place(0, 100.0, 150.0, 40.0, 50.0, 0.0, 1), place(1, 140.0 + gap, 150.0, 40.0, 50.0, 0.0, 1)],
        ..LayoutTheme::default()
    };
    let hits = |gap: f32| codes_of(&validate(&solve(&input, &apart(gap)), &input), LayoutCode::E002);
    assert!(hits(5.5).is_empty(), "0.5 pt of overlap is allowed");
    assert!(hits(5.0).contains(&Some(0)), "1 pt of overlap is not");
    assert!(hits(6.0).is_empty());
}

#[test]
fn e005_reaches_keys_outside_the_keys_area() {
    let input = letters(393.0);
    // Slot 9 moved up over the bar: it answers there (§4 covers the whole touchable rectangle).
    let theme = LayoutTheme { places: vec![place(9, 300.0, 40.0, 40.0, 50.0, 0.0, 1)], ..LayoutTheme::default() };
    let l = solve(&input, &theme);
    assert_eq!(hit_key(&l, 300.0, 40.0), Some(9));
    let f = validate(&l, &input);
    assert!(!codes_of(&f, LayoutCode::E005).contains(&Some(9)), "{f:?}");
}

#[test]
fn a_hit_polygon_off_the_key_centre_still_round_trips_and_a_bad_one_falls_back() {
    let input = letters(393.0);
    // Entirely above the centre: the bound the wire carries still holds the centre.
    let above = vec![[-20.0, -40.0], [20.0, -40.0], [20.0, -5.0], [-20.0, -5.0]];
    let theme = LayoutTheme { places: vec![KeyPlace { hit: Some(above), ..place(0, 100.0, 150.0, 40.0, 50.0, 0.0, 1) }], ..LayoutTheme::default() };
    let l = solve(&input, &theme);
    let read = mly::decode(&mly::encode(&l)).expect("decodes");
    assert!(read.keys[0].hit[3] > 0.0 && read.keys[0].hit[1] < -39.0);
    assert_eq!(hit_key(&read, 100.0, 125.0), Some(0));
    assert_ne!(hit_key(&read, 100.0, 160.0), Some(0), "below the centre the polygon is not there");
    // Two vertices is not an outline: the page falls back to the plain grid and says so.
    let bad = LayoutTheme {
        places: vec![KeyPlace { hit: Some(vec![[0.0, 0.0], [1.0, 1.0]]), ..place(0, 100.0, 150.0, 40.0, 50.0, 0.0, 1) }],
        ..LayoutTheme::default()
    };
    let l = solve(&input, &bad);
    assert!(l.flags & LAYOUT_GRID_FALLBACK != 0 && l.hit_mode == HitMode::Tile);
    assert!(bad.check().is_err());
}

#[test]
fn region1_takes_the_cats_canvas_not_a_square() {
    let input = letters(393.0);
    let l = solve(&input, &LayoutTheme::default());
    let r = l.region1();
    let momo = l.cats[1];
    // The union reaches at least half a canvas-width (the widest canvas) either side of the cat's centre.
    assert!(r[0] <= momo.cx - momo.size * 0.5 && r[0] + r[2] >= momo.cx + momo.size * 0.77, "{r:?} vs {momo:?}");
}

/// LAYOUT §9: a short height gives up the row gap first, then the key height (down to 30 pt), and only then the cats.
#[test]
fn a_short_height_squeezes_the_gap_then_the_keys_then_hides_the_cats() {
    let at = |avail: f32| {
        let mut i = letters(393.0);
        i.avail_h = avail;
        solve(&i, &LayoutTheme::default())
    };
    let full = at(400.0);
    let key_h = |l: &meowpuut_kdl::layout::Layout| l.keys[0].h;
    let gap = |l: &meowpuut_kdl::layout::Layout| l.keys[10].cy - l.keys[0].cy - l.keys[0].h;
    // A little short (10 pt): only the row gaps give.
    let a = at(full.wanted_h - 10.0);
    assert!(a.flags & LAYOUT_HEIGHT_SHRUNK != 0 && key_h(&a) == key_h(&full) && gap(&a) < gap(&full));
    assert!(a.cats[1].flags & 1 != 0, "the cats stay");
    // Shorter: the gaps are at their 4 pt floor and the keys come down, but not below 30 pt.
    let b = at(full.wanted_h - 24.0);
    assert!((gap(&b) - 4.0).abs() < 1e-3 && key_h(&b) < key_h(&full) && key_h(&b) >= 30.0, "gap {} key {}", gap(&b), key_h(&b));
    assert!(b.cats[1].flags & 1 != 0);
    // Shorter still: the gaps and keys are at their floors and the cats are tucked away, which gives their bar's height back.
    let c = at(full.wanted_h - 80.0);
    assert!(c.flags & meowpuut_kdl::layout::LAYOUT_CATS_TUCKED != 0 && c.cats.iter().all(|k| k.flags & 1 == 0));
    // On a phone the gap and key floors already absorb 24 % of the height, more than the 20 % a theme may give up
    // (min 80 %), so the cats only go once the page is below `min_h` and falls back as well.
    assert!(c.flags & LAYOUT_GRID_FALLBACK != 0 && key_h(&c) >= 30.0, "key {}", key_h(&c));
    // Far too short: the plain grid, keys never thinner than 30 pt.
    let d = at(full.min_h - 40.0);
    assert!(d.flags & LAYOUT_GRID_FALLBACK != 0 && key_h(&d) >= 30.0, "key {}", key_h(&d));
}

#[test]
fn a_zero_height_threshold_still_checks_the_width_of_what_is_left() {
    // A 100 pt space under a key that covers all but a 20 pt strip of it: width 96 is not there any more.
    let mut input = letters(393.0);
    // Slot 30 is the space key (row 3, col 2).
    assert_eq!(input.slots[30].class, SlotClass::Space);
    input.slots[30].required = false;
    let theme = LayoutTheme {
        places: vec![place(30, 150.0, 200.0, 100.0, 40.0, 0.0, 1), place(0, 220.0, 200.0, 100.0, 60.0, 0.0, 2)],
        ..LayoutTheme::default()
    };
    let l = solve(&input, &theme);
    let f = validate(&l, &input);
    assert!(codes_of(&f, LayoutCode::E004).contains(&Some(30)), "{f:?}");
    // Uncovered, the same 100 pt space passes the width.
    let alone = LayoutTheme { places: vec![place(30, 150.0, 200.0, 100.0, 40.0, 0.0, 1)], ..LayoutTheme::default() };
    assert!(!codes_of(&validate(&solve(&input, &alone), &input), LayoutCode::E004).contains(&Some(30)));
}

#[test]
fn e002_measures_the_real_depth_of_turned_keys() {
    let input = letters(393.0);
    let turned = |gap: f32| LayoutTheme {
        places: vec![place(0, 100.0, 150.0, 40.0, 50.0, 45f32.to_radians(), 1), place(1, 100.0 + 40.0 * 0.0 + 6.0 + 3.0 * 2.0 + gap + 52.0, 150.0, 40.0, 50.0, 45f32.to_radians(), 1)],
        ..LayoutTheme::default()
    };
    // Two 45° keys: the depth is the true penetration, not the long side of the shared cells.
    let depth_of = |gap: f32| {
        validate(&solve(&input, &turned(gap)), &input)
            .iter()
            .find(|f| f.code == LayoutCode::E002)
            .map(|f| f.detail.split("by ").nth(1).unwrap().trim_end_matches(" pt").parse::<f32>().unwrap())
    };
    // Slide the second key until the first contact: a sliver of overlap must read as a sliver.
    let mut sliver = None;
    for tenth in 0..60 {
        let gap = tenth as f32 * 0.1;
        if let Some(d) = depth_of(gap) {
            if d <= 3.0 {
                sliver = Some((gap, d));
                break;
            }
        }
    }
    let (_, d) = sliver.expect("a sliver of overlap exists as the keys slide");
    assert!(d <= 3.0, "depth {d} pt is a small overlap, not the length of the shared cells");
}

#[test]
fn e014_a_cat_over_a_key_or_outside_the_view() {
    use meowpuut_kdl::layout::spec::LayoutSpec;
    let input = letters(393.0);
    let with = |rules: &str| {
        let theme = LayoutTheme { spec: Some(LayoutSpec::parse(rules).unwrap()), ..LayoutTheme::default() };
        validate(&solve(&input, &theme), &input)
    };
    let e014 = |f: &[meowpuut_kdl::layout::check::Finding]| codes_of(f, LayoutCode::E014);
    assert!(e014(&with("bar: line 46")).is_empty(), "the cats sit above the keys by default");
    // 莫莫 put right over the middle of the keys.
    assert!(!e014(&with("cat 莫莫: place 50% 55% 54pt")).is_empty());
    // And one put half outside the view.
    assert!(!e014(&with("cat 莫莫: place 99% 10pt 54pt")).is_empty());
    // Anchored on a key it stands on the key's top edge: clear of that key's own hit area.
    assert!(e014(&with("cat 莫莫: anchor key=0.4")).iter().all(|s| s != &Some(4)));
}

#[test]
fn the_users_glass_shape_moves_the_rim_the_page_is_solved_with() {
    let plain = letters(393.0);
    let mut cloud = letters(393.0);
    cloud.flags |= 3 << meowpuut_kdl::layout::mli::GLASS_SHIFT;
    assert_eq!(cloud.glass_override(), 3);
    let (a, b) = (solve(&plain, &LayoutTheme::default()), solve(&cloud, &LayoutTheme::default()));
    assert!((a.glass_band[1] - a.bar[1]).abs() < 1e-4, "a capsule has no rim");
    assert!((b.glass_band[1] - b.bar[1] - 0.16 * b.bar[3]).abs() < 1e-3, "the cloud's rim is 16 % of the glass");
    // The theme's own cloud gives the same page as the user's override of a capsule theme.
    let themed = solve(&plain, &LayoutTheme { rim: 0.16, ..LayoutTheme::default() });
    assert_eq!(themed.glass_band, b.glass_band);
    let read = LayoutInput::parse(&cloud.encode()).unwrap();
    assert_eq!(read.glass_override(), 3);
}

#[test]
fn a_page_with_no_cats_draws_no_cats_of_the_theme() {
    use meowpuut_kdl::builder::{build_keyboard, LayoutState, ThemeSource};
    use std::sync::Arc;
    let with = Arc::new(solve(&letters(393.0), &LayoutTheme::default()));
    let mut bare = letters(393.0);
    bare.flags = 0;
    let without = Arc::new(solve(&bare, &LayoutTheme::default()));
    let state = |g: &Arc<meowpuut_kdl::layout::Layout>| LayoutState {
        view_w: 393.0,
        view_h: g.touchable[3],
        bar_x: g.bar[0],
        bar_y: g.bar[1],
        bar_w: g.bar[2],
        bar_h: g.bar[3],
        geometry: Some(Arc::clone(g)),
        ..LayoutState::default()
    };
    let (a, b) = (build_keyboard(ThemeSource::Builtin("current"), &state(&with)).unwrap(), build_keyboard(ThemeSource::Builtin("current"), &state(&without)).unwrap());
    assert!(b.len() < a.len(), "the cats' ops are gone: {} vs {} bytes", b.len(), a.len());
}

fn bridge(input: &LayoutInput, spec: &str, flags: u32, scroll: f32, cell_count: usize) -> meowpuut_kdl::builder::LayoutState {
    use meowpuut_kdl::builder::{layout_state, BuildParams, KeyFace};
    use meowpuut_kdl::layout::spec::LayoutSpec;
    let theme = LayoutTheme { spec: Some(LayoutSpec::parse(spec).unwrap()), ..LayoutTheme::default() };
    let mut cache = LayoutCache::default();
    let l = cache.resolve(&input.encode(), &theme).unwrap();
    let cells = (cell_count > 0).then(|| {
        let req = CellRequest { surface: 0, text_scale: 0.0, cells: (0..cell_count).map(|_| CellIn { kind: CellKind::Cand, flags: 0, natural_em: 2.0 }).collect() };
        cache.cells(l.layout_id, &req.encode(), &theme).unwrap()
    });
    let texts: Vec<&str> = vec!["喵"; cell_count];
    let params = BuildParams {
        flags,
        scroll,
        popup_key: 0xFFFF,
        faces: vec![KeyFace::default(); input.slots.len()],
        cell_texts: texts,
        ..BuildParams::default()
    };
    layout_state(&l, cells.as_deref(), &params).expect("bridges")
}

#[test]
fn the_bridge_reads_the_sensitive_flag_and_carries_the_themes_cat_seats() {
    let input = letters(393.0);
    assert!(!bridge(&input, "bar: line 46", 0, 0.0, 0).sensitive);
    assert!(bridge(&input, "bar: line 46", 16, 0.0, 0).sensitive, "MKDBuildInput.flags bit4 is a sensitive field");
    // Only the cat a `cat X: place` rule seated has a seat; the other keeps the theme's arrangement.
    let state = bridge(&input, "cat 莫莫: place 50% 20pt 40pt rot 10", 0, 0.0, 0);
    assert!(state.cats[0].is_none());
    let momo = state.cats[1].expect("seat");
    assert!((momo.cx - 196.5).abs() < 1.0 && (momo.size - 40.0).abs() < 1e-3 && (momo.rot - 10f32.to_radians()).abs() < 1e-5);
    assert!(bridge(&input, "bar: line 46", 0, 0.0, 0).cats.iter().all(Option::is_none), "no rule, no seat");
}

#[test]
fn cats_are_hidden_only_when_the_request_asked_for_none_and_scale_with_the_bars_thickness() {
    let input = letters(393.0);
    // A column bar seats no cat on its bar, but the page still wants them: they find a free seat, not nothing.
    assert!(!bridge(&input, "bar: column right 60", 0, 0.0, 0).cats_hidden());
    let mut bare = letters(393.0);
    bare.flags = 0;
    assert!(bridge(&bare, "bar: line 46", 0, 0.0, 0).cats_hidden(), "the request asked for no cats");
    let column = bridge(&input, "bar: column right 60", 0, 0.0, 0);
    assert!(column.bar_thickness() <= 60.0 && column.bar_thickness() < column.bar_h, "the cats' scale follows the width of a column");
}

#[test]
fn cells_scrolled_off_the_track_are_not_drawn_and_turned_cells_keep_their_turn() {
    let input = letters(393.0);
    let arc = bridge(&input, "bar: arc 300 60deg ; cells: single", 0, 0.0, 20);
    assert!(arc.candidates.len() < 20, "cells past the arc's end have no place on it");
    assert!(arc.candidates.iter().all(|c| c.w > 0.0 && c.h > 0.0));
    assert_eq!(arc.candidate_angle.len(), arc.candidates.len());
    assert!(arc.candidate_angle.iter().any(|a| a.abs() > 0.05), "cells on an arc turn with the tangent");
    let flat = bridge(&input, "bar: line 46", 0, 0.0, 4);
    assert!(flat.candidate_angle.iter().all(|a| a.abs() < 1e-6));
}

#[test]
fn every_layout_code_blocks_or_warns_as_its_name_says() {
    assert_eq!(LayoutCode::ALL.len(), 16);
    for c in LayoutCode::ALL {
        let name = c.as_str();
        assert_eq!(c.is_error(), name.starts_with("E-LAY-"), "{name}");
        assert!(c.is_error() || name.starts_with("W-LAY-"), "{name}");
    }
    assert!(LayoutCode::E014.is_error(), "a cat over a key blocks");
    assert!(!LayoutCode::W016.is_error());
}

#[test]
fn per_cat_request_bits_a_zero_height_cat_and_anchor_cell_follow_the_request() {
    use meowpuut_kdl::layout::spec::LayoutSpec;
    let mut input = letters(393.0);
    input.flags = FLAG_MIMIMO;
    assert_eq!(bridge(&input, "bar: line 46", 0, 0.0, 0).cats_wanted(), [true, false]);
    input.flags = FLAG_MOMO;
    assert_eq!(bridge(&input, "bar: line 46", 0, 0.0, 0).cats_wanted(), [false, true]);
    assert!(LayoutSpec::parse("cat 莫莫: place 50% 20pt 0pt").is_err(), "a cat with no height has no overlap to test");
    let input = letters(393.0);
    let seat = |n: usize| bridge(&input, "cat 莫莫: anchor cell=3", 0, 0.0, n).cats[1];
    assert!(seat(5).is_some(), "the third cell exists");
    assert!(seat(2).is_none(), "cell 3 of a bar with two cells has no seat");
}

#[test]
fn anchor_cell_needs_a_cell_that_is_on_the_bar() {
    let input = letters(393.0);
    let rules = "bar: arc 300 60deg ; cells: single ; cat 莫莫: anchor cell=16";
    let state = bridge(&input, rules, 0, 0.0, 30);
    assert!(state.candidates.len() < 16, "the arc is too short for 16 cells, so the 16th is scrolled off it");
    assert!(state.cats[1].is_none(), "no seat above a cell nobody can see");
}

#[test]
fn a_column_bars_cells_scrolled_past_its_ends_are_not_on_the_page() {
    let input = letters(393.0);
    let st = bridge(&input, "bar: column right 60 ; cat 莫莫: anchor cell=16", 0, 0.0, 30);
    let bar = [st.bar_y, st.bar_y + st.bar_h];
    assert!(st.candidates.iter().all(|c| c.y + c.h > bar[0] && c.y < bar[1]), "every kept cell touches the bar");
    assert!(st.candidates.len() < 30, "the column cannot show 30 cells");
}

#[test]
fn the_expanded_panel_keeps_its_cells_below_the_bar() {
    use meowpuut_kdl::layout::mlc::{CellIn, CellKind, CellRequest};
    use meowpuut_kdl::layout::LayoutCache;
    let input = letters(393.0);
    let theme = LayoutTheme::default();
    let mut cache = LayoutCache::default();
    let l = cache.resolve(&input.encode(), &theme).unwrap();
    let req = CellRequest { surface: 1, text_scale: 0.0, cells: (0..12).map(|_| CellIn { kind: CellKind::Cand, flags: 0, natural_em: 2.0 }).collect() };
    let cells = cache.cells(l.layout_id, &req.encode(), &theme).unwrap();
    assert!(cells.panel);
    use meowpuut_kdl::builder::{layout_state, BuildParams, KeyFace};
    let params = BuildParams { popup_key: 0xFFFF, faces: vec![KeyFace::default(); input.slots.len()], cell_texts: vec!["喵"; 12], ..BuildParams::default() };
    let state = layout_state(&l, Some(&*cells), &params).expect("bridges");
    assert!(!state.candidates.is_empty(), "the panel's cells lie below the bar and are still drawn");
}

#[test]
fn the_panel_beside_a_column_bar_draws_its_cells_and_clips_to_its_own_rectangle() {
    use meowpuut_kdl::builder::{layout_state, BuildParams, KeyFace};
    use meowpuut_kdl::layout::mlc::{CellIn, CellKind, CellRequest};
    use meowpuut_kdl::layout::spec::LayoutSpec;
    let input = letters(393.0);
    let theme = LayoutTheme { spec: Some(LayoutSpec::parse("bar: column right 60").unwrap()), ..LayoutTheme::default() };
    let mut cache = LayoutCache::default();
    let l = cache.resolve(&input.encode(), &theme).unwrap();
    let mut state = |n: usize, scroll: f32| {
        let req = CellRequest { surface: 1, text_scale: 0.0, cells: (0..n).map(|_| CellIn { kind: CellKind::Cand, flags: 0, natural_em: 2.0 }).collect() };
        let cells = cache.cells(l.layout_id, &req.encode(), &theme).unwrap();
        let params = BuildParams { popup_key: 0xFFFF, scroll, faces: vec![KeyFace::default(); input.slots.len()], cell_texts: vec!["喵"; n], ..BuildParams::default() };
        layout_state(&l, Some(&*cells), &params).expect("bridges")
    };
    assert!(!state(12, 0.0).candidates.is_empty(), "the panel's x range is not the bar's");
    let [px, py, pw, ph] = l.cell_plan.as_ref().expect("plan").panel;
    let long = state(300, 2000.0);
    assert!(!long.candidates.is_empty() && long.candidates.len() < 300, "cells scrolled out of the panel are not sent");
    // The kept pill sits inside a cell that touches the panel, so allow the cell's own margin around the pill.
    assert!(long.candidates.iter().all(|c| c.x + c.w >= px - 8.0 && c.x <= px + pw + 8.0 && c.y + c.h >= py - 8.0 && c.y <= py + ph + 8.0));
}
