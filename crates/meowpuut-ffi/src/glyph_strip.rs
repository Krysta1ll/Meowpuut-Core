//! C ABI of the 字景 candidate strip (`mp_glyph_strip_*`, see the glyph strip block of `include/meowpuut.h`,
//! under `MEOWPUUT_GLYPH`; the model is [`meowpuut_glyph::strip`]). Built only with the cargo feature `glyph`: the PC
//! input methods enable it, the phone libraries do not.
//!
//! One opaque [`MPGlyphStrip`] per candidate window. The platform measures its candidates in Cubic 11 at 12 px and
//! hands the widths in ([`mp_glyph_strip_set_cells`]); it reads back where each goes and in which colours
//! ([`mp_glyph_strip_cell`]) and sets the words itself, on top of the pixels this draws: three layers (land, over,
//! cats), each redrawn only when [`mp_glyph_strip_dirty`] says so, into the caller's buffer
//! ([`mp_glyph_strip_render`]) or an internal one ([`mp_glyph_strip_pixels`]). Ticks and the wall clock are the
//! caller's. A handle is used on one thread. Every function tolerates NULL (an error code or a neutral value), and
//! no input panics; an internal failure is contained and reported as `MP_GLYPH_STRIP_E_PANIC`.

use std::panic::{catch_unwind, AssertUnwindSafe};

use meowpuut_glyph::raster::Canvas;
use meowpuut_glyph::strip::{self, CellIn, Strip};
use meowpuut_glyph::{Key, PixelHanzi, Pools};

/// Opaque handle (`MPGlyphStrip` in C).
pub struct MPGlyphStrip {
    strip: Strip,
    canvas: Canvas<'static>,
    out: Vec<u8>,
}

/// Status: success.
pub const MP_GLYPH_STRIP_OK: i32 = 0;
/// NULL handle or NULL required pointer.
pub const MP_GLYPH_STRIP_E_NULL: i32 = -1;
/// An unknown key, layer mask, format or flag, or a NULL array with a count. Nothing was changed.
pub const MP_GLYPH_STRIP_E_ARG: i32 = -2;
/// The buffer is smaller than the strip in device pixels, or its stride is under four bytes a pixel.
pub const MP_GLYPH_STRIP_E_SIZE: i32 = -3;
/// An internal failure was contained; the handle should be freed and recreated.
pub const MP_GLYPH_STRIP_E_PANIC: i32 = -5;

/// Layer: the paper, the sky, the sun or moon, the land, the ground, the air (opaque).
pub const MP_GLYPH_STRIP_LAND: u32 = strip::LAND;
/// Layer: the reflection block, the light marks, the sun's path, the paws and ⇧ marks, the arrow, the frame.
pub const MP_GLYPH_STRIP_OVER: u32 = strip::OVER;
/// Layer: the two cats and the bird.
pub const MP_GLYPH_STRIP_CATS: u32 = strip::CATS;
/// All three layers.
pub const MP_GLYPH_STRIP_ALL: u32 = strip::ALL_LAYERS;

/// Pixel format: bytes B, G, R, A with premultiplied alpha (a `CGImage` with `premultipliedFirst | byteOrder32Little`;
/// a 32-bit DIB for `UpdateLayeredWindow`).
pub const MP_GLYPH_STRIP_BGRA_PREMUL: u32 = 0;
/// Pixel format: bytes R, G, B, A with straight alpha (a PNG).
pub const MP_GLYPH_STRIP_RGBA: u32 = 1;

/// Key: a letter, a sign, a kana (a step of the cats).
pub const MP_GLYPH_STRIP_KEY_LETTER: u32 = 0;
/// Key: Delete.
pub const MP_GLYPH_STRIP_KEY_DELETE: u32 = 1;
/// Key: Space.
pub const MP_GLYPH_STRIP_KEY_SPACE: u32 = 2;
/// Key: Return.
pub const MP_GLYPH_STRIP_KEY_RETURN: u32 = 3;
/// Key: anything else.
pub const MP_GLYPH_STRIP_KEY_OTHER: u32 = 4;

/// Option: 注音, the ⇧ mark before each number.
pub const MP_GLYPH_STRIP_ZHUYIN: u32 = 1;
/// Option: a full-screen game is in front: the one line on paper.
pub const MP_GLYPH_STRIP_GAME: u32 = 2;

/// `MPGlyphStripCell::flags`: the selected word.
pub const MP_GLYPH_STRIP_CELL_SELECTED: u32 = 1;
/// `MPGlyphStripCell::flags`: Rust draws a paw after the word.
pub const MP_GLYPH_STRIP_CELL_PAW: u32 = 2;

/// The room the paw takes after a Japanese word, in points.
pub const MP_GLYPH_STRIP_PAW_W: u32 = 13;

/// One candidate as the platform measured it at 12 px, in points.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MPGlyphStripCellIn {
    /// The number's advance ("1", "12").
    pub number_w: f64,
    /// The word's advance.
    pub text_w: f64,
    /// The paw's room after a Japanese word (`MP_GLYPH_STRIP_PAW_W`), or 0.
    pub paw_w: f64,
}

/// Where a candidate goes, in points from the strip's top-left, and its colours (straight ARGB).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MPGlyphStripCell {
    /// The cell's left edge, the middle of its line, its width.
    pub x: f64,
    /// The middle of the cell's line.
    pub y: f64,
    /// The cell's width.
    pub w: f64,
    /// The number's pen.
    pub number_x: f64,
    /// The word's pen.
    pub text_x: f64,
    /// The left of the paw Rust draws, or -1 without one.
    pub paw_x: f64,
    /// The line's baseline; times `k` it is a whole device pixel.
    pub baseline: f64,
    /// Where a click selects this word.
    pub hit_x: f64,
    /// Where a click selects this word (top).
    pub hit_y: f64,
    /// Where a click selects this word (width).
    pub hit_w: f64,
    /// Where a click selects this word (height).
    pub hit_h: f64,
    /// The number's colour.
    pub number_color: u32,
    /// The word's colour.
    pub text_color: u32,
    /// The halo round both, or 0 for none.
    pub halo_color: u32,
    /// `MP_GLYPH_STRIP_CELL_*`.
    pub flags: u32,
}

/// The strip's size.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MPGlyphStripSize {
    /// Points.
    pub width: f64,
    /// Points.
    pub height: f64,
    /// Device pixels a point.
    pub k: u32,
    /// Device pixels.
    pub pixel_width: u32,
    /// Device pixels.
    pub pixel_height: u32,
    /// The layers that want drawing again (`MP_GLYPH_STRIP_LAND | …`).
    pub dirty: u32,
}

fn guard<R>(f: impl FnOnce() -> R) -> Option<R> {
    catch_unwind(AssertUnwindSafe(f)).ok()
}

impl MPGlyphStrip {
    /// Draws `layers` (`frame` ≥ 0: the land with the sun behind that word) into the handle's canvas.
    fn paint(&mut self, layers: u32, frame: i32) {
        let (pw, ph) = self.strip.pixel_size();
        if (self.canvas.width, self.canvas.height, self.canvas.k) != (pw, ph, self.strip.k()) {
            self.canvas = self.strip.canvas();
        }
        self.canvas.clear(0);
        if layers & strip::LAND != 0 {
            match usize::try_from(frame) {
                Ok(i) => self.strip.draw_land_frame(i, &mut self.canvas),
                Err(_) => self.strip.draw(strip::LAND, &mut self.canvas),
            }
        }
        self.strip.draw(layers & (strip::OVER | strip::CATS), &mut self.canvas);
    }
}

/// The canvas's pixel `p` (premultiplied ARGB) as four bytes in `format`.
fn bytes(p: u32, format: u32) -> [u8; 4] {
    if format == MP_GLYPH_STRIP_BGRA_PREMUL {
        return p.to_le_bytes();
    }
    let a = p >> 24;
    let un = |shift: u32| -> u8 { (((p >> shift) & 255) * 255 + a / 2).checked_div(a).map_or(0, |v| v.min(255) as u8) };
    [un(16), un(8), un(0), a as u8]
}

/// `k` for a display of this scale: `argmin |12k − 14.5 × scale|` (100 % → 1; 125–200 % → 2; 250 % → 3).
#[no_mangle]
#[allow(unsafe_code)]
pub extern "C" fn mp_glyph_strip_k_for(scale: f64) -> u32 {
    strip::k_for(scale)
}

/// A strip in the first place, light, standard level, `k` 1, no words. NULL if it could not be made.
#[no_mangle]
#[allow(unsafe_code)]
pub extern "C" fn mp_glyph_strip_create() -> *mut MPGlyphStrip {
    match guard(|| {
        // The PC pages (scroll, board, guide) and this strip share decision 11: no 「口日田回目円」 in the land.
        // Only the phones keep the shipped pools (their parity vectors), and they never link this strip.
        let s = Strip::new(Pools::new(PixelHanzi::Removed));
        let canvas = s.canvas();
        MPGlyphStrip { strip: s, canvas, out: Vec::new() }
    }) {
        Some(h) => Box::into_raw(Box::new(h)),
        None => std::ptr::null_mut(),
    }
}

/// Frees a strip.
///
/// # Safety
/// `strip` NULL or a live handle, freed at most once.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_free(strip: *mut MPGlyphStrip) {
    if !strip.is_null() {
        // SAFETY: a live Box allocation from `mp_glyph_strip_create`, freed once.
        drop(unsafe { Box::from_raw(strip) });
    }
}

/// Runs `f` on a live handle: `E_NULL` for NULL, `E_PANIC` if it failed.
///
/// # Safety
/// `strip` NULL or a live handle, not aliased.
#[allow(unsafe_code)]
unsafe fn with(strip: *mut MPGlyphStrip, f: impl FnOnce(&mut MPGlyphStrip) -> i32) -> i32 {
    // SAFETY: NULL or a unique live handle per the contract.
    let Some(h) = (unsafe { strip.as_mut() }) else { return MP_GLYPH_STRIP_E_NULL };
    guard(|| f(h)).unwrap_or(MP_GLYPH_STRIP_E_PANIC)
}

/// Light (0) or dark, the effects level (0..3; others are clamped), reduced motion, and the safe drawing (more
/// contrast or less transparency).
///
/// # Safety
/// `strip` NULL or live and not aliased.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_set_theme(strip: *mut MPGlyphStrip, dark: i32, level: i32, still: i32, safe: i32) -> i32 {
    // SAFETY: forwarded contract.
    unsafe {
        with(strip, |h| {
            h.strip.set_theme(dark != 0, level, still != 0, safe != 0);
            MP_GLYPH_STRIP_OK
        })
    }
}

/// The display's scale (1, 1.25, 2…): sets `k`. Returns `k` (1 or more), or an error.
///
/// # Safety
/// `strip` NULL or live and not aliased.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_set_scale(strip: *mut MPGlyphStrip, scale: f64) -> i32 {
    // SAFETY: forwarded contract.
    unsafe { with(strip, |h| h.strip.set_scale(scale) as i32) }
}

/// Stay in place `place` (0..11), or -1 (any negative) to follow the distance; past the last is the last.
///
/// # Safety
/// `strip` NULL or live and not aliased.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_set_place(strip: *mut MPGlyphStrip, place: i32) -> i32 {
    // SAFETY: forwarded contract.
    unsafe {
        with(strip, |h| {
            h.strip.set_place(usize::try_from(place).ok());
            MP_GLYPH_STRIP_OK
        })
    }
}

/// How far the journey has got, in distance units (`journey::distance_of`, 8 per committed character): the
/// place and the stretch of it the strip shows. A platform holding a character count calls
/// [`mp_glyph_strip_set_characters`] instead, so the conversion lives in one place.
///
/// # Safety
/// `strip` NULL or live and not aliased.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_set_distance(strip: *mut MPGlyphStrip, distance: i64) -> i32 {
    // SAFETY: forwarded contract.
    unsafe {
        with(strip, |h| {
            h.strip.set_distance(distance);
            MP_GLYPH_STRIP_OK
        })
    }
}

/// The journey from the ledger's committed characters (the number both PC input methods hold): the same
/// distance the app and the phones work out from it (`journey::distance_of`). Negative counts as 0.
///
/// # Safety
/// `strip` NULL or live and not aliased.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_set_characters(strip: *mut MPGlyphStrip, characters: i64) -> i32 {
    // SAFETY: forwarded contract.
    unsafe {
        with(strip, |h| {
            h.strip.set_distance(meowpuut_glyph::journey::distance_of(characters));
            MP_GLYPH_STRIP_OK
        })
    }
}

/// The place the journey has got to for this many committed characters (`journey::distance_of`, eight units a
/// character; negative counts as 0): a place index, 0–11, as [`mp_glyph_strip_set_place`] takes and
/// `meowpuut_glyph::scenes::ALL` orders them. The PC input methods pass it to `mp_pets_reach_place` on the ledger's
/// batched flush. It works the road out from its start (some microseconds for a year of typing), so it is called
/// on the flush, never per key. 255 if it could not be worked out (nothing to record then).
#[no_mangle]
#[allow(unsafe_code)]
pub extern "C" fn mp_glyph_place_of_characters(characters: i64) -> u32 {
    catch_unwind(|| {
        let mut journey = meowpuut_glyph::journey::Journey::new();
        let (n, _) = journey.at(meowpuut_glyph::journey::distance_of(characters));
        u32::try_from(journey.place_at(n).scene).unwrap_or(255)
    })
    .unwrap_or(255)
}

/// The wall clock: `hm` is `hh * 100 + mm` (or -1), `now_ms` milliseconds.
///
/// # Safety
/// `strip` NULL or live and not aliased.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_set_clock(strip: *mut MPGlyphStrip, hm: i32, now_ms: i64) -> i32 {
    // SAFETY: forwarded contract.
    unsafe {
        with(strip, |h| {
            h.strip.set_clock(hm, now_ms);
            MP_GLYPH_STRIP_OK
        })
    }
}

/// The candidates as measured (at most 64 are laid out). `cells` may be NULL only with `count` 0 (no words).
///
/// # Safety
/// `strip` NULL or live and not aliased; `cells` NULL or readable for `count` structs.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_set_cells(strip: *mut MPGlyphStrip, cells: *const MPGlyphStripCellIn, count: usize) -> i32 {
    let list: &[MPGlyphStripCellIn] = if count == 0 {
        &[]
    } else if cells.is_null() {
        return if strip.is_null() { MP_GLYPH_STRIP_E_NULL } else { MP_GLYPH_STRIP_E_ARG };
    } else {
        // SAFETY: non-null and readable for `count` structs per the contract (only the first 64 are read).
        unsafe { std::slice::from_raw_parts(cells, count.min(strip::MAX_CELLS)) }
    };
    let input: Vec<CellIn> = list.iter().map(|c| CellIn { number: c.number_w, text: c.text_w, paw: c.paw_w }).collect();
    // SAFETY: forwarded contract.
    unsafe {
        with(strip, |h| {
            h.strip.set_cells(&input);
            MP_GLYPH_STRIP_OK
        })
    }
}

/// `MP_GLYPH_STRIP_ZHUYIN | MP_GLYPH_STRIP_GAME`, and the narrowest the strip may be in points (0 or less, or not a
/// number: the default 240). An unknown flag is `E_ARG` (nothing changed).
///
/// # Safety
/// `strip` NULL or live and not aliased.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_set_options(strip: *mut MPGlyphStrip, flags: u32, min_width: f64) -> i32 {
    // SAFETY: forwarded contract.
    unsafe {
        with(strip, |h| {
            if flags & !(MP_GLYPH_STRIP_ZHUYIN | MP_GLYPH_STRIP_GAME) != 0 {
                return MP_GLYPH_STRIP_E_ARG;
            }
            h.strip.set_zhuyin(flags & MP_GLYPH_STRIP_ZHUYIN != 0);
            h.strip.set_game(flags & MP_GLYPH_STRIP_GAME != 0);
            h.strip.set_min_width(if min_width > 0.0 { min_width } else { strip::MIN_WIDTH });
            MP_GLYPH_STRIP_OK
        })
    }
}

/// Selects word `index` (← → Tab; past the last is the last): the sun is behind it in the next frame.
///
/// # Safety
/// `strip` NULL or live and not aliased.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_select(strip: *mut MPGlyphStrip, index: usize) -> i32 {
    // SAFETY: forwarded contract.
    unsafe {
        with(strip, |h| {
            h.strip.select(index);
            MP_GLYPH_STRIP_OK
        })
    }
}

/// Expanded (↓, non-zero) or collapsed.
///
/// # Safety
/// `strip` NULL or live and not aliased.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_expand(strip: *mut MPGlyphStrip, expanded: i32) -> i32 {
    // SAFETY: forwarded contract.
    unsafe {
        with(strip, |h| {
            h.strip.expand(expanded != 0);
            MP_GLYPH_STRIP_OK
        })
    }
}

/// A key (`MP_GLYPH_STRIP_KEY_*`): a letter is the cats' step, now; call `mp_glyph_strip_land` 0.6 of the time
/// since the key before (60 to 160 ms) later for the ground.
///
/// # Safety
/// `strip` NULL or live and not aliased.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_key(strip: *mut MPGlyphStrip, key: u32) -> i32 {
    let kind = match key {
        MP_GLYPH_STRIP_KEY_LETTER => Key::Letter,
        MP_GLYPH_STRIP_KEY_DELETE => Key::Delete,
        MP_GLYPH_STRIP_KEY_SPACE => Key::Space,
        MP_GLYPH_STRIP_KEY_RETURN => Key::Return,
        MP_GLYPH_STRIP_KEY_OTHER => Key::Other,
        _ => return if strip.is_null() { MP_GLYPH_STRIP_E_NULL } else { MP_GLYPH_STRIP_E_ARG },
    };
    // SAFETY: forwarded contract.
    unsafe {
        with(strip, |h| {
            h.strip.key(kind);
            MP_GLYPH_STRIP_OK
        })
    }
}

/// The foot comes down: 1 when the land moved, 0 when it had nothing to do, or an error.
///
/// # Safety
/// `strip` NULL or live and not aliased.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_land(strip: *mut MPGlyphStrip) -> i32 {
    // SAFETY: forwarded contract.
    unsafe { with(strip, |h| i32::from(h.strip.land())) }
}

/// One tick (twelve a second while `mp_glyph_strip_busy`): the layers that want drawing again. 0 for NULL.
///
/// # Safety
/// `strip` NULL or live and not aliased.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_step(strip: *mut MPGlyphStrip) -> u32 {
    // SAFETY: forwarded contract.
    let r = unsafe { with(strip, |h| h.strip.step() as i32) };
    u32::try_from(r).unwrap_or(0)
}

/// The layers that changed since they were last drawn (0 for NULL).
///
/// # Safety
/// `strip` NULL or live and not aliased.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_dirty(strip: *mut MPGlyphStrip) -> u32 {
    // SAFETY: forwarded contract.
    let r = unsafe { with(strip, |h| h.strip.dirty() as i32) };
    u32::try_from(r).unwrap_or(0)
}

/// 1 while another tick is worth taking; 0 at rest (stop the timer) or for NULL.
///
/// # Safety
/// `strip` NULL or a live handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_busy(strip: *const MPGlyphStrip) -> i32 {
    // SAFETY: NULL or a live handle per the contract.
    let Some(h) = (unsafe { strip.as_ref() }) else { return 0 };
    guard(|| i32::from(h.strip.busy())).unwrap_or(0)
}

/// The strip's size in points and device pixels, its `k` and its dirty layers.
///
/// # Safety
/// `strip` NULL or live and not aliased; `out` NULL or writable.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_size(strip: *mut MPGlyphStrip, out: *mut MPGlyphStripSize) -> i32 {
    if out.is_null() {
        return MP_GLYPH_STRIP_E_NULL;
    }
    let mut size = MPGlyphStripSize::default();
    // SAFETY: forwarded contract.
    let r = unsafe {
        with(strip, |h| {
            let (w, ht) = h.strip.size();
            let (pw, ph) = h.strip.pixel_size();
            size = MPGlyphStripSize { width: w, height: ht, k: h.strip.k(), pixel_width: pw, pixel_height: ph, dirty: h.strip.dirty() };
            MP_GLYPH_STRIP_OK
        })
    };
    if r == MP_GLYPH_STRIP_OK {
        // SAFETY: `out` is non-null and writable per the contract.
        unsafe { out.write(size) };
    }
    r
}

/// How many words are laid out (0 for NULL).
///
/// # Safety
/// `strip` NULL or a live handle.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_cell_count(strip: *const MPGlyphStrip) -> usize {
    // SAFETY: NULL or a live handle per the contract.
    unsafe { strip.as_ref() }.map_or(0, |h| h.strip.cells().len())
}

/// Word `index`: where it goes and in which colours. `E_ARG` past the last (`*out` untouched).
///
/// # Safety
/// `strip` NULL or a live handle; `out` NULL or writable.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_cell(strip: *const MPGlyphStrip, index: usize, out: *mut MPGlyphStripCell) -> i32 {
    // SAFETY: NULL or a live handle per the contract.
    let Some(h) = (unsafe { strip.as_ref() }) else { return MP_GLYPH_STRIP_E_NULL };
    if out.is_null() {
        return MP_GLYPH_STRIP_E_NULL;
    }
    let Some(c) = h.strip.cells().get(index) else { return MP_GLYPH_STRIP_E_ARG };
    let cell = MPGlyphStripCell {
        x: c.x,
        y: c.y,
        w: c.w,
        number_x: c.number_x,
        text_x: c.text_x,
        paw_x: c.paw_x.unwrap_or(-1.0),
        baseline: c.baseline,
        hit_x: c.hit.0,
        hit_y: c.hit.1,
        hit_w: c.hit.2,
        hit_h: c.hit.3,
        number_color: c.number_color,
        text_color: c.text_color,
        halo_color: c.halo.unwrap_or(0),
        flags: u32::from(c.selected) * MP_GLYPH_STRIP_CELL_SELECTED + u32::from(c.paw_x.is_some()) * MP_GLYPH_STRIP_CELL_PAW,
    };
    // SAFETY: `out` is non-null and writable per the contract.
    unsafe { out.write(cell) };
    MP_GLYPH_STRIP_OK
}

fn check(layers: u32, format: u32) -> bool {
    layers & !strip::ALL_LAYERS == 0 && (format == MP_GLYPH_STRIP_BGRA_PREMUL || format == MP_GLYPH_STRIP_RGBA)
}

/// Draws `layers` (bottom to top over transparent pixels; `frame` ≥ 0: the land with the sun behind that word, one
/// frame of the long strip; -1: the selected word) into the caller's buffer, `width × height` pixels with `stride`
/// bytes a row, in `format`. The strip's `pixel_width × pixel_height` at the top-left are written, nothing else. Marks
/// the layers drawn (a frame ≥ 0 does not count as the land).
///
/// # Safety
/// `strip` NULL or live and not aliased; `pixels` NULL or writable for `stride × height` bytes.
#[no_mangle]
#[allow(unsafe_code, clippy::too_many_arguments)]
pub unsafe extern "C" fn mp_glyph_strip_render(
    strip: *mut MPGlyphStrip,
    layers: u32,
    frame: i32,
    format: u32,
    pixels: *mut u8,
    stride: usize,
    width: u32,
    height: u32,
) -> i32 {
    // SAFETY: NULL or a unique live handle per the contract.
    let Some(h) = (unsafe { strip.as_mut() }) else { return MP_GLYPH_STRIP_E_NULL };
    if pixels.is_null() {
        return MP_GLYPH_STRIP_E_NULL;
    }
    if !check(layers, format) {
        return MP_GLYPH_STRIP_E_ARG;
    }
    let (pw, ph) = h.strip.pixel_size();
    let row = pw as usize * 4;
    let Some(total) = stride.checked_mul(height as usize) else { return MP_GLYPH_STRIP_E_SIZE };
    if width < pw || height < ph || stride < (width as usize).saturating_mul(4) {
        return MP_GLYPH_STRIP_E_SIZE;
    }
    if guard(|| h.paint(layers, frame)).is_none() {
        return MP_GLYPH_STRIP_E_PANIC;
    }
    // SAFETY: the caller's buffer is writable for `stride × height` bytes (no overflow, checked) and nothing else
    // refers to it during this call.
    let dst = unsafe { std::slice::from_raw_parts_mut(pixels, total) };
    let src = &h.canvas.pixels;
    for y in 0..ph as usize {
        let Some(line) = dst.get_mut(y * stride..y * stride + row) else { break };
        for (x, out) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *out = bytes(src.get(y * pw as usize + x).copied().unwrap_or(0), format);
        }
    }
    MP_GLYPH_STRIP_OK
}

/// As `mp_glyph_strip_render`, into a buffer the strip keeps: returns it (`pixel_width × 4` bytes a row) and its
/// length in `*len`, valid until the next call on the strip; NULL (and `*len` 0) on any error.
///
/// # Safety
/// `strip` NULL or live and not aliased; `len` NULL or writable.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_glyph_strip_pixels(strip: *mut MPGlyphStrip, layers: u32, frame: i32, format: u32, len: *mut usize) -> *const u8 {
    let mut ptr: *const u8 = std::ptr::null();
    let mut n = 0;
    // SAFETY: forwarded contract.
    let r = unsafe {
        with(strip, |h| {
            if !check(layers, format) {
                return MP_GLYPH_STRIP_E_ARG;
            }
            h.paint(layers, frame);
            let canvas = &h.canvas;
            h.out.clear();
            h.out.extend(canvas.pixels.iter().flat_map(|&p| bytes(p, format)));
            ptr = h.out.as_ptr();
            n = h.out.len();
            MP_GLYPH_STRIP_OK
        })
    };
    if r != MP_GLYPH_STRIP_OK {
        ptr = std::ptr::null();
        n = 0;
    }
    if !len.is_null() {
        // SAFETY: non-null and writable per the contract.
        unsafe { len.write(n) };
    }
    ptr
}
