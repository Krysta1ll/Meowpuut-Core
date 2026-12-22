//! C ABI of the desktop candidate window (`mp_cand_*`, include/meowpuut.h under `MEOWPUUT_GLYPH`; the rules are
//! [`meowpuut_candidates`]). Built with the cargo feature `glyph`, for the macOS and Windows input methods.
//!
//! The platform passes the engine's candidates and a function that measures text, sends keys, and reads one layout back.
//! A handle is used on one thread. NULL handles are ignored; a failure inside is contained and leaves an empty window.

use std::ffi::{c_char, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};

use meowpuut_candidates::{key, takes, Action, Change, Festival, Item, Kind, Layout, Measure, Metrics, Options, Rect, Window};
use meowpuut_glyph::journey::{distance_of, places, Journey};
use meowpuut_glyph::vignette::{self, Act, Vignette};

use crate::{session_mut, MPNSession};

/// Measures `len` bytes of UTF-8 in the candidates' type (`small` 0) or the small type (1), in points.
pub type MPCandMeasure = unsafe extern "C" fn(context: *mut c_void, text: *const c_char, len: usize, small: i32) -> f32;

/// Opaque handle (`MPCand` in C).
pub struct MPCand {
    window: Window,
    layout: Layout,
    measure: MPCandMeasure,
    context: *mut c_void,
}

/// `MPCandItem::flags`: a Japanese word, drawn with the paw.
pub const MP_CAND_JAPANESE: u32 = 1;
/// `MPCandItem::flags`: an emoji or kaomoji.
pub const MP_CAND_SYMBOL: u32 = 2;
/// `MPCandItem::flags`: the letters as typed.
pub const MP_CAND_TYPED: u32 = 4;

/// One candidate.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MPCandItem {
    /// UTF-8, `len` bytes.
    pub text: *const c_char,
    /// Bytes of `text`.
    pub len: usize,
    /// `MP_CAND_*`.
    pub flags: u32,
    /// Bytes of the typed reading it uses, 0 when unknown (no tones are looked up then).
    pub consumed: u32,
}

/// The settings and the room on the display.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MPCandOptions {
    /// 5, 7 or 9.
    pub count: u32,
    /// The closed row runs down.
    pub vertical: i32,
    /// Zhuyin: digits choose with Shift, and `-` types ㄦ.
    pub zhuyin: i32,
    /// One plain row (a full-screen game is in front).
    pub plain: i32,
    /// Width of the picture, 0 for none.
    pub picture: f32,
    /// The widest this display allows.
    pub max_width: f32,
    /// Height of the closed row.
    pub height: f32,
    /// Inside a cell at both ends.
    pub pad: f32,
    /// Between a number and its text.
    pub number_gap: f32,
    /// The paw mark and the space before it.
    pub paw: f32,
    /// From the window's edge to the first cell.
    pub lead: f32,
    /// After the last thing in the row.
    pub trail: f32,
    /// Height of the open panel's top bar.
    pub bar: f32,
}

/// A rectangle in points from the top-left of the window's body. Width 0: not there.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MPCandRect {
    /// Left.
    pub x: f32,
    /// Top.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

/// The whole window.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MPCandLayout {
    /// Points.
    pub width: f32,
    /// Points.
    pub height: f32,
    /// The panel is open.
    pub open: i32,
    /// `MP_CAND_CHANGE_*`.
    pub change: u32,
    /// Cells to read with `mp_cand_cell`.
    pub cells: u32,
    /// Tabs and tones to read with `mp_cand_tab`.
    pub tabs: u32,
    /// How many candidates the tab holds.
    pub total: u32,
    /// Right edge of that number.
    pub total_right: f32,
    /// The arrow's box.
    pub arrow: MPCandRect,
    /// The picture's box.
    pub picture: MPCandRect,
    /// The scroll bar.
    pub track: MPCandRect,
    /// The scroll bar's thumb.
    pub thumb: MPCandRect,
}

/// One candidate as drawn. `text` is valid until the next call on the handle.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MPCandCell {
    /// UTF-8, `len` bytes, shortened when it did not fit.
    pub text: *const c_char,
    /// Bytes of `text`.
    pub len: usize,
    /// Index into the items given.
    pub item: u32,
    /// The digit that chooses it, 0 for none.
    pub number: u32,
    /// The selected one.
    pub selected: i32,
    /// Its box.
    pub frame: MPCandRect,
    /// The number's pen.
    pub number_x: f32,
    /// The text's pen.
    pub text_x: f32,
    /// The paw's left, negative for none.
    pub paw_x: f32,
}

/// A tab (`kind` 0 to 3: 全部, 單字, 詞組, 表情) or a tone filter (`kind` 4, `tone` 1 to 4) of the open panel.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MPCandTab {
    /// 0 to 4.
    pub kind: u32,
    /// 1 to 4 for a tone filter.
    pub tone: u32,
    /// Chosen now.
    pub active: i32,
    /// Its box.
    pub frame: MPCandRect,
}

/// `mp_cand_key`: the window does not use this key.
pub const MP_CAND_PASS: i32 = -2;
/// `mp_cand_key`: taken; lay the window out again.
pub const MP_CAND_REDRAW: i32 = -1;

struct Callback(MPCandMeasure, *mut c_void);

impl Callback {
    #[allow(unsafe_code)]
    fn ask(&self, text: &str, small: i32) -> f32 {
        // SAFETY: the function and its context were given together at creation and live as long as the handle.
        unsafe { (self.0)(self.1, text.as_ptr().cast(), text.len(), small) }
    }
}

impl Measure for Callback {
    fn text(&mut self, text: &str) -> f32 {
        self.ask(text, 0)
    }
    fn small(&mut self, text: &str) -> f32 {
        self.ask(text, 1)
    }
}

fn rect(r: Rect) -> MPCandRect {
    MPCandRect { x: r.x, y: r.y, w: r.w, h: r.h }
}

/// Runs `f` on a live handle; `none` for NULL or a contained failure, which empties the window.
///
/// # Safety
/// `h` NULL or a live handle, not aliased.
#[allow(unsafe_code)]
unsafe fn with<R>(h: *mut MPCand, none: R, f: impl FnOnce(&mut MPCand) -> R) -> R {
    // SAFETY: forwarded contract.
    let Some(h) = (unsafe { h.as_mut() }) else { return none };
    if let Ok(out) = catch_unwind(AssertUnwindSafe(|| f(h))) {
        return out;
    }
    h.window = Window::new();
    h.layout = Layout::default();
    none
}

/// A closed, empty window.
#[no_mangle]
#[allow(unsafe_code)]
pub extern "C" fn mp_cand_create(measure: MPCandMeasure, context: *mut c_void) -> *mut MPCand {
    Box::into_raw(Box::new(MPCand { window: Window::new(), layout: Layout::default(), measure, context }))
}

/// # Safety
/// `h` NULL or a live handle, freed at most once.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_free(h: *mut MPCand) {
    if !h.is_null() {
        // SAFETY: a live Box from `mp_cand_create`, freed once.
        drop(unsafe { Box::from_raw(h) });
    }
}

/// # Safety
/// `h` NULL or live; `options` NULL or readable.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_configure(h: *mut MPCand, options: *const MPCandOptions) {
    // SAFETY: forwarded contract.
    let Some(&o) = (unsafe { options.as_ref() }) else { return };
    let zhuyin = o.zhuyin != 0;
    let options = Options {
        count: (o.count as usize).clamp(1, 9),
        vertical: o.vertical != 0,
        shift_digits: zhuyin,
        equals_minus: !zhuyin,
        picture: o.picture,
        plain: o.plain != 0,
        max_width: o.max_width,
        metrics: Metrics { height: o.height, pad: o.pad, number_gap: o.number_gap, paw: o.paw, lead: o.lead, trail: o.trail, bar: o.bar },
    };
    // SAFETY: forwarded contract.
    unsafe { with(h, (), |h| h.window.configure(options)) }
}

/// Copies the platform's candidates.
///
/// # Safety
/// `items` NULL or `n` readable items whose texts are readable.
#[allow(unsafe_code)]
unsafe fn copy_items(items: *const MPCandItem, n: usize) -> Vec<(Item, u32)> {
    if items.is_null() {
        return Vec::new();
    }
    // SAFETY: forwarded contract.
    let items = unsafe { std::slice::from_raw_parts(items, n) };
    items
        .iter()
        .map(|i| {
            let bytes: &[u8] = if i.text.is_null() {
                &[]
            } else {
                // SAFETY: forwarded contract.
                unsafe { std::slice::from_raw_parts(i.text.cast(), i.len) }
            };
            let flag = |f| i.flags & f != 0;
            let text = String::from_utf8_lossy(bytes).into_owned();
            (Item { text, japanese: flag(MP_CAND_JAPANESE), symbol: flag(MP_CAND_SYMBOL), typed: flag(MP_CAND_TYPED), tones: 0 }, i.consumed)
        })
        .collect()
}

/// The composition changed: the candidates of the closed row (`mp_cand_configure`'s `count` at most). `more`: the engine
/// has others; they are asked for with `mp_cand_needs_all` when the panel opens.
///
/// # Safety
/// `h` NULL or live; `items` NULL or `n` readable items whose texts are readable.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_set_row(h: *mut MPCand, items: *const MPCandItem, n: usize, more: i32) {
    // SAFETY: forwarded contract.
    let items = unsafe { copy_items(items, n) }.into_iter().map(|i| i.0).collect();
    // SAFETY: forwarded contract.
    unsafe { with(h, (), |h| h.window.set_row(items, more != 0)) }
}

/// Every candidate, the closed row's first and in its order. With `session`, the tones each single character is read with
/// are looked up for `reading` (the keys typed), which gives the panel its tone filter.
///
/// # Safety
/// `h` and `session` NULL or live; `items` as in `mp_cand_set_row`; `reading` NULL or `reading_len` readable bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_set_all(
    h: *mut MPCand,
    items: *const MPCandItem,
    n: usize,
    session: *mut MPNSession,
    simplified: i32,
    reading: *const c_char,
    reading_len: usize,
) {
    // SAFETY: forwarded contract.
    let mut items = unsafe { copy_items(items, n) };
    let reading: &[u8] = if reading.is_null() {
        &[]
    } else {
        // SAFETY: forwarded contract.
        unsafe { std::slice::from_raw_parts(reading.cast(), reading_len) }
    };
    // SAFETY: forwarded contract.
    let session = unsafe { session_mut(session) };
    // SAFETY: forwarded contract.
    unsafe {
        with(h, (), |h| {
            if let (Some(s), Ok(reading)) = (session, std::str::from_utf8(reading)) {
                find_tones(s, reading, simplified != 0, &mut items);
            }
            h.window.set_all(items.into_iter().map(|i| i.0).collect());
        });
    }
}

/// Fills the tones of the single characters: the prefix of `reading` each one uses, looked up once with every tone.
fn find_tones(s: &mut MPNSession, reading: &str, simplified: bool, items: &mut [(Item, u32)]) {
    let marks = if s.lexicon.pinyin { ["1", "2", "3", "4", "5"] } else { [" ", "6", "3", "4", "7"] };
    let single = |i: &(Item, u32)| !i.0.japanese && !i.0.typed && i.0.text.chars().count() == 1;
    let mut used: Vec<u32> = items.iter().filter(|i| single(i) && i.1 > 0).map(|i| i.1).collect();
    used.sort_unstable();
    used.dedup();
    for used in used {
        let Some(syllable) = reading.get(..used as usize) else { continue };
        let syllable = syllable.trim_end_matches(['\'', ' ', '1', '2', '3', '4', '5', '6', '7']);
        for (tone, mark) in marks.iter().enumerate() {
            crate::exact::fill_exact(s, &format!("{syllable}{mark}"), simplified, 256);
            for item in items.iter_mut().filter(|i| single(i) && i.1 == used) {
                if (0..s.exact_texts.len()).any(|i| s.exact_texts.get(i).to_bytes() == item.0.text.as_bytes()) {
                    item.0.tones |= 1 << tone;
                }
            }
        }
    }
    s.exact_texts.clear();
    s.exact_weights.clear();
}

/// 1 when the panel is open and wants `mp_cand_set_all`.
///
/// # Safety
/// `h` NULL or live.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_needs_all(h: *mut MPCand) -> i32 {
    // SAFETY: forwarded contract.
    unsafe { with(h, 0, |h| i32::from(h.window.needs_all())) }
}

/// A word was chosen or the composition ended.
///
/// # Safety
/// `h` NULL or live.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_reset(h: *mut MPCand) {
    // SAFETY: forwarded contract.
    unsafe { with(h, (), |h| h.window.reset()) }
}

/// A key, as an X keysym. `MP_CAND_PASS`, `MP_CAND_REDRAW`, or the index of the item to commit.
///
/// # Safety
/// `h` NULL or live.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_key(h: *mut MPCand, keysym: u32, shift: i32) -> i32 {
    // SAFETY: forwarded contract.
    unsafe {
        with(h, MP_CAND_PASS, |h| match key(&mut h.window, keysym, shift != 0) {
            Action::Pass => MP_CAND_PASS,
            Action::Redraw => MP_CAND_REDRAW,
            Action::Choose(item) => item as i32,
        })
    }
}

/// 1 when `mp_cand_key` would take the key; changes nothing.
///
/// # Safety
/// `h` NULL or live.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_takes(h: *mut MPCand, keysym: u32, shift: i32) -> i32 {
    // SAFETY: forwarded contract.
    unsafe { with(h, 0, |h| i32::from(takes(&h.window, keysym, shift != 0))) }
}

/// The selected item, -1 for none.
///
/// # Safety
/// `h` NULL or live.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_selected(h: *mut MPCand) -> i32 {
    // SAFETY: forwarded contract.
    unsafe { with(h, -1, |h| h.window.selected().map_or(-1, |i| i as i32)) }
}

/// Opens (1) or closes (0) the panel: the arrow was clicked.
///
/// # Safety
/// `h` NULL or live.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_open(h: *mut MPCand, open: i32) {
    // SAFETY: forwarded contract.
    unsafe { with(h, (), |h| h.window.fold(open != 0)) }
}

/// A tab (`kind` 0 to 3) was clicked, or a tone (`kind` 4): the chosen tone clicked again shows every tone.
///
/// # Safety
/// `h` NULL or live.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_sift(h: *mut MPCand, kind: u32, tone: u32) {
    // SAFETY: forwarded contract.
    unsafe {
        with(h, (), |h| match Kind::ALL.get(kind as usize) {
            Some(&kind) => h.window.sift(kind, 0),
            None => h.window.toggle_tone(tone.clamp(1, 5) as u8),
        });
    }
}

/// The wheel, in rows: what is seen moves, what is selected does not.
///
/// # Safety
/// `h` NULL or live.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_scroll(h: *mut MPCand, rows: i32) {
    // SAFETY: forwarded contract.
    unsafe { with(h, (), |h| h.window.scroll(rows as isize)) }
}

/// Lays the window out.
///
/// # Safety
/// `h` NULL or live; `out` NULL or writable.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_layout(h: *mut MPCand, out: *mut MPCandLayout) {
    // SAFETY: forwarded contract.
    let made = unsafe {
        with(h, MPCandLayout::default(), |h| {
            h.layout = h.window.layout(&mut Callback(h.measure, h.context));
            let l = &h.layout;
            MPCandLayout {
                width: l.width,
                height: l.height,
                open: i32::from(l.open),
                change: match l.change {
                    Change::None => 0,
                    Change::Open => 1,
                    Change::Close => 2,
                    Change::Sift => 3,
                    Change::ScrollDown => 4,
                    Change::ScrollUp => 5,
                    Change::Select => 6,
                },
                cells: l.cells.len() as u32,
                tabs: (l.tabs.len() + l.tones.len()) as u32,
                total: l.total as u32,
                total_right: l.total_right,
                arrow: l.arrow.map(rect).unwrap_or_default(),
                picture: l.picture.map(rect).unwrap_or_default(),
                track: l.track.map(rect).unwrap_or_default(),
                thumb: rect(l.thumb),
            }
        })
    };
    // SAFETY: forwarded contract.
    if let Some(out) = unsafe { out.as_mut() } {
        *out = made;
    }
}

/// Cell `i` of the last layout; 0 when there is none.
///
/// # Safety
/// `h` NULL or live; `out` NULL or writable.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_cell(h: *mut MPCand, i: u32, out: *mut MPCandCell) -> i32 {
    // SAFETY: forwarded contract.
    let cell = unsafe {
        with(h, None, |h| {
            h.layout.cells.get(i as usize).map(|c| MPCandCell {
                text: c.text.as_ptr().cast(),
                len: c.text.len(),
                item: c.item as u32,
                number: u32::from(c.number),
                selected: i32::from(c.selected),
                frame: rect(c.frame),
                number_x: c.number_x,
                text_x: c.text_x,
                paw_x: c.paw_x.unwrap_or(-1.0),
            })
        })
    };
    // SAFETY: forwarded contract.
    match (cell, unsafe { out.as_mut() }) {
        (Some(cell), Some(out)) => {
            *out = cell;
            1
        }
        _ => 0,
    }
}

/// Tab `i` of the last layout, the tabs first, then the tones; 0 when there is none.
///
/// # Safety
/// `h` NULL or live; `out` NULL or writable.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_tab(h: *mut MPCand, i: u32, out: *mut MPCandTab) -> i32 {
    // SAFETY: forwarded contract.
    let tab = unsafe {
        with(h, None, |h| {
            let (l, i) = (&h.layout, i as usize);
            let tab = l.tabs.get(i).map(|t| MPCandTab { kind: t.kind as u32, tone: 0, active: i32::from(t.active), frame: rect(t.frame) });
            tab.or_else(|| l.tones.get(i - l.tabs.len()).map(|t| MPCandTab { kind: 4, tone: u32::from(t.tone), active: i32::from(t.active), frame: rect(t.frame) }))
        })
    };
    // SAFETY: forwarded contract.
    match (tab, unsafe { out.as_mut() }) {
        (Some(tab), Some(out)) => {
            *out = tab;
            1
        }
        _ => 0,
    }
}

/// Where the journey has got to after this many committed characters: 0 to 11, the picture's `place`.
#[no_mangle]
#[allow(unsafe_code)]
pub extern "C" fn mp_cand_place(characters: i64) -> u32 {
    places(distance_of(characters), &mut Journey::new()).here as u32
}

/// The festival skin of a local day: 0 none, 1 聖誕, 2 「回家」. `*of` gets the year the festival is named after.
///
/// # Safety
/// `of` is null or writable.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_festival(year: i32, month: u32, day: u32, of: *mut i32) -> u32 {
    let Some((festival, named)) = Festival::on(year, month, day) else { return 0 };
    // SAFETY: forwarded contract.
    if let Some(of) = unsafe { of.as_mut() } {
        *of = named;
    }
    festival as u32
}

/// Which picture to draw (`mp_cand_picture`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MPCandPicture {
    /// 0 to 11.
    pub place: u32,
    /// By night.
    pub dark: i32,
    /// Hour of the day, 0 to 24.
    pub hour: f32,
    /// Seconds: what drifts reads it.
    pub time: f32,
    /// 0 rest, 1 a key, 2 a word chosen, 3 a delete, 4 asleep.
    pub act: u32,
    /// Seconds since the act began.
    pub age: f32,
    /// Points the cats have walked.
    pub walked: f32,
}

/// Draws the land over the words: `w` × `h` opaque pixels, one a point, as B, G, R, A bytes.
///
/// # Safety
/// `picture` NULL or readable; `out` NULL or `w * h` writable pixels.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_picture(picture: *const MPCandPicture, w: u32, h: u32, out: *mut u32) {
    // SAFETY: forwarded contract.
    let Some(&p) = (unsafe { picture.as_ref() }) else { return };
    if out.is_null() {
        return;
    }
    let (w, h) = (w as usize, h as usize);
    // SAFETY: forwarded contract.
    let out = unsafe { std::slice::from_raw_parts_mut(out, w * h) };
    let act = [Act::Rest, Act::Step, Act::Pick, Act::Delete, Act::Sleep].get(p.act as usize).copied().unwrap_or_default();
    let v = Vignette { place: p.place as usize, dark: p.dark != 0, hour: p.hour, time: p.time, act, age: p.age, walked: p.walked };
    // A failure inside leaves the picture unfinished; the words are another layer.
    let _ = catch_unwind(AssertUnwindSafe(|| vignette::draw(&v, out, w, h)));
}

#[cfg(test)]
#[allow(unsafe_code, clippy::multiple_unsafe_ops_per_block)]
mod tests {
    use super::*;
    use crate::{mpn_lexicon_create, mpn_lexicon_destroy, mpn_session_create, mpn_session_destroy};

    unsafe extern "C" fn wide(_: *mut c_void, _: *const c_char, len: usize, _: i32) -> f32 {
        len as f32 * 5.0
    }

    #[test]
    fn the_panel_filters_by_the_tones_of_the_typed_syllable() {
        let tsv = "MEOWPUUT-PINYIN-1\nsu\tsu1\t蘇\t苏\t5000\nsu\tsu4\t素\t素\t4000\nsu\tsu4\t訴\t诉\t3000\nsu\tsu2\t俗\t俗\t2000\n";
        let texts = ["蘇軾", "蘇", "素", "訴", "俗", "a", "b", "c", "d"];
        let items: Vec<MPCandItem> =
            texts.iter().map(|t| MPCandItem { text: t.as_ptr().cast(), len: t.len(), flags: if t.is_ascii() { MP_CAND_TYPED } else { 0 }, consumed: if *t == "蘇軾" { 5 } else { 2 } }).collect();
        // SAFETY: valid pointers from live Rust values; handles destroyed once.
        unsafe {
            let lexicon = mpn_lexicon_create(tsv.as_ptr().cast(), tsv.len());
            let session = mpn_session_create(lexicon);
            let w = mp_cand_create(wide, std::ptr::null_mut());
            mp_cand_set_row(w, items.as_ptr(), 7, 1);
            assert_eq!(mp_cand_key(w, 0xff54, 0), MP_CAND_REDRAW);
            assert_eq!(mp_cand_needs_all(w), 1);
            mp_cand_set_all(w, items.as_ptr(), items.len(), session, 0, "sushi".as_ptr().cast(), 5);
            assert_eq!(mp_cand_needs_all(w), 0);
            mp_cand_sift(w, 4, 4);
            let mut l = MPCandLayout::default();
            mp_cand_layout(w, &mut l);
            assert_eq!((l.total, l.open), (2, 1));
            assert_eq!(mp_cand_key(w, u32::from(b'2'), 0), 3, "the second fourth-tone character is 訴");
            mp_cand_free(w);
            mpn_session_destroy(session);
            mpn_lexicon_destroy(lexicon);
        }
    }
}
