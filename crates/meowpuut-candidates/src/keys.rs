//! What a key does while candidates are up. Keys are X keysyms (ASCII, 0xff..), as both input methods use.

use crate::{layout::Slot, Kind, Window, ROWS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Not the window's key: the input method handles it.
    Pass,
    /// The window took it; lay it out again.
    Redraw,
    /// Commit this item.
    Choose(usize),
}

const TAB: u32 = 0xff09;
const RETURN: u32 = 0xff0d;
const ESCAPE: u32 = 0xff1b;
const LEFT: u32 = 0xff51;
const UP: u32 = 0xff52;
const RIGHT: u32 = 0xff53;
const DOWN: u32 = 0xff54;
const PAGE_UP: u32 = 0xff55;
const PAGE_DOWN: u32 = 0xff56;
const SPACE: u32 = b' ' as u32;

/// The digit a key chooses with: plain, or with Shift in Zhuyin (either as the digit or as its sign).
fn digit(w: &Window, key: u32, shift: bool) -> Option<usize> {
    let c = char::from_u32(key)?;
    let plain = c.to_digit(10).filter(|&d| d > 0).map(|d| d as usize);
    if w.options.shift_digits {
        shift.then(|| plain.or_else(|| "!@#$%^&*(".find(c).map(|i| i + 1)))?
    } else if shift {
        None
    } else {
        plain
    }
}

/// Whether [`key`] would do anything, without doing it: Windows asks this before it hands the key over.
#[must_use]
pub fn takes(w: &Window, key: u32, shift: bool) -> bool {
    if w.items.is_empty() {
        return false;
    }
    if let Some(n) = digit(w, key, shift) {
        return pick(w, n - 1) != Action::Pass;
    }
    match key {
        // The first candidate of the closed row is the input method's own Space and Return: a tone, the letters as typed.
        SPACE | RETURN => !shift && (w.open || w.selected > 0) && w.selected().is_some(),
        TAB => true,
        _ if shift => false,
        LEFT | UP | RIGHT | DOWN | PAGE_UP | PAGE_DOWN => true,
        ESCAPE => w.open,
        _ => match char::from_u32(key) {
            Some('[') => w.open,
            Some('-') => w.open && w.options.equals_minus,
            Some(']') => w.can_open(),
            Some('=') => w.can_open() && w.options.equals_minus,
            _ => false,
        },
    }
}

pub fn key(w: &mut Window, key: u32, shift: bool) -> Action {
    if !takes(w, key, shift) {
        return Action::Pass;
    }
    if let Some(n) = digit(w, key, shift) {
        return pick(w, n - 1);
    }
    match key {
        SPACE | RETURN => return w.selected().map_or(Action::Pass, Action::Choose),
        TAB => tab(w, shift),
        _ if w.open => open(w, key),
        _ => closed(w, key),
    }
    Action::Redraw
}

fn pick(w: &Window, n: usize) -> Action {
    let at = if w.open {
        w.rows.as_ref().zip(w.selected_row()).and_then(|(rows, r)| rows[r].get(n)).map(|s| s.at)
    } else {
        (n < w.row_len()).then_some(n)
    };
    match at {
        Some(at) => Action::Choose(w.shown[at]),
        None if w.open => Action::Redraw,
        None => Action::Pass,
    }
}

fn tab(w: &mut Window, back: bool) {
    if w.open {
        let tabs: Vec<Kind> = w.tabs().collect();
        let at = tabs.iter().position(|&k| k == w.tab).unwrap_or(0);
        w.sift(tabs[(at + if back { tabs.len() - 1 } else { 1 }) % tabs.len()], 0);
    } else {
        w.fold(true);
    }
}

fn closed(w: &mut Window, key: u32) {
    let (next, previous) = if w.options.vertical { (DOWN, UP) } else { (RIGHT, LEFT) };
    if key == next && w.selected + 1 < w.row_len() {
        w.selected += 1;
    } else if key == previous {
        w.selected = w.selected.saturating_sub(1);
    } else if ![LEFT, UP, PAGE_UP].contains(&key) {
        w.fold(true);
    }
}

fn open(w: &mut Window, key: u32) {
    match key {
        ESCAPE => w.fold(false),
        LEFT => w.seek(w.selected.saturating_sub(1)),
        RIGHT => w.seek((w.selected + 1).min(w.shown.len().saturating_sub(1))),
        UP if w.selected_row().is_none_or(|r| r == 0) => w.fold(false),
        UP => w.step(-1),
        DOWN => w.step(1),
        PAGE_UP => w.step(-(ROWS as isize)),
        PAGE_DOWN => w.step(ROWS as isize),
        _ if key == u32::from(b'[') || key == u32::from(b'-') => w.step(-1),
        _ => w.step(1),
    }
}

impl Window {
    fn seek(&mut self, at: usize) {
        self.selected = at;
        self.reveal();
    }

    /// Moves the selection by rows, to the candidate that starts at or before the same column.
    fn step(&mut self, by: isize) {
        let Some((rows, row)) = self.rows.as_ref().zip(self.selected_row()) else { return };
        let x = rows[row].iter().find(|s| s.at == self.selected).map_or(0.0, |s: &Slot| s.x);
        let to = &rows[row.saturating_add_signed(by).min(rows.len() - 1)];
        let at = to.iter().rfind(|s| s.x <= x).map_or(to[0].at, |s| s.at);
        self.seek(at);
    }
}
