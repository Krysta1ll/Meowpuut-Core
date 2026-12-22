//! The desktop candidate window without its drawing: what is listed, which candidate is selected, what each key does and
//! where everything goes. The macOS and Windows input methods measure text and paint; every rule lives here.
//!
//! * Closed, the row always holds [`Options::count`] candidates. While one word is typed the window only grows. What does
//!   not fit gives way in this order: the beginning long sentences share with the first, the picture at the right end, the
//!   middle of the longest words. The number of candidates never changes.
//! * Open, every candidate is listed on one grid, five rows at a time, with the phone's tabs (全部, 單字, 詞組, 表情) and a
//!   tone filter. The digits choose on the selected row.

mod festival;
mod keys;
mod layout;
mod text;

pub use festival::Festival;
pub use keys::{key, takes, Action};
pub use layout::{Cell, Change, Layout, Metrics, Rect, Tab, ToneMark};

/// Rows of the open panel seen at once.
pub const ROWS: usize = 5;
/// The widest the window gets, in points.
pub const MAX_WIDTH: f32 = 720.0;

/// Widths of text in the fonts the platform paints with, in points.
pub trait Measure {
    /// A candidate's text, in the heaviest weight it is drawn in.
    fn text(&mut self, text: &str) -> f32;
    /// Small type: the numbers, the tabs and the count.
    fn small(&mut self, text: &str) -> f32;
}

/// The panel's tabs, in the phone's order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    All,
    Single,
    Phrase,
    Symbol,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::All, Kind::Single, Kind::Phrase, Kind::Symbol];
}

/// One candidate as the engine ranks it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub text: String,
    /// Carries the paw mark.
    pub japanese: bool,
    /// An emoji or kaomoji. Anything without a letter or digit counts as one too.
    pub symbol: bool,
    /// The letters as typed: listed under 全部 only.
    pub typed: bool,
    /// Bit `n - 1` for each tone `n` (1 to 5) a single character is read with here.
    pub tones: u8,
}

/// What the settings and the place on the screen decide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Candidates in the closed row: 5, 7 or 9.
    pub count: usize,
    /// The closed row runs down instead of across.
    pub vertical: bool,
    /// Digits choose with Shift (Zhuyin, where the digits type).
    pub shift_digits: bool,
    /// `=` and `-` open the panel and change its row (Pinyin; in Zhuyin `-` types ㄦ).
    pub equals_minus: bool,
    /// Width of the picture at the right end, 0 for none.
    pub picture: f32,
    /// One plain row: no arrow, no panel (a full-screen game is in front).
    pub plain: bool,
    /// The widest this display allows; [`MAX_WIDTH`] applies as well.
    pub max_width: f32,
    pub metrics: Metrics,
}

impl Default for Options {
    fn default() -> Self {
        Self { count: 7, vertical: false, shift_digits: false, equals_minus: true, picture: 84.0, plain: false, max_width: MAX_WIDTH, metrics: Metrics::default() }
    }
}

/// The state of one candidate window.
#[derive(Debug, Default)]
pub struct Window {
    pub(crate) options: Options,
    pub(crate) items: Vec<Item>,
    /// The engine has candidates `items` does not hold yet.
    pub(crate) partial: bool,
    pub(crate) open: bool,
    pub(crate) tab: Kind,
    pub(crate) tone: u8,
    /// Items of the current tab, in the engine's order.
    pub(crate) shown: Vec<usize>,
    /// Position in `shown`.
    pub(crate) selected: usize,
    /// First row seen.
    pub(crate) top: usize,
    /// The open panel's rows; `None` until they are laid out again.
    pub(crate) rows: Option<Vec<Vec<layout::Slot>>>,
    /// Widest so far in this word.
    pub(crate) widest: f32,
    pub(crate) before: Option<layout::Seen>,
}

impl Window {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn configure(&mut self, options: Options) {
        if options != self.options {
            self.options = options;
            self.rows = None;
        }
    }

    /// A key changed the composition: the closed row, with the first candidate selected. `more`: the engine has others.
    pub fn set_row(&mut self, items: Vec<Item>, more: bool) {
        self.items = items;
        self.partial = more;
        self.fold(false);
    }

    /// Every candidate, starting with the ones the closed row showed, in its order.
    pub fn set_all(&mut self, items: Vec<Item>) {
        self.items = items;
        self.partial = false;
        self.sift(self.tab, self.tone);
    }

    /// The panel is open and [`Window::set_all`] has not been called for these candidates.
    #[must_use]
    pub fn needs_all(&self) -> bool {
        self.open && self.partial
    }

    /// A word was chosen or the composition ended: the next one starts narrow, without a transition.
    pub fn reset(&mut self) {
        self.set_row(Vec::new(), false);
        self.widest = 0.0;
        self.before = None;
    }

    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The selected candidate, as an index into the items.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        self.shown.get(self.selected).copied()
    }

    /// Candidates in the closed row.
    #[must_use]
    pub fn row_len(&self) -> usize {
        self.items.len().min(self.options.count)
    }

    /// Whether the panel has anything the closed row does not show.
    #[must_use]
    pub fn can_open(&self) -> bool {
        !self.options.plain && (self.partial || self.items.len() > self.options.count)
    }

    /// Opens the panel, if it would show more than the row, or closes it. Closing selects the first candidate again.
    pub fn fold(&mut self, open: bool) {
        if open && !self.can_open() {
            return;
        }
        self.open = open;
        let selected = if open { self.selected } else { 0 };
        self.sift(Kind::All, 0);
        self.selected = selected;
    }

    /// Shows one tab, with or without a tone (0).
    pub fn sift(&mut self, tab: Kind, tone: u8) {
        self.tab = tab;
        self.tone = tone;
        self.shown = (0..self.items.len()).filter(|&i| self.items[i].belongs(tab, tone)).collect();
        self.selected = 0;
        self.top = 0;
        self.rows = None;
    }

    /// A tone was clicked: shows only that tone within the tab, or every tone when it was the chosen one.
    pub fn toggle_tone(&mut self, tone: u8) {
        self.sift(self.tab, if self.tone == tone { 0 } else { tone });
    }

    /// The tabs that hold anything.
    pub(crate) fn tabs(&self) -> impl Iterator<Item = Kind> + '_ {
        Kind::ALL.into_iter().filter(|&k| k == Kind::All || self.items.iter().any(|i| i.belongs(k, 0)))
    }

    pub(crate) fn has_tones(&self) -> bool {
        self.items.iter().any(|i| i.tones != 0)
    }
}

impl Item {
    fn belongs(&self, tab: Kind, tone: u8) -> bool {
        let symbol = self.symbol || text::is_symbol(&self.text);
        let kind = match tab {
            Kind::All => true,
            Kind::Symbol => symbol,
            Kind::Single | Kind::Phrase => !symbol && !self.typed && (text::graphemes(&self.text).len() == 1) == (tab == Kind::Single),
        };
        kind && (tone == 0 || self.tones & (1 << (tone - 1)) != 0)
    }
}

#[cfg(test)]
mod tests;
