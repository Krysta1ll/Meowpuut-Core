//! `MLC1` (LAYOUT.md §3.3, §7): the candidate cells along the bar's track. Until C4a adds tracks other than `line`,
//! cells flow left to right along the apps' candidate row (iOS `CandidateStripLayout`: 4 pt apart, 9 pt of padding
//! each side, a cell no wider than `CandidateRegionLayout.maximumCandidateWidth`).

use super::track::Track;
use super::wire::{id64, section, Reader, Writer};
use super::{Layout, LayoutError, LayoutTheme, NO_INDEX};

pub const MLC1_REQ_HEADER: usize = 24;
pub const MLC1_REQ_CELL: usize = 8;
pub const MLC1_HEADER: usize = 80;
pub const MLC1_CELL: usize = 48;
pub const MLC1_SEGMENT: usize = 36;
pub const MAX_CELLS: usize = 512;

pub const SPACING: f32 = 4.0;
pub const PADDING: f32 = 9.0;
/// The width of iOS's `pawprint.fill` set at 45 % of the label size. Core cannot measure an SF Symbol: the apps
/// measure 9 pt at every label size they use (18–21 pt, all 238 iOS fixtures); above that it grows with the size.
fn paw_width(label_pt: f32) -> f32 {
    if label_pt <= 21.0 {
        9.0
    } else {
        (label_pt * 0.45).ceil()
    }
}

/// The first cell's distance from the row's left edge (iOS `CandidateStripUIView.layoutCells`).
pub const STRIP_INSET: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellKind {
    Cand = 0,
    Pred = 1,
    Mark = 2,
    Undo = 3,
    Status = 4,
    Slip = 5,
    Calc = 6,
}

pub const CELL_SELECTED: u8 = 1;
pub const CELL_JAPANESE: u8 = 2;
pub const CELL_CONTINUATION: u8 = 4;
pub const CELL_EMOJI: u8 = 8;
pub const CELL_PINNED: u8 = 16;
/// A result cell's `flags` bit: it turns with the track's tangent as it scrolls (an upright cell stays upright).
pub const CELL_TURNS: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellIn {
    pub kind: CellKind,
    pub flags: u8,
    /// Text width ÷ the size it was measured at.
    pub natural_em: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CellRequest {
    /// 0 the bar, 1 the expanded panel.
    pub surface: u8,
    /// The candidate text's own scale (0.5–3.0), apart from `MLI1.text_scale`, which sizes the keys' text and gives
    /// the key rules `k.text_step`. 0: the candidates follow `MLI1.text_scale`, as before the field existed.
    pub text_scale: f32,
    pub cells: Vec<CellIn>,
}

impl CellRequest {
    pub fn parse(b: &[u8]) -> Result<Self, LayoutError> {
        let mut r = Reader::at(b, 0);
        r.magic(b"MLC1")?;
        if r.u16()? != 1 {
            return Err(LayoutError::Version);
        }
        if r.u16()? as usize != MLC1_REQ_HEADER {
            return Err(LayoutError::StructSize);
        }
        let byte_len = r.u32()? as usize;
        let count = usize::from(r.u16()?);
        if r.u16()? as usize != MLC1_REQ_CELL {
            return Err(LayoutError::StructSize);
        }
        if count > MAX_CELLS || byte_len != MLC1_REQ_HEADER + MLC1_REQ_CELL * count || b.len() != byte_len {
            return Err(LayoutError::Input("MLC1 cell_count / byte_len"));
        }
        if r.u8()? != 0 {
            return Err(LayoutError::Input("MLC1 kind"));
        }
        let surface = r.u8()?;
        if surface > 1 {
            return Err(LayoutError::Input("MLC1 surface"));
        }
        r.zero_u16()?;
        let text_scale = r.f32()?;
        if !(text_scale == 0.0 || (0.5..=3.0).contains(&text_scale)) {
            return Err(LayoutError::Input("MLC1 text_scale"));
        }
        let mut cells = Vec::with_capacity(count);
        for _ in 0..count {
            let kind = match r.u8()? {
                0 => CellKind::Cand,
                1 => CellKind::Pred,
                2 => CellKind::Mark,
                3 => CellKind::Undo,
                4 => CellKind::Status,
                5 => CellKind::Slip,
                6 => CellKind::Calc,
                _ => return Err(LayoutError::Input("MLC1 cell kind")),
            };
            let flags = r.u8()?;
            if flags & !0x1F != 0 {
                return Err(LayoutError::Input("MLC1 cell flags"));
            }
            r.zero_u16()?;
            let natural_em = r.f32()?;
            if !(0.0..=64.0).contains(&natural_em) {
                return Err(LayoutError::Input("MLC1 natural_em"));
            }
            cells.push(CellIn { kind, flags, natural_em });
        }
        Ok(Self { surface, text_scale, cells })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(MLC1_REQ_HEADER + MLC1_REQ_CELL * self.cells.len());
        w.bytes(b"MLC1");
        w.u16(1);
        w.u16(MLC1_REQ_HEADER as u16);
        w.u32((MLC1_REQ_HEADER + MLC1_REQ_CELL * self.cells.len()) as u32);
        w.u16(self.cells.len() as u16);
        w.u16(MLC1_REQ_CELL as u16);
        w.u8(0);
        w.u8(self.surface);
        w.u16(0);
        w.f32(self.text_scale);
        for c in &self.cells {
            w.u8(c.kind as u8);
            w.u8(c.flags);
            w.u16(0);
            w.f32(c.natural_em);
        }
        w.buf
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell {
    /// Centre at scroll 0, in bar coordinates (origin at `MLY1.bar`'s top-left).
    pub cx: f32,
    pub cy: f32,
    pub w: f32,
    pub h: f32,
    pub angle: f32,
    pub s0: f32,
    pub s1: f32,
    pub text_max_w: f32,
    pub label_pt: f32,
    pub hit_out: f32,
    pub shape: u8,
    /// bit0 pinned, bit1 selected.
    pub flags: u8,
    pub style: u16,
    pub poly: u16,
    pub src: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cells {
    pub cells_id: u64,
    pub layout_id: u64,
    pub track_kind: u8,
    pub scroll_axis: u8,
    /// Solved for the expanded panel (`surface = 1`), not the candidate bar. Not on the wire: a decoded result is a bar's.
    pub panel: bool,
    pub flags: u8,
    pub content_w: f32,
    pub content_h: f32,
    pub track_len: f32,
    /// Cubic segments `p0..p3` and the arc length at each one's end.
    pub segments: Vec<([f32; 8], f32)>,
    pub cells: Vec<Cell>,
    pub polys: Vec<[u16; 2]>,
    pub verts: Vec<[f32; 2]>,
    pub styles: Vec<super::Style>,
    /// What each request cell was (a status cell is drawn in the secondary ink); solver results only.
    pub kinds: Vec<CellKind>,
    /// The bar's origin on the view, to hit-test in view points.
    pub origin: [f32; 2],
}

/// The `ShapeKind` a cell is written with: the plan's, a rounded rectangle where it names a path (the grammar refuses
/// `cell: path`, so only a plan built by hand has one; MLC1 carries no outline for it).
fn cell_shape(shape: u8) -> u8 {
    if shape == super::SHAPE_PATH {
        1
    } else {
        shape
    }
}

/// Lays the request out along the page's bar.
pub fn resolve(layout: &Layout, mlc: &[u8], theme: &LayoutTheme) -> Result<Cells, LayoutError> {
    let req = CellRequest::parse(mlc)?;
    let [bx, by, _, _] = layout.bar;
    let plan = layout.cell_plan.as_ref().ok_or(LayoutError::Input("layout read from bytes has no cell plan"))?;
    let scaled;
    let plan = if req.text_scale > 0.0 {
        scaled = plan.with_text_scale(req.text_scale);
        &scaled
    } else {
        plan
    };
    if req.surface == 1 {
        return resolve_panel(layout, &req, plan, mlc, theme);
    }
    // A track that came out shorter than `MIN_LEN` (a narrow view cuts an arc or a float bar down) is not an error the
    // keyboard can show: its cells lie in a straight strip, and the validator still reports the short track (E-LAY-006).
    // The cells' shapes and `cell n=K: place` pins (bar coordinates) do not depend on the track's length: they hold.
    let short_track = plan.track.as_ref().is_some_and(|t| !plan.column && t.len() < super::track::MIN_LEN);
    if plan.track.is_some() && !short_track {
        return resolve_on_track(layout, &req, plan, mlc, theme);
    }
    // `row_left` is bar-relative on the plain grid but the glass's left edge on the view when the plan has a track (the
    // short-track case), and the cells here are in bar coordinates: the bar's own origin comes off.
    let row_left = if plan.track.is_some() { plan.row_left - bx } else { plan.row_left };
    let (row_w, font, status_font) = (plan.row_w, plan.font, plan.status_font);
    let max_w = 60f32.max(row_w * 0.70);
    // The apps' strip view starts at the row and lays its first cell 2 pt in; it is as tall as the glass's band.
    let mut x = row_left + STRIP_INSET;
    let (cy, cell_h) = (plan.band_top + plan.band_h / 2.0, plan.band_h);
    let mut cells = Vec::with_capacity(req.cells.len());
    for (i, c) in req.cells.iter().enumerate() {
        let label_pt = if c.kind == CellKind::Status { status_font } else { font };
        // The paw mark of a Japanese candidate, 3 pt after the text.
        let paw = if c.flags & CELL_JAPANESE != 0 { paw_width(label_pt) + 3.0 } else { 0.0 };
        let natural = (c.natural_em * label_pt + 2.0 * PADDING + paw).ceil() + 1.0;
        let w = natural.min(max_w);
        let s0 = x - row_left - STRIP_INSET;
        let cell = Cell {
            cx: x + w / 2.0,
            cy,
            w,
            h: cell_h,
            angle: 0.0,
            s0,
            s1: s0 + w,
            text_max_w: (w - 2.0 * PADDING).max(0.0),
            label_pt,
            hit_out: SPACING / 2.0,
            shape: cell_shape(plan.shape_for(i, c.flags & CELL_SELECTED != 0)),
            flags: u8::from(c.flags & CELL_PINNED != 0) | u8::from(c.flags & CELL_SELECTED != 0) << 1,
            // §1: unselected cells get the plate style when the theme asks for plates.
            style: if theme.cell_plate && c.flags & CELL_SELECTED == 0 && !layout.styles.is_empty() { 0 } else { NO_INDEX },
            poly: NO_INDEX,
            src: i as u16,
        };
        cells.push(pin(plan, i, cell));
        x += w + SPACING;
    }
    let content_w = (x - SPACING - row_left - STRIP_INSET).max(0.0);
    let p0 = [row_left, cy];
    let p3 = [row_left + row_w, cy];
    let lerp = |t: f32| [p0[0] + (p3[0] - p0[0]) * t, cy];
    let [a, b] = [lerp(1.0 / 3.0), lerp(2.0 / 3.0)];
    let seg = [p0[0], p0[1], a[0], a[1], b[0], b[1], p3[0], p3[1]];
    let mut id_bytes = layout.layout_id.to_le_bytes().to_vec();
    id_bytes.push(u8::from(theme.cell_plate));
    Ok(Cells {
        cells_id: id64(&[mlc, &id_bytes]),
        layout_id: layout.layout_id,
        track_kind: 0,
        scroll_axis: 1,
        panel: false,
        flags: 0,
        content_w,
        content_h: cell_h,
        track_len: row_w,
        segments: vec![(seg, row_w)],
        cells,
        polys: Vec::new(),
        verts: Vec::new(),
        styles: layout.styles.clone(),
        kinds: req.cells.iter().map(|c| c.kind).collect(),
        origin: [bx, by],
    })
}

/// The expanded candidate panel (`surface = 1`, LAYOUT.md §2.1): the deck's rectangle filled with cells in reading
/// order, each as wide as its text needs (at most the panel's width), a new line when one does not fit. Scrolls down.
fn resolve_panel(layout: &Layout, req: &CellRequest, plan: &super::CellPlan, mlc: &[u8], theme: &LayoutTheme) -> Result<Cells, LayoutError> {
    let [bx, by, _, _] = layout.bar;
    let [px, py, pw, ph] = plan.panel;
    let (pad, gap) = (plan.pad, plan.gap);
    let row_h = 44f32;
    let inner = (pw - 2.0 * STRIP_INSET).max(1.0);
    let (mut x, mut line) = (0f32, 0usize);
    let mut cells = Vec::with_capacity(req.cells.len());
    for (i, c) in req.cells.iter().enumerate() {
        let label_pt = if c.kind == CellKind::Status { plan.status_font } else { plan.font };
        let paw = if c.flags & CELL_JAPANESE != 0 { paw_width(label_pt) + 3.0 } else { 0.0 };
        let w = ((c.natural_em * label_pt + 2.0 * pad + paw).ceil() + 1.0).min(inner);
        if x > 0.0 && x + w > inner {
            x = 0.0;
            line += 1;
        }
        let (cx, cy) = (px - bx + STRIP_INSET + x + w / 2.0, py - by + line as f32 * (row_h + gap) + row_h / 2.0);
        cells.push(Cell {
            cx,
            cy,
            w,
            h: row_h,
            angle: 0.0,
            s0: line as f32 * (row_h + gap),
            s1: line as f32 * (row_h + gap) + row_h,
            text_max_w: (w - 2.0 * pad).max(0.0),
            label_pt,
            hit_out: gap / 2.0,
            shape: cell_shape(plan.shape_for(i, c.flags & CELL_SELECTED != 0)),
            flags: u8::from(c.flags & CELL_PINNED != 0) | u8::from(c.flags & CELL_SELECTED != 0) << 1,
            style: plate_style(layout, theme, c.flags & CELL_SELECTED != 0),
            poly: NO_INDEX,
            src: i as u16,
        });
        x += w + gap;
    }
    let content_h = if cells.is_empty() { 0.0 } else { (line as f32 + 1.0) * (row_h + gap) - gap };
    let mut id_bytes = layout.layout_id.to_le_bytes().to_vec();
    id_bytes.extend_from_slice(&[theme.cell_plate as u8, 1]);
    // The panel has no track: the segment is the panel's left edge, top to bottom (the wire needs one).
    let seg = Track::line([px - bx, py - by], [px - bx, py - by + ph]);
    Ok(Cells {
        cells_id: id64(&[mlc, &id_bytes]),
        layout_id: layout.layout_id,
        track_kind: 2,
        scroll_axis: 2,
        panel: true,
        flags: 0,
        content_w: pw,
        content_h,
        track_len: ph,
        segments: seg.segs.iter().copied().zip(seg.s_end.iter().copied()).collect(),
        cells,
        polys: Vec::new(),
        verts: Vec::new(),
        styles: layout.styles.clone(),
        kinds: req.cells.iter().map(|c| c.kind).collect(),
        origin: [bx, by],
    })
}

/// The plate style an unselected cell wears when the theme asks for plates (§1).
fn plate_style(layout: &Layout, theme: &LayoutTheme, selected: bool) -> u16 {
    if (theme.cell_plate || layout.styles.iter().any(|st| st.style_flags & 1 != 0)) && !selected {
        layout.styles.iter().position(|st| st.style_flags & 1 != 0).map_or(NO_INDEX, |p| p as u16)
    } else {
        NO_INDEX
    }
}

/// `cell n=K: place`: request cell `i` (0-based) is the K-th (1-based); a pinned cell sits where it is told, in bar
/// coordinates, and keeps its flow place empty (the cells after it do not close up).
fn pin(plan: &super::CellPlan, i: usize, cell: Cell) -> Cell {
    match plan.places.iter().rev().find(|p| p.0 as usize == i + 1) {
        Some(&(_, px, py, pw, ph, rot)) => Cell { cx: px + pw / 2.0, cy: py + ph / 2.0, w: pw, h: ph, angle: rot, flags: (cell.flags | 1) & !CELL_TURNS, ..cell },
        None => cell,
    }
}

/// Whether two turned rectangles `[cx, cy, w, h, angle]`, each grown by `grow`, overlap (separating axes).
fn overlap(a: [f32; 5], b: [f32; 5], grow: f32) -> bool {
    let axes = |r: [f32; 5]| {
        let (s, c) = r[4].sin_cos();
        [(c, s), (-s, c)]
    };
    let corners = |r: [f32; 5]| {
        let (s, c) = r[4].sin_cos();
        let (hw, hh) = (r[2] / 2.0 + grow, r[3] / 2.0 + grow);
        [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)].map(|(x, y)| (r[0] + x * c - y * s, r[1] + x * s + y * c))
    };
    let (ca, cb) = (corners(a), corners(b));
    for (ax, ay) in axes(a).into_iter().chain(axes(b)) {
        let project = |cs: &[(f32, f32); 4]| cs.iter().map(|p| p.0 * ax + p.1 * ay).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let ((lo_a, hi_a), (lo_b, hi_b)) = (project(&ca), project(&cb));
        if hi_a <= lo_b + 1e-3 || hi_b <= lo_a + 1e-3 {
            return false;
        }
    }
    true
}

/// The track's own flow (`layout { bar: … }`): cells in logical order along the arc length, turned to the tangent when
/// the theme says so, stacked down a column bar, or in two lines; `cell n=K: place …` pins single cells.
///
/// On a curved track a cell is one pill tall (not as tall as the glass's bounding box, which holds the sag), and a cell
/// starts where it clears the one before it by both hit margins, so the inner side of a bend never crowds neighbours.
fn resolve_on_track(layout: &Layout, req: &CellRequest, plan: &super::CellPlan, mlc: &[u8], theme: &LayoutTheme) -> Result<Cells, LayoutError> {
    let track = plan.track.as_ref().expect("checked by the caller");
    if !plan.column && track.len() < super::track::MIN_LEN {
        return Err(LayoutError::Theme(super::LayoutCode::E006));
    }
    let [bx, by, bw, _] = layout.bar;
    let (pad, gap) = (plan.pad, plan.gap);
    let max_w = 60f32.max(plan.row_w * 0.70);
    let mut cells = Vec::with_capacity(req.cells.len());
    // `s` runs along the flow; on two lines each pair shares one `s` and the line decides the offset across.
    let mut s = STRIP_INSET;
    let mut pair_w = 0f32;
    let lines = if plan.wrap2 { 2 } else { 1 };
    let curved = matches!(plan.track_kind, 1 | 4);
    // The cells' height across the track: the glass's band on a straight bar, a pill on a bend. Two lines split the
    // band with one gap between, so their hit margins meet and never overlap.
    let band = if curved { plan.pill.min(plan.band_h) } else { plan.band_h };
    let line_h = if plan.wrap2 { ((band - gap) / 2.0).max(1.0) } else { band };
    let mut last_flow: Option<[f32; 5]> = None;
    for (i, c) in req.cells.iter().enumerate() {
        let label_pt = if c.kind == CellKind::Status { plan.status_font } else { plan.font };
        let paw = if c.flags & CELL_JAPANESE != 0 { paw_width(label_pt) + 3.0 } else { 0.0 };
        let natural = (c.natural_em * label_pt + 2.0 * pad + paw).ceil() + 1.0;
        // Along the flow a column's cell is as tall as its text needs; elsewhere it is as wide.
        let along = if plan.column { (label_pt * 1.6).max(30.0) } else { natural.min(max_w) };
        let line = i % lines;
        if line == 0 {
            if i > 0 {
                s += pair_w + gap;
            }
            pair_w = 0.0;
        }
        pair_w = pair_w.max(along);
        let frame_at = |s: f32| -> (f32, f32, f32, f32, f32) {
            if plan.column {
                return ((bw / 2.0), plan.flow_start + s + along / 2.0, (bw - 2.0 * pad).max(8.0), along, plan.cell_rot);
            }
            let (p, tan) = track.at(plan.flow_start + s + along / 2.0);
            let across = if plan.wrap2 { (line as f32 - 0.5) * (line_h + gap) } else { 0.0 };
            // Off the tangent by `across` (the second line lies under the first).
            let (nx, ny) = ((-tan.sin()), tan.cos());
            let angle = if plan.tangent { tan } else { 0.0 } + plan.cell_rot;
            (p[0] + nx * across, p[1] + ny * across, along, line_h, angle)
        };
        let mut frame = frame_at(s);
        if curved {
            // Slide along until the hit areas clear the previous cell's (D4: they never overlap).
            if let Some(prev) = last_flow {
                let mut guard = 0;
                while track.contains(plan.flow_start + s + along / 2.0) && overlap(prev, [frame.0, frame.1, frame.2, frame.3, frame.4], gap / 2.0) && guard < 400 {
                    s += 0.5;
                    frame = frame_at(s);
                    guard += 1;
                }
            }
            last_flow = Some([frame.0, frame.1, frame.2, frame.3, frame.4]);
        }
        let (cx, cy, w, h, angle) = frame;
        let s0 = plan.flow_start + s;
        let cell = Cell {
            cx,
            cy,
            w,
            h,
            angle,
            s0,
            s1: s0 + along,
            text_max_w: (w - 2.0 * pad).max(0.0),
            label_pt,
            hit_out: gap / 2.0,
            shape: cell_shape(plan.shape_for(i, c.flags & CELL_SELECTED != 0)),
            flags: u8::from(c.flags & CELL_PINNED != 0)
                | u8::from(c.flags & CELL_SELECTED != 0) << 1
                | if plan.tangent && !plan.column { CELL_TURNS } else { 0 },
            style: plate_style(layout, theme, c.flags & CELL_SELECTED != 0),
            poly: NO_INDEX,
            src: i as u16,
        };
        cells.push(pin(plan, i, cell));
    }
    let content = (s + pair_w - STRIP_INSET).max(0.0);
    let axis = if plan.column { 2 } else if plan.track_kind == 0 || plan.track_kind == 3 || plan.wrap2 { 1 } else { 3 };
    let mut id_bytes = layout.layout_id.to_le_bytes().to_vec();
    id_bytes.push(u8::from(theme.cell_plate));
    Ok(Cells {
        cells_id: id64(&[mlc, &id_bytes]),
        layout_id: layout.layout_id,
        track_kind: plan.track_kind,
        scroll_axis: axis,
        panel: false,
        flags: u8::from(plan.wrap2),
        content_w: if plan.column { bw } else { content },
        content_h: if plan.column { content } else { band },
        track_len: track.len(),
        segments: track.segs.iter().copied().zip(track.s_end.iter().copied()).collect(),
        cells,
        polys: Vec::new(),
        verts: Vec::new(),
        styles: layout.styles.clone(),
        kinds: req.cells.iter().map(|c| c.kind).collect(),
        origin: [bx, by],
    })
}

impl Cells {
    /// `mkd_layout_cell_at`: a cell's frame at scroll `σ`, in view points (§3.3: pinned cells do not move). A cell
    /// scrolled off either end of an arc or path track has no place on it: its frame has no area (`w = h = 0`), so
    /// nothing is drawn and nothing is hit; [`Cells::visible`] says the same.
    pub fn cell_at(&self, index: usize, scroll: f32) -> Option<[f32; 5]> {
        let c = self.cells.get(index)?;
        let pinned = c.flags & 1 != 0;
        let (cx, cy, angle, shown) = match (self.scroll_axis, pinned) {
            (_, true) | (0, _) => (c.cx, c.cy, c.angle, true),
            (1, _) => (c.cx - scroll, c.cy, c.angle, true),
            (2, _) => (c.cx, c.cy - scroll, c.angle, true),
            _ => {
                // Along the track: the cell keeps its place on the arc length, and its turn to the tangent when it has one.
                let track = super::track::Track { segs: self.segments.iter().map(|s| s.0).collect(), s_end: self.segments.iter().map(|s| s.1).collect() };
                let mid = (c.s0 + c.s1) / 2.0;
                let (_, tan0) = track.at(mid);
                let (p, tan) = track.at(mid - scroll);
                let angle = if c.flags & CELL_TURNS != 0 { c.angle - tan0 + tan } else { c.angle };
                (p[0], p[1], angle, track.contains(mid - scroll))
            }
        };
        let (w, h) = if shown { (c.w, c.h) } else { (0.0, 0.0) };
        Some([self.origin[0] + cx, self.origin[1] + cy, w, h, angle])
    }

    /// Whether the cell has a place on the track at scroll `σ`.
    pub fn visible(&self, index: usize, scroll: f32) -> bool {
        self.cell_at(index, scroll).is_some_and(|f| f[2] > 0.0)
    }

    /// The cell at `(x, y)` in view points at scroll `σ`: its frame grown by `hit_out`. Pinned cells answer first (they
    /// do not move, and the flow slides under them); a cell that is scrolled away answers nothing.
    pub fn hit(&self, x: f32, y: f32, scroll: f32) -> Option<usize> {
        let at = |i: usize| {
            let [cx, cy, w, h, angle] = self.cell_at(i, scroll).expect("index in range");
            if w <= 0.0 {
                return false;
            }
            let o = self.cells[i].hit_out;
            // In the cell's own frame: turned back by its angle.
            let (s, c) = angle.sin_cos();
            let (dx, dy) = (x - cx, y - cy);
            let (qx, qy) = (c * dx + s * dy, -s * dx + c * dy);
            qx >= -w / 2.0 - o && qx < w / 2.0 + o && qy >= -h / 2.0 - o && qy < h / 2.0 + o
        };
        let pinned = |i: &usize| self.cells[*i].flags & 1 != 0;
        (0..self.cells.len()).filter(pinned).find(|&i| at(i)).or_else(|| (0..self.cells.len()).filter(|i| !pinned(i)).find(|&i| at(i)))
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(MLC1_HEADER + MLC1_CELL * self.cells.len() + MLC1_SEGMENT * self.segments.len());
        w.bytes(b"MLC1");
        w.u16(1);
        w.u16(MLC1_HEADER as u16);
        w.u32(0);
        w.u16(self.cells.len() as u16);
        w.u16(MLC1_CELL as u16);
        w.u8(1);
        w.u8(self.track_kind);
        w.u8(self.scroll_axis);
        w.u8(self.flags);
        w.f32s(&[self.content_w, self.content_h, self.track_len]);
        w.u64(self.cells_id);
        w.u64(self.layout_id);
        let offsets_at = w.len();
        for _ in 0..8 {
            w.u32(0);
        }
        debug_assert_eq!(w.len(), MLC1_HEADER);
        for c in &self.cells {
            w.f32s(&[c.cx, c.cy, c.w, c.h, c.angle, c.s0, c.s1, c.text_max_w, c.label_pt, c.hit_out]);
            w.u8(c.shape);
            w.u8(c.flags);
            w.u16(c.style);
            w.u16(c.poly);
            w.u16(c.src);
        }
        let off_segments = w.len();
        for (p, s_end) in &self.segments {
            w.f32s(p);
            w.f32(*s_end);
        }
        let off_polys = w.len();
        for p in &self.polys {
            w.u16(p[0]);
            w.u16(p[1]);
        }
        let off_verts = w.len();
        for v in &self.verts {
            w.f32s(v);
        }
        let off_styles = w.len();
        for s in &self.styles {
            w.u16(s.fill_tok);
            w.u16(s.ink_tok);
            w.u16(s.legend_q8);
            w.u16(s.style_flags);
        }
        let end = w.len() as u32;
        w.put_u32_at(8, end);
        let words = [
            off_segments,
            self.segments.len(),
            off_polys,
            self.polys.len(),
            off_verts,
            self.verts.len(),
            off_styles,
            self.styles.len(),
        ];
        for (i, v) in words.into_iter().enumerate() {
            w.put_u32_at(offsets_at + 4 * i, v as u32);
        }
        w.buf
    }

    /// Reads an `MLC1` result. `origin` is `MLY1.bar`'s top-left (the cells' coordinate origin).
    pub fn decode(b: &[u8], origin: [f32; 2]) -> Result<Self, LayoutError> {
        let mut r = Reader::at(b, 0);
        r.magic(b"MLC1")?;
        if r.u16()? != 1 {
            return Err(LayoutError::Version);
        }
        if r.u16()? as usize != MLC1_HEADER {
            return Err(LayoutError::StructSize);
        }
        let byte_len = r.u32()? as usize;
        if byte_len != b.len() {
            return Err(LayoutError::Truncated);
        }
        let count = usize::from(r.u16()?);
        if r.u16()? as usize != MLC1_CELL || count > MAX_CELLS {
            return Err(LayoutError::StructSize);
        }
        if r.u8()? != 1 {
            return Err(LayoutError::Input("MLC1 kind"));
        }
        let track_kind = r.u8()?;
        let scroll_axis = r.u8()?;
        let flags = r.u8()?;
        if track_kind > 4 || scroll_axis > 3 || flags & !0x07 != 0 {
            return Err(LayoutError::Input("MLC1 header"));
        }
        let content_w = r.f32()?;
        let content_h = r.f32()?;
        let track_len = r.f32()?;
        let cells_id = r.u64()?;
        let layout_id = r.u64()?;
        if cells_id == 0 || layout_id == 0 {
            return Err(LayoutError::Input("MLC1 ids"));
        }
        let off_segments = r.u32()?;
        let seg_count = r.u32()? as usize;
        let off_polys = r.u32()?;
        let poly_count = r.u32()? as usize;
        let off_verts = r.u32()?;
        let vert_count = r.u32()? as usize;
        let off_styles = r.u32()?;
        let style_count = r.u32()? as usize;
        if !(1..=16).contains(&seg_count) || poly_count > count || vert_count > 64 * count || style_count > 0xFFFF {
            return Err(LayoutError::Input("MLC1 counts"));
        }
        let seg = section(off_segments, MLC1_SEGMENT * seg_count, byte_len)?;
        let p = section(off_polys, 4 * poly_count, byte_len)?;
        let v = section(off_verts, 8 * vert_count, byte_len)?;
        let st = section(off_styles, 8 * style_count, byte_len)?;
        if seg < MLC1_HEADER + MLC1_CELL * count || p < seg + MLC1_SEGMENT * seg_count || v < p + 4 * poly_count || st < v + 8 * vert_count {
            return Err(LayoutError::Section);
        }
        let mut r = Reader::at(b, MLC1_HEADER);
        let mut cells = Vec::with_capacity(count);
        for i in 0..count {
            let c = Cell {
                cx: r.f32()?,
                cy: r.f32()?,
                w: r.f32()?,
                h: r.f32()?,
                angle: r.f32()?,
                s0: r.f32()?,
                s1: r.f32()?,
                text_max_w: r.f32()?,
                label_pt: r.f32()?,
                hit_out: r.f32()?,
                shape: r.u8()?,
                flags: r.u8()?,
                style: r.u16()?,
                poly: r.u16()?,
                src: r.u16()?,
            };
            let ok = c.hit_out >= 0.0
                && (c.shape <= 7 || c.shape == super::SHAPE_PATH)
                && c.flags & !0x07 == 0
                && (c.poly == NO_INDEX || usize::from(c.poly) < poly_count)
                && (c.style == NO_INDEX || usize::from(c.style) < style_count)
                && usize::from(c.src) < count.max(1)
                && i < MAX_CELLS;
            if !ok {
                return Err(LayoutError::Input("MLC1 cell"));
            }
            cells.push(c);
        }
        let mut r = Reader::at(b, seg);
        let mut segments = Vec::with_capacity(seg_count);
        for _ in 0..seg_count {
            let mut p = [0f32; 8];
            for v in &mut p {
                *v = r.f32()?;
            }
            segments.push((p, r.f32()?));
        }
        let mut r = Reader::at(b, p);
        let mut polys = Vec::with_capacity(poly_count);
        for _ in 0..poly_count {
            let (first, n) = (r.u16()?, r.u16()?);
            if !(3..=64).contains(&n) || usize::from(first) + usize::from(n) > vert_count {
                return Err(LayoutError::Input("MLC1 poly"));
            }
            polys.push([first, n]);
        }
        let mut r = Reader::at(b, v);
        let mut verts = Vec::with_capacity(vert_count);
        for _ in 0..vert_count {
            verts.push([r.f32()?, r.f32()?]);
        }
        let mut r = Reader::at(b, st);
        let mut styles = Vec::with_capacity(style_count);
        for _ in 0..style_count {
            styles.push(super::Style { fill_tok: r.u16()?, ink_tok: r.u16()?, legend_q8: r.u16()?, style_flags: r.u16()? });
        }
        Ok(Self {
            cells_id,
            layout_id,
            track_kind,
            scroll_axis,
            panel: false,
            flags,
            content_w,
            content_h,
            track_len,
            segments,
            cells,
            polys,
            verts,
            styles,
            kinds: Vec::new(),
            origin,
        })
    }
}
