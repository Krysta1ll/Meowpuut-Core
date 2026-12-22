//! The layout solve in Core (plan C3, LAYOUT.md v2): `MLI1` in, `MLY1` / `MLC1` out, and the hit test both the
//! extension and the app read from the same bytes.
//!
//! - [`mli`]: the app's request, parsed once at the boundary.
//! - [`grid`]: the apps' own grid moved into Core (key metrics, row packing, the candidate region and its chevron).
//! - [`resolve`]: one page's keys, bar, chevron and cats into a [`Layout`]; theme `place` overrides with rotation, z
//!   and custom hit polygons switch it to poly hit mode.
//! - [`mly`] / [`mlc`]: the wire formats, written and read back.
//! - [`hit`]: tile and poly hit (§4), the reference the apps are checked against (T-14).
//! - [`check`]: E-LAY-002/003/004/005 on a resolved layout, W-LAY-016 for stacked keys, E-LAY-015 on heights.
//! - [`LayoutCache`]: the two-entry LRUs of §10 a theme handle owns; released with the handle's bakes.

pub mod cells;
pub mod check;
mod engine;
pub mod grid;
pub mod compile;
pub mod hit;
pub mod honoured;
pub mod keysfn;
pub mod matrix;
pub mod mlc;
pub mod mli;
pub mod mly;
pub mod spec;
pub mod theme;
pub mod track;
mod wire;

use std::collections::VecDeque;
use std::sync::Arc;

pub use grid::{CatSeating, Rect};
pub use mli::{Idiom, LayoutInput, RowAlign, Slot, SlotClass, SlotRole};
pub use theme::{HeightForm, HeightRule, Heights, KeyPlace, LayoutTheme};

/// The widest a cat canvas is next to its height (a sculpted loaf: 112 × 72).
pub const CAT_MAX_ASPECT: f32 = 112.0 / 72.0;

/// The `ShapeKind` of a key whose outline is a custom path (LAYOUT.md §3.2).
pub const SHAPE_PATH: u8 = 0x80;
pub const NO_INDEX: u16 = 0xFFFF;

/// `MLY1.flags`.
pub const LAYOUT_DECLARATIVE: u8 = 1;
pub const LAYOUT_GRID_FALLBACK: u8 = 2;
pub const LAYOUT_CATS_TUCKED: u8 = 4;
pub const LAYOUT_HEIGHT_SHRUNK: u8 = 8;

/// Key record `flags`.
pub const KEY_ENABLED: u8 = 1;
pub const KEY_REQUIRED: u8 = 2;
pub const KEY_BALLOON_FOLLOW: u8 = 4;
/// W-LAY-016: part of this key is under a key of higher z.
pub const KEY_COVERED: u8 = 8;

/// Validator codes of LAYOUT.md §8 this package checks. The `LAY` family stays here, not in the language catalogue
/// (`meowpuut-script`'s `diag/code.rs`, which the compiler owns and a smoke test holds to LANGUAGE.md §12.3): the
/// compiler front end maps these strings into its catalogue when it takes the layout over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LayoutCode {
    E001,
    E002,
    E003,
    E004,
    E005,
    E006,
    E007,
    E008,
    E009,
    E014,
    E015,
    W010,
    W011,
    W012,
    W013,
    W016,
}

impl LayoutCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::E001 => "E-LAY-001",
            Self::E002 => "E-LAY-002",
            Self::E003 => "E-LAY-003",
            Self::E004 => "E-LAY-004",
            Self::E005 => "E-LAY-005",
            Self::E006 => "E-LAY-006",
            Self::E007 => "E-LAY-007",
            Self::E008 => "E-LAY-008",
            Self::E009 => "E-LAY-009",
            Self::E014 => "E-LAY-014",
            Self::E015 => "E-LAY-015",
            Self::W010 => "W-LAY-010",
            Self::W011 => "W-LAY-011",
            Self::W012 => "W-LAY-012",
            Self::W013 => "W-LAY-013",
            Self::W016 => "W-LAY-016",
        }
    }

    /// Whether the code blocks (`E-`) rather than warns (`W-`): read off the code's own spelling, so a new code cannot
    /// be listed on the wrong side.
    pub const fn is_error(self) -> bool {
        self.as_str().as_bytes()[0] == b'E'
    }

    /// Every code, for tests and tools that walk the family.
    pub const ALL: [Self; 16] = [
        Self::E001, Self::E002, Self::E003, Self::E004, Self::E005, Self::E006, Self::E007, Self::E008, Self::E009, Self::E014, Self::E015,
        Self::W010, Self::W011, Self::W012, Self::W013, Self::W016,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    Truncated,
    Magic,
    Version,
    StructSize,
    /// An `off_*` section that is unaligned, overlapping or past `byte_len`.
    Section,
    Reserved { at: usize },
    /// E-LAY-008.
    NotFinite { at: usize },
    Input(&'static str),
    Theme(LayoutCode),
    /// `MKD_E_STALE_ID`: the id was evicted from the LRU; resolve again.
    Stale,
}

impl LayoutError {
    /// The C ABI's code (`include/meowpuut.h`, Mew v2 draft).
    pub const fn code(self) -> i32 {
        match self {
            Self::Stale => -30,
            _ => -34,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KeyBox {
    pub cx: f32,
    pub cy: f32,
    pub w: f32,
    pub h: f32,
    pub angle: f32,
    /// Local hit rectangle `l, t, r, b` (centre origin, unrotated; l < 0 < r, t < 0 < b).
    pub hit: [f32; 4],
    /// Screen AABB of the rotated hit shape `x, y, w, h`.
    pub aabb: [f32; 4],
    pub balloon: [f32; 2],
    pub shape_param: f32,
    pub shape: u8,
    pub pop_dir: u8,
    pub legend_mode: u8,
    pub flags: u8,
    pub style: u16,
    pub slot: u16,
    pub poly: u16,
    pub z: u16,
}

/// `MLYBox`: the chevron and the idle items.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoxItem {
    pub cx: f32,
    pub cy: f32,
    pub w: f32,
    pub h: f32,
    pub angle: f32,
    pub hit: [f32; 4],
    pub shape: u8,
    /// bit0 present, bit1 enabled.
    pub flags: u8,
    pub style: u16,
}

impl BoxItem {
    pub fn present(&self) -> bool {
        self.flags & 1 != 0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CatItem {
    pub cx: f32,
    pub cy: f32,
    pub size: f32,
    pub angle: f32,
    pub anchor: u8,
    /// bit0 shown, bit1 flipX, bit2 shrunk to 70 %.
    pub flags: u8,
    pub anchor_index: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub fill_tok: u16,
    pub ink_tok: u16,
    pub legend_q8: u16,
    /// bit0 draws a plate.
    pub style_flags: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitMode {
    Tile = 0,
    Poly = 1,
}

/// One resolved page: everything `MLY1` carries, buckets included.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub layout_id: u64,
    pub hit_mode: HitMode,
    pub flags: u8,
    pub row_count: u8,
    pub wanted_h: f32,
    pub min_h: f32,
    pub deck: [f32; 4],
    pub bar: [f32; 4],
    pub glass_band: [f32; 4],
    pub touchable: [f32; 4],
    pub row_centers: [f32; 8],
    pub chevron: BoxItem,
    pub idle: [BoxItem; 4],
    pub cats: [CatItem; 2],
    pub keys: Vec<KeyBox>,
    /// `first_vertex, vertex_count` into `verts`.
    pub polys: Vec<[u16; 2]>,
    pub verts: Vec<[f32; 2]>,
    /// 8 × 4 buckets over `touchable`: `start, count` into `bucket_keys`.
    pub buckets: Vec<[u16; 2]>,
    pub bucket_keys: Vec<u16>,
    pub styles: Vec<Style>,
    /// How candidate cells flow on this page's bar; only the solver's own layouts carry it (`MLY1` does not).
    pub cell_plan: Option<CellPlan>,
    /// The request this page was solved for (slot roles, rows and columns: what `MLY1` leaves out); solver layouts only.
    pub input: Option<Arc<LayoutInput>>,
    /// Where a theme's own deck shape asks the far-from-any-key check (E-LAY-005) to look: `None` is the whole deck,
    /// an empty list is nowhere (arcs, hives and placed keys leave room on purpose), else these rectangles `x y w h`
    /// (a split deck's halves). Solver layouts only.
    pub domain: Option<Vec<[f32; 4]>>,
    /// Which cat the theme's own `cat X: place | anchor` rule seated (the others keep the theme's arrangement). Solver
    /// layouts only.
    pub cat_ruled: [bool; 2],
}

/// The apps' candidate row on the bar, in bar coordinates, and its text sizes (`CandidateRegionLayout.row`,
/// `fontSize`, `statusFontSize`, `pillHeight`).
#[derive(Clone, Debug, PartialEq)]
pub struct CellPlan {
    /// The row's start in bar coordinates on the plain grid; with a `track`, the glass's left edge on the view.
    pub row_left: f32,
    /// The room cells may fill along the track.
    pub row_w: f32,
    /// The glass's content band (below its rim) the cells fill: the apps' candidate strip is exactly that tall.
    pub band_top: f32,
    pub band_h: f32,
    pub pill: f32,
    pub font: f32,
    pub status_font: f32,
    /// `font` and `status_font` before `MLI1.text_scale`: an `MLC1` request with a text scale of its own sizes from them.
    pub font_base: f32,
    pub status_base: f32,
    /// `MLC1.track_kind`: 0 line, 1 arc, 2 column, 3 float, 4 path.
    pub track_kind: u8,
    /// The bar's own track when the theme wrote one (`layout { bar: … }`); the plain grid's row is a line.
    pub track: Option<track::Track>,
    /// Where cells start along the track.
    pub flow_start: f32,
    /// A column bar: cells stack down it, one under another.
    pub column: bool,
    /// `cells: wrap 2`: two lines, the second under the first.
    pub wrap2: bool,
    pub gap: f32,
    pub pad: f32,
    /// `cell: rot <deg>` in radians, over the tangent when `tangent`.
    pub cell_rot: f32,
    pub tangent: bool,
    /// The cells' `ShapeKind` byte where no `cell <selector>: <shape>` rule picks them.
    pub shape: u8,
    /// `cell <selector>: <shape>` rules in source order: a cell wears the last one whose selector it matches.
    pub shape_rules: Vec<(spec::CellSel, u8)>,
    /// `cell n=K: place …`: `(n, x, y, w, h, rot)` in bar coordinates.
    pub places: Vec<(u32, f32, f32, f32, f32, f32)>,
    /// The expanded candidate panel's rectangle on the view (the deck's).
    pub panel: [f32; 4],
}

impl CellPlan {
    /// The plan with its candidate text at `text_scale` (an `MLC1` request's own; LAYOUT.md §3.3).
    pub fn with_text_scale(&self, text_scale: f32) -> Self {
        let (font, status) =
            grid::candidate_text(f64::from(self.font_base), f64::from(self.status_base), f64::from(self.pill), f64::from(text_scale));
        Self { font: font as f32, status_font: status as f32, ..self.clone() }
    }

    /// The `ShapeKind` byte of request cell `i` (0-based).
    pub fn shape_for(&self, i: usize, selected: bool) -> u8 {
        self.shape_rules.iter().rev().find(|(sel, _)| sel.matches(i, selected)).map_or(self.shape, |r| r.1)
    }
}

impl Layout {
    /// Region 1 (the bar) as the damage tracker sees it: the glass's band and everything drawn about it — the
    /// chevron, the idle items and the cats seated on the bar — so one rectangle repaints all of it.
    pub fn region1(&self) -> [f32; 4] {
        let mut r = Rect::new(f64::from(self.bar[0]), f64::from(self.bar[1]), f64::from(self.bar[2]), f64::from(self.bar[3]));
        let mut add = |cx: f32, cy: f32, w: f32, h: f32, angle: f32| {
            let [x, y, w, h] = rotated_aabb(cx, cy, [-w / 2.0, -h / 2.0, w / 2.0, h / 2.0], angle);
            r = r.union(&Rect::new(f64::from(x), f64::from(y), f64::from(w), f64::from(h)));
        };
        for b in std::iter::once(&self.chevron).chain(self.idle.iter()).filter(|b| b.present()) {
            add(b.cx, b.cy, b.w, b.h, b.angle);
        }
        for c in self.cats.iter().filter(|c| c.flags & 1 != 0 && c.anchor == 0) {
            add(c.cx, c.cy, c.size * CAT_MAX_ASPECT, c.size, c.angle);
        }
        [r.x as f32, r.y as f32, r.w as f32, r.h as f32]
    }

    pub fn row_centers(&self) -> &[f32] {
        &self.row_centers[..usize::from(self.row_count)]
    }
}

/// The screen AABB of the local rectangle `l, t, r, b` turned clockwise by `angle` about `(cx, cy)`.
pub fn rotated_aabb(cx: f32, cy: f32, local: [f32; 4], angle: f32) -> [f32; 4] {
    let [l, t, r, b] = local;
    rotated_aabb_points(cx, cy, &[[l, t], [r, t], [r, b], [l, b]], angle)
}

pub(crate) fn rotated_aabb_points(cx: f32, cy: f32, pts: &[[f32; 2]], angle: f32) -> [f32; 4] {
    let (s, c) = angle.sin_cos();
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &[x, y] in pts {
        let (sx, sy) = (cx + c * x - s * y, cy + s * x + c * y);
        x0 = x0.min(sx);
        y0 = y0.min(sy);
        x1 = x1.max(sx);
        y1 = y1.max(sy);
    }
    [x0, y0, x1 - x0, y1 - y0]
}

/// The next seam after `start`: the `f32` nearest `target` (within a few ulps) for which some extent `w` has
/// `start + w == end` exactly, and that `w`. Tile hit (§4) reads `[aabb_x, aabb_x + aabb_w)`; two neighbours whose
/// shared seam is written this way meet bit for bit, no gap and no overlap, as the apps' `KeyGrid.place` seams did.
/// Not every `f32` is reachable from every start (a start on a half step sums to even), so the seam may move by a
/// few ulps, about 1e-5 pt.
pub(crate) fn seam_after(start: f32, target: f32) -> (f32, f32) {
    let mut end = target;
    for step in 0..32 {
        let mut w = end - start;
        for _ in 0..4 {
            if start + w == end {
                return (end, w);
            }
            w = if start + w < end { w.next_up() } else { w.next_down() };
        }
        // 0, +1, −1, +2, −2 … ulps.
        let n = step / 2 + 1;
        end = target;
        for _ in 0..n {
            end = if step % 2 == 0 { end.next_up() } else { end.next_down() };
        }
    }
    unreachable!("no seam within 16 ulps of {target} after {start}")
}

/// The `for <form>` blocks that apply to a request: its page (by form and by id) and idiom.
fn forms_of(input: &LayoutInput) -> Vec<spec::Form> {
    use spec::Form;
    let mut v = vec![Form::Page(input.page_id)];
    match input.page_id {
        0x0001..=0x0003 => v.push(Form::Zhuyin),
        0x0004 => v.push(Form::Keypad),
        0x0005 => v.push(Form::Numpad),
        0x0010..=0x001F => v.push(Form::Symbols),
        _ => {}
    }
    match input.idiom {
        Idiom::Pad => v.push(Form::Pad),
        Idiom::Landscape => v.push(Form::Landscape),
        Idiom::Float => v.push(Form::Float),
        _ => {}
    }
    v
}

/// The commonest of a set of non-negative lengths, in whole hundredths of a point (the host snaps to its pixel grid,
/// so equal keys can differ in the last bits); the smaller on a tie, so the same page always gives the same value.
pub(crate) fn commonest(v: impl Iterator<Item = f32>) -> Option<f64> {
    let mut counts: Vec<(u32, usize)> = Vec::new();
    for x in v {
        let q = (x * 100.0).round() as u32;
        match counts.iter_mut().find(|(k, _)| *k == q) {
            Some(c) => c.1 += 1,
            None => counts.push((q, 1)),
        }
    }
    counts.iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0))).map(|(q, _)| f64::from(*q) / 100.0)
}

/// The height form of a request (§2.5).
pub fn height_form(input: &LayoutInput) -> HeightForm {
    match (input.idiom, input.page_id) {
        (Idiom::Float, _) => HeightForm::Float,
        (_, 0x0004) => HeightForm::NineKey,
        (_, 0x0020) => HeightForm::Panel,
        (_, 0x0021) => HeightForm::Handwriting,
        _ => HeightForm::Ime,
    }
}

/// The keypads keep to 460 pt (iOS `NineKeyLayout.maximumWidth`, Android `KeySet.maximumWidth`).
const KEYPAD_MAX_W: f64 = 460.0;
/// A wide phone's keys span at most this much (iOS `KeyboardIdiom.keyDeckWidth`).
const WIDE_DECK_MAX_W: f64 = 768.0;
/// Placed keys without a hit outline answer this far past what is drawn: half the phone's key gap.
pub(crate) const PLACE_HIT_OUTSET: f32 = 3.0;

/// Solves one page. `mli` is the request's own bytes (the cache key); `theme` the theme's layout. Runtime
/// violations never fail: they fall back as §9 says and set the matching `flags` bit.
pub fn resolve(mli: &[u8], theme: &LayoutTheme) -> Result<Layout, LayoutError> {
    let input = LayoutInput::parse(mli)?;
    let fallback = input.flags & (mli::FLAG_SENSITIVE | mli::FLAG_STUDIO_GRID) != 0 || theme.check().is_err();
    let default_theme;
    let theme = if fallback {
        default_theme = LayoutTheme::default();
        &default_theme
    } else {
        theme
    };
    // The user's glass shape moves the rim the bar and the chevron are solved with, like the theme's own shape does.
    let overridden;
    let mut override_rim = None;
    let theme = match input.glass_override() {
        0 => theme,
        o => {
            let rim = [0.0, 0.0, 0.065, 0.16][usize::from(o)];
            override_rim = Some(rim);
            overridden = LayoutTheme { rim, ..theme.clone() };
            &overridden
        }
    };
    let mut layout = solve(&input, theme);
    let mut fingerprint = theme.fingerprint();
    // The net under the parser's bounds: a theme whose solve is not finite is a grid page, not a crash or a hole.
    let broken = wire_error(&layout).is_some();
    if broken {
        // The plain grid still has the user's glass shape: the override is the user's, not the theme's.
        let grid = LayoutTheme { rim: override_rim.unwrap_or(0.0), ..LayoutTheme::default() };
        layout = solve(&input, &grid);
        fingerprint = grid.fingerprint();
    }
    // Over a host grid the page fallen back to is the host's own grid (keys, frames and touch rectangles unchanged), so
    // a host draws the same keys whether it reads this bit or not; a sensitive field never says it fell back.
    if (fallback || broken) && input.flags & mli::FLAG_SENSITIVE == 0 {
        layout.flags |= LAYOUT_GRID_FALLBACK;
    }
    layout.layout_id = wire::id64(&[mli, &fingerprint]);
    Ok(layout)
}

/// What stops a solved page from travelling as `MLY1` (a number that is not finite, a hit area that does not hold its
/// key's centre, …); `None` when it travels. The page's id is not yet set when this is asked, and `MLY1` refuses 0.
pub fn wire_error(layout: &Layout) -> Option<LayoutError> {
    let mut l = layout.clone();
    if l.layout_id == 0 {
        l.layout_id = 1;
    }
    mly::decode(&mly::encode(&l)).err()
}

/// Whether every number of a solved page survives its wire form (E-LAY-008 otherwise).
pub fn is_finite(layout: &Layout) -> bool {
    !matches!(wire_error(layout), Some(LayoutError::NotFinite { .. }))
}

/// [`resolve`] without the retreat: a theme whose page is not finite is `Err(LayoutError::Theme(E-LAY-008))`, one that
/// cannot travel for another reason the wire's own error. The
/// validator uses this to say what the keyboard would quietly hide.
pub fn resolve_strict(mli: &[u8], theme: &LayoutTheme) -> Result<Layout, LayoutError> {
    let input = LayoutInput::parse(mli)?;
    let mut layout = solve(&input, theme);
    match wire_error(&layout) {
        Some(LayoutError::NotFinite { .. }) => return Err(LayoutError::Theme(LayoutCode::E008)),
        Some(other) => return Err(other),
        None => {}
    }
    layout.layout_id = wire::id64(&[mli, &theme.fingerprint()]);
    Ok(layout)
}

fn solve(input: &LayoutInput, theme: &LayoutTheme) -> Layout {
    // Over a host grid every page is the engine's, rules or none: with none (the plain theme a sensitive field, a
    // studio grid or an untrusted theme falls back to) it is the host's own grid bit for bit (§14.1), never Core's
    // copy of it. `theme.places` (view points of Core's own grid) has no meaning there and is not applied.
    if input.host.is_some() || theme.spec.is_some() || theme.keys.is_some() {
        let mut scope = theme.spec.as_ref().map_or_else(spec::Scope::default, |spec| spec.scope_for(&forms_of(input)));
        // The function's output goes first: any rule of the theme's own, and any `place slot=…`, comes after and wins.
        if let Some(table) = &theme.keys {
            let (keys, places) = table.rules_for(input);
            scope.keys.splice(0..0, keys);
            scope.places.splice(0..0, places);
        }
        return engine::solve(input, theme, &scope);
    }
    let avail_w = f64::from(input.view_w - input.safe_left - input.safe_right);
    let left = f64::from(input.safe_left);
    let mut cats = input.cats() && theme.seating.is_some();
    let seating = theme.seating.unwrap_or(CatSeating::Perched);
    let new_region = |cats: bool| grid::Region::new(avail_w, input.idiom, cats, f64::from(theme.rim), seating, f64::from(input.text_scale));
    let mut region = new_region(cats);
    let rows = usize::from(input.rows);
    let base_rows = usize::from(input.base_rows);
    let base = grid::Metrics::of(input.idiom, avail_w, base_rows, cats);
    let default_h = region.height + base.area_height(base_rows);
    let rule = theme.heights.rule(height_form(input));
    let p = f64::from((rule.n * input.height_pref).clamp(rule.min, rule.max));
    let wanted_h = default_h * p / 100.0;
    let min_h = default_h * f64::from(rule.min) / 100.0;
    let mut flags = 0u8;
    let mut area = wanted_h - region.height;
    let avail_h = f64::from(input.avail_h);
    // §9: a height the system keeps short is fitted into (the app re-resolves after 0.25 s with what it got): the
    // row gap, then the key height; the cats' 70 % step frees no height here (the bar's height is the glass's, not
    // the cats'), so what is still short after the keys are at their floors tucks the cats away; below `min_h`, or
    // when even that is not enough, the page falls back to the plain grid.
    if avail_h + 0.5 < wanted_h {
        flags |= LAYOUT_HEIGHT_SHRUNK;
        area = avail_h - region.height;
        let mut fits = grid::Metrics::squeeze(input.idiom, avail_w, rows, cats, area).1;
        if !fits && cats {
            cats = false;
            region = new_region(false);
            area = avail_h - region.height;
            fits = grid::Metrics::squeeze(input.idiom, avail_w, rows, false, area).1;
            flags |= LAYOUT_CATS_TUCKED;
        }
        if !fits || avail_h < min_h {
            flags |= LAYOUT_GRID_FALLBACK;
        }
    }
    let mut keys_w = if input.idiom == Idiom::WidePhone { avail_w.min(WIDE_DECK_MAX_W) } else { avail_w };
    if matches!(input.page_id, 0x0004 | 0x0005) {
        keys_w = keys_w.min(KEYPAD_MAX_W);
    }
    let keys_x = left + (avail_w - keys_w) / 2.0;
    let keys_y = region.height;
    let metrics = grid::Metrics::squeeze(input.idiom, avail_w, rows, cats, area).0;
    // At their floors the rows may be taller than what was left: the view then is as tall as they are.
    let area = area.max(metrics.area_height(rows));
    let placed = grid::place(&input.slots, rows, keys_w, usize::from(input.reference_columns), &metrics);
    let centre_metrics = if rows == base_rows { metrics } else { grid::Metrics::squeeze(input.idiom, avail_w, base_rows, cats, area).0 };
    let mut row_centers = [0f32; 8];
    for (i, c) in centre_metrics.row_centers(base_rows).into_iter().enumerate() {
        row_centers[i] = (keys_y + c) as f32;
    }
    let view_w = input.view_w;
    let total_h = (region.height + area) as f32;
    // Tile hit boxes: seams shared bit for bit along each row and between rows.
    let mut aabbs: Vec<[f32; 4]> = vec![[0.0; 4]; placed.len()];
    let mut prev_bottom = None;
    for r in 0..rows {
        let members: Vec<usize> = (0..placed.len()).filter(|&i| usize::from(input.slots[i].row) == r).collect();
        let top = prev_bottom.unwrap_or(placed[members[0]].hit.offset(keys_x, keys_y).y as f32);
        let (bottom, h) = seam_after(top, placed[members[0]].hit.offset(keys_x, keys_y).bottom() as f32);
        prev_bottom = Some(bottom);
        let mut x = placed[members[0]].hit.offset(keys_x, keys_y).x as f32;
        for &i in &members {
            let (right, w) = seam_after(x, placed[i].hit.offset(keys_x, keys_y).right() as f32);
            aabbs[i] = [x, top, w, h];
            x = right;
        }
    }
    let mut keys: Vec<KeyBox> = input
        .slots
        .iter()
        .zip(&placed)
        .enumerate()
        .map(|(i, (s, p))| {
            let f = p.frame.offset(keys_x, keys_y);
            let h = p.hit.offset(keys_x, keys_y);
            let (cx, cy) = (f.mid_x(), f.mid_y());
            let (fx, fy) = (cx as f32, cy as f32);
            let hit = [(h.x - cx) as f32, (h.y - cy) as f32, (h.right() - cx) as f32, (h.bottom() - cy) as f32];
            let aabb = aabbs[i];
            KeyBox {
                cx: fx,
                cy: fy,
                w: f.w as f32,
                h: f.h as f32,
                angle: 0.0,
                hit,
                aabb,
                balloon: [(cx as f32).clamp(0.0, view_w), (f.y as f32).max(0.0)],
                shape_param: metrics.corner_radius as f32,
                shape: 1,
                pop_dir: 0,
                legend_mode: 0,
                flags: u8::from(s.enabled) * KEY_ENABLED | u8::from(s.required) * KEY_REQUIRED,
                style: NO_INDEX,
                slot: i as u16,
                poly: NO_INDEX,
                z: 0,
            }
        })
        .collect();
    let mut polys = Vec::new();
    let mut verts: Vec<[f32; 2]> = Vec::new();
    let grid_only = flags & LAYOUT_GRID_FALLBACK != 0;
    let mut hit_mode = HitMode::Tile;
    if !grid_only {
        for p in &theme.places {
            let Some(k) = keys.get_mut(usize::from(p.slot)) else { continue };
            hit_mode = HitMode::Poly;
            k.cx = p.cx;
            k.cy = p.cy;
            k.w = p.w;
            k.h = p.h;
            k.angle = p.angle;
            k.z = p.z;
            k.legend_mode = u8::from(p.legend_follow);
            if p.balloon_follow {
                k.flags |= KEY_BALLOON_FOLLOW;
            }
            let (hw, hh) = (p.w / 2.0 + PLACE_HIT_OUTSET, p.h / 2.0 + PLACE_HIT_OUTSET);
            k.hit = [-hw, -hh, hw, hh];
            let outline: Vec<[f32; 2]> = match &p.hit {
                Some(poly) if (3..=64).contains(&poly.len()) => {
                    k.poly = polys.len() as u16;
                    polys.push([verts.len() as u16, poly.len() as u16]);
                    verts.extend_from_slice(poly);
                    let (mut l, mut t, mut r, mut b) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                    for &[x, y] in poly {
                        l = l.min(x);
                        t = t.min(y);
                        r = r.max(x);
                        b = b.max(y);
                    }
                    // The decoder wants the rectangle to hold the key's centre; the polygon decides, this only bounds it.
                    k.hit = [l.min(-0.5), t.min(-0.5), r.max(0.5), b.max(0.5)];
                    poly.clone()
                }
                _ => vec![[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]],
            };
            k.aabb = rotated_aabb_points(k.cx, k.cy, &outline, k.angle);
            // The balloon's anchor: the key's local top-centre on screen, inside the view.
            let (s, c) = k.angle.sin_cos();
            let (ax, ay) = (k.cx + s * (p.h / 2.0), k.cy - c * (p.h / 2.0));
            k.balloon = [ax.clamp(0.0, view_w), ay.clamp(0.0, total_h)];
            k.shape = 1;
        }
    }
    let shift = |r: &Rect| r.offset(left, 0.0);
    let glass = shift(&region.glass);
    let rim_y = f64::from(theme.rim.clamp(0.0, 0.3)) * glass.h;
    let chevron = shift(&region.chevron);
    let target = shift(&region.chevron_target());
    let chevron_box = BoxItem {
        cx: chevron.mid_x() as f32,
        cy: chevron.mid_y() as f32,
        w: chevron.w as f32,
        h: chevron.h as f32,
        angle: 0.0,
        hit: [
            (target.x - chevron.mid_x()) as f32,
            (target.y - chevron.mid_y()) as f32,
            (target.right() - chevron.mid_x()) as f32,
            (target.bottom() - chevron.mid_y()) as f32,
        ],
        shape: 0,
        flags: 0b11,
        style: NO_INDEX,
    };
    let mut cat_items = [CatItem::default(); 2];
    if let Some(frames) = region.cats {
        for (i, (f, bit)) in frames.iter().zip([mli::FLAG_MIMIMO, mli::FLAG_MOMO]).enumerate() {
            let f = shift(f);
            cat_items[i] = CatItem {
                cx: f.mid_x() as f32,
                cy: f.mid_y() as f32,
                size: f.h as f32,
                angle: 0.0,
                anchor: 0,
                flags: u8::from(input.flags & bit != 0),
                anchor_index: 0,
            };
        }
    }
    let styles = if theme.cell_plate {
        vec![Style { fill_tok: NO_INDEX, ink_tok: NO_INDEX, legend_q8: 256, style_flags: 1 }]
    } else {
        Vec::new()
    };
    let mut layout = Layout {
        layout_id: 0,
        hit_mode,
        flags,
        row_count: input.base_rows,
        wanted_h: wanted_h as f32,
        min_h: min_h as f32,
        deck: [keys_x as f32, keys_y as f32, keys_w as f32, area as f32],
        bar: [glass.x as f32, glass.y as f32, glass.w as f32, glass.h as f32],
        glass_band: [glass.x as f32, (glass.y + rim_y) as f32, glass.w as f32, (glass.h - rim_y) as f32],
        touchable: [0.0, 0.0, view_w, total_h],
        row_centers,
        chevron: chevron_box,
        idle: [BoxItem::default(); 4],
        cats: cat_items,
        keys: std::mem::take(&mut keys),
        polys,
        verts,
        buckets: Vec::new(),
        bucket_keys: Vec::new(),
        styles,
        input: Some(Arc::new(input.clone())),
        domain: None,
        cat_ruled: [false; 2],
        cell_plan: Some(CellPlan {
            row_left: (region.row.x - region.glass.x) as f32,
            row_w: region.row.w as f32,
            band_top: rim_y as f32,
            band_h: (glass.h - rim_y) as f32,
            pill: region.pill_height as f32,
            font: region.font_size as f32,
            status_font: region.status_font_size as f32,
            font_base: region.font_base as f32,
            status_base: region.status_base as f32,
            track_kind: 0,
            track: None,
            flow_start: 0.0,
            column: false,
            wrap2: false,
            gap: mlc::SPACING,
            pad: mlc::PADDING,
            cell_rot: 0.0,
            tangent: false,
            shape: 1,
            shape_rules: Vec::new(),
            places: Vec::new(),
            panel: [keys_x as f32, keys_y as f32, keys_w as f32, area as f32],
        }),
    };
    check::mark_covered(&mut layout);
    hit::build_buckets(&mut layout);
    layout
}

/// The two-entry LRUs of LAYOUT.md §10 a theme handle owns (current page and the next one).
#[derive(Default)]
pub struct LayoutCache {
    layouts: VecDeque<Arc<Layout>>,
    cells: VecDeque<Arc<mlc::Cells>>,
}

const LRU: usize = 2;

impl LayoutCache {
    /// Resolves through the cache: the same `MLI1` against the same theme is solved once.
    pub fn resolve(&mut self, mli: &[u8], theme: &LayoutTheme) -> Result<Arc<Layout>, LayoutError> {
        let layout = resolve(mli, theme)?;
        if let Some(i) = self.layouts.iter().position(|l| l.layout_id == layout.layout_id) {
            let hit = self.layouts.remove(i).expect("index from position");
            self.layouts.push_front(Arc::clone(&hit));
            return Ok(hit);
        }
        let layout = Arc::new(layout);
        self.layouts.push_front(Arc::clone(&layout));
        self.layouts.truncate(LRU);
        Ok(layout)
    }

    pub fn layout(&self, id: u64) -> Result<Arc<Layout>, LayoutError> {
        self.layouts.iter().find(|l| l.layout_id == id).cloned().ok_or(LayoutError::Stale)
    }

    pub fn cells(&mut self, layout_id: u64, mlc_bytes: &[u8], theme: &LayoutTheme) -> Result<Arc<mlc::Cells>, LayoutError> {
        let layout = self.layout(layout_id)?;
        let cells = mlc::resolve(&layout, mlc_bytes, theme)?;
        if let Some(i) = self.cells.iter().position(|c| c.cells_id == cells.cells_id) {
            let hit = self.cells.remove(i).expect("index from position");
            self.cells.push_front(Arc::clone(&hit));
            return Ok(hit);
        }
        let cells = Arc::new(cells);
        self.cells.push_front(Arc::clone(&cells));
        self.cells.truncate(LRU);
        Ok(cells)
    }

    pub fn cells_by_id(&self, id: u64) -> Result<Arc<mlc::Cells>, LayoutError> {
        self.cells.iter().find(|c| c.cells_id == id).cloned().ok_or(LayoutError::Stale)
    }

    /// `mkd_release_bakes`: every cached solve goes; the next resolve builds it again, byte for byte.
    pub fn release(&mut self) {
        self.layouts = VecDeque::new();
        self.cells = VecDeque::new();
    }

    pub fn len(&self) -> (usize, usize) {
        (self.layouts.len(), self.cells.len())
    }
}
