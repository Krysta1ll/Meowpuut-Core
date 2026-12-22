//! The validation matrix of LAYOUT.md §8 (plan §2.7, C4b): every page the app can send × widths × text scales 1 and
//! 2.2 × candidate samples 0 / 1 / 8 / 64 (long and Japanese ones among them), and last once more squeezed to the
//! theme's `min_h`. Main app only (import, save, AI output). One resolved page is checked by [`check::validate`] (the
//! 0.5 pt raster: E-LAY-002/003/004/005, W-LAY-016); this adds what needs the whole matrix or the candidate cells:
//! E-LAY-001, 006, 007, 008, 009 and W-LAY-010, 011, 012, 013.
//!
//! What a rule means here, where §8 leaves it to the implementation:
//! - **E-LAY-001**: the solved page has exactly the request's slots, each once, and a `slot=r.c` a theme names exists on
//!   some page it can be given.
//! - **E-LAY-006**: cells overlap each other, a cell leaves the bar across the track, the track is shorter than 120 pt,
//!   `cells: wrap 2` is on a track that is not a line, or the chevron / an idle item answers less than 34 × 34 pt.
//! - **E-LAY-007**: the cells' arc length does not follow the logical order, or choosing a cell moves any cell.
//! - **E-LAY-008**: the page or its cells do not survive the wire form (a value is NaN or infinite, or the page breaks a
//!   rule of `MLY1` such as a key's hit area not holding its centre): the keyboard would show the plain grid instead.
//! - **E-LAY-009**: keys × the theme's op cost per key does not fit the keyboard draw list's op budget.
//!
//! Every case reports only what the same page, solved with an empty `layout {}` (same heights; for a theme with neither
//! `layout {}` nor a keys function, the apps' grid), does not show: a theme is judged by what it adds. (The apps' own grid already misses §8's 36 pt rule in landscape, and the solver's cells
//! overlap at a large text size; those are not a theme's to answer for.)
//! - **W-LAY-010**: on a page of 20 or more character keys, more than a tenth of them have other keys among their
//!   three nearest than the apps' plain grid gives them. The plain grid is QWERTY's own adjacency (the slots carry no
//!   letters, §1), so what differs from it is what leaves it.
//! - **W-LAY-011**: more than 15 % of slot pairs are drawn in the opposite order to the slots' reading order.
//! - **W-LAY-012**: pages of one height form with one `base_rows` are not one height at the same width.
//! - **W-LAY-013**: `legend: follow` on a key turned more than 35°.

use std::collections::{BTreeMap, HashSet};

use super::check::{self, Finding};
use super::mlc::{self, CellIn, CellKind, CellRequest, Cells, CELL_JAPANESE, CELL_SELECTED};
use super::mli::{DeckPlan, Idiom, LayoutInput, SlotRole};
use super::{mly, resolve, resolve_strict, height_form, HeightForm, Layout, LayoutCode, LayoutError, LayoutTheme, LAYOUT_GRID_FALLBACK};

/// Op budget of the keyboard draw list (`BudgetCfg::KEYBOARD_THEME.max_ops`) less what the deck, the bar, the cells and
/// the cats take.
pub const KEY_OP_BUDGET: u32 = 65_535 - 8_192;

/// What a plain key costs the draw list when the theme does not say.
pub const DEFAULT_OPS_PER_KEY: u32 = 24;

#[derive(Clone, Debug)]
pub struct Matrix {
    pub widths: Vec<(Idiom, f32, DeckPlan)>,
    pub text_scales: Vec<f32>,
    pub samples: Vec<usize>,
    /// Solve once more with the height the theme says it can shrink to.
    pub squeeze: bool,
    /// What a key costs the draw list; the theme's keycap stack knows, the layout does not.
    pub ops_per_key: u32,
}

impl Matrix {
    /// §8's list: phone 320/375/393/402/440, landscape, widePhone split, pad 744/1032/1376, float 320, Android 360/411.
    pub fn full() -> Self {
        let mut widths = Vec::new();
        for w in [320.0, 360.0, 375.0, 393.0, 402.0, 411.0, 440.0] {
            widths.push((Idiom::Phone, w, DeckPlan::Default));
        }
        for w in [667.0, 852.0, 932.0] {
            widths.push((Idiom::Landscape, w, DeckPlan::Default));
        }
        widths.push((Idiom::WidePhone, 900.0, DeckPlan::Split));
        for w in [744.0, 1032.0, 1376.0] {
            widths.push((Idiom::Pad, w, DeckPlan::Default));
        }
        widths.push((Idiom::Float, 320.0, DeckPlan::Default));
        Self { widths, text_scales: vec![1.0, 2.2], samples: vec![0, 1, 8, 64], squeeze: true, ops_per_key: DEFAULT_OPS_PER_KEY }
    }

    /// One width of each idiom, for a quick answer (an editor's live check).
    pub fn quick() -> Self {
        Self {
            widths: vec![
                (Idiom::Phone, 320.0, DeckPlan::Default),
                (Idiom::Phone, 393.0, DeckPlan::Default),
                (Idiom::Landscape, 852.0, DeckPlan::Default),
                (Idiom::WidePhone, 900.0, DeckPlan::Split),
                (Idiom::Pad, 744.0, DeckPlan::Default),
                (Idiom::Float, 320.0, DeckPlan::Default),
            ],
            ..Self::full()
        }
    }
}

/// A finding with the case that first showed it.
#[derive(Clone, Debug, PartialEq)]
pub struct MatrixFinding {
    pub code: LayoutCode,
    pub page_id: u16,
    pub idiom: Idiom,
    pub width: f32,
    pub text_scale: f32,
    /// The candidate sample size, for a finding about the cells.
    pub candidates: Option<usize>,
    pub squeezed: bool,
    pub slot: Option<u16>,
    pub detail: String,
    /// How many cases of the matrix showed it.
    pub cases: u32,
}

/// The candidate sample of `n` cells: a short word, long ones, a Japanese reading, and a very long one among 64.
pub fn sample(n: usize) -> Vec<CellIn> {
    (0..n)
        .map(|i| {
            let mut flags = 0u8;
            if i == 0 {
                flags |= CELL_SELECTED;
            }
            if i % 7 == 3 {
                flags |= CELL_JAPANESE;
            }
            let natural_em = match i % 8 {
                0 => 2.0,
                1 => 4.0,
                2 => 1.0,
                3 => 3.0,
                4 => 8.0,
                5 => 2.0,
                6 => 5.0,
                _ => 12.0,
            } + if i == 5 && n >= 8 { 30.0 } else { 0.0 };
            CellIn { kind: CellKind::Cand, flags, natural_em }
        })
        .collect()
}

fn corners(cx: f32, cy: f32, w: f32, h: f32, angle: f32) -> [[f32; 2]; 4] {
    let (s, c) = angle.sin_cos();
    [[-w / 2.0, -h / 2.0], [w / 2.0, -h / 2.0], [w / 2.0, h / 2.0], [-w / 2.0, h / 2.0]].map(|[x, y]| [cx + c * x - s * y, cy + s * x + c * y])
}

/// Separating axes: whether two turned boxes share more than an edge (by more than 0.5 pt on the thinnest axis).
fn overlap(a: [f32; 5], b: [f32; 5]) -> bool {
    let (ca, cb) = (corners(a[0], a[1], a[2], a[3], a[4]), corners(b[0], b[1], b[2], b[3], b[4]));
    for quad in [&ca, &cb] {
        for i in 0..2 {
            let (p, q) = (quad[i], quad[i + 1]);
            let n = [-(q[1] - p[1]), q[0] - p[0]];
            let len = (n[0] * n[0] + n[1] * n[1]).sqrt().max(1e-6);
            let proj = |pts: &[[f32; 2]; 4]| pts.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min((v[0] * n[0] + v[1] * n[1]) / len), hi.max((v[0] * n[0] + v[1] * n[1]) / len)));
            let ((a0, a1), (b0, b1)) = (proj(&ca), proj(&cb));
            if a1 - b0 <= 0.5 || b1 - a0 <= 0.5 {
                return false;
            }
        }
    }
    true
}

struct Case<'a> {
    input: &'a LayoutInput,
    text_scale: f32,
    squeezed: bool,
}

#[derive(Default)]
struct Sink {
    found: BTreeMap<(LayoutCode, u16, Option<u16>, String), MatrixFinding>,
}

impl Sink {
    fn add(&mut self, code: LayoutCode, c: &Case<'_>, candidates: Option<usize>, slot: Option<u16>, class: &str, detail: String) {
        let key = (code, c.input.page_id, slot, class.to_string());
        self.found
            .entry(key)
            .and_modify(|f| f.cases += 1)
            .or_insert(MatrixFinding {
                code,
                page_id: c.input.page_id,
                idiom: c.input.idiom,
                width: c.input.view_w,
                text_scale: c.text_scale,
                candidates,
                squeezed: c.squeezed,
                slot,
                detail,
                cases: 1,
            });
    }

    /// Adds what `other` found and `baseline` did not.
    fn merge_new(&mut self, other: Sink, baseline: &Sink) {
        for (k, f) in other.found {
            if !baseline.found.contains_key(&k) {
                self.found.entry(k).and_modify(|e| e.cases += f.cases).or_insert(f);
            }
        }
    }

    fn from_check(&mut self, c: &Case<'_>, f: Finding) {
        // The raster's findings are one class per code and slot.
        self.add(f.code, c, None, f.slot, "", f.detail);
    }
}

fn input_for(page: &LayoutInput, idiom: Idiom, width: f32, plan: DeckPlan, text_scale: f32, avail_h: f32) -> LayoutInput {
    LayoutInput { view_w: width, avail_h, idiom, deck_plan: plan, text_scale, ..page.clone() }
}

fn checked(theme: &LayoutTheme, plain: &LayoutTheme, case: &Case<'_>, ops_per_key: u32, sink: &mut Sink) -> Option<Layout> {
    let bytes = case.input.encode();
    let layout = match resolve_strict(&bytes, theme) {
        Ok(l) => l,
        Err(LayoutError::Theme(code)) => {
            sink.add(code, case, None, None, "resolve", "the theme's page is not finite: the keyboard would show the plain grid".to_string());
            return None;
        }
        Err(e) => {
            sink.add(LayoutCode::E008, case, None, None, "resolve", format!("the page cannot be solved: {e:?}"));
            return None;
        }
    };
    // E-LAY-001: one key for each slot, in slot order.
    if layout.keys.len() != case.input.slots.len() || layout.keys.iter().enumerate().any(|(i, k)| usize::from(k.slot) != i) {
        sink.add(LayoutCode::E001, case, None, None, "", format!("{} keys for {} slots", layout.keys.len(), case.input.slots.len()));
    }
    // E-LAY-008: the page survives its own wire form.
    if let Err(LayoutError::NotFinite { at }) = mly::decode(&mly::encode(&layout)) {
        sink.add(LayoutCode::E008, case, None, None, "mly", format!("a value of MLY1 at byte {at} is not finite"));
        return Some(layout);
    }
    // E-LAY-009.
    let cost = layout.keys.len() as u64 * u64::from(ops_per_key);
    if cost > u64::from(KEY_OP_BUDGET) {
        sink.add(LayoutCode::E009, case, None, None, "", format!("{} keys × {ops_per_key} ops = {cost}, over {KEY_OP_BUDGET}", layout.keys.len()));
    }
    for f in check::validate(&layout, case.input) {
        sink.from_check(case, f);
    }
    // W-LAY-013: a legend that follows its key, on a key turned over 35°.
    for k in &layout.keys {
        if k.legend_mode == 1 && k.angle.abs().to_degrees() > 35.0 {
            sink.add(LayoutCode::W013, case, None, Some(k.slot), "", format!("legend follows a key turned {:.0}°", k.angle.to_degrees()));
        }
    }
    reading_order(&layout, case, sink);
    adjacency(&layout, plain, case, sink);
    // E-LAY-006: the chevron and the idle items.
    for (name, b) in std::iter::once(("chevron", &layout.chevron)).chain(layout.idle.iter().map(|b| ("idle item", b))) {
        if b.present() && (b.hit[2] - b.hit[0] < 34.0 - 0.01 || b.hit[3] - b.hit[1] < 34.0 - 0.01) {
            sink.add(LayoutCode::E006, case, None, None, name, format!("the {name} answers {:.1} × {:.1} pt, under 34 × 34", b.hit[2] - b.hit[0], b.hit[3] - b.hit[1]));
        }
    }
    Some(layout)
}

/// W-LAY-011: the slots are the reading order; how far is the drawn order from it.
fn reading_order(layout: &Layout, case: &Case<'_>, sink: &mut Sink) {
    let n = layout.keys.len();
    if n < 4 {
        return;
    }
    let row_h = layout.keys.iter().map(|k| k.h).fold(f32::MAX, f32::min).max(1.0);
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| {
        let (ka, kb) = (&layout.keys[a], &layout.keys[b]);
        let (ra, rb) = ((ka.cy / row_h).round() as i32, (kb.cy / row_h).round() as i32);
        ra.cmp(&rb).then(ka.cx.total_cmp(&kb.cx))
    });
    let mut rank = vec![0usize; n];
    for (r, &i) in order.iter().enumerate() {
        rank[i] = r;
    }
    let mut wrong = 0u64;
    for i in 0..n {
        for j in i + 1..n {
            wrong += u64::from(rank[i] > rank[j]);
        }
    }
    let pairs = (n * (n - 1) / 2) as u64;
    if wrong * 100 > pairs * 15 {
        sink.add(LayoutCode::W011, case, None, None, "", format!("{wrong} of {pairs} pairs of keys are drawn out of reading order"));
    }
}

/// The three keys nearest to each key, as slot indices.
fn nearest3(layout: &Layout) -> Vec<[usize; 3]> {
    let n = layout.keys.len();
    (0..n)
        .map(|i| {
            let mut near: Vec<usize> = (0..n).filter(|&j| j != i).collect();
            near.sort_by(|&a, &b| {
                let d = |j: usize| (layout.keys[i].cx - layout.keys[j].cx).powi(2) + (layout.keys[i].cy - layout.keys[j].cy).powi(2);
                d(a).total_cmp(&d(b)).then(a.cmp(&b))
            });
            let mut out = [usize::MAX; 3];
            for (o, v) in out.iter_mut().zip(near) {
                *o = v;
            }
            out
        })
        .collect()
}

/// W-LAY-010: neighbours that differ from the plain grid's.
fn adjacency(layout: &Layout, plain: &LayoutTheme, case: &Case<'_>, sink: &mut Sink) {
    let slots = &case.input.slots;
    if slots.iter().filter(|s| s.role == SlotRole::Character).count() < 20 {
        return;
    }
    let Ok(base) = resolve(&case.input.encode(), plain) else { return };
    if base.keys.len() != layout.keys.len() {
        return;
    }
    let (mine, theirs) = (nearest3(layout), nearest3(&base));
    let chars: Vec<usize> = (0..slots.len()).filter(|&i| slots[i].role == SlotRole::Character).collect();
    let differ: Vec<usize> = chars.iter().copied().filter(|&i| { let (mut a, mut b) = (mine[i], theirs[i]); a.sort_unstable(); b.sort_unstable(); a != b }).collect();
    if differ.len() * 10 > chars.len() {
        sink.add(LayoutCode::W010, case, None, Some(differ[0] as u16), "", format!("{} of {} character keys have other nearest neighbours than on the plain grid", differ.len(), chars.len()));
    }
}

fn cells_case(layout: &Layout, theme: &LayoutTheme, case: &Case<'_>, n: usize, sink: &mut Sink) {
    let make = |selected: usize| {
        let mut cells = sample(n);
        for (i, c) in cells.iter_mut().enumerate() {
            c.flags = (c.flags & !CELL_SELECTED) | if i == selected { CELL_SELECTED } else { 0 };
        }
        CellRequest { surface: 0, text_scale: 0.0, cells }
    };
    let resolve_cells = |req: &CellRequest| mlc::resolve(layout, &req.encode(), theme);
    let first = match resolve_cells(&make(0)) {
        Ok(c) => c,
        Err(e) => {
            sink.add(LayoutCode::E006, case, Some(n), None, "cells", format!("the candidates cannot be laid out: {e:?}"));
            return;
        }
    };
    if let Err(LayoutError::NotFinite { at }) = Cells::decode(&first.encode(), first.origin) {
        sink.add(LayoutCode::E008, case, Some(n), None, "mlc", format!("a value of MLC1 at byte {at} is not finite"));
        return;
    }
    let [_, _, bar_w, bar_h] = layout.bar;
    if n > 0 && first.track_len < 120.0 {
        sink.add(LayoutCode::E006, case, Some(n), None, "track", format!("the bar's track is {:.0} pt, under 120", first.track_len));
    }
    // Cells that start past the end of the track are scrolled-off content: where they wait is not on the bar.
    let on_bar = |c: &mlc::Cell| c.flags & 1 != 0 || c.s0 < first.track_len;
    let boxed: Vec<[f32; 5]> = first.cells.iter().map(|c| [c.cx, c.cy, c.w, c.h, c.angle]).collect();
    for (i, c) in first.cells.iter().enumerate() {
        if !on_bar(c) {
            continue;
        }
        let b = rect_bounds(boxed[i]);
        // Across the track: a line or a float bar holds its cells between its top and bottom, a column between its sides.
        let out = match first.track_kind {
            0 | 3 => b[1] < -0.5 || b[3] > bar_h + 0.5,
            2 => b[0] < -0.5 || b[2] > bar_w + 0.5,
            _ => false,
        };
        if out {
            sink.add(LayoutCode::E006, case, Some(n), None, "outside", format!("cell {i} ({:.0},{:.0} {}×{}) leaves the bar {bar_w:.0}×{bar_h:.0}", c.cx, c.cy, c.w, c.h));
        }
    }
    'pairs: for i in 0..boxed.len() {
        for j in i + 1..boxed.len() {
            if on_bar(&first.cells[i]) && on_bar(&first.cells[j]) && overlap(boxed[i], boxed[j]) {
                sink.add(LayoutCode::E006, case, Some(n), None, "overlap", format!("cells {i} and {j} overlap"));
                break 'pairs;
            }
        }
    }
    // E-LAY-007: arc length follows the logical order (pinned cells stay where they are put).
    let mut last = f32::MIN;
    for (i, c) in first.cells.iter().enumerate() {
        if c.flags & 1 != 0 {
            continue;
        }
        if c.s0 + 0.01 < last {
            sink.add(LayoutCode::E007, case, Some(n), None, "order", format!("cell {i} starts at s = {:.1}, before the cell before it ({last:.1})", c.s0));
            break;
        }
        last = c.s0;
    }
    // Choosing another cell moves no cell.
    if n >= 2 {
        if let Ok(other) = resolve_cells(&make(1)) {
            let moved = first.cells.iter().zip(&other.cells).position(|(a, b)| [a.cx - b.cx, a.cy - b.cy, a.w - b.w, a.h - b.h].iter().any(|d| d.abs() > 0.01));
            if let Some(i) = moved {
                sink.add(LayoutCode::E007, case, Some(n), None, "selection", format!("choosing a cell moved cell {i}"));
            }
        }
    }
}

fn rect_bounds(b: [f32; 5]) -> [f32; 4] {
    let pts = corners(b[0], b[1], b[2], b[3], b[4]);
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in pts {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    [x0, y0, x1, y1]
}

/// Runs the matrix of `pages` (the app's request for each page; its width, idiom, text scale and height are replaced
/// by the matrix's) over `theme`. Findings come out grouped: one per code, page, slot and kind, with the first case
/// that showed it and how many cases did.
pub fn run(theme: &LayoutTheme, pages: &[LayoutInput], m: &Matrix) -> Vec<MatrixFinding> {
    let mut sink = Sink::default();
    // What a theme with no rules does with the same height rules: the baseline. A theme is judged by what it adds to
    // it, not by what the apps' grid or the solver's own handling of candidate cells already does at a width.
    // A theme with neither `layout {}` rules nor a keys function is drawn by the apps' grid, which squeezes its keys into
    // a short view (§9); the rules solver does not. So its baseline is that same grid, not an empty `layout {}`.
    let plain = if theme.spec.is_none() && theme.keys.is_none() {
        LayoutTheme { heights: theme.heights, seating: theme.seating, rim: theme.rim, ..LayoutTheme::default() }
    } else {
        LayoutTheme { heights: theme.heights, spec: Some(super::spec::LayoutSpec::default()), ..LayoutTheme::default() }
    };
    // E-LAY-001, the theme side: a `slot=r.c` names a key that some page has.
    if let Some(spec) = &theme.spec {
        let mut named = Vec::new();
        let mut scopes = vec![&spec.top];
        scopes.extend(spec.scoped.iter().map(|(_, s)| s));
        for s in scopes {
            named.extend(s.keys.iter().filter_map(|k| k.sel.slot));
            named.extend(s.places.iter().filter_map(|p| p.sel.slot));
        }
        let exists = |(r, c): (u32, u32)| pages.iter().any(|p| p.slots.iter().any(|s| u32::from(s.row) == r && u32::from(s.col) == c));
        for (r, c) in named.into_iter().collect::<HashSet<_>>() {
            if !exists((r, c)) {
                if let Some(p) = pages.first() {
                    let case = Case { input: p, text_scale: 1.0, squeezed: false };
                    sink.add(LayoutCode::E001, &case, None, None, &format!("slot {r}.{c}"), format!("the theme names slot {r}.{c}, which no page has"));
                }
            }
        }
    }
    // W-LAY-012: (form, base_rows, width, scale) → the heights the pages came to.
    let mut heights: BTreeMap<(u8, u8, u32, u32), Vec<(u16, f32, f32)>> = BTreeMap::new();
    // One case, in full: the page, the candidate samples. `None` when the page cannot be solved.
    let run_case = |t: &LayoutTheme, ops: u32, case: &Case<'_>, sink: &mut Sink| -> Option<Layout> {
        let layout = checked(t, &plain, case, ops, sink)?;
        for &n in &m.samples {
            cells_case(&layout, t, case, n, sink);
        }
        Some(layout)
    };
    for page in pages {
        for &(idiom, width, plan) in &m.widths {
            for &text_scale in &m.text_scales {
                let input = input_for(page, idiom, width, plan, text_scale, 4096.0);
                let case = Case { input: &input, text_scale, squeezed: false };
                // What the apps' own grid shows at the same case is not the theme's doing: it is left out.
                let mut mine = Sink::default();
                let layout = run_case(theme, m.ops_per_key, &case, &mut mine);
                if !mine.found.is_empty() {
                    let mut base = Sink::default();
                    // The baseline costs a key what any theme's key costs by default, not what this theme says.
                    run_case(&plain, DEFAULT_OPS_PER_KEY, &case, &mut base);
                    sink.merge_new(mine, &base);
                }
                let Some(layout) = layout else { continue };
                let form = match height_form(&input) {
                    HeightForm::Ime => 0u8,
                    HeightForm::NineKey => 1,
                    HeightForm::Panel => 2,
                    HeightForm::Handwriting => 3,
                    HeightForm::Float => 4,
                };
                heights.entry((form, input.base_rows, width.to_bits(), text_scale.to_bits())).or_default().push((input.page_id, layout.wanted_h, layout.min_h));
                if m.squeeze {
                    let squeezed = input_for(page, idiom, width, plan, text_scale, layout.min_h.ceil().max(1.0));
                    let case = Case { input: &squeezed, text_scale, squeezed: true };
                    let (mut mine, mut base) = (Sink::default(), Sink::default());
                    let l = checked(theme, &plain, &case, m.ops_per_key, &mut mine);
                    let b = checked(&plain, &plain, &case, DEFAULT_OPS_PER_KEY, &mut base);
                    // Not below `min_h`: the page must still be the theme's own (no retreat to the grid, §9), where the
                    // plain grid manages it.
                    if let (Some(l), Some(b)) = (&l, &b) {
                        if l.flags & LAYOUT_GRID_FALLBACK != 0 && b.flags & LAYOUT_GRID_FALLBACK == 0 {
                            mine.add(LayoutCode::E015, &case, None, None, "grid fallback at min_h", format!("at its own min_h {:.0} the page retreats to the plain grid", layout.min_h));
                        }
                    }
                    sink.merge_new(mine, &base);
                }
            }
        }
    }
    for ((_, _, width, scale), pages_h) in &heights {
        let Some(&(page, wanted, min)) = pages_h.first() else { continue };
        for &(p, w, mn) in &pages_h[1..] {
            if (w - wanted).abs() > 0.5 || (mn - min).abs() > 0.5 {
                if let Some(input) = pages.iter().find(|q| q.page_id == p) {
                    let case = Case { input, text_scale: f32::from_bits(*scale), squeezed: false };
                    sink.add(
                        LayoutCode::W012,
                        &case,
                        None,
                        None,
                        "height",
                        format!("page {p:#06x} is {w:.1} pt tall at width {}, page {page:#06x} is {wanted:.1}", f32::from_bits(*width)),
                    );
                }
            }
        }
    }
    sink.found.into_values().collect()
}
