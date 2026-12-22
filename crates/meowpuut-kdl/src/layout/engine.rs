//! The solve for themes that write a `layout {}` block (plan C4a): the five decks, key rules, `place` with rotation and
//! z, custom shapes, the bar's track, the chevron, the cats and the idle items. A theme without rules never comes
//! here: it takes the apps' own grid (`mod.rs::solve`), which the fixtures pin to 0.01 pt.
//!
//! Everything is solved in `f64` in keys-area or view points and written to the same `Layout` the grid path writes, so
//! `MLY1`, hit, the validator and the builder read it unchanged.

use std::f64::consts::PI;
use std::sync::Arc;

use super::grid::{self, CatSeating, Metrics, Rect, Region};
use super::mli::{self, Idiom, LayoutInput, Slot, SlotClass, SlotRole};
use super::spec::{BarKind, CatAnchor, Chevron, DeckKind, KeySel, Len, Pick, PlaceRule, Scope, ShapeSpec, Side, Verb};
use super::track::Track;
use super::{
    hit, rotated_aabb_points, BoxItem, CatItem, CellPlan, HitMode, KeyBox, Layout, LayoutTheme, Style, KEYPAD_MAX_W, KEY_BALLOON_FOLLOW,
    KEY_ENABLED, KEY_REQUIRED, LAYOUT_GRID_FALLBACK, LAYOUT_HEIGHT_SHRUNK, NO_INDEX, PLACE_HIT_OUTSET, SHAPE_PATH, WIDE_DECK_MAX_W,
};

/// The `ShapeKind` bytes of MDL1 the shapes of the grammar draw as; `hex` and `ticket` have no byte of their own and
/// draw as the chamfered and top-rounded kinds.
fn shape_byte(s: &ShapeSpec, w: f64, h: f64) -> (u8, f32) {
    match s {
        ShapeSpec::Rect => (0, 0.0),
        ShapeSpec::RRect(r) => (1, *r),
        ShapeSpec::Squircle(r) => (2, *r),
        ShapeSpec::Pill | ShapeSpec::Circle => (1, (w.min(h) / 2.0) as f32),
        ShapeSpec::Hex => (4, (w.min(h) / 4.0) as f32),
        ShapeSpec::Ticket => (7, (w.min(h) / 4.0) as f32),
        ShapeSpec::Path(_) => (SHAPE_PATH, 0.0),
    }
}

/// A key's frame while the deck is solved, in keys-area coordinates.
#[derive(Clone, Copy, Debug)]
struct Frame {
    cx: f64,
    cy: f64,
    w: f64,
    h: f64,
    angle: f64,
}

fn class_name(c: SlotClass) -> &'static str {
    match c {
        SlotClass::Plain => "plain",
        SlotClass::Space => "space",
        SlotClass::Return => "return",
        SlotClass::Delete => "delete",
        SlotClass::Shift => "shift",
        SlotClass::Lang => "lang",
        SlotClass::Page => "page",
        SlotClass::Emoji => "emoji",
        SlotClass::Punct => "punct",
    }
}

fn role_name(r: SlotRole) -> &'static str {
    match r {
        SlotRole::Character => "character",
        SlotRole::Utility => "utility",
        SlotRole::Accent => "accent",
        SlotRole::Space => "space",
    }
}

fn pick_matches(p: &Option<Pick>, n: u32) -> bool {
    p.as_ref().is_none_or(|p| p.matches(n))
}

/// Whether a key matches a selector (§2.2). `row_len` is its row's slot count.
fn selects(sel: &KeySel, s: &Slot, row_len: u8) -> bool {
    let col = u32::from(s.col);
    sel.role.as_ref().is_none_or(|v| v.iter().any(|r| r == role_name(s.role)))
        && sel.class.as_ref().is_none_or(|v| v.iter().any(|c| c == class_name(s.class)))
        && pick_matches(&sel.row, u32::from(s.row))
        && pick_matches(&sel.col, col)
        && sel.slot.is_none_or(|(r, c)| r == u32::from(s.row) && c == col)
        && sel.edge.as_ref().is_none_or(|v| v.iter().any(|e| (e == "first" && s.col == 0) || (e == "last" && s.col + 1 == row_len)))
        && sel.half.as_ref().is_none_or(|h| {
            let left = col < u32::from(row_len).div_ceil(2);
            (h == "left" && left) || (h == "right" && !left)
        })
}

struct Ctx {
    /// The reference key width and row height (the `u` and `row` units).
    unit: f64,
    row_h: f64,
}

impl Ctx {
    fn len(&self, l: Len, axis: f64) -> f64 {
        match l {
            Len::Pt(v) => f64::from(v),
            Len::Pct(v) => f64::from(v) / 100.0 * axis,
            Len::U(v) => f64::from(v) * self.unit,
            Len::Row(v) => f64::from(v) * self.row_h,
        }
    }
}

/// Flattens path verbs to a polygon, key-local points; at most 64 vertices (the wire's limit).
fn flatten(verbs: &[Verb]) -> Vec<[f32; 2]> {
    let mut out: Vec<[f32; 2]> = Vec::new();
    let mut cur = [0f32; 2];
    for v in verbs {
        match *v {
            Verb::M(x, y) | Verb::L(x, y) => {
                cur = [x, y];
                out.push(cur);
            }
            Verb::Q(cx, cy, x, y) => {
                let p0 = cur;
                for i in 1..=8 {
                    let t = i as f32 / 8.0;
                    let u = 1.0 - t;
                    out.push([u * u * p0[0] + 2.0 * u * t * cx + t * t * x, u * u * p0[1] + 2.0 * u * t * cy + t * t * y]);
                }
                cur = [x, y];
            }
            Verb::C(x1, y1, x2, y2, x, y) => {
                let p0 = cur;
                for i in 1..=12 {
                    let t = i as f32 / 12.0;
                    let u = 1.0 - t;
                    out.push([
                        u * u * u * p0[0] + 3.0 * u * u * t * x1 + 3.0 * u * t * t * x2 + t * t * t * x,
                        u * u * u * p0[1] + 3.0 * u * u * t * y1 + 3.0 * u * t * t * y2 + t * t * t * y,
                    ]);
                }
                cur = [x, y];
            }
            Verb::Z => {}
        }
    }
    if out.len() > 64 {
        let step = out.len().div_ceil(64);
        out = out.into_iter().step_by(step).collect();
    }
    out
}

/// A bar path as cubic segments (lines and quadratics are raised to cubics).
fn bar_segments(verbs: &[Verb]) -> Vec<[f32; 8]> {
    let mut segs = Vec::new();
    let mut cur = [0f32; 2];
    for v in verbs {
        match *v {
            Verb::M(x, y) => cur = [x, y],
            Verb::L(x, y) => {
                let (a, b) = ([cur[0] + (x - cur[0]) / 3.0, cur[1] + (y - cur[1]) / 3.0], [cur[0] + 2.0 * (x - cur[0]) / 3.0, cur[1] + 2.0 * (y - cur[1]) / 3.0]);
                segs.push([cur[0], cur[1], a[0], a[1], b[0], b[1], x, y]);
                cur = [x, y];
            }
            Verb::Q(cx, cy, x, y) => {
                let (a, b) = ([cur[0] + 2.0 * (cx - cur[0]) / 3.0, cur[1] + 2.0 * (cy - cur[1]) / 3.0], [x + 2.0 * (cx - x) / 3.0, y + 2.0 * (cy - y) / 3.0]);
                segs.push([cur[0], cur[1], a[0], a[1], b[0], b[1], x, y]);
                cur = [x, y];
            }
            Verb::C(x1, y1, x2, y2, x, y) => {
                segs.push([cur[0], cur[1], x1, y1, x2, y2, x, y]);
                cur = [x, y];
            }
            Verb::Z => {}
        }
    }
    segs
}

/// The bar of a page: its glass (view points), its track (bar coordinates, origin at the glass's top-left), the
/// chevron and the height it takes above the keys.
struct BarGeo {
    region_h: f64,
    glass: Rect,
    track: Track,
    flow_start: f64,
    flow_len: f64,
    column: Option<(Side, f64)>,
    chevron: Option<Rect>,
    chevron_target: Option<Rect>,
    cats: Option<[Rect; 2]>,
}

fn bar_geometry(scope: &Scope, base: &Region, avail_w: f64, left: f64, cats: bool, deck_h: f64, rim_frac: f64) -> BarGeo {
    let s = base.scale;
    let kind = scope.bar.clone().unwrap_or(BarKind::Line { h: base.glass.h as f32 });
    let chevron_w = 34.0 * s;
    let chevron_h = 44f64.min(base.glass.h);
    let top_room = base.glass.y;
    let below = base.height - base.glass.bottom();
    let line_like = matches!(kind, BarKind::Line { .. } | BarKind::Float { .. });
    let (region_h, glass, track): (f64, Rect, Track) = match &kind {
        BarKind::Line { h } => {
            let gh = f64::from(*h);
            // The track is laid below, between the flow's ends.
            (top_room + gh + below, Rect::new(left + base.glass.x, top_room, base.glass.w, gh), Track::line([0.0, 0.0], [1.0, 0.0]))
        }
        BarKind::Float { pct, x, y, h } => {
            let gw = (avail_w * f64::from(*pct) / 100.0).min(avail_w - 8.0 * s);
            // The bar band: the keyboard's top edge down to the keys (`base.height`). A float bar stays inside it and
            // inside the usable width, so the keys never move for it.
            let band = base.height;
            let gh = h.map_or(base.glass.h, |p| (band * f64::from(p) / 100.0).clamp(8.0f64.min(band), band.max(1.0)));
            let gy = y.map_or(top_room, |p| band * f64::from(p) / 100.0).clamp(0.0, (band - gh).max(0.0));
            let gx = left + x.map_or((avail_w - gw) / 2.0, |p| (avail_w * f64::from(p) / 100.0).clamp(0.0, (avail_w - gw).max(0.0)));
            // The glass never reaches past the band, so the region keeps the band's height; without `y`/`h` this is
            // `top_room + glass + below`, as before.
            let region_h = if y.is_none() && h.is_none() { top_room + gh + below } else { band };
            (region_h, Rect::new(gx, gy, gw, gh), Track::line([0.0, 0.0], [1.0, 0.0]))
        }
        BarKind::Arc { radius, sweep_deg } => {
            let r = f64::from(*radius);
            let gh = base.glass.h;
            // The arc must fit the view: its chord (plus the glass's own thickness) is at most the usable width.
            let max_half = ((avail_w - 8.0 * s - gh) / (2.0 * r)).clamp(0.0, 1.0).asin();
            let half = (f64::from(*sweep_deg).to_radians() / 2.0).min(max_half);
            let sag = r * (1.0 - half.cos());
            let chord = 2.0 * r * half.sin();
            let glass = Rect::new(left + (avail_w - chord - gh) / 2.0, top_room, chord + gh, sag + gh);
            let centre = [(glass.w / 2.0) as f32, (gh / 2.0 + r) as f32];
            let t = Track::arc(centre, r as f32, (-PI / 2.0 - half) as f32, (-PI / 2.0 + half) as f32).unwrap_or_else(|| Track::line([0.0, 0.0], [1.0, 0.0]));
            (top_room + glass.h + below, glass, t)
        }
        BarKind::Column { side, w } => {
            let w = f64::from(*w);
            let gx = if *side == Side::Right { left + avail_w - w - 2.0 * s } else { left + 2.0 * s };
            let y = top_room.min(8.0 * s);
            let t = Track::line([(w / 2.0) as f32, 8.0], [(w / 2.0) as f32, (deck_h - 8.0 - chevron_h).max(16.0) as f32]);
            (y, Rect::new(gx, y, w, deck_h), t)
        }
        BarKind::Path(verbs) => {
            let t = Track::new(bar_segments(verbs)).unwrap_or_else(|| Track::line([0.0, 0.0], [1.0, 0.0]));
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for seg in &t.segs {
                for p in seg.chunks(2) {
                    x0 = x0.min(p[0]);
                    x1 = x1.max(p[0]);
                    y0 = y0.min(p[1]);
                    y1 = y1.max(p[1]);
                }
            }
            let gh = base.glass.h as f32;
            let off = gh / 2.0;
            let glass = Rect::new(left + f64::from(x0 - off), top_room, f64::from(x1 - x0 + gh), f64::from(y1 - y0 + gh));
            let shifted: Vec<[f32; 8]> = t
                .segs
                .iter()
                .map(|p| [p[0] - x0 + off, p[1] - y0 + off, p[2] - x0 + off, p[3] - y0 + off, p[4] - x0 + off, p[5] - y0 + off, p[6] - x0 + off, p[7] - y0 + off])
                .collect();
            // A path no finite track can follow (the parser bounds its numbers; this is the net under it) is a straight bar.
            (top_room + glass.h + below, glass, Track::new(shifted).unwrap_or_else(|| Track::line([0.0, 0.0], [1.0, 0.0])))
        }
    };
    let row_left = 12.0 * s;
    let g = glass;
    let on_column = matches!(kind, BarKind::Column { .. });
    let mode = scope.chevron.unwrap_or(Chevron::Cat);
    let vcentre = g.y + (g.h - chevron_h) / 2.0;
    // `(chevron, flow start, flow end)`: along the track for curved bars, along the glass for line-like ones.
    let (chevron, flow_start, flow_end) = if on_column {
        match mode {
            Chevron::None => (None, 0.0, track.len() as f64),
            _ => (Some(Rect::new(g.x + (g.w - chevron_w) / 2.0, g.bottom() - chevron_h, chevron_w, chevron_h)), 0.0, track.len() as f64),
        }
    } else if line_like {
        match mode {
            Chevron::None => (None, row_left, g.w - row_left),
            Chevron::Start => {
                let c = Rect::new(g.x + 6.0 * s, vcentre, chevron_w, chevron_h);
                (Some(c), c.right() - g.x + 4.0, g.w - row_left)
            }
            Chevron::Top => (Some(Rect::new(g.right() - chevron_w - 4.0, (g.y - chevron_h / 2.0).max(0.0), chevron_w, chevron_h)), row_left, g.w - row_left),
            Chevron::Cat | Chevron::End => {
                let c = Rect::new(g.right() - 6.0 * s - chevron_w, vcentre, chevron_w, chevron_h);
                (Some(c), row_left, c.x - g.x - 4.0)
            }
        }
    } else {
        let end = track.len() as f64;
        match mode {
            Chevron::None => (None, 0.0, end),
            Chevron::Top => (Some(Rect::new(g.right() - chevron_w - 4.0, (g.y - chevron_h / 2.0).max(0.0), chevron_w, chevron_h)), 0.0, end),
            Chevron::Start => {
                let (p, a) = track.at(0.0);
                let (cx, cy) = (g.x + f64::from(p[0]) - f64::from(a.cos()) * (chevron_w / 2.0 + 4.0), g.y + f64::from(p[1]) - f64::from(a.sin()) * (chevron_w / 2.0 + 4.0));
                (Some(Rect::new(cx - chevron_w / 2.0, cy - chevron_h / 2.0, chevron_w, chevron_h)), 0.0, end)
            }
            _ => {
                let (p, a) = track.at(track.len());
                let (cx, cy) = (g.x + f64::from(p[0]) + f64::from(a.cos()) * (chevron_w / 2.0 + 4.0), g.y + f64::from(p[1]) + f64::from(a.sin()) * (chevron_w / 2.0 + 4.0));
                (Some(Rect::new(cx - chevron_w / 2.0, cy - chevron_h / 2.0, chevron_w, chevron_h)), 0.0, end)
            }
        }
    };
    // A line-like bar's track runs along the glass's middle between the flow's ends.
    // Cells sit in the glass's content band, below its rim, not on the glass's own middle line.
    let track = if line_like {
        let rim = rim_frac.clamp(0.0, 0.3) * g.h;
        let y = (rim + (g.h - rim) / 2.0) as f32;
        Track::line([flow_start as f32, y], [flow_end.max(flow_start + 1.0) as f32, y])
    } else {
        track
    };
    let flow_len = if line_like { track.len() as f64 } else { (flow_end - flow_start).max(1.0) };
    let target = chevron.map(|c| {
        let top = c.y.min(region_h + deck_h - 44.0).max(0.0);
        Rect::new(c.x, top, c.w.max(44.0), (region_h - top).max(c.h))
    });
    BarGeo {
        region_h,
        glass,
        track,
        flow_start: if line_like { 0.0 } else { flow_start },
        flow_len,
        column: if let BarKind::Column { side, w } = kind { Some((side, f64::from(w))) } else { None },
        chevron,
        chevron_target: target,
        cats: if cats && !on_column { base.cats } else { None },
    }
}

/// The solve for a theme with rules. `scope` is the rules in force for this page's form.
pub(super) fn solve(input: &LayoutInput, theme: &LayoutTheme, scope: &Scope) -> Layout {
    let avail_w_all = f64::from(input.view_w - input.safe_left - input.safe_right);
    let left = f64::from(input.safe_left);
    let cats = input.cats() && theme.seating.is_some();
    let seating = theme.seating.unwrap_or(CatSeating::Perched);
    let mut base = Region::new(avail_w_all, input.idiom, cats, f64::from(theme.rim), seating, f64::from(input.text_scale));
    // The host's own grid (`MLI1.flags` bit7) is the deck of a grid page: its keys, its keys area and its glass, exactly
    // as the host lays them out (its spacing sliders, key height and pages included). Other decks solve as written.
    let host = input.host.as_ref().filter(|_| matches!(scope.deck, None | Some(DeckKind::Grid)));
    if let Some(g) = host {
        base.glass = Rect::new(f64::from(g.glass[0]) - left, f64::from(g.glass[1]), f64::from(g.glass[2]), f64::from(g.glass[3]));
        base.height = f64::from(g.deck[1]);
    }
    let rows = usize::from(input.rows);
    let ref_cols = usize::from(input.reference_columns);
    // The deck's metrics: the apps' idiom numbers with the pitch lines laid over them.
    let mut m = Metrics::of(input.idiom, avail_w_all, rows, cats);
    if let Some(g) = scope.gap {
        m.key_gap = f64::from(g);
    }
    if let Some(r) = scope.row_pitch {
        m.row_gap = f64::from(r);
    }
    if let Some(v) = scope.margin {
        m.side_margin = f64::from(v);
    }
    if let Some(v) = scope.top {
        m.top_padding = f64::from(v);
    }
    if let Some(v) = scope.bottom {
        m.bottom_padding = f64::from(v);
    }
    let base_rows = usize::from(input.base_rows);
    let default_area = Metrics::of(input.idiom, avail_w_all, base_rows, cats).area_height(base_rows);
    let rule = theme.heights.rule(super::height_form(input));
    let p = f64::from((rule.n * input.height_pref).clamp(rule.min, rule.max));
    let wanted_h = (base.height + default_area) * p / 100.0;
    let min_h = (base.height + default_area) * f64::from(rule.min) / 100.0;
    let (wanted_h, min_h) = match host {
        // The host's height is the user's (key height slider): the theme's `height:` does not move it.
        Some(g) => (f64::from(g.deck[1] + g.deck[3]), f64::from(g.deck[1] + g.deck[3])),
        None => (wanted_h, min_h),
    };
    let mut area = match host {
        Some(g) => f64::from(g.deck[3]),
        None => wanted_h - base.height,
    };
    // The deck's width: a column bar takes its strip off one side.
    let column = match &scope.bar {
        Some(BarKind::Column { side, w }) => Some((*side, f64::from(*w) + 4.0)),
        _ => None,
    };
    let (mut deck_x, mut deck_w) = (left, avail_w_all);
    if let Some(g) = host {
        (deck_x, deck_w) = (f64::from(g.deck[0]), f64::from(g.deck[2]));
    } else {
        if input.idiom == Idiom::WidePhone {
            deck_w = deck_w.min(WIDE_DECK_MAX_W);
        }
        if matches!(input.page_id, 0x0004 | 0x0005) {
            deck_w = deck_w.min(KEYPAD_MAX_W);
        }
        deck_x += (avail_w_all - deck_w) / 2.0;
    }
    // A column bar takes its strip off the host's deck too: the host's keys are drawn narrower into what is left.
    let host_deck_w = deck_w;
    if let Some((side, w)) = column {
        deck_w -= w;
        if side == Side::Left {
            deck_x += w;
        }
    }
    let unit = match host {
        Some(g) => host_unit(g, &input.slots).0,
        None => ((deck_w - 2.0 * m.side_margin - (ref_cols as f64 - 1.0) * m.key_gap) / ref_cols as f64).max(1.0),
    };
    // `span` folds into the slots' units, in source order.
    let mut slots = input.slots.clone();
    let row_len = |r: u8| input.slots.iter().filter(|o| o.row == r).count();
    for k in &scope.keys {
        if let Some(span) = k.span {
            for (i, s) in slots.iter_mut().enumerate() {
                if selects(&k.sel, &input.slots[i], row_len(s.row) as u8) {
                    s.units = span;
                }
            }
        }
    }
    let deck = scope.deck.unwrap_or(DeckKind::Grid);
    // Key height from the area, as the apps' relayout does; an arc keeps the idiom's own and grows the deck instead.
    if host.is_none() && !matches!(deck, DeckKind::Arc { .. }) {
        let gaps = rows.saturating_sub(1) as f64 * m.row_gap;
        m.key_height = ((area - m.top_padding - m.bottom_padding - gaps) / rows as f64).max(1.0).floor();
        // What the rounding leaves over goes under the last row, so the last row's reach ends at the bottom edge.
        m.bottom_padding += (area - m.area_height(rows)).max(0.0);
    }
    let ctx = Ctx { unit, row_h: host.map_or(m.key_height, |g| host_unit(g, &input.slots).1) };
    let mut frames: Vec<Frame> = Vec::with_capacity(slots.len());
    let mut deck_area = area;
    let row_ys: Vec<f64> = (0..rows).map(|r| m.top_padding + r as f64 * (m.key_height + m.row_gap)).collect();
    // Where the far-from-any-key check may look (None: the whole deck).
    let mut domain: Option<Vec<[f32; 4]>> = None;
    // Keys a rule moved, sized or turned: their hit is their drawn box; the others keep the host's touch rectangle.
    let mut touched = vec![false; slots.len()];
    // `stagger`: how far a row slides, in `u`.
    let row_shift = |r: u8| scope.stagger.as_ref().filter(|st| !st.is_empty()).map_or(0.0, |st| f64::from(st[usize::from(r) % st.len()]) * ctx.unit);
    // A staggered host grid that had to be drawn narrower: `x ↦ min_x + (x − lo)·k` on its frames and touch rectangles.
    let mut host_fit: Option<(f64, f64, f64)> = None;
    match deck {
        DeckKind::Grid if host.is_some() => {
            let g = host.expect("matched");
            let k = deck_w / host_deck_w;
            for f in &g.frames {
                let cx = f64::from(f[0] + f[2] / 2.0) - f64::from(g.deck[0]);
                frames.push(Frame { cx: cx * k, cy: f64::from(f[1] + f[3] / 2.0) - f64::from(g.deck[1]), w: f64::from(f[2]) * k, h: f64::from(f[3]), angle: 0.0 });
            }
            // §14.1: `stagger` slides the host's rows (touch rectangles with them). A row slid past both the keys area
            // and the host's own outermost keys draws the whole grid narrower, frames and touch rectangles by one map.
            if scope.stagger.is_some() {
                let span = |fr: &[Frame]| fr.iter().fold((f64::MAX, f64::MIN), |(lo, hi), f| (lo.min(f.cx - f.w / 2.0), hi.max(f.cx + f.w / 2.0)));
                let (lo0, hi0) = span(&frames);
                for (f, s) in frames.iter_mut().zip(&slots) {
                    f.cx += row_shift(s.row);
                }
                let (lo, hi) = span(&frames);
                let (min_x, max_x) = (lo0.min(0.0), hi0.max(deck_w));
                if lo < min_x - 1e-6 || hi > max_x + 1e-6 {
                    let k = ((max_x - min_x) / (hi - lo)).min(1.0);
                    for f in &mut frames {
                        f.cx = min_x + (f.cx - lo) * k;
                        f.w *= k;
                    }
                    host_fit = Some((lo, min_x, k));
                }
            }
        }
        DeckKind::Grid | DeckKind::Hex | DeckKind::Keypad => {
            let mut s2 = slots.clone();
            let cols = if deck == DeckKind::Keypad {
                for s in &mut s2 {
                    s.units = 1.0;
                }
                (0..rows).map(|r| row_len(r as u8)).max().unwrap_or(ref_cols).max(1)
            } else {
                ref_cols
            };
            // A hex deck's odd rows lie half a pitch over: all rows are laid a half pitch narrower to leave the room.
            let width = if deck == DeckKind::Hex { deck_w - (unit + m.key_gap) / 2.0 } else { deck_w };
            let placed = grid::place(&s2, rows, width, cols, &m);
            for (i, p) in placed.iter().enumerate() {
                let r = usize::from(slots[i].row);
                let mut dx = row_shift(slots[i].row);
                if deck == DeckKind::Hex && r % 2 == 1 {
                    dx += (ctx.unit + m.key_gap) / 2.0;
                }
                frames.push(Frame { cx: p.frame.mid_x() + dx, cy: p.frame.mid_y(), w: p.frame.w, h: p.frame.h, angle: 0.0 });
            }
            if deck == DeckKind::Hex {
                domain = Some(Vec::new());
            }
        }
        DeckKind::Split { gap_pct, tilt_deg } => {
            let gap = deck_w * f64::from(gap_pct) / 100.0;
            let half_w = (deck_w - gap) / 2.0;
            let half_cols = ref_cols.div_ceil(2).max(1);
            let mut halves = Vec::new();
            for side in 0..2 {
                // The slots of this half, in rows of their own.
                let mut idx = Vec::new();
                let mut s2 = Vec::new();
                for (i, s) in slots.iter().enumerate() {
                    let n = row_len(s.row) as u8;
                    let in_left = u32::from(s.col) < u32::from(n).div_ceil(2);
                    if in_left == (side == 0) {
                        let first = slots.iter().position(|o| o.row == s.row && (u32::from(o.col) < u32::from(n).div_ceil(2)) == in_left).expect("row has a first");
                        let mut c = *s;
                        c.col = (i - first) as u8;
                        // A half has no far edge to pin its last key to: shift … delete rows fill the half instead.
                        if c.align == super::mli::RowAlign::SplitEdges {
                            c.align = super::mli::RowAlign::Justified;
                        }
                        s2.push(c);
                        idx.push(i);
                    }
                }
                let placed = grid::place(&s2, rows, half_w, half_cols, &m);
                let origin = if side == 0 { 0.0 } else { half_w + gap };
                halves.push([origin as f32, 0.0, half_w as f32, area as f32]);
                let (hcx, hcy) = (origin + half_w / 2.0, m.top_padding + (rows as f64 * (m.key_height + m.row_gap)) / 2.0);
                let tilt = f64::from(tilt_deg).to_radians() * if side == 0 { 1.0 } else { -1.0 };
                for (k, p) in idx.iter().zip(&placed) {
                    let (x, y) = (origin + p.frame.mid_x() - hcx, p.frame.mid_y() - hcy);
                    let (sn, cs) = tilt.sin_cos();
                    while frames.len() <= *k {
                        frames.push(Frame { cx: 0.0, cy: 0.0, w: 0.0, h: 0.0, angle: 0.0 });
                    }
                    frames[*k] = Frame { cx: hcx + cs * x - sn * y, cy: hcy + sn * x + cs * y, w: p.frame.w, h: p.frame.h, angle: tilt };
                }
            }
            // The gap between the halves answers no touch, by the theme's own choice; each half is still checked.
            domain = Some(halves.iter().map(|h| [deck_x as f32 + h[0], h[1], h[2], h[3]]).collect());
        }
        DeckKind::Arc { radius, sweep_deg } => {
            let r0 = f64::from(radius);
            let usable = deck_w - 2.0 * m.side_margin.max(2.0) - ctx.unit;
            let half = (f64::from(sweep_deg).to_radians() / 2.0).min((usable / (2.0 * r0)).clamp(0.0, 1.0).asin());
            let apex = m.top_padding + m.key_height / 2.0;
            let yc = apex + r0;
            let mut bottom = 0f64;
            let flat = grid::place(&slots, rows, deck_w, ref_cols, &m);
            for row in 0..rows {
                let members: Vec<usize> = (0..slots.len()).filter(|&i| usize::from(slots[i].row) == row).collect();
                let rr = r0 - row as f64 * (m.key_height + m.row_gap);
                // Neighbours stay a straight pitch apart (chord), so a wide key's rectangle never reaches its neighbour.
                let steps: Vec<f64> = members
                    .windows(2)
                    .map(|w| {
                        let pitch = flat[w[1]].frame.mid_x() - flat[w[0]].frame.mid_x();
                        2.0 * (pitch / (2.0 * rr)).clamp(-1.0, 1.0).asin()
                    })
                    .collect();
                let total: f64 = steps.iter().sum();
                // A row that would fan wider than the sweep is drawn tighter (steps and widths by one factor).
                let k = if total > 2.0 * half { 2.0 * half / total } else { 1.0 };
                let mut theta = -total * k / 2.0;
                for (n, &i) in members.iter().enumerate() {
                    if n > 0 {
                        theta += steps[n - 1] * k;
                    }
                    let f = flat[i].frame;
                    let (cx, cy) = (deck_w / 2.0 + rr * theta.sin(), yc - rr * theta.cos());
                    while frames.len() <= i {
                        frames.push(Frame { cx: 0.0, cy: 0.0, w: 0.0, h: 0.0, angle: 0.0 });
                    }
                    // A flat key on a tight arc bulges by w²/8r: the widest a key may be keeps that within half a row gap.
                    let w = (f.w * k).min((8.0 * rr * (m.row_gap / 2.0).max(2.0)).sqrt());
                    frames[i] = Frame { cx, cy, w, h: f.h, angle: theta };
                    bottom = bottom.max(cy + (f.h * theta.cos().abs() + w * theta.sin().abs()) / 2.0);
                }
            }
            deck_area = bottom + m.bottom_padding;
            domain = Some(Vec::new());
        }
    }
    // Key rules: size, nudge, in source order.
    for k in &scope.keys {
        for (i, s) in input.slots.iter().enumerate() {
            if !selects(&k.sel, s, row_len(s.row) as u8) {
                continue;
            }
            if k.size.is_some() || k.nudge.is_some() {
                touched[i] = true;
            }
            let f = &mut frames[i];
            if let Some((w, h)) = k.size {
                f.w = ctx.len(w, deck_w);
                f.h = ctx.len(h, area);
            }
            if let Some((dx, dy)) = k.nudge {
                let (dx, dy) = (ctx.len(dx, deck_w), ctx.len(dy, area));
                let (sn, cs) = f.angle.sin_cos();
                f.cx += cs * dx - sn * dy;
                f.cy += sn * dx + cs * dy;
            }
        }
    }
    let mut fit_k = 1.0f64;
    // The page must fit its view: stagger, nudges, a hex row's half step and an arc's ends may push keys past the
    // margins, and then the whole page is drawn a little narrower (every key's x and width by the same factor).
    {
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for f in &frames {
            let half = (f.w * f.angle.cos().abs() + f.h * f.angle.sin().abs()) / 2.0;
            lo = lo.min(f.cx - half);
            hi = hi.max(f.cx + half);
        }
        // The host's keys are inside its view already (its sliders may take the margin under Core's own).
        let (min_x, max_x) = if host.is_some() { (f64::MIN / 4.0, f64::MAX / 4.0) } else { (m.side_margin.max(2.5), deck_w - m.side_margin.max(2.5)) };
        if lo < min_x - 1e-6 || hi > max_x + 1e-6 {
            let k = ((max_x - min_x) / (hi - lo)).min(1.0);
            fit_k = k;
            for f in &mut frames {
                f.cx = min_x + (f.cx - lo) * k;
                f.w *= k;
                // A turned key's reach across is h·|sin θ| as well: scale the whole key, or it still leaves the view.
                if f.angle.abs() > 1e-9 {
                    f.h *= k;
                }
            }
        }
    }
    area = deck_area.max(area);
    let geo = bar_geometry(scope, &base, avail_w_all, left, cats, area, f64::from(theme.rim));
    // The host's keys stay where it put them, whatever height the bar's own rule gives its glass.
    let keys_y = host.map_or(geo.region_h, |g| f64::from(g.deck[1]));
    let total_h = keys_y + area;
    let view_w = input.view_w;
    let mut keys: Vec<KeyBox> = Vec::with_capacity(frames.len());
    let mut polys: Vec<[u16; 2]> = Vec::new();
    let mut verts: Vec<[f32; 2]> = Vec::new();
    let mut styles: Vec<Style> = Vec::new();
    let style_of = |legend_q8: u16, flags: u16, styles: &mut Vec<Style>| -> u16 {
        let st = Style { fill_tok: NO_INDEX, ink_tok: NO_INDEX, legend_q8, style_flags: flags };
        match styles.iter().position(|x| *x == st) {
            Some(i) => i as u16,
            None => {
                styles.push(st);
                (styles.len() - 1) as u16
            }
        }
    };
    // A `place` that selects no slot of this page leaves the deck as the grid made it.
    let any_placed = scope.places.iter().any(|pr| input.slots.iter().any(|s| selects(&pr.sel, s, row_len(s.row) as u8)));
    let tilted = matches!(deck, DeckKind::Arc { .. }) || matches!(deck, DeckKind::Split { tilt_deg, .. } if tilt_deg != 0.0);
    // A key answers half a gap past what is drawn: across the row gap above and below, the key gap to either side.
    let (outset_x, outset_y) = if tilted { (0.0, 0.0) } else { ((m.key_gap * fit_k / 2.0) as f32, (m.row_gap / 2.0) as f32) };
    for (i, s) in input.slots.iter().enumerate() {
        let f = frames[i];
        let mut k = KeyBox {
            cx: (deck_x + f.cx) as f32,
            cy: (keys_y + f.cy) as f32,
            w: f.w as f32,
            h: f.h as f32,
            angle: f.angle as f32,
            flags: u8::from(s.enabled) * KEY_ENABLED | u8::from(s.required) * KEY_REQUIRED,
            style: NO_INDEX,
            slot: i as u16,
            poly: NO_INDEX,
            z: 0,
            shape: 1,
            shape_param: m.corner_radius as f32,
            ..KeyBox::default()
        };
        let row_n = row_len(s.row) as u8;
        // The scope's shape, then each rule's shape and legend, in source order.
        let mut shape_spec = scope.shape.clone();
        let mut legend = None;
        for r in &scope.keys {
            if selects(&r.sel, s, row_n) {
                if r.shape.is_some() {
                    shape_spec = r.shape.clone();
                }
                if r.legend.is_some() {
                    legend = r.legend;
                }
            }
        }
        if let Some(sp) = &shape_spec {
            let (b, param) = shape_byte(sp, f.w, f.h);
            k.shape = b;
            k.shape_param = param;
        }
        if let Some(l) = legend {
            k.style = style_of((l * 256.0).round().clamp(0.0, 65535.0) as u16, 0, &mut styles);
        }
        k.legend_mode = u8::from(scope.legend_follow == Some(true));
        if scope.balloon.as_deref() == Some("follow") {
            k.flags |= KEY_BALLOON_FOLLOW;
        }
        // `place` overrides the deck's frame (later rules win).
        let mut z = 0u16;
        for pr in &scope.places {
            if selects(&pr.sel, s, row_n) {
                apply_place(&mut k, pr, &ctx, deck_w, area, deck_x, keys_y);
                z = pr.z;
                domain = Some(Vec::new());
                touched[i] = true;
            }
        }
        k.z = z;
        // Hit: the drawn box grown by half a gap; a path shape or `hit: path` gives a polygon.
        let (hw, hh) = match host {
            Some(_) => (k.w / 2.0 + PLACE_HIT_OUTSET, k.h / 2.0 + PLACE_HIT_OUTSET),
            None => (k.w / 2.0 + outset_x, k.h / 2.0 + outset_y),
        };
        k.hit = [-hw, -hh, hw, hh];
        if let (Some(g), false) = (host, touched[i]) {
            // An untouched key answers where the host's key answers (its tile, edges and gutters included), slid and
            // narrowed as its frame was.
            let sx = deck_w / host_deck_w;
            let h = g.hits[i];
            let dx = row_shift(s.row);
            let map = |x: f64| match host_fit {
                Some((lo, min_x, k)) => min_x + (x + dx - lo) * k,
                None => x + dx,
            };
            let x0 = deck_x + map((f64::from(h[0]) - f64::from(g.deck[0])) * sx);
            let x1 = deck_x + map((f64::from(h[0] + h[2]) - f64::from(g.deck[0])) * sx);
            k.hit = [(x0 - f64::from(k.cx)) as f32, h[1] - k.cy, (x1 - f64::from(k.cx)) as f32, h[1] + h[3] - k.cy];
        }
        // On a straight deck the end keys of a row, and the first and last rows, answer out to the deck's own edges, as
        // the apps' tiles do: no touch lands in a dead strip at the border.
        if host.is_none() && matches!(deck, DeckKind::Grid | DeckKind::Keypad | DeckKind::Hex) && !any_placed && f.angle == 0.0 {
            let in_row = || frames.iter().zip(&input.slots).filter(|(_, o)| o.row == s.row).map(|(g, _)| g.cx);
            let first = in_row().fold(f64::MAX, f64::min) >= f.cx - 1e-9;
            let last = in_row().fold(f64::MIN, f64::max) <= f.cx + 1e-9;
            // Every hit rectangle holds its key's centre (`MLY1` refuses one that does not): a key pushed to the deck's edge
            // keeps half a point either side.
            if first {
                k.hit[0] = (-(f.cx as f32)).min(-0.5);
            }
            if last {
                k.hit[2] = ((deck_w - f.cx) as f32).max(0.5);
            }
            if usize::from(s.row) == 0 {
                k.hit[1] = (-(f.cy as f32)).min(-0.5);
            }
            if usize::from(s.row) + 1 == rows {
                k.hit[3] = ((area - f.cy) as f32).max(0.5);
            }
        }
        let outline: Option<Vec<[f32; 2]>> = match (&scope.hit_path, &shape_spec) {
            (Some(v), _) => Some(flatten(v)),
            (None, Some(ShapeSpec::Path(v))) => Some(flatten(v)),
            _ => None,
        };
        let mut shape_pts = vec![[k.hit[0], k.hit[1]], [k.hit[2], k.hit[1]], [k.hit[2], k.hit[3]], [k.hit[0], k.hit[3]]];
        if let Some(poly) = outline.filter(|p| (3..=64).contains(&p.len())) {
            k.poly = polys.len() as u16;
            polys.push([verts.len() as u16, poly.len() as u16]);
            verts.extend_from_slice(&poly);
            let (mut l, mut t, mut r, mut b) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for &[x, y] in &poly {
                l = l.min(x);
                t = t.min(y);
                r = r.max(x);
                b = b.max(y);
            }
            k.hit = [l.min(-0.5), t.min(-0.5), r.max(0.5), b.max(0.5)];
            shape_pts = poly;
            domain = Some(Vec::new());
        }
        k.aabb = rotated_aabb_points(k.cx, k.cy, &shape_pts, k.angle);
        let (sn, cs) = k.angle.sin_cos();
        let up = if scope.balloon.as_deref() == Some("follow") { (sn * k.h / 2.0, -cs * k.h / 2.0) } else { (0.0, -k.h / 2.0) };
        k.balloon = [(k.cx + up.0).clamp(0.0, view_w), (k.cy + up.1).clamp(0.0, total_h as f32)];
        keys.push(k);
    }
    // The bar's furniture.
    let gx = geo.glass;
    let rim = f64::from(theme.rim.clamp(0.0, 0.3)) * gx.h;
    let chevron_box = geo.chevron.map_or_else(BoxItem::default, |c| {
        let t = geo.chevron_target.unwrap_or(c);
        BoxItem {
            cx: c.mid_x() as f32,
            cy: c.mid_y() as f32,
            w: c.w as f32,
            h: c.h as f32,
            angle: 0.0,
            hit: [(t.x - c.mid_x()) as f32, (t.y - c.mid_y()) as f32, (t.right() - c.mid_x()) as f32, (t.bottom() - c.mid_y()) as f32],
            shape: 0,
            flags: 0b11,
            style: NO_INDEX,
        }
    });
    let mut idle = [BoxItem::default(); 4];
    for rule in &scope.idle {
        let (x, y, w, h, rot) = match rule.place {
            Some((x, y, w, h, rot)) => (ctx.len(x, f64::from(view_w)), ctx.len(y, total_h), ctx.len(w, f64::from(view_w)), ctx.len(h, total_h), f64::from(rot).to_radians()),
            None => {
                // A shape and a size: one slot per item along the glass's start.
                let sz = f64::from(rule.size);
                (gx.x + 8.0 + f64::from(rule.item) * (sz + 4.0), gx.y + (gx.h - sz) / 2.0, sz, sz, 0.0)
            }
        };
        let shape = rule.shape.as_ref().map_or(1, |s| shape_byte(s, w, h).0);
        idle[usize::from(rule.item)] = BoxItem {
            cx: (x + w / 2.0) as f32,
            cy: (y + h / 2.0) as f32,
            w: w as f32,
            h: h as f32,
            angle: rot as f32,
            hit: [(-w / 2.0 - 2.0) as f32, (-h / 2.0 - 2.0) as f32, (w / 2.0 + 2.0) as f32, (h / 2.0 + 2.0) as f32],
            shape,
            flags: 0b11,
            style: NO_INDEX,
        };
    }
    let mut cat_items = [CatItem::default(); 2];
    let mut cat_ruled = [false; 2];
    if let Some(frames) = geo.cats {
        for (i, (f, bit)) in frames.iter().zip([mli::FLAG_MIMIMO, mli::FLAG_MOMO]).enumerate() {
            let f = f.offset(left, 0.0);
            cat_items[i] = CatItem { cx: f.mid_x() as f32, cy: f.mid_y() as f32, size: f.h as f32, angle: 0.0, anchor: 0, flags: u8::from(input.flags & bit != 0), anchor_index: 0 };
        }
    }
    for rule in &scope.cats {
        let i = usize::from(rule.cat);
        let shown = input.flags & [mli::FLAG_MIMIMO, mli::FLAG_MOMO][i] != 0 && cats;
        let size = if cat_items[i].size > 0.0 { cat_items[i].size } else { 48.0 };
        if let Some((x, y, h, rot)) = rule.place {
            // A seat with no height has no frame to test: no seat.
            if ctx.len(h, total_h) <= 0.0 {
                continue;
            }
            cat_items[i] = CatItem {
                cx: ctx.len(x, f64::from(view_w)) as f32,
                cy: ctx.len(y, total_h) as f32,
                size: ctx.len(h, total_h) as f32,
                angle: f64::from(rot).to_radians() as f32,
                anchor: 3,
                flags: u8::from(shown),
                anchor_index: 0,
            };
            cat_ruled[i] = true;
        } else if let Some(a) = rule.anchor {
            let (anchor, index, cx, cy) = match a {
                CatAnchor::Key(r, c) => match input.slots.iter().position(|s| u32::from(s.row) == r && u32::from(s.col) == c) {
                    Some(k) => (1u8, k as u16, keys[k].cx, keys[k].aabb[1] - 2.0),
                    None => continue,
                },
                CatAnchor::Cell(n) => (2, n as u16, (gx.x + gx.w / 2.0) as f32, gx.y as f32),
                CatAnchor::BarStart => (0, 0, (gx.x + 12.0) as f32, gx.y as f32),
                CatAnchor::BarEnd => (0, 0, (gx.right() - 12.0) as f32, gx.y as f32),
                CatAnchor::BarTop => (0, 0, (gx.x + gx.w / 2.0) as f32, gx.y as f32),
            };
            cat_items[i] = CatItem { cx, cy: cy - size / 2.0, size, angle: 0.0, anchor, flags: u8::from(shown), anchor_index: index };
            cat_ruled[i] = true;
        }
    }
    // The cells: the plate of unselected ones, the rules, and where they flow.
    let plate = scope.cell_rules.iter().any(|r| r.plate_pct.is_some_and(|p| p > 0.0)) || theme.cell_plate;
    if plate {
        style_of(256, 1, &mut styles);
    }
    let rot = scope.cell_rules.iter().filter_map(|r| r.rot_deg).last().map(|d| f64::from(d).to_radians() as f32);
    let curved = matches!(scope.bar, Some(BarKind::Arc { .. } | BarKind::Path(_)));
    let tangent = scope.cell_rules.iter().any(|r| r.tangent) || (rot.is_none() && curved);
    let shape_rules: Vec<(super::spec::CellSel, u8)> =
        scope.cell_rules.iter().filter_map(|r| r.shape.as_ref().map(|s| (r.sel.clone(), shape_byte(s, 40.0, 30.0).0))).collect();
    let plan = CellPlan {
        row_left: gx.x as f32,
        row_w: geo.flow_len as f32,
        band_top: rim as f32,
        band_h: (gx.h - rim) as f32,
        pill: base.pill_height as f32,
        font: base.font_size as f32,
        status_font: base.status_font_size as f32,
        font_base: base.font_base as f32,
        status_base: base.status_base as f32,
        track_kind: match &scope.bar {
            None | Some(BarKind::Line { .. }) => 0,
            Some(BarKind::Arc { .. }) => 1,
            Some(BarKind::Column { .. }) => 2,
            Some(BarKind::Float { .. }) => 3,
            Some(BarKind::Path(_)) => 4,
        },
        track: Some(geo.track.clone()),
        flow_start: geo.flow_start as f32,
        column: geo.column.is_some(),
        wrap2: scope.cells_wrap == Some(2) && matches!(scope.bar, Some(BarKind::Line { .. }) | None),
        gap: scope.cell_gap.unwrap_or(super::mlc::SPACING),
        pad: scope.cell_pad.unwrap_or(super::mlc::PADDING),
        cell_rot: rot.unwrap_or(0.0),
        tangent,
        shape: 1,
        shape_rules,
        places: scope
            .cell_places
            .iter()
            .map(|p| (p.n, ctx.len(p.x, gx.w) as f32, ctx.len(p.y, gx.h) as f32, ctx.len(p.w, gx.w) as f32, ctx.len(p.h, gx.h) as f32, f64::from(p.rot_deg).to_radians() as f32))
            .collect(),
        panel: [deck_x as f32, keys_y as f32, deck_w as f32, area as f32],
    };
    let mut layout = Layout {
        layout_id: 0,
        hit_mode: HitMode::Poly,
        flags: 0,
        row_count: input.base_rows,
        wanted_h: wanted_h as f32,
        min_h: min_h as f32,
        deck: [deck_x as f32, keys_y as f32, deck_w as f32, area as f32],
        bar: [gx.x as f32, gx.y as f32, gx.w as f32, gx.h as f32],
        glass_band: [gx.x as f32, (gx.y + rim) as f32, gx.w as f32, (gx.h - rim) as f32],
        touchable: [0.0, 0.0, view_w, total_h as f32],
        row_centers: [0.0; 8],
        chevron: chevron_box,
        idle,
        cats: cat_items,
        keys,
        polys,
        verts,
        buckets: Vec::new(),
        bucket_keys: Vec::new(),
        styles,
        input: Some(Arc::new(input.clone())),
        cell_plan: Some(plan),
        domain,
        cat_ruled,
    };
    match host {
        // The host's rows: the middle of each row's frames.
        Some(g) => {
            for r in 0..rows.min(8) {
                let ys: Vec<f32> = g.frames.iter().zip(&input.slots).filter(|(_, s)| usize::from(s.row) == r).map(|(f, _)| f[1] + f[3] / 2.0).collect();
                if !ys.is_empty() {
                    layout.row_centers[r] = ys.iter().sum::<f32>() / ys.len() as f32;
                }
            }
        }
        None => {
            for (r, y) in row_ys.iter().enumerate().take(base_rows.min(8)) {
                layout.row_centers[r] = (keys_y + y + m.key_height / 2.0) as f32;
            }
        }
    }
    // The §9 squeeze belongs to the apps' grid; a theme's own geometry is taken as written. A page that does not fit
    // its view says so and is a validator finding (E-LAY-003), never a silent change.
    if f64::from(input.avail_h) + 0.5 < total_h {
        layout.flags |= LAYOUT_HEIGHT_SHRUNK;
        if f64::from(input.avail_h) < min_h {
            layout.flags |= LAYOUT_GRID_FALLBACK;
        }
    }
    super::check::mark_covered(&mut layout);
    hit::build_buckets(&mut layout);
    layout
}

/// The `u` and `row` units of a host grid: the commonest character key width and key height (the plain letter key);
/// pages with no character key take the commonest key of any role.
fn host_unit(g: &mli::HostGrid, slots: &[Slot]) -> (f64, f64) {
    use super::commonest;
    let pick = |chars: bool, i: usize| -> f32 { if chars { g.frames[i][2] } else { g.frames[i][3] } };
    let chars: Vec<usize> = (0..slots.len()).filter(|&i| slots[i].role == SlotRole::Character).collect();
    let set: Vec<usize> = if chars.is_empty() { (0..slots.len()).collect() } else { chars };
    let w = commonest(set.iter().map(|&i| pick(true, i))).unwrap_or(1.0).max(1.0);
    let h = commonest(set.iter().map(|&i| pick(false, i))).unwrap_or(1.0).max(1.0);
    (w, h)
}

/// `place`: a rule's frame in keys-area points → the key's centre, size and turn, in view points.
fn apply_place(k: &mut KeyBox, p: &PlaceRule, ctx: &Ctx, deck_w: f64, deck_h: f64, deck_x: f64, keys_y: f64) {
    let (x, y, w, h) = (ctx.len(p.x, deck_w), ctx.len(p.y, deck_h), ctx.len(p.w, deck_w), ctx.len(p.h, deck_h));
    let (mut cx, mut cy) = (x + w / 2.0, y + h / 2.0);
    let ang = f64::from(p.rot_deg).to_radians();
    // `pivot` is the point it turns about (relative to the box's top-left); the output turns about its own centre.
    if let Some((px, py)) = p.pivot {
        let (px, py) = (x + ctx.len(px, w), y + ctx.len(py, h));
        let (s, c) = ang.sin_cos();
        let (dx, dy) = (cx - px, cy - py);
        cx = px + c * dx - s * dy;
        cy = py + s * dx + c * dy;
    }
    k.cx = (deck_x + cx) as f32;
    k.cy = (keys_y + cy) as f32;
    k.w = w as f32;
    k.h = h as f32;
    k.angle = ang as f32;
}
