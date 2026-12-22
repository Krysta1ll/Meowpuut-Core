//! Where everything in the window goes, in points from the top-left of its body (shadows are the painter's).

use crate::{text, Item, Kind, Measure, Window, MAX_WIDTH, ROWS};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    #[must_use]
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
}

/// Sizes one text size and one skin give the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    /// Height of the closed row.
    pub height: f32,
    /// Inside a cell, before its number and after its text.
    pub pad: f32,
    /// Between a number and its text.
    pub number_gap: f32,
    /// What the paw mark and the space before it take.
    pub paw: f32,
    /// Between the window's edge and the first cell, and after the last thing in the row.
    pub lead: f32,
    pub trail: f32,
    /// The open panel's top bar.
    pub bar: f32,
}

impl Default for Metrics {
    fn default() -> Self {
        Self { height: 40.0, pad: 8.0, number_gap: 5.0, paw: 13.0, lead: 4.0, trail: 2.0, bar: 28.0 }
    }
}

/// Width of the arrow's box.
const ARROW: f32 = 24.0;
/// Between two cells.
const GAP: f32 = 2.0;
/// The open panel is never narrower, the picture aside.
const PANEL_MIN: f32 = 420.0;
/// Room for the scroll bar at the panel's right.
const SCROLL: f32 = 12.0;
/// Height of the picture under a vertical row.
const PICTURE_BELOW: f32 = 44.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    /// Index into the items.
    pub item: usize,
    pub frame: Rect,
    /// The digit that chooses it, 0 for none.
    pub number: u8,
    pub number_x: f32,
    pub text: String,
    pub text_x: f32,
    /// Left of the paw mark, for a Japanese candidate.
    pub paw_x: Option<f32>,
    pub selected: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tab {
    pub kind: Kind,
    pub frame: Rect,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ToneMark {
    /// 1 to 4.
    pub tone: u8,
    pub frame: Rect,
    pub active: bool,
}

/// What changed since the layout before, for the painter's transition. The new state is final either way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Change {
    /// Nothing to animate: the first layout of a word, or other candidates.
    #[default]
    None,
    Open,
    Close,
    Sift,
    ScrollDown,
    ScrollUp,
    Select,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub width: f32,
    pub height: f32,
    pub open: bool,
    pub cells: Vec<Cell>,
    pub tabs: Vec<Tab>,
    pub tones: Vec<ToneMark>,
    /// How many candidates the tab holds, and the right edge and middle of that number.
    pub total: usize,
    pub total_right: f32,
    pub arrow: Option<Rect>,
    pub picture: Option<Rect>,
    /// The scroll bar's track and thumb.
    pub track: Option<Rect>,
    pub thumb: Rect,
    pub change: Change,
}

/// One candidate of the open grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    /// Position in `Window::shown`.
    pub at: usize,
    pub x: f32,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    open: bool,
    tab: Kind,
    tone: u8,
    top: usize,
    selected: usize,
}

struct Sizer<'a> {
    metrics: Metrics,
    shift: bool,
    measure: &'a mut dyn Measure,
}

impl Sizer<'_> {
    fn number(&mut self, n: usize) -> f32 {
        self.measure.small(&if self.shift { format!("⇧{n}") } else { n.to_string() })
    }
    fn chrome(&mut self, japanese: bool, n: usize) -> f32 {
        self.metrics.pad * 2.0 + self.metrics.number_gap + GAP + self.number(n) + if japanese { self.metrics.paw } else { 0.0 }
    }
    fn cell(&mut self, text: &str, japanese: bool, n: usize) -> f32 {
        self.measure.text(text) + self.chrome(japanese, n)
    }
}

impl Window {
    /// Lays the window out. Widths are asked for the closed row only, until the panel opens.
    pub fn layout(&mut self, measure: &mut dyn Measure) -> Layout {
        let o = self.options;
        let mut sizer = Sizer { metrics: o.metrics, shift: o.shift_digits, measure };
        let limit = o.max_width.min(MAX_WIDTH);
        let arrow = if self.can_open() { ARROW } else { 0.0 };
        let ends = o.metrics.lead + o.metrics.trail;
        let mut out = if o.vertical && !self.open {
            self.column(&mut sizer, limit)
        } else {
            let (texts, picture) = self.row_texts(&mut sizer, limit - ends - arrow);
            let natural = texts.iter().map(|t| t.1).sum::<f32>() + ends + arrow + picture;
            if self.open {
                self.panel(&mut sizer, natural, limit)
            } else {
                self.row(&mut sizer, texts, natural, picture, limit)
            }
        };
        self.widest = self.widest.max(out.width);
        let seen = Seen { open: self.open, tab: self.tab, tone: self.tone, top: self.top, selected: self.selected };
        out.change = self.before.map_or(Change::None, |was| change(was, seen));
        self.before = Some(seen);
        out
    }

    /// The closed row's texts with their cells' widths, shortened to `room`, and the width left to the picture.
    fn row_texts(&self, sizer: &mut Sizer, room: f32) -> (Vec<(String, f32)>, f32) {
        let items = &self.items[..self.row_len()];
        let mut row: Vec<(String, f32)> = items.iter().enumerate().map(|(i, item)| (item.text.clone(), sizer.cell(&item.text, item.japanese, i + 1))).collect();
        let total = |row: &[(String, f32)]| row.iter().map(|t| t.1).sum::<f32>();
        let picture = self.options.picture;
        if total(&row) + picture > room {
            for i in 1..row.len() {
                if let Some(rest) = text::without_shared(&items[0].text, &items[i].text) {
                    row[i] = (rest.clone(), sizer.cell(&rest, items[i].japanese, i + 1));
                }
            }
        }
        if total(&row) + picture <= room {
            return (row, picture);
        }
        // Words after the first give way down to one common width, so the longest lose the most; the first only when that
        // is not enough.
        for from in [1, 0] {
            if total(&row) <= room || from >= row.len() {
                continue;
            }
            let cap = common_width(&row[from..], room - total(&row[..from]));
            for i in from..row.len() {
                if row[i].1 > cap {
                    let chrome = sizer.chrome(items[i].japanese, i + 1);
                    let short = text::cut_middle(&row[i].0, cap - chrome, |t| sizer.measure.text(t));
                    row[i] = (short.clone(), sizer.cell(&short, items[i].japanese, i + 1));
                }
            }
        }
        (row, 0.0)
    }

    fn cell(&self, sizer: &mut Sizer, at: usize, text: String, number: usize, frame: Rect) -> Cell {
        let m = sizer.metrics;
        let item = self.shown[at];
        let number_x = frame.x + m.pad;
        // A cell without a number keeps the room of one, so texts stay in their columns.
        let text_x = number_x + sizer.number(number.max(1)) + m.number_gap;
        let paw_x = self.items[item].japanese.then(|| text_x + sizer.measure.text(&text) + 3.0);
        Cell { item, frame, number: number as u8, number_x, text, text_x, paw_x, selected: at == self.selected }
    }

    fn row(&self, sizer: &mut Sizer, texts: Vec<(String, f32)>, natural: f32, picture: f32, limit: f32) -> Layout {
        let m = sizer.metrics;
        // A row too long for the limit even when shortened (nine candidates on a narrow display) is shown whole.
        let width = natural.max(self.widest.min(limit)).ceil();
        let mut x = m.lead;
        let cells = texts
            .into_iter()
            .enumerate()
            .map(|(i, (text, w))| {
                let frame = Rect::new(x, 4.0, w - GAP, m.height - 8.0);
                x += w;
                self.cell(sizer, i, text, i + 1, frame)
            })
            .collect();
        let right = width - picture;
        Layout {
            width,
            height: m.height,
            cells,
            arrow: self.can_open().then(|| Rect::new(right - ARROW - m.trail, 0.0, ARROW, m.height)),
            picture: (picture > 0.0).then(|| Rect::new(right, 0.0, picture, m.height)),
            ..Layout::default()
        }
    }

    fn column(&self, sizer: &mut Sizer, limit: f32) -> Layout {
        let m = sizer.metrics;
        let ends = m.lead + m.trail;
        let line = m.height - 6.0;
        let items = &self.items[..self.row_len()];
        let natural = items.iter().enumerate().map(|(i, t)| sizer.cell(&t.text, t.japanese, i + 1)).fold(96.0, f32::max) + ends;
        let width = natural.max(self.widest).min(limit).ceil();
        let cells: Vec<Cell> = items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let room = width - ends - sizer.chrome(item.japanese, i + 1);
                let text = if sizer.measure.text(&item.text) > room { text::cut_middle(&item.text, room, |t| sizer.measure.text(t)) } else { item.text.clone() };
                self.cell(sizer, i, text, i + 1, Rect::new(m.lead, 4.0 + i as f32 * line, width - ends - GAP, line - 2.0))
            })
            .collect();
        let mut height = 6.0 + cells.len() as f32 * line;
        let arrow = self.can_open().then(|| Rect::new((width - ARROW) / 2.0, height - 2.0, ARROW, 18.0));
        height += if arrow.is_some() { 18.0 } else { 0.0 };
        let picture = (self.options.picture > 0.0).then(|| Rect::new(0.0, height, width, PICTURE_BELOW));
        height += if picture.is_some() { PICTURE_BELOW } else { 0.0 };
        Layout { width, height, cells, arrow, picture, ..Layout::default() }
    }

    fn panel(&mut self, sizer: &mut Sizer, natural: f32, limit: f32) -> Layout {
        let m = sizer.metrics;
        // The picture stays beside the panel only while the words keep their least width.
        let picture = if limit - self.options.picture >= PANEL_MIN { self.options.picture } else { 0.0 };
        let width = natural.max(self.widest).max(PANEL_MIN + picture).min(limit).ceil();
        let right = width - picture;
        // `trail` is the closed row's own; the panel keeps the same room on both sides.
        let inner = right - 2.0 * m.lead - SCROLL;
        if self.rows.is_none() {
            let rows = grid(&self.items, &self.shown, sizer, inner);
            self.rows = Some(rows);
            self.reveal();
        }
        let rows = self.rows.as_deref().unwrap_or_default();
        let seen = rows.len().clamp(1, ROWS);
        let line = m.height - 6.0;
        let on = rows.iter().position(|r| r.iter().any(|s| s.at == self.selected));
        let mut cells = Vec::new();
        for (y, row) in rows.iter().enumerate().skip(self.top).take(seen) {
            for (k, slot) in row.iter().enumerate() {
                let item = &self.items[self.shown[slot.at]];
                let room = slot.w - sizer.chrome(item.japanese, 1);
                let text = if sizer.measure.text(&item.text) > room + 0.5 { text::cut_middle(&item.text, room, |t| sizer.measure.text(t)) } else { item.text.clone() };
                let number = if on == Some(y) && k < 9 { k + 1 } else { 0 };
                let frame = Rect::new(m.lead + slot.x, m.bar + 4.0 + (y - self.top) as f32 * line, slot.w - GAP, line - 2.0);
                cells.push(self.cell(sizer, slot.at, text, number, frame));
            }
        }
        let height = m.bar + 8.0 + seen as f32 * line;

        let mut x = m.lead;
        let mut tabs = Vec::new();
        for kind in self.tabs() {
            let w = sizer.measure.small(kind.label()) + 16.0;
            tabs.push(Tab { kind, frame: Rect::new(x, 0.0, w, m.bar), active: kind == self.tab });
            x += w;
        }
        let mut tones = Vec::new();
        if self.has_tones() {
            x += 13.0;
            for tone in 1..=4 {
                tones.push(ToneMark { tone, frame: Rect::new(x, 0.0, ARROW, m.bar), active: tone == self.tone });
                x += ARROW;
            }
        }
        let arrow = Rect::new(right - ARROW - m.lead, 0.0, ARROW, m.bar);
        let track = (rows.len() > seen).then(|| Rect::new(right - m.lead - 2.0, m.bar + 5.0, 3.0, seen as f32 * line - 6.0));
        let thumb = track.map_or(Rect::default(), |t| {
            let h = (t.h * seen as f32 / rows.len() as f32).max(12.0);
            Rect { y: t.y + (t.h - h) * self.top as f32 / (rows.len() - seen) as f32, h, ..t }
        });
        Layout {
            width,
            height,
            open: true,
            cells,
            tabs,
            tones,
            total: self.shown.len(),
            total_right: arrow.x - 2.0,
            arrow: Some(arrow),
            picture: (picture > 0.0).then(|| Rect::new(right, 0.0, picture, height)),
            track,
            thumb,
            ..Layout::default()
        }
    }

    /// Scrolls so that the selected row is seen.
    pub(crate) fn reveal(&mut self) {
        if let Some(row) = self.selected_row() {
            self.top = self.top.clamp((row + 1).saturating_sub(ROWS), row);
        }
    }

    pub(crate) fn selected_row(&self) -> Option<usize> {
        self.rows.as_ref()?.iter().position(|r| r.iter().any(|s| s.at == self.selected))
    }

    /// The wheel: moves what is seen, not what is selected.
    pub fn scroll(&mut self, rows: isize) {
        let most = self.rows.as_ref().map_or(0, |r| r.len().saturating_sub(ROWS));
        self.top = self.top.saturating_add_signed(rows).min(most);
    }
}

impl Kind {
    /// The tab's name. 詞組 and 單字 have the same width in both scripts; the painter picks the script.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Kind::All => "全部",
            Kind::Single => "單字",
            Kind::Phrase => "詞組",
            Kind::Symbol => "表情",
        }
    }
}

/// The width every cell may keep so that together they take `room`.
fn common_width(cells: &[(String, f32)], room: f32) -> f32 {
    let mut widths: Vec<f32> = cells.iter().map(|c| c.1).collect();
    widths.sort_by(f32::total_cmp);
    let mut left = room;
    for (i, &w) in widths.iter().enumerate() {
        let share = left / (widths.len() - i) as f32;
        if w > share {
            return share;
        }
        left -= w;
    }
    f32::INFINITY
}

/// The open panel's rows: every candidate starts on one of the same columns, a long one takes several.
fn grid(items: &[Item], shown: &[usize], sizer: &mut Sizer, width: f32) -> Vec<Vec<Slot>> {
    let widths: Vec<f32> = shown.iter().map(|&i| sizer.cell(&items[i].text, items[i].japanese, 1)).collect();
    let unit = shown
        .iter()
        .zip(&widths)
        .take(40)
        .filter(|(&i, _)| text::graphemes(&items[i].text).len() <= 2)
        .fold(44.0, |most, (_, &w)| f32::max(most, w));
    let columns = ((width / unit) as usize).clamp(4, 9);
    let column = (width / columns as f32).floor();
    let mut rows: Vec<Vec<Slot>> = Vec::new();
    let mut at = columns;
    for (i, &w) in widths.iter().enumerate() {
        let span = ((w / column).ceil() as usize).clamp(1, columns);
        if at + span > columns {
            rows.push(Vec::new());
            at = 0;
        }
        if let Some(row) = rows.last_mut() {
            row.push(Slot { at: i, x: at as f32 * column, w: span as f32 * column });
        }
        at += span;
    }
    rows
}

fn change(was: Seen, now: Seen) -> Change {
    if was.open != now.open {
        if now.open { Change::Open } else { Change::Close }
    } else if was.tab != now.tab || was.tone != now.tone {
        Change::Sift
    } else if was.top != now.top {
        if now.top > was.top { Change::ScrollDown } else { Change::ScrollUp }
    } else if was.selected != now.selected {
        Change::Select
    } else {
        Change::None
    }
}
