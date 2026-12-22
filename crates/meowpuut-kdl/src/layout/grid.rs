//! The apps' own grid, moved into Core: key metrics, row packing and the candidate region, number for number.
//!
//! Sources (both apps carry the same numbers): iOS `KeyboardGeometry.swift` (`KeyMetrics.init`, `KeyGridLayout.place`,
//! `CandidateRegionLayout.init`) and `KeyboardViewController.relayout`; Android `Geometry.kt` (`KeyMetrics.of` /
//! `fitted`, `KeyGrid.place`, `CandidateRegionLayout`) and `KeyboardView.onMeasure`. Computed in `f64` (iOS
//! `CGFloat`); Android's `f32` agrees within the fixtures' 0.01 pt.

use super::mli::{Idiom, RowAlign, Slot};

/// A rectangle, left/top origin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    pub fn mid_x(&self) -> f64 {
        self.x + self.w / 2.0
    }
    pub fn mid_y(&self) -> f64 {
        self.y + self.h / 2.0
    }
    pub fn offset(&self, dx: f64, dy: f64) -> Self {
        Self::new(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn union(&self, o: &Rect) -> Rect {
        let (x0, y0) = (self.x.min(o.x), self.y.min(o.y));
        Rect::new(x0, y0, self.right().max(o.right()) - x0, self.bottom().max(o.bottom()) - y0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub side_margin: f64,
    pub key_gap: f64,
    pub key_height: f64,
    pub row_gap: f64,
    pub top_padding: f64,
    pub bottom_padding: f64,
    pub corner_radius: f64,
}

impl Metrics {
    pub fn area_height(&self, rows: usize) -> f64 {
        self.top_padding
            + rows as f64 * self.key_height
            + rows.saturating_sub(1) as f64 * self.row_gap
            + self.bottom_padding
    }

    /// iOS `KeyMetrics(idiom:width:rows:cats:)` / Android `KeyMetrics.of` with no height offset: the user's
    /// height preference reaches the grid through `MLI1.height_pref` (LAYOUT.md §2.5), not as a per-row offset.
    pub fn of(idiom: Idiom, width: f64, rows: usize, cats: bool) -> Self {
        let dense = rows >= 5;
        let pick = |d: f64, s: f64| if dense { d } else { s };
        match idiom {
            Idiom::Phone | Idiom::Float => {
                let s = (width / 393.0).clamp(0.94, 1.06);
                Self {
                    side_margin: 3.0,
                    key_gap: 6.0,
                    key_height: pick(29.0, 30.0).max((pick(37.0, 42.0) * s).round()),
                    row_gap: pick(7.5, 11.0).clamp(pick(5.5, 7.0), pick(10.0, 14.0)),
                    top_padding: pick(6.0, 8.0) - if cats { 2.0 } else { 0.0 },
                    bottom_padding: 4.0,
                    corner_radius: 8.5,
                }
            }
            Idiom::Landscape => Self {
                side_margin: 3.0,
                key_gap: 6.0,
                key_height: 25f64.max(pick(28.0, 32.0)),
                row_gap: pick(5.0, 6.0),
                top_padding: 5.0,
                bottom_padding: 3.0,
                corner_radius: 7.0,
            },
            Idiom::WidePhone => Self {
                side_margin: 5.0,
                key_gap: 8.0,
                key_height: pick(32.0, 34.0).max(pick(40.0, 45.0)),
                row_gap: pick(7.0, 8.0).clamp(5.0, 12.0),
                top_padding: 7.0,
                bottom_padding: 5.0,
                corner_radius: 10.0,
            },
            Idiom::Pad => Self {
                side_margin: 6.0,
                key_gap: 9.0,
                key_height: pick(38.0, 40.0).max(pick(46.0, 52.0)),
                row_gap: pick(8.0, 10.0).clamp(6.0, 14.0),
                top_padding: 8.0,
                bottom_padding: 6.0,
                corner_radius: 9.0,
            },
        }
    }

    /// The metrics of `rows` rows laid into a keys area of `area` (iOS `relayout`: whole-point key height, what
    /// the rounding leaves over goes under the last row so its touch area still ends at the bottom edge).
    pub fn fitted(idiom: Idiom, width: f64, rows: usize, cats: bool, area: f64) -> Self {
        let mut m = Self::of(idiom, width, rows, cats);
        let gaps = rows.saturating_sub(1) as f64 * m.row_gap;
        m.key_height = ((area - m.top_padding - m.bottom_padding - gaps) / rows as f64).max(1.0).floor();
        m.bottom_padding += (area - m.area_height(rows)).max(0.0);
        m
    }

    /// Fits `rows` rows into `area`: as `fitted` while the area is as tall as the idiom's own rows need; when it is
    /// shorter, LAYOUT.md §9's order — the row gap first (down to 4 pt), then the key height (down to 30 pt, or the
    /// idiom's own when that is lower). `false` when even that is too tall: the rows are then at their floors and
    /// stick out below the area, and the cats must give way.
    pub fn squeeze(idiom: Idiom, width: f64, rows: usize, cats: bool, area: f64) -> (Self, bool) {
        let m = Self::of(idiom, width, rows, cats);
        let needed = m.area_height(rows);
        if area >= needed {
            return (Self::fitted(idiom, width, rows, cats, area), true);
        }
        const GAP_FLOOR: f64 = 4.0;
        let gaps = rows.saturating_sub(1) as f64;
        let mut short = needed - area;
        let mut out = m;
        let gap_cut = if gaps > 0.0 { short.min(gaps * (m.row_gap - GAP_FLOOR).max(0.0)) } else { 0.0 };
        if gaps > 0.0 {
            out.row_gap -= gap_cut / gaps;
        }
        short -= gap_cut;
        let key_floor = m.key_height.min(30.0);
        let key_cut = short.min(rows as f64 * (m.key_height - key_floor));
        // Whole points, rounded down so the rows never poke out of what they were given.
        out.key_height = (m.key_height - key_cut / rows as f64).floor().max(key_floor);
        short -= key_cut;
        let fits = short <= 1e-9;
        if fits {
            out.bottom_padding += (area - out.area_height(rows)).max(0.0);
        }
        (out, fits)
    }

    /// Centre of each row from the keys area's top.
    pub fn row_centers(&self, rows: usize) -> Vec<f64> {
        (0..rows).map(|r| self.top_padding + r as f64 * (self.key_height + self.row_gap) + self.key_height / 2.0).collect()
    }
}

/// One key: what is drawn and the larger area that answers touches, in keys-area coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub frame: Rect,
    pub hit: Rect,
}

/// `KeyGrid.place`: rows inside an area of `width`, hit frames tiling the whole area with bit-exact seams.
pub fn place(slots: &[Slot], rows: usize, width: f64, reference_columns: usize, m: &Metrics) -> Vec<Placed> {
    let usable = (width - 2.0 * m.side_margin).max(1.0);
    let unit = ((usable - (reference_columns as f64 - 1.0) * m.key_gap) / reference_columns as f64).max(1.0);
    let span = |u: f64| u * unit + (u - 1.0).max(0.0) * m.key_gap;
    let total = m.area_height(rows);
    let mut out = Vec::with_capacity(slots.len());
    let mut prev_bottom = 0.0;
    for r in 0..rows {
        let row: Vec<&Slot> = slots.iter().filter(|s| s.row as usize == r).collect();
        let y = m.top_padding + r as f64 * (m.key_height + m.row_gap);
        let hit_top = if r == 0 { 0.0 } else { prev_bottom };
        let hit_bottom = if r == rows - 1 { total } else { y + m.key_height + m.row_gap / 2.0 };
        prev_bottom = hit_bottom;
        let units: Vec<f64> = row.iter().map(|s| f64::from(s.units)).collect();
        let align = match row.first().map_or(RowAlign::Auto, |s| s.align) {
            RowAlign::Auto if units.contains(&0.0) => RowAlign::Justified,
            RowAlign::Auto => RowAlign::Centered,
            a => a,
        };
        let gaps = units.len().saturating_sub(1) as f64 * m.key_gap;
        let mut frames: Vec<Rect> = Vec::with_capacity(units.len());
        let lay_from = |widths: &[f64], frames: &mut Vec<Rect>| {
            let mut x = m.side_margin + ((usable - widths.iter().sum::<f64>() - gaps) / 2.0).max(0.0);
            for &w in widths {
                frames.push(Rect::new(x, y, w, m.key_height));
                x += w + m.key_gap;
            }
        };
        match align {
            RowAlign::SplitEdges if units.len() >= 3 => {
                let widths: Vec<f64> = units.iter().map(|&u| span(u)).collect();
                let inner = &widths[1..widths.len() - 1];
                let inner_w = inner.iter().sum::<f64>() + (inner.len() as f64 - 1.0) * m.key_gap;
                frames.push(Rect::new(m.side_margin, y, widths[0], m.key_height));
                let mut x = m.side_margin + (usable - inner_w) / 2.0;
                for &w in inner {
                    frames.push(Rect::new(x, y, w, m.key_height));
                    x += w + m.key_gap;
                }
                let last = widths[widths.len() - 1];
                frames.push(Rect::new(m.side_margin + usable - last, y, last, m.key_height));
            }
            RowAlign::Justified => {
                let fixed: f64 = units.iter().filter(|&&u| u > 0.0).map(|&u| span(u)).sum();
                let flexible_count = units.iter().filter(|&&u| u == 0.0).count();
                let widths: Vec<f64> = if flexible_count > 0 {
                    let flexible = unit.max((usable - gaps - fixed) / flexible_count as f64);
                    units.iter().map(|&u| if u == 0.0 { flexible } else { span(u) }).collect()
                } else {
                    let factor = if fixed > 0.0 { ((usable - gaps) / fixed).max(0.5) } else { 1.0 };
                    units.iter().map(|&u| span(u) * factor).collect()
                };
                lay_from(&widths, &mut frames);
            }
            _ => {
                let widths: Vec<f64> = units.iter().map(|&u| span(u)).collect();
                lay_from(&widths, &mut frames);
            }
        }
        let mut prev_right = 0.0;
        for c in 0..frames.len() {
            let left = if c == 0 { 0.0 } else { prev_right };
            let right = if c == frames.len() - 1 { width } else { (frames[c].right() + frames[c + 1].x) / 2.0 };
            prev_right = right;
            out.push(Placed { frame: frames[c], hit: Rect::new(left, hit_top, (right - left).max(0.0), hit_bottom - hit_top) });
        }
    }
    out
}

/// How the cats sit on the bar (`ThemeModel.cat_seating` / `layout { cat … }`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatSeating {
    /// Above the glass, the expand key under 莫莫's chin (the apps' default).
    Perched,
    /// Hugging the glass's ends (classic cloud): the glass starts inside 米米莫.
    Edges,
}

/// The 較小 text scale (iOS `KeyboardTextSize.small`, Android's 較小).
const SMALL_TEXT: f64 = 0.85;

/// The candidate and status text sizes at `text_scale` over the unscaled ones, as `Region::new` and an `MLC1`
/// request's own `text_scale` set them. The status line stops at 較小 (iOS `KeyboardTextSize.notBelowSmall`):
/// smaller status text is hard to read.
pub fn candidate_text(font_base: f64, status_base: f64, pill_height: f64, text_scale: f64) -> (f64, f64) {
    (text_points(font_base, text_scale, pill_height * 0.79), text_points(status_base, text_scale.max(SMALL_TEXT), pill_height * 0.58))
}

/// iOS `KeyboardTextSize.points`: below 1 the text shrinks with the scale (最小 0.72, 較小 0.85); above 1 it grows up
/// to `limit`, the pill's room.
fn text_points(base: f64, text_scale: f64, limit: f64) -> f64 {
    if text_scale < 1.0 {
        (base * text_scale).round()
    } else if text_scale == 1.0 {
        base
    } else {
        (base * text_scale).round().min(base.max(limit.floor()))
    }
}

/// The candidate region above the keys (`CandidateRegionLayout`), in region coordinates (origin at its top-left).
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub height: f64,
    pub scale: f64,
    pub glass: Rect,
    pub row: Rect,
    pub chevron: Rect,
    pub pill_height: f64,
    pub font_size: f64,
    pub status_font_size: f64,
    /// The two sizes before the text scale.
    pub font_base: f64,
    pub status_base: f64,
    /// 米米莫's and 莫莫's frames: the edge seats, or the legacy perched silhouettes the chevron is tucked under.
    pub cats: Option<[Rect; 2]>,
    /// The edge-seated 米米莫's tail along the glass's bottom.
    pub edge_tail: Option<Rect>,
}

impl Region {
    /// `rim`: where the glass's upper rim sits below the top of its rect, as a fraction of its height (0 capsule).
    pub fn new(width: f64, idiom: Idiom, cats: bool, rim: f64, seating: CatSeating, text_scale: f64) -> Self {
        let width = width.max(1.0);
        let edge = cats && seating == CatSeating::Edges;
        let (s, region_h, glass_h, right_h, font) = match idiom {
            Idiom::Phone | Idiom::Float => {
                let s = (width / 393.0).clamp(0.9, 1.15);
                (s, if edge { 82.0 } else { 80.0 } * s, 46.0 * s, 54.0 * s, (20.0 * s).clamp(19.0, 21.0))
            }
            Idiom::Landscape => (1.0, if edge { 63.0 } else { 62.0 }, 36.0, 40.0, 18.0),
            Idiom::WidePhone => (1.10, if edge { 90.0 } else { 88.0 }, 50.0, 58.0, 21.0),
            Idiom::Pad => (1.15, if edge { 94.0 } else { 92.0 }, 53.0, 62.0, 21.0),
        };
        let pill_height = (glass_h * 0.70).round();
        let status = match idiom {
            Idiom::Pad | Idiom::WidePhone => 15.0,
            Idiom::Landscape => 12.0,
            Idiom::Phone | Idiom::Float => (13.0 * s).round(),
        };
        let font_base = font.round();
        let (font_size, status_font_size) = candidate_text(font_base, status, pill_height, text_scale);
        let status_base = status;
        let rim_y = rim.clamp(0.0, 0.3) * glass_h;
        if cats {
            let height = region_h.round();
            let glass_bottom = height - 2.0 * s;
            let top = glass_bottom - glass_h;
            let right_w = right_h * 1.0543;
            let right = Rect::new(width - 4.0 * s - right_w, top + rim_y - s - right_h * 0.50, right_w, right_h);
            let left_h = right_h + if idiom == Idiom::Landscape { 6.0 } else { 8.0 * s };
            let left = Rect::new(2.0 * s, top + rim_y - left_h * 0.538, left_h * 0.9135, left_h);
            let glass_left = if edge { left.x + 0.24 * left.w } else { 4.0 * s };
            let glass_trailing = if edge { 6.0 } else { 4.0 } * s;
            let glass = Rect::new(glass_left, top, (width - glass_trailing - glass_left).max(1.0), glass_h);
            let edge_tail = edge.then(|| {
                let tail_h = if idiom == Idiom::Landscape { 22.0 } else { 28.0 * s };
                Rect::new(left.x + 3.0 * s, glass_bottom + s - tail_h, tail_h * 4.02, tail_h)
            });
            // Centred on the candidates' band, a little low for the text's optical centre; tucked under 莫莫's chin.
            const GLYPH_W: f64 = 17.5;
            const GLYPH_H: f64 = 10.5;
            let chevron_y = glass.mid_y() + rim_y / 2.0 + 2.0 * s;
            let (cw, ch) = (34.0 * s, 44f64.min(glass_h).min(2.0 * (height - chevron_y)));
            let glyph_top = (chevron_y - GLYPH_H / 2.0 - right.y) / right.h;
            let chin = right.x + right.w * (glyph_top - 0.66).max(0.0);
            let chevron = Rect::new(chin - 2.0 * s - GLYPH_W / 2.0 - cw / 2.0, chevron_y - ch / 2.0, cw, ch);
            let row_left = glass.x + 12.0 * s;
            let row = Rect::new(row_left, glass.y, (chevron.x - row_left).max(1.0), glass_h);
            Self { height, scale: s, glass, row, chevron, pill_height, font_size, status_font_size, font_base, status_base, cats: Some([left, right]), edge_tail }
        } else {
            let height = (glass_h + 12.0 * s).round();
            let glass = Rect::new(4.0 * s, (height - glass_h) / 2.0, (width - 8.0 * s).max(1.0), glass_h);
            let (cw, ch) = (40.0 * s, 44f64.min(glass_h));
            let chevron_y = (glass.mid_y() + rim_y / 2.0).min(height - ch / 2.0);
            let chevron = Rect::new(glass.right() - 6.0 * s - cw, chevron_y - ch / 2.0, cw, ch);
            let row_left = glass.x + glass_h * 0.3;
            let row = Rect::new(row_left, glass.y, (chevron.x - row_left).max(1.0), glass_h);
            Self { height, scale: s, glass, row, chevron, pill_height, font_size, status_font_size, font_base, status_base, cats: None, edge_tail: None }
        }
    }

    /// Android `expandTarget`: the expand key answers down to the keys and at least 44 pt wide and tall.
    pub fn chevron_target(&self) -> Rect {
        let top = self.chevron.y.min(self.height - 44.0).max(0.0);
        Rect::new(self.chevron.x, top, self.chevron.w.max(44.0), self.height - top)
    }

    /// Longest a candidate may be before it is shortened in the middle.
    pub fn maximum_candidate_width(&self) -> f64 {
        60f64.max(self.row.w * 0.70)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(width: f64, idiom: Idiom, text_scale: f32) -> Region {
        Region::new(width, idiom, true, 0.0, CatSeating::Perched, f64::from(text_scale))
    }

    /// The scales the apps send (f32 on the wire): 最小, 較小, 標準, 較大.
    #[test]
    fn candidate_text_follows_the_size_both_ways() {
        for (width, idiom) in [(320.0, Idiom::Phone), (393.0, Idiom::Phone), (608.0, Idiom::Landscape), (1210.0, Idiom::Pad)] {
            let [xsmall, small, standard, large] = [0.72f32, 0.85, 1.0, 1.2].map(|s| region(width, idiom, s));
            assert!(xsmall.font_size < small.font_size && small.font_size < standard.font_size && standard.font_size < large.font_size,
                    "{idiom:?} {width}: {} {} {} {}", xsmall.font_size, small.font_size, standard.font_size, large.font_size);
            assert!(xsmall.font_size >= 13.0, "最小 stays readable");
            assert_eq!(xsmall.status_font_size, small.status_font_size, "the status line stops at 較小");
            assert!(small.status_font_size < standard.status_font_size);
            assert!(large.font_size <= (large.pill_height * 0.79).floor().max(standard.font_size));
            assert_eq!((xsmall.height, xsmall.glass), (standard.height, standard.glass), "only the text changes");
        }
        // iOS on a 393 pt phone: 14, 17, 20, 24.
        let sizes = [0.72f32, 0.85, 1.0, 1.2].map(|s| region(393.0, Idiom::Phone, s).font_size);
        assert_eq!(sizes, [14.0, 17.0, 20.0, 24.0]);
    }
}
